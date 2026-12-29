import {
  addOrderLog,
  batchDeleteOrders,
  batchExcludeFromEnse,
  batchScheduleOrders,
  batchUnassignOrders,
  batchUpdateOrdersPriority,
  createOutsideEnseRequests,
  deleteAllExcludedOrders,
  deleteOrder,
  fetchOrderById,
  fetchOrderLogs,
  fetchOrderLogsSummary,
  fetchOrders,
  fetchOrderVersions,
  isIgnorableSessionOrAbortError,
  updateOrderMctStatus,
  updateOrderPriority,
} from '../api';
import { formatIsoDate as formatDate } from '../dateFormat';
import type { FilterOption } from '../SmartFilterDropdown.svelte';
import type { TransferProgressState } from '../ThemedTransferProgress.svelte';
import {
  classifyOrderLogCategory,
  formatShortName,
  mergeSelectedOrderVersions,
  resolvePriorityMeta,
  runChunkedOrderTransfer,
} from '../uiHelpers';
import type {
  ContractorQuotaGroup,
  MctTrackingStatus,
  OrderLogsSummary,
  OrderTab,
  SystemActivityLogItem,
  TechnicianDailyAvailability,
  WorkOrder,
  WorkOrderLog,
} from '../types';
import { appSession } from './appSession.svelte';
import { catalogsStore } from './catalogsStore.svelte';
import { emitDomainEvent, onDomainEvent } from './domainEvents';

export type SearchScope = 'all' | 'notes' | 'reason' | 'plan' | 'equipment';

export interface PendingAssignData {
  order: WorkOrder;
  techId: string;
  techName: string;
  previousTechId: string;
  minDate: string;
}

export const ORDER_SCOPE_OPTIONS: {
  id: SearchScope;
  label: string;
  badge: string;
  description: string;
  placeholder: string;
}[] = [
  {
    id: 'all',
    label: 'Todo (General)',
    badge: 'Todo',
    description: 'Código, cliente, barrio, técnico, etc.',
    placeholder: 'Buscar por Código, Cliente, Barrio, Observaciones, Motivo, Técnico...',
  },
  {
    id: 'notes',
    label: 'Solo Observaciones',
    badge: 'Observaciones',
    description: 'Buscar texto dentro de notas de origen de la OT',
    placeholder: 'Buscar texto específico en Observaciones de la OT...',
  },
  {
    id: 'reason',
    label: 'Solo Motivo',
    badge: 'Motivo',
    description: 'Buscar por motivo o subtipo de orden',
    placeholder: 'Buscar específicamente por Motivo de Orden...',
  },
  {
    id: 'plan',
    label: 'Solo Plan',
    badge: 'Plan',
    description: 'Buscar por plan de servicio contratado',
    placeholder: 'Buscar específicamente por Plan de Servicio...',
  },
  {
    id: 'equipment',
    label: 'Solo Equipo / NAP / Poste',
    badge: 'NAP / Equipo',
    description: 'Buscar en NAP, poste, serie o equipo',
    placeholder: 'Buscar por NAP, Poste o Serie de Equipo...',
  },
];

function getInitialOrdersTab(): OrderTab {
  if (typeof window !== 'undefined') {
    const saved = localStorage.getItem('jantrar-orders-tab') as OrderTab | null;
    const validTabs: OrderTab[] = [
      'todas',
      'pendientes',
      'programadas',
      'finalizadas',
      'anuladas',
      'fuera_ense',
    ];
    if (saved && validTabs.includes(saved)) {
      return saved;
    }
  }
  return 'todas';
}

export class OrdersStore {
  // === FILTERS & SEARCH ===
  searchQuery = $state<string>('');
  selectedStatusFilter = $state<string>('TODAS');
  selectedTechnicianFilter = $state<string>('TODOS');
  sortField = $state<'antiquity' | 'date' | 'none'>('none');
  sortDirection = $state<'asc' | 'desc'>('desc');

  selectedOrderTypes = $state<Set<string>>(new Set());
  orderTypeFilterMode = $state<'include' | 'exclude'>('include');
  selectedTechnicians = $state<Set<string>>(new Set());
  technicianFilterMode = $state<'include' | 'exclude'>('include');
  selectedCompanies = $state<Set<string>>(new Set());
  companyFilterMode = $state<'include' | 'exclude'>('include');
  selectedSectors = $state<Set<string>>(new Set());
  sectorFilterMode = $state<'include' | 'exclude'>('include');
  selectedMctStatuses = $state<Set<string>>(new Set());
  mctStatusFilterMode = $state<'include' | 'exclude'>('include');
  selectedAntiquities = $state<Set<string>>(new Set());
  antiquityFilterMode = $state<'include' | 'exclude'>('include');
  selectedPriorities = $state<Set<string>>(new Set());
  priorityFilterMode = $state<'include' | 'exclude'>('include');
  selectedSourceSystems = $state<Set<string>>(new Set());
  sourceSystemFilterMode = $state<'include' | 'exclude'>('include');
  selectedTechAudits = $state<Set<string>>(new Set());
  techAuditFilterMode = $state<'include' | 'exclude'>('include');
  countTechMismatch = $state<number>(0);
  countScheduledTechMismatch = $state<number>(0);

  searchScope = $state<SearchScope>('all');
  isScopeMenuOpen = $state<boolean>(false);
  scopeDropdownRef = $state<HTMLDivElement | null>(null);
  searchInputRef = $state<HTMLInputElement | null>(null);
  scopeOptions = ORDER_SCOPE_OPTIONS;

  hasOptionalFiltersActive = $derived(this.searchScope !== 'all');

  hasActiveFilters = $derived(
    this.selectedOrderTypes.size > 0 ||
      this.selectedTechnicians.size > 0 ||
      this.selectedCompanies.size > 0 ||
      this.selectedSectors.size > 0 ||
      this.selectedMctStatuses.size > 0 ||
      this.selectedAntiquities.size > 0 ||
      this.selectedPriorities.size > 0 ||
      this.selectedSourceSystems.size > 0 ||
      this.selectedTechAudits.size > 0 ||
      this.searchQuery.trim().length > 0 ||
      this.hasOptionalFiltersActive
  );

  selectedTab = $state<OrderTab>(getInitialOrdersTab());

  techAuditFilterOptions = $derived<FilterOption[]>(
    this.selectedTab === 'programadas'
      ? [
          {
            id: 'mismatch',
            label: 'Discrepancia técnico',
            sublabel:
              this.countScheduledTechMismatch > 0
                ? String(this.countScheduledTechMismatch)
                : undefined,
            color: '#F43F5E',
          },
          { id: 'match', label: 'Coincide con asignado', color: '#10B981' },
        ]
      : [
          {
            id: 'mismatch',
            label: 'Discrepancia técnico',
            sublabel: this.countTechMismatch > 0 ? String(this.countTechMismatch) : undefined,
            color: '#F59E0B',
          },
          { id: 'match', label: 'Coincide con programado', color: '#10B981' },
          { id: 'admin_origin', label: 'Cola administrativa (MCT)', color: '#38BDF8' },
          { id: 'unlinked', label: 'Origen sin homologar vs prog.', color: '#94A3B8' },
        ]
  );

  // === TABS & COUNTERS ===
  countPendientes = $state<number>(0);
  countProgramadas = $state<number>(0);
  countFinalizadas = $state<number>(0);
  countAnuladas = $state<number>(0);
  countTodas = $state<number>(0);
  countFueraEnse = $state<number>(0);
  excludedScopeCount = $state<number>(0);
  excludedSnapshotHash = $state<string>('');

  unlinkedBasesCount = $state<number>(0);
  unlinkedOrdersCount = $state<number>(0);
  unlinkedBaseNames = $state<string[]>([]);
  unlinkedStatusesCount = $state<number>(0);
  unlinkedStatusNames = $state<string[]>([]);

  // === ORDERS TABLE & SELECTION ===
  orders = $state<WorkOrder[]>([]);
  totalOrders = $state<number>(0);
  currentPage = $state<number>(1);
  pageSize = $state<number>(25);
  ordersLoading = $state<boolean>(false);
  selectedOrderIds = $state<Set<string>>(new Set());
  selectedOrderVersions = $state<Record<string, number>>({});

  // === BATCH MODALS ===
  batchScheduledDate = $state<string>(
    new Date(Date.now() + 86400000).toISOString().split('T')[0]
  );
  batchMinDate = $state<string>('');
  batchTechnicianId = $state<string>('');
  batchNotes = $state<string>('');
  isBatchScheduling = $state<boolean>(false);
  isBatchUnassigning = $state<boolean>(false);
  isBatchScheduleModalOpen = $state<boolean>(false);
  isBatchUnassignModalOpen = $state<boolean>(false);
  batchUnassignWasInRoute = $state<boolean | null>(null);
  batchUnassignMctStatusId = $state<string>('');
  batchUnassignNotes = $state<string>('');
  batchExpectedVersions = $state<Record<string, number>>({});
  batchAllowException = $state<boolean>(false);
  batchExceptionReason = $state<string>('');
  batchWarrantyAttribution = $state<'provider' | 'external' | null>(null);
  batchPriorityLevel = $state<string>('');
  isBatchUpdatingPriority = $state<boolean>(false);
  batchSourceOrders = $state<WorkOrder[] | null>(null);

  // === EXCLUDE / RESTORE / DELETE ===
  isExcludeModalOpen = $state<boolean>(false);
  excludeOrderIds = $state<string[]>([]);
  excludeReason = $state<string>('');
  excludeExpectedVersions = $state<Record<string, number>>({});
  isExcludingOrders = $state<boolean>(false);
  isRestoringToEnse = $state<boolean>(false);
  isDeletingOrders = $state<boolean>(false);
  excludeTransferProgress = $state<TransferProgressState | null>(null);

  // === ORDER DETAIL DRAWER ===
  detailedOrder = $state<WorkOrder | null>(null);
  detailDrawerTab = $state<'overview' | 'history'>('overview');
  orderHistoryFilter = $state<'ALL' | 'TECH' | 'IMPORT' | 'NOTES' | 'OUTSIDE'>('ALL');
  orderLogs = $state<WorkOrderLog[]>([]);
  orderLogsSummary = $state<OrderLogsSummary | null>(null);
  logsLoading = $state<boolean>(false);
  isClientDetailsOpen = $state<boolean>(false);
  isServiceDetailsOpen = $state<boolean>(false);
  newLogNotes = $state<string>('');
  newLogStatus = $state<string>('');
  newLogTechId = $state<string>('');
  newLogDate = $state<string>('');
  drawerRouteWasInRoute = $state<boolean>(false);
  drawerRouteMctStatusId = $state<string>('');
  drawerAllowException = $state<boolean>(false);
  drawerExceptionReason = $state<string>('');
  drawerWarrantyAttribution = $state<'provider' | 'external' | null>(null);
  isSavingLog = $state<boolean>(false);
  updatingOrderPriority = $state<boolean>(false);
  copiedText = $state<string | null>(null);

  filteredOrderLogs = $derived.by(() => {
    if (this.orderHistoryFilter === 'ALL') return this.orderLogs;
    return this.orderLogs.filter((l) => classifyOrderLogCategory(l) === this.orderHistoryFilter);
  });

  isReschedulingDate = $derived(
    Boolean(
      this.detailedOrder &&
        this.newLogDate &&
        this.newLogDate !== (this.detailedOrder.scheduled_date || '')
    )
  );

  drawerDispatchTargetTechId = $derived.by(() => {
    if (!this.detailedOrder) return '';
    if (this.newLogTechId) return this.newLogTechId;
    if (this.newLogStatus !== 'POR_PROGRAMAR') {
      return this.detailedOrder.scheduled_technician_id || '';
    }
    return '';
  });

  drawerDispatchPreview = $derived.by(() => {
    if (!this.detailedOrder || !this.drawerDispatchTargetTechId || !this.newLogDate) return null;
    const sameTech =
      this.drawerDispatchTargetTechId === (this.detailedOrder.scheduled_technician_id || '');
    const sameDate = this.newLogDate === (this.detailedOrder.scheduled_date || '');
    if (sameTech && sameDate) return null;
    const override =
      this.drawerWarrantyAttribution === 'provider'
        ? false
        : this.drawerWarrantyAttribution === 'external'
          ? true
          : null;
    return this.evaluateDispatchPreview(
      catalogsStore.drawerModalAvailability,
      this.drawerDispatchTargetTechId,
      [this.detailedOrder],
      override
    );
  });

  // === INLINE ASSIGNMENT & RESCHEDULE ===
  pendingAssignment = $state<PendingAssignData | null>(null);
  pendingAssignDate = $state<string>('');
  isConfirmingAssign = $state<boolean>(false);
  pendingUnassignWasInRoute = $state<boolean | null>(null);
  pendingUnassignMctStatusId = $state<string>('');
  pendingUnassignNotes = $state<string>('');
  pendingSwapOldTechWasInRoute = $state<boolean>(false);
  inlineAssignAllowException = $state<boolean>(false);
  inlineAssignExceptionReason = $state<string>('');
  inlineWarrantyAttribution = $state<'provider' | 'external' | null>(null);

  rescheduleOrder = $state<WorkOrder | null>(null);
  rescheduleDate = $state<string>('');
  rescheduleTechId = $state<string>('');
  rescheduleNotes = $state<string>('');
  rescheduleWasInRoute = $state<boolean>(false);
  rescheduleRouteMctStatusId = $state<string>('');
  isSavingReschedule = $state<boolean>(false);

  inlineDispatchPreview = $derived.by(() => {
    if (!this.pendingAssignment || !this.pendingAssignment.techId) return null;
    const override =
      this.inlineWarrantyAttribution === 'provider'
        ? false
        : this.inlineWarrantyAttribution === 'external'
          ? true
          : null;
    return this.evaluateDispatchPreview(
      catalogsStore.assignModalAvailability,
      this.pendingAssignment.techId,
      [this.pendingAssignment.order],
      override
    );
  });

  getBatchCandidateOrders(): WorkOrder[] {
    return this.batchSourceOrders && this.batchSourceOrders.length > 0
      ? this.batchSourceOrders
      : this.orders;
  }

  batchDispatchPreview = $derived.by(() => {
    if (!this.isBatchScheduleModalOpen || !this.batchTechnicianId) return null;
    const selectedOrders = this.getBatchCandidateOrders().filter((o) =>
      this.selectedOrderIds.has(o.id)
    );
    const override =
      this.batchWarrantyAttribution === 'provider'
        ? false
        : this.batchWarrantyAttribution === 'external'
          ? true
          : null;
    return this.evaluateDispatchPreview(
      catalogsStore.batchModalAvailability,
      this.batchTechnicianId,
      selectedOrders,
      override
    );
  });

  private ordersAbortController: AbortController | null = null;
  private ordersRequestSeq = 0;
  private ordersClipboardTimer: ReturnType<typeof setTimeout> | null = null;

  constructor() {
    appSession.registerSessionResetHook((clearStorage) => this.reset(clearStorage));
    appSession.registerOrderVersionLookup((orderId) => this.getKnownOrderVersion(orderId));
    onDomainEvent('orders:reload', () => {
      void this.loadOrders();
    });
    onDomainEvent('orders:navigateTab', (p) => {
      this.navigateToMctTab(p.targetTab);
    });
    onDomainEvent('orders:filterReprogrammed', () => {
      this.filterReprogrammedInMesa();
    });
    onDomainEvent('orders:filterCriticalSla', () => {
      this.filterCriticalSlaInMesa();
    });
    onDomainEvent('order:openById', (p) => {
      void this.openOrderByIdOrCode(p.orderId, p.customerCode, p.sequential);
    });
    onDomainEvent('order:openFromSystemLog', (log) => {
      void this.openOrderHistoryFromSystemLog(log as SystemActivityLogItem);
    });
    onDomainEvent('order:warrantyUpdated', (p) => {
      if (this.detailedOrder && this.detailedOrder.id === p.orderId) {
        this.detailedOrder = {
          ...this.detailedOrder,
          warranty_audit_status: p.warranty_audit_status as any,
          warranty_audit_notes: p.warranty_audit_notes,
          warranty_audited_at: p.warranty_audited_at,
          version: p.version,
        };
      }
      this.orders = this.orders.map((o) =>
        o.id === p.orderId
          ? {
              ...o,
              warranty_audit_status: p.warranty_audit_status as any,
              warranty_audit_notes: p.warranty_audit_notes,
              warranty_audited_at: p.warranty_audited_at,
              version: p.version,
            }
          : o
      );
    });
  }

  initFromStorage(): void {
    if (typeof localStorage === 'undefined') return;
    const savedPageSize = localStorage.getItem('jantrar-page-size');
    if (savedPageSize) {
      const parsed = parseInt(savedPageSize, 10);
      if ([25, 50, 100, 200].includes(parsed)) {
        this.pageSize = parsed;
      }
    }
  }

  reset(_clearStorage = false): void {
    this.ordersAbortController?.abort();
    this.ordersAbortController = null;
    this.ordersRequestSeq += 1;
    this.ordersLoading = false;
    if (this.ordersClipboardTimer !== null) {
      clearTimeout(this.ordersClipboardTimer);
      this.ordersClipboardTimer = null;
    }
    this.copiedText = null;
    this.orders = [];
    this.totalOrders = 0;
    this.countPendientes = 0;
    this.countProgramadas = 0;
    this.countFinalizadas = 0;
    this.countAnuladas = 0;
    this.countTodas = 0;
    this.countFueraEnse = 0;
    this.excludedScopeCount = 0;
    this.excludedSnapshotHash = '';
    this.selectedOrderIds = new Set();
    this.selectedOrderVersions = {};
    this.batchSourceOrders = null;
    this.detailedOrder = null;
    this.orderLogs = [];
    this.orderLogsSummary = null;
    this.resetDrawerDispatchFields();
    this.pendingAssignment = null;
    this.rescheduleOrder = null;
    this.isBatchScheduleModalOpen = false;
    this.isBatchUnassignModalOpen = false;
    this.isExcludeModalOpen = false;
    this.excludeOrderIds = [];
    this.batchExpectedVersions = {};
    this.excludeExpectedVersions = {};
    this.searchQuery = '';
    this.selectedOrderTypes = new Set();
    this.selectedTechnicians = new Set();
    this.selectedCompanies = new Set();
    this.selectedSectors = new Set();
    this.selectedMctStatuses = new Set();
    this.selectedAntiquities = new Set();
    this.selectedPriorities = new Set();
    this.selectedSourceSystems = new Set();
    this.selectedTechAudits = new Set();
    this.searchScope = 'all';
  }

  findKnownOrderById(orderId: string): WorkOrder | undefined {
    if (this.detailedOrder?.id === orderId) return this.detailedOrder;
    if (this.rescheduleOrder?.id === orderId) return this.rescheduleOrder;
    return this.orders.find((o) => o.id === orderId);
  }

  getCurrentScopeOption(scope: SearchScope) {
    return ORDER_SCOPE_OPTIONS.find((o) => o.id === scope) || ORDER_SCOPE_OPTIONS[0];
  }

  selectSearchScope = (scope: SearchScope): void => {
    this.searchScope = scope;
    this.isScopeMenuOpen = false;
    setTimeout(() => {
      this.searchInputRef?.focus();
    }, 50);
    if (this.searchQuery.trim().length > 0) {
      this.currentPage = 1;
      void this.loadOrders();
    }
  };

  resetAllDashboardFilters = (): void => {
    this.searchQuery = '';
    this.searchScope = 'all';
    this.selectedSourceSystems = new Set();
    this.sourceSystemFilterMode = 'include';
    this.selectedTechAudits = new Set();
    this.techAuditFilterMode = 'include';
    this.selectedOrderTypes = new Set();
    this.orderTypeFilterMode = 'include';
    this.selectedTechnicians = new Set();
    this.technicianFilterMode = 'include';
    this.selectedCompanies = new Set();
    this.companyFilterMode = 'include';
    this.selectedSectors = new Set();
    this.sectorFilterMode = 'include';
    this.selectedMctStatuses = new Set();
    this.mctStatusFilterMode = 'include';
    this.selectedAntiquities = new Set();
    this.antiquityFilterMode = 'include';
    this.selectedPriorities = new Set();
    this.priorityFilterMode = 'include';
    this.currentPage = 1;
    void this.loadOrders();
  };

  isOrderFinished(order: WorkOrder): boolean {
    if (order.operational_category === 'EJECUTADA') return true;
    const s = order.jireh_official_status;
    return (
      s === 'TERMINADO' ||
      s === 'FINALIZADO' ||
      s === 'CERRADO' ||
      s === 'CONTROL DE CALIDAD' ||
      s === 'REALIZADO' ||
      s === 'LIQUIDADO' ||
      order.mct_status_code === 'CERRADA_CONFIRMADA'
    );
  }

  isOrderCanceled(order: WorkOrder): boolean {
    if (order.operational_category === 'ANULADA') return true;
    const s = order.jireh_official_status;
    return s === 'ANULADO' || s === 'CANCELADO';
  }

  getOrderDetectedDate(order: WorkOrder | null | undefined): string {
    if (!order) return '';
    const dateSource = order.origin_registered_at || order.created_at;
    if (!dateSource) return '';
    try {
      return dateSource.split('T')[0];
    } catch {
      return '';
    }
  }

  getOrderOperationCategoryCode(order: WorkOrder): string {
    const ot = catalogsStore.orderTypes.find(
      (t) => t.name.trim().toUpperCase() === order.order_type.trim().toUpperCase()
    );
    const cat = ot?.operation_category?.trim().toUpperCase();
    return cat || 'SIN_CATEGORIA';
  }

  resolveQuotaGroupForCat(
    catCode: string,
    groups: ContractorQuotaGroup[]
  ): ContractorQuotaGroup | null {
    if (!groups || groups.length === 0) return null;
    const norm = catCode.trim().toUpperCase();
    if (!norm || norm === 'SIN_CATEGORIA') return null;
    for (const g of groups) {
      if ((g.category_codes || []).some((c) => c.trim().toUpperCase() === norm)) {
        return g;
      }
    }
    return groups.find((g) => g.is_catch_all) || null;
  }

  evaluateDispatchPreview(
    availList: TechnicianDailyAvailability[],
    techId: string,
    targetOrders: WorkOrder[],
    countsTowardQuotaOverride?: boolean | null
  ) {
    const avail = availList.find((a) => a.technician_id === techId);
    if (!avail || targetOrders.length === 0) return null;

    const warrantySet = new Set(
      (avail.warranty_category_codes || []).map((c) => c.trim().toUpperCase()).filter(Boolean)
    );
    const groups = avail.quota_groups || [];
    const useGroups = groups.length > 0;

    const incomingOrders = targetOrders.filter(
      (o) => !(o.scheduled_technician_id === techId && o.scheduled_date === avail.work_date)
    );
    const warrantyOrders = incomingOrders.filter((o) =>
      warrantySet.has(this.getOrderOperationCategoryCode(o))
    );
    const hasIncomingWarranty = warrantyOrders.length > 0;
    const needsWarrantyChoice =
      hasIncomingWarranty &&
      (countsTowardQuotaOverride === null || countsTowardQuotaOverride === undefined);
    const warrantyCounts = countsTowardQuotaOverride === true;
    const warrantyIsExempt = hasIncomingWarranty && countsTowardQuotaOverride === false;

    const incomingByBucket: Record<string, number> = {};
    const bucketNames: Record<string, string> = {};
    const bucketLimits: Record<string, number> = {};

    if (useGroups) {
      for (const g of groups) {
        const gCode = g.code.trim().toUpperCase();
        bucketNames[gCode] = g.name;
        bucketLimits[gCode] = g.daily_max_orders;
      }
    } else {
      for (const l of avail.category_limits) {
        bucketLimits[l.category_code.toUpperCase()] = l.daily_max_orders;
      }
    }

    for (const o of incomingOrders) {
      const c = this.getOrderOperationCategoryCode(o);
      if (warrantySet.has(c) && !warrantyCounts) continue;
      if (useGroups) {
        const g = this.resolveQuotaGroupForCat(c, groups);
        const key = g ? g.code.trim().toUpperCase() : c;
        incomingByBucket[key] = (incomingByBucket[key] || 0) + 1;
        if (!bucketNames[key]) {
          bucketNames[key] = g ? g.name : catalogsStore.getSubcategoryDisplayName(key);
        }
      } else {
        incomingByBucket[c] = (incomingByBucket[c] || 0) + 1;
        if (!bucketNames[c]) bucketNames[c] = catalogsStore.getSubcategoryDisplayName(c);
      }
    }

    const existingByBucket: Record<string, number> = {};
    for (const c of avail.category_counts) {
      const catUpper = c.category_code.trim().toUpperCase();
      if (useGroups) {
        const g = this.resolveQuotaGroupForCat(catUpper, groups);
        const key = g ? g.code.trim().toUpperCase() : catUpper;
        existingByBucket[key] = (existingByBucket[key] || 0) + c.count;
      } else {
        existingByBucket[catUpper] = (existingByBucket[catUpper] || 0) + c.count;
      }
    }

    const resolveBucketDisplay = (code: string) =>
      bucketNames[code] || catalogsStore.getSubcategoryDisplayName(code);
    const incomingKnownBuckets = Object.keys(incomingByBucket).filter((c) => c !== 'SIN_CATEGORIA');
    const rawAssignedUpper = avail.assigned_category_code
      ? avail.assigned_category_code.trim().toUpperCase()
      : null;
    const assignedBucketCode = rawAssignedUpper
      ? useGroups
        ? groups.some((g) => g.code.trim().toUpperCase() === rawAssignedUpper)
          ? rawAssignedUpper
          : this.resolveQuotaGroupForCat(rawAssignedUpper, groups)?.code.trim().toUpperCase() ||
            rawAssignedUpper
        : rawAssignedUpper
      : null;

    const violations: string[] = [];

    if (!avail.allow_mixed_categories) {
      if (incomingKnownBuckets.length > 1) {
        violations.push(
          `El lote combina grupos/tipos incompatibles (${incomingKnownBuckets.map(resolveBucketDisplay).join(' + ')}) bajo ${avail.contractor_name || 'la empresa'}.`
        );
      }
      if (assignedBucketCode) {
        for (const incBucket of incomingKnownBuckets) {
          if (incBucket !== assignedBucketCode) {
            violations.push(
              `${avail.full_name} tiene turno de ${resolveBucketDisplay(assignedBucketCode)} el ${formatDate(avail.work_date)}; ${avail.contractor_name || 'su contrato'} no permite mixtear con ${resolveBucketDisplay(incBucket)}.`
            );
          }
        }
      }
    }

    const primaryCat =
      assignedBucketCode || (incomingKnownBuckets.length === 1 ? incomingKnownBuckets[0] : null);
    const primaryLimit: number | null = primaryCat
      ? (bucketLimits[primaryCat] ?? avail.contract_daily_limit ?? null)
      : (avail.contract_daily_limit ?? null);
    let primaryCountAfter = 0;

    for (const [bucket, inc] of Object.entries(incomingByBucket)) {
      if (inc <= 0) continue;
      const tot = (existingByBucket[bucket] || 0) + inc;
      const lim =
        bucketLimits[bucket] ??
        (bucket === assignedBucketCode ? (avail.contract_daily_limit ?? null) : null);
      if (lim !== null && tot > lim) {
        violations.push(
          `Excede el tope diario de ${resolveBucketDisplay(bucket)} (${tot}/${lim} OTs para ${formatDate(avail.work_date)}).`
        );
      }
    }

    if (primaryCat) {
      primaryCountAfter = (existingByBucket[primaryCat] || 0) + (incomingByBucket[primaryCat] || 0);
    }

    const willAutoDefineRole = Boolean(
      !assignedBucketCode &&
        avail.current_assigned_count === 0 &&
        !avail.allow_mixed_categories &&
        incomingKnownBuckets.length === 1
    );

    const warrantyCategoryNames = Array.from(
      new Set(
        warrantyOrders.map((o) =>
          catalogsStore.getSubcategoryDisplayName(this.getOrderOperationCategoryCode(o))
        )
      )
    );

    return {
      avail,
      willAutoDefineRole,
      primaryCat,
      primaryCatName: primaryCat ? resolveBucketDisplay(primaryCat) : null,
      primaryLimit,
      primaryCountAfter,
      hasIncomingWarranty,
      warrantyCount: warrantyOrders.length,
      needsWarrantyChoice,
      warrantyIsExempt,
      warrantyCategoryNames,
      violations,
      hasViolation: violations.length > 0,
      allowException: avail.allow_mct_exceptions,
    };
  }

  // === ORDERS FETCH & NAVIGATION ===
  loadOrders = async (allowPageClampRetry = true): Promise<void> => {
    if (!appSession.health || !appSession.health.database.connected || !appSession.canViewOrders) {
      return;
    }
    this.ordersAbortController?.abort();
    const controller = new AbortController();
    this.ordersAbortController = controller;
    const seq = ++this.ordersRequestSeq;
    const startGen = appSession.sessionGeneration;

    appSession.ordersStale = false;
    this.ordersLoading = true;
    let shouldReloadAux = false;
    try {
      const sortByParam =
        this.sortField === 'antiquity'
          ? this.sortDirection === 'desc'
            ? 'antiquity_desc'
            : 'antiquity_asc'
          : this.sortField === 'date'
            ? this.sortDirection === 'desc'
              ? 'date_desc'
              : 'date_asc'
            : undefined;

      const res = await fetchOrders(
        {
          bases: appSession.selectedBases.size > 0 ? Array.from(appSession.selectedBases) : undefined,
          baseMode: appSession.selectedBases.size > 0 ? appSession.baseFilterMode : undefined,
          status: this.selectedStatusFilter !== 'TODAS' ? this.selectedStatusFilter : undefined,
          mctStatuses:
            this.selectedMctStatuses.size > 0 ? Array.from(this.selectedMctStatuses) : undefined,
          mctStatusMode: this.selectedMctStatuses.size > 0 ? this.mctStatusFilterMode : undefined,
          orderTypes:
            this.selectedOrderTypes.size > 0 ? Array.from(this.selectedOrderTypes) : undefined,
          orderTypeMode: this.selectedOrderTypes.size > 0 ? this.orderTypeFilterMode : undefined,
          technicians:
            this.selectedTechnicians.size > 0 ? Array.from(this.selectedTechnicians) : undefined,
          technicianMode: this.selectedTechnicians.size > 0 ? this.technicianFilterMode : undefined,
          companies: this.selectedCompanies.size > 0 ? Array.from(this.selectedCompanies) : undefined,
          companyMode: this.selectedCompanies.size > 0 ? this.companyFilterMode : undefined,
          sectors: this.selectedSectors.size > 0 ? Array.from(this.selectedSectors) : undefined,
          sectorMode: this.selectedSectors.size > 0 ? this.sectorFilterMode : undefined,
          antiquities:
            this.selectedAntiquities.size > 0 ? Array.from(this.selectedAntiquities) : undefined,
          antiquityMode: this.selectedAntiquities.size > 0 ? this.antiquityFilterMode : undefined,
          priorities:
            this.selectedPriorities.size > 0 ? Array.from(this.selectedPriorities) : undefined,
          priorityMode: this.selectedPriorities.size > 0 ? this.priorityFilterMode : undefined,
          sortBy: sortByParam,
          sourceSystems:
            this.selectedSourceSystems.size > 0 ? Array.from(this.selectedSourceSystems) : undefined,
          sourceSystemMode:
            this.selectedSourceSystems.size > 0 ? this.sourceSystemFilterMode : undefined,
          techAudits:
            (this.selectedTab === 'finalizadas' || this.selectedTab === 'programadas') &&
            this.selectedTechAudits.size > 0
              ? Array.from(this.selectedTechAudits)
              : undefined,
          techAuditMode:
            (this.selectedTab === 'finalizadas' || this.selectedTab === 'programadas') &&
            this.selectedTechAudits.size > 0
              ? this.techAuditFilterMode
              : undefined,
          search:
            this.searchScope === 'all' && this.searchQuery.trim()
              ? this.searchQuery.trim()
              : undefined,
          notesSearch:
            this.searchScope === 'notes' && this.searchQuery.trim()
              ? this.searchQuery.trim()
              : undefined,
          orderReason:
            this.searchScope === 'reason' && this.searchQuery.trim()
              ? this.searchQuery.trim()
              : undefined,
          planName:
            this.searchScope === 'plan' && this.searchQuery.trim()
              ? this.searchQuery.trim()
              : undefined,
          equipmentSearch:
            this.searchScope === 'equipment' && this.searchQuery.trim()
              ? this.searchQuery.trim()
              : undefined,
          tab: this.selectedTab,
          page: this.currentPage,
          limit: this.pageSize,
        },
        { signal: controller.signal }
      );

      if (seq !== this.ordersRequestSeq || appSession.sessionGeneration !== startGen) {
        return;
      }

      if (allowPageClampRetry && res.orders.length === 0 && res.total > 0 && this.currentPage > 1) {
        this.currentPage = 1;
        await this.loadOrders(false);
        return;
      }

      this.orders = res.orders;
      this.selectedOrderVersions = mergeSelectedOrderVersions(
        this.selectedOrderVersions,
        res.orders,
        this.selectedOrderIds
      );
      this.totalOrders = res.total;
      this.countPendientes = res.count_pendientes;
      this.countProgramadas = res.count_programadas;
      this.countFinalizadas = res.count_finalizadas;
      this.countAnuladas = res.count_anuladas;
      this.countTodas = res.count_todas ?? res.total;
      this.countFueraEnse = res.count_fuera_ense ?? 0;
      this.excludedScopeCount = res.excluded_scope_count ?? res.count_fuera_ense ?? 0;
      this.excludedSnapshotHash = res.excluded_snapshot_hash ?? '';
      this.countTechMismatch = res.count_tech_mismatch ?? 0;
      this.countScheduledTechMismatch = res.count_scheduled_tech_mismatch ?? 0;
      if (this.detailedOrder) {
        const syncedDetailed = res.orders.find((o) => o.id === this.detailedOrder!.id);
        if (syncedDetailed) this.detailedOrder = syncedDetailed;
      }
      this.unlinkedBasesCount = res.unlinked_bases_count ?? 0;
      this.unlinkedOrdersCount = res.unlinked_orders_count ?? 0;
      this.unlinkedBaseNames = res.unlinked_base_names ?? [];
      this.unlinkedStatusesCount = res.unlinked_statuses_count ?? 0;
      this.unlinkedStatusNames = res.unlinked_status_names ?? [];
      shouldReloadAux = true;
    } catch (e: any) {
      if (isIgnorableSessionOrAbortError(e) || seq !== this.ordersRequestSeq || appSession.sessionGeneration !== startGen) {
        return;
      }
      console.error('Error al cargar órdenes:', e);
    } finally {
      if (this.ordersAbortController === controller) {
        this.ordersAbortController = null;
      }
      if (seq === this.ordersRequestSeq) {
        this.ordersLoading = false;
        if (shouldReloadAux && appSession.sessionGeneration === startGen) {
          void catalogsStore.loadCategoriesSummary();
          emitDomainEvent('mctAlerts:reload');
        }
      }
    }
  };

  handleTabChange = (tab: OrderTab): void => {
    this.selectedTab = tab;
    this.currentPage = 1;
    this.clearBatchSelection();
    this.sortField = 'none';
    appSession.isBaseDropdownOpen = false;
    this.resetAllDashboardFilters();
  };

  navigateToMctTab = (targetTab: string): void => {
    const norm = (targetTab || '').trim().toUpperCase();
    let tab: OrderTab = 'todas';
    if (norm === 'ABIERTA' || norm === 'PENDIENTE' || norm === 'PENDIENTES') tab = 'pendientes';
    else if (norm === 'EJECUTADA' || norm === 'FINALIZADA' || norm === 'FINALIZADAS') tab = 'finalizadas';
    else if (norm === 'ANULADA' || norm === 'ANULADAS') tab = 'anuladas';
    else if (norm === 'PROGRAMADA' || norm === 'PROGRAMADAS') tab = 'programadas';
    else if (norm === 'FUERA_ENSE' || norm === 'FUERA DE ENSE') tab = 'fuera_ense';
    this.handleTabChange(tab);
    appSession.activeView = 'orders';
    if (typeof window !== 'undefined') window.location.hash = '#orders';
  };

  filterReprogrammedInMesa = (): void => {
    if (!appSession.canViewOrders) return;
    appSession.isAlertsBellOpen = false;
    this.selectedTab = 'todas';
    this.selectedAntiquities = new Set(['reprogramadas']);
    this.antiquityFilterMode = 'include';
    this.currentPage = 1;
    appSession.activeView = 'orders';
    if (typeof window !== 'undefined') window.location.hash = '#orders';
    void this.loadOrders();
  };

  filterCriticalSlaInMesa = (): void => {
    if (!appSession.canViewOrders) return;
    appSession.isAlertsBellOpen = false;
    this.selectedTab = 'pendientes';
    this.selectedAntiquities = new Set(['criticas']);
    this.antiquityFilterMode = 'include';
    this.currentPage = 1;
    appSession.activeView = 'orders';
    if (typeof window !== 'undefined') window.location.hash = '#orders';
    void this.loadOrders();
  };

  toggleSortColumn = (field: 'antiquity' | 'date'): void => {
    if (this.sortField !== field) {
      this.sortField = field;
      this.sortDirection = 'desc';
    } else if (this.sortDirection === 'desc') {
      this.sortDirection = 'asc';
    } else {
      this.sortField = 'none';
    }
    this.currentPage = 1;
    void this.loadOrders();
  };

  handleSearch = (e: Event): void => {
    e.preventDefault();
    this.currentPage = 1;
    void this.loadOrders();
  };

  handlePageSizeChange = (newSize: number): void => {
    this.pageSize = newSize;
    this.currentPage = 1;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('jantrar-page-size', String(newSize));
    }
    appSession.showNotification(`Mostrando ${newSize} registros por página.`, 'info', 'Paginación');
    void this.loadOrders();
  };

  toggleSelectOrder = (id: string, e: Event): void => {
    e.stopPropagation();
    const next = new Set(this.selectedOrderIds);
    const nextVersions = { ...this.selectedOrderVersions };
    if (next.has(id)) {
      next.delete(id);
      delete nextVersions[id];
    } else {
      next.add(id);
      const liveVer = this.findKnownOrderById(id)?.version;
      if (typeof liveVer === 'number' && Number.isFinite(liveVer) && liveVer > 0) {
        nextVersions[id] = liveVer;
      }
    }
    this.selectedOrderIds = next;
    this.selectedOrderVersions = nextVersions;
  };

  toggleSelectAllOnPage = (): void => {
    const next = new Set(this.selectedOrderIds);
    const allSelected = this.orders.length > 0 && this.orders.every((o) => next.has(o.id));
    if (allSelected) {
      this.orders.forEach((o) => next.delete(o.id));
    } else {
      this.orders.forEach((o) => next.add(o.id));
    }
    this.selectedOrderIds = next;
    this.selectedOrderVersions = mergeSelectedOrderVersions(
      this.selectedOrderVersions,
      this.orders,
      next
    );
  };

  clearBatchSelection = (): void => {
    this.selectedOrderIds = new Set();
    this.selectedOrderVersions = {};
    this.batchSourceOrders = null;
  };

  getKnownOrderVersion = (orderId: string): number | undefined => {
    const direct = this.findKnownOrderById(orderId)?.version;
    if (typeof direct === 'number' && Number.isFinite(direct) && direct > 0) {
      return direct;
    }
    const cached = this.selectedOrderVersions[orderId];
    return typeof cached === 'number' && Number.isFinite(cached) && cached > 0
      ? cached
      : undefined;
  };

  refreshSelectedOrderVersions = async (
    orderIds: readonly string[]
  ): Promise<Record<string, number>> => {
    if (orderIds.length === 0) return {};
    const fetched = await fetchOrderVersions([...orderIds]);
    const next = { ...this.selectedOrderVersions };
    for (const id of orderIds) {
      if (typeof fetched[id] === 'number' && fetched[id] > 0) {
        next[id] = fetched[id];
      } else {
        delete next[id];
      }
    }
    this.selectedOrderVersions = next;
    return fetched;
  };

  // === PRIORITY MUTATIONS ===
  handleChangeOrderPriority = async (level: number): Promise<void> => {
    if (!appSession.ensureCanManageOrders('cambiar la prioridad de órdenes')) return;
    if (
      !this.detailedOrder ||
      this.updatingOrderPriority ||
      this.detailedOrder.priority_level === level
    ) {
      return;
    }
    this.updatingOrderPriority = true;
    try {
      await updateOrderPriority(
        this.detailedOrder.id,
        level,
        undefined,
        this.detailedOrder.version
      );
      const nextVer = (this.detailedOrder.version ?? 1) + 1;
      this.detailedOrder = { ...this.detailedOrder, priority_level: level, version: nextVer };
      this.orders = this.orders.map((o) =>
        o.id === this.detailedOrder!.id
          ? { ...o, priority_level: level, version: nextVer }
          : o
      );
      if (appSession.canViewOrders) {
        this.orderLogs = await fetchOrderLogs(this.detailedOrder.id);
        this.orderLogsSummary = null;
      } else {
        this.orderLogs = [];
      }
      emitDomainEvent('mctAlerts:reload');
      void this.loadOrders().then(() => {
        if (this.detailedOrder) {
          const synced = this.orders.find((o) => o.id === this.detailedOrder!.id);
          if (synced) this.detailedOrder = synced;
        }
      });
      const meta = resolvePriorityMeta(level, catalogsStore.priorityConfigs);
      appSession.showNotification(
        `Prioridad actualizada a ${meta.name}.`,
        'success',
        'Prioridad Actualizada'
      );
    } catch (e: any) {
      appSession.handleOrderMutationError(e, 'Error al cambiar prioridad');
    } finally {
      this.updatingOrderPriority = false;
    }
  };

  handleBatchPriorityChange = async (level: number): Promise<void> => {
    if (!appSession.ensureCanManageOrders('cambiar prioridad en lote')) return;
    if (this.selectedOrderIds.size === 0 || this.isBatchUpdatingPriority) return;
    this.isBatchUpdatingPriority = true;
    try {
      const ids = Array.from(this.selectedOrderIds);
      const expectedVersions = appSession.buildExpectedVersionsMap(ids);
      const res = await batchUpdateOrdersPriority(ids, level, undefined, expectedVersions);
      const meta = resolvePriorityMeta(level, catalogsStore.priorityConfigs);
      appSession.showNotification(
        `${res.updated_count} orden(es) marcadas como prioridad ${meta.name}.`,
        'success',
        'Prioridad Masiva Aplicada'
      );
      this.clearBatchSelection();
      await this.loadOrders();
    } catch (e: any) {
      appSession.handleOrderMutationError(e, 'Error en prioridad masiva');
    } finally {
      this.isBatchUpdatingPriority = false;
    }
  };

  // === RESCHEDULE MODAL ===
  openRescheduleModal = (order: WorkOrder): void => {
    if (!appSession.ensureCanManageOrders('reprogramar fechas de órdenes')) return;
    appSession.clearConflictReview('reschedule');
    this.rescheduleOrder = order;
    this.rescheduleDate = order.scheduled_date || new Date().toISOString().split('T')[0];
    this.rescheduleTechId = order.scheduled_technician_id || '';
    this.rescheduleNotes = '';
    this.rescheduleWasInRoute = false;
    this.rescheduleRouteMctStatusId = '';
  };

  closeRescheduleModal = (): void => {
    appSession.clearConflictReview('reschedule');
    this.rescheduleOrder = null;
    this.rescheduleNotes = '';
    this.rescheduleWasInRoute = false;
    this.rescheduleRouteMctStatusId = '';
    this.isSavingReschedule = false;
  };

  handleConfirmReschedule = async (): Promise<void> => {
    if (!this.rescheduleOrder) return;
    if (!this.rescheduleDate) {
      appSession.showNotification(
        'Debes seleccionar la fecha acordada con el cliente.',
        'warning',
        'Fecha Requerida'
      );
      return;
    }
    const minD = this.getOrderDetectedDate(this.rescheduleOrder);
    if (minD && this.rescheduleDate < minD) {
      appSession.showNotification(
        `La fecha de reprogramación (${formatDate(this.rescheduleDate)}) no puede ser anterior a la fecha en que el sistema detectó la orden (${formatDate(minD)}).`,
        'error',
        'Fecha Inválida'
      );
      return;
    }
    if (!this.rescheduleNotes.trim()) {
      appSession.showNotification(
        'La nota explicando el motivo de la reprogramación es OBLIGATORIA.',
        'warning',
        'Nota Requerida'
      );
      return;
    }

    this.isSavingReschedule = true;
    try {
      const hasPrevRoute = Boolean(
        this.rescheduleOrder.scheduled_technician_id && this.rescheduleOrder.scheduled_date
      );
      const selectedRouteLabel = catalogsStore.statuses.find(
        (s: MctTrackingStatus) => s.id === this.rescheduleRouteMctStatusId
      );
      const baseNote = `Reprogramada para el ${formatDate(this.rescheduleDate)}: ${this.rescheduleNotes.trim()}`;
      const finalRescheduleNote = hasPrevRoute
        ? this.rescheduleWasInRoute
          ? `${baseNote} [Sí la anduvo en ruta el ${formatDate(this.rescheduleOrder.scheduled_date)}${selectedRouteLabel ? ` • Etiqueta: ${selectedRouteLabel.name}` : ''}]`
          : `${baseNote} [No salió a ruta el ${formatDate(this.rescheduleOrder.scheduled_date)} / Ajuste previo]`
        : baseNote;

      await updateOrderMctStatus(
        this.rescheduleOrder.id,
        'REPROGRAMADA',
        this.rescheduleDate,
        this.rescheduleTechId || null,
        finalRescheduleNote,
        false,
        false,
        hasPrevRoute
          ? {
              was_in_route: this.rescheduleWasInRoute,
              route_mct_status_id:
                this.rescheduleWasInRoute && this.rescheduleRouteMctStatusId
                  ? this.rescheduleRouteMctStatusId
                  : null,
              is_reschedule: true,
              expected_version: this.rescheduleOrder.version,
            }
          : {
              is_reschedule: true,
              expected_version: this.rescheduleOrder.version,
            }
      );

      appSession.showNotification(
        `Orden #${this.rescheduleOrder.customer_code} reprogramada exitosamente para el ${formatDate(this.rescheduleDate)}.`,
        'success',
        'OT Reprogramada'
      );
      appSession.clearConflictReview('reschedule');
      this.closeRescheduleModal();
      await this.loadOrders();
      await catalogsStore.loadTechnicians();
      await catalogsStore.loadStatuses();
      emitDomainEvent('dashboard:techProdReload');
    } catch (e: any) {
      appSession.handleOrderMutationError(e, 'Error al reprogramar orden', 'reschedule');
    } finally {
      this.isSavingReschedule = false;
    }
  };

  // === INLINE TECH ASSIGNMENT ===
  resetPendingAssignmentFields(): void {
    this.pendingUnassignWasInRoute = null;
    this.pendingUnassignMctStatusId = '';
    this.pendingUnassignNotes = '';
    this.pendingSwapOldTechWasInRoute = false;
    this.inlineAssignAllowException = false;
    this.inlineAssignExceptionReason = '';
    this.inlineWarrantyAttribution = null;
    catalogsStore.assignModalAvailability = [];
  }

  promptInlineAssignTechnician = (order: WorkOrder, newTechId: string): void => {
    if (!appSession.ensureCanManageOrders('asignar o desasignar técnicos')) return;
    const previousTechId = order.scheduled_technician_id || '';
    if (newTechId === previousTechId) return;

    const tech = catalogsStore.technicians.find((t) => t.id === newTechId);
    const minDate = this.getOrderDetectedDate(order);
    const todayStr = new Date().toISOString().split('T')[0];
    let initialDate = order.scheduled_date || todayStr;
    if (minDate && initialDate < minDate) {
      initialDate = minDate;
    }

    this.resetPendingAssignmentFields();
    this.pendingAssignDate = newTechId ? initialDate : '';
    this.pendingAssignment = {
      order,
      techId: newTechId,
      techName: tech ? tech.full_name : '-- Sin Asignar (Retirar asignación) --',
      previousTechId,
      minDate,
    };
  };

  cancelInlineAssignment = (): void => {
    this.pendingAssignment = null;
    this.pendingAssignDate = '';
    this.resetPendingAssignmentFields();
    this.isConfirmingAssign = false;
  };

  confirmInlineAssignment = async (): Promise<void> => {
    if (!this.pendingAssignment) return;
    const { order, techId, minDate } = this.pendingAssignment;

    if (techId) {
      if (!this.pendingAssignDate) {
        appSession.showNotification(
          'La fecha de programación de visita es OBLIGATORIA al asignar un técnico.',
          'warning',
          'Fecha Requerida'
        );
        return;
      }
      if (minDate && this.pendingAssignDate < minDate) {
        appSession.showNotification(
          `La fecha de programación (${formatDate(this.pendingAssignDate)}) no puede ser anterior a la fecha en que el sistema detectó la orden (${formatDate(minDate)}).`,
          'error',
          'Fecha Inválida'
        );
        return;
      }
      if (this.inlineDispatchPreview?.needsWarrantyChoice) {
        appSession.showNotification(
          'Debes indicar si la Garantía es responsabilidad del proveedor (Exenta) o ajena al proveedor.',
          'warning',
          'Validación de Garantía'
        );
        return;
      }
      if (this.inlineDispatchPreview?.hasViolation) {
        if (!this.inlineDispatchPreview.allowException) {
          appSession.showNotification(
            'Esta asignación incumple las reglas contractuales de la empresa y no permite excepciones.',
            'error',
            'Bloqueo Contractual'
          );
          return;
        }
        if (!this.inlineAssignAllowException || !this.inlineAssignExceptionReason.trim()) {
          appSession.showNotification(
            'Debes autorizar la Excepción MCT e ingresar el motivo obligatorio.',
            'warning',
            'Excepción Requerida'
          );
          return;
        }
      }
    }

    const hasWarrantyChoice = Boolean(
      this.inlineDispatchPreview?.hasIncomingWarranty && this.inlineWarrantyAttribution !== null
    );
    const countsTowardQuota = hasWarrantyChoice
      ? this.inlineWarrantyAttribution === 'external'
      : undefined;
    const quotaExemptReason =
      hasWarrantyChoice && this.inlineWarrantyAttribution === 'provider'
        ? 'FALLA_PROVEEDOR'
        : undefined;

    this.isConfirmingAssign = true;
    try {
      await this.performInlineAssignTechnician(order, techId, this.pendingAssignDate, {
        wasInRoute: this.pendingUnassignWasInRoute,
        mctStatusId: this.pendingUnassignMctStatusId,
        notes: this.pendingUnassignNotes.trim(),
        swapOldTechWasInRoute: this.pendingSwapOldTechWasInRoute,
        allowException: this.inlineAssignAllowException,
        exceptionReason: this.inlineAssignExceptionReason.trim(),
        countsTowardQuota,
        quotaExemptReason,
      });
      this.pendingAssignment = null;
      this.pendingAssignDate = '';
      this.resetPendingAssignmentFields();
    } catch {
      this.pendingAssignment = null;
      this.pendingAssignDate = '';
      this.resetPendingAssignmentFields();
    } finally {
      this.isConfirmingAssign = false;
    }
  };

  performInlineAssignTechnician = async (
    order: WorkOrder,
    techId: string,
    scheduledDate?: string,
    unassignOptions?: {
      wasInRoute?: boolean | null;
      mctStatusId?: string;
      notes?: string;
      swapOldTechWasInRoute?: boolean;
      allowException?: boolean;
      exceptionReason?: string;
      countsTowardQuota?: boolean;
      quotaExemptReason?: string;
    }
  ): Promise<void> => {
    const previousTechId = order.scheduled_technician_id;
    const previousTechName = order.scheduled_technician_name;
    const previousStatus = order.mct_status_code;
    const previousDate = order.scheduled_date;
    const tech = catalogsStore.technicians.find((t) => t.id === techId);
    const isUnassigning = !techId;

    if (
      isUnassigning &&
      previousTechId &&
      (unassignOptions?.wasInRoute === null || unassignOptions?.wasInRoute === undefined)
    ) {
      appSession.showNotification(
        'Debes indicar si el técnico alcanzó a andar la orden en ruta o si fue una corrección administrativa.',
        'warning',
        'Validación Requerida'
      );
      throw new Error('Validación de ruta requerida');
    }

    const finalDate = isUnassigning ? null : scheduledDate || order.scheduled_date || null;
    const isSwappingTech = Boolean(!isUnassigning && previousTechId && techId !== previousTechId);
    const selectedRouteLabel = catalogsStore.statuses.find(
      (s) => s.id === unassignOptions?.mctStatusId
    );

    order.scheduled_technician_id = isUnassigning ? null : techId;
    order.scheduled_technician_name = tech ? tech.full_name : null;
    order.scheduled_date = finalDate;
    if (isUnassigning) {
      order.scheduled_date = null;
    }
    const targetStatus = isUnassigning
      ? 'POR_PROGRAMAR'
      : order.mct_status_code && order.mct_status_code !== 'POR_PROGRAMAR'
        ? order.mct_status_code
        : 'PROGRAMADA';

    let auditNote = '';
    let routeOptions:
      | {
          was_in_route?: boolean;
          route_mct_status_id?: string | null;
          is_reschedule?: boolean;
          allow_exception?: boolean;
          exception_reason?: string | null;
          counts_toward_quota?: boolean;
          quota_exempt_reason?: string | null;
        }
      | undefined = undefined;

    if (isUnassigning) {
      const wentInRoute = unassignOptions?.wasInRoute === true;
      const customNote = unassignOptions?.notes ? ` • Nota: ${unassignOptions.notes}` : '';
      const labelTxt =
        wentInRoute && selectedRouteLabel ? ` • Etiqueta: ${selectedRouteLabel.name}` : '';
      auditNote = wentInRoute
        ? `Desasignada tras recorrido en ruta (anterior: ${previousTechName || 'Técnico'})${labelTxt}${customNote}`
        : `Desasignación administrativa — No salió a ruta (anterior: ${previousTechName || 'Técnico'})${customNote}`;
      routeOptions = {
        was_in_route: wentInRoute,
        route_mct_status_id:
          wentInRoute && unassignOptions?.mctStatusId ? unassignOptions.mctStatusId : null,
      };
    } else if (isSwappingTech) {
      const oldWent = unassignOptions?.swapOldTechWasInRoute === true;
      const customNote = unassignOptions?.notes ? ` • Nota: ${unassignOptions.notes}` : '';
      const labelTxt =
        oldWent && selectedRouteLabel ? ` • Etiqueta: ${selectedRouteLabel.name}` : '';
      const excTxt =
        unassignOptions?.allowException && unassignOptions?.exceptionReason
          ? ` • [EXCEPCIÓN MCT: ${unassignOptions.exceptionReason}]`
          : '';
      const warTxt =
        unassignOptions?.countsTowardQuota === false
          ? ' • [GARANTÍA PROVEEDOR - EXENTA DE CUPO]'
          : '';
      auditNote = `Reasignado de ${previousTechName || 'Técnico'} a ${tech?.full_name || 'Técnico'} para el ${formatDate(finalDate)} (${oldWent ? 'técnico anterior sí la anduvo en ruta' : 'traspaso administrativo sin salida previa'}${labelTxt}${customNote})${excTxt}${warTxt}`;
      routeOptions = {
        was_in_route: oldWent,
        route_mct_status_id:
          oldWent && unassignOptions?.mctStatusId ? unassignOptions.mctStatusId : null,
        allow_exception: unassignOptions?.allowException,
        exception_reason: unassignOptions?.exceptionReason || null,
        counts_toward_quota: unassignOptions?.countsTowardQuota,
        quota_exempt_reason: unassignOptions?.quotaExemptReason || null,
      };
    } else {
      const excTxt =
        unassignOptions?.allowException && unassignOptions?.exceptionReason
          ? ` • [EXCEPCIÓN MCT: ${unassignOptions.exceptionReason}]`
          : '';
      const warTxt =
        unassignOptions?.countsTowardQuota === false
          ? ' • [GARANTÍA PROVEEDOR - EXENTA DE CUPO]'
          : '';
      auditNote = tech
        ? `Asignado directamente a ${tech.full_name} para el ${formatDate(finalDate)}${excTxt}${warTxt}`
        : `Asignación modificada`;
      if (unassignOptions?.allowException || unassignOptions?.countsTowardQuota !== undefined) {
        routeOptions = {
          allow_exception: unassignOptions?.allowException,
          exception_reason: unassignOptions?.exceptionReason || null,
          counts_toward_quota: unassignOptions?.countsTowardQuota,
          quota_exempt_reason: unassignOptions?.quotaExemptReason || null,
        };
      }
    }

    const finalRouteOptions = {
      ...(routeOptions || {}),
      ...(typeof order.version === 'number' ? { expected_version: order.version } : {}),
    };

    try {
      await updateOrderMctStatus(
        order.id,
        targetStatus,
        finalDate || undefined,
        isUnassigning ? null : techId,
        auditNote,
        isUnassigning,
        isUnassigning,
        finalRouteOptions
      );
      await this.loadOrders();
      await catalogsStore.loadTechnicians();
      await catalogsStore.loadStatuses();
      await catalogsStore.loadMctDailyAvailability(catalogsStore.mctAvailabilityDate, 'strip');
      emitDomainEvent('dashboard:techProdReload');
      appSession.showNotification(
        tech
          ? `Orden asignada a ${tech.full_name} para el ${formatDate(finalDate)}`
          : unassignOptions?.wasInRoute
            ? 'Técnico desasignado. Se conservó el registro de que SÍ la anduvo en ruta.'
            : 'Técnico desasignado sin afectar el registro de ruta del técnico.',
        'info',
        isUnassigning ? 'Técnico Desasignado' : 'Asignación Actualizada'
      );
    } catch (err: any) {
      order.scheduled_technician_id = previousTechId;
      order.scheduled_technician_name = previousTechName;
      order.scheduled_date = previousDate;
      order.mct_status_code = previousStatus;
      appSession.handleOrderMutationError(err, 'Error al modificar asignación');
      throw err;
    }
  };

  // === BATCH SCHEDULE & UNASSIGN ===
  private initializeBatchSelection(customOrders?: WorkOrder[]): void {
    if (customOrders && customOrders.length > 0) {
      const nextIds = new Set(customOrders.map((o) => o.id));
      this.batchSourceOrders = customOrders;
      this.selectedOrderIds = nextIds;
      this.selectedOrderVersions = mergeSelectedOrderVersions({}, customOrders, nextIds);
    } else {
      this.batchSourceOrders = null;
    }
  }

  private openBatchScheduleWithSelection(customOrders?: WorkOrder[]): void {
    if (!appSession.ensureCanManageOrders('programar órdenes en lote')) return;
    this.initializeBatchSelection(customOrders);
    if (this.selectedOrderIds.size === 0) return;
    appSession.clearConflictReview('batch_schedule');
    this.batchExpectedVersions =
      appSession.buildExpectedVersionsMap(Array.from(this.selectedOrderIds)) ?? {};
    this.batchTechnicianId = '';

    const selectedOrders = this.getBatchCandidateOrders().filter((o) =>
      this.selectedOrderIds.has(o.id)
    );
    let latestDetected = '';
    for (const ord of selectedOrders) {
      const d = this.getOrderDetectedDate(ord);
      if (d && (!latestDetected || d > latestDetected)) {
        latestDetected = d;
      }
    }
    this.batchMinDate = latestDetected;

    const todayStr = new Date().toISOString().split('T')[0];
    this.batchScheduledDate =
      this.batchMinDate && todayStr < this.batchMinDate ? this.batchMinDate : todayStr;
    this.batchNotes = '';
    this.batchAllowException = false;
    this.batchExceptionReason = '';
    this.batchWarrantyAttribution = null;
    this.batchPriorityLevel = '';
    this.isBatchScheduleModalOpen = true;
  }

  openBatchScheduleModal = (): void => {
    this.openBatchScheduleWithSelection();
  };

  openBatchScheduleModalForOrders = (customOrders: WorkOrder[]): void => {
    if (customOrders.length === 0) return;
    this.openBatchScheduleWithSelection(customOrders);
  };

  closeBatchScheduleModal = (): void => {
    appSession.clearConflictReview('batch_schedule');
    this.isBatchScheduleModalOpen = false;
    if (this.batchSourceOrders) {
      this.batchSourceOrders = null;
      this.clearBatchSelection();
    }
  };

  private openBatchUnassignWithSelection(customOrders?: WorkOrder[]): void {
    if (!appSession.ensureCanManageOrders('desasignar órdenes en lote')) return;
    this.initializeBatchSelection(customOrders);
    if (this.selectedOrderIds.size === 0) return;
    appSession.clearConflictReview('batch_unassign');
    this.batchExpectedVersions =
      appSession.buildExpectedVersionsMap(Array.from(this.selectedOrderIds)) ?? {};
    this.batchUnassignWasInRoute = null;
    this.batchUnassignMctStatusId = '';
    this.batchUnassignNotes = '';
    this.isBatchUnassignModalOpen = true;
  }

  openBatchUnassignModal = (): void => {
    this.openBatchUnassignWithSelection();
  };

  openBatchUnassignModalForOrders = (customOrders: WorkOrder[]): void => {
    if (customOrders.length === 0) return;
    this.openBatchUnassignWithSelection(customOrders);
  };

  closeBatchUnassignModal = (): void => {
    appSession.clearConflictReview('batch_unassign');
    this.isBatchUnassignModalOpen = false;
    this.batchUnassignWasInRoute = null;
    this.batchUnassignMctStatusId = '';
    this.batchUnassignNotes = '';
    if (this.batchSourceOrders) {
      this.batchSourceOrders = null;
      this.clearBatchSelection();
    }
  };

  handleBatchSchedule = async (): Promise<void> => {
    if (this.selectedOrderIds.size === 0) return;
    if (!this.batchTechnicianId) {
      appSession.showNotification(
        'Por favor selecciona un técnico del catálogo para asignar el lote.',
        'warning',
        'Técnico Requerido'
      );
      return;
    }
    if (!this.batchScheduledDate) {
      appSession.showNotification(
        'La fecha de programación de visita es OBLIGATORIA para asignar el lote.',
        'warning',
        'Fecha Requerida'
      );
      return;
    }
    if (this.batchMinDate && this.batchScheduledDate < this.batchMinDate) {
      appSession.showNotification(
        `La fecha de programación (${formatDate(this.batchScheduledDate)}) no puede ser anterior a la fecha en que el sistema detectó la orden (${formatDate(this.batchMinDate)}).`,
        'error',
        'Fecha Inválida'
      );
      return;
    }
    if (this.batchDispatchPreview?.needsWarrantyChoice) {
      appSession.showNotification(
        'Debes indicar si la Garantía incluida en el lote es responsabilidad del proveedor (Exenta) o ajena al proveedor.',
        'warning',
        'Validación de Garantía'
      );
      return;
    }
    if (this.batchDispatchPreview?.hasViolation) {
      if (!this.batchDispatchPreview.allowException) {
        appSession.showNotification(
          'El lote incumple las reglas contractuales de esta empresa y no permite excepciones.',
          'error',
          'Bloqueo Contractual'
        );
        return;
      }
      if (!this.batchAllowException || !this.batchExceptionReason.trim()) {
        appSession.showNotification(
          'Debes autorizar la Excepción MCT e ingresar el motivo obligatorio.',
          'warning',
          'Excepción Requerida'
        );
        return;
      }
    }

    const hasWarrantyChoice = Boolean(
      this.batchDispatchPreview?.hasIncomingWarranty && this.batchWarrantyAttribution !== null
    );
    const countsTowardQuota = hasWarrantyChoice
      ? this.batchWarrantyAttribution === 'external'
      : undefined;
    const quotaExemptReason =
      hasWarrantyChoice && this.batchWarrantyAttribution === 'provider'
        ? 'FALLA_PROVEEDOR'
        : undefined;

    const tech = catalogsStore.technicians.find((t) => t.id === this.batchTechnicianId);
    this.isBatchScheduling = true;
    try {
      const selectedIdsArr = Array.from(this.selectedOrderIds);
      const res = await batchScheduleOrders({
        order_ids: selectedIdsArr,
        scheduled_date: this.batchScheduledDate,
        scheduled_technician_id: this.batchTechnicianId,
        notes:
          this.batchNotes.trim() ||
          `Programación masiva a ${tech?.full_name || 'técnico'} para el ${formatDate(this.batchScheduledDate)}`,
        allow_exception: this.batchAllowException,
        exception_reason: this.batchAllowException
          ? this.batchExceptionReason.trim()
          : undefined,
        counts_toward_quota: countsTowardQuota,
        quota_exempt_reason: quotaExemptReason,
        priority_level: this.batchPriorityLevel ? Number(this.batchPriorityLevel) : undefined,
        expected_versions:
          Object.keys(this.batchExpectedVersions).length > 0
            ? this.batchExpectedVersions
            : appSession.buildExpectedVersionsMap(selectedIdsArr),
      });

      appSession.showNotification(
        `Programación exitosa: Se asignaron ${res.updated_count} órdenes a ${res.technician_name} para el ${formatDate(res.scheduled_date)}.`,
        'success',
        'Programación Exitosa'
      );
      appSession.clearConflictReview('batch_schedule');
      this.batchSourceOrders = null;
      this.clearBatchSelection();
      this.batchNotes = '';
      this.batchAllowException = false;
      this.batchExceptionReason = '';
      this.batchWarrantyAttribution = null;
      this.isBatchScheduleModalOpen = false;
      await catalogsStore.loadTechnicians();
      await this.loadOrders();
      await catalogsStore.loadStatuses();
      await catalogsStore.loadMctDailyAvailability(catalogsStore.mctAvailabilityDate, 'strip');
      emitDomainEvent('dashboard:techProdReload');
    } catch (e: any) {
      appSession.handleOrderMutationError(e, 'Error en programación masiva', 'batch_schedule');
    } finally {
      this.isBatchScheduling = false;
    }
  };

  handleBatchUnassign = async (): Promise<void> => {
    if (this.selectedOrderIds.size === 0) return;
    if (this.batchUnassignWasInRoute === null) {
      appSession.showNotification(
        'Debes validar si el técnico anduvo las órdenes en ruta o si fue una desasignación administrativa.',
        'warning',
        'Validación Requerida'
      );
      return;
    }
    this.isBatchUnassigning = true;
    try {
      const selectedLabel = catalogsStore.statuses.find(
        (s) => s.id === this.batchUnassignMctStatusId
      );
      const customNote = this.batchUnassignNotes.trim();
      const labelTxt =
        this.batchUnassignWasInRoute && selectedLabel ? ` • Etiqueta: ${selectedLabel.name}` : '';
      const noteTxt = customNote ? ` • Nota: ${customNote}` : '';
      const fullNotes = this.batchUnassignWasInRoute
        ? `Desasignación masiva tras recorrido en ruta${labelTxt}${noteTxt}`
        : `Desasignación masiva administrativa (no salieron a ruta)${noteTxt}`;

      const selectedIdsArr = Array.from(this.selectedOrderIds);
      const res = await batchUnassignOrders({
        order_ids: selectedIdsArr,
        notes: fullNotes,
        was_in_route: this.batchUnassignWasInRoute,
        mct_status_id:
          this.batchUnassignWasInRoute && this.batchUnassignMctStatusId
            ? this.batchUnassignMctStatusId
            : undefined,
        expected_versions:
          Object.keys(this.batchExpectedVersions).length > 0
            ? this.batchExpectedVersions
            : appSession.buildExpectedVersionsMap(selectedIdsArr),
      });

      appSession.showNotification(
        this.batchUnassignWasInRoute
          ? `Se desasignaron ${res.updated_count} órdenes conservando su registro en ruta.`
          : `Se desasignaron ${res.updated_count} órdenes limpiando el registro de ruta.`,
        'info',
        'Lote Desasignado'
      );
      appSession.clearConflictReview('batch_unassign');
      this.batchSourceOrders = null;
      this.clearBatchSelection();
      this.isBatchUnassignModalOpen = false;
      this.batchUnassignWasInRoute = null;
      this.batchUnassignMctStatusId = '';
      this.batchUnassignNotes = '';
      await catalogsStore.loadTechnicians();
      await this.loadOrders();
      await catalogsStore.loadStatuses();
      emitDomainEvent('dashboard:techProdReload');
    } catch (e: any) {
      appSession.handleOrderMutationError(e, 'Error en desasignación masiva', 'batch_unassign');
    } finally {
      this.isBatchUnassigning = false;
    }
  };

  // === EXCLUDE / RESTORE / DELETE ===
  openExcludeModal = (orderIds: string[]): void => {
    appSession.clearConflictReview('exclude');
    this.excludeExpectedVersions = appSession.buildExpectedVersionsMap(orderIds) ?? {};
    this.excludeOrderIds = orderIds;
    this.excludeReason = '';
    this.excludeTransferProgress = null;
    this.isExcludeModalOpen = true;
  };

  closeExcludeModal = (): void => {
    if (this.isExcludingOrders) return;
    appSession.clearConflictReview('exclude');
    this.excludeExpectedVersions = {};
    this.isExcludeModalOpen = false;
    this.excludeOrderIds = [];
    this.excludeReason = '';
    this.excludeTransferProgress = null;
  };

  handleConfirmExclude = async (): Promise<void> => {
    if (this.excludeOrderIds.length === 0 || this.isExcludingOrders) return;
    const targetIds = [...this.excludeOrderIds];
    const trimmedReason = this.excludeReason.trim();

    if (!appSession.canMoveOutOfEnse && !trimmedReason) {
      appSession.showNotification(
        'Debes indicar el motivo de la solicitud para que Supervisión pueda revisarla.',
        'warning',
        'Motivo Requerido'
      );
      return;
    }

    this.isExcludingOrders = true;
    try {
      if (appSession.canMoveOutOfEnse) {
        const expectedAll =
          Object.keys(this.excludeExpectedVersions).length > 0
            ? this.excludeExpectedVersions
            : appSession.buildExpectedVersionsMap(targetIds);
        let totalUpdated = 0;
        await runChunkedOrderTransfer(
          targetIds,
          'Trasladando a Fuera de Área',
          (v) => {
            this.excludeTransferProgress = v;
          },
          async (slice) => {
            const sliceVersions: Record<string, number> = {};
            if (expectedAll) {
              for (const id of slice) {
                if (typeof expectedAll[id] === 'number') sliceVersions[id] = expectedAll[id];
              }
            }
            const res = await batchExcludeFromEnse(
              slice,
              trimmedReason,
              true,
              Object.keys(sliceVersions).length > 0 ? sliceVersions : undefined
            );
            totalUpdated += res.updated_count;
          }
        );

        appSession.showNotification(
          `${totalUpdated} orden(es) trasladada(s) a la pestaña 'Fuera de Área'. No sumarán a métricas operativas.`,
          'success',
          'Orden Trasladada'
        );
        if (this.detailedOrder && targetIds.includes(this.detailedOrder.id)) {
          this.detailedOrder = {
            ...this.detailedOrder,
            is_excluded_from_ense: true,
            exclusion_reason: trimmedReason || 'No corresponde al área operativa / Otra división',
            version: (this.detailedOrder.version ?? 1) + 1,
          };
        }
        appSession.clearConflictReview('exclude');
        this.excludeExpectedVersions = {};
        this.isExcludeModalOpen = false;
        this.excludeOrderIds = [];
        this.excludeReason = '';
        this.clearBatchSelection();
        this.currentPage = 1;
        await Promise.allSettled([this.loadOrders(), catalogsStore.loadStatuses()]);
      } else {
        const expectedAll =
          Object.keys(this.excludeExpectedVersions).length > 0
            ? this.excludeExpectedVersions
            : appSession.buildExpectedVersionsMap(targetIds);
        let totalCreated = 0;
        let totalSkipped = 0;
        await runChunkedOrderTransfer(
          targetIds,
          'Enviando solicitud Fuera de Área',
          (v) => {
            this.excludeTransferProgress = v;
          },
          async (slice) => {
            const sliceVersions: Record<string, number> = {};
            if (expectedAll) {
              for (const id of slice) {
                if (typeof expectedAll[id] === 'number') sliceVersions[id] = expectedAll[id];
              }
            }
            const res = await createOutsideEnseRequests(
              slice,
              trimmedReason,
              Object.keys(sliceVersions).length > 0 ? sliceVersions : undefined
            );
            totalCreated += res.created_count;
            totalSkipped += res.skipped_existing_pending_count;
          }
        );
        const extraSkipped =
          totalSkipped > 0 ? ` (${totalSkipped} ya tenían solicitud pendiente)` : '';
        appSession.showNotification(
          `Se envió la solicitud para ${totalCreated} orden(es)${extraSkipped}. Seguirán visibles en tu cuadro y en los conteos hasta que Supervisión la apruebe.`,
          'success',
          'Solicitud Fuera de Área Enviada'
        );
        appSession.clearConflictReview('exclude');
        this.excludeExpectedVersions = {};
        this.isExcludeModalOpen = false;
        this.excludeOrderIds = [];
        this.excludeReason = '';
        this.clearBatchSelection();
        await Promise.allSettled([this.loadOrders()]);
        if (this.detailedOrder && targetIds.includes(this.detailedOrder.id)) {
          const refreshed = this.orders.find((o) => o.id === this.detailedOrder!.id);
          if (refreshed) this.detailedOrder = refreshed;
        }
        if (appSession.activeView === 'import') {
          emitDomainEvent('outsideRequests:reload', undefined);
        }
      }
    } catch (e: any) {
      appSession.handleOrderMutationError(
        e,
        appSession.canMoveOutOfEnse ? 'Error al trasladar orden' : 'Error al enviar solicitud',
        'exclude'
      );
    } finally {
      this.isExcludingOrders = false;
      this.excludeTransferProgress = null;
    }
  };

  handleRestoreToEnse = async (orderIds: string[]): Promise<void> => {
    if (orderIds.length === 0 || this.isRestoringToEnse) return;
    this.isRestoringToEnse = true;
    try {
      const expectedAll = appSession.buildExpectedVersionsMap(orderIds);
      let totalRestored = 0;
      await runChunkedOrderTransfer(
        orderIds,
        'Reincorporando a Mesa de Control',
        (v) => {
          this.excludeTransferProgress = v;
        },
        async (slice) => {
          const sliceVersions: Record<string, number> = {};
          if (expectedAll) {
            for (const id of slice) {
              if (typeof expectedAll[id] === 'number') sliceVersions[id] = expectedAll[id];
            }
          }
          const res = await batchExcludeFromEnse(
            slice,
            '',
            false,
            Object.keys(sliceVersions).length > 0 ? sliceVersions : undefined
          );
          totalRestored += res.updated_count;
        }
      );
      appSession.showNotification(
        `${totalRestored} orden(es) reincorporada(s) exitosamente a la Mesa de Control.`,
        'success',
        'Orden Reincorporada'
      );
      if (this.detailedOrder && orderIds.includes(this.detailedOrder.id)) {
        this.detailedOrder = {
          ...this.detailedOrder,
          is_excluded_from_ense: false,
          exclusion_reason: null,
          version: (this.detailedOrder.version ?? 1) + 1,
        };
      }
      this.clearBatchSelection();
      this.currentPage = 1;
      await this.loadOrders();
      await catalogsStore.loadStatuses();
      if (appSession.activeView === 'dashboard') {
        emitDomainEvent('dashboard:reload');
      }
    } catch (e: any) {
      appSession.handleOrderMutationError(e, 'Error al reincorporar orden');
    } finally {
      this.isRestoringToEnse = false;
      this.excludeTransferProgress = null;
    }
  };

  handleDeleteOrder = (order: WorkOrder): void => {
    appSession.requestDeleteConfirmation(
      '¿Eliminar Orden de Trabajo Permanentemente?',
      `¿Confirmas la eliminación definitiva de la orden #${order.sequential} (Cliente: ${order.customer_name || 'Desconocido'}, Código: ${order.customer_code})? Esta acción borrará el registro de la base de datos de manera permanente e irreversible.`,
      async () => {
        this.isDeletingOrders = true;
        try {
          const expectedVer = appSession.findOrderVersion(order.id) ?? order.version;
          await deleteOrder(order.id, expectedVer);
          appSession.clearConflictReview('delete');
          appSession.showNotification(
            `Orden #${order.sequential} eliminada permanentemente.`,
            'success',
            'Orden Eliminada'
          );
          if (this.detailedOrder?.id === order.id) this.detailedOrder = null;
          const nextSel = new Set(this.selectedOrderIds);
          nextSel.delete(order.id);
          this.selectedOrderIds = nextSel;
          const nextVers = { ...this.selectedOrderVersions };
          delete nextVers[order.id];
          this.selectedOrderVersions = nextVers;
          await this.loadOrders();
          await catalogsStore.loadStatuses();
          if (appSession.activeView === 'dashboard') {
            emitDomainEvent('dashboard:reload');
          }
        } catch (e: any) {
          appSession.handleOrderMutationError(e, 'Error al eliminar orden', 'delete');
        } finally {
          this.isDeletingOrders = false;
        }
      }
    );
  };

  handleBatchDeleteOrders = (orderIds: string[]): void => {
    if (orderIds.length === 0) return;
    appSession.requestDeleteConfirmation(
      '¿Eliminar Órdenes Seleccionadas?',
      `¿Confirmas la eliminación permanente de ${orderIds.length} orden(es) de trabajo seleccionada(s)? Esta acción borrará los registros de la base de datos de forma irreversible.`,
      async () => {
        this.isDeletingOrders = true;
        try {
          const expectedVersions = appSession.buildExpectedVersionsMap(orderIds);
          const res = await batchDeleteOrders(orderIds, expectedVersions);
          appSession.clearConflictReview('delete');
          appSession.showNotification(
            `${res.deleted_count} orden(es) eliminada(s) permanentemente.`,
            'success',
            'Órdenes Eliminadas'
          );
          this.clearBatchSelection();
          if (this.detailedOrder && orderIds.includes(this.detailedOrder.id)) {
            this.detailedOrder = null;
          }
          await this.loadOrders();
          await catalogsStore.loadStatuses();
          if (appSession.activeView === 'dashboard') {
            emitDomainEvent('dashboard:reload');
          }
        } catch (e: any) {
          appSession.handleOrderMutationError(e, 'Error al eliminar lote', 'delete');
        } finally {
          this.isDeletingOrders = false;
        }
      }
    );
  };

  handleDeleteAllExcludedOrders = (): void => {
    const scopeTotal =
      this.excludedScopeCount > 0 ? this.excludedScopeCount : this.countFueraEnse;
    if (scopeTotal === 0) return;
    const scopeNote =
      scopeTotal !== this.countFueraEnse
        ? ` (${this.countFueraEnse} visibles bajo tu filtro actual, ${scopeTotal} en total dentro de tu alcance autorizado)`
        : '';
    appSession.requestDeleteConfirmation(
      '¿Vaciar Pestaña Fuera de Área?',
      `¿Confirmas la eliminación definitiva de TODAS las ${scopeTotal} órdenes actualmente en Fuera de Área${scopeNote}? Esta acción limpiará completamente la pestaña borrando todos estos registros de la base de datos.`,
      async () => {
        this.isDeletingOrders = true;
        try {
          const expectedSnapshotCount =
            this.excludedScopeCount > 0 ? this.excludedScopeCount : this.countFueraEnse;
          const res = await deleteAllExcludedOrders(
            expectedSnapshotCount,
            this.excludedSnapshotHash
          );
          appSession.clearConflictReview('delete');
          appSession.showNotification(
            `Se eliminaron ${res.deleted_count} orden(es) de Fuera de Área correctamente.`,
            'success',
            'Pestaña Vaciada'
          );
          this.clearBatchSelection();
          if (this.detailedOrder?.is_excluded_from_ense) this.detailedOrder = null;
          await this.loadOrders();
          await catalogsStore.loadStatuses();
          if (appSession.activeView === 'dashboard') {
            emitDomainEvent('dashboard:reload');
          }
        } catch (e: any) {
          appSession.handleOrderMutationError(e, 'Error al vaciar pestaña', 'delete');
        } finally {
          this.isDeletingOrders = false;
        }
      }
    );
  };

  // === ORDER DETAIL DRAWER ===
  openOrderDetail = async (
    order: WorkOrder,
    initialTab: 'overview' | 'history' = 'overview'
  ): Promise<void> => {
    appSession.clearConflictReview('drawer');
    this.detailedOrder = order;
    this.detailDrawerTab = appSession.canViewOrders ? initialTab : 'overview';
    this.orderHistoryFilter = 'ALL';
    this.isClientDetailsOpen = false;
    this.isServiceDetailsOpen = false;
    this.newLogStatus = order.mct_status_code || '';
    this.newLogTechId = order.scheduled_technician_id || '';
    this.newLogDate = order.scheduled_date || '';
    this.newLogNotes = '';
    this.drawerRouteWasInRoute = false;
    this.drawerRouteMctStatusId = '';
    this.resetDrawerDispatchFields();
    catalogsStore.drawerModalAvailability = [];
    this.orderLogs = [];
    this.orderLogsSummary = null;
    this.logsLoading = true;
    try {
      if (appSession.canViewOrders) {
        this.orderLogs = await fetchOrderLogs(order.id);
      } else {
        this.orderLogsSummary = await fetchOrderLogsSummary(order.id);
      }
    } catch (e) {
      console.error(e);
      this.orderLogs = [];
      this.orderLogsSummary = null;
    } finally {
      this.logsLoading = false;
    }
  };

  openOrderByIdOrCode = async (
    orderId: string,
    customerCode?: string,
    sequential?: string | null
  ): Promise<void> => {
    const localMatch = orderId ? this.orders.find((o) => o.id === orderId) : undefined;
    if (localMatch) {
      await this.openOrderDetail(localMatch, 'overview');
      return;
    }
    try {
      if (orderId) {
        try {
          const directOrder = await fetchOrderById(orderId);
          await this.openOrderDetail(directOrder, 'overview');
          return;
        } catch {
          // Intentar búsqueda textual
        }
      }
      const term = (sequential || customerCode || '').trim();
      if (term && appSession.canViewOrders) {
        for (const searchTab of ['todas', 'fuera_ense'] as const) {
          const res = await fetchOrders({ search: term, tab: searchTab, limit: 50 });
          const target =
            res.orders.find((o) => o.id === orderId) ||
            res.orders.find((o) => sequential && o.sequential === sequential) ||
            res.orders.find((o) => customerCode && o.customer_code === customerCode) ||
            res.orders[0];
          if (target) {
            await this.openOrderDetail(target, 'overview');
            return;
          }
        }
      }
      appSession.showNotification(
        'No se encontró la ficha completa dentro del alcance actual.',
        'info',
        'OT no disponible'
      );
    } catch (e: any) {
      appSession.showNotification(e?.message || 'Error al abrir ficha de OT', 'error', 'Error');
    }
  };

  openOrderHistoryFromSystemLog = async (log: SystemActivityLogItem): Promise<void> => {
    let target: WorkOrder | undefined = log.work_order_id
      ? this.orders.find((o) => o.id === log.work_order_id)
      : undefined;

    if (!target && log.work_order_id) {
      try {
        target = await fetchOrderById(log.work_order_id);
      } catch {
        // Intentar búsqueda textual si tiene acceso a Control de Órdenes
      }
    }

    if (!target && appSession.canViewOrders) {
      const term = (log.customer_code || log.order_sequential || '').trim();
      if (term) {
        for (const searchTab of ['todas', 'fuera_ense'] as const) {
          try {
            const res = await fetchOrders({ search: term, tab: searchTab, limit: 25 });
            target =
              res.orders.find((o) =>
                log.work_order_id ? o.id === log.work_order_id : false
              ) ||
              res.orders.find((o) => log.customer_code && o.customer_code === log.customer_code) ||
              res.orders[0];
            if (target) break;
          } catch {
            // Intentar siguiente ámbito
          }
        }
      }
    }

    if (target) {
      await this.openOrderDetail(target, appSession.canViewOrders ? 'history' : 'overview');
    } else {
      appSession.showNotification(
        'Esta orden fue eliminada o no pertenece a tus bases y sistemas asignados.',
        'warning',
        'OT No Disponible'
      );
    }
  };

  resetDrawerDispatchFields(): void {
    this.drawerAllowException = false;
    this.drawerExceptionReason = '';
    this.drawerWarrantyAttribution = null;
  }

  applyOriginMappedTechnician = (): void => {
    if (!this.detailedOrder?.jireh_mapped_technician_id) return;
    this.newLogTechId = this.detailedOrder.jireh_mapped_technician_id;
    if (!this.newLogDate) {
      const completedDay = this.detailedOrder.jireh_completed_at
        ? this.detailedOrder.jireh_completed_at.split('T')[0]
        : '';
      const detDate = this.getOrderDetectedDate(this.detailedOrder);
      const todayStr = new Date().toISOString().split('T')[0];
      let targetDate =
        this.detailedOrder.scheduled_date || completedDay || detDate || todayStr;
      if (detDate && targetDate < detDate) {
        targetDate = detDate;
      }
      this.newLogDate = targetDate;
    }
    this.drawerRouteWasInRoute = false;
    this.resetDrawerDispatchFields();
  };

  closeOrderDetail = (): void => {
    appSession.clearConflictReview('drawer');
    this.detailedOrder = null;
    this.detailDrawerTab = 'overview';
    this.orderHistoryFilter = 'ALL';
    this.orderLogs = [];
    this.orderLogsSummary = null;
    this.resetDrawerDispatchFields();
    catalogsStore.drawerModalAvailability = [];
  };

  handleSaveManualLog = async (): Promise<void> => {
    if (!appSession.ensureCanManageOrders('registrar gestiones en bitácora MCT')) return;
    if (!this.detailedOrder) return;
    const notesTrimmed = this.newLogNotes.trim();
    const originalDate = this.detailedOrder.scheduled_date || '';
    const isRescheduled = Boolean(this.newLogDate && this.newLogDate !== originalDate);

    if (this.newLogTechId && !this.newLogDate) {
      appSession.showNotification(
        'La fecha de programación es OBLIGATORIA al asignar un técnico a la orden.',
        'warning',
        'Fecha Requerida'
      );
      return;
    }

    const detDate = this.getOrderDetectedDate(this.detailedOrder);
    if (this.newLogDate && detDate && this.newLogDate < detDate) {
      appSession.showNotification(
        `La fecha de programación (${formatDate(this.newLogDate)}) no puede ser anterior a la fecha en que el sistema detectó la orden (${formatDate(detDate)}).`,
        'error',
        'Fecha Inválida'
      );
      return;
    }

    if (isRescheduled && !notesTrimmed) {
      appSession.showNotification(
        'La nota de gestión es OBLIGATORIA al reprogramar o asignar la fecha.',
        'warning',
        'Nota Requerida'
      );
      return;
    }

    if (this.drawerDispatchPreview?.needsWarrantyChoice) {
      appSession.showNotification(
        'Debes indicar si la Garantía es responsabilidad del proveedor (Exenta) o ajena al proveedor.',
        'warning',
        'Validación de Garantía'
      );
      return;
    }

    if (this.drawerDispatchPreview?.hasViolation) {
      if (!this.drawerDispatchPreview.allowException) {
        appSession.showNotification(
          'Esta asignación incumple las reglas contractuales de la empresa y no permite excepciones.',
          'error',
          'Bloqueo Contractual'
        );
        return;
      }
      if (!this.drawerAllowException || !this.drawerExceptionReason.trim()) {
        appSession.showNotification(
          'Debes autorizar la Excepción MCT e ingresar el motivo obligatorio.',
          'warning',
          'Excepción Requerida'
        );
        return;
      }
    }

    const hasWarrantyChoice = Boolean(
      this.drawerDispatchPreview?.hasIncomingWarranty && this.drawerWarrantyAttribution !== null
    );
    const countsTowardQuota = hasWarrantyChoice
      ? this.drawerWarrantyAttribution === 'external'
      : undefined;
    const quotaExemptReason =
      hasWarrantyChoice && this.drawerWarrantyAttribution === 'provider'
        ? 'FALLA_PROVEEDOR'
        : undefined;

    this.isSavingLog = true;
    try {
      const hadPrevTech = Boolean(this.detailedOrder.scheduled_technician_id);
      const isClearingTech = hadPrevTech && !this.newLogTechId;
      const isClearingDate = Boolean(originalDate) && !this.newLogDate;
      const isDrawerRouteEvent =
        hadPrevTech &&
        (!this.newLogTechId ||
          isRescheduled ||
          this.newLogTechId !== this.detailedOrder.scheduled_technician_id);

      const selectedDrawerRouteStatus =
        isDrawerRouteEvent && this.drawerRouteWasInRoute && this.drawerRouteMctStatusId
          ? catalogsStore.statuses.find((s) => s.id === this.drawerRouteMctStatusId)
          : undefined;

      await addOrderLog(this.detailedOrder.id, {
        notes: notesTrimmed || undefined,
        mct_status_code: selectedDrawerRouteStatus?.code || this.newLogStatus || undefined,
        scheduled_date: this.newLogDate || undefined,
        scheduled_technician_id: this.newLogTechId || undefined,
        clear_technician: isClearingTech ? true : undefined,
        clear_date: isClearingDate ? true : undefined,
        was_in_route: isDrawerRouteEvent ? this.drawerRouteWasInRoute : undefined,
        allow_exception: this.drawerAllowException ? true : undefined,
        exception_reason: this.drawerAllowException
          ? this.drawerExceptionReason.trim()
          : undefined,
        counts_toward_quota: countsTowardQuota,
        quota_exempt_reason: quotaExemptReason,
        expected_version: this.detailedOrder.version,
      });

      this.newLogNotes = '';
      this.drawerRouteWasInRoute = false;
      this.drawerRouteMctStatusId = '';
      this.resetDrawerDispatchFields();
      appSession.clearConflictReview('drawer');
      if (appSession.canViewOrders) {
        this.orderLogs = await fetchOrderLogs(this.detailedOrder.id);
        this.orderLogsSummary = null;
      }
      await catalogsStore.loadTechnicians();
      await this.loadOrders();
      await catalogsStore.loadStatuses();
      await catalogsStore.loadMctDailyAvailability(catalogsStore.mctAvailabilityDate, 'strip');
      if (this.newLogDate) {
        await catalogsStore.loadMctDailyAvailability(this.newLogDate, 'drawer');
      }
      emitDomainEvent('dashboard:techProdReload');
      let refreshed = this.orders.find((o) => o.id === this.detailedOrder!.id);
      if (!refreshed) {
        try {
          refreshed = await fetchOrderById(this.detailedOrder!.id);
        } catch {
          // Si ya no está disponible en el alcance actual, conservar ficha hasta cerrar
        }
      }
      if (refreshed) {
        this.detailedOrder = refreshed;
        this.newLogTechId = refreshed.scheduled_technician_id || '';
        this.newLogDate = refreshed.scheduled_date || '';
        this.newLogStatus = refreshed.mct_status_code || '';
      }
      appSession.showNotification(
        isClearingTech
          ? 'Técnico retirado de la orden y movimiento registrado en bitácora.'
          : 'Gestión registrada correctamente en la bitácora.',
        'success',
        isClearingTech ? 'Técnico Desasignado' : 'Gestión Guardada'
      );
    } catch (e: any) {
      if (String(e?.message || '').includes('REQUIERE_EXCEPCION_MCT') && this.newLogDate) {
        void catalogsStore.loadMctDailyAvailability(this.newLogDate, 'drawer');
      }
      appSession.handleOrderMutationError(e, 'Error al registrar gestión', 'drawer');
    } finally {
      this.isSavingLog = false;
    }
  };

  copyToClipboard = async (text: string, label: string): Promise<void> => {
    if (!text) return;
    try {
      if (navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(text);
        this.copiedText = label;
        if (this.ordersClipboardTimer !== null) {
          clearTimeout(this.ordersClipboardTimer);
        }
        this.ordersClipboardTimer = setTimeout(() => {
          this.ordersClipboardTimer = null;
          if (this.copiedText === label) this.copiedText = null;
        }, 2000);
      } else {
        appSession.showNotification(
          'El navegador no permite acceso directo al portapapeles.',
          'warning',
          'Portapapeles no disponible'
        );
      }
    } catch {
      appSession.showNotification('No se pudo copiar al portapapeles.', 'warning', 'Error de Portapapeles');
    }
  };
}

export const ordersStore = new OrdersStore();
