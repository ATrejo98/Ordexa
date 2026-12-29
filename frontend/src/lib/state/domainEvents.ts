import { formatIsoDate as formatDate } from '../dateFormat';
import type { PriorityConfig, WorkOrder } from '../types';

export type ConflictReviewScope =
  | 'drawer'
  | 'reschedule'
  | 'warranty'
  | 'batch_schedule'
  | 'batch_unassign'
  | 'exclude'
  | 'review_outside'
  | 'delete';

export interface OrderSnapshotSummary {
  code: string;
  version: number;
  tech: string;
  date: string;
  mct: string;
  priority: string;
  warranty: string;
  excluded: boolean;
  tab: string;
}

export interface ConflictReviewState {
  scope: ConflictReviewScope;
  message: string;
  changes: string[];
  loadingDiff: boolean;
  deletedRemotely: boolean;
  acknowledged: boolean;
}

export function summarizeOrderSnapshot(
  o: WorkOrder,
  priorityConfigs: readonly PriorityConfig[] = []
): OrderSnapshotSummary {
  return {
    code: o.customer_code || o.sequential || o.id.slice(0, 8),
    version: o.version ?? 1,
    tech: o.scheduled_technician_name || 'Sin técnico',
    date: o.scheduled_date ? formatDate(o.scheduled_date) : 'Sin fecha',
    mct: o.mct_status_name || o.mct_status_code || 'Sin etiqueta MCT',
    priority:
      priorityConfigs.find((p) => p.level === o.priority_level)?.name ||
      (o.priority_level ? `Nivel ${o.priority_level}` : 'Normal'),
    warranty: o.warranty_audit_status || 'SIN_REVISAR',
    excluded: Boolean(o.is_excluded_from_ense),
    tab: o.operational_category || o.jantrar_status_name || o.jireh_official_status || 'Sin estado',
  };
}

export function diffOrderSnapshots(
  before: OrderSnapshotSummary,
  after: OrderSnapshotSummary
): string[] {
  const diffs: string[] = [];
  if (before.version !== after.version) diffs.push(`Versión: v${before.version} → v${after.version}`);
  if (before.tech !== after.tech) diffs.push(`Técnico: ${before.tech} → ${after.tech}`);
  if (before.date !== after.date) diffs.push(`Fecha: ${before.date} → ${after.date}`);
  if (before.mct !== after.mct) diffs.push(`Etiqueta MCT: ${before.mct} → ${after.mct}`);
  if (before.priority !== after.priority) diffs.push(`Prioridad: ${before.priority} → ${after.priority}`);
  if (before.warranty !== after.warranty) diffs.push(`Auditoría garantía: ${before.warranty} → ${after.warranty}`);
  if (before.excluded !== after.excluded) {
    diffs.push(`Fuera de Área: ${before.excluded ? 'Sí' : 'No'} → ${after.excluded ? 'Sí' : 'No'}`);
  }
  if (before.tab !== after.tab) diffs.push(`Estado operativo: ${before.tab} → ${after.tab}`);
  return diffs;
}

export type DomainEventMap = {
  'orders:reload': undefined;
  'orders:stale': undefined;
  'dashboard:reload': undefined;
  'dashboard:stale': undefined;
  'dashboard:zonesReload': undefined;
  'dashboard:techProdReload': undefined;
  'mctAlerts:reload': undefined;
  'outsideRequests:reload': { status?: 'PENDING' | 'APPROVED' | 'REJECTED' | 'CANCELLED' | 'ALL' } | undefined;
  'order:openDetail': { order: WorkOrder };
  'order:openById': { orderId: string; customerCode?: string; sequential?: string | null };
  'order:openFromAlert': { workOrderId: string };
  'order:openFromSystemLog': { workOrderId?: string | null; customerCode?: string | null; orderSequential?: string | null };
  'orders:navigateTab': { targetTab: string };
  'orders:filterReprogrammed': undefined;
  'orders:filterCriticalSla': undefined;
  'dashboard:openZoneDrilldown': {
    zoneName: string;
    baseName: string;
    category?: string;
    statusScope?: 'ALL' | 'OPEN' | 'EXECUTED';
    mode: 'colonia' | 'sector';
    bypassPeriodFilter?: boolean;
  };
  'nav:goToStatusMappings': undefined;
  'nav:goToBranchMappings': undefined;
  'nav:openOutsideRequests': { status?: 'PENDING' | 'ALL' } | undefined;
  'catalogs:techniciansReload': undefined;
  'catalogs:statusesReload': undefined;
  'catalogs:sectorsReload': undefined;
  'catalogs:coloniasReload': undefined;
  'catalogs:warrantyRulesReload': undefined;
  'catalogs:slaChanged': undefined;
  'catalogs:warrantyRulesChanged': undefined;
  'catalogs:companyRulesSaved': undefined;
  'dashboard:categoriesReload': undefined;
  'order:warrantyUpdated': {
    orderId: string;
    warranty_audit_status: string | null;
    warranty_audit_notes: string | null;
    warranty_audited_at: string | null;
    version: number;
  };
  'baseScope:changed': { activeView: string };
  'fieldVisibility:reload': undefined;
  'checklists:reload': undefined;
  'checklist:openInspection': { inspectionId: string };
  'checklist:filterPendingReopen': undefined;
  'accessControl:reload': undefined;
  'backup:restored': {
    restoreConfig: boolean;
    restoreUsers: boolean;
    restoreOrders: boolean;
    restoreChecklists: boolean;
  };
};

type Listener<K extends keyof DomainEventMap> = (payload: DomainEventMap[K]) => void;

const listeners = new Map<keyof DomainEventMap, Set<Listener<any>>>();
const CROSS_TAB_CHANNEL_NAME = 'ordexa_domain_sync_v1';
const CROSS_TAB_STORAGE_KEY = 'jantrar-domain-sync';
const TAB_INSTANCE_ID = `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;

export type CrossTabSyncEvent =
  | 'orders:reload'
  | 'checklists:reload'
  | 'mctAlerts:reload'
  | 'fieldVisibility:reload'
  | 'accessControl:reload'
  | 'backup:restored';

interface CrossTabEnvelope {
  event: CrossTabSyncEvent;
  payload: unknown;
  tabId: string;
  userId?: string | null;
  ts: number;
}

export function onDomainEvent<K extends keyof DomainEventMap>(
  event: K,
  fn: Listener<K>
): () => void {
  let set = listeners.get(event);
  if (!set) {
    set = new Set();
    listeners.set(event, set);
  }
  set.add(fn);
  return () => {
    set?.delete(fn);
  };
}

export function emitDomainEvent<K extends keyof DomainEventMap>(
  event: K,
  ...args: DomainEventMap[K] extends undefined ? [] : [payload: DomainEventMap[K]]
): void {
  const set = listeners.get(event);
  if (!set || set.size === 0) return;
  const payload = args[0] as DomainEventMap[K];
  for (const fn of Array.from(set)) {
    fn(payload);
  }
}

export function broadcastCrossTabDomainEvent<K extends CrossTabSyncEvent>(
  event: K,
  payload?: DomainEventMap[K],
  userId?: string | null
): void {
  if (typeof window === 'undefined') return;
  const envelope: CrossTabEnvelope = {
    event,
    payload: payload ?? null,
    tabId: TAB_INSTANCE_ID,
    userId: userId ?? null,
    ts: Date.now(),
  };

  let sentViaBc = false;
  if (typeof BroadcastChannel !== 'undefined') {
    try {
      const ch = new BroadcastChannel(CROSS_TAB_CHANNEL_NAME);
      ch.postMessage(envelope);
      ch.close();
      sentViaBc = true;
    } catch {
      // fallback a storage abajo
    }
  }

  if (!sentViaBc && typeof localStorage !== 'undefined') {
    try {
      localStorage.setItem(CROSS_TAB_STORAGE_KEY, JSON.stringify(envelope));
    } catch {
      // ignore storage quota errors
    }
  }
}

export function subscribeCrossTabDomainEvents(
  handler: (msg: { event: CrossTabSyncEvent; payload: unknown; userId?: string | null }) => void
): () => void {
  if (typeof window === 'undefined') return () => {};

  const dispatchIfForeign = (raw: unknown) => {
    if (!raw || typeof raw !== 'object') return;
    const msg = raw as Partial<CrossTabEnvelope>;
    if (!msg.event || msg.tabId === TAB_INSTANCE_ID) return;
    handler({ event: msg.event, payload: msg.payload ?? null, userId: msg.userId ?? null });
  };

  let bc: BroadcastChannel | null = null;
  if (typeof BroadcastChannel !== 'undefined') {
    try {
      bc = new BroadcastChannel(CROSS_TAB_CHANNEL_NAME);
      bc.onmessage = (ev) => dispatchIfForeign(ev.data);
    } catch {
      bc = null;
    }
  }

  const onStorage = (ev: StorageEvent) => {
    if (ev.key !== CROSS_TAB_STORAGE_KEY || !ev.newValue) return;
    try {
      dispatchIfForeign(JSON.parse(ev.newValue));
    } catch {
      // ignore malformed payload
    }
  };
  window.addEventListener('storage', onStorage);

  return () => {
    window.removeEventListener('storage', onStorage);
    if (bc) {
      try {
        bc.close();
      } catch {
        // ignore
      }
    }
  };
}
