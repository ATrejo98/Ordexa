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
};

type Listener<K extends keyof DomainEventMap> = (payload: DomainEventMap[K]) => void;

const listeners = new Map<keyof DomainEventMap, Set<Listener<any>>>();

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
