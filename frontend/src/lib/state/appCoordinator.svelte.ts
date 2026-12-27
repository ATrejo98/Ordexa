import {
  clearLegacyStoredAuthTokens,
  fetchBootstrapStatus,
  fetchCurrentUser,
  fetchOrderById,
  fetchOrderLogs,
  fetchOrderLogsSummary,
  checkHealth,
  setActivitySyncHandler,
  setUnauthorizedHandler,
  notifyAuthSync,
} from '../api';
import type { OutsideEnseRequestItem, WorkOrder } from '../types';
import { alertsStore } from './alertsStore.svelte';
import { appSession, parseHashView } from './appSession.svelte';
import { catalogsStore } from './catalogsStore.svelte';
import { dashboardStore } from './dashboardStore.svelte';
import {
  diffOrderSnapshots,
  emitDomainEvent,
  onDomainEvent,
  summarizeOrderSnapshot,
  type ConflictReviewScope,
  type OrderSnapshotSummary,
} from './domainEvents';
import { importStore } from './importStore.svelte';
import { ordersStore } from './ordersStore.svelte';

export class AppCoordinator {
  private initialized = false;

  init(): void {
    if (this.initialized) return;
    this.initialized = true;

    alertsStore.initFromStorage();
    ordersStore.initFromStorage();

    appSession.setBootSystemHealthHook(async () => {
      await this.loadSystemHealth();
    });

    appSession.setConflictHandler({
      inferScope: () => this.inferConflictScope(),
      refreshAfterConflict: (scope, isPreconditionMissing) =>
        this.refreshCurrentViewsAfterConflict(scope, isPreconditionMissing),
    });

    onDomainEvent('baseScope:changed', () => {
      this.syncViewsAfterBaseFilterChange();
    });
  }

  private inferConflictScope(): ConflictReviewScope | null {
    if (appSession.deleteModalOpen) return 'delete';
    if (dashboardStore.warrantyNoteModal) return 'warranty';
    if (importStore.isReviewOutsideModalOpen) return 'review_outside';
    if (ordersStore.isExcludeModalOpen) return 'exclude';
    if (ordersStore.isBatchUnassignModalOpen) return 'batch_unassign';
    if (ordersStore.isBatchScheduleModalOpen) return 'batch_schedule';
    if (ordersStore.rescheduleOrder) return 'reschedule';
    if (ordersStore.detailedOrder) return 'drawer';
    return null;
  }

  private async refreshCurrentViewsAfterConflict(
    scope?: ConflictReviewScope | null,
    isPreconditionMissing = false
  ): Promise<void> {
    try {
      const openDetailId = ordersStore.detailedOrder?.id ?? null;
      const openRescheduleId = ordersStore.rescheduleOrder?.id ?? null;
      const openWarrantyOrderId = dashboardStore.warrantyNoteModal?.orderId ?? null;
      const prevExcludedCount = ordersStore.excludedScopeCount;
      const prevExcludedHash = ordersStore.excludedSnapshotHash;

      const watchedSingleId =
        scope === 'reschedule'
          ? openRescheduleId
          : scope === 'warranty'
            ? openWarrantyOrderId
            : scope === 'drawer'
              ? openDetailId
              : null;

      const knownWatched = watchedSingleId
        ? ordersStore.findKnownOrderById(watchedSingleId)
        : undefined;
      const prevSingleSnap = knownWatched
        ? summarizeOrderSnapshot(knownWatched, catalogsStore.priorityConfigs)
        : null;

      const batchWatchIds =
        scope === 'exclude'
          ? [...ordersStore.excludeOrderIds]
          : scope === 'batch_schedule' || scope === 'batch_unassign' || scope === 'delete'
            ? Array.from(ordersStore.selectedOrderIds)
            : [];
      const prevBatchVersions: Record<string, number> = {};
      if (scope === 'exclude') {
        Object.assign(prevBatchVersions, ordersStore.excludeExpectedVersions);
      } else if (scope === 'batch_schedule' || scope === 'batch_unassign') {
        Object.assign(prevBatchVersions, ordersStore.batchExpectedVersions);
      }
      for (const id of batchWatchIds) {
        if (prevBatchVersions[id] === undefined) {
          const v = ordersStore.getKnownOrderVersion(id);
          if (v !== undefined) prevBatchVersions[id] = v;
        }
      }
      const prevBatchSnaps = new Map<string, OrderSnapshotSummary>();
      for (const id of batchWatchIds.slice(0, 20)) {
        const known = ordersStore.findKnownOrderById(id);
        if (known) {
          prevBatchSnaps.set(id, summarizeOrderSnapshot(known, catalogsStore.priorityConfigs));
        }
      }

      const prevOutsideById = new Map<
        string,
        { status: string; orderVersion?: number; code?: string }
      >();
      if (scope === 'review_outside') {
        for (const reqId of importStore.reviewOutsideTargetIds) {
          const snap = importStore.reviewOutsideSnapshotById[reqId];
          if (snap) {
            prevOutsideById.set(reqId, snap);
          } else {
            const allReqs = [
              ...alertsStore.pendingOutsideEnseItems,
              ...alertsStore.myOutsideEnseDecisions,
              ...(importStore.outsideEnseRequestsData?.requests ?? []),
            ];
            const found = allReqs.find((r) => r.id === reqId);
            if (found) {
              prevOutsideById.set(reqId, {
                status: found.status,
                orderVersion: found.work_order_version,
                code: found.customer_code,
              });
            }
          }
        }
      }

      let refreshedWatchedOrder: WorkOrder | null = null;
      let watchedOrderMissing = false;
      let refreshedBatchVersions: Record<string, number> = {};

      const tasks: Promise<any>[] = [
        ...(appSession.canViewOrders ? [ordersStore.loadOrders()] : []),
        catalogsStore.loadTechnicians(),
        catalogsStore.loadStatuses(),
        ...(appSession.canViewOrders || appSession.canMoveOutOfEnse || appSession.canViewImport
          ? [alertsStore.loadMctAlerts()]
          : []),
      ];
      if (batchWatchIds.length > 0) {
        tasks.push(
          ordersStore
            .refreshSelectedOrderVersions(batchWatchIds)
            .then((map) => {
              refreshedBatchVersions = map;
            })
            .catch(() => {})
        );
      }
      if (appSession.activeView === 'dashboard') {
        tasks.push(dashboardStore.loadAllDashboardData());
      }
      if (
        (appSession.canViewDashRecurrence || appSession.canViewDashWarranties) &&
        dashboardStore.recurrenceData
      ) {
        tasks.push(dashboardStore.loadDashboardCustomerRecurrence());
      }
      if (dashboardStore.techProdData) {
        tasks.push(dashboardStore.loadDashboardTechniciansProductivity());
      }
      if (
        importStore.outsideEnseRequestsData ||
        (appSession.activeView === 'import' && importStore.activeImportSubtab === 'outside_requests') ||
        scope === 'review_outside'
      ) {
        tasks.push(importStore.loadOutsideEnseRequests());
      }
      if (openDetailId) {
        tasks.push(
          fetchOrderById(openDetailId)
            .then((fresh) => {
              if (ordersStore.detailedOrder?.id === openDetailId) {
                ordersStore.detailedOrder = fresh;
              }
              if (watchedSingleId === openDetailId) refreshedWatchedOrder = fresh;
            })
            .catch((e: any) => {
              if (e?.status === 404) {
                if (ordersStore.detailedOrder?.id === openDetailId) {
                  ordersStore.detailedOrder = null;
                }
                if (watchedSingleId === openDetailId) watchedOrderMissing = true;
              }
            }),
          appSession.canViewOrders
            ? fetchOrderLogs(openDetailId)
                .then((logs) => {
                  if (ordersStore.detailedOrder?.id === openDetailId) {
                    ordersStore.orderLogs = logs;
                    ordersStore.orderLogsSummary = null;
                  }
                })
                .catch(() => {})
            : fetchOrderLogsSummary(openDetailId)
                .then((summary) => {
                  if (ordersStore.detailedOrder?.id === openDetailId) {
                    ordersStore.orderLogs = [];
                    ordersStore.orderLogsSummary = summary;
                  }
                })
                .catch(() => {})
        );
      }
      if (openRescheduleId && openRescheduleId !== openDetailId) {
        tasks.push(
          fetchOrderById(openRescheduleId)
            .then((fresh) => {
              if (ordersStore.rescheduleOrder?.id === openRescheduleId) {
                ordersStore.rescheduleOrder = fresh;
              }
              if (watchedSingleId === openRescheduleId) refreshedWatchedOrder = fresh;
            })
            .catch((e: any) => {
              if (e?.status === 404) {
                if (ordersStore.rescheduleOrder?.id === openRescheduleId) {
                  ordersStore.rescheduleOrder = null;
                }
                if (watchedSingleId === openRescheduleId) watchedOrderMissing = true;
              }
            })
        );
      } else if (openRescheduleId && openRescheduleId === openDetailId) {
        if (watchedSingleId === openRescheduleId && !refreshedWatchedOrder) {
          tasks.push(
            fetchOrderById(openRescheduleId)
              .then((fresh) => {
                if (ordersStore.rescheduleOrder?.id === openRescheduleId) {
                  ordersStore.rescheduleOrder = fresh;
                }
                refreshedWatchedOrder = fresh;
              })
              .catch(() => {})
          );
        }
      }
      if (
        openWarrantyOrderId &&
        openWarrantyOrderId !== openDetailId &&
        openWarrantyOrderId !== openRescheduleId
      ) {
        tasks.push(
          fetchOrderById(openWarrantyOrderId)
            .then((fresh) => {
              if (watchedSingleId === openWarrantyOrderId) refreshedWatchedOrder = fresh;
            })
            .catch((e: any) => {
              if (e?.status === 404 && watchedSingleId === openWarrantyOrderId) {
                watchedOrderMissing = true;
              }
            })
        );
      }

      await Promise.allSettled(tasks);
      if (openDetailId && openRescheduleId === openDetailId && ordersStore.detailedOrder) {
        ordersStore.rescheduleOrder = ordersStore.detailedOrder;
      }

      if (scope && appSession.activeConflictReview?.scope === scope) {
        const changes: string[] = [];
        let deletedRemotely = false;

        if (watchedSingleId) {
          if (watchedOrderMissing) {
            deletedRemotely = true;
            changes.push('La orden fue eliminada de la base de datos por otro usuario.');
          } else {
            const afterOrder =
              refreshedWatchedOrder ?? ordersStore.findKnownOrderById(watchedSingleId);
            if (prevSingleSnap && afterOrder) {
              changes.push(
                ...diffOrderSnapshots(
                  prevSingleSnap,
                  summarizeOrderSnapshot(afterOrder, catalogsStore.priorityConfigs)
                )
              );
            }
          }
        } else if (scope === 'review_outside') {
          const freshReqs = [
            ...alertsStore.pendingOutsideEnseItems,
            ...alertsStore.myOutsideEnseDecisions,
            ...(importStore.outsideEnseRequestsData?.requests ?? []),
          ];
          const refreshedById = new Map<string, OutsideEnseRequestItem>();
          for (const r of freshReqs) refreshedById.set(r.id, r);
          const nextExpected: Record<string, number> = {};
          const nextSnap: Record<
            string,
            { status: string; orderVersion?: number; code?: string }
          > = {};
          let hasNonPending = false;
          for (const reqId of importStore.reviewOutsideTargetIds) {
            const prev = prevOutsideById.get(reqId);
            const freshReq = refreshedById.get(reqId);
            if (!freshReq) {
              hasNonPending = true;
              changes.push(`Solicitud #${reqId.slice(0, 8)} ya no está disponible.`);
            } else {
              nextSnap[reqId] = {
                status: freshReq.status,
                orderVersion: freshReq.work_order_version,
                code: freshReq.customer_code,
              };
              if (typeof freshReq.work_order_version === 'number') {
                nextExpected[reqId] = freshReq.work_order_version;
              }
              if (prev && freshReq.status !== prev.status) {
                changes.push(`OT #${freshReq.customer_code}: solicitud pasó a ${freshReq.status}`);
              }
              if (freshReq.status !== 'PENDING') hasNonPending = true;
              if (
                prev &&
                typeof prev.orderVersion === 'number' &&
                freshReq.work_order_version !== prev.orderVersion
              ) {
                changes.push(
                  `OT #${freshReq.customer_code}: versión v${prev.orderVersion} → v${freshReq.work_order_version}`
                );
              }
            }
          }
          importStore.reviewOutsideExpectedVersions = nextExpected;
          importStore.reviewOutsideSnapshotById = nextSnap;
          if (hasNonPending && importStore.reviewOutsideTargetIds.length === 1) {
            deletedRemotely = true;
          }
        } else if (scope === 'delete' && appSession.deleteModalTitle.includes('Vaciar')) {
          if (prevExcludedCount !== ordersStore.excludedScopeCount) {
            changes.push(
              `Total en Fuera de Área: ${prevExcludedCount} → ${ordersStore.excludedScopeCount} órdenes`
            );
          } else if (prevExcludedHash && prevExcludedHash !== ordersStore.excludedSnapshotHash) {
            changes.push(
              `El conjunto o versión de órdenes en Fuera de Área cambió (${ordersStore.excludedScopeCount} OTs actuales).`
            );
          }
          if (ordersStore.excludedScopeCount === 0) {
            deletedRemotely = true;
            changes.push('Otro usuario ya vació todas las órdenes de Fuera de Área (0 restantes).');
          } else {
            appSession.deleteModalMessage = `Estado actualizado: existen ${ordersStore.excludedScopeCount} órdenes actualmente en Fuera de Área en tu alcance autorizado${ordersStore.countFueraEnse !== ordersStore.excludedScopeCount ? ` (${ordersStore.countFueraEnse} visibles con el filtro actual)` : ''}. Revisa y confirma antes de eliminarlas permanentemente.`;
          }
        } else if (batchWatchIds.length > 0) {
          let crossPageChangedCount = 0;
          let crossPageMissingCount = 0;
          const survivingBatchIds: string[] = [];
          for (const id of batchWatchIds) {
            const latestVer = refreshedBatchVersions[id] ?? ordersStore.getKnownOrderVersion(id);
            if (latestVer === undefined) {
              crossPageMissingCount += 1;
            } else {
              survivingBatchIds.push(id);
              const prevVer = prevBatchVersions[id];
              if (prevVer !== undefined && prevVer !== latestVer) {
                crossPageChangedCount += 1;
              }
            }
          }

          for (const [id, prevSnap] of prevBatchSnaps.entries()) {
            const fresh = ordersStore.orders.find((o) => o.id === id);
            if (!fresh && refreshedBatchVersions[id] === undefined) {
              changes.push(`OT #${prevSnap.code}: ya no existe en la base de datos.`);
            } else if (!fresh) {
              changes.push(
                `OT #${prevSnap.code}: cambió de pestaña o está en otra página (v${refreshedBatchVersions[id]}).`
              );
            } else {
              const d = diffOrderSnapshots(
                prevSnap,
                summarizeOrderSnapshot(fresh, catalogsStore.priorityConfigs)
              );
              if (d.length > 0) changes.push(`OT #${prevSnap.code}: ${d.join(' · ')}`);
            }
          }
          if (
            crossPageChangedCount > prevBatchSnaps.size ||
            (changes.length === 0 && crossPageChangedCount > 0)
          ) {
            changes.push(
              `${crossPageChangedCount} orden(es) del lote seleccionado fueron actualizadas por otro usuario; las versiones vigentes ya se recargaron.`
            );
          }
          if (crossPageMissingCount > 0) {
            changes.push(
              `${crossPageMissingCount} orden(es) del lote ya no existen y se retiraron de esta operación.`
            );
          }
          if (survivingBatchIds.length === 0) {
            deletedRemotely = true;
          }

          if (scope === 'exclude') {
            if (
              survivingBatchIds.length > 0 &&
              survivingBatchIds.length < ordersStore.excludeOrderIds.length
            ) {
              ordersStore.excludeOrderIds = survivingBatchIds;
            }
            ordersStore.excludeExpectedVersions =
              appSession.buildExpectedVersionsMap(ordersStore.excludeOrderIds) ?? {};
          } else if (scope === 'batch_schedule' || scope === 'batch_unassign') {
            ordersStore.batchExpectedVersions =
              appSession.buildExpectedVersionsMap(Array.from(ordersStore.selectedOrderIds)) ?? {};
          }
        }

        if (changes.length === 0) {
          changes.push(
            isPreconditionMissing
              ? 'Tu vista no tenía la versión vigente del servidor; los datos ya fueron recargados.'
              : 'Otro usuario actualizó el registro o su versión de concurrencia; los datos fueron recargados.'
          );
        }

        appSession.activeConflictReview = {
          ...appSession.activeConflictReview,
          changes,
          loadingDiff: false,
          deletedRemotely,
        };
      }
    } catch (refreshErr) {
      console.error('Error refrescando vistas tras conflicto 409:', refreshErr);
      if (scope && appSession.activeConflictReview?.scope === scope) {
        appSession.activeConflictReview = {
          ...appSession.activeConflictReview,
          loadingDiff: false,
          changes: ['No se pudo completar el comparativo automático; recarga los datos si tienes dudas.'],
        };
      }
    }
  }

  syncViewsAfterBaseFilterChange(): void {
    ordersStore.currentPage = 1;
    if (appSession.activeView === 'orders') {
      appSession.ordersStale = false;
      appSession.dashboardStale = true;
      void ordersStore.loadOrders();
    } else if (appSession.activeView === 'field_visibility') {
      appSession.ordersStale = true;
      appSession.dashboardStale = true;
      emitDomainEvent('fieldVisibility:reload');
    } else if (appSession.activeView === 'checklists') {
      appSession.ordersStale = true;
      appSession.dashboardStale = true;
      emitDomainEvent('checklists:reload');
    } else if (appSession.activeView === 'dashboard') {
      appSession.dashboardStale = false;
      appSession.ordersStale = true;
      void dashboardStore.loadAllDashboardData();
      void alertsStore.loadMctAlerts();
    } else {
      appSession.ordersStale = true;
      appSession.dashboardStale = true;
      void alertsStore.loadMctAlerts();
    }
  }

  handleHashChange = (): void => {
    const viewFromHash = parseHashView();
    if (viewFromHash && viewFromHash !== appSession.activeView) {
      if (!appSession.isViewAllowed(viewFromHash)) {
        const fallbackView = appSession.getFirstAllowedView();
        appSession.activeView = fallbackView;
        window.history.replaceState(null, '', `#${fallbackView}`);
        return;
      }
      appSession.activeView = viewFromHash;
      if (viewFromHash === 'orders' && appSession.canViewOrders && (ordersStore.orders.length === 0 || appSession.ordersStale)) {
        void ordersStore.loadOrders();
      } else if (
        viewFromHash === 'dashboard' &&
        (appSession.dashboardStale || !dashboardStore.generalStats)
      ) {
        void dashboardStore.loadAllDashboardData();
      } else if (viewFromHash === 'catalogs') {
        void catalogsStore.ensureGovernanceLoaded();
        void catalogsStore.ensureDashboardSettingsLoaded();
        void catalogsStore.ensureWarrantyRulesLoaded();
      }
    }
  };

  initAuthAndBoot = async (): Promise<void> => {
    this.init();
    clearLegacyStoredAuthTokens();
    setActivitySyncHandler(() => {
      appSession.markServerActivityTouched();
    });
    setUnauthorizedHandler((reason?: string) => {
      const hadActiveUser = appSession.currentUser !== null;
      appSession.currentUser = null;
      appSession.applyUserThemePreferences(null);
      appSession.clearAllSensitiveSessionState(true);
      appSession.authNeedsSetup = false;
      if (hadActiveUser) {
        appSession.sessionNotice =
          reason || 'Tu sesión expiró por seguridad. Inicia sesión nuevamente.';
        notifyAuthSync('logout');
      }
    });

    try {
      const [bootResult] = await Promise.allSettled([
        fetchBootstrapStatus(),
        appSession.loadActiveBranding(),
      ]);
      if (bootResult.status === 'rejected') {
        throw bootResult.reason;
      }
      const boot = bootResult.value;
      appSession.authNeedsSetup = boot.needs_setup;
      appSession.bootstrapRoleName = boot.bootstrap_role_name || 'Gerente de ENSE';

      if (!appSession.authNeedsSetup) {
        try {
          appSession.currentUser = await fetchCurrentUser({ silentAuthProbe: true });
          appSession.sessionNotice = null;
          appSession.resetActivityTracking();
          appSession.applyUserThemePreferences(appSession.currentUser);
          importStore.reset();
          if (!appSession.isViewAllowed(appSession.activeView)) {
            appSession.activeView = appSession.getFirstAllowedView();
          }
          if (!appSession.currentUser.must_change_password) {
            await this.loadSystemHealth();
          }
        } catch {
          clearLegacyStoredAuthTokens();
          appSession.currentUser = null;
          appSession.applyUserThemePreferences(null);
        }
      } else {
        appSession.currentUser = null;
        appSession.applyUserThemePreferences(null);
      }
    } catch (e: any) {
      appSession.errorMsg = e?.message || 'No se pudo verificar estado de autenticación';
    } finally {
      appSession.authChecked = true;
    }
  };

  loadSystemHealth = async (): Promise<void> => {
    appSession.healthLoading = true;
    appSession.errorMsg = null;
    try {
      appSession.health = await checkHealth();
      appSession.healthLoading = false;
      if (appSession.health.database.connected) {
        appSession.loadBaseFilterFromStorage();

        const isCatalogsGovInitial =
          appSession.activeView === 'catalogs' && appSession.canViewGovernance;
        const loadsOrdersInPhase1 =
          appSession.canViewOrders &&
          !(appSession.activeView === 'dashboard' && appSession.canViewDashboard) &&
          !(appSession.activeView === 'import' && (appSession.canViewImport || appSession.canMoveOutOfEnse)) &&
          !isCatalogsGovInitial;
        const viewLoader =
          appSession.activeView === 'dashboard' && appSession.canViewDashboard
            ? dashboardStore.loadAllDashboardData()
            : appSession.activeView === 'import' &&
                (appSession.canViewImport || appSession.canMoveOutOfEnse)
              ? Promise.allSettled([
                  importStore.loadLastSweep(),
                  importStore.loadSystemSweeps(),
                  importStore.loadOutsideEnseRequests(),
                ])
              : isCatalogsGovInitial
                ? Promise.allSettled([
                    catalogsStore.loadSystems(),
                    catalogsStore.ensureGovernanceLoaded(),
                  ])
                : appSession.canViewOrders
                  ? ordersStore.loadOrders()
                  : Promise.resolve();

        await Promise.allSettled([
          viewLoader,
          catalogsStore.loadBases(),
          catalogsStore.loadStatuses(),
          catalogsStore.loadTechnicians(),
          catalogsStore.loadOrderTypes(),
          catalogsStore.loadSectors(),
        ]);

        void Promise.allSettled([
          ...(isCatalogsGovInitial && appSession.canViewOrders ? [ordersStore.loadOrders()] : []),
          catalogsStore.loadCompanies(),
          catalogsStore.loadMctDailyAvailability(catalogsStore.mctAvailabilityDate, 'strip'),
          catalogsStore.loadSlaSettings(),
          catalogsStore.loadPriorities(),
          ...(!loadsOrdersInPhase1 && (appSession.canViewOrders || appSession.canMoveOutOfEnse || appSession.canViewImport)
            ? [alertsStore.loadMctAlerts()]
            : []),
          ...(isCatalogsGovInitial ? [] : [catalogsStore.loadSystems()]),
          catalogsStore.loadSubcategories(),
          ...(appSession.activeView === 'catalogs'
            ? [
                catalogsStore.ensureGovernanceLoaded(),
                catalogsStore.ensureDashboardSettingsLoaded(),
                catalogsStore.ensureWarrantyRulesLoaded(),
              ]
            : []),
          ...(appSession.activeView === 'import'
            ? []
            : [importStore.loadLastSweep(), importStore.loadSystemSweeps()]),
        ]);
      }
    } catch (e: any) {
      appSession.errorMsg = e.message || 'No se pudo conectar con el backend';
      appSession.health = null;
    } finally {
      appSession.healthLoading = false;
    }
  };
}

export const appCoordinator = new AppCoordinator();
