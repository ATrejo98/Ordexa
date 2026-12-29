import { acknowledgeChecklistReopenDecisions, fetchMctAlerts } from '../api';
import { getLocalTodayYYYYMMDD, parseMinutesHHMM, playAlertChime } from '../uiHelpers';
import type {
  ChecklistReopenAlertItem,
  MctAlertsResponse,
  MctReprogrammedAlertItem,
  OutsideEnseRequestItem,
} from '../types';
import { appSession } from './appSession.svelte';
import { catalogsStore } from './catalogsStore.svelte';
import { emitDomainEvent, onDomainEvent } from './domainEvents';

const SNOOZE_STORAGE_KEY = 'jantrar-reprogram-snooze-until';
const SOUND_MUTE_STORAGE_KEY = 'jantrar-alerts-muted';

export class AlertsStore {
  mctAlerts = $state<MctAlertsResponse | null>(null);
  mctAlertsLoading = $state<boolean>(false);
  isAlertsSoundMuted = $state<boolean>(false);
  reprogramSnoozeUntil = $state<number>(0);
  alertClockTick = $state<number>(Date.now());
  private notifiedPendingOutsideIds = new Set<string>();
  private notifiedOutsideDecisionIds = new Set<string>();
  private notifiedPendingChecklistReopenKeys = new Set<string>();
  private notifiedChecklistDecisionKeys = new Set<string>();
  private mctAlertsInFlight: Promise<void> | null = null;
  private mctAlertsInFlightKey = '';
  private mctAlertsSeq = 0;
  private mctAlertsController: AbortController | null = null;

  isPreventiveTimeWindowActive = $derived.by(() => {
    const now = new Date(this.alertClockTick);
    const nowMins = now.getHours() * 60 + now.getMinutes();
    return nowMins >= parseMinutesHHMM(catalogsStore.slaSettings.reprogram_alert_time);
  });

  alertDueTodayItems = $derived<MctReprogrammedAlertItem[]>(
    appSession.canViewOrders && catalogsStore.slaSettings.reprogram_alert_enabled
      ? (this.mctAlerts?.due_or_overdue_today ?? [])
      : []
  );

  alertTomorrowItems = $derived<MctReprogrammedAlertItem[]>(
    appSession.canViewOrders &&
      catalogsStore.slaSettings.reprogram_alert_enabled &&
      this.isPreventiveTimeWindowActive
      ? (this.mctAlerts?.preventive_tomorrow ?? [])
      : []
  );

  activeReprogrammedAlertsCount = $derived<number>(
    this.alertDueTodayItems.length + this.alertTomorrowItems.length
  );

  pendingOutsideEnseCount = $derived<number>(
    appSession.canMoveOutOfEnse ? (this.mctAlerts?.pending_outside_ense_count ?? 0) : 0
  );

  pendingOutsideEnseItems = $derived<OutsideEnseRequestItem[]>(
    appSession.canMoveOutOfEnse ? (this.mctAlerts?.pending_outside_ense_requests ?? []) : []
  );

  myOutsideEnseDecisions = $derived<OutsideEnseRequestItem[]>(
    this.mctAlerts?.my_outside_ense_decisions ?? []
  );

  unseenOutsideDecisionsCount = $derived<number>(
    this.mctAlerts?.unseen_outside_ense_decisions_count ?? 0
  );

  importNavBadgeCount = $derived<number>(
    appSession.canMoveOutOfEnse ? this.pendingOutsideEnseCount : this.unseenOutsideDecisionsCount
  );

  pendingChecklistReopenCount = $derived<number>(
    appSession.canApproveChecklistReopen ? (this.mctAlerts?.pending_checklist_reopen_count ?? 0) : 0
  );

  pendingChecklistReopenItems = $derived<ChecklistReopenAlertItem[]>(
    appSession.canApproveChecklistReopen
      ? (this.mctAlerts?.pending_checklist_reopen_requests ?? [])
      : []
  );

  myChecklistReopenDecisions = $derived<ChecklistReopenAlertItem[]>(
    appSession.canApplyChecklists && !appSession.canApproveChecklistReopen
      ? (this.mctAlerts?.my_checklist_reopen_decisions ?? [])
      : []
  );

  unseenChecklistReopenDecisionsCount = $derived<number>(
    appSession.canApplyChecklists && !appSession.canApproveChecklistReopen
      ? (this.mctAlerts?.unseen_checklist_reopen_decisions_count ?? 0)
      : 0
  );

  checklistsNavBadgeCount = $derived<number>(
    appSession.canApproveChecklistReopen
      ? this.pendingChecklistReopenCount
      : this.unseenChecklistReopenDecisionsCount
  );

  totalBellAlertsCount = $derived<number>(
    this.activeReprogrammedAlertsCount +
      this.pendingOutsideEnseCount +
      this.unseenOutsideDecisionsCount +
      this.pendingChecklistReopenCount +
      this.unseenChecklistReopenDecisionsCount
  );

  snoozeRemainingMinutes = $derived<number>(
    this.reprogramSnoozeUntil > this.alertClockTick
      ? Math.max(1, Math.ceil((this.reprogramSnoozeUntil - this.alertClockTick) / 60000))
      : 0
  );

  constructor() {
    appSession.registerSessionResetHook((clearStorage) => this.reset(clearStorage));
    appSession.registerOrderVersionLookup((id) => {
      const match = [
        ...(this.mctAlerts?.pending_outside_ense_requests ?? []),
        ...(this.mctAlerts?.my_outside_ense_decisions ?? []),
      ].find((r) => r.work_order_id === id);
      return typeof match?.work_order_version === 'number' &&
        Number.isFinite(match.work_order_version) &&
        match.work_order_version > 0
        ? match.work_order_version
        : undefined;
    });
    onDomainEvent('mctAlerts:reload', () => {
      void this.loadMctAlerts();
    });
    onDomainEvent('catalogs:slaChanged', () => {
      this.evaluateReprogramReminderTrigger();
    });
  }

  initFromStorage(): void {
    if (typeof localStorage === 'undefined') return;
    const savedMuted = localStorage.getItem(SOUND_MUTE_STORAGE_KEY);
    if (savedMuted !== null) this.isAlertsSoundMuted = savedMuted === 'true';
    const savedSnooze = localStorage.getItem(SNOOZE_STORAGE_KEY);
    if (savedSnooze) {
      const parsedSnooze = parseInt(savedSnooze, 10);
      if (!isNaN(parsedSnooze)) this.reprogramSnoozeUntil = parsedSnooze;
    }
  }

  reset(clearStorage = false): void {
    this.mctAlertsController?.abort();
    this.mctAlertsController = null;
    this.mctAlertsInFlight = null;
    this.mctAlertsInFlightKey = '';
    this.mctAlertsSeq += 1;
    this.mctAlertsLoading = false;
    this.mctAlerts = null;
    this.notifiedPendingOutsideIds.clear();
    this.notifiedOutsideDecisionIds.clear();
    this.notifiedPendingChecklistReopenKeys.clear();
    this.notifiedChecklistDecisionKeys.clear();
    if (clearStorage && typeof localStorage !== 'undefined') {
      try {
        localStorage.removeItem(SNOOZE_STORAGE_KEY);
        localStorage.removeItem(SOUND_MUTE_STORAGE_KEY);
      } catch {
        // ignore storage errors
      }
      this.reprogramSnoozeUntil = 0;
    }
  }

  setReprogramSnooze(minutes: number): void {
    const until = Date.now() + Math.max(1, minutes) * 60_000;
    this.reprogramSnoozeUntil = until;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(SNOOZE_STORAGE_KEY, String(until));
    }
  }

  toggleAlertsSoundMute = (): void => {
    this.isAlertsSoundMuted = !this.isAlertsSoundMuted;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(SOUND_MUTE_STORAGE_KEY, this.isAlertsSoundMuted ? 'true' : 'false');
    }
  };

  evaluateReprogramReminderTrigger = (suppressToast = false): void => {
    this.alertClockTick = Date.now();
    const sla = catalogsStore.slaSettings;
    if (!sla.reprogram_alert_enabled) return;

    const now = new Date(this.alertClockTick);
    const nowMins = now.getHours() * 60 + now.getMinutes();
    const windowActive = nowMins >= parseMinutesHHMM(sla.reprogram_alert_time);
    const dueCount = this.mctAlerts?.due_or_overdue_today?.length ?? 0;
    const tomorrowCount = windowActive ? (this.mctAlerts?.preventive_tomorrow?.length ?? 0) : 0;
    const totalActive = dueCount + tomorrowCount;

    if (totalActive === 0) {
      if (this.reprogramSnoozeUntil !== 0) {
        this.reprogramSnoozeUntil = 0;
        if (typeof localStorage !== 'undefined') {
          localStorage.removeItem(SNOOZE_STORAGE_KEY);
        }
      }
      return;
    }

    if (this.alertClockTick >= this.reprogramSnoozeUntil) {
      const intervalMins = Math.max(5, Number(sla.reprogram_reminder_minutes || 40));
      this.setReprogramSnooze(intervalMins);

      if (suppressToast || appSession.isAlertsBellOpen) return;

      if (sla.reprogram_sound_enabled && !this.isAlertsSoundMuted) {
        playAlertChime();
      }

      const parts: string[] = [];
      if (tomorrowCount > 0) parts.push(`${tomorrowCount} reprogramada(s) para mañana`);
      if (dueCount > 0) parts.push(`${dueCount} de hoy/vencida(s) por confirmar o asignar`);
      appSession.showNotification(
        `${parts.join(' • ')}. Se volverá a recordar en ${intervalMins} min si siguen pendientes.`,
        'info',
        'Recordatorio MCT: Reprogramaciones'
      );
    }
  };

  dismissAlertsTemporarily = (): void => {
    const intervalMins = Math.max(
      5,
      Number(catalogsStore.slaSettings.reprogram_reminder_minutes || 40)
    );
    this.setReprogramSnooze(intervalMins);
    appSession.isAlertsBellOpen = false;
    appSession.showNotification(
      `Aviso pospuesto. Volverá a recordar en ${intervalMins} min si las órdenes reprogramadas siguen abiertas.`,
      'info',
      'Recordatorio Pospuesto'
    );
  };

  loadMctAlerts = async (opts?: { isBackgroundPoll?: boolean; suppressToasts?: boolean }): Promise<void> => {
    if (!appSession.health?.database?.connected || !appSession.currentUser) return;
    if (!appSession.canAccessNotificationCenter) {
      this.mctAlerts = null;
      return;
    }
    const basesSorted = Array.from(appSession.selectedBases).sort().join(',');
    const requestKey = `${appSession.sessionGeneration}:${appSession.baseFilterMode}:${basesSorted}`;
    if (this.mctAlertsInFlight && this.mctAlertsInFlightKey === requestKey) {
      return this.mctAlertsInFlight;
    }

    this.mctAlertsController?.abort();
    const controller = new AbortController();
    this.mctAlertsController = controller;
    const seq = ++this.mctAlertsSeq;
    const startGen = appSession.sessionGeneration;
    this.mctAlertsLoading = true;

    let runPromise: Promise<void>;
    runPromise = (async () => {
      try {
        const nextAlerts = await fetchMctAlerts(
          {
            bases: appSession.selectedBases.size > 0 ? Array.from(appSession.selectedBases) : undefined,
            baseMode: appSession.selectedBases.size > 0 ? appSession.baseFilterMode : undefined,
            referenceDate: getLocalTodayYYYYMMDD(),
          },
          { signal: controller.signal, isBackgroundPoll: opts?.isBackgroundPoll }
        );
        if (seq !== this.mctAlertsSeq || appSession.sessionGeneration !== startGen) {
          return;
        }
        this.mctAlerts = nextAlerts;
        const hideToasts = Boolean(opts?.suppressToasts || appSession.isAlertsBellOpen);
        this.evaluateReprogramReminderTrigger(hideToasts);

        if (
          appSession.canMoveOutOfEnse &&
          Array.isArray(nextAlerts.pending_outside_ense_requests)
        ) {
          const newlyPending = nextAlerts.pending_outside_ense_requests.filter(
            (item) => !this.notifiedPendingOutsideIds.has(item.id)
          );
          for (const item of nextAlerts.pending_outside_ense_requests) {
            this.notifiedPendingOutsideIds.add(item.id);
          }
          if (newlyPending.length > 0 && !hideToasts) {
            if (catalogsStore.slaSettings.reprogram_sound_enabled && !this.isAlertsSoundMuted) {
              playAlertChime();
            }
            const msg =
              newlyPending.length === 1
                ? `${newlyPending[0].requested_by_name} solicitó mover la OT #${newlyPending[0].customer_code} a Fuera de Área. Revísala en Ingestión y Solicitudes.`
                : `Tienes ${newlyPending.length} solicitud(es) pendiente(s) de traslado Fuera de Área por revisar en Ingestión y Solicitudes.`;
            appSession.showNotification(msg, 'warning', 'Solicitud Fuera de Área');
          }
        }

        if (
          Array.isArray(nextAlerts.my_outside_ense_decisions) &&
          nextAlerts.my_outside_ense_decisions.length > 0
        ) {
          const newDecisions = nextAlerts.my_outside_ense_decisions.filter(
            (item) => !this.notifiedOutsideDecisionIds.has(item.id)
          );
          for (const item of nextAlerts.my_outside_ense_decisions) {
            this.notifiedOutsideDecisionIds.add(item.id);
          }
          if (newDecisions.length > 0 && !hideToasts) {
            const rejected = newDecisions.filter((d) => d.status === 'REJECTED');
            const approved = newDecisions.filter((d) => d.status === 'APPROVED');
            if (rejected.length > 0) {
              const msg =
                rejected.length === 1
                  ? `Solicitud rechazada para OT #${rejected[0].customer_code}: "${rejected[0].review_note || 'Debe mantenerse en Mesa de Control'}". La orden continúa en tu cuadro.`
                  : `Se rechazaron ${rejected.length} solicitud(es) Fuera de Área. Las órdenes permanecen en tu cuadro operativo.`;
              appSession.showNotification(msg, 'warning', 'Solicitud Fuera de Área Rechazada');
            }
            if (approved.length > 0) {
              const msg =
                approved.length === 1
                  ? `Solicitud aprobada para OT #${approved[0].customer_code}. Fue movida a Fuera de Área.`
                  : `Se aprobaron ${approved.length} solicitud(es) y sus órdenes pasaron a Fuera de Área.`;
              appSession.showNotification(msg, 'success', 'Solicitud Fuera de Área Aprobada');
            }
            if (appSession.activeView === 'orders') {
              emitDomainEvent('orders:reload');
            }
            if (appSession.activeView === 'import') {
              emitDomainEvent('outsideRequests:reload', undefined);
            }
          }
        }

        if (
          appSession.canApproveChecklistReopen &&
          Array.isArray(nextAlerts.pending_checklist_reopen_requests)
        ) {
          const makePendingKey = (it: ChecklistReopenAlertItem) =>
            `${it.id}:${it.reopen_requested_at ?? it.version}`;
          const newlyPendingReopen = nextAlerts.pending_checklist_reopen_requests.filter(
            (item) => !this.notifiedPendingChecklistReopenKeys.has(makePendingKey(item))
          );
          for (const item of nextAlerts.pending_checklist_reopen_requests) {
            this.notifiedPendingChecklistReopenKeys.add(makePendingKey(item));
          }
          if (newlyPendingReopen.length > 0 && !hideToasts) {
            if (catalogsStore.slaSettings.reprogram_sound_enabled && !this.isAlertsSoundMuted) {
              playAlertChime();
            }
            const first = newlyPendingReopen[0];
            const msg =
              newlyPendingReopen.length === 1
                ? `${first.reopen_requested_by_name || 'Un supervisor'} solicitó reabrir la auditoría de ${first.technician_name} (${first.template_name}).`
                : `Tienes ${newlyPendingReopen.length} solicitudes pendientes de reapertura en Checklists.`;
            appSession.showNotification(msg, 'warning', 'Solicitud de Reapertura');
            if (appSession.activeView === 'checklists') {
              emitDomainEvent('checklists:reload');
            }
          }
        }

        if (
          appSession.canApplyChecklists &&
          !appSession.canApproveChecklistReopen &&
          Array.isArray(nextAlerts.my_checklist_reopen_decisions) &&
          nextAlerts.my_checklist_reopen_decisions.length > 0
        ) {
          const makeDecKey = (it: ChecklistReopenAlertItem) =>
            `${it.id}:${it.reopen_reviewed_at ?? it.reopen_request_status}`;
          const newChkDecisions = nextAlerts.my_checklist_reopen_decisions.filter(
            (item) => !this.notifiedChecklistDecisionKeys.has(makeDecKey(item))
          );
          for (const item of nextAlerts.my_checklist_reopen_decisions) {
            this.notifiedChecklistDecisionKeys.add(makeDecKey(item));
          }
          if (newChkDecisions.length > 0 && !hideToasts) {
            const approved = newChkDecisions.filter((d) => d.reopen_request_status === 'APROBADA');
            const rejected = newChkDecisions.filter((d) => d.reopen_request_status === 'RECHAZADA');
            if (approved.length > 0) {
              const msg =
                approved.length === 1
                  ? `Reapertura aprobada para ${approved[0].technician_name} (${approved[0].template_name}). Ya puedes editar o adjuntar fotos.`
                  : `Se aprobaron ${approved.length} solicitudes de reapertura en Checklists.`;
              appSession.showNotification(msg, 'success', 'Reapertura Aprobada');
            }
            if (rejected.length > 0) {
              const msg =
                rejected.length === 1
                  ? `Solicitud de reapertura rechazada para ${rejected[0].technician_name}${rejected[0].reopen_review_note ? `: "${rejected[0].reopen_review_note}"` : ''}.`
                  : `Se rechazaron ${rejected.length} solicitudes de reapertura en Checklists.`;
              appSession.showNotification(msg, 'warning', 'Reapertura Rechazada');
            }
            if (appSession.activeView === 'checklists') {
              emitDomainEvent('checklists:reload');
            }
          }
        }
      } catch (e: any) {
        if (e?.isAborted || seq !== this.mctAlertsSeq || appSession.sessionGeneration !== startGen) {
          return;
        }
        console.error('Error consultando alertas MCT:', e);
      } finally {
        if (this.mctAlertsController === controller) {
          this.mctAlertsController = null;
          if (seq === this.mctAlertsSeq) {
            this.mctAlertsLoading = false;
          }
          this.mctAlertsInFlight = null;
          this.mctAlertsInFlightKey = '';
        }
      }
    })();

    this.mctAlertsInFlight = runPromise;
    this.mctAlertsInFlightKey = requestKey;
    return runPromise;
  };

  openAlertOrderDetail = (item: MctReprogrammedAlertItem): void => {
    appSession.isAlertsBellOpen = false;
    appSession.activeView = 'orders';
    if (typeof window !== 'undefined') window.location.hash = '#orders';
    emitDomainEvent('order:openById', {
      orderId: item.id,
      customerCode: item.customer_code,
    });
  };

  openChecklistReopenItem = (item: ChecklistReopenAlertItem): void => {
    appSession.isAlertsBellOpen = false;
    appSession.pendingOpenChecklistInspectionId = item.id;
    appSession.activeView = 'checklists';
    appSession.checklistSubtab = 'history';
    appSession.isChecklistsExpanded = true;
    if (typeof window !== 'undefined') window.location.hash = '#checklists';
    emitDomainEvent('checklist:openInspection', { inspectionId: item.id });
  };

  openPendingChecklistReopensQueue = (): void => {
    appSession.isAlertsBellOpen = false;
    appSession.pendingChecklistWorkflowFilter = 'PENDIENTE_REAPERTURA';
    appSession.activeView = 'checklists';
    appSession.checklistSubtab = 'history';
    appSession.isChecklistsExpanded = true;
    if (typeof window !== 'undefined') window.location.hash = '#checklists';
    emitDomainEvent('checklist:filterPendingReopen');
  };

  acknowledgeChecklistDecisions = async (requestIds?: string[]): Promise<void> => {
    const startGen = appSession.sessionGeneration;
    try {
      await acknowledgeChecklistReopenDecisions(requestIds);
      if (startGen !== appSession.sessionGeneration) return;
      await this.loadMctAlerts();
    } catch (e: any) {
      if (startGen !== appSession.sessionGeneration) return;
      appSession.showNotification(
        e?.message || 'No se pudo marcar la notificación de reapertura como leída.',
        'error',
        'Error'
      );
    }
  };
}

export const alertsStore = new AlertsStore();
