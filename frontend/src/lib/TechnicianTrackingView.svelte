<script lang="ts">
  import { onMount } from 'svelte';
  import EmptyState from './components/EmptyState.svelte';
  import ModalShell from './components/ModalShell.svelte';
  import OrdexaSelect, { type OrdexaSelectOption } from './components/OrdexaSelect.svelte';
  import SingleFilterDropdown from './SingleFilterDropdown.svelte';
  import SmartFilterDropdown, { type FilterOption } from './SmartFilterDropdown.svelte';
  import { matchesSmartFilter, sanitizeHexColor } from './filterUtils';
  import { formatShortEsDate as formatDate } from './dateFormat';
  import {
    computeTechProgress,
    sortTechniciansForMonitoring,
    type TechSortMode,
  } from './techMonitoringUtils';
  import type { 
    Base, 
    Company, 
    Technician, 
    TechnicianOpsRealtimeResponse, 
    TechnicianOpsCard, 
    TechnicianDailyAvailability,
    OperationSubcategory,
    WorkOrder,
    AvailableMonth 
  } from './types';
  import { appSession } from './state/appSession.svelte';
  import { fetchTechniciansRealtimeTracking, fetchTechnicianOrders, fetchAvailableMonths } from './api';

  interface Props {
    isDarkMode: boolean;
    bases: Base[];
    selectedBases?: Set<string>;
    baseFilterMode?: 'include' | 'exclude';
    contractors: Company[];
    techniciansList: Technician[];
    dailyAvailability?: TechnicianDailyAvailability[];
    dailyAvailabilityDate?: string;
    dailyAvailabilityLoading?: boolean;
    subcategories?: OperationSubcategory[];
    updatingDailyRoleTechId?: string | null;
    onChangeDailyDate?: (date: string) => void;
    onSetDailyRole?: (techId: string, workDate: string, categoryCode: string | null) => void;
    onOpenOrderDetail: (order: WorkOrder) => void;
  }

  let { 
    isDarkMode, 
    bases = [], 
    selectedBases = new Set<string>(),
    baseFilterMode = 'include',
    contractors = [], 
    techniciansList = [],
    dailyAvailability = [],
    dailyAvailabilityDate = new Date().toISOString().split('T')[0],
    dailyAvailabilityLoading = false,
    subcategories = [],
    updatingDailyRoleTechId = null,
    onChangeDailyDate,
    onSetDailyRole,
    onOpenOrderDetail 
  }: Props = $props();

  // ESTADOS DE FILTRO
  type PeriodPreset = 'today' | 'yesterday' | 'this_week' | 'this_month' | 'specific_month' | 'custom_range' | 'all';

  function getInitialTechPreset(): PeriodPreset {
    if (typeof window !== 'undefined') {
      const saved = localStorage.getItem('jantrar-tech-preset') as PeriodPreset | null;
      if (saved && ['today', 'yesterday', 'this_week', 'this_month', 'specific_month', 'custom_range', 'all'].includes(saved)) {
        return saved;
      }
    }
    return 'today';
  }

  let activePeriodPreset = $state<PeriodPreset>(getInitialTechPreset());
  let selectedMonth = $state<string>('');
  let customDateFrom = $state<string>('');
  let customDateTo = $state<string>('');
  let selectedContractors = $state<Set<string>>(new Set());
  let contractorFilterMode = $state<'include' | 'exclude'>('include');
  let selectedLocalBases = $state<Set<string>>(new Set());
  let localBaseFilterMode = $state<'include' | 'exclude'>('include');
  let selectedTechId = $state<string>('ALL');
  let searchTechQuery = $state<string>('');
  let onlyWithOrders = $state<boolean>(false);
  let onlyAtRisk = $state<boolean>(false);
  let onlyMappedTechs = $state<boolean>(false);
  let dateFieldMode = $state<'operational' | 'scheduled' | 'completed' | 'registered'>('operational');

  // MODO DE VISUALIZACIÓN Y ORDENAMIENTO OPERATIVO
  type TechViewLayout = 'list' | 'cards' | 'table' | 'contractors' | 'shifts';

  function getInitialTechLayout(): TechViewLayout {
    if (typeof window !== 'undefined') {
      const saved = localStorage.getItem('jantrar-tech-layout-v2') as TechViewLayout | null;
      if (saved && ['list', 'cards', 'table', 'contractors', 'shifts'].includes(saved)) {
        return saved;
      }
    }
    return 'list';
  }

  function getInitialTechSort(): TechSortMode {
    if (typeof window !== 'undefined') {
      const saved = localStorage.getItem('jantrar-tech-sort') as TechSortMode | null;
      if (saved && ['priority', 'open_desc', 'completion_desc', 'total_desc', 'name_asc'].includes(saved)) {
        return saved;
      }
    }
    return 'priority';
  }

  const initialTechLayout = getInitialTechLayout();
  let viewLayout = $state<TechViewLayout>(initialTechLayout);
  let preferredMonitorLayout = $state<'list' | 'cards'>(
    initialTechLayout === 'cards' ? 'cards' : 'list'
  );
  let sortMode = $state<TechSortMode>(getInitialTechSort());

  $effect(() => {
    if (viewLayout === 'list' || viewLayout === 'cards') {
      preferredMonitorLayout = viewLayout;
    }
    if (typeof window !== 'undefined') {
      localStorage.setItem('jantrar-tech-layout-v2', viewLayout);
    }
  });

  $effect(() => {
    if (typeof window !== 'undefined') {
      localStorage.setItem('jantrar-tech-sort', sortMode);
    }
  });

  $effect(() => {
    if (typeof window !== 'undefined') {
      localStorage.setItem('jantrar-tech-preset', activePeriodPreset);
    }
  });

  // DATOS
  let isLoading = $state<boolean>(false);
  let trackingData = $state<TechnicianOpsRealtimeResponse | null>(null);
  let availableMonths = $state<AvailableMonth[]>([]);

  // DRILLDOWN / DETALLE DE ÓRDENES DE UN TÉCNICO
  let selectedTechForDrilldown = $state<TechnicianOpsCard | null>(null);
  let drilldownOrders = $state<WorkOrder[]>([]);
  let drilldownLoading = $state<boolean>(false);
  let drilldownStatusTab = $state<'all' | 'open' | 'completed'>('all');
  let drilldownSearchQuery = $state<string>('');

  // INICIALIZACIÓN DE FECHAS
  function getLocalDateString(d: Date): string {
    const year = d.getFullYear();
    const month = String(d.getMonth() + 1).padStart(2, '0');
    const day = String(d.getDate()).padStart(2, '0');
    return `${year}-${month}-${day}`;
  }

  function applyPresetDates(preset: PeriodPreset) {
    activePeriodPreset = preset;
    const now = new Date();
    
    if (preset === 'today') {
      const todayStr = getLocalDateString(now);
      customDateFrom = todayStr;
      customDateTo = todayStr;
      selectedMonth = '';
    } else if (preset === 'yesterday') {
      const y = new Date();
      y.setDate(now.getDate() - 1);
      const yStr = getLocalDateString(y);
      customDateFrom = yStr;
      customDateTo = yStr;
      selectedMonth = '';
    } else if (preset === 'this_week') {
      const day = now.getDay();
      const diff = now.getDate() - day + (day === 0 ? -6 : 1); // Lunes
      const monday = new Date(now.setDate(diff));
      const sunday = new Date(monday);
      sunday.setDate(monday.getDate() + 6);
      customDateFrom = getLocalDateString(monday);
      customDateTo = getLocalDateString(sunday);
      selectedMonth = '';
    } else if (preset === 'this_month') {
      const year = now.getFullYear();
      const month = String(now.getMonth() + 1).padStart(2, '0');
      selectedMonth = `${year}-${month}`;
      customDateFrom = '';
      customDateTo = '';
    } else if (preset === 'all') {
      customDateFrom = '';
      customDateTo = '';
      selectedMonth = '';
    }
    loadData();
  }

  // CARGAR DATOS PRINCIPALES
  async function loadData() {
    isLoading = true;
    try {
      const params: any = {
        date_field: dateFieldMode,
        only_with_orders: onlyWithOrders,
        only_mapped: onlyMappedTechs,
        carryover_open: activePeriodPreset === 'today' ? true : undefined,
      };

      if (selectedContractors.size > 0) {
        params.contractors = Array.from(selectedContractors);
        params.contractorMode = contractorFilterMode;
      }
      if (selectedLocalBases.size > 0) {
        params.filter_bases = Array.from(selectedLocalBases);
        params.filterBaseMode = localBaseFilterMode;
      }
      if (selectedBases.size > 0) {
        params.bases = Array.from(selectedBases);
        params.baseMode = baseFilterMode;
      }
      if (selectedTechId !== 'ALL') params.technician_id = selectedTechId;
      if (searchTechQuery.trim()) params.search = searchTechQuery.trim();

      if (activePeriodPreset === 'specific_month' && selectedMonth) {
        params.month = selectedMonth;
      } else if (activePeriodPreset === 'this_month') {
        const now = new Date();
        const year = now.getFullYear();
        const month = String(now.getMonth() + 1).padStart(2, '0');
        params.month = `${year}-${month}`;
      } else if (customDateFrom || customDateTo) {
        if (customDateFrom) params.date_from = customDateFrom;
        if (customDateTo) params.date_to = customDateTo;
      }

      trackingData = await fetchTechniciansRealtimeTracking(params);
    } catch (e: any) {
      console.error('Error al cargar datos de técnicos:', e);
    } finally {
      isLoading = false;
    }
  }

  // ABRIR DRILLDOWN DE TÉCNICO
  async function openTechDrilldown(tech: TechnicianOpsCard) {
    selectedTechForDrilldown = tech;
    drilldownStatusTab = 'all';
    drilldownSearchQuery = '';
    await loadDrilldownOrders(tech.id);
  }

  function closeTechDrilldown() {
    selectedTechForDrilldown = null;
    drilldownOrders = [];
  }

  async function loadDrilldownOrders(techId: string) {
    drilldownLoading = true;
    try {
      const params: any = {
        date_field: dateFieldMode,
        carryover_open: activePeriodPreset === 'today' ? true : undefined,
      };

      if (drilldownStatusTab !== 'all') {
        params.status_filter = drilldownStatusTab;
      }

      if (activePeriodPreset === 'specific_month' && selectedMonth) {
        params.month = selectedMonth;
      } else if (activePeriodPreset === 'this_month') {
        const now = new Date();
        const year = now.getFullYear();
        const month = String(now.getMonth() + 1).padStart(2, '0');
        params.month = `${year}-${month}`;
      } else if (customDateFrom || customDateTo) {
        if (customDateFrom) params.date_from = customDateFrom;
        if (customDateTo) params.date_to = customDateTo;
      }

      if (drilldownSearchQuery.trim()) {
        params.search = drilldownSearchQuery.trim();
      }
      if (selectedBases.size > 0) {
        params.bases = Array.from(selectedBases);
        params.baseMode = baseFilterMode;
      }

      drilldownOrders = await fetchTechnicianOrders(techId, params);
    } catch (e: any) {
      console.error('Error al cargar órdenes del técnico:', e);
    } finally {
      drilldownLoading = false;
    }
  }

  let nowTickMs = $state<number>(Date.now());
  const SHIFT_END_MINUTES = 18 * 60; // Cierre estándar de jornada operativa MCT (6:00 PM)

  let isRiskClockApplicable = $derived(activePeriodPreset !== 'yesterday');

  let remainingCapacityEstimate = $derived.by(() => {
    const now = new Date(nowTickMs);
    const nowMins = now.getHours() * 60 + now.getMinutes();
    if (nowMins < 12 * 60) return 6;
    if (nowMins >= SHIFT_END_MINUTES) return 0;
    const hoursLeft = (SHIFT_END_MINUTES - nowMins) / 60;
    return hoursLeft >= 0.75 ? Math.max(1, Math.floor(hoursLeft / 1.25)) : 0;
  });

  let formattedShiftCutoffHint = $derived.by(() => {
    const now = new Date(nowTickMs);
    const nowMins = now.getHours() * 60 + now.getMinutes();
    if (nowMins >= SHIFT_END_MINUTES) return 'Jornada cerrada (18:00+)';
    return `Corte 18:00 • ~${remainingCapacityEstimate} más por téc.`;
  });

  function getTechAtRiskCount(tech: TechnicianOpsCard): number {
    if (!isRiskClockApplicable || tech.open_orders <= 0) return 0;
    return Math.max(0, tech.open_orders - remainingCapacityEstimate);
  }

  let scopedMasterBases = $derived.by<Base[]>(() => {
    if (!selectedBases || selectedBases.size === 0) return bases;
    return bases.filter((b) => {
      const matched = selectedBases.has(b.code) || selectedBases.has(b.name);
      return baseFilterMode === 'exclude' ? !matched : matched;
    });
  });

  let lastMasterBaseSig = '';
  let techBaseInitialized = false;

  async function loadTechAvailableMonths() {
    try {
      availableMonths = await fetchAvailableMonths({
        bases: selectedBases.size > 0 ? Array.from(selectedBases) : undefined,
        baseMode: selectedBases.size > 0 ? baseFilterMode : undefined,
      });
    } catch (e) {
      console.error('Error cargando meses disponibles:', e);
    }
  }

  let trackContractorOptions = $derived<FilterOption[]>(
    contractors.map((c) => ({ id: c.id, label: c.name }))
  );

  let trackBaseOptions = $derived<FilterOption[]>(
    scopedMasterBases.map((b) => ({ id: b.id, label: b.name, sublabel: b.code }))
  );

  $effect(() => {
    const sig = `${baseFilterMode}:${Array.from(selectedBases).sort().join(',')}`;
    if (!techBaseInitialized) {
      lastMasterBaseSig = sig;
      return;
    }
    if (sig !== lastMasterBaseSig) {
      lastMasterBaseSig = sig;
      if (selectedLocalBases.size > 0) {
        const validIds = new Set(scopedMasterBases.map((b) => b.id));
        const pruned = new Set(Array.from(selectedLocalBases).filter((id) => validIds.has(id)));
        if (pruned.size !== selectedLocalBases.size) {
          selectedLocalBases = pruned;
        }
      }
      void loadData();
      void loadTechAvailableMonths();
      if (selectedTechForDrilldown) {
        const stillInScope =
          selectedBases.size === 0 ||
          scopedMasterBases.some(
            (b) => b.id === selectedTechForDrilldown?.base_id || b.name === selectedTechForDrilldown?.base_name
          );
        if (!stillInScope) {
          closeTechDrilldown();
        } else {
          void loadDrilldownOrders(selectedTechForDrilldown.id);
        }
      }
    }
  });

  onMount(() => {
    lastMasterBaseSig = `${baseFilterMode}:${Array.from(selectedBases).sort().join(',')}`;
    techBaseInitialized = true;
    applyPresetDates(activePeriodPreset);
    void loadTechAvailableMonths();
    const clockTimer = window.setInterval(() => {
      nowTickMs = Date.now();
    }, 60_000);
    return () => window.clearInterval(clockTimer);
  });

  // TÉCNICOS FILTRADOS EN EL FRONTEND POR BÚSQUEDA RÁPIDA Y RIESGO OPERATIVO
  let displayTechnicians = $derived.by<TechnicianOpsCard[]>(() => {
    if (!trackingData) return [];
    let list = trackingData.technicians;
    if (searchTechQuery.trim()) {
      const q = searchTechQuery.toLowerCase();
      list = list.filter(t => 
        t.full_name.toLowerCase().includes(q) || 
        (t.code && t.code.toLowerCase().includes(q)) ||
        (t.contractor_name && t.contractor_name.toLowerCase().includes(q)) ||
        t.mapped_system_names.some(m => m.toLowerCase().includes(q))
      );
    }
    if (onlyAtRisk) {
      list = list.filter(t => getTechAtRiskCount(t) > 0);
    }
    return sortTechniciansForMonitoring(list, sortMode, getTechAtRiskCount);
  });

  let riskSummary = $derived.by(() => {
    const list = trackingData?.technicians ?? [];
    let atRiskOrders = 0;
    let atRiskTechs = 0;
    let completedRoutes = 0;
    for (const t of list) {
      const r = getTechAtRiskCount(t);
      if (r > 0) {
        atRiskOrders += r;
        atRiskTechs += 1;
      }
      if (t.total_orders > 0 && t.open_orders === 0) {
        completedRoutes += 1;
      }
    }
    return { atRiskOrders, atRiskTechs, completedRoutes };
  });

  let filteredDailyAvailability = $derived.by<TechnicianDailyAvailability[]>(() => {
    let list = dailyAvailability;
    if (selectedContractors.size > 0) {
      const selectedContractorNames = Array.from(selectedContractors)
        .map((cid) => contractors.find((c) => c.id === cid)?.name)
        .filter((n): n is string => Boolean(n));
      list = list.filter((av) =>
        matchesSmartFilter(
          new Set(selectedContractorNames),
          contractorFilterMode,
          av.contractor_name || 'Empresa Propia'
        )
      );
    }
    if (selectedBases.size > 0) {
      const allowedIds = new Set(scopedMasterBases.map(b => b.id));
      list = list.filter(av => av.base_id !== null && allowedIds.has(av.base_id));
    }
    if (selectedLocalBases.size > 0) {
      list = list.filter((av) => matchesSmartFilter(selectedLocalBases, localBaseFilterMode, av.base_id, false));
    }
    if (searchTechQuery.trim()) {
      const q = searchTechQuery.trim().toLowerCase();
      list = list.filter(av =>
        av.full_name.toLowerCase().includes(q) ||
        (av.contractor_name && av.contractor_name.toLowerCase().includes(q))
      );
    }
    return list;
  });

  const CLOSED_COMPLETED_STATUSES = ['TERMINADO', 'FINALIZADO', 'CERRADO', 'CONTROL DE CALIDAD', 'REALIZADO', 'LIQUIDADO'];
  const CLOSED_CANCELED_STATUSES = ['ANULADO', 'CANCELADO'];
  function classifyDrilldownCategory(o: WorkOrder): 'open' | 'completed' | 'canceled' {
    const cat = (o.operational_category || '').trim().toUpperCase();
    const raw = (o.jireh_official_status || '').trim().toUpperCase();
    if (cat === 'EJECUTADA' || CLOSED_COMPLETED_STATUSES.includes(raw)) return 'completed';
    if (cat === 'ANULADA' || CLOSED_CANCELED_STATUSES.includes(raw)) return 'canceled';
    return 'open';
  }

  // ÓRDENES DEL DRILLDOWN FILTRADAS POR PESTAÑA LOCAL
  let filteredDrilldownOrders = $derived.by<WorkOrder[]>(() => {
    let list = drilldownOrders;
    if (drilldownStatusTab === 'open') {
      list = list.filter(o => classifyDrilldownCategory(o) === 'open');
    } else if (drilldownStatusTab === 'completed') {
      list = list.filter(o => classifyDrilldownCategory(o) === 'completed');
    }
    if (drilldownSearchQuery.trim()) {
      const q = drilldownSearchQuery.toLowerCase();
      list = list.filter(o => 
        o.customer_code.toLowerCase().includes(q) ||
        (o.customer_name && o.customer_name.toLowerCase().includes(q)) ||
        (o.colonia && o.colonia.toLowerCase().includes(q)) ||
        (o.order_type && o.order_type.toLowerCase().includes(q))
      );
    }
    return list;
  });
</script>

<div class="lg:h-full flex flex-col lg:overflow-hidden gap-2">

  <!-- PESTAÑAS HOMOGÉNEAS CON EL SISTEMA + SELECTOR LISTA / TARJETAS -->
  <div class={`border-b flex flex-wrap sm:flex-nowrap items-center justify-between gap-2 flex-shrink-0 ${isDarkMode ? 'border-slate-700/60' : 'border-slate-200'}`}>
    <div class="w-full sm:w-auto flex items-center gap-2 pb-1 overflow-x-auto [scrollbar-width:none] [-ms-overflow-style:none] [&::-webkit-scrollbar]:hidden">
      <button
        type="button"
        data-testid="tech-tab-monitoring"
        onclick={() => viewLayout = preferredMonitorLayout}
        class={`flex items-center gap-2 px-3.5 py-2 text-xs font-bold uppercase tracking-wider border-b-2 transition-all cursor-pointer whitespace-nowrap ${
          viewLayout === 'list' || viewLayout === 'cards'
            ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
            : isDarkMode ? 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-600' : 'border-transparent text-slate-500 hover:text-slate-800 hover:border-slate-300'
        }`}
        title="Monitoreo visual del avance por técnico (Lista con pastillas o Tarjetas)"
      >
        <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
          <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6.5 10V8.5a5.5 5.5 0 0111 0V10" />
          <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 3v3" />
          <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4.5 10h15" />
          <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M8.5 10v1.25a3.5 3.5 0 007 0V10" />
          <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5.5 20.5a6.5 6.5 0 0113 0" />
        </svg>
        <span>Monitoreo</span>
        <span class={`text-[11px] px-2 py-0.5 rounded-full font-mono font-semibold ${
          viewLayout === 'list' || viewLayout === 'cards' ? 'bg-blue-500/20 text-[#0080FF]' : isDarkMode ? 'bg-slate-800 text-slate-400' : 'bg-slate-200 text-slate-600'
        }`}>
          {displayTechnicians.length}
        </span>
      </button>

      <button
        type="button"
        onclick={() => viewLayout = 'table'}
        class={`flex items-center gap-2 px-3.5 py-2 text-xs font-bold uppercase tracking-wider border-b-2 transition-all cursor-pointer whitespace-nowrap ${
          viewLayout === 'table'
            ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
            : isDarkMode ? 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-600' : 'border-transparent text-slate-500 hover:text-slate-800 hover:border-slate-300'
        }`}
        title="Vista de tabla operativa de técnicos"
      >
        <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M3 10h18M3 14h18m-9-4v8m-7 0h14a2 2 0 002-2V6a2 2 0 00-2-2H5a2 2 0 00-2 2v8a2 2 0 002 2z"/></svg>
        <span>Tabla Operativa</span>
      </button>

      <button
        type="button"
        onclick={() => viewLayout = 'contractors'}
        class={`flex items-center gap-2 px-3.5 py-2 text-xs font-bold uppercase tracking-wider border-b-2 transition-all cursor-pointer whitespace-nowrap ${
          viewLayout === 'contractors'
            ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
            : isDarkMode ? 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-600' : 'border-transparent text-slate-500 hover:text-slate-800 hover:border-slate-300'
        }`}
        title="Resumen operativo por contratista / empresa"
      >
        <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 21V5a2 2 0 00-2-2H7a2 2 0 00-2 2v16m14 0h2m-2 0h-5m-9 0H3m2 0h5M9 7h1m-1 4h1m4-4h1m-1 4h1m-5 10v-5a1 1 0 011-1h2a1 1 0 011 1v5m-4 0h4"/></svg>
        <span>Empresas</span>
        {#if trackingData}
          <span class={`text-[11px] px-2 py-0.5 rounded-full font-mono font-semibold ${
            viewLayout === 'contractors' ? 'bg-blue-500/20 text-[#0080FF]' : isDarkMode ? 'bg-slate-800 text-slate-400' : 'bg-slate-200 text-slate-600'
          }`}>
            {trackingData.contractors.length}
          </span>
        {/if}
      </button>

      <button
        type="button"
        onclick={() => { viewLayout = 'shifts'; if (onChangeDailyDate) onChangeDailyDate(dailyAvailabilityDate); }}
        class={`flex items-center gap-2 px-3.5 py-2 text-xs font-bold uppercase tracking-wider border-b-2 transition-all cursor-pointer whitespace-nowrap ${
          viewLayout === 'shifts'
            ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
            : isDarkMode ? 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-600' : 'border-transparent text-slate-500 hover:text-slate-800 hover:border-slate-300'
        }`}
        title="Pre-fijar turno diario y revisar cupos disponibles por cuadrilla"
      >
        <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M8 7V3m8 4V3m-9 8h10M5 21h14a2 2 0 002-2V7a2 2 0 00-2-2H5a2 2 0 00-2 2v12a2 2 0 002 2z"/></svg>
        <span>Turnos y Cupos</span>
        <span class={`text-[11px] px-2 py-0.5 rounded-full font-mono font-semibold ${
          viewLayout === 'shifts' ? 'bg-blue-500/20 text-[#0080FF]' : isDarkMode ? 'bg-slate-800 text-slate-400' : 'bg-slate-200 text-slate-600'
        }`}>
          {filteredDailyAvailability.length}
        </span>
      </button>
    </div>

    <div class="pb-1 flex-shrink-0 flex items-center gap-2">
      {#if viewLayout === 'list' || viewLayout === 'cards'}
        <div
          class={`inline-flex items-center p-0.5 rounded-lg border ${
            isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-100 border-slate-200'
          }`}
          role="group"
          aria-label="Modo de visualización de monitoreo"
        >
          <button
            type="button"
            data-testid="tech-layout-list-btn"
            onclick={() => viewLayout = 'list'}
            class={`px-2.5 py-1 rounded-md text-[11px] font-bold flex items-center gap-1.5 transition-all cursor-pointer ${
              viewLayout === 'list'
                ? 'bg-[#0080FF] text-white shadow-sm'
                : isDarkMode ? 'text-slate-400 hover:text-slate-200' : 'text-slate-600 hover:text-slate-900'
            }`}
            title="Vista en lista con pastillas y progreso (predeterminada)"
          >
            <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 6h16M4 12h16M4 18h16"/></svg>
            <span>Lista</span>
          </button>
          <button
            type="button"
            data-testid="tech-layout-cards-btn"
            onclick={() => viewLayout = 'cards'}
            class={`px-2.5 py-1 rounded-md text-[11px] font-bold flex items-center gap-1.5 transition-all cursor-pointer ${
              viewLayout === 'cards'
                ? 'bg-[#0080FF] text-white shadow-sm'
                : isDarkMode ? 'text-slate-400 hover:text-slate-200' : 'text-slate-600 hover:text-slate-900'
            }`}
            title="Vista en tarjetas"
          >
            <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 6a2 2 0 012-2h2a2 2 0 012 2v2a2 2 0 01-2 2H6a2 2 0 01-2-2V6zM14 6a2 2 0 012-2h2a2 2 0 012 2v2a2 2 0 01-2 2h-2a2 2 0 01-2-2V6zM4 16a2 2 0 012-2h2a2 2 0 012 2v2a2 2 0 01-2 2H6a2 2 0 01-2-2v-2zM14 16a2 2 0 012-2h2a2 2 0 012 2v2a2 2 0 01-2 2h-2a2 2 0 01-2-2v-2z"/></svg>
            <span>Tarjetas</span>
          </button>
        </div>
      {/if}

      <button
        type="button"
        onclick={() => { if (viewLayout === 'shifts' && onChangeDailyDate) { onChangeDailyDate(dailyAvailabilityDate); } else { void loadData(); } }}
        disabled={isLoading || dailyAvailabilityLoading}
        class={`px-2.5 py-1.5 rounded-lg border text-xs font-semibold transition flex items-center gap-1.5 cursor-pointer active:scale-95 disabled:opacity-50 ${
          isDarkMode ? 'border-slate-700 bg-[#0d1424] hover:bg-slate-800 text-slate-300' : 'border-slate-300 bg-white hover:bg-slate-100 text-slate-700'
        }`}
        title="Actualizar información operativa"
      >
        <svg class={`w-3.5 h-3.5 ${(isLoading || dailyAvailabilityLoading) ? 'animate-spin text-[#0080FF]' : ''}`} fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15"/></svg>
        <span class="hidden sm:inline">{(isLoading || dailyAvailabilityLoading) ? 'Actualizando...' : 'Refrescar'}</span>
      </button>
    </div>
  </div>

  <!-- BARRA COMPACTA DE FILTROS (ESTILO CENTRO DE CONTROL) -->
  <div class={`border rounded-lg p-2 flex flex-wrap items-center justify-between gap-2 shadow-sm flex-shrink-0 ${
    isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'
  }`}>
    {#if viewLayout === 'shifts'}
      <div class="flex flex-wrap items-center gap-2 text-xs">
        <span class="text-[11px] font-bold text-slate-400 uppercase tracking-wider">Fecha Ruta:</span>
        <input
          type="date"
          value={dailyAvailabilityDate}
          onchange={(e) => { if (onChangeDailyDate) onChangeDailyDate((e.currentTarget as HTMLInputElement).value); }}
          aria-label="Fecha para turnos y cupos de cuadrillas"
          class={`h-7 px-2 text-xs font-mono font-bold rounded-lg border ${
            isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300 text-slate-800'
          }`}
        />
        <span class="text-[11px] text-slate-400">
          La 1ª OT asignada fija la bolsa en empresas exclusivas, o pre-fija el turno cuando tenga 0 OTs computables.
        </span>
      </div>
    {:else}
      <div class="flex flex-wrap items-center gap-1.5">
        {#each [
          { id: 'today', label: 'Hoy' },
          { id: 'yesterday', label: 'Ayer' },
          { id: 'this_week', label: 'Semana' },
          { id: 'this_month', label: 'Mes' },
          { id: 'custom_range', label: 'Rango' },
          { id: 'all', label: 'Todo' },
        ] as preset}
          <button
            type="button"
            onclick={() => {
              if (preset.id === 'custom_range') {
                activePeriodPreset = 'custom_range';
              } else {
                applyPresetDates(preset.id as PeriodPreset);
              }
            }}
            class={`px-3 py-1.5 rounded-full text-xs font-medium border transition-colors cursor-pointer ${
              activePeriodPreset === preset.id
                ? 'bg-[#0080FF] text-white border-[#0080FF] font-semibold'
                : isDarkMode
                  ? 'border-white/[0.08] bg-white/[0.04] text-slate-300 hover:border-white/[0.18] hover:text-white'
                  : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50'
            }`}
          >
            {preset.label}
          </button>
        {/each}

        {#if activePeriodPreset === 'custom_range'}
          <div class="flex flex-wrap items-center gap-1.5 w-full sm:w-auto sm:ml-1">
            <input 
              type="date"
              bind:value={customDateFrom}
              onchange={loadData}
              class={`min-h-[34px] sm:min-h-[30px] px-3 text-xs font-mono rounded-full border ${isDarkMode ? 'bg-white/[0.04] border-white/[0.1] text-white [color-scheme:dark]' : 'bg-white border-slate-200 text-slate-800'}`}
            />
            <span class="text-xs text-slate-400">a</span>
            <input 
              type="date"
              bind:value={customDateTo}
              onchange={loadData}
              class={`min-h-[34px] sm:min-h-[30px] px-3 text-xs font-mono rounded-full border ${isDarkMode ? 'bg-white/[0.04] border-white/[0.1] text-white [color-scheme:dark]' : 'bg-white border-slate-200 text-slate-800'}`}
            />
          </div>
        {/if}
      </div>
    {/if}

    <div class="w-full sm:w-auto flex flex-wrap items-center gap-1.5 text-xs">
      <SmartFilterDropdown
        label="Empresas"
        allLabel="Todas"
        items={trackContractorOptions}
        bind:selected={selectedContractors}
        bind:mode={contractorFilterMode}
        {isDarkMode}
        dropdownWidthClass="w-64"
        placeholder="Buscar empresa o contratista..."
        title="Filtrar por empresa o contratista (Incluir / Excluir)"
        onchange={() => { if (viewLayout !== 'shifts') void loadData(); }}
      />

      <SmartFilterDropdown
        label="Bases"
        allLabel="Todas"
        items={trackBaseOptions}
        bind:selected={selectedLocalBases}
        bind:mode={localBaseFilterMode}
        {isDarkMode}
        dropdownWidthClass="w-64"
        placeholder="Buscar base operativa..."
        title="Filtrar por base operativa (Incluir / Excluir)"
        onchange={() => { if (viewLayout !== 'shifts') void loadData(); }}
      />

      <div class="relative w-full sm:w-auto">
        <input
          type="text"
          bind:value={searchTechQuery}
          placeholder="Buscar técnico o DNI..."
          class={`h-8 sm:h-[30px] pl-8 pr-7 text-xs rounded-full border transition-colors w-full sm:w-48 focus:outline-none ${
            isDarkMode
              ? 'bg-white/[0.03] border-white/[0.1] text-white placeholder-slate-400 focus:border-[#0080FF]/50'
              : 'bg-slate-50 border-slate-200 text-slate-900 placeholder-slate-400 focus:border-[#0080FF]/60'
          }`}
        />
        <svg class="w-3.5 h-3.5 text-slate-400 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"/></svg>
        {#if searchTechQuery}
          <button
            type="button"
            onclick={() => (searchTechQuery = '')}
            aria-label="Limpiar búsqueda"
            class="absolute right-2.5 top-1/2 -translate-y-1/2 text-xs text-slate-400 hover:text-slate-200 cursor-pointer"
          >
            ✕
          </button>
        {/if}
      </div>

      {#if viewLayout !== 'shifts'}
        <label
          class={`px-3 py-1.5 rounded-full text-xs font-medium border transition-colors flex items-center gap-1.5 cursor-pointer select-none ${
            onlyWithOrders
              ? 'border-[#0080FF]/50 bg-[#0080FF]/12 text-[#0080FF] font-semibold'
              : isDarkMode
                ? 'border-white/[0.08] bg-white/[0.04] text-slate-300 hover:border-white/[0.18] hover:text-white'
                : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50'
          }`}
        >
          <input 
            type="checkbox"
            bind:checked={onlyWithOrders}
            onchange={loadData}
            class="rounded border-slate-600 accent-[#0080FF] cursor-pointer"
          />
          <span>Con OTs</span>
        </label>

        {#if isRiskClockApplicable}
          <button
            type="button"
            onclick={() => onlyAtRisk = !onlyAtRisk}
            class={`px-3 py-1.5 rounded-full border text-xs font-medium transition-colors cursor-pointer ${
              onlyAtRisk
                ? isDarkMode
                  ? 'bg-rose-500/20 border-rose-500/50 text-rose-300 font-semibold'
                  : 'bg-rose-50 border-rose-300 text-rose-700 font-semibold'
                : isDarkMode
                  ? 'border-white/[0.08] bg-white/[0.04] text-slate-300 hover:border-rose-500/40 hover:text-rose-300'
                  : 'border-slate-200 bg-white text-slate-700 hover:border-rose-300 hover:text-rose-700'
            }`}
            title="Filtrar solo técnicos con órdenes en riesgo de no cierre hoy"
          >
            En riesgo ({riskSummary.atRiskTechs})
          </button>
        {/if}

        <SingleFilterDropdown
          testId="tech-sort-select"
          label="Orden"
          items={[
            { id: 'priority', label: 'Prioridad operativa' },
            { id: 'open_desc', label: 'Más abiertas' },
            { id: 'completion_desc', label: 'Mayor avance (%)' },
            { id: 'total_desc', label: 'Mayor carga' },
            { id: 'name_asc', label: 'Nombre A–Z' },
          ]}
          bind:value={sortMode}
          defaultId="priority"
          {isDarkMode}
          dropdownWidthClass="w-56"
          title="Orden de monitoreo operativo"
        />
      {/if}
    </div>
  </div>

  <!-- TARJETAS OPERATIVAS DE CONTROL MCT (SIN RUIDO ESTADÍSTICO) -->
  {#if trackingData && viewLayout !== 'shifts'}
    <div class="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-5 gap-2 flex-shrink-0">
      <div class={`px-3 py-2 rounded-lg border flex flex-col justify-between ${isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
        <span class="text-[10px] font-bold text-[#0080FF] uppercase tracking-wider">Técnicos Operando</span>
        <div class="flex items-baseline justify-between mt-1">
          <span class="text-lg font-extrabold text-[#0080FF] font-mono">{trackingData.kpis.active_technicians_count}</span>
          <span class="text-[10px] text-slate-400 font-mono">de {trackingData.kpis.total_technicians_count} activos</span>
        </div>
      </div>

      <div class={`px-3 py-2 rounded-lg border flex flex-col justify-between ${isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
        <span class="text-[10px] font-bold text-amber-400 uppercase tracking-wider flex items-center gap-1.5">
          <span class="w-1.5 h-1.5 rounded-full bg-amber-400 animate-pulse"></span>
          <span>En Campo (Con Técnico)</span>
        </span>
        <div class="flex items-baseline justify-between mt-1">
          <span class="text-lg font-extrabold text-amber-400 font-mono">{trackingData.kpis.open_orders}</span>
          <span class="text-[10px] text-amber-400/80 font-mono">Abiertas en calle</span>
        </div>
      </div>

      <div class={`px-3 py-2 rounded-lg border flex flex-col justify-between ${isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
        <span class="text-[10px] font-bold text-emerald-400 uppercase tracking-wider flex items-center gap-1.5">
          <span class="w-1.5 h-1.5 rounded-full bg-emerald-400"></span>
          <span>Liquidadas en Campo</span>
        </span>
        <div class="flex items-baseline justify-between mt-1">
          <span class="text-lg font-extrabold text-emerald-400 font-mono">{trackingData.kpis.completed_orders}</span>
          <span class="text-[10px] text-emerald-400/80 font-mono">de {trackingData.kpis.total_orders} OTs</span>
        </div>
      </div>

      <button
        type="button"
        onclick={() => { if (isRiskClockApplicable && riskSummary.atRiskTechs > 0) onlyAtRisk = !onlyAtRisk; }}
        class={`px-3 py-2 rounded-lg border flex flex-col justify-between text-left transition cursor-pointer ${
          onlyAtRisk
            ? 'bg-rose-950/35 border-rose-500/60'
            : riskSummary.atRiskOrders > 0 && isRiskClockApplicable
              ? isDarkMode ? 'bg-[#0d1424] border-rose-500/40 hover:bg-rose-950/20' : 'bg-rose-50/70 border-rose-300'
              : isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'
        }`}
        title="Estimación operativa según la hora actual del día respecto al corte 18:00. Clic para filtrar técnicos con OTs en riesgo."
      >
        <span class={`text-[10px] font-bold uppercase tracking-wider flex items-center justify-between gap-1 ${
          riskSummary.atRiskOrders > 0 && isRiskClockApplicable ? 'text-rose-400' : 'text-slate-400'
        }`}>
          <span>OTs en Riesgo (Hoy)</span>
          {#if onlyAtRisk}
            <span class="text-[9px] px-1 rounded bg-rose-500/20 text-rose-300">FILTRO</span>
          {/if}
        </span>
        <div class="flex items-baseline justify-between mt-1">
          <span class={`text-lg font-extrabold font-mono ${
            riskSummary.atRiskOrders > 0 && isRiskClockApplicable ? 'text-rose-400' : 'text-slate-400'
          }`}>
            {isRiskClockApplicable ? riskSummary.atRiskOrders : 0}
          </span>
          <span class="text-[10px] text-slate-400 font-mono whitespace-nowrap" title={formattedShiftCutoffHint}>
            {isRiskClockApplicable ? `${riskSummary.atRiskTechs} técs • ~${remainingCapacityEstimate}/u` : 'Solo aplica hoy'}
          </span>
        </div>
      </button>

      <div class={`col-span-2 sm:col-span-1 px-3 py-2 rounded-lg border flex flex-col justify-between ${isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
        <span class="text-[10px] font-bold text-slate-400 uppercase tracking-wider">Rutas Cerradas / Libres</span>
        <div class="flex items-baseline justify-between mt-1">
          <span class={`text-lg font-extrabold font-mono ${isDarkMode ? 'text-white' : 'text-slate-900'}`}>{riskSummary.completedRoutes}</span>
          <span class="text-[10px] text-slate-400 font-mono">sin abiertas hoy</span>
        </div>
      </div>
    </div>
  {/if}

  <!-- CONTENIDO PRINCIPAL SCROLLEABLE -->
  <div class={`flex-1 lg:min-h-0 ${viewLayout === 'table' ? 'flex flex-col lg:overflow-hidden' : 'lg:overflow-y-auto'}`}>
    
    {#if viewLayout === 'shifts'}
      <div class={`border rounded-xl p-3 ${isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
        {#if dailyAvailabilityLoading && filteredDailyAvailability.length === 0}
          <div class="py-12 text-center text-xs text-slate-400">Cargando turnos y cupos...</div>
        {:else if filteredDailyAvailability.length === 0}
          <div class="py-12 text-center text-xs text-slate-500">No se encontraron cuadrillas con los filtros seleccionados.</div>
        {:else}
          <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2.5">
            {#each filteredDailyAvailability as av (av.technician_id)}
              <div class={`p-3 rounded-xl border flex flex-col items-stretch sm:flex-row sm:items-center justify-between gap-2.5 sm:gap-2 text-xs ${
                isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
              }`}>
                <div class="min-w-0 flex-1">
                  <div class={`font-bold truncate ${isDarkMode ? 'text-white' : 'text-slate-900'}`} title={av.full_name}>
                    {av.full_name}
                  </div>
                  <div class="text-[11px] text-slate-400 truncate mt-0.5">
                    {av.contractor_name || 'Empresa Propia'} · {av.allow_mixed_categories ? 'Mixto' : 'Exclusivo'}
                  </div>
                  <div class="mt-1.5 flex flex-wrap items-center gap-1 text-[10px] font-bold">
                    {#if av.assigned_category_code}
                      <span class="px-2 py-0.5 rounded bg-blue-500/15 text-[#0080FF] border border-blue-500/30">
                        {av.assigned_category_name || av.assigned_category_code}
                      </span>
                    {:else}
                      <span class="px-2 py-0.5 rounded bg-slate-800 text-slate-300 border border-slate-700">
                        Libre (1ª OT define)
                      </span>
                    {/if}
                    {#if av.contract_daily_limit}
                      <span class={`px-2 py-0.5 rounded font-mono ${
                        av.current_assigned_count >= av.contract_daily_limit
                          ? 'bg-emerald-500/15 text-emerald-400 border border-emerald-500/30'
                          : av.current_assigned_count > 0
                            ? 'bg-amber-500/15 text-amber-300 border border-amber-500/30'
                            : 'bg-slate-800 text-slate-400'
                      }`}>
                        {av.current_assigned_count}/{av.contract_daily_limit}
                        {av.current_assigned_count > 0 && av.current_assigned_count < av.contract_daily_limit ? ` (faltan ${av.contract_daily_limit - av.current_assigned_count})` : ''}
                      </span>
                    {:else}
                      <span class="px-2 py-0.5 rounded bg-slate-800 text-slate-300 font-mono">
                        {av.current_assigned_count} OTs
                      </span>
                    {/if}
                    {#if av.exempt_assigned_count && av.exempt_assigned_count > 0}
                      <span class="px-2 py-0.5 rounded bg-amber-500/15 text-amber-300 border border-amber-500/30 font-mono" title="Órdenes de Garantía exentas asignadas este día">
                        +{av.exempt_assigned_count}G
                      </span>
                    {/if}
                  </div>
                </div>

                {#if !av.allow_mixed_categories}
                  {@const dailyShiftOptions: OrdexaSelectOption[] = [
                    { value: '', label: 'Libre / Auto' },
                    ...(av.quota_groups && av.quota_groups.length > 0
                      ? av.quota_groups.map((grp) => ({ value: grp.code, label: `${grp.name} (${grp.daily_max_orders})` }))
                      : subcategories.map((sub) => ({ value: sub.code, label: sub.name }))),
                  ]}
                  <div class="flex-shrink-0 w-full sm:w-36 max-w-full">
                    <OrdexaSelect
                      options={dailyShiftOptions}
                      value={av.assigned_category_code || ''}
                      disabled={!av.can_change_role_manually || updatingDailyRoleTechId === av.technician_id}
                      size="sm"
                      {isDarkMode}
                      title={av.can_change_role_manually ? 'Pre-fijar turno del día para esta fecha' : 'Ya tiene OTs computables hoy; desasígnalas para cambiar turno'}
                      onchange={(val) => { if (onSetDailyRole) onSetDailyRole(av.technician_id, dailyAvailabilityDate, val || null); }}
                    />
                  </div>
                {/if}
              </div>
            {/each}
          </div>
        {/if}
      </div>
    {:else if isLoading && !trackingData}
      <div class="h-64 flex flex-col items-center justify-center text-xs text-slate-400">
        <div class="animate-spin rounded-full h-8 w-8 border-2 border-[#0080FF] border-t-transparent mb-2"></div>
        <div>Cargando datos operativos de técnicos en tiempo real...</div>
      </div>
    {:else if !trackingData || displayTechnicians.length === 0}
      <div class={`p-12 text-center rounded-xl border border-dashed ${isDarkMode ? 'border-slate-800 text-slate-500' : 'border-slate-300 text-slate-400'}`}>
        <svg class="w-10 h-10 mx-auto mb-2.5 opacity-45 text-slate-400" fill="none" stroke="currentColor" viewBox="0 0 24 24">
          <path stroke-linecap="round" stroke-linejoin="round" stroke-width="1.6" d="M6.5 10V8.5a5.5 5.5 0 0111 0V10" />
          <path stroke-linecap="round" stroke-linejoin="round" stroke-width="1.6" d="M12 3v3" />
          <path stroke-linecap="round" stroke-linejoin="round" stroke-width="1.6" d="M4.5 10h15" />
          <path stroke-linecap="round" stroke-linejoin="round" stroke-width="1.6" d="M8.5 10v1.25a3.5 3.5 0 007 0V10" />
          <path stroke-linecap="round" stroke-linejoin="round" stroke-width="1.6" d="M5.5 20.5a6.5 6.5 0 0113 0" />
        </svg>
        <p class="font-bold text-xs">No se encontraron técnicos con los filtros seleccionados.</p>
        <p class="text-[11px] mt-1 text-slate-500">Prueba cambiando el período, empresa o desactivando el filtro.</p>
      </div>
    {:else}

      <!-- 1A. VISTA PREDETERMINADA: LISTA AMIGABLE CON PASTILLAS Y PROGRESO -->
      {#if viewLayout === 'list'}
        <div class="space-y-2 pb-2" data-testid="tech-monitoring-list">
          {#each displayTechnicians as tech (tech.id)}
            {@const riskCount = getTechAtRiskCount(tech)}
            {@const progress = computeTechProgress(tech, riskCount)}
            <div
              role="button"
              tabindex="0"
              data-testid={`tech-list-row-${tech.id}`}
              onclick={() => openTechDrilldown(tech)}
              onkeydown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); openTechDrilldown(tech); } }}
              class={`rounded-xl border px-3.5 py-2.5 transition-all duration-150 cursor-pointer group flex flex-col lg:flex-row lg:items-center lg:justify-between gap-3 ${
                progress.statusKind === 'risk'
                  ? isDarkMode
                    ? 'bg-[#0d1424] border-rose-500/45 hover:border-rose-400'
                    : 'bg-rose-50/40 border-rose-300 hover:border-rose-400'
                  : progress.statusKind === 'active'
                    ? isDarkMode
                      ? 'bg-[#0d1424] border-slate-800 hover:border-[#0080FF]/55 hover:bg-[#10192d]'
                      : 'bg-white border-slate-200 hover:border-[#0080FF]/50 hover:bg-blue-50/25'
                    : progress.statusKind === 'done'
                      ? isDarkMode
                        ? 'bg-[#0d1424] border-emerald-500/25 hover:border-emerald-500/50'
                        : 'bg-white border-emerald-200/80 hover:border-emerald-400'
                      : isDarkMode
                        ? 'bg-[#0d1424]/70 border-slate-800/60 opacity-85 hover:opacity-100 hover:border-slate-700'
                        : 'bg-white/80 border-slate-200/80 opacity-85 hover:opacity-100 hover:border-slate-300'
              }`}
            >
              <!-- Identidad y pastillas contextuales -->
              <div class="flex items-center gap-3 min-w-0 flex-1">
                <div class="relative flex-shrink-0">
                  <div class={`w-9 h-9 rounded-lg border flex items-center justify-center font-extrabold text-xs ${
                    progress.statusKind === 'risk'
                      ? 'bg-rose-500/15 border-rose-500/40 text-rose-400'
                      : progress.statusKind === 'active'
                        ? 'bg-[#0080FF]/15 border-[#0080FF]/40 text-[#0080FF]'
                        : progress.statusKind === 'done'
                          ? 'bg-emerald-500/15 border-emerald-500/40 text-emerald-400'
                          : isDarkMode ? 'bg-slate-800/80 border-slate-700 text-slate-300' : 'bg-slate-100 border-slate-200 text-slate-600'
                  }`}>
                    {tech.full_name.substring(0, 2).toUpperCase()}
                  </div>
                  <span
                    class={`absolute -top-1 -right-1 w-2.5 h-2.5 rounded-full border-2 ${
                      isDarkMode ? 'border-[#0d1424]' : 'border-white'
                    } ${
                      progress.statusKind === 'risk'
                        ? 'bg-rose-500 animate-pulse'
                        : progress.statusKind === 'active'
                          ? 'bg-amber-400 animate-pulse'
                          : progress.statusKind === 'done'
                            ? 'bg-emerald-400'
                            : 'bg-slate-500'
                    }`}
                    title={progress.statusLabel}
                  ></span>
                </div>

                <div class="min-w-0 flex-1">
                  <div class="flex flex-wrap items-center gap-1.5">
                    <h3 class={`text-xs font-bold leading-snug truncate group-hover:text-[#0080FF] transition-colors ${isDarkMode ? 'text-white' : 'text-slate-900'}`} title={tech.full_name}>
                      {tech.full_name}
                    </h3>
                    {#if !tech.is_active}
                      <span class="text-[9px] font-bold px-1.5 py-0.5 rounded-full bg-rose-500/15 text-rose-400 border border-rose-500/30 flex-shrink-0">
                        Inactivo
                      </span>
                    {/if}
                    <span class="text-[10px] font-bold font-mono px-2 py-0.5 rounded-full bg-blue-500/12 text-[#0080FF] border border-blue-500/25 flex-shrink-0">
                      {tech.base_code || tech.base_name}
                    </span>
                    <span
                      class={`inline-flex items-center max-w-[200px] text-[10px] px-2 py-0.5 rounded-full font-medium border truncate ${
                        isDarkMode ? 'bg-slate-800/75 text-slate-300 border-slate-700/80' : 'bg-slate-100 text-slate-700 border-slate-200'
                      }`}
                      title={tech.contractor_name || 'Empresa Propia'}
                    >
                      {tech.contractor_name || 'Empresa Propia'}
                    </span>
                    <span class={`text-[10px] px-2 py-0.5 rounded-full font-semibold border whitespace-nowrap ${
                      progress.statusKind === 'risk'
                        ? 'bg-rose-500/15 text-rose-400 border-rose-500/35'
                        : progress.statusKind === 'active'
                          ? 'bg-amber-500/12 text-amber-400 border-amber-500/30'
                          : progress.statusKind === 'done'
                            ? 'bg-emerald-500/12 text-emerald-400 border-emerald-500/30'
                            : isDarkMode ? 'bg-slate-800/60 text-slate-400 border-slate-700/60' : 'bg-slate-100 text-slate-500 border-slate-200'
                    }`}>
                      {progress.statusLabel}
                    </span>
                  </div>

                  <div class="text-[10px] text-slate-400 font-mono truncate mt-0.5">
                    {tech.code || 'Sin DNI'}{tech.phone ? ` • ${tech.phone}` : ''}{tech.mapped_system_names.length > 0 ? ` • Origen: ${tech.mapped_system_names.join(', ')}` : ' • Sin vínculo origen'}
                  </div>
                </div>
              </div>

              <!-- Barra visual de progreso -->
              <div class="w-full lg:w-48 flex-shrink-0">
                <div class="flex items-center justify-between text-[10px] font-mono mb-1">
                  <span class={isDarkMode ? 'text-slate-400' : 'text-slate-500'}>Avance</span>
                  <span class={`font-bold ${
                    tech.total_orders === 0
                      ? 'text-slate-400'
                      : tech.completion_rate >= 70
                        ? 'text-emerald-400'
                        : tech.completion_rate >= 40
                          ? 'text-amber-400'
                          : 'text-[#0080FF]'
                  }`}>
                    {tech.completion_rate}% ({tech.completed_orders}/{tech.total_orders})
                  </span>
                </div>
                <div
                  class={`h-2 w-full rounded-full overflow-hidden flex ${isDarkMode ? 'bg-slate-800' : 'bg-slate-200'}`}
                  title={`Cerradas: ${tech.completed_orders} · Abiertas: ${tech.open_orders}`}
                >
                  {#if progress.completedPct > 0}
                    <div class="h-full bg-emerald-500 transition-all duration-300" style={`width: ${progress.completedPct}%`}></div>
                  {/if}
                  {#if progress.openPct > 0}
                    <div class="h-full bg-amber-400 transition-all duration-300" style={`width: ${progress.openPct}%`}></div>
                  {/if}
                </div>
              </div>

              <!-- Pastillas numéricas + acción -->
              <div class="flex flex-wrap items-center justify-between lg:justify-end gap-1.5 flex-shrink-0">
                <div class="flex flex-wrap items-center gap-1.5 text-[11px] font-mono">
                  <span class={`px-2.5 py-1 rounded-full font-bold border ${
                    tech.total_orders > 0
                      ? 'bg-[#0080FF]/12 text-[#0080FF] border-[#0080FF]/30'
                      : isDarkMode ? 'bg-slate-900/80 text-slate-400 border-slate-800' : 'bg-slate-100 text-slate-500 border-slate-200'
                  }`}>
                    Total {tech.total_orders}
                  </span>
                  <span class={`px-2.5 py-1 rounded-full font-bold border ${
                    tech.open_orders > 0
                      ? isDarkMode
                        ? 'bg-amber-500/15 text-amber-400 border-amber-500/35'
                        : 'bg-amber-50 text-amber-700 border-amber-300'
                      : isDarkMode ? 'bg-slate-900/80 text-slate-400 border-slate-800' : 'bg-slate-100 text-slate-500 border-slate-200'
                  }`}>
                    Abiertas {tech.open_orders}
                  </span>
                  <span class={`px-2.5 py-1 rounded-full font-bold border ${
                    tech.completed_orders > 0
                      ? isDarkMode
                        ? 'bg-emerald-500/15 text-emerald-400 border-emerald-500/35'
                        : 'bg-emerald-50 text-emerald-700 border-emerald-300'
                      : isDarkMode ? 'bg-slate-900/80 text-slate-400 border-slate-800' : 'bg-slate-100 text-slate-500 border-slate-200'
                  }`}>
                    Cerradas {tech.completed_orders}
                  </span>
                </div>

                <button
                  type="button"
                  class={`px-2.5 py-1 rounded-full text-[11px] font-semibold transition-colors flex items-center gap-1 cursor-pointer ${
                    tech.total_orders > 0
                      ? 'bg-[#0080FF] text-white hover:bg-[#0070E0]'
                      : isDarkMode
                        ? 'bg-slate-800/80 text-slate-300 group-hover:bg-[#0080FF] group-hover:text-white'
                        : 'bg-slate-100 text-slate-700 group-hover:bg-[#0080FF] group-hover:text-white'
                  }`}
                >
                  <span>Ver OTs</span>
                  <svg class="w-3 h-3" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 5l7 7-7 7"/></svg>
                </button>
              </div>
            </div>
          {/each}
        </div>

      <!-- 1B. VISTA CUADRÍCULA DE TARJETAS REFINADAS (CARDS) -->
      {:else if viewLayout === 'cards'}
        <div class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-3" data-testid="tech-monitoring-cards">
          {#each displayTechnicians as tech (tech.id)}
            {@const riskCount = getTechAtRiskCount(tech)}
            {@const progress = computeTechProgress(tech, riskCount)}
            <div 
              role="button"
              tabindex="0"
              onclick={() => openTechDrilldown(tech)}
              onkeydown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); openTechDrilldown(tech); } }}
              class={`rounded-xl border p-3.5 transition-all duration-150 cursor-pointer group flex flex-col justify-between shadow-sm hover:shadow-md ${
                riskCount > 0
                  ? isDarkMode ? 'bg-[#0d1424] border-rose-500/40 hover:border-rose-400' : 'bg-white border-rose-300'
                  : tech.total_orders === 0
                    ? isDarkMode ? 'bg-[#0d1424]/75 border-slate-800/60 opacity-85 hover:opacity-100 hover:border-[#0080FF]/50' : 'bg-white/85 border-slate-200/80 opacity-85 hover:opacity-100 hover:border-[#0080FF]/50'
                    : isDarkMode 
                      ? 'bg-[#0d1424] border-slate-800/80 hover:border-[#0080FF]/50 hover:bg-[#0f172a]' 
                      : 'bg-white border-slate-200 hover:border-[#0080FF]/50 hover:bg-slate-50/50'
              }`}
            >
              <div>
                <div class="flex items-start justify-between gap-2 mb-2">
                  <div class="flex items-center gap-2.5 min-w-0">
                    <div class={`w-9 h-9 rounded-lg border flex items-center justify-center font-extrabold text-xs flex-shrink-0 ${
                      progress.statusKind === 'risk'
                        ? 'bg-rose-500/15 border-rose-500/40 text-rose-400'
                        : progress.statusKind === 'active'
                          ? 'bg-[#0080FF]/15 border-[#0080FF]/40 text-[#0080FF]'
                          : progress.statusKind === 'done'
                            ? 'bg-emerald-500/15 border-emerald-500/40 text-emerald-400'
                            : isDarkMode ? 'bg-slate-800 border-slate-700 text-slate-300' : 'bg-slate-100 border-slate-200 text-slate-600'
                    }`}>
                      {tech.full_name.substring(0, 2).toUpperCase()}
                    </div>
                    <div class="min-w-0">
                      <div class="flex items-center gap-1.5 min-w-0">
                        <h3 class={`text-xs font-bold leading-tight truncate group-hover:text-[#0080FF] transition-colors ${isDarkMode ? 'text-white' : 'text-slate-900'}`} title={tech.full_name}>
                          {tech.full_name}
                        </h3>
                        {#if !tech.is_active}
                          <span class="text-[9px] font-bold px-1.5 py-0.2 rounded-full bg-rose-500/15 text-rose-400 border border-rose-500/30 flex-shrink-0">
                            Inactivo
                          </span>
                        {/if}
                      </div>
                      <div class="text-[10px] text-slate-400 font-mono mt-0.5 truncate">
                        {tech.code || 'Sin DNI'} {tech.phone ? `• ${tech.phone}` : ''}
                      </div>
                    </div>
                  </div>

                  <span class="text-[10px] font-bold font-mono px-2 py-0.5 rounded-full bg-blue-500/15 text-[#0080FF] border border-blue-500/30 flex-shrink-0">
                    {tech.base_code || tech.base_name}
                  </span>
                </div>

                <div class="flex flex-wrap items-center gap-1.5 mb-2.5">
                  <span
                    class={`inline-flex items-center whitespace-nowrap max-w-full text-[10px] px-2.5 py-0.5 rounded-full font-semibold border ${
                      isDarkMode ? 'bg-slate-800/90 text-slate-200 border-slate-700' : 'bg-slate-100 text-slate-700 border-slate-300'
                    }`}
                    title={tech.contractor_name || 'Empresa Propia'}
                  >
                    <span class="truncate">{tech.contractor_name || 'Empresa Propia'}</span>
                  </span>
                  <span class={`inline-flex items-center whitespace-nowrap text-[10px] px-2 py-0.5 rounded-full font-bold border ${
                    progress.statusKind === 'risk'
                      ? isDarkMode
                        ? 'bg-rose-500/20 text-rose-300 border-rose-500/40'
                        : 'bg-rose-50 text-rose-700 border-rose-300'
                      : progress.statusKind === 'active'
                        ? isDarkMode
                          ? 'bg-amber-500/15 text-amber-400 border-amber-500/30'
                          : 'bg-amber-50 text-amber-700 border-amber-300'
                        : progress.statusKind === 'done'
                          ? isDarkMode
                            ? 'bg-emerald-500/15 text-emerald-400 border-emerald-500/30'
                            : 'bg-emerald-50 text-emerald-700 border-emerald-300'
                          : isDarkMode ? 'bg-slate-800/70 text-slate-400 border-slate-700' : 'bg-slate-100 text-slate-500 border-slate-200'
                  }`}>
                    {progress.statusLabel}
                  </span>
                </div>

                {#if tech.mapped_system_names && tech.mapped_system_names.length > 0}
                  <div class={`text-[10px] font-mono truncate mb-2.5 ${isDarkMode ? 'text-slate-400' : 'text-slate-500'}`} title={`Origen: ${tech.mapped_system_names.join(', ')}`}>
                    Origen: {tech.mapped_system_names.join(', ')}
                  </div>
                {:else}
                  <div class={`text-[10px] italic mb-2.5 ${isDarkMode ? 'text-amber-400/75' : 'text-amber-600'}`}>Sin vinculación a sistemas</div>
                {/if}
              </div>

              <div class={`pt-2.5 border-t space-y-2.5 ${isDarkMode ? 'border-slate-800/80' : 'border-slate-100'}`}>
                <div>
                  <div class="flex items-center justify-between text-[10px] font-mono mb-1">
                    <span class={isDarkMode ? 'text-slate-400' : 'text-slate-500'}>Progreso</span>
                    <span class={`font-bold ${isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>{tech.completion_rate}% ({tech.completed_orders}/{tech.total_orders})</span>
                  </div>
                  <div class={`h-1.5 w-full rounded-full overflow-hidden flex ${isDarkMode ? 'bg-slate-800' : 'bg-slate-200'}`}>
                    {#if progress.completedPct > 0}
                      <div class="h-full bg-emerald-500" style={`width: ${progress.completedPct}%`}></div>
                    {/if}
                    {#if progress.openPct > 0}
                      <div class="h-full bg-amber-400" style={`width: ${progress.openPct}%`}></div>
                    {/if}
                  </div>
                </div>

                <div class="flex flex-wrap items-center gap-1.5 text-[10px] font-mono">
                  <span class={`px-2 py-0.5 rounded-full font-bold border ${
                    tech.total_orders > 0 ? 'bg-[#0080FF]/12 text-[#0080FF] border-[#0080FF]/30' : isDarkMode ? 'bg-slate-900 text-slate-400 border-slate-800' : 'bg-slate-100 text-slate-500 border-slate-200'
                  }`}>
                    Total {tech.total_orders}
                  </span>
                  <span class={`px-2 py-0.5 rounded-full font-bold border ${
                    tech.open_orders > 0
                      ? isDarkMode ? 'bg-amber-500/15 text-amber-400 border-amber-500/35' : 'bg-amber-50 text-amber-700 border-amber-300'
                      : isDarkMode ? 'bg-slate-900 text-slate-400 border-slate-800' : 'bg-slate-100 text-slate-500 border-slate-200'
                  }`}>
                    Abiertas {tech.open_orders}
                  </span>
                  <span class={`px-2 py-0.5 rounded-full font-bold border ${
                    tech.completed_orders > 0
                      ? isDarkMode ? 'bg-emerald-500/15 text-emerald-400 border-emerald-500/35' : 'bg-emerald-50 text-emerald-700 border-emerald-300'
                      : isDarkMode ? 'bg-slate-900 text-slate-400 border-slate-800' : 'bg-slate-100 text-slate-500 border-slate-200'
                  }`}>
                    Cerradas {tech.completed_orders}
                  </span>
                </div>

                <button
                  type="button"
                  class={`w-full py-1.5 rounded-lg text-xs font-semibold transition-colors flex items-center justify-center gap-1.5 group-hover:bg-[#0080FF] group-hover:text-white cursor-pointer ${
                    isDarkMode ? 'bg-slate-800 hover:bg-[#0080FF] text-slate-300 hover:text-white' : 'bg-slate-100 hover:bg-[#0080FF] text-slate-700 hover:text-white'
                  }`}
                >
                  <span>Ver Órdenes ({tech.total_orders})</span>
                  <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 5l7 7-7 7"/></svg>
                </button>
              </div>
            </div>
          {/each}
        </div>

      <!-- 2. VISTA TABLA OPERATIVA (ESTILO HOMOGÉNEO) -->
      {:else if viewLayout === 'table'}
        <!-- Móvil (< 768px): resumen compacto sin scroll lateral -->
        <div class="md:hidden space-y-2 pb-2">
          {#each displayTechnicians as tech (tech.id)}
            {@const riskCount = getTechAtRiskCount(tech)}
            <div class={`rounded-xl border p-3 space-y-2 ${isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
              <div class="flex items-start justify-between gap-2">
                <div class="min-w-0">
                  <div class="flex items-center gap-1.5 min-w-0">
                    <div class={`font-bold text-xs truncate ${isDarkMode ? 'text-white' : 'text-slate-900'}`}>{tech.full_name}</div>
                    {#if !tech.is_active}
                      <span class="text-[9px] font-bold px-1.5 py-0.2 rounded-full bg-rose-500/15 text-rose-400 border border-rose-500/30 flex-shrink-0">
                        Inactivo
                      </span>
                    {/if}
                  </div>
                  <div class="text-[10px] text-slate-400 font-mono truncate">{tech.contractor_name || 'Empresa Propia'} · {tech.base_name}</div>
                </div>
                <button
                  type="button"
                  onclick={() => openTechDrilldown(tech)}
                  class="px-3 py-1.5 sm:px-2.5 sm:py-1 rounded-lg text-[11px] font-semibold bg-[#0080FF] hover:bg-[#0070E0] text-white cursor-pointer flex-shrink-0"
                >
                  Ver OTs
                </button>
              </div>
              <div class="grid grid-cols-2 sm:grid-cols-4 gap-1.5 text-center text-[10px] font-mono">
                <div class={`p-1.5 rounded-lg border ${isDarkMode ? 'bg-slate-900/60 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                  <div class="text-slate-400">Total</div>
                  <div class="font-bold text-[#0080FF]">{tech.total_orders}</div>
                </div>
                <div class={`p-1.5 rounded-lg border ${isDarkMode ? 'bg-slate-900/60 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                  <div class="text-slate-400">Abiertas</div>
                  <div class="font-bold text-amber-400">{tech.open_orders}{riskCount > 0 ? ` (${riskCount}!)` : ''}</div>
                </div>
                <div class={`p-1.5 rounded-lg border ${isDarkMode ? 'bg-slate-900/60 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                  <div class="text-slate-400">Ejecut.</div>
                  <div class="font-bold text-emerald-400">{tech.completed_orders}</div>
                </div>
                <div class={`p-1.5 rounded-lg border ${isDarkMode ? 'bg-slate-900/60 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                  <div class="text-slate-400">Efectiv.</div>
                  <div class={`font-bold ${tech.completion_rate >= 70 ? 'text-emerald-400' : tech.completion_rate >= 40 ? 'text-amber-400' : 'text-slate-400'}`}>{tech.completion_rate}%</div>
                </div>
              </div>
            </div>
          {/each}
        </div>

        <div class={`hidden md:block flex-1 lg:min-h-0 overflow-x-auto lg:overflow-auto rounded-xl border shadow-sm ${isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
          <table class="w-full text-left text-xs border-collapse">
            <thead class="sticky top-0 z-10">
              <tr class={`border-b text-[11px] font-bold uppercase tracking-wider ${
                isDarkMode ? 'bg-[#09101f] border-slate-800 text-slate-400' : 'bg-slate-50 border-slate-200 text-slate-600'
              }`}>
                <th class="py-2.5 px-2.5">Técnico JANTRAR</th>
                <th class="py-2.5 px-2.5">Empresa / Contratista</th>
                <th class="py-2.5 px-2.5">Base</th>
                <th class="py-2.5 px-2.5">Técnico en Origen</th>
                <th class="py-2.5 px-2 text-center">Total</th>
                <th class="py-2.5 px-2 text-center text-amber-400">Abiertas</th>
                <th class="py-2.5 px-2 text-center text-emerald-400">Ejecutadas</th>
                <th class="py-2.5 px-2 text-center">Efectiv.</th>
                <th class="py-2.5 px-2.5 text-right">Acción</th>
              </tr>
            </thead>
            <tbody class={`divide-y ${isDarkMode ? 'divide-slate-800/60 text-slate-200' : 'divide-slate-100 text-slate-700'}`}>
              {#each displayTechnicians as tech (tech.id)}
                {@const riskCount = getTechAtRiskCount(tech)}
                <tr class={`${isDarkMode ? 'hover:bg-slate-900/40' : 'hover:bg-slate-50'} transition-colors`}>
                  <td class="py-2 px-2.5 min-w-[165px] max-w-[215px]">
                    <div class="flex items-center gap-1.5 min-w-0">
                      <div class={`font-bold text-xs leading-snug truncate ${isDarkMode ? 'text-white' : 'text-slate-900'}`}>{tech.full_name}</div>
                      {#if !tech.is_active}
                        <span class="text-[9px] font-bold px-1.5 py-0.2 rounded-full bg-rose-500/15 text-rose-400 border border-rose-500/30 flex-shrink-0">
                          Inactivo
                        </span>
                      {/if}
                    </div>
                    <div class="text-[10px] text-slate-400 font-mono truncate">{tech.code || 'Sin DNI'} {tech.phone ? `• ${tech.phone}` : ''}</div>
                  </td>
                  <td class="py-2 px-2.5">
                    <span
                      class={`inline-flex items-center whitespace-nowrap max-w-[190px] text-[10px] px-2.5 py-0.5 rounded-full font-semibold border ${
                        isDarkMode ? 'bg-slate-800/90 text-slate-200 border-slate-700' : 'bg-slate-100 text-slate-700 border-slate-300'
                      }`}
                      title={tech.contractor_name || 'Empresa Propia'}
                    >
                      <span class="truncate">{tech.contractor_name || 'Empresa Propia'}</span>
                    </span>
                  </td>
                  <td class="py-2 px-2.5">
                    <span class="text-[10px] font-mono font-bold whitespace-nowrap">{tech.base_name}</span>
                  </td>
                  <td class="py-2 px-2.5">
                    {#if tech.mapped_system_names && tech.mapped_system_names.length > 0}
                      <div class="flex flex-wrap gap-1 max-w-[195px]">
                        {#each tech.mapped_system_names as m}
                          <span
                            class="text-[10px] font-mono px-1.5 py-0.5 rounded bg-slate-800 text-slate-300 border border-slate-700 whitespace-nowrap truncate max-w-[185px]"
                            title={m}
                          >
                            {m}
                          </span>
                        {/each}
                      </div>
                    {:else}
                      <span class="text-[10px] text-slate-500 italic">Sin vincular</span>
                    {/if}
                  </td>
                  <td class="py-2 px-2 text-center font-mono font-extrabold text-[#0080FF] text-xs">
                    {tech.total_orders}
                  </td>
                  <td class="py-2 px-2 text-center">
                    <div class="inline-flex items-center gap-1 justify-center">
                      <span class="font-mono font-bold text-amber-400 text-xs">{tech.open_orders}</span>
                      {#if riskCount > 0}
                        <span
                          class="px-1.5 py-0.5 rounded bg-rose-500/20 text-rose-300 border border-rose-500/40 font-mono text-[9px] font-bold whitespace-nowrap"
                          title={`${riskCount} OT(s) en riesgo de no cierre hoy (${formattedShiftCutoffHint})`}
                        >
                          {riskCount} riesgo
                        </span>
                      {/if}
                    </div>
                  </td>
                  <td class="py-2 px-2 text-center font-mono font-bold text-emerald-400 text-xs">
                    {tech.completed_orders}
                  </td>
                  <td class="py-2 px-2 text-center">
                    <span class={`font-mono font-bold text-xs ${tech.completion_rate >= 70 ? 'text-emerald-400' : tech.completion_rate >= 40 ? 'text-amber-400' : 'text-slate-400'}`}>
                      {tech.completion_rate}%
                    </span>
                  </td>
                  <td class="py-2 px-2.5 text-right">
                    <button
                      type="button"
                      onclick={() => openTechDrilldown(tech)}
                      class="px-2.5 py-1 rounded-lg text-xs font-semibold bg-[#0080FF] hover:bg-[#0070E0] text-white transition active:scale-95 cursor-pointer shadow-sm whitespace-nowrap"
                    >
                      Ver OTs
                    </button>
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>

      <!-- 3. VISTA RESUMEN POR EMPRESA / CONTRATISTA -->
      {:else if viewLayout === 'contractors'}
        <div class="md:hidden space-y-2 pb-2">
          {#each trackingData.contractors as c}
            <div class={`rounded-xl border p-3 space-y-2 ${isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
              <div class="flex items-center justify-between gap-2">
                <span class={`font-bold text-xs truncate ${isDarkMode ? 'text-white' : 'text-slate-900'}`}>{c.contractor_name}</span>
                <span class="text-[11px] font-mono font-bold text-[#0080FF]">{c.active_technicians_count}/{c.technicians_count} téc.</span>
              </div>
              <div class="grid grid-cols-2 sm:grid-cols-4 gap-1.5 text-center text-[10px] font-mono">
                <div class={`p-1.5 rounded-lg border ${isDarkMode ? 'bg-slate-900/60 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                  <div class="text-slate-400">OTs</div>
                  <div class="font-bold text-[#0080FF]">{c.total_orders}</div>
                </div>
                <div class={`p-1.5 rounded-lg border ${isDarkMode ? 'bg-slate-900/60 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                  <div class="text-slate-400">Abiertas</div>
                  <div class="font-bold text-amber-400">{c.open_orders}</div>
                </div>
                <div class={`p-1.5 rounded-lg border ${isDarkMode ? 'bg-slate-900/60 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                  <div class="text-slate-400">Cerradas</div>
                  <div class="font-bold text-emerald-400">{c.completed_orders}</div>
                </div>
                <div class={`p-1.5 rounded-lg border ${isDarkMode ? 'bg-slate-900/60 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                  <div class="text-slate-400">Cierre</div>
                  <div class={`font-bold ${c.completion_rate >= 70 ? 'text-emerald-400' : c.completion_rate >= 40 ? 'text-amber-400' : 'text-slate-400'}`}>{c.completion_rate}%</div>
                </div>
              </div>
            </div>
          {/each}
        </div>

        <div class={`hidden md:block overflow-x-auto rounded-xl border shadow-sm ${isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'}`}>
          <table class="w-full text-left text-xs border-collapse">
            <thead>
              <tr class={`border-b text-[11px] font-bold uppercase tracking-wider ${
                isDarkMode ? 'bg-[#060a14]/80 border-slate-800 text-slate-400' : 'bg-slate-50 border-slate-200 text-slate-600'
              }`}>
                <th class="py-3 px-3.5">Empresa / Contratista</th>
                <th class="py-3 px-3.5 text-center">Técnicos Totales</th>
                <th class="py-3 px-3.5 text-center text-[#0080FF]">Técnicos Activos</th>
                <th class="py-3 px-3.5 text-center">Total OTs Asignadas</th>
                <th class="py-3 px-3.5 text-center text-amber-400">OTs Abiertas</th>
                <th class="py-3 px-3.5 text-center text-emerald-400">OTs Ejecutadas</th>
                <th class="py-3 px-3.5 text-center">Tasa de Liquidación</th>
                <th class="py-3 px-3.5 text-center">Carga / Técnico</th>
              </tr>
            </thead>
            <tbody class={`divide-y ${isDarkMode ? 'divide-slate-800/60 text-slate-200' : 'divide-slate-100 text-slate-700'}`}>
              {#each trackingData.contractors as c}
                <tr class={`${isDarkMode ? 'hover:bg-slate-900/40' : 'hover:bg-slate-50'} transition-colors`}>
                  <td class="py-2.5 px-3.5">
                    <span class={`inline-flex items-center whitespace-nowrap px-2.5 py-0.5 rounded-full text-xs font-semibold border ${
                      isDarkMode ? 'bg-slate-800/90 text-slate-200 border-slate-700' : 'bg-slate-100 text-slate-700 border-slate-300'
                    }`}>
                      {c.contractor_name}
                    </span>
                  </td>
                  <td class="py-2.5 px-3.5 text-center font-mono font-semibold">
                    {c.technicians_count}
                  </td>
                  <td class="py-2.5 px-3.5 text-center font-mono font-bold text-[#0080FF]">
                    {c.active_technicians_count}
                  </td>
                  <td class="py-2.5 px-3.5 text-center font-mono font-extrabold text-[#0080FF]">
                    {c.total_orders}
                  </td>
                  <td class="py-2.5 px-3.5 text-center font-mono font-bold text-amber-400">
                    {c.open_orders}
                  </td>
                  <td class="py-2.5 px-3.5 text-center font-mono font-bold text-emerald-400">
                    {c.completed_orders}
                  </td>
                  <td class="py-2.5 px-3.5 text-center">
                    <span class={`font-mono font-bold text-xs ${c.completion_rate >= 70 ? 'text-emerald-400' : c.completion_rate >= 40 ? 'text-amber-400' : 'text-slate-400'}`}>
                      {c.completion_rate}%
                    </span>
                  </td>
                  <td class="py-2.5 px-3.5 text-center font-mono text-slate-300 font-bold">
                    {c.active_technicians_count > 0 ? (c.total_orders / c.active_technicians_count).toFixed(1) : '0.0'}
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}

    {/if}

  </div>

  <!-- SLIDE-OVER / MODAL DRILLDOWN DE ÓRDENES DEL TÉCNICO -->
  {#if selectedTechForDrilldown}
    <ModalShell
      variant="drawer"
      zIndexClass="z-50"
      backdropClass="fixed inset-0 z-50 bg-black/60 backdrop-blur-sm flex justify-end animate-fadeIn"
      panelClass={`w-full max-w-4xl h-full flex flex-col shadow-2xl border-l transition-colors ${isDarkMode ? 'bg-[#0d1424] border-slate-800 text-white' : 'bg-white border-slate-200 text-slate-800'}`}
    >
        
        <!-- HEADER DRILLDOWN -->
        <div class={`p-4 border-b flex items-start justify-between gap-3 ${isDarkMode ? 'border-slate-800 bg-[#060a14]/60' : 'border-slate-200 bg-slate-50'}`}>
          <div class="flex items-center gap-3 min-w-0">
            <div class="w-11 h-11 rounded-xl bg-gradient-to-tr from-[#0080FF] to-blue-700 flex items-center justify-center text-white font-extrabold text-sm flex-shrink-0 shadow-md">
              {selectedTechForDrilldown.full_name.substring(0, 2).toUpperCase()}
            </div>
            <div class="min-w-0">
              <div class="flex flex-wrap items-center gap-2">
                <h2 class="text-sm font-bold">{selectedTechForDrilldown.full_name}</h2>
                <span class="text-[10px] px-2 py-0.5 rounded font-mono font-bold bg-blue-500/15 text-[#0080FF] border border-blue-500/30">
                  {selectedTechForDrilldown.base_name}
                </span>
                <span class={`inline-flex items-center whitespace-nowrap text-[10px] px-2.5 py-0.5 rounded-full font-semibold border ${
                  isDarkMode ? 'bg-slate-800/90 text-slate-200 border-slate-700' : 'bg-slate-100 text-slate-700 border-slate-300'
                }`}>
                  {selectedTechForDrilldown.contractor_name || 'Empresa Propia'}
                </span>
              </div>
              <div class="text-xs text-slate-400 font-mono mt-0.5">
                DNI: {selectedTechForDrilldown.code || 'Sin DNI'} {selectedTechForDrilldown.phone ? `• Tel: ${selectedTechForDrilldown.phone}` : ''}
              </div>
            </div>
          </div>

          <button 
            type="button" 
            onclick={closeTechDrilldown}
            class="p-1.5 rounded-lg text-slate-400 hover:text-white hover:bg-slate-800 transition cursor-pointer flex-shrink-0"
            title="Cerrar panel de órdenes"
          >
            <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"/></svg>
          </button>
        </div>

        <!-- FILTROS Y PESTAÑAS HOMOGÉNEAS DEL DRILLDOWN -->
        <div class={`px-3 sm:px-4 pt-2 border-b flex flex-wrap items-center justify-between gap-2 sm:gap-3 ${isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
          
          <div class="flex items-center gap-2 pb-1 overflow-x-auto max-w-full [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
            <button
              type="button"
              onclick={() => { drilldownStatusTab = 'all'; }}
              class={`flex items-center gap-2 px-3 py-1.5 text-xs font-bold uppercase tracking-wider border-b-2 transition-all cursor-pointer ${
                drilldownStatusTab === 'all'
                  ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
                  : 'border-transparent text-slate-400 hover:text-slate-200'
              }`}
            >
              <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 6h16M4 10h16M4 14h16M4 18h16"/></svg>
              <span>Todas</span>
              <span class="text-[11px] px-2 py-0.5 rounded-full font-mono font-semibold bg-blue-500/20 text-[#0080FF]">{selectedTechForDrilldown.total_orders}</span>
            </button>

            <button
              type="button"
              onclick={() => { drilldownStatusTab = 'open'; }}
              class={`flex items-center gap-2 px-3 py-1.5 text-xs font-bold uppercase tracking-wider border-b-2 transition-all cursor-pointer ${
                drilldownStatusTab === 'open'
                  ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
                  : 'border-transparent text-slate-400 hover:text-slate-200'
              }`}
            >
              <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z"/></svg>
              <span>Abiertas</span>
              <span class="text-[11px] px-2 py-0.5 rounded-full font-mono font-semibold bg-amber-500/20 text-amber-400">{selectedTechForDrilldown.open_orders}</span>
            </button>

            <button
              type="button"
              onclick={() => { drilldownStatusTab = 'completed'; }}
              class={`flex items-center gap-2 px-3 py-1.5 text-xs font-bold uppercase tracking-wider border-b-2 transition-all cursor-pointer ${
                drilldownStatusTab === 'completed'
                  ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
                  : 'border-transparent text-slate-400 hover:text-slate-200'
              }`}
            >
              <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12l2 2 4-4m6 2a9 9 0 11-18 0 9 9 0 0118 0z"/></svg>
              <span>Ejecutadas</span>
              <span class="text-[11px] px-2 py-0.5 rounded-full font-mono font-semibold bg-emerald-500/20 text-emerald-400">{selectedTechForDrilldown.completed_orders}</span>
            </button>
          </div>

          <div class="relative pb-2 sm:pb-1 w-full sm:w-auto">
            <input
              type="text"
              bind:value={drilldownSearchQuery}
              placeholder="Buscar en órdenes del técnico..."
              class={`h-7 pl-7 pr-3 text-xs rounded-lg border transition-colors w-full sm:w-56 ${
                isDarkMode ? 'bg-[#060a14] border-slate-700 text-white placeholder-slate-500' : 'bg-white border-slate-300 placeholder-slate-400'
              }`}
            />
            <svg class="w-3.5 h-3.5 text-slate-500 absolute left-2 top-1.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"/></svg>
          </div>

        </div>

        <!-- LISTADO DE ÓRDENES -->
        <div class="flex-1 overflow-y-auto p-4">
          {#if drilldownLoading}
            <div class="py-16 text-center text-xs text-slate-400">
              <div class="animate-spin rounded-full h-8 w-8 border-2 border-[#0080FF] border-t-transparent mx-auto mb-2"></div>
              <div>Cargando listado de órdenes asignadas...</div>
            </div>
          {:else if filteredDrilldownOrders.length === 0}
            <EmptyState
              {isDarkMode}
              paddingClass="p-10"
              messageClass="font-bold text-xs"
              message="No se encontraron órdenes para este técnico con los filtros seleccionados."
            />
          {:else}
            <!-- Móvil (< 768px): tarjetas de detalle -->
            <div class="md:hidden space-y-2">
              {#each filteredDrilldownOrders as order (order.id)}
                {@const statusFallbackBg = order.operational_category === 'EJECUTADA' ? '#10B981' : order.operational_category === 'ANULADA' ? '#EF4444' : '#F59E0B'}
                {@const statusFallbackFg = order.operational_category === 'EJECUTADA' ? '#34D399' : order.operational_category === 'ANULADA' ? '#F87171' : '#FBBF24'}
                {@const safeStatusHex = sanitizeHexColor(order.jantrar_status_color, statusFallbackBg)}
                {@const safeStatusFgHex = order.jantrar_status_color ? sanitizeHexColor(order.jantrar_status_color, statusFallbackFg) : statusFallbackFg}
                <div class={`rounded-xl border p-3 space-y-2 text-xs ${isDarkMode ? 'bg-[#091020] border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                  <div class="flex items-start justify-between gap-2">
                    <div class="min-w-0">
                      <div class="flex items-center gap-1.5 flex-wrap">
                        <span class="font-mono font-bold text-[#0080FF]">{order.customer_code}</span>
                        {#if order.sequential}
                          <span class="font-mono text-[10px] text-slate-400">Tk {order.sequential}</span>
                        {/if}
                      </div>
                      <div class={`font-semibold truncate ${isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>{order.customer_name || 'Sin nombre'}</div>
                    </div>
                    <span class="px-2 py-0.5 rounded-full text-[10px] font-mono font-bold bg-slate-800 text-slate-300 border border-slate-700 flex-shrink-0">
                      {order.days_elapsed ?? 0}d
                    </span>
                  </div>
                  <div class="flex flex-wrap items-center gap-1.5">
                    <span class="px-2 py-0.5 rounded text-[10px] font-bold bg-slate-800 text-slate-200 border border-slate-700">{order.order_type}</span>
                    <span
                      class="px-2 py-0.5 rounded text-[10px] font-bold border font-mono"
                      style={`background-color: ${safeStatusHex}20; color: ${safeStatusFgHex}; border-color: ${safeStatusHex}40;`}
                    >
                      {order.jantrar_status_name || order.operational_category || 'ABIERTA'}
                    </span>
                  </div>
                  <div class="flex items-center justify-between gap-2 text-[11px] text-slate-400">
                    <span class="truncate">{order.colonia || 'Sin colonia'}{order.sectorization ? ` · ${order.sectorization}` : ''}</span>
                    <button
                      type="button"
                      onclick={() => onOpenOrderDetail(order)}
                      class="px-2.5 py-1 rounded text-[11px] font-semibold bg-[#0080FF] text-white flex-shrink-0 cursor-pointer"
                    >
                      Ver Ficha
                    </button>
                  </div>
                </div>
              {/each}
            </div>

            <div class="hidden md:block overflow-x-auto rounded-xl border border-slate-800">
              <table class="w-full text-left text-xs border-collapse">
                <thead>
                  <tr class="bg-slate-900/90 text-slate-400 border-b border-slate-800 text-[11px] font-bold uppercase tracking-wider">
                    <th class="py-2.5 px-3">Código / Cliente</th>
                    <th class="py-2.5 px-3">Tipo de Orden</th>
                    <th class="py-2.5 px-3">Ubicación / Colonia</th>
                    <th class="py-2.5 px-3">Estado JANTRAR</th>
                    <th class="py-2.5 px-3">Fecha Prog / Registro</th>
                    <th class="py-2.5 px-3 text-center">SLA</th>
                    <th class="py-2.5 px-3 text-right">Ficha</th>
                  </tr>
                </thead>
                <tbody class="divide-y divide-slate-800/60">
                  {#each filteredDrilldownOrders as order (order.id)}
                    {@const statusFallbackBg = order.operational_category === 'EJECUTADA' ? '#10B981' : order.operational_category === 'ANULADA' ? '#EF4444' : '#F59E0B'}
                    {@const statusFallbackFg = order.operational_category === 'EJECUTADA' ? '#34D399' : order.operational_category === 'ANULADA' ? '#F87171' : '#FBBF24'}
                    {@const safeStatusHex = sanitizeHexColor(order.jantrar_status_color, statusFallbackBg)}
                    {@const safeStatusFgHex = order.jantrar_status_color ? sanitizeHexColor(order.jantrar_status_color, statusFallbackFg) : statusFallbackFg}
                    {@const safeMctHex = sanitizeHexColor(order.mct_status_color, '#8B5CF6')}
                    {@const safeMctFgHex = order.mct_status_color ? sanitizeHexColor(order.mct_status_color, '#A78BFA') : '#A78BFA'}
                    <tr class="hover:bg-slate-900/40 transition-colors">
                      <td class="py-2.5 px-3">
                        <div class="flex items-center gap-1.5 flex-wrap">
                          <span class="font-mono font-bold text-[#0080FF] text-xs">{order.customer_code}</span>
                          {#if order.sequential}
                            <span class="font-mono text-[10px] text-slate-400">Ticket: {order.sequential}</span>
                          {/if}
                        </div>
                        <div class="text-[11px] text-slate-300 truncate max-w-[170px]" title={order.customer_name || 'Sin nombre'}>
                          {order.customer_name || 'Sin nombre'}
                        </div>
                      </td>
                      <td class="py-2.5 px-3">
                        <span class="px-2 py-0.5 rounded text-[10px] font-bold bg-slate-800 text-slate-200 border border-slate-700">
                          {order.order_type}
                        </span>
                      </td>
                      <td class="py-2.5 px-3">
                        <div class="text-slate-300 font-medium truncate max-w-[160px]" title={order.colonia || 'Sin colonia'}>
                          {order.colonia || 'Sin colonia'}
                        </div>
                        {#if order.sectorization}
                          <div class="text-[10px] text-emerald-400 font-mono">{order.sectorization}</div>
                        {/if}
                      </td>
                      <td class="py-2.5 px-3">
                        <span 
                          class="px-2 py-0.5 rounded text-[10px] font-bold inline-block border font-mono"
                          style={`background-color: ${safeStatusHex}20; color: ${safeStatusFgHex}; border-color: ${safeStatusHex}40;`}
                        >
                          {order.jantrar_status_name || order.operational_category || 'ABIERTA'}
                        </span>
                        <div class="text-[9px] text-slate-500 font-medium truncate max-w-[130px] mt-0.5">
                          {order.source_system || 'ORIGEN'}: {order.jireh_official_status || '---'}
                        </div>
                      </td>
                      <td class="py-2.5 px-3 font-mono text-[11px] text-slate-400">
                        <div>Prog: {formatDate(order.scheduled_date)}</div>
                        <div class="text-[10px] text-slate-500">Reg: {formatDate(order.origin_registered_at)}</div>
                      </td>
                      <td class="py-2.5 px-3 text-center">
                        <span class="px-2 py-0.5 rounded-full text-[10px] font-mono font-bold bg-slate-800 text-slate-300 border border-slate-700">
                          {order.days_elapsed ?? 0}d
                        </span>
                        {#if order.mct_status_name}
                          <div class="mt-0.5">
                            <span class="px-1.5 py-0.2 rounded text-[9px] font-semibold border inline-flex items-center gap-1"
                              style={`background-color: ${safeMctHex}20; color: ${safeMctFgHex}; border-color: ${safeMctHex}40;`}
                            >
                              <span>MCT: {order.mct_status_name}</span>
                            </span>
                          </div>
                        {/if}
                      </td>
                      <td class="py-2.5 px-3 text-right">
                        <button
                          type="button"
                          onclick={() => onOpenOrderDetail(order)}
                          class="px-2.5 py-1 rounded text-xs font-semibold bg-slate-800 hover:bg-[#0080FF] text-slate-200 hover:text-white transition cursor-pointer"
                          title={appSession.canViewOrders ? 'Abrir ficha técnica y bitácora de la OT' : 'Abrir ficha técnica resumida de la OT'}
                        >
                          Ver Ficha
                        </button>
                      </td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        </div>

    </ModalShell>
  {/if}

</div>
