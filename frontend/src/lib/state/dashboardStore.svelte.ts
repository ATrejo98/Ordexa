import {
  discardTechnicianRouteHistory,
  exportDashboardExcelFile,
  fetchAvailableMonths,
  fetchDashboardCategoriesStats,
  fetchDashboardCustomerRecurrence,
  fetchDashboardGeneralStats,
  fetchDashboardKpis,
  fetchDashboardOrdersDrilldown,
  fetchDashboardSettings,
  fetchDashboardTechniciansProductivity,
  fetchDashboardZonesStats,
  fetchTechnicianDayOrders,
  fetchTopNeighborhoodsRepairs,
  fetchTopOldestOrders,
  fetchTopSubcategoryTypes,
  isIgnorableSessionOrAbortError,
  justifyTechnicianDayShortage,
  updateOrderWarrantyAudit,
} from '../api';
import { formatIsoDate as formatDate } from '../dateFormat';
import { matchesSmartFilter } from '../filterUtils';
import type { FilterOption } from '../SmartFilterDropdown.svelte';
import {
  classifyTechDayCellDisplay,
  getCategoryLabelBySubcategories,
  type TechProdCellMode,
} from '../uiHelpers';
import type {
  AvailableMonth,
  DashboardCategoriesStats,
  DashboardCustomerRecurrenceResponse,
  DashboardDrilldownOrder,
  DashboardGeneralStats,
  DashboardKpis,
  DashboardTechniciansProductivityResponse,
  DashboardZonesStatsResponse,
  RecurrenceCustomerGroup,
  TechnicianDayCell,
  TechnicianDayOrderDetail,
  TechnicianMonthlyRow,
  TopNeighborhoodRepair,
  TopOldestOrder,
  TopSubcategoryType,
  WarrantyAuditCustomerCase,
  WarrantyAuditStatus,
} from '../types';
import { appSession } from './appSession.svelte';
import { catalogsStore } from './catalogsStore.svelte';
import { emitDomainEvent, onDomainEvent } from './domainEvents';

export type DashboardTabId =
  | 'general'
  | 'order_types'
  | 'zones'
  | 'technicians'
  | 'recurrence'
  | 'warranties';

export class DashboardStore {
  activeDashboardTab = $state<DashboardTabId>('general');

  // === RECURRENCIA & AUDITORÍA DE GARANTÍAS ===
  recurrenceData = $state<DashboardCustomerRecurrenceResponse | null>(null);
  recurrenceLoading = $state<boolean>(false);
  recurrenceIncludeCanceled = $state<boolean>(false);
  recurrenceFromCategories = $state<Set<string>>(new Set());
  recurrenceFromMode = $state<'include' | 'exclude'>('include');
  recurrenceToCategories = $state<Set<string>>(new Set());
  recurrenceToMode = $state<'include' | 'exclude'>('include');
  recurrenceMaxDays = $state<string>('');
  recurrenceEarlyAdditionOnly = $state<boolean>(true);
  recurrenceEarlyAdditionDays = $state<number>(2);
  recurrenceSearch = $state<string>('');
  recurrenceSubView = $state<'customers' | 'transitions' | 'combos'>('customers');
  recurrenceShowAllCombos = $state<boolean>(false);
  warrantyAuditFilter = $state<'all' | 'pending' | 'is_warranty' | 'not_warranty'>('all');
  warrantyActorView = $state<'contractors' | 'technicians' | 'hidden'>('hidden');
  warrantyAuditSearch = $state<string>('');
  updatingWarrantyOrderId = $state<string | null>(null);
  warrantyNoteModal = $state<{
    orderId: string;
    auditStatus: WarrantyAuditStatus;
    title: string;
    subtitle: string;
    placeholder: string;
    notes: string;
  } | null>(null);
  selectedRecurrenceCustomer = $state<RecurrenceCustomerGroup | null>(null);
  selectedWarrantyCase = $state<WarrantyAuditCustomerCase | null>(null);

  // === ANALÍTICA POR ZONAS Y BASES ===
  zonesStats = $state<DashboardZonesStatsResponse | null>(null);
  zonesStatsLoading = $state<boolean>(false);
  dashboardZoneMode = $state<'colonia' | 'sector'>('colonia');
  dashboardZonesStatusScope = $state<'ALL' | 'OPEN' | 'EXECUTED'>('ALL');
  selectedZoneBaseFilter = $state<string>('ALL');
  zoneSearchQuery = $state<string>('');
  activeDrilldownZoneParams = $state<{
    zoneName: string;
    baseName: string;
    zoneMode: 'colonia' | 'sector';
    category?: string;
    statusScope: 'ALL' | 'OPEN' | 'EXECUTED';
    ignoreDateFilter?: boolean;
  } | null>(null);

  filteredZoneBases = $derived.by(() => {
    if (!this.zonesStats) return [];
    if (this.selectedZoneBaseFilter === 'ALL') return this.zonesStats.bases;
    const filtered = this.zonesStats.bases.filter(
      (b) =>
        b.base_name === this.selectedZoneBaseFilter || b.base_id === this.selectedZoneBaseFilter
    );
    return filtered.length > 0 ? filtered : this.zonesStats.bases;
  });

  // === PRODUCTIVIDAD DIARIA Y RUTA DE TÉCNICOS ===
  techProdData = $state<DashboardTechniciansProductivityResponse | null>(null);
  techProdLoading = $state<boolean>(false);
  techProdContractors = $state<Set<string>>(new Set());
  techProdContractorMode = $state<'include' | 'exclude'>('include');
  techProdTechnicians = $state<Set<string>>(new Set());
  techProdTechnicianMode = $state<'include' | 'exclude'>('include');
  techProdCategories = $state<Set<string>>(new Set());
  techProdCategoryMode = $state<'include' | 'exclude'>('include');
  techProdOnlyWithActivity = $state<boolean>(true);
  techProdCellMode = $state<TechProdCellMode>('meta');
  techProdHighlightedDay = $state<number | null>(null);

  // === MODAL DE DETALLE DIARIO DEL TÉCNICO ===
  techDayModalData = $state<{
    technician_id: string;
    full_name: string;
    code: string;
    contractor_name: string;
    base_name: string;
    date_from: string;
    date_to: string;
    title_date: string;
    total_executed: number;
    total_route: number;
  } | null>(null);
  techDayOrders = $state<TechnicianDayOrderDetail[]>([]);
  techDayOrdersLoading = $state<boolean>(false);
  techDayStatusFilter = $state<
    'ALL' | 'EJECUTADA' | 'NO_CONCRETADA_RUTA' | 'REPROGRAMADA' | 'ANULADA' | 'ASIGNADA_ABIERTA'
  >('ALL');
  techDaySearchQuery = $state<string>('');
  discardingRouteId = $state<string | null>(null);
  confirmDiscardRouteId = $state<string | null>(null);
  techDayModalCell = $state<TechnicianDayCell | null>(null);
  shortageJustificationNote = $state<string>('');
  isSavingShortageJustification = $state<boolean>(false);

  filteredTechDayOrders = $derived.by(() => {
    let list = this.techDayOrders;
    if (this.techDayStatusFilter !== 'ALL') {
      list = list.filter((o) => o.day_status === this.techDayStatusFilter);
    }
    const q = this.techDaySearchQuery.trim().toLowerCase();
    if (q) {
      list = list.filter(
        (o) =>
          o.customer_code.toLowerCase().includes(q) ||
          (o.customer_name && o.customer_name.toLowerCase().includes(q)) ||
          (o.colonia && o.colonia.toLowerCase().includes(q)) ||
          o.order_type.toLowerCase().includes(q) ||
          (o.mct_label && o.mct_label.toLowerCase().includes(q)) ||
          (o.notes && o.notes.toLowerCase().includes(q))
      );
    }
    return list;
  });

  techProdFilteredTechOptions = $derived.by(() => {
    if (this.techProdContractors.size === 0) return catalogsStore.technicians;
    return catalogsStore.technicians.filter((t) =>
      matchesSmartFilter(
        this.techProdContractors,
        this.techProdContractorMode,
        t.contractor_id || '',
        false
      )
    );
  });

  techProdTechOptions = $derived<FilterOption[]>(
    this.techProdFilteredTechOptions.map((t) => ({
      id: t.id,
      label: t.full_name,
      sublabel: t.code || undefined,
    }))
  );

  techProdMaxDailyTotal = $derived.by(() => {
    if (!this.techProdData || this.techProdData.daily_totals.length === 0) return 1;
    let m = 1;
    for (const d of this.techProdData.daily_totals) {
      if (d.route_total_count > m) m = d.route_total_count;
      if (d.executed_count > m) m = d.executed_count;
    }
    return m;
  });

  // === GENERAL STATS, CATEGORÍAS, PERÍODO Y KPIS ===
  generalStats = $state<DashboardGeneralStats | null>(null);
  generalStatsLoading = $state<boolean>(false);
  maxGeneralStatusVal = $derived.by(() => {
    if (!this.generalStats) return 1;
    return Math.max(
      ...this.generalStats.statuses.map((s) => s.count),
      this.generalStats.unmapped_count || 0,
      1
    );
  });

  dashboardCategoriesStats = $state<DashboardCategoriesStats | null>(null);
  dashboardCategoriesStatsLoading = $state<boolean>(false);
  selectedTopCategoryFilter = $state<string>('ALL');
  dashboardPeriodMode = $state<'ALL' | 'THIS_MONTH' | 'LAST_MONTH' | 'LAST_30_DAYS' | 'CUSTOM'>(
    'ALL'
  );
  dashboardCustomType = $state<'month' | 'range'>('month');
  dashboardDateFrom = $state<string>('');
  dashboardDateTo = $state<string>('');
  dashboardMonth = $state<string>('');
  availableMonths = $state<AvailableMonth[]>([]);
  dashboardKpis = $state<DashboardKpis>({
    total: 0,
    finalizadas: 0,
    programadas: 0,
    pendientes: 0,
    anuladas: 0,
  });
  dashboardKpisLoading = $state<boolean>(false);
  isExportingExcel = $state<boolean>(false);

  // === TOPS DE ANALÍTICA ===
  topNeighborhoods = $state<TopNeighborhoodRepair[]>([]);
  topNeighborhoodsLoading = $state<boolean>(false);
  topOldestOrders = $state<TopOldestOrder[]>([]);
  topOldestOrdersLoading = $state<boolean>(false);
  selectedSubcategoryForTop = $state<string>('REPARACION');
  topSubcategoryTypes = $state<TopSubcategoryType[]>([]);
  topSubcategoryTypesLoading = $state<boolean>(false);

  // === DRILLDOWN MODAL ===
  isDrilldownModalOpen = $state<boolean>(false);
  drilldownTitle = $state<string>('');
  drilldownSubtitle = $state<string>('');
  drilldownOrders = $state<DashboardDrilldownOrder[]>([]);
  drilldownLoading = $state<boolean>(false);
  drilldownSearchQuery = $state<string>('');

  filteredDrilldownOrders = $derived(
    this.drilldownOrders.filter((o) => {
      if (!this.drilldownSearchQuery.trim()) return true;
      const q = this.drilldownSearchQuery.toLowerCase();
      return (
        o.customer_code.toLowerCase().includes(q) ||
        (o.sequential && o.sequential.toLowerCase().includes(q)) ||
        (o.customer_name && o.customer_name.toLowerCase().includes(q)) ||
        (o.colonia && o.colonia.toLowerCase().includes(q)) ||
        (o.sector && o.sector.toLowerCase().includes(q)) ||
        (o.scheduled_technician_name && o.scheduled_technician_name.toLowerCase().includes(q)) ||
        o.order_type.toLowerCase().includes(q)
      );
    })
  );

  recurrenceCategoryFilterOptions = $derived<FilterOption[]>(
    (this.recurrenceData?.category_options || []).map((cat) => ({
      id: cat.code,
      label: cat.name,
      sublabel: `${cat.count} OTs`,
      color: cat.color,
    }))
  );

  filteredWarrantyCustomerCases = $derived.by(() => {
    const rawCases = this.recurrenceData?.warranty_audit?.customer_cases || [];
    const q = this.warrantyAuditSearch.trim().toLowerCase();
    const searched = q
      ? rawCases.filter((c) => {
          const baseText = [
            c.customer_code,
            c.customer_name || '',
            c.base_name || '',
            c.primary_rule_summary || '',
            c.latest_notes_preview || '',
            ...c.orders.flatMap((o) => [
              o.sequential || '',
              o.order_type,
              o.category_label,
              o.tech_name || '',
              o.contractor_name || '',
              o.notes_summary || '',
              o.matched_rule_label || '',
              o.warranty_audit_notes || '',
            ]),
          ]
            .join(' ')
            .toLowerCase();
          return baseText.includes(q);
        })
      : rawCases;

    if (this.warrantyAuditFilter === 'pending') {
      return searched.filter((c) => c.pending_count > 0);
    }
    if (this.warrantyAuditFilter === 'is_warranty') {
      return searched.filter((c) => c.confirmed_count > 0);
    }
    if (this.warrantyAuditFilter === 'not_warranty') {
      return searched.filter(
        (c) => c.rejected_count > 0 && c.confirmed_count === 0 && c.pending_count === 0
      );
    }
    return searched;
  });

  private fetchControllers = new Map<string, AbortController>();
  private fetchSeqs = new Map<string, number>();

  private beginAbortableRequest(key: string): {
    controller: AbortController;
    isCurrent: () => boolean;
    cleanup: () => void;
  } {
    this.fetchControllers.get(key)?.abort();
    const controller = new AbortController();
    this.fetchControllers.set(key, controller);
    const seq = (this.fetchSeqs.get(key) ?? 0) + 1;
    this.fetchSeqs.set(key, seq);
    const startGen = appSession.sessionGeneration;
    return {
      controller,
      isCurrent: () =>
        this.fetchSeqs.get(key) === seq && appSession.sessionGeneration === startGen,
      cleanup: () => {
        if (this.fetchControllers.get(key) === controller) {
          this.fetchControllers.delete(key);
        }
      },
    };
  }

  constructor() {
    appSession.registerSessionResetHook(() => this.reset());
    appSession.registerOrderVersionLookup((id) => this.findOrderVersionInDashboard(id));
    onDomainEvent('dashboard:reload', () => {
      void this.loadAllDashboardData();
    });
    onDomainEvent('dashboard:zonesReload', () => {
      void this.loadDashboardZonesStats();
    });
    onDomainEvent('dashboard:techProdReload', () => {
      if (this.techProdData && appSession.canViewDashTechs) {
        void this.loadDashboardTechniciansProductivity();
      }
      if (this.isDrilldownModalOpen && this.activeDrilldownZoneParams) {
        void this.reloadActiveDrilldown();
      }
      if (this.zonesStats && appSession.canViewDashZones) {
        void this.loadDashboardZonesStats();
      }
    });
    onDomainEvent('dashboard:categoriesReload', () => {
      void this.loadDashboardCategoriesStats();
    });
    onDomainEvent('dashboard:openZoneDrilldown', (p) => {
      void this.openDrilldownForZone(
        p.zoneName,
        p.baseName,
        p.category,
        p.statusScope ?? 'ALL',
        p.mode,
        p.bypassPeriodFilter ?? false
      );
    });
    onDomainEvent('catalogs:warrantyRulesChanged', () => {
      if (this.recurrenceData && (appSession.canViewDashWarranties || appSession.canViewDashRecurrence)) {
        void this.loadDashboardCustomerRecurrence();
      }
    });
  }

  private findOrderVersionInDashboard(orderId: string): number | undefined {
    const drillMatch = this.drilldownOrders.find((o) => o.id === orderId)?.version;
    if (typeof drillMatch === 'number' && Number.isFinite(drillMatch) && drillMatch > 0) {
      return drillMatch;
    }
    const itemMatch = this.recurrenceData?.warranty_audit?.items?.find((i) => i.id === orderId)?.version;
    if (typeof itemMatch === 'number' && Number.isFinite(itemMatch) && itemMatch > 0) {
      return itemMatch;
    }
    if (this.recurrenceData) {
      for (const cust of this.recurrenceData.customers || []) {
        const match = cust.orders?.find((o) => o.id === orderId);
        if (match && typeof match.version === 'number' && Number.isFinite(match.version) && match.version > 0) {
          return match.version;
        }
      }
      for (const wCase of this.recurrenceData.warranty_audit?.customer_cases || []) {
        const match = wCase.orders?.find((o) => o.id === orderId);
        if (match && typeof match.version === 'number' && Number.isFinite(match.version) && match.version > 0) {
          return match.version;
        }
      }
    }
    return undefined;
  }

  reset(): void {
    for (const ctrl of this.fetchControllers.values()) {
      ctrl.abort();
    }
    this.fetchControllers.clear();
    for (const [k, v] of this.fetchSeqs.entries()) {
      this.fetchSeqs.set(k, v + 1);
    }
    this.generalStatsLoading = false;
    this.dashboardCategoriesStatsLoading = false;
    this.zonesStatsLoading = false;
    this.recurrenceLoading = false;
    this.dashboardKpisLoading = false;
    this.techProdLoading = false;
    this.topNeighborhoodsLoading = false;
    this.topOldestOrdersLoading = false;
    this.topSubcategoryTypesLoading = false;
    this.generalStats = null;
    this.dashboardCategoriesStats = null;
    this.zonesStats = null;
    this.recurrenceData = null;
    this.techProdData = null;
    this.selectedRecurrenceCustomer = null;
    this.selectedWarrantyCase = null;
    this.warrantyNoteModal = null;
    this.techDayModalData = null;
    this.techDayOrders = [];
    this.techDayModalCell = null;
    this.isDrilldownModalOpen = false;
    this.drilldownOrders = [];
    this.activeDrilldownZoneParams = null;
    this.dashboardKpis = {
      total: 0,
      finalizadas: 0,
      programadas: 0,
      pendientes: 0,
      anuladas: 0,
    };
    this.topNeighborhoods = [];
    this.topOldestOrders = [];
    this.topSubcategoryTypes = [];
    this.availableMonths = [];
    this.selectedZoneBaseFilter = 'ALL';
    this.activeDashboardTab = appSession.getFirstAllowedDashboardTab();
  }

  syncMonthToRange(monthStr: string): void {
    if (!monthStr || !monthStr.includes('-')) return;
    const parts = monthStr.split('-');
    const y = parseInt(parts[0], 10);
    const m = parseInt(parts[1], 10);
    if (isNaN(y) || isNaN(m)) return;
    const lastDay = new Date(y, m, 0).getDate();
    this.dashboardDateFrom = `${parts[0]}-${String(m).padStart(2, '0')}-01`;
    this.dashboardDateTo = `${parts[0]}-${String(m).padStart(2, '0')}-${String(lastDay).padStart(2, '0')}`;
  }

  formatMonthName(monthStr: string): string {
    if (!monthStr || !monthStr.includes('-')) return monthStr;
    const [y, m] = monthStr.split('-');
    const monthNames = [
      'Enero', 'Febrero', 'Marzo', 'Abril', 'Mayo', 'Junio',
      'Julio', 'Agosto', 'Septiembre', 'Octubre', 'Noviembre', 'Diciembre',
    ];
    const idx = parseInt(m, 10) - 1;
    return idx >= 0 && idx < 12 ? `${monthNames[idx]} ${y}` : monthStr;
  }

  getDashboardDateParams(): { date_from?: string; date_to?: string; month?: string } {
    const now = new Date();
    if (this.dashboardPeriodMode === 'THIS_MONTH') {
      const year = now.getFullYear();
      const month = String(now.getMonth() + 1).padStart(2, '0');
      return { month: `${year}-${month}` };
    } else if (this.dashboardPeriodMode === 'LAST_MONTH') {
      const prevDate = new Date(now.getFullYear(), now.getMonth() - 1, 1);
      const year = prevDate.getFullYear();
      const month = String(prevDate.getMonth() + 1).padStart(2, '0');
      return { month: `${year}-${month}` };
    } else if (this.dashboardPeriodMode === 'LAST_30_DAYS') {
      const past30 = new Date(now.getTime() - 30 * 24 * 60 * 60 * 1000);
      return {
        date_from: past30.toISOString().slice(0, 10),
        date_to: now.toISOString().slice(0, 10),
      };
    } else if (this.dashboardPeriodMode === 'CUSTOM') {
      if (this.dashboardCustomType === 'range' && (this.dashboardDateFrom || this.dashboardDateTo)) {
        return {
          date_from: this.dashboardDateFrom || undefined,
          date_to: this.dashboardDateTo || undefined,
        };
      } else if (this.dashboardMonth) {
        return { month: this.dashboardMonth };
      } else if (this.dashboardDateFrom || this.dashboardDateTo) {
        return {
          date_from: this.dashboardDateFrom || undefined,
          date_to: this.dashboardDateTo || undefined,
        };
      }
    }
    return {};
  }

  loadDashboardSettingsData = async (): Promise<void> => {
    await catalogsStore.loadDashboardSettingsData();
  };

  handleChangeLocalDashboardTopLimit = async (newLimit: number): Promise<void> => {
    catalogsStore.dashboardTopLimit = newLimit;
    try {
      await Promise.all([
        this.loadTopNeighborhoods(),
        this.loadTopOldestOrders(),
        this.loadTopSubcategoryTypes(),
        this.loadDashboardZonesStats(),
      ]);
    } catch (e: any) {
      appSession.showNotification(
        e?.message || 'Error al actualizar límite visual del Dashboard',
        'error',
        'Dashboard'
      );
    }
  };

  loadTopNeighborhoods = async (): Promise<void> => {
    if (!appSession.health || !appSession.health.database.connected) return;
    const req = this.beginAbortableRequest('topNeighborhoods');
    this.topNeighborhoodsLoading = true;
    try {
      const dateParams = this.getDashboardDateParams();
      const next = await fetchTopNeighborhoodsRepairs(
        {
          bases: appSession.selectedBases.size > 0 ? Array.from(appSession.selectedBases) : undefined,
          baseMode: appSession.selectedBases.size > 0 ? appSession.baseFilterMode : undefined,
          limit: catalogsStore.dashboardTopLimit,
          ...dateParams,
        },
        { signal: req.controller.signal }
      );
      if (!req.isCurrent()) return;
      this.topNeighborhoods = next;
    } catch (e: any) {
      if (isIgnorableSessionOrAbortError(e) || !req.isCurrent()) return;
      console.error('Error al cargar top colonias:', e);
    } finally {
      req.cleanup();
      if (req.isCurrent()) this.topNeighborhoodsLoading = false;
    }
  };

  loadTopOldestOrders = async (): Promise<void> => {
    if (!appSession.health || !appSession.health.database.connected) return;
    const req = this.beginAbortableRequest('topOldest');
    this.topOldestOrdersLoading = true;
    try {
      const dateParams = this.getDashboardDateParams();
      const next = await fetchTopOldestOrders(
        {
          bases: appSession.selectedBases.size > 0 ? Array.from(appSession.selectedBases) : undefined,
          baseMode: appSession.selectedBases.size > 0 ? appSession.baseFilterMode : undefined,
          limit: catalogsStore.dashboardTopLimit,
          ...dateParams,
        },
        { signal: req.controller.signal }
      );
      if (!req.isCurrent()) return;
      this.topOldestOrders = next;
    } catch (e: any) {
      if (isIgnorableSessionOrAbortError(e) || !req.isCurrent()) return;
      console.error('Error al cargar top órdenes antiguas:', e);
    } finally {
      req.cleanup();
      if (req.isCurrent()) this.topOldestOrdersLoading = false;
    }
  };

  loadTopSubcategoryTypes = async (): Promise<void> => {
    if (!appSession.health || !appSession.health.database.connected) return;
    const req = this.beginAbortableRequest('topSubcategories');
    this.topSubcategoryTypesLoading = true;
    try {
      const dateParams = this.getDashboardDateParams();
      const next = await fetchTopSubcategoryTypes(
        {
          bases: appSession.selectedBases.size > 0 ? Array.from(appSession.selectedBases) : undefined,
          baseMode: appSession.selectedBases.size > 0 ? appSession.baseFilterMode : undefined,
          category: this.selectedSubcategoryForTop,
          limit: catalogsStore.dashboardTopLimit,
          ...dateParams,
        },
        { signal: req.controller.signal }
      );
      if (!req.isCurrent()) return;
      this.topSubcategoryTypes = next;
    } catch (e: any) {
      if (isIgnorableSessionOrAbortError(e) || !req.isCurrent()) return;
      console.error('Error al cargar top tipos de orden:', e);
    } finally {
      req.cleanup();
      if (req.isCurrent()) this.topSubcategoryTypesLoading = false;
    }
  };

  loadAvailableMonths = async (): Promise<void> => {
    const req = this.beginAbortableRequest('availableMonths');
    try {
      const basesParam =
        appSession.selectedBases.size > 0 ? Array.from(appSession.selectedBases) : undefined;
      const baseModeParam =
        appSession.selectedBases.size > 0 ? appSession.baseFilterMode : undefined;
      const next = await fetchAvailableMonths(
        {
          bases: basesParam,
          baseMode: baseModeParam,
        },
        { signal: req.controller.signal }
      );
      if (!req.isCurrent()) return;
      this.availableMonths = next;
      if (
        this.availableMonths.length > 0 &&
        (!this.dashboardMonth || !this.availableMonths.some((m) => m.month_str === this.dashboardMonth))
      ) {
        this.dashboardMonth = this.availableMonths[0].month_str;
        this.syncMonthToRange(this.dashboardMonth);
      }
    } catch (e: any) {
      if (isIgnorableSessionOrAbortError(e) || !req.isCurrent()) return;
      console.warn('Error al cargar meses disponibles:', e);
    } finally {
      req.cleanup();
    }
  };

  loadDashboardGeneralStats = async (): Promise<void> => {
    const req = this.beginAbortableRequest('generalStats');
    this.generalStatsLoading = true;
    try {
      const basesParam =
        appSession.selectedBases.size > 0 ? Array.from(appSession.selectedBases) : undefined;
      const baseModeParam =
        appSession.selectedBases.size > 0 ? appSession.baseFilterMode : undefined;
      const dateParams = this.getDashboardDateParams();
      const next = await fetchDashboardGeneralStats(
        {
          bases: basesParam,
          baseMode: baseModeParam,
          ...dateParams,
        },
        { signal: req.controller.signal }
      );
      if (!req.isCurrent()) return;
      this.generalStats = next;
    } catch (e: any) {
      if (isIgnorableSessionOrAbortError(e) || !req.isCurrent()) return;
      console.error('Error al cargar estadísticas generales del dashboard:', e);
    } finally {
      req.cleanup();
      if (req.isCurrent()) this.generalStatsLoading = false;
    }
  };

  loadDashboardCategoriesStats = async (): Promise<void> => {
    const req = this.beginAbortableRequest('categoriesStats');
    this.dashboardCategoriesStatsLoading = true;
    try {
      const basesParam =
        appSession.selectedBases.size > 0 ? Array.from(appSession.selectedBases) : undefined;
      const baseModeParam =
        appSession.selectedBases.size > 0 ? appSession.baseFilterMode : undefined;
      const dateParams = this.getDashboardDateParams();
      const next = await fetchDashboardCategoriesStats(
        {
          bases: basesParam,
          baseMode: baseModeParam,
          limit: catalogsStore.dashboardTopLimit,
          ...dateParams,
        },
        { signal: req.controller.signal }
      );
      if (!req.isCurrent()) return;
      this.dashboardCategoriesStats = next;
    } catch (e: any) {
      if (isIgnorableSessionOrAbortError(e) || !req.isCurrent()) return;
      console.error('Error al cargar estadísticas de categorías del dashboard:', e);
    } finally {
      req.cleanup();
      if (req.isCurrent()) this.dashboardCategoriesStatsLoading = false;
    }
  };

  loadDashboardZonesStats = async (
    overrideZoneMode?: 'colonia' | 'sector',
    overrideStatusScope?: 'ALL' | 'OPEN' | 'EXECUTED'
  ): Promise<void> => {
    const req = this.beginAbortableRequest('zonesStats');
    const zMode = overrideZoneMode ?? this.dashboardZoneMode;
    const sScope = overrideStatusScope ?? this.dashboardZonesStatusScope;
    this.zonesStatsLoading = true;
    try {
      const basesParam =
        appSession.selectedBases.size > 0 ? Array.from(appSession.selectedBases) : undefined;
      const baseModeParam =
        appSession.selectedBases.size > 0 ? appSession.baseFilterMode : undefined;
      const dateParams = this.getDashboardDateParams();
      const next = await fetchDashboardZonesStats(
        {
          bases: basesParam,
          baseMode: baseModeParam,
          limit: catalogsStore.dashboardTopLimit,
          zone_mode: zMode,
          status_scope: sScope,
          ...dateParams,
        },
        { signal: req.controller.signal }
      );
      if (!req.isCurrent()) return;
      this.zonesStats = next;
      if (
        this.selectedZoneBaseFilter !== 'ALL' &&
        this.zonesStats &&
        !this.zonesStats.bases.some((b) => b.base_name === this.selectedZoneBaseFilter)
      ) {
        this.selectedZoneBaseFilter = 'ALL';
      }
    } catch (e: any) {
      if (isIgnorableSessionOrAbortError(e) || !req.isCurrent()) return;
      console.error('Error al cargar estadísticas por zonas y bases:', e);
    } finally {
      req.cleanup();
      if (req.isCurrent()) this.zonesStatsLoading = false;
    }
  };

  loadDashboardCustomerRecurrence = async (): Promise<void> => {
    const req = this.beginAbortableRequest('recurrence');
    this.recurrenceLoading = true;
    try {
      const basesParam =
        appSession.selectedBases.size > 0 ? Array.from(appSession.selectedBases) : undefined;
      const baseModeParam =
        appSession.selectedBases.size > 0 ? appSession.baseFilterMode : undefined;
      const dateParams = this.getDashboardDateParams();
      const parsedMaxDays =
        this.recurrenceMaxDays.trim() !== '' && !Number.isNaN(Number(this.recurrenceMaxDays))
          ? Number(this.recurrenceMaxDays)
          : null;
      const next = await fetchDashboardCustomerRecurrence(
        {
          bases: basesParam,
          baseMode: baseModeParam,
          ...dateParams,
          include_canceled: this.recurrenceIncludeCanceled,
          from_categories:
            this.recurrenceFromCategories.size > 0
              ? Array.from(this.recurrenceFromCategories)
              : undefined,
          from_mode: this.recurrenceFromCategories.size > 0 ? this.recurrenceFromMode : undefined,
          to_categories:
            this.recurrenceToCategories.size > 0 ? Array.from(this.recurrenceToCategories) : undefined,
          to_mode: this.recurrenceToCategories.size > 0 ? this.recurrenceToMode : undefined,
          max_days: parsedMaxDays,
          early_addition_only: this.recurrenceEarlyAdditionOnly,
          early_addition_days: this.recurrenceEarlyAdditionDays,
          search: this.recurrenceSearch,
        },
        { signal: req.controller.signal }
      );
      if (!req.isCurrent()) return;
      this.recurrenceData = next;
      if (this.selectedRecurrenceCustomer && this.recurrenceData) {
        const refreshed = this.recurrenceData.customers.find(
          (c) => c.customer_code === this.selectedRecurrenceCustomer?.customer_code
        );
        if (refreshed) this.selectedRecurrenceCustomer = refreshed;
      }
      if (this.selectedWarrantyCase && this.recurrenceData) {
        const refreshedCase = this.recurrenceData.warranty_audit.customer_cases.find(
          (c) => c.customer_code === this.selectedWarrantyCase?.customer_code
        );
        if (refreshedCase) this.selectedWarrantyCase = refreshedCase;
      }
    } catch (e: any) {
      if (isIgnorableSessionOrAbortError(e) || !req.isCurrent()) return;
      console.error('Error al cargar reincidencia de clientes:', e);
    } finally {
      req.cleanup();
      if (req.isCurrent()) this.recurrenceLoading = false;
    }
  };

  resetRecurrenceFilters = (): void => {
    this.recurrenceIncludeCanceled = false;
    this.recurrenceFromCategories = new Set();
    this.recurrenceFromMode = 'include';
    this.recurrenceToCategories = new Set();
    this.recurrenceToMode = 'include';
    this.recurrenceMaxDays = '';
    this.recurrenceEarlyAdditionOnly = true;
    this.recurrenceEarlyAdditionDays = 2;
    this.recurrenceSearch = '';
    void this.loadDashboardCustomerRecurrence();
  };

  openOrderFromRecurrence = (
    orderId: string,
    customerCode: string,
    sequential?: string | null
  ): void => {
    if (!orderId && !sequential && !customerCode) return;
    emitDomainEvent('order:openById', { orderId, customerCode, sequential });
  };

  navigateToMctTab = (targetTab: string): void => {
    appSession.activeView = 'orders';
    if (typeof window !== 'undefined') window.location.hash = '#orders';
    emitDomainEvent('orders:navigateTab', { targetTab });
  };

  getWarrantyAuditBadgeMeta(
    status?: string | null,
    isCatalogWarranty = false,
    isSuspect = false
  ) {
    const norm = (status || 'SIN_REVISAR').trim().toUpperCase();
    const dark = appSession.isDarkMode;
    if (norm === 'CONFIRMADA') {
      return {
        label: 'Garantía Confirmada',
        cls: dark
          ? 'bg-rose-500/15 text-rose-300 border border-rose-500/30'
          : 'bg-rose-50 text-rose-700 border border-rose-200',
      };
    }
    if (norm === 'GARANTIA_OCULTA') {
      return {
        label: 'Garantía Oculta',
        cls: dark
          ? 'bg-fuchsia-500/15 text-fuchsia-300 border border-fuchsia-500/30'
          : 'bg-fuchsia-50 text-fuchsia-700 border border-fuchsia-200',
      };
    }
    if (norm === 'NO_APLICA') {
      return {
        label: 'No aplica (OT normal)',
        cls: dark
          ? 'bg-emerald-500/15 text-emerald-300 border border-emerald-500/30'
          : 'bg-emerald-50 text-emerald-700 border border-emerald-200',
      };
    }
    if (norm === 'DESCARTADA_SOSPECHA') {
      return {
        label: 'Descartada (OT normal)',
        cls: dark
          ? 'bg-slate-700/60 text-slate-300 border border-slate-600'
          : 'bg-slate-100 text-slate-700 border border-slate-300',
      };
    }
    if (isSuspect) {
      return {
        label: 'Posible Garantía',
        cls: dark
          ? 'bg-amber-500/15 text-amber-300 border border-amber-500/30'
          : 'bg-amber-50 text-amber-800 border border-amber-300',
      };
    }
    if (isCatalogWarranty) {
      return {
        label: 'Catálogo sin auditar',
        cls: dark
          ? 'bg-sky-500/15 text-sky-300 border border-sky-500/30'
          : 'bg-sky-50 text-sky-700 border border-sky-200',
      };
    }
    return null;
  }

  getWarrantyCaseStatusMeta(c: WarrantyAuditCustomerCase) {
    const dark = appSession.isDarkMode;
    if (c.pending_count > 0) {
      return {
        label: `Por Revisar (${c.pending_count})`,
        cls: dark
          ? 'bg-amber-500/15 text-amber-300 border border-amber-500/30'
          : 'bg-amber-50 text-amber-800 border border-amber-300',
      };
    }
    if (c.overall_status === 'MIXTO') {
      return {
        label: 'Mixto (Garantía / No aplica)',
        cls: dark
          ? 'bg-sky-500/15 text-sky-300 border border-sky-500/30'
          : 'bg-sky-50 text-sky-700 border border-sky-200',
      };
    }
    if (c.overall_status === 'GARANTIA' || c.confirmed_count > 0) {
      return {
        label: c.hidden_confirmed_count > 0 ? 'Garantía Oculta' : 'Sí es Garantía',
        cls: dark
          ? 'bg-rose-500/15 text-rose-300 border border-rose-500/30'
          : 'bg-rose-50 text-rose-700 border border-rose-200',
      };
    }
    return {
      label: 'No Aplica (OT normal)',
      cls: dark
        ? 'bg-emerald-500/15 text-emerald-300 border border-emerald-500/30'
        : 'bg-emerald-50 text-emerald-700 border border-emerald-200',
    };
  }

  requestWarrantyAuditAction = (
    orderId: string,
    auditStatus: WarrantyAuditStatus,
    customerCode: string,
    orderType: string,
    existingNotes?: string | null
  ): void => {
    if (!appSession.canAuditWarranties) {
      appSession.showNotification(
        'Modo solo lectura: se requiere Control de Órdenes en "Ver y gestionar" y permiso para clasificar garantías.',
        'warning',
        'Permiso requerido'
      );
      return;
    }
    if (auditStatus === 'SIN_REVISAR' || auditStatus === 'DESCARTADA_SOSPECHA') {
      void this.commitWarrantyAudit(orderId, auditStatus, null);
      return;
    }
    const metaMap: Record<string, { title: string; subtitle: string; placeholder: string }> = {
      CONFIRMADA: {
        title: 'Confirmar Garantía Real de Servicios',
        subtitle: 'Cuenta dentro de Garantías Reales y queda exenta de cupo computable.',
        placeholder: 'Opcional: ej. Mala conectorización / falla atribuible a visita previa...',
      },
      NO_APLICA: {
        title: 'Descartar Garantía (No Aplica — Suma como OT normal)',
        subtitle: 'Se descontabiliza de Garantías Reales y suma al técnico y al global del proveedor.',
        placeholder: 'Motivo (ej. Árbol cortó fibra, falla externa, daño cliente)...',
      },
      GARANTIA_OCULTA: {
        title: 'Recatalogar como Garantía Oculta',
        subtitle: 'Se suma a Garantías Reales y se descuenta como OT computable del técnico/proveedor.',
        placeholder: 'Motivo (ej. Misma falla de caja digital reportada el día anterior)...',
      },
    };
    const meta = metaMap[auditStatus] || metaMap.CONFIRMADA;
    appSession.clearConflictReview('warranty');
    this.warrantyNoteModal = {
      orderId,
      auditStatus,
      title: meta.title,
      subtitle: `#${customerCode} · ${orderType} — ${meta.subtitle}`,
      placeholder: meta.placeholder,
      notes: existingNotes || '',
    };
  };

  commitWarrantyAudit = async (
    orderId: string,
    auditStatus: WarrantyAuditStatus,
    notes?: string | null
  ): Promise<void> => {
    if (!appSession.canAuditWarranties) {
      appSession.showNotification(
        'Modo solo lectura: no tienes autorización para modificar auditorías de garantías.',
        'warning',
        'Permiso requerido'
      );
      return;
    }
    this.updatingWarrantyOrderId = orderId;
    try {
      const expectedVer = appSession.findOrderVersion(orderId);
      const updated = await updateOrderWarrantyAudit(orderId, auditStatus, notes, expectedVer);
      appSession.clearConflictReview('warranty');
      this.warrantyNoteModal = null;
      emitDomainEvent('order:warrantyUpdated', {
        orderId,
        warranty_audit_status: updated.warranty_audit_status ?? null,
        warranty_audit_notes: updated.warranty_audit_notes ?? null,
        warranty_audited_at: updated.warranty_audited_at ?? null,
        version: updated.version ?? (expectedVer ?? 1) + 1,
      });
      await Promise.all([
        appSession.canViewDashRecurrence || appSession.canViewDashWarranties
          ? this.loadDashboardCustomerRecurrence()
          : Promise.resolve(),
        this.techProdData && appSession.canViewDashTechs
          ? this.loadDashboardTechniciansProductivity()
          : Promise.resolve(),
      ]);
      const msg =
        auditStatus === 'NO_APLICA'
          ? 'OT marcada como No aplica garantía; sumada como OT computable del técnico y proveedor.'
          : auditStatus === 'GARANTIA_OCULTA'
            ? 'OT registrada como Garantía Oculta y descontada de cupo computable.'
            : auditStatus === 'CONFIRMADA'
              ? 'Garantía real confirmada (exenta de cupo).'
              : auditStatus === 'DESCARTADA_SOSPECHA'
                ? 'Sospecha desestimada; permanece como OT normal.'
                : 'Auditoría restablecida.';
      appSession.showNotification(msg, 'success', 'Auditoría actualizada');
    } catch (e: any) {
      appSession.handleOrderMutationError(
        e,
        'Error al guardar auditoría de garantía',
        this.warrantyNoteModal ? 'warranty' : undefined
      );
    } finally {
      this.updatingWarrantyOrderId = null;
    }
  };

  loadDashboardKpis = async (): Promise<void> => {
    const req = this.beginAbortableRequest('kpis');
    this.dashboardKpisLoading = true;
    try {
      const basesParam =
        appSession.selectedBases.size > 0 ? Array.from(appSession.selectedBases) : undefined;
      const baseModeParam =
        appSession.selectedBases.size > 0 ? appSession.baseFilterMode : undefined;
      const dateParams = this.getDashboardDateParams();
      const next = await fetchDashboardKpis(
        {
          bases: basesParam,
          baseMode: baseModeParam,
          ...dateParams,
        },
        { signal: req.controller.signal }
      );
      if (!req.isCurrent()) return;
      this.dashboardKpis = next;
    } catch (e: any) {
      if (isIgnorableSessionOrAbortError(e) || !req.isCurrent()) return;
      console.error('Error al cargar KPIs del dashboard:', e);
    } finally {
      req.cleanup();
      if (req.isCurrent()) this.dashboardKpisLoading = false;
    }
  };

  loadDashboardTechniciansProductivity = async (): Promise<void> => {
    const req = this.beginAbortableRequest('techProd');
    this.techProdLoading = true;
    try {
      const basesParam =
        appSession.selectedBases.size > 0 ? Array.from(appSession.selectedBases) : undefined;
      const baseModeParam =
        appSession.selectedBases.size > 0 ? appSession.baseFilterMode : undefined;
      const dateParams = this.getDashboardDateParams();
      const effectiveDateParams =
        dateParams.month || dateParams.date_from || dateParams.date_to
          ? dateParams
          : {
              month:
                this.dashboardMonth ||
                (this.availableMonths.length > 0
                  ? this.availableMonths[0].month_str
                  : new Date().toISOString().slice(0, 7)),
            };

      const next = await fetchDashboardTechniciansProductivity(
        {
          ...effectiveDateParams,
          bases: basesParam,
          baseMode: baseModeParam,
          contractors:
            this.techProdContractors.size > 0 ? Array.from(this.techProdContractors) : undefined,
          contractor_mode:
            this.techProdContractors.size > 0 ? this.techProdContractorMode : undefined,
          technicians:
            this.techProdTechnicians.size > 0 ? Array.from(this.techProdTechnicians) : undefined,
          technician_mode:
            this.techProdTechnicians.size > 0 ? this.techProdTechnicianMode : undefined,
          categories:
            this.techProdCategories.size > 0 ? Array.from(this.techProdCategories) : undefined,
          category_mode: this.techProdCategories.size > 0 ? this.techProdCategoryMode : undefined,
          only_with_activity: this.techProdOnlyWithActivity,
        },
        { signal: req.controller.signal }
      );
      if (!req.isCurrent()) return;
      this.techProdData = next;
    } catch (e: any) {
      if (isIgnorableSessionOrAbortError(e) || !req.isCurrent()) return;
      console.error('Error al cargar productividad de técnicos:', e);
    } finally {
      req.cleanup();
      if (req.isCurrent()) this.techProdLoading = false;
    }
  };

  openTechDayModal = async (
    tech: TechnicianMonthlyRow,
    cell?: TechnicianDayCell
  ): Promise<void> => {
    if (!this.techProdData) return;
    const fromDate = cell ? cell.date : this.techProdData.date_from;
    const toDate = cell ? cell.date : this.techProdData.date_to;
    const titleDate = cell
      ? `Día ${formatDate(cell.date)}`
      : `Resumen del Periodo (${formatDate(fromDate)} al ${formatDate(toDate)})`;

    this.techDayModalData = {
      technician_id: tech.technician_id,
      full_name: tech.full_name,
      code: tech.code,
      contractor_name: tech.contractor_name,
      base_name: tech.base_name,
      date_from: fromDate,
      date_to: toDate,
      title_date: titleDate,
      total_executed: cell ? cell.executed_count : tech.total_executed,
      total_route: cell ? cell.route_total_count : tech.total_route,
    };
    this.techDayModalCell = cell || null;
    this.shortageJustificationNote = cell?.shortage_justification_note || '';
    this.techDayOrders = [];
    this.techDayStatusFilter = 'ALL';
    this.techDaySearchQuery = '';
    this.confirmDiscardRouteId = null;
    this.techDayOrdersLoading = true;
    try {
      const basesParam =
        appSession.selectedBases.size > 0 ? Array.from(appSession.selectedBases) : undefined;
      const baseModeParam =
        appSession.selectedBases.size > 0 ? appSession.baseFilterMode : undefined;
      this.techDayOrders = await fetchTechnicianDayOrders({
        technician_id: tech.technician_id,
        date_from: fromDate,
        date_to: toDate,
        bases: basesParam,
        baseMode: baseModeParam,
        categories:
          this.techProdCategories.size > 0 ? Array.from(this.techProdCategories) : undefined,
        category_mode: this.techProdCategories.size > 0 ? this.techProdCategoryMode : undefined,
      });
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al cargar órdenes del técnico');
    } finally {
      this.techDayOrdersLoading = false;
    }
  };

  handleDiscardRouteFromModal = async (routeHistoryId: string): Promise<void> => {
    if (!this.techDayModalData) return;
    this.discardingRouteId = routeHistoryId;
    try {
      await discardTechnicianRouteHistory(routeHistoryId);
      this.confirmDiscardRouteId = null;
      const basesParam =
        appSession.selectedBases.size > 0 ? Array.from(appSession.selectedBases) : undefined;
      const baseModeParam =
        appSession.selectedBases.size > 0 ? appSession.baseFilterMode : undefined;
      this.techDayOrders = await fetchTechnicianDayOrders({
        technician_id: this.techDayModalData.technician_id,
        date_from: this.techDayModalData.date_from,
        date_to: this.techDayModalData.date_to,
        bases: basesParam,
        baseMode: baseModeParam,
        categories:
          this.techProdCategories.size > 0 ? Array.from(this.techProdCategories) : undefined,
        category_mode: this.techProdCategories.size > 0 ? this.techProdCategoryMode : undefined,
      });
      this.techDayModalData = {
        ...this.techDayModalData,
        total_executed: this.techDayOrders.filter((o) => o.day_status === 'EJECUTADA').length,
        total_route: this.techDayOrders.length,
      };
      await this.loadDashboardTechniciansProductivity();
      if (this.techDayModalCell && this.techProdData) {
        const tRow = this.techProdData.technicians.find(
          (t) => t.technician_id === this.techDayModalData?.technician_id
        );
        const updatedCell = tRow?.daily_breakdown.find(
          (c) => c.date === this.techDayModalCell?.date
        );
        this.techDayModalCell = updatedCell || null;
      }
      appSession.showNotification(
        'Registro de ruta descartado. Ya no afectará el expediente ni la efectividad de este técnico.',
        'info',
        'Registro de Ruta Descartado'
      );
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al descartar registro');
    } finally {
      this.discardingRouteId = null;
    }
  };

  handleToggleShortageJustification = async (justified: boolean): Promise<void> => {
    if (!this.techDayModalData || !this.techDayModalCell) return;
    this.isSavingShortageJustification = true;
    try {
      await justifyTechnicianDayShortage({
        technician_id: this.techDayModalData.technician_id,
        work_date: this.techDayModalCell.date,
        justified,
        note: justified ? this.shortageJustificationNote.trim() || undefined : undefined,
      });
      await this.loadDashboardTechniciansProductivity();
      if (this.techProdData) {
        const tRow = this.techProdData.technicians.find(
          (t) => t.technician_id === this.techDayModalData?.technician_id
        );
        const updatedCell = tRow?.daily_breakdown.find(
          (c) => c.date === this.techDayModalCell?.date
        );
        if (updatedCell) {
          this.techDayModalCell = updatedCell;
          this.shortageJustificationNote = updatedCell.shortage_justification_note || '';
        }
      }
      appSession.showNotification(
        justified
          ? `Meta del ${formatDate(this.techDayModalCell.date)} ajustada a ${this.techDayModalCell.route_total_count} OTs por baja demanda.`
          : `Justificación del ${formatDate(this.techDayModalCell.date)} revocada. Se evalúa contra meta contractual.`,
        justified ? 'success' : 'info',
        justified ? 'Baja Carga Justificada' : 'Justificación Revocada'
      );
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al actualizar justificación');
    } finally {
      this.isSavingShortageJustification = false;
    }
  };

  getTechDayStatusMeta(status: string): { label: string; badgeClass: string } {
    switch (status) {
      case 'EJECUTADA':
        return {
          label: 'Ejecutada',
          badgeClass: 'bg-emerald-500/15 text-emerald-400 border-emerald-500/30',
        };
      case 'NO_CONCRETADA_RUTA':
        return {
          label: 'No Concretada en Ruta',
          badgeClass: 'bg-amber-500/15 text-amber-300 border-amber-500/30',
        };
      case 'REPROGRAMADA':
        return {
          label: 'Reprogramada',
          badgeClass: 'bg-purple-500/15 text-purple-300 border-purple-500/30',
        };
      case 'ANULADA':
        return {
          label: 'Anulada',
          badgeClass: 'bg-rose-500/15 text-rose-400 border-rose-500/30',
        };
      default:
        return {
          label: 'Asignada / Abierta',
          badgeClass: 'bg-sky-500/15 text-sky-300 border-sky-500/30',
        };
    }
  }

  getTechDayCellBtnClass(cell: TechnicianDayCell, isHighlighted: boolean): string {
    const dark = appSession.isDarkMode;
    const ring = isHighlighted
      ? `ring-2 ring-[#0080FF] ring-offset-1 ${dark ? 'ring-offset-slate-900' : 'ring-offset-white'} `
      : '';
    const { tone } = classifyTechDayCellDisplay(cell, this.techProdCellMode);
    if (tone === 'empty') {
      return `${ring}${dark ? 'text-slate-600' : 'text-slate-400'}`;
    }
    if (tone === 'emerald') {
      return `${ring}${
        dark
          ? 'bg-emerald-500/20 text-emerald-300 border border-emerald-500/40 hover:bg-emerald-500/35'
          : 'bg-emerald-50 text-emerald-700 border border-emerald-300 hover:bg-emerald-100'
      }`;
    }
    if (tone === 'sky') {
      return `${ring}${
        dark
          ? 'bg-[#0080FF]/20 text-sky-300 border border-[#0080FF]/40 hover:bg-[#0080FF]/35'
          : 'bg-sky-50 text-sky-700 border border-sky-300 hover:bg-sky-100'
      }`;
    }
    if (tone === 'amber') {
      return `${ring}${
        dark
          ? 'bg-amber-500/20 text-amber-300 border border-amber-500/40 hover:bg-amber-500/35'
          : 'bg-amber-50 text-amber-700 border border-amber-300 hover:bg-amber-100'
      }`;
    }
    return `${ring}${
      dark
        ? 'bg-rose-500/15 text-rose-300 border border-rose-500/35 hover:bg-rose-500/30'
        : 'bg-rose-50 text-rose-700 border border-rose-300 hover:bg-rose-100'
    }`;
  }

  getTechCellForDate(
    tech: TechnicianMonthlyRow,
    dateStr: string
  ): TechnicianDayCell | undefined {
    return tech.daily_breakdown.find((c) => c.date === dateStr);
  }

  loadAllDashboardData = async (): Promise<void> => {
    if (!appSession.canViewDashboard) return;
    appSession.dashboardStale = false;
    await catalogsStore.ensureDashboardSettingsLoaded();
    if (appSession.canViewDashWarranties || appSession.canViewDashRecurrence) {
      void catalogsStore.ensureWarrantyRulesLoaded();
    }
    const dateParams = this.getDashboardDateParams();
    if (this.dashboardPeriodMode === 'CUSTOM') {
      await this.loadAvailableMonths();
    }
    await Promise.all([
      appSession.canViewDashGeneral ? this.loadDashboardGeneralStats() : Promise.resolve(),
      appSession.canViewDashOrderTypes ? this.loadDashboardCategoriesStats() : Promise.resolve(),
      appSession.canViewDashZones ? this.loadDashboardZonesStats() : Promise.resolve(),
      appSession.canViewDashTechs
        ? this.loadDashboardTechniciansProductivity()
        : Promise.resolve(),
      appSession.canViewDashRecurrence || appSession.canViewDashWarranties
        ? this.loadDashboardCustomerRecurrence()
        : Promise.resolve(),
      this.loadDashboardKpis(),
      catalogsStore.loadCategoriesSummary(dateParams),
      appSession.canViewDashZones ? this.loadTopNeighborhoods() : Promise.resolve(),
      this.loadTopOldestOrders(),
      appSession.canViewDashOrderTypes ? this.loadTopSubcategoryTypes() : Promise.resolve(),
      ...(this.dashboardPeriodMode === 'CUSTOM' ? [] : [this.loadAvailableMonths()]),
    ]);
  };

  openDrilldownForOrderType = async (orderType: string, category: string): Promise<void> => {
    this.activeDrilldownZoneParams = null;
    const catLabel = getCategoryLabelBySubcategories(category, catalogsStore.subcategories);
    this.drilldownTitle = `Órdenes de Tipo "${orderType}"`;
    this.drilldownSubtitle = `Subclasificación: ${catLabel} • Mostrando órdenes asignadas a esta categoría`;
    this.drilldownSearchQuery = '';
    this.drilldownOrders = [];
    this.isDrilldownModalOpen = true;
    this.drilldownLoading = true;
    try {
      const dateParams = this.getDashboardDateParams();
      this.drilldownOrders = await fetchDashboardOrdersDrilldown({
        bases: appSession.selectedBases.size > 0 ? Array.from(appSession.selectedBases) : undefined,
        baseMode: appSession.selectedBases.size > 0 ? appSession.baseFilterMode : undefined,
        order_type: orderType,
        category,
        limit: 250,
        ...dateParams,
      });
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al consultar órdenes');
    } finally {
      this.drilldownLoading = false;
    }
  };

  getZoneCategoryTitle(cat?: string): string {
    if (!cat) return 'Todas las Órdenes';
    switch (cat.toUpperCase()) {
      case 'INSTALACION':
        return 'Instalaciones';
      case 'REPARACION':
        return 'Reparaciones';
      case 'DESCONEXION_POR_RETIRO':
        return 'Retiros';
      case 'ADICION':
        return 'Adiciones';
      case 'GARANTIA_DE_SERVICIOS':
        return 'Garantías';
      case 'TRASLADO':
        return 'Traslados';
      case 'OTROS_OPERATIVOS':
        return 'Adiciones, Garantías, Traslados y Otras';
      case 'OTRAS':
        return 'Otras / Sin Subclasificar';
      default:
        return getCategoryLabelBySubcategories(cat, catalogsStore.subcategories);
    }
  }

  private loadZoneDrilldownOrders = async (
    params: NonNullable<typeof this.activeDrilldownZoneParams>,
    resetUi: boolean
  ): Promise<void> => {
    const { zoneName, baseName, zoneMode: zMode, category, statusScope: sScope, ignoreDateFilter } =
      params;
    if (resetUi) {
      const catText = this.getZoneCategoryTitle(category);
      const scopeText =
        sScope === 'OPEN'
          ? 'Solo Abiertas / Pendientes'
          : sScope === 'EXECUTED'
            ? 'Solo Ejecutadas'
            : 'Todas (Abiertas + Ejecutadas + Anuladas)';
      this.drilldownTitle = `${catText} en ${zoneName}`;
      this.drilldownSubtitle = `Base ${baseName} • ${zMode === 'sector' ? 'Sector operativo' : 'Colonia / Barrio'} • Universo: ${scopeText}`;
      this.drilldownSearchQuery = '';
      this.drilldownOrders = [];
      this.isDrilldownModalOpen = true;
      this.drilldownLoading = true;
    }

    try {
      const dateParams = ignoreDateFilter ? {} : this.getDashboardDateParams();
      this.drilldownOrders = await fetchDashboardOrdersDrilldown({
        bases: appSession.selectedBases.size > 0 ? Array.from(appSession.selectedBases) : undefined,
        baseMode: appSession.selectedBases.size > 0 ? appSession.baseFilterMode : undefined,
        exact_base: baseName,
        colonia: zMode === 'colonia' ? zoneName : undefined,
        sector: zMode === 'sector' ? zoneName : undefined,
        category,
        status_scope: sScope === 'ALL' ? undefined : sScope,
        limit: 250,
        ...dateParams,
      });
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al consultar órdenes de la zona');
    } finally {
      if (resetUi) {
        this.drilldownLoading = false;
      }
    }
  };

  reloadActiveDrilldown = async (): Promise<void> => {
    if (!this.isDrilldownModalOpen || !this.activeDrilldownZoneParams) return;
    await this.loadZoneDrilldownOrders(this.activeDrilldownZoneParams, false);
  };

  openDrilldownForZone = async (
    zoneName: string,
    baseName: string,
    category?: string,
    overrideStatusScope?: 'ALL' | 'OPEN' | 'EXECUTED',
    overrideZoneMode?: 'colonia' | 'sector',
    ignoreDateFilter = false
  ): Promise<void> => {
    const zMode = overrideZoneMode ?? this.dashboardZoneMode;
    const sScope = overrideStatusScope ?? this.dashboardZonesStatusScope;
    const zoneParams = {
      zoneName,
      baseName,
      zoneMode: zMode,
      category,
      statusScope: sScope,
      ignoreDateFilter,
    };
    this.activeDrilldownZoneParams = zoneParams;
    await this.loadZoneDrilldownOrders(zoneParams, true);
  };

  exportDashboardExcel = async (): Promise<void> => {
    if (this.isExportingExcel) return;
    if (!appSession.canViewDashboard || (appSession.currentUser?.hierarchy_rank ?? 0) < 50) {
      appSession.showNotification(
        'Solo usuarios con nivel Supervisor o superior pueden exportar el cuadro estadístico en Excel.',
        'warning',
        'Permiso Requerido'
      );
      return;
    }
    this.isExportingExcel = true;
    try {
      const dateParams = this.getDashboardDateParams();
      const { blob, filename } = await exportDashboardExcelFile({
        bases: appSession.selectedBases.size > 0 ? Array.from(appSession.selectedBases) : undefined,
        baseMode: appSession.selectedBases.size > 0 ? appSession.baseFilterMode : undefined,
        ...dateParams,
      });

      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = filename;
      document.body.appendChild(a);
      a.click();
      a.remove();
      URL.revokeObjectURL(url);

      appSession.showNotification(
        `Reporte ${filename} descargado correctamente.`,
        'success',
        'Excel Estadístico Generado'
      );
    } catch (e: any) {
      if (!isIgnorableSessionOrAbortError(e)) {
        appSession.showNotification(
          e?.message || 'Error al generar el reporte Excel del Dashboard',
          'error',
          'Error de Exportación'
        );
      }
    } finally {
      this.isExportingExcel = false;
    }
  };
}

export const dashboardStore = new DashboardStore();
