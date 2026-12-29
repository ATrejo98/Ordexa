<script lang="ts">
  import SingleFilterDropdown from '../SingleFilterDropdown.svelte';
  import SmartFilterDropdown from '../SmartFilterDropdown.svelte';
  import OrdexaSelect from '../components/OrdexaSelect.svelte';
  import LazyView from '../LazyView.svelte';
  import { formatIsoDate as formatDate, formatSweepDate } from '../dateFormat';
  import { sanitizeHexColor } from '../filterUtils';
  import {
    buildActiveSweepTooltip,
    classifyTechDayCellDisplay,
    computeActiveSweepSummary,
    formatShortName,
    getDynamicBadgeStyle as uiDynamicBadgeStyle,
  } from '../uiHelpers';
  import { appSession } from '../state/appSession.svelte';
  import { catalogsStore } from '../state/catalogsStore.svelte';
  import { dashboardStore as store } from '../state/dashboardStore.svelte';
  import { importStore } from '../state/importStore.svelte';

  const loadDashboardModals = () => import('./DashboardModals.svelte');

  const getDynamicBadgeStyle = (hex?: string | null, borderStrong = false) =>
    uiDynamicBadgeStyle(hex, appSession.isDarkMode, borderStrong);

  let activeSweepSummary = $derived(
    computeActiveSweepSummary(importStore.systemSweeps, importStore.lastSweep)
  );
  let activeSweepTooltip = $derived(buildActiveSweepTooltip(activeSweepSummary));
</script>

        <div data-dashboard-view="true" class="space-y-3 w-full min-w-0">
          <!-- BARRA DE CONTROL COMPACTA DEL DASHBOARD (HOMOGÉNEA CON CENTRO DE CONTROL) -->
          <div class={`rounded-xl px-3 py-2.5 border ${
            appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200 shadow-xs'
          }`}>
            <div class="flex flex-wrap items-center justify-between gap-2">
              <!-- Filtro de Período Temporal -->
              <div class="flex flex-wrap items-center gap-2 max-w-full">
                <span class={`text-xs font-medium flex items-center gap-1.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                  <svg class="w-3.5 h-3.5 text-[#0080FF]" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M8 7V3m8 4V3m-9 8h10M5 21h14a2 2 0 002-2V7a2 2 0 00-2-2H5a2 2 0 00-2 2v12a2 2 0 002 2z"/></svg>
                  <span>Período:</span>
                </span>

                <div class={`flex flex-wrap sm:inline-flex max-w-full rounded-full p-0.5 border gap-0.5 text-xs ${
                  appSession.isDarkMode ? 'border-white/[0.08] bg-white/[0.03]' : 'border-slate-200 bg-slate-100/80'
                }`}>
                  <button
                    type="button"
                    onclick={() => { store.dashboardPeriodMode = 'ALL'; store.loadAllDashboardData(); }}
                    class={`h-7 px-3 rounded-full text-xs font-medium transition-colors cursor-pointer ${
                      store.dashboardPeriodMode === 'ALL'
                        ? 'bg-[#0080FF] text-white font-semibold'
                        : appSession.isDarkMode ? 'text-slate-400 hover:text-white hover:bg-white/[0.06]' : 'text-slate-600 hover:text-slate-900 hover:bg-white'
                    }`}
                  >
                    Histórico
                  </button>
                  <button
                    type="button"
                    onclick={() => { store.dashboardPeriodMode = 'THIS_MONTH'; store.loadAllDashboardData(); }}
                    class={`h-7 px-3 rounded-full text-xs font-medium transition-colors cursor-pointer ${
                      store.dashboardPeriodMode === 'THIS_MONTH'
                        ? 'bg-[#0080FF] text-white font-semibold'
                        : appSession.isDarkMode ? 'text-slate-400 hover:text-white hover:bg-white/[0.06]' : 'text-slate-600 hover:text-slate-900 hover:bg-white'
                    }`}
                  >
                    Este mes
                  </button>
                  <button
                    type="button"
                    onclick={() => { store.dashboardPeriodMode = 'LAST_MONTH'; store.loadAllDashboardData(); }}
                    class={`h-7 px-3 rounded-full text-xs font-medium transition-colors cursor-pointer ${
                      store.dashboardPeriodMode === 'LAST_MONTH'
                        ? 'bg-[#0080FF] text-white font-semibold'
                        : appSession.isDarkMode ? 'text-slate-400 hover:text-white hover:bg-white/[0.06]' : 'text-slate-600 hover:text-slate-900 hover:bg-white'
                    }`}
                  >
                    Mes anterior
                  </button>
                  <button
                    type="button"
                    onclick={() => { store.dashboardPeriodMode = 'LAST_30_DAYS'; store.loadAllDashboardData(); }}
                    class={`h-7 px-3 rounded-full text-xs font-medium transition-colors cursor-pointer ${
                      store.dashboardPeriodMode === 'LAST_30_DAYS'
                        ? 'bg-[#0080FF] text-white font-semibold'
                        : appSession.isDarkMode ? 'text-slate-400 hover:text-white hover:bg-white/[0.06]' : 'text-slate-600 hover:text-slate-900 hover:bg-white'
                    }`}
                  >
                    30 días
                  </button>
                  <button
                    type="button"
                    onclick={() => { 
                      store.dashboardPeriodMode = 'CUSTOM';
                      if (!store.dashboardMonth && store.availableMonths.length > 0) {
                        store.dashboardMonth = store.availableMonths[0].month_str;
                        store.syncMonthToRange(store.dashboardMonth);
                      }
                      store.loadAllDashboardData();
                    }}
                    class={`h-7 px-3 rounded-full text-xs font-medium transition-colors cursor-pointer ${
                      store.dashboardPeriodMode === 'CUSTOM'
                        ? 'bg-[#0080FF] text-white font-semibold'
                        : appSession.isDarkMode ? 'text-slate-400 hover:text-white hover:bg-white/[0.06]' : 'text-slate-600 hover:text-slate-900 hover:bg-white'
                    }`}
                  >
                    Personalizado
                  </button>
                </div>

                {#if store.dashboardPeriodMode === 'CUSTOM'}
                  <div class={`flex flex-wrap items-center gap-1.5 pl-0 sm:pl-2 sm:border-l w-full sm:w-auto ${appSession.isDarkMode ? 'border-white/[0.08]' : 'border-slate-300'}`}>
                    <!-- Selector de tipo: Por Mes o Rango de Fechas -->
                    <div class={`inline-flex rounded-full p-0.5 border text-[11px] ${
                      appSession.isDarkMode ? 'border-white/[0.08] bg-white/[0.03]' : 'border-slate-200 bg-slate-100'
                    }`}>
                      <button
                        type="button"
                        onclick={() => {
                          store.dashboardCustomType = 'month';
                          if (!store.dashboardMonth && store.availableMonths.length > 0) {
                            store.dashboardMonth = store.availableMonths[0].month_str;
                            store.syncMonthToRange(store.dashboardMonth);
                          }
                          store.loadAllDashboardData();
                        }}
                        class={`px-2.5 py-0.5 rounded-full font-medium transition-colors cursor-pointer ${
                          store.dashboardCustomType === 'month'
                            ? 'bg-[#0080FF] text-white font-semibold'
                            : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                        }`}
                      >
                        Mes
                      </button>
                      <button
                        type="button"
                        onclick={() => {
                          store.dashboardCustomType = 'range';
                          if (store.dashboardMonth && (!store.dashboardDateFrom || !store.dashboardDateTo)) {
                            store.syncMonthToRange(store.dashboardMonth);
                          }
                        }}
                        class={`px-2.5 py-0.5 rounded-full font-medium transition-colors cursor-pointer ${
                          store.dashboardCustomType === 'range'
                            ? 'bg-[#0080FF] text-white font-semibold'
                            : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                        }`}
                      >
                        Rango
                      </button>
                    </div>

                    {#if store.dashboardCustomType === 'month'}
                      <div class="flex flex-wrap items-center gap-1.5 w-full sm:w-auto">
                        {#if store.availableMonths.length > 0}
                          <SingleFilterDropdown
                            label="Mes"
                            items={store.availableMonths.map((m) => ({
                              id: m.month_str,
                              label: store.formatMonthName(m.month_str),
                              sublabel: `${m.count} OTs`,
                            }))}
                            bind:value={() => store.dashboardMonth || store.availableMonths[0]?.month_str || '', (nextMonth) => {
                              if (nextMonth && nextMonth !== store.dashboardMonth) {
                                store.dashboardMonth = nextMonth;
                                store.syncMonthToRange(store.dashboardMonth);
                                store.loadAllDashboardData();
                              }
                            }}
                            defaultId={store.availableMonths[0]?.month_str || ''}
                            isDarkMode={appSession.isDarkMode}
                            dropdownWidthClass="w-56"
                            title="Mes del dashboard"
                          />
                        {/if}
                        <input 
                          type="month" 
                          bind:value={store.dashboardMonth}
                          onchange={() => {
                            store.syncMonthToRange(store.dashboardMonth);
                            store.loadAllDashboardData();
                          }}
                          class={`h-[30px] px-3 text-xs rounded-full border ${
                            appSession.isDarkMode
                              ? 'bg-white/[0.04] border-white/[0.1] text-white [color-scheme:dark]'
                              : 'bg-white border-slate-200 text-slate-800'
                          }`}
                        />
                      </div>
                    {:else}
                      <div class="flex flex-wrap items-center gap-1.5 w-full sm:w-auto">
                        <span class="text-[11px] text-slate-400 font-medium">De:</span>
                        <input 
                          type="date" 
                          bind:value={store.dashboardDateFrom}
                          class={`h-[30px] px-3 text-xs font-mono rounded-full border ${
                            appSession.isDarkMode
                              ? 'bg-white/[0.04] border-white/[0.1] text-white [color-scheme:dark]'
                              : 'bg-white border-slate-200 text-slate-800'
                          }`}
                        />
                        <span class="text-[11px] text-slate-400 font-medium">A:</span>
                        <input 
                          type="date" 
                          bind:value={store.dashboardDateTo}
                          class={`h-[30px] px-3 text-xs font-mono rounded-full border ${
                            appSession.isDarkMode
                              ? 'bg-white/[0.04] border-white/[0.1] text-white [color-scheme:dark]'
                              : 'bg-white border-slate-200 text-slate-800'
                          }`}
                        />
                        <button
                          type="button"
                          onclick={() => {
                            store.dashboardCustomType = 'range';
                            store.loadAllDashboardData();
                          }}
                          class="h-[30px] px-3 rounded-full bg-[#0080FF] hover:bg-[#0070E0] text-white text-xs font-semibold transition-colors flex items-center gap-1 cursor-pointer"
                        >
                          <svg class="w-3 h-3" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M3 4a1 1 0 011-1h16a1 1 0 011 1v2.586a1 1 0 01-.293.707l-6.414 6.414a1 1 0 00-.293.707V17l-4 4v-6.586a1 1 0 00-.293-.707L3.293 7.293A1 1 0 013 6.586V4z"/></svg>
                          <span>Aplicar</span>
                        </button>
                      </div>
                    {/if}
                  </div>
                {/if}
              </div>

              <!-- Último barrido + Selector de Tamaño de Tops (Top 5, 10, 15, 20) -->
              <div class="flex flex-wrap items-center gap-2">
                {#if activeSweepSummary}
                  <div
                    class={`flex items-center gap-1.5 px-3 py-1 rounded-full text-[11px] font-medium max-w-full sm:whitespace-nowrap tabular-nums ${
                      appSession.isDarkMode
                        ? 'bg-white/[0.05] text-slate-300'
                        : 'bg-slate-100 text-slate-700'
                    }`}
                    title={activeSweepTooltip}
                  >
                    <svg class="w-3.5 h-3.5 text-slate-400 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z"/>
                    </svg>
                    <span class="truncate">
                      Corte <strong class={appSession.isDarkMode ? 'text-white' : 'text-slate-900'}>{activeSweepSummary.systemLabel}</strong>:
                      {activeSweepSummary.sweepAt ? formatSweepDate(activeSweepSummary.sweepAt, false) : 'Sin registro'}
                    </span>
                  </div>
                {/if}
                <SingleFilterDropdown
                  label="Tops"
                  defaultId="__none__"
                  bind:value={() => String(catalogsStore.dashboardTopLimit), (val) => {
                    const parsed = parseInt(val, 10);
                    if (!Number.isNaN(parsed) && parsed !== catalogsStore.dashboardTopLimit) {
                      void store.handleChangeLocalDashboardTopLimit(parsed);
                    }
                  }}
                  items={[
                    { id: '5', label: 'Top 5' },
                    { id: '10', label: 'Top 10' },
                    { id: '15', label: 'Top 15' },
                    { id: '20', label: 'Top 20' }
                  ]}
                  isDarkMode={appSession.isDarkMode}
                  align="right"
                  dropdownWidthClass="w-36"
                  title="Configurar cantidad de elementos en los Tops del Dashboard"
                />
                {#if appSession.canExportDashboardExcel}
                  <button
                    type="button"
                    onclick={() => void store.exportDashboardExcel()}
                    disabled={store.isExportingExcel}
                    title="Descargar cuadro estadístico completo en Excel (.xlsx) según los filtros activos"
                    class={`h-8 px-2.5 inline-flex items-center gap-1.5 rounded-md border text-xs font-medium transition-colors ${
                      store.isExportingExcel ? 'opacity-60 cursor-wait' : 'cursor-pointer'
                    } ${
                      appSession.isDarkMode
                        ? 'border-emerald-700/70 bg-emerald-950/50 text-emerald-300 hover:bg-emerald-900/60 hover:border-emerald-500/70'
                        : 'border-emerald-300 bg-emerald-50 text-emerald-700 hover:bg-emerald-100 hover:border-emerald-400'
                    }`}
                  >
                    {#if store.isExportingExcel}
                      <svg class="w-3.5 h-3.5 animate-spin" fill="none" viewBox="0 0 24 24">
                        <circle class="opacity-25" cx="12" cy="12" r="10" stroke="currentColor" stroke-width="4"></circle>
                        <path class="opacity-75" fill="currentColor" d="M4 12a8 8 0 018-8V0C5.373 0 0 5.373 0 12h4z"></path>
                      </svg>
                      <span>Generando...</span>
                    {:else}
                      <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                        <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 10v6m0 0l-3-3m3 3l3-3m2 8H7a2 2 0 01-2-2V5a2 2 0 012-2h5.586a1 1 0 01.707.293l5.414 5.414a1 1 0 01.293.707V19a2 2 0 01-2 2z" />
                      </svg>
                      <span>Exportar Excel</span>
                    {/if}
                  </button>
                {/if}
                <button
                  type="button"
                  onclick={() => store.loadAllDashboardData()}
                  title="Recargar métricas del Dashboard"
                  class={`h-8 w-8 inline-flex items-center justify-center rounded-md border transition-colors cursor-pointer ${
                    appSession.isDarkMode
                      ? 'border-slate-700 bg-[#060a14] text-slate-400 hover:text-white hover:border-slate-600'
                      : 'border-slate-300 bg-white text-slate-600 hover:text-slate-900 hover:bg-slate-50'
                  }`}
                >
                  <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15"/></svg>
                </button>
              </div>
            </div>
          </div>

          <!-- PESTAÑAS DE NAVEGACIÓN DEL DASHBOARD (REORDENABLES COMO NAVEGADOR) -->
          <div
            data-dashboard-tabs="true"
            role="tablist"
            tabindex="-1"
            aria-label="Pestañas del Dashboard"
            ondragover={(e) => appSession.handleTabContainerDragOver('dashboard', e)}
            ondrop={(e) => appSession.commitTabReorder('dashboard', undefined, e)}
            class={`flex items-center gap-1 border-b overflow-x-auto [scrollbar-width:none] [-ms-overflow-style:none] [&::-webkit-scrollbar]:hidden ${
              appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'
            }`}
          >
            {#each appSession.dashboardTabOrder as dTab (dTab)}
              {@const tabAllowed =
                dTab === 'general' ? appSession.canViewDashGeneral
                : dTab === 'order_types' ? appSession.canViewDashOrderTypes
                : dTab === 'zones' ? appSession.canViewDashZones
                : dTab === 'technicians' ? appSession.canViewDashTechs
                : dTab === 'recurrence' ? appSession.canViewDashRecurrence
                : appSession.canViewDashWarranties}
              {#if tabAllowed}
                {@const isDraggingDash = appSession.draggingTabBar === 'dashboard' && appSession.draggingTabKey === dTab}
                {@const dropDashSide = appSession.tabDropTarget?.bar === 'dashboard' && appSession.tabDropTarget.key === dTab ? appSession.tabDropTarget.side : undefined}
                <button
                  type="button"
                  role="tab"
                  aria-selected={store.activeDashboardTab === dTab}
                  draggable="true"
                  data-tab-key={dTab}
                  data-tab-dragging={isDraggingDash ? 'true' : undefined}
                  data-drop-side={dropDashSide}
                  ondragstart={(e) => appSession.handleTabDragStart('dashboard', dTab, e)}
                  ondragover={(e) => appSession.handleTabDragOver('dashboard', dTab, e)}
                  ondrop={(e) => appSession.commitTabReorder('dashboard', dTab, e)}
                  ondragend={appSession.handleTabDragEnd}
                  onkeydown={(e) => appSession.handleTabKeyReorder('dashboard', dTab, e)}
                  onclick={() => {
                    if (Date.now() < appSession.suppressTabClickUntil) return;
                    store.activeDashboardTab = dTab;
                    if (dTab === 'general' && !store.generalStats) void store.loadDashboardGeneralStats();
                    else if (dTab === 'order_types' && !store.dashboardCategoriesStats) void store.loadDashboardCategoriesStats();
                    else if (dTab === 'zones') void store.loadDashboardZonesStats();
                    else if (dTab === 'technicians' && !store.techProdData) void store.loadDashboardTechniciansProductivity();
                    else if ((dTab === 'recurrence' || dTab === 'warranties') && !store.recurrenceData) void store.loadDashboardCustomerRecurrence();
                  }}
                  title={dTab === 'recurrence'
                    ? 'Estadística de clientes con más de 1 OT · Arrastra para acomodar esta pestaña'
                    : dTab === 'warranties'
                      ? 'Auditar garantías reales vs externas · Arrastra para acomodar esta pestaña'
                      : 'Arrastra para acomodar esta pestaña a tu gusto (se guarda automáticamente en tu cuenta)'}
                  class={`flex items-center gap-1.5 px-3 py-2 text-xs border-b-2 transition-colors whitespace-nowrap select-none ${
                    isDraggingDash ? 'cursor-grabbing' : 'cursor-pointer'
                  } ${
                    store.activeDashboardTab === dTab
                      ? 'border-[#0080FF] text-[#0080FF] font-semibold'
                      : appSession.isDarkMode
                        ? 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-700 font-medium'
                        : 'border-transparent text-slate-600 hover:text-slate-900 hover:border-slate-300 font-medium'
                  }`}
                >
                  {#if dTab === 'general'}
                    <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 19v-6a2 2 0 00-2-2H5a2 2 0 00-2 2v6a2 2 0 002 2h2a2 2 0 002-2zm0 0V9a2 2 0 012-2h2a2 2 0 012 2v10m-6 0a2 2 0 002 2h2a2 2 0 002-2m0 0V5a2 2 0 012-2h2a2 2 0 012 2v14a2 2 0 01-2 2h-2a2 2 0 01-2-2z"/></svg>
                    <span>General</span>
                    {#if store.generalStats}
                      <span class={`text-[11px] px-1.5 py-0.5 rounded font-mono font-semibold tabular-nums leading-none ${
                        store.activeDashboardTab === 'general'
                          ? 'bg-[#0080FF]/15 text-[#0080FF]'
                          : appSession.isDarkMode ? 'bg-slate-800 text-slate-300' : 'bg-slate-200/80 text-slate-700'
                      }`}>
                        {store.generalStats.total_ense} OTs
                      </span>
                    {/if}
                  {:else if dTab === 'order_types'}
                    <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M7 7h.01M7 3h5c.512 0 1.024.195 1.414.586l7 7a2 2 0 010 2.828l-7 7a2 2 0 01-2.828 0l-7-7A1.994 1.994 0 013 12V7a4 4 0 014-4z"/></svg>
                    <span>Tipos de orden</span>
                    {#if store.dashboardCategoriesStats}
                      <span class={`text-[11px] px-1.5 py-0.5 rounded font-mono font-semibold tabular-nums leading-none ${
                        store.activeDashboardTab === 'order_types'
                          ? 'bg-[#0080FF]/15 text-[#0080FF]'
                          : appSession.isDarkMode ? 'bg-slate-800 text-slate-300' : 'bg-slate-200/80 text-slate-700'
                      }`}>
                        {store.dashboardCategoriesStats.categories.length}
                      </span>
                    {/if}
                  {:else if dTab === 'zones'}
                    <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M17.657 16.657L13.414 20.9a1.998 1.998 0 01-2.827 0l-4.244-4.243a8 8 0 1111.314 0z"/><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15 11a3 3 0 11-6 0 3 3 0 016 0z"/></svg>
                    <span>Zonas y bases</span>
                    {#if store.zonesStats}
                      <span class={`text-[11px] px-1.5 py-0.5 rounded font-mono font-semibold tabular-nums leading-none ${
                        store.activeDashboardTab === 'zones'
                          ? 'bg-[#0080FF]/15 text-[#0080FF]'
                          : appSession.isDarkMode ? 'bg-slate-800 text-slate-300' : 'bg-slate-200/80 text-slate-700'
                      }`}>
                        {store.zonesStats.bases.length} {store.zonesStats.bases.length === 1 ? 'base' : 'bases'}
                      </span>
                    {/if}
                  {:else if dTab === 'technicians'}
                    <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M17 20h5v-2a3 3 0 00-5.356-1.857M17 20H7m10 0v-2c0-.656-.126-1.283-.356-1.857M7 20H2v-2a3 3 0 015.356-1.857M7 20v-2c0-.656.126-1.283.356-1.857m0 0a5.002 5.002 0 019.288 0M15 7a3 3 0 11-6 0 3 3 0 016 0z"/></svg>
                    <span>Técnicos</span>
                    {#if store.techProdData}
                      <span class={`text-[11px] px-1.5 py-0.5 rounded font-mono font-semibold tabular-nums leading-none ${
                        store.activeDashboardTab === 'technicians'
                          ? 'bg-emerald-500/18 text-emerald-400'
                          : appSession.isDarkMode ? 'bg-slate-800 text-emerald-400' : 'bg-emerald-100 text-emerald-800'
                      }`}>
                        {store.techProdData.total_executed}/{store.techProdData.total_route}
                      </span>
                    {/if}
                  {:else if dTab === 'recurrence'}
                    <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15"/></svg>
                    <span>Reincidencia</span>
                    {#if store.recurrenceData}
                      <span class={`text-[11px] px-1.5 py-0.5 rounded font-mono font-semibold tabular-nums leading-none ${
                        store.activeDashboardTab === 'recurrence'
                          ? 'bg-[#0080FF]/15 text-[#0080FF]'
                          : appSession.isDarkMode ? 'bg-slate-800 text-slate-300' : 'bg-slate-200/80 text-slate-700'
                      }`}>
                        {store.recurrenceData.total_multi_customers}
                      </span>
                    {/if}
                  {:else if dTab === 'warranties'}
                    {@const waTab = store.recurrenceData?.warranty_audit?.summary}
                    {@const pendingTab = waTab ? waTab.catalog_pending_count + waTab.hidden_suspects_count : 0}
                    <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12l2 2 4-4m6 2a9 9 0 11-18 0 9 9 0 0118 0z"/></svg>
                    <span>Garantías</span>
                    {#if waTab}
                      <span class={`text-[11px] px-1.5 py-0.5 rounded font-mono font-semibold tabular-nums leading-none ${
                        store.activeDashboardTab === 'warranties'
                          ? 'bg-[#0080FF]/15 text-[#0080FF]'
                          : pendingTab > 0
                            ? appSession.isDarkMode ? 'bg-amber-500/18 text-amber-300' : 'bg-amber-100 text-amber-800'
                            : appSession.isDarkMode ? 'bg-emerald-500/18 text-emerald-300' : 'bg-emerald-100 text-emerald-800'
                      }`}>
                        {waTab.net_real_warranties}{#if pendingTab > 0} · {pendingTab} rev.{/if}
                      </span>
                    {/if}
                  {/if}
                </button>
              {/if}
            {/each}
          </div>

          <!-- CONTENIDO: PESTAÑA GENERAL -->
          {#if store.activeDashboardTab === 'general'}
            {#if store.generalStatsLoading && !store.generalStats}
              <div class="flex flex-col items-center justify-center p-16 gap-3">
                <div class="w-7 h-7 border-2 border-blue-500/30 border-t-[#0080FF] rounded-full animate-spin"></div>
                <span class="text-xs text-slate-400 font-medium">Cargando métricas generales de operación...</span>
              </div>
            {:else if store.generalStats}
              <!-- TARJETAS COMPACTAS DE INDICADORES OPERATIVOS -->
              <div class="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-5 gap-2.5 tabular-nums">
                <!-- Tarjeta Principal: Total Órdenes Activas -->
                <button
                  type="button"
                  onclick={() => store.navigateToMctTab('TODAS')}
                  class={`px-3 py-2.5 rounded-md border transition-colors text-left cursor-pointer group hover:border-[#0080FF]/60 focus:outline-none ${
                    appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'
                  }`}
                  title="Ver todas las órdenes en Centro de Control de Trabajo (excluye Fuera de Área)"
                >
                  <div class="flex items-center justify-between gap-1">
                    <span class="text-[11px] font-semibold text-[#0080FF] truncate">
                      Total órdenes operativas
                    </span>
                    <span class="text-[10px] px-1.5 py-0.5 rounded font-medium bg-[#0080FF]/12 text-[#0080FF] group-hover:bg-[#0080FF] group-hover:text-white transition-colors whitespace-nowrap leading-none">
                      MCT →
                    </span>
                  </div>
                  <div class="flex items-baseline justify-between mt-1.5 gap-2">
                    <span class={`text-xl font-bold font-mono tracking-tight tabular-nums ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                      {store.generalStats.total_ense.toLocaleString()}
                    </span>
                    <span class="text-[11px] text-slate-400 truncate">Período activo</span>
                  </div>
                </button>

                <!-- Tarjetas Dinámicas por Estado del Catálogo de Homologación -->
                {#each store.generalStats.statuses as st}
                  <button
                    type="button"
                    onclick={() => store.navigateToMctTab(st.target_tab)}
                    class={`px-3 py-2.5 rounded-md border transition-colors text-left cursor-pointer group focus:outline-none ${
                      appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800 hover:border-slate-600' : 'bg-white border-slate-200 hover:border-slate-300'
                    }`}
                    title={`Clic para ir a la pestaña MCT: ${st.target_tab} (${st.count} de ${store.generalStats.total_ense})`}
                  >
                    <div class="flex items-center justify-between gap-1">
                      <span class={`text-[11px] font-semibold flex items-center gap-1.5 truncate ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>
                        <span class="w-2 h-2 rounded-full inline-block flex-shrink-0" style={`background-color: ${sanitizeHexColor(st.color_hex, '#0080FF')};`}></span>
                        <span class="truncate">{st.name}</span>
                      </span>
                      <span
                        class="text-[10px] font-mono font-semibold px-1.5 py-0.5 rounded flex-shrink-0 border tabular-nums leading-none"
                        style={getDynamicBadgeStyle(st.color_hex)}
                      >
                        {st.percentage}%
                      </span>
                    </div>
                    <div class="flex items-baseline justify-between mt-1.5 gap-2">
                      <span class={`text-xl font-bold font-mono tracking-tight tabular-nums ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                        {st.count.toLocaleString()}
                      </span>
                      <span class="text-[11px] text-slate-400 flex items-center gap-0.5 group-hover:text-[#0080FF] transition-colors truncate">
                        <span>{st.target_tab}</span>
                        <svg class="w-3 h-3 opacity-70" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 5l7 7-7 7"/></svg>
                      </span>
                    </div>
                  </button>
                {/each}

                <!-- Tarjeta para órdenes sin homologar (si las hay) -->
                {#if store.generalStats.unmapped_count > 0}
                  <button
                    type="button"
                    onclick={appSession.goToStatusMappings}
                    class={`px-3 py-2.5 rounded-md border border-dashed border-amber-500/50 text-left cursor-pointer group transition-colors focus:outline-none ${
                      appSession.isDarkMode ? 'bg-amber-500/5 hover:bg-amber-500/10' : 'bg-amber-50 hover:bg-amber-100/70'
                    }`}
                    title="Clic para vincular estados externos en Gobernanza > Estados"
                  >
                    <div class="flex items-center justify-between gap-1">
                      <span class={`text-[11px] font-semibold truncate ${appSession.isDarkMode ? 'text-amber-400' : 'text-amber-800'}`}>
                        Sin homologar
                      </span>
                      <span class={`text-[10px] px-1.5 py-0.5 rounded font-medium leading-none ${appSession.isDarkMode ? 'bg-amber-500/20 text-amber-300' : 'bg-amber-200/70 text-amber-800'}`}>
                        Config. →
                      </span>
                    </div>
                    <div class="flex items-baseline justify-between mt-1.5 gap-2">
                      <span class={`text-xl font-bold font-mono tracking-tight tabular-nums ${appSession.isDarkMode ? 'text-amber-400' : 'text-amber-700'}`}>
                        {store.generalStats.unmapped_count.toLocaleString()}
                      </span>
                      <span class={`text-[11px] truncate ${appSession.isDarkMode ? 'text-amber-400/80' : 'text-amber-700'}`}>Por clasificar</span>
                    </div>
                  </button>
                {/if}
              </div>

              <!-- BARRA COMPARATIVA VERTICAL ENTRE CATEGORÍAS DINÁMICAS (INTERACTIVA HACIA MCT) -->
              <div class={`p-3 sm:p-5 rounded-lg border min-w-0 ${
                appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'
              }`}>
                <!-- Encabezado de la Sección de Comparativa -->
                <div class={`flex flex-col sm:flex-row sm:items-center justify-between gap-3 pb-3.5 mb-5 border-b ${
                  appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'
                }`}>
                  <div>
                    <h3 class={`text-sm font-semibold flex items-center gap-2 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                      <svg class="w-4 h-4 text-[#0080FF] shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M16 8v8m-4-5v5m-4-2v2m-2 4h12a2 2 0 002-2V6a2 2 0 00-2-2H6a2 2 0 00-2 2v12a2 2 0 002 2z"/></svg>
                      <span>Comparativa vertical de categorías dinámicas</span>
                    </h3>
                    <p class={`text-xs mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                      Haz clic en cualquier barra para ir directamente a su pestaña correspondiente en la Mesa de Control (MCT).
                    </p>
                  </div>
                  <div class="flex items-center gap-2">
                    <span class={`text-xs font-medium px-2.5 py-1 rounded-md border tabular-nums ${
                      appSession.isDarkMode ? 'bg-slate-800 text-slate-300 border-slate-700' : 'bg-slate-50 text-slate-700 border-slate-200'
                    }`}>
                      Base: <strong class="font-mono">{store.generalStats.total_ense} OTs</strong>
                    </span>
                  </div>
                </div>

                <!-- Gráfico de Columnas Verticales -->
                <div class="relative pt-4 pb-2 px-0 sm:px-4 overflow-x-auto">
                  <!-- Líneas Guía de Fondo -->
                  <div class="absolute inset-x-1 sm:inset-x-4 top-4 bottom-14 flex flex-col justify-between pointer-events-none opacity-15">
                    <div class="w-full border-b border-slate-400"></div>
                    <div class="w-full border-b border-slate-400"></div>
                    <div class="w-full border-b border-slate-400"></div>
                    <div class="w-full border-b border-slate-400"></div>
                    <div class="w-full border-b border-slate-400"></div>
                  </div>

                  <!-- Columnas / Barras Verticales Interactivos -->
                  <div class="relative z-10 flex items-end justify-between sm:justify-around gap-1.5 sm:gap-8 min-h-[220px] sm:min-h-[250px] pb-3 tabular-nums">
                    {#each store.generalStats.statuses as st}
                      {@const barPct = store.generalStats.total_ense > 0 ? (st.count / store.maxGeneralStatusVal) * 100 : 0}
                      <button
                        type="button"
                        onclick={() => store.navigateToMctTab(st.target_tab)}
                        class={`flex flex-col items-center flex-1 min-w-[68px] sm:min-w-0 max-w-[140px] group cursor-pointer focus:outline-none rounded-md p-1 sm:p-2 transition-colors ${
                          appSession.isDarkMode ? 'hover:bg-slate-800/40' : 'hover:bg-slate-100/70'
                        }`}
                        title={`Clic para ir a la pestaña MCT: ${st.target_tab}`}
                      >
                        <!-- Valores Superiores -->
                        <div class="flex flex-col items-center mb-2">
                          <span class={`text-sm sm:text-base font-bold font-mono tabular-nums group-hover:text-[#0080FF] transition-colors ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                            {st.count.toLocaleString()}
                          </span>
                          <span 
                            class="text-[11px] font-mono font-semibold px-1.5 py-0.5 rounded mt-0.5 border tabular-nums leading-none"
                            style={getDynamicBadgeStyle(st.color_hex)}
                          >
                            {st.percentage}%
                          </span>
                        </div>

                        <!-- Track y Barra Vertical -->
                        <div class={`w-11 sm:w-20 h-36 sm:h-44 rounded-md p-1 flex items-end justify-center relative overflow-hidden border transition-colors ${
                          appSession.isDarkMode
                            ? 'bg-slate-900/70 border-slate-800 group-hover:border-slate-600'
                            : 'bg-slate-100 border-slate-200 group-hover:border-slate-300'
                        }`}>
                          <div 
                            class="w-full rounded-t transition-all duration-300 ease-out"
                            style={`height: ${Math.max(barPct, st.count > 0 ? 8 : 4)}%; background-color: ${sanitizeHexColor(st.color_hex, '#0080FF')};`}
                          ></div>
                        </div>

                        <!-- Etiqueta Inferior -->
                        <div class="mt-2 sm:mt-2.5 flex flex-col items-center text-center w-full min-w-0">
                          <span class={`text-[10px] sm:text-xs font-semibold flex items-center justify-center gap-1 sm:gap-1.5 max-w-full ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>
                            <span class="w-1.5 h-1.5 sm:w-2 sm:h-2 rounded-full inline-block shrink-0" style={`background-color: ${sanitizeHexColor(st.color_hex, '#0080FF')};`}></span>
                            <span class="truncate">{st.name}</span>
                          </span>
                          <span class={`text-[9px] sm:text-[10px] font-medium mt-1 px-1 sm:px-1.5 py-0.5 rounded transition-colors flex items-center justify-center gap-0.5 sm:gap-1 max-w-full ${
                            appSession.isDarkMode
                              ? 'text-slate-400 bg-slate-800/80 group-hover:text-[#0080FF]'
                              : 'text-slate-600 bg-slate-100 group-hover:text-[#0080FF]'
                          }`}>
                            <span class="truncate">MCT: {st.target_tab}</span>
                            <svg class="w-2.5 h-2.5 shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M14 5l7 7m0 0l-7 7m7-7H3"/></svg>
                          </span>
                        </div>
                      </button>
                    {/each}

                    <!-- Columna adicional para Sin Homologar si hay órdenes pendientes -->
                    {#if store.generalStats.unmapped_count > 0}
                      {@const unmappedPct = (store.generalStats.unmapped_count / store.maxGeneralStatusVal) * 100}
                      {@const unmappedRatio = store.generalStats.total_ense > 0 ? ((store.generalStats.unmapped_count / store.generalStats.total_ense) * 100).toFixed(1) : '0.0'}
                      <button
                        type="button"
                        onclick={appSession.goToStatusMappings}
                        class="flex flex-col items-center flex-1 min-w-[68px] sm:min-w-0 max-w-[140px] group cursor-pointer focus:outline-none rounded-md p-1 sm:p-2 transition-colors hover:bg-amber-500/10"
                        title="Clic para ir a vincular estados en Homologación de Estados"
                      >
                        <div class="flex flex-col items-center mb-2">
                          <span class="text-sm sm:text-base font-bold font-mono text-amber-500 tabular-nums">
                            {store.generalStats.unmapped_count.toLocaleString()}
                          </span>
                          <span class="text-[11px] font-mono font-semibold px-1.5 py-0.5 rounded mt-0.5 bg-amber-500/15 text-amber-500 border border-amber-500/35 tabular-nums leading-none">
                            {unmappedRatio}%
                          </span>
                        </div>

                        <div class={`w-11 sm:w-20 h-36 sm:h-44 rounded-md p-1 flex items-end justify-center relative overflow-hidden border border-dashed border-amber-500/60 group-hover:border-amber-400 transition-colors ${
                          appSession.isDarkMode ? 'bg-slate-900/70' : 'bg-slate-100'
                        }`}>
                          <div 
                            class="w-full rounded-t bg-amber-500 transition-all duration-300 ease-out"
                            style={`height: ${Math.max(unmappedPct, 8)}%;`}
                          ></div>
                        </div>

                        <div class="mt-2 sm:mt-2.5 flex flex-col items-center text-center w-full min-w-0">
                          <span class="text-[10px] sm:text-xs font-semibold text-amber-500 flex items-center justify-center gap-1 sm:gap-1.5 max-w-full">
                            <span class="w-1.5 h-1.5 sm:w-2 sm:h-2 rounded-full bg-amber-500 inline-block shrink-0"></span>
                            <span class="truncate">Sin homologar</span>
                          </span>
                          <span class="text-[9px] sm:text-[10px] text-amber-500 font-medium mt-1 px-1 sm:px-1.5 py-0.5 rounded bg-amber-500/12 flex items-center justify-center gap-0.5 sm:gap-1 max-w-full">
                            <span class="truncate">Configurar</span>
                            <svg class="w-2.5 h-2.5 shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M14 5l7 7m0 0l-7 7m7-7H3"/></svg>
                          </span>
                        </div>
                      </button>
                    {/if}
                  </div>
                </div>

                <!-- Pie de Gráfico Informativo -->
                <div class={`mt-3 pt-3 border-t flex flex-wrap items-center justify-between text-xs gap-2 ${
                  appSession.isDarkMode ? 'border-slate-800 text-slate-400' : 'border-slate-200 text-slate-500'
                }`}>
                  <div class="flex items-center gap-2">
                    <svg class="w-4 h-4 text-emerald-500 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M13 16h-1v-4h-1m1-4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z"/></svg>
                    <span>Categorías sincronizadas con <strong>Homologación de Estados JANTRAR</strong>. Clic en cualquier barra para navegar.</span>
                  </div>
                  <div class="flex flex-wrap items-center gap-3">
                    {#each store.generalStats.statuses as st}
                      <button
                        type="button"
                        onclick={() => store.navigateToMctTab(st.target_tab)}
                        class="flex items-center gap-1.5 hover:underline cursor-pointer"
                        title={`Ir a ${st.target_tab}`}
                      >
                        <span class="w-2 h-2 rounded-full" style={`background-color: ${sanitizeHexColor(st.color_hex, '#0080FF')};`}></span>
                        <span class={`font-medium ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>{st.name}</span>
                      </button>
                    {/each}
                  </div>
                </div>
              </div>
            {/if}
          {:else if store.activeDashboardTab === 'order_types'}
            {#if store.dashboardCategoriesStatsLoading && !store.dashboardCategoriesStats}
              <div class="flex flex-col items-center justify-center p-16 gap-3">
                <div class="w-7 h-7 border-2 border-blue-500/30 border-t-[#0080FF] rounded-full animate-spin"></div>
                <span class="text-xs text-slate-400 font-medium">Cargando tipos de órdenes por categoría JANTRAR...</span>
              </div>
            {:else if store.dashboardCategoriesStats}
              <div class="space-y-5">
                <!-- RESUMEN DE CATEGORÍAS OPERATIVAS (CATÁLOGO JANTRAR) -->
                <div>
                  <div class="flex flex-wrap items-center justify-between gap-2 mb-2.5">
                    <div class="flex flex-wrap items-center gap-2">
                      <h3 class={`text-xs font-semibold flex items-center gap-1.5 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                        <svg class="w-4 h-4 text-[#0080FF]" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 11H5m14 0a2 2 0 012 2v6a2 2 0 01-2 2H5a2 2 0 01-2-2v-6a2 2 0 012-2m14 0V9a2 2 0 00-2-2M5 11V9a2 2 0 012-2m0 0V5a2 2 0 012-2h6a2 2 0 012 2v2M7 7h10"/></svg>
                        <span>Categorías operativas JANTRAR</span>
                      </h3>
                      <span class="text-[11px] text-slate-400 hidden sm:inline">Clic para filtrar el Top {catalogsStore.dashboardTopLimit}</span>
                    </div>
                    <span class="text-[11px] px-2 py-0.5 rounded font-semibold bg-[#0080FF]/12 text-[#0080FF] border border-[#0080FF]/25 font-mono tabular-nums">
                      Total Activo: {store.dashboardCategoriesStats.total_ense} OTs
                    </span>
                  </div>

                  <!-- TARJETAS COMPACTAS Y SOBRIAS DE CATEGORÍA -->
                  <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-2.5 tabular-nums">
                    {#each store.dashboardCategoriesStats.categories as cat}
                      <button
                        type="button"
                        onclick={() => store.selectedTopCategoryFilter = (store.selectedTopCategoryFilter === cat.code ? 'ALL' : cat.code)}
                        class={`p-3 rounded-md border transition-colors text-left cursor-pointer group focus:outline-none ${
                          store.selectedTopCategoryFilter === cat.code
                            ? 'ring-1 ring-[#0080FF] bg-[#0080FF]/10 border-[#0080FF]'
                            : appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800 hover:border-slate-600' : 'bg-white border-slate-200 hover:border-slate-300'
                        }`}
                        title={cat.description || `Filtrar Top ${catalogsStore.dashboardTopLimit} para ${cat.name}`}
                      >
                        <div class="flex items-center justify-between gap-2 mb-1.5">
                          <span class={`text-xs font-semibold flex items-center gap-1.5 truncate ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-800'}`}>
                            <span class="w-2 h-2 rounded-full inline-block flex-shrink-0" style={`background-color: ${sanitizeHexColor(cat.color, '#0080FF')};`}></span>
                            <span class="truncate">{cat.name}</span>
                          </span>
                          <span class={`text-[11px] px-1.5 py-0.5 rounded font-mono font-semibold flex-shrink-0 tabular-nums leading-none ${
                            appSession.isDarkMode ? 'bg-slate-800 text-slate-300' : 'bg-slate-100 text-slate-700'
                          }`}>
                            {cat.percentage}%
                          </span>
                        </div>

                        <div class="flex items-baseline justify-between mb-1.5">
                          <span class={`text-xl font-bold font-mono tracking-tight tabular-nums ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                            {cat.total.toLocaleString()}
                          </span>
                          <span class="text-[11px] text-slate-400">órdenes</span>
                        </div>

                        <!-- Mini barra de progreso sobria -->
                        <div data-win98-progress-track="true" class={`w-full rounded-sm h-1 overflow-hidden mb-2 ${appSession.isDarkMode ? 'bg-slate-800' : 'bg-slate-200'}`}>
                          <div 
                            data-win98-progress-fill="true"
                            class="h-full rounded-sm bg-[#0080FF] transition-all duration-300" 
                            style={`width: ${Math.min(cat.percentage, 100)}%;`}
                          ></div>
                        </div>

                        <!-- Desglose compacto sin saturación de colores -->
                        <div class={`grid grid-cols-2 gap-1 pt-2 border-t text-[11px] ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-100'}`}>
                          <div class={`flex items-center justify-between px-2 py-0.5 rounded ${appSession.isDarkMode ? 'bg-[#060a14] text-slate-300' : 'bg-slate-50 text-slate-700'}`}>
                            <span class="text-slate-400">Abiertas:</span>
                            <strong class="font-mono text-amber-400">{cat.pendientes}</strong>
                          </div>
                          <div class={`flex items-center justify-between px-2 py-0.5 rounded ${appSession.isDarkMode ? 'bg-[#060a14] text-slate-300' : 'bg-slate-50 text-slate-700'}`}>
                            <span class="text-slate-400">En ruta:</span>
                            <strong class="font-mono text-sky-400">{cat.programadas}</strong>
                          </div>
                          <div class={`flex items-center justify-between px-2 py-0.5 rounded ${appSession.isDarkMode ? 'bg-[#060a14] text-slate-300' : 'bg-slate-50 text-slate-700'}`}>
                            <span class="text-slate-400">Ejecutadas:</span>
                            <strong class="font-mono text-emerald-400">{cat.finalizadas}</strong>
                          </div>
                          <div class={`flex items-center justify-between px-2 py-0.5 rounded ${appSession.isDarkMode ? 'bg-[#060a14] text-slate-300' : 'bg-slate-50 text-slate-700'}`}>
                            <span class="text-slate-400">Anuladas:</span>
                            <strong class="font-mono text-slate-400">{cat.anuladas}</strong>
                          </div>
                        </div>
                      </button>
                    {/each}

                    <!-- Si hay órdenes sin clasificar -->
                    {#if store.dashboardCategoriesStats.unclassified_category}
                      {@const unclass = store.dashboardCategoriesStats.unclassified_category}
                      <button
                        type="button"
                        onclick={() => store.selectedTopCategoryFilter = (store.selectedTopCategoryFilter === 'SIN_CATEGORIA' ? 'ALL' : 'SIN_CATEGORIA')}
                        class={`p-3 rounded-md border border-dashed transition-colors text-left cursor-pointer group hover:border-amber-400 focus:outline-none ${
                          store.selectedTopCategoryFilter === 'SIN_CATEGORIA' ? 'ring-1 ring-amber-500 bg-amber-500/10' : ''
                        } ${
                          appSession.isDarkMode ? 'bg-[#0d1424] border-amber-500/40' : 'bg-white border-amber-400'
                        }`}
                        title="Clic para ver tipos sin clasificar (Admin › Tipos de Orden)"
                      >
                        <div class="flex items-center justify-between gap-2 mb-1.5">
                          <span class="text-xs font-semibold text-amber-400 flex items-center gap-1.5 truncate">
                            <span class="w-2 h-2 rounded-full bg-amber-500 inline-block flex-shrink-0"></span>
                            <span class="truncate">{unclass.name}</span>
                          </span>
                          <span class="text-[11px] px-1.5 py-0.5 rounded font-mono font-semibold bg-amber-500/15 text-amber-400 tabular-nums leading-none">
                            {unclass.percentage}%
                          </span>
                        </div>
                        <div class="flex items-baseline justify-between mb-1.5">
                          <span class="text-xl font-bold font-mono tracking-tight text-amber-400 tabular-nums">
                            {unclass.total.toLocaleString()}
                          </span>
                          <span class="text-[11px] text-slate-400">órdenes</span>
                        </div>
                        <p class="text-[11px] text-slate-400 leading-snug">
                          Pendientes en <strong>Catálogos › Tipos de Orden</strong>.
                        </p>
                      </button>
                    {/if}
                  </div>
                </div>

                <!-- BARRA COMPARATIVA DE DISTRIBUCIÓN -->
                <div class={`rounded-lg p-4 border ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
                  <div class="flex flex-wrap items-center justify-between gap-2 mb-3">
                    <span class={`text-xs font-semibold flex items-center gap-2 ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>
                      <svg class="w-4 h-4 text-[#0080FF]" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M11 3.055A9.001 9.001 0 1020.945 13H11V3.055z"/><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M20.488 9H15V3.512A9.025 9.025 0 0120.488 9z"/></svg>
                      <span>Distribución relativa por categoría operativa</span>
                    </span>
                    <span class="text-xs font-semibold font-mono text-[#0080FF] tabular-nums">
                      {store.dashboardCategoriesStats.total_ense} OTs totales
                    </span>
                  </div>

                  <div data-win98-progress-track="true" class={`w-full h-3 rounded overflow-hidden flex gap-0.5 p-0.5 ${appSession.isDarkMode ? 'bg-slate-800/80' : 'bg-slate-200'}`}>
                    {#each store.dashboardCategoriesStats.categories as cat}
                      {#if cat.total > 0}
                        <button
                          type="button"
                          data-win98-progress-segment="true"
                          class="h-full rounded-xs transition-opacity hover:opacity-85 cursor-pointer relative group focus:outline-none"
                          style={`width: ${cat.percentage}%; background-color: ${sanitizeHexColor(cat.color, '#0080FF')}; min-width: 6px;`}
                          title={`${cat.name}: ${cat.total} OTs (${cat.percentage}%)`}
                          onclick={() => store.selectedTopCategoryFilter = (store.selectedTopCategoryFilter === cat.code ? 'ALL' : cat.code)}
                        ></button>
                      {/if}
                    {/each}
                  </div>

                  <!-- Leyenda Dinámica -->
                  <div class={`flex flex-wrap items-center gap-4 mt-3 pt-3 border-t text-xs tabular-nums ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
                    {#each store.dashboardCategoriesStats.categories as cat}
                      <button
                        type="button"
                        onclick={() => store.selectedTopCategoryFilter = (store.selectedTopCategoryFilter === cat.code ? 'ALL' : cat.code)}
                        class={`flex items-center gap-1.5 transition-colors cursor-pointer ${
                          store.selectedTopCategoryFilter === cat.code ? 'font-semibold underline' : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                        }`}
                      >
                        <span class="w-2.5 h-2.5 rounded-full inline-block" style={`background-color: ${sanitizeHexColor(cat.color, '#0080FF')};`}></span>
                        <span class={appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}>{cat.name}:</span>
                        <strong class="font-mono" style={`color: ${sanitizeHexColor(cat.color, '#0080FF')};`}>{cat.total} ({cat.percentage}%)</strong>
                      </button>
                    {/each}
                  </div>
                </div>

                <!-- SECCIÓN: RANKINGS TOP DE TIPOS DE ÓRDENES -->
                <div class="space-y-3">
                  <div class="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
                    <div>
                      <h3 class={`text-sm font-semibold flex items-center gap-2 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                        <svg class="w-4 h-4 text-amber-500" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M13 10V3L4 14h7v7l9-11h-7z"/></svg>
                        <span>Top {catalogsStore.dashboardTopLimit} de tipos de órdenes por categoría</span>
                      </h3>
                      <p class={`text-xs mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                        Haz clic en cualquier tipo de orden para desplegar la lista de órdenes asociadas.
                      </p>
                    </div>

                    <!-- Selector de Categoría -->
                    <div class={`flex flex-wrap items-center gap-1 p-1 rounded-md border ${
                      appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-100 border-slate-200'
                    }`}>
                      <button
                        type="button"
                        onclick={() => store.selectedTopCategoryFilter = 'ALL'}
                        class={`px-2.5 py-1 rounded text-xs font-medium transition-colors cursor-pointer ${
                          store.selectedTopCategoryFilter === 'ALL'
                            ? 'bg-[#0080FF] text-white font-semibold'
                            : appSession.isDarkMode ? 'text-slate-400 hover:text-white hover:bg-slate-800/60' : 'text-slate-600 hover:text-slate-900 hover:bg-white'
                        }`}
                      >
                        Todas ({store.dashboardCategoriesStats.categories.length})
                      </button>
                      {#each store.dashboardCategoriesStats.categories as cat}
                        <button
                          type="button"
                          onclick={() => store.selectedTopCategoryFilter = cat.code}
                          class={`px-2.5 py-1 rounded text-xs font-medium flex items-center gap-1.5 transition-colors cursor-pointer ${
                            store.selectedTopCategoryFilter === cat.code
                              ? 'bg-[#0080FF] text-white font-semibold'
                              : appSession.isDarkMode ? 'text-slate-400 hover:text-white hover:bg-slate-800/60' : 'text-slate-600 hover:text-slate-900 hover:bg-white'
                          }`}
                        >
                          <span class="w-2 h-2 rounded-full inline-block" style={`background-color: ${sanitizeHexColor(cat.color, '#0080FF')};`}></span>
                          <span>{cat.name}</span>
                          <span class={`text-[10px] px-1.5 py-0.5 rounded font-mono tabular-nums leading-none ${
                            store.selectedTopCategoryFilter === cat.code
                              ? 'bg-white/20 text-white'
                              : appSession.isDarkMode ? 'bg-slate-800 text-slate-300' : 'bg-slate-200/80 text-slate-700'
                          }`}>
                            {cat.top_types.length}
                          </span>
                        </button>
                      {/each}
                    </div>
                  </div>

                  <!-- Paneles Dinámicos Top por Categoría -->
                  <div class={`grid gap-4 ${store.selectedTopCategoryFilter === 'ALL' ? 'grid-cols-1 xl:grid-cols-2' : 'grid-cols-1'}`}>
                    {#each (store.selectedTopCategoryFilter === 'ALL' ? store.dashboardCategoriesStats.categories : store.dashboardCategoriesStats.categories.filter(c => c.code.toUpperCase() === store.selectedTopCategoryFilter.toUpperCase())) as cat}
                      <div class={`rounded-lg border p-4 ${
                        appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'
                      }`}>
                        <!-- Cabecera del Panel de Categoría -->
                        <div class={`flex items-center justify-between pb-3 mb-3 border-b ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
                          <div class="flex items-center gap-2.5">
                            <span class="w-3 h-3 rounded inline-block" style={`background-color: ${sanitizeHexColor(cat.color, '#0080FF')};`}></span>
                            <div>
                              <h4 class={`text-xs font-semibold ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                                Top {catalogsStore.dashboardTopLimit} en {cat.name}
                              </h4>
                              <span class="text-[11px] text-slate-400 tabular-nums">
                                {cat.total} órdenes totales ({cat.percentage}% del total)
                              </span>
                            </div>
                          </div>
                          <span class="text-[11px] px-2 py-0.5 rounded font-mono font-semibold tabular-nums" style={`background-color: ${sanitizeHexColor(cat.color, '#0080FF')}20; color: ${sanitizeHexColor(cat.color, '#0080FF')}; border: 1px solid ${sanitizeHexColor(cat.color, '#0080FF')}40;`}>
                            {cat.top_types.length} tipos
                          </span>
                        </div>

                        <!-- Lista de Tipos de Orden Top -->
                        {#if cat.top_types.length === 0}
                          <div class="py-10 text-center text-xs text-slate-400">
                            <svg class="w-7 h-7 mx-auto text-slate-600 mb-2" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5" d="M20 13V6a2 2 0 00-2-2H6a2 2 0 00-2 2v7m16 0v5a2 2 0 01-2 2H6a2 2 0 01-2-2v-5m16 0h-2.586a1 1 0 00-.707.293l-2.414 2.414a1 1 0 01-.707.293h-3.172a1 1 0 01-.707-.293l-2.414-2.414A1 1 0 006.586 13H4"/></svg>
                            No hay órdenes de tipo <strong>{cat.name}</strong> en el período seleccionado.
                          </div>
                        {:else}
                          {@const maxCatTypeTotal = Math.max(...cat.top_types.map(t => t.total), 1)}
                          <div class="space-y-1.5">
                            {#each cat.top_types as item, idx}
                              {@const pctOfCat = ((item.total / maxCatTypeTotal) * 100).toFixed(0)}
                              <button
                                type="button"
                                onclick={() => store.openDrilldownForOrderType(item.order_type, item.operation_category || cat.code)}
                                class={`w-full p-2.5 rounded-md border text-left transition-colors cursor-pointer group flex items-center justify-between gap-3 focus:outline-none ${
                                  appSession.isDarkMode 
                                    ? 'bg-[#060a14] border-slate-800 hover:bg-slate-800/70 hover:border-slate-600' 
                                    : 'bg-slate-50 border-slate-200 hover:bg-white hover:border-blue-400'
                                }`}
                                title={`Ver las ${item.total} órdenes de "${item.order_type}"`}
                              >
                                <!-- Posición y Nombre -->
                                <div class="flex items-center gap-2.5 min-w-0 flex-1">
                                  <span class={`w-6 h-6 rounded flex items-center justify-center text-[11px] font-mono font-semibold flex-shrink-0 tabular-nums ${
                                    idx === 0
                                      ? appSession.isDarkMode ? 'bg-amber-500/20 text-amber-300 border border-amber-500/35' : 'bg-amber-100 text-amber-800 border border-amber-300'
                                      : idx === 1
                                        ? appSession.isDarkMode ? 'bg-slate-700/70 text-slate-200 border border-slate-600' : 'bg-slate-200 text-slate-800 border border-slate-300'
                                        : idx === 2
                                          ? appSession.isDarkMode ? 'bg-orange-500/20 text-orange-300 border border-orange-500/35' : 'bg-orange-100 text-orange-800 border border-orange-300'
                                          : appSession.isDarkMode ? 'bg-slate-800 text-slate-400 border border-slate-700' : 'bg-slate-100 text-slate-600 border border-slate-200'
                                  }`}>
                                    {idx + 1}
                                  </span>
                                  <div class="min-w-0 flex-1">
                                    <div class="flex flex-wrap items-center gap-2">
                                      <span class={`text-xs font-semibold truncate group-hover:text-[#0080FF] transition-colors ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>
                                        {item.order_type}
                                      </span>
                                    </div>
                                    <!-- Barra proporcional interna -->
                                    <div data-win98-progress-track="true" class={`w-full rounded-sm h-1 overflow-hidden mt-1.5 max-w-md ${appSession.isDarkMode ? 'bg-slate-800' : 'bg-slate-200'}`}>
                                      <div 
                                        data-win98-progress-fill="true"
                                        class="h-full rounded-sm transition-all duration-300"
                                        style={`width: ${pctOfCat}%; background-color: ${sanitizeHexColor(cat.color, '#0080FF')};`}
                                      ></div>
                                    </div>
                                  </div>
                                </div>

                                <!-- Micro-estados y Conteo Total -->
                                <div class="flex items-center gap-2.5 flex-shrink-0 tabular-nums">
                                  <div class="hidden sm:flex items-center gap-1.5 text-[11px] font-medium font-mono">
                                    {#if item.pendientes > 0}
                                      <span class="px-1.5 py-0.5 rounded bg-amber-500/12 text-amber-400" title="Pendientes">
                                        {item.pendientes} pend
                                      </span>
                                    {/if}
                                    {#if item.finalizadas > 0}
                                      <span class="px-1.5 py-0.5 rounded bg-emerald-500/12 text-emerald-400" title="Finalizadas">
                                        {item.finalizadas} ejec
                                      </span>
                                    {/if}
                                    {#if item.anuladas > 0}
                                      <span class="px-1.5 py-0.5 rounded bg-rose-500/12 text-rose-400" title="Anuladas">
                                        {item.anuladas} anul
                                      </span>
                                    {/if}
                                  </div>

                                  <span class="px-2 py-1 rounded-md bg-[#0080FF]/12 text-[#0080FF] font-mono font-semibold text-xs group-hover:bg-[#0080FF] group-hover:text-white transition-colors flex items-center gap-1">
                                    {item.total} OTs
                                    <svg class="w-3 h-3" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 5l7 7-7 7"/></svg>
                                  </span>
                                </div>
                              </button>
                            {/each}
                          </div>
                        {/if}
                      </div>
                    {/each}
                  </div>
                </div>
              </div>
            {/if}
          {:else if store.activeDashboardTab === 'zones'}
            <!-- BARRA COMPACTA DE FILTROS GEOGRÁFICOS (ESTILO CENTRO DE CONTROL) -->
            <div class={`p-2.5 rounded-xl border flex flex-wrap items-center justify-between gap-2 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200 shadow-xs'}`}>
              <div class="flex flex-wrap items-center gap-1.5">
                <!-- Agrupación: Colonia vs Sector -->
                <div class={`flex flex-wrap sm:inline-flex max-w-full gap-0.5 p-0.5 rounded-full border ${appSession.isDarkMode ? 'bg-white/[0.03] border-white/[0.08]' : 'bg-slate-100 border-slate-200'}`}>
                  <button
                    type="button"
                    onclick={() => {
                      if (store.dashboardZoneMode !== 'colonia') {
                        store.dashboardZoneMode = 'colonia';
                        store.loadDashboardZonesStats('colonia', store.dashboardZonesStatusScope);
                      }
                    }}
                    class={`h-6 px-3 rounded-full text-[11px] font-semibold transition-colors cursor-pointer ${
                      store.dashboardZoneMode === 'colonia'
                        ? 'bg-[#0080FF] text-white'
                        : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                    }`}
                  >
                    Por Colonia
                  </button>
                  <button
                    type="button"
                    onclick={() => {
                      if (store.dashboardZoneMode !== 'sector') {
                        store.dashboardZoneMode = 'sector';
                        store.loadDashboardZonesStats('sector', store.dashboardZonesStatusScope);
                      }
                    }}
                    class={`h-6 px-3 rounded-full text-[11px] font-semibold transition-colors cursor-pointer ${
                      store.dashboardZoneMode === 'sector'
                        ? 'bg-[#0080FF] text-white'
                        : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                    }`}
                  >
                    Por Sector
                  </button>
                </div>

                <!-- Universo de estados -->
                <div class={`flex flex-wrap sm:inline-flex max-w-full gap-0.5 p-0.5 rounded-full border ${appSession.isDarkMode ? 'bg-white/[0.03] border-white/[0.08]' : 'bg-slate-100 border-slate-200'}`}>
                  <button
                    type="button"
                    onclick={() => {
                      if (store.dashboardZonesStatusScope !== 'ALL') {
                        store.dashboardZonesStatusScope = 'ALL';
                        store.loadDashboardZonesStats(store.dashboardZoneMode, 'ALL');
                      }
                    }}
                    class={`h-6 px-2.5 rounded-full text-[11px] font-semibold transition-colors cursor-pointer ${
                      store.dashboardZonesStatusScope === 'ALL'
                        ? 'bg-slate-700 text-white'
                        : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                    }`}
                  >
                    Todas
                  </button>
                  <button
                    type="button"
                    onclick={() => {
                      if (store.dashboardZonesStatusScope !== 'OPEN') {
                        store.dashboardZonesStatusScope = 'OPEN';
                        store.loadDashboardZonesStats(store.dashboardZoneMode, 'OPEN');
                      }
                    }}
                    class={`h-6 px-2.5 rounded-full text-[11px] font-semibold transition-colors cursor-pointer ${
                      store.dashboardZonesStatusScope === 'OPEN'
                        ? 'bg-amber-600 text-white'
                        : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                    }`}
                  >
                    Abiertas
                  </button>
                  <button
                    type="button"
                    onclick={() => {
                      if (store.dashboardZonesStatusScope !== 'EXECUTED') {
                        store.dashboardZonesStatusScope = 'EXECUTED';
                        store.loadDashboardZonesStats(store.dashboardZoneMode, 'EXECUTED');
                      }
                    }}
                    class={`h-6 px-2.5 rounded-full text-[11px] font-semibold transition-colors cursor-pointer ${
                      store.dashboardZonesStatusScope === 'EXECUTED'
                        ? 'bg-emerald-600 text-white'
                        : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                    }`}
                  >
                    Ejecutadas
                  </button>
                </div>

                {#if store.zonesStats && store.zonesStats.bases.length > 0}
                  <div class="flex flex-wrap items-center gap-1.5 pl-1">
                    <button
                      type="button"
                      onclick={() => store.selectedZoneBaseFilter = 'ALL'}
                      class={`h-7 px-3 rounded-full text-xs font-medium border transition-colors cursor-pointer tabular-nums ${
                        store.selectedZoneBaseFilter === 'ALL'
                          ? 'bg-[#0080FF] text-white border-[#0080FF] font-semibold'
                          : appSession.isDarkMode
                            ? 'border-white/[0.08] bg-white/[0.04] text-slate-300 hover:border-white/[0.18] hover:text-white'
                            : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50'
                      }`}
                    >
                      Bases: Todas ({store.zonesStats.bases.length})
                    </button>
                    {#each store.zonesStats.bases as bChip}
                      <button
                        type="button"
                        onclick={() => store.selectedZoneBaseFilter = store.selectedZoneBaseFilter === bChip.base_name ? 'ALL' : bChip.base_name}
                        class={`h-7 px-3 rounded-full text-xs font-medium border transition-colors cursor-pointer flex items-center gap-1 ${
                          store.selectedZoneBaseFilter === bChip.base_name
                            ? 'bg-[#0080FF] text-white border-[#0080FF] font-semibold'
                            : appSession.isDarkMode
                              ? 'border-white/[0.08] bg-white/[0.04] text-slate-300 hover:border-white/[0.18] hover:text-white'
                              : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50'
                        }`}
                      >
                        <span>{bChip.base_name}</span>
                        <span class={`text-[10px] font-mono tabular-nums ${store.selectedZoneBaseFilter === bChip.base_name ? 'text-white/90' : appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                          {bChip.total}
                        </span>
                      </button>
                    {/each}
                  </div>
                {/if}
              </div>

              <div class="flex items-center gap-2">
                {#if store.zonesStats}
                  <span
                    class={`text-[11px] font-mono font-semibold tabular-nums px-2 py-1 rounded-md border hidden sm:inline ${
                      appSession.isDarkMode
                        ? 'bg-sky-500/10 text-sky-400 border-sky-500/20'
                        : 'bg-sky-50 text-sky-700 border-sky-200'
                    }`}
                    title={`Haz clic en cualquier colonia, sector o contador para inspeccionar órdenes. Respeta filtros globales y Top ${catalogsStore.dashboardTopLimit}.`}
                  >
                    {store.zonesStats.total_ense} OTs · Top {catalogsStore.dashboardTopLimit}
                  </span>
                {/if}
                <div class="relative w-full sm:w-56">
                  <input
                    type="text"
                    bind:value={store.zoneSearchQuery}
                    placeholder={store.dashboardZoneMode === 'sector' ? 'Buscar sector...' : 'Buscar colonia o sector...'}
                    class={`w-full h-7 pl-7 pr-6 text-[11px] rounded-md border transition-colors focus:outline-none focus:border-[#0080FF] ${
                      appSession.isDarkMode
                        ? 'bg-[#060a14] border-slate-700 text-white placeholder-slate-500'
                        : 'bg-slate-50 border-slate-300 text-slate-900 placeholder-slate-400'
                    }`}
                  />
                  <svg class="w-3.5 h-3.5 text-slate-400 absolute left-2 top-1.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"/></svg>
                  {#if store.zoneSearchQuery}
                    <button
                      type="button"
                      onclick={() => store.zoneSearchQuery = ''}
                      class="absolute right-1.5 top-1.5 text-slate-400 hover:text-white cursor-pointer"
                      title="Limpiar búsqueda"
                    >
                      <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"/></svg>
                    </button>
                  {/if}
                </div>
              </div>
            </div>

            {#if store.zonesStatsLoading && !store.zonesStats}
              <div class={`p-12 rounded-lg border text-center ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
                <span class="inline-block w-6 h-6 border-2 border-[#0080FF] border-t-transparent rounded-full animate-spin mb-2"></span>
                <p class={`text-xs ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Calculando rankings geográficos por base, colonia y categoría...</p>
              </div>
            {:else if !store.zonesStats || store.zonesStats.bases.length === 0}
              <div class={`p-12 rounded-lg border text-center space-y-2 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
                <svg class="w-9 h-9 mx-auto text-slate-400 opacity-70" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5" d="M17.657 16.657L13.414 20.9a1.998 1.998 0 01-2.827 0l-4.244-4.243a8 8 0 1111.314 0z"/><path stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5" d="M15 11a3 3 0 11-6 0 3 3 0 016 0z"/></svg>
                <p class={`text-sm font-semibold ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>
                  No hay órdenes para este filtro geográfico o rango de fechas
                </p>
                <p class={`text-xs ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                  Prueba cambiando el universo a "Todas" o ampliando el rango de fechas / bases seleccionadas.
                </p>
              </div>
            {:else}
              <!-- RESUMEN COMPARATIVO DE BASES (TARJETAS CLICKEABLES) -->
              <div class="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-4">
                {#each store.zonesStats.bases as baseSummary}
                  {@const baseInstPct = baseSummary.total > 0 ? Math.round((baseSummary.total_instalaciones / baseSummary.total) * 100) : 0}
                  {@const baseRepPct = baseSummary.total > 0 ? Math.round((baseSummary.total_reparaciones / baseSummary.total) * 100) : 0}
                  {@const baseRetPct = baseSummary.total > 0 ? Math.round((baseSummary.total_retiros / baseSummary.total) * 100) : 0}
                  {@const baseOtrPct = Math.max(0, 100 - baseInstPct - baseRepPct - baseRetPct)}
                  {@const isFocused = store.selectedZoneBaseFilter === baseSummary.base_name}
                  <button
                    type="button"
                    onclick={() => store.selectedZoneBaseFilter = isFocused ? 'ALL' : baseSummary.base_name}
                    class={`text-left p-4 rounded-lg border transition-colors cursor-pointer group ${
                      isFocused
                        ? 'border-[#0080FF] bg-[#0080FF]/8 ring-1 ring-[#0080FF]/35'
                        : appSession.isDarkMode
                          ? 'bg-[#0d1424] border-slate-800 hover:border-slate-600'
                          : 'bg-white border-slate-200 hover:border-slate-400'
                    }`}
                  >
                    <div class="flex items-start justify-between gap-2 mb-3">
                      <div>
                        <div class="flex flex-wrap items-center gap-2">
                          <span class={`text-xs font-semibold ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                            {baseSummary.base_name}
                          </span>
                          <span class={`px-1.5 py-0.5 rounded text-[10px] font-mono border ${
                            appSession.isDarkMode ? 'bg-slate-800 text-slate-300 border-slate-700' : 'bg-slate-100 text-slate-700 border-slate-300'
                          }`}>
                            {baseSummary.base_code}
                          </span>
                        </div>
                        <p class={`text-[11px] mt-0.5 tabular-nums ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                          {baseSummary.distinct_zones_count} {store.dashboardZoneMode === 'sector' ? 'sectores' : 'colonias / barrios'} con actividad
                        </p>
                      </div>
                      <div class="text-right">
                        <div class="text-xl font-bold font-mono tabular-nums text-[#0080FF] leading-none">
                          {baseSummary.total}
                        </div>
                        <span class={`text-[10px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>OTs totales</span>
                      </div>
                    </div>

                    <!-- Barra apilada por categoría operativa -->
                    <div class={`w-full h-1.5 rounded-sm overflow-hidden flex mb-3 ${appSession.isDarkMode ? 'bg-slate-800' : 'bg-slate-200'}`}>
                      {#if baseInstPct > 0}
                        <div class="h-full bg-sky-500" style="width: {baseInstPct}%" title="Instalaciones: {baseSummary.total_instalaciones}"></div>
                      {/if}
                      {#if baseRepPct > 0}
                        <div class="h-full bg-amber-500" style="width: {baseRepPct}%" title="Reparaciones: {baseSummary.total_reparaciones}"></div>
                      {/if}
                      {#if baseRetPct > 0}
                        <div class="h-full bg-rose-500" style="width: {baseRetPct}%" title="Retiros: {baseSummary.total_retiros}"></div>
                      {/if}
                      {#if baseOtrPct > 0}
                        <div class="h-full bg-slate-500" style="width: {baseOtrPct}%" title="Otros (Adic./Gar./Trasl.): {baseSummary.total_otros}"></div>
                      {/if}
                    </div>

                    <div class="grid grid-cols-2 sm:grid-cols-4 gap-1.5 text-[11px]">
                      <div class={`px-2 py-1 rounded-md border text-center ${appSession.isDarkMode ? 'bg-sky-500/10 border-sky-500/20' : 'bg-sky-50 border-sky-200'}`}>
                        <div class={`font-semibold font-mono tabular-nums ${appSession.isDarkMode ? 'text-sky-400' : 'text-sky-700'}`}>{baseSummary.total_instalaciones}</div>
                        <div class={`text-[9px] truncate ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>Instal.</div>
                      </div>
                      <div class={`px-2 py-1 rounded-md border text-center ${appSession.isDarkMode ? 'bg-amber-500/10 border-amber-500/20' : 'bg-amber-50 border-amber-200'}`}>
                        <div class={`font-semibold font-mono tabular-nums ${appSession.isDarkMode ? 'text-amber-400' : 'text-amber-700'}`}>{baseSummary.total_reparaciones}</div>
                        <div class={`text-[9px] truncate ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>Repar.</div>
                      </div>
                      <div class={`px-2 py-1 rounded-md border text-center ${appSession.isDarkMode ? 'bg-rose-500/10 border-rose-500/20' : 'bg-rose-50 border-rose-200'}`}>
                        <div class={`font-semibold font-mono tabular-nums ${appSession.isDarkMode ? 'text-rose-400' : 'text-rose-700'}`}>{baseSummary.total_retiros}</div>
                        <div class={`text-[9px] truncate ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>Retiros</div>
                      </div>
                      <div class={`px-2 py-1 rounded-md border text-center ${appSession.isDarkMode ? 'bg-slate-800/70 border-slate-700/80' : 'bg-slate-100 border-slate-300'}`}>
                        <div class={`font-semibold font-mono tabular-nums ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-700'}`}>{baseSummary.total_otros}</div>
                        <div class={`text-[9px] truncate ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>Otros</div>
                      </div>
                    </div>
                  </button>
                {/each}
              </div>

              <!-- DESGLOSE DETALLADO POR CADA BASE -->
              <div class="space-y-5">
                {#each store.filteredZoneBases as baseData}
                  {@const maxInst = baseData.top_installations.length > 0 ? baseData.top_installations[0].instalaciones : 1}
                  {@const maxRep = baseData.top_repairs.length > 0 ? baseData.top_repairs[0].reparaciones : 1}
                  {@const zQ = store.zoneSearchQuery.trim().toLowerCase()}
                  {@const matchingZones = zQ
                    ? baseData.top_all_zones.filter(z =>
                        z.zone_name.toLowerCase().includes(zQ) ||
                        (z.linked_sector_name && z.linked_sector_name.toLowerCase().includes(zQ))
                      )
                    : baseData.top_all_zones}

                  <div class={`rounded-lg border overflow-hidden ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
                    <!-- Cabecera de Base -->
                    <div class={`px-5 py-3.5 border-b flex flex-wrap items-center justify-between gap-3 ${appSession.isDarkMode ? 'bg-[#080d1a] border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                      <div class="flex items-center gap-3">
                        <div class="w-8 h-8 rounded-md bg-[#0080FF]/15 border border-[#0080FF]/35 text-[#0080FF] flex items-center justify-center flex-shrink-0">
                          <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 21V5a2 2 0 00-2-2H7a2 2 0 00-2 2v16m14 0h2m-2 0h-5m-9 0H3m2 0h5M9 7h1m-1 4h1m4-4h1m-1 4h1m-5 10v-5a1 1 0 011-1h2a1 1 0 011 1v5m-4 0h4"/></svg>
                        </div>
                        <div>
                          <div class="flex flex-wrap items-center gap-2">
                            <h4 class={`text-sm font-semibold ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                              Base Operativa: {baseData.base_name}
                            </h4>
                            <span class="px-2 py-0.5 rounded text-[10px] font-mono tabular-nums bg-[#0080FF]/12 text-[#0080FF] border border-[#0080FF]/30">
                              {baseData.distinct_zones_count} {store.dashboardZoneMode === 'sector' ? 'sectores' : 'colonias'}
                            </span>
                          </div>
                          <p class={`text-[11px] tabular-nums ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                            Instalaciones: <strong class={`font-mono ${appSession.isDarkMode ? 'text-sky-400' : 'text-sky-700'}`}>{baseData.total_instalaciones}</strong> ·
                            Reparaciones: <strong class={`font-mono ${appSession.isDarkMode ? 'text-amber-400' : 'text-amber-700'}`}>{baseData.total_reparaciones}</strong> ·
                            Retiros: <strong class={`font-mono ${appSession.isDarkMode ? 'text-rose-400' : 'text-rose-700'}`}>{baseData.total_retiros}</strong> ·
                            Otros: <strong class={`font-mono ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>{baseData.total_otros}</strong>
                          </p>
                        </div>
                      </div>

                      <div class="flex flex-wrap items-center gap-1.5 text-[11px] font-mono tabular-nums">
                        {#if baseData.pendientes > 0}
                          <span class={`px-2 py-0.5 rounded border ${appSession.isDarkMode ? 'bg-amber-500/15 text-amber-300 border-amber-500/30' : 'bg-amber-50 text-amber-700 border-amber-300'}`}>
                            {baseData.pendientes} pend.
                          </span>
                        {/if}
                        {#if baseData.programadas > 0}
                          <span class={`px-2 py-0.5 rounded border ${appSession.isDarkMode ? 'bg-sky-500/15 text-sky-300 border-sky-500/30' : 'bg-sky-50 text-sky-700 border-sky-300'}`}>
                            {baseData.programadas} en ruta
                          </span>
                        {/if}
                        {#if baseData.finalizadas > 0}
                          <span class={`px-2 py-0.5 rounded border ${appSession.isDarkMode ? 'bg-emerald-500/15 text-emerald-300 border-emerald-500/30' : 'bg-emerald-50 text-emerald-700 border-emerald-300'}`}>
                            {baseData.finalizadas} ejec.
                          </span>
                        {/if}
                        {#if baseData.anuladas > 0}
                          <span class={`px-2 py-0.5 rounded border ${appSession.isDarkMode ? 'bg-rose-500/15 text-rose-300 border-rose-500/30' : 'bg-rose-50 text-rose-700 border-rose-300'}`}>
                            {baseData.anuladas} anul.
                          </span>
                        {/if}
                      </div>
                    </div>

                    <!-- Grid 2 Columnas: Top Instalaciones + Top Reparaciones -->
                    <div class="p-4 sm:p-5 grid grid-cols-1 lg:grid-cols-2 gap-4">
                      <!-- TOP INSTALACIONES POR ZONA -->
                      <div class={`p-4 rounded-md border ${appSession.isDarkMode ? 'bg-[#080d1a] border-slate-800' : 'bg-slate-50/70 border-slate-200'}`}>
                        <div class={`flex items-center justify-between gap-2 pb-2.5 mb-3 border-b ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
                          <div class="flex flex-wrap items-center gap-2">
                            <span class="w-2 h-2 rounded-sm bg-sky-500"></span>
                            <h5 class={`text-xs font-semibold ${appSession.isDarkMode ? 'text-sky-300' : 'text-sky-800'}`}>
                              Top {catalogsStore.dashboardTopLimit} zonas — Instalaciones
                            </h5>
                          </div>
                          <span class={`text-[11px] font-mono font-semibold tabular-nums ${appSession.isDarkMode ? 'text-sky-400' : 'text-sky-700'}`}>
                            {baseData.total_instalaciones} OTs
                          </span>
                        </div>

                        {#if baseData.top_installations.length === 0}
                          <div class={`py-8 text-center text-xs ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                            Sin instalaciones registradas en este filtro para {baseData.base_name}.
                          </div>
                        {:else}
                          <div class="space-y-2">
                            {#each baseData.top_installations as z, idx}
                              {@const pct = Math.max(6, Math.round((z.instalaciones / Math.max(1, maxInst)) * 100))}
                              <button
                                type="button"
                                onclick={() => store.openDrilldownForZone(z.zone_name, baseData.base_name, 'INSTALACION')}
                                class={`w-full text-left p-2.5 rounded-md border transition-colors cursor-pointer group ${
                                  appSession.isDarkMode
                                    ? 'bg-[#0d1424] border-slate-800 hover:border-sky-500/60 hover:bg-sky-500/5'
                                    : 'bg-white border-slate-200 hover:border-sky-400 hover:bg-sky-50/60'
                                }`}
                                title="Clic para ver las {z.instalaciones} instalaciones en {z.zone_name}"
                              >
                                <div class="flex items-center justify-between gap-2 mb-1.5">
                                  <div class="flex items-center gap-2 min-w-0">
                                    <span class={`w-5 h-5 rounded font-mono tabular-nums text-[10px] font-semibold flex items-center justify-center flex-shrink-0 ${
                                      appSession.isDarkMode ? 'bg-sky-500/20 text-sky-300' : 'bg-sky-100 text-sky-700'
                                    }`}>
                                      {idx + 1}
                                    </span>
                                    <span class={`text-xs font-semibold truncate transition-colors ${appSession.isDarkMode ? 'text-slate-100 group-hover:text-sky-400' : 'text-slate-800 group-hover:text-sky-700'}`}>
                                      {z.zone_name}
                                    </span>
                                    {#if z.linked_sector_name}
                                      <span class={`px-1.5 py-0.2 rounded text-[9px] font-mono border flex-shrink-0 ${
                                        appSession.isDarkMode ? 'bg-emerald-500/15 text-emerald-300 border-emerald-500/30' : 'bg-emerald-50 text-emerald-700 border-emerald-200'
                                      }`}>
                                        {z.linked_sector_name}
                                      </span>
                                    {/if}
                                  </div>
                                  <div class="flex items-center gap-1.5 flex-shrink-0">
                                    <span class={`px-2 py-0.5 rounded border font-semibold font-mono tabular-nums text-xs transition-colors ${
                                      appSession.isDarkMode
                                        ? 'bg-sky-500/15 text-sky-300 border-sky-500/30 group-hover:bg-sky-500 group-hover:text-white'
                                        : 'bg-sky-50 text-sky-700 border-sky-200 group-hover:bg-sky-600 group-hover:text-white'
                                    }`}>
                                      {z.instalaciones} inst.
                                    </span>
                                    <svg class="w-3.5 h-3.5 text-slate-400 group-hover:text-sky-500 transition-colors" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 5l7 7-7 7"/></svg>
                                  </div>
                                </div>
                                <div class={`w-full h-1.5 rounded-sm overflow-hidden mb-1.5 ${appSession.isDarkMode ? 'bg-slate-800' : 'bg-slate-200'}`}>
                                  <div class="h-full rounded-sm bg-[#0080FF] transition-all" style="width: {pct}%"></div>
                                </div>
                                <div class={`flex items-center justify-between text-[10px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                                  <span>Total zona: <strong class={`font-mono tabular-nums ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>{z.total} OTs</strong></span>
                                  <div class="flex items-center gap-2 font-mono tabular-nums">
                                    {#if z.pendientes + z.programadas > 0}
                                      <span class={appSession.isDarkMode ? 'text-amber-400' : 'text-amber-700'}>{z.pendientes + z.programadas} abiertas</span>
                                    {/if}
                                    {#if z.finalizadas > 0}
                                      <span class={appSession.isDarkMode ? 'text-emerald-400' : 'text-emerald-700'}>{z.finalizadas} ejec.</span>
                                    {/if}
                                  </div>
                                </div>
                              </button>
                            {/each}
                          </div>
                        {/if}
                      </div>

                      <!-- TOP REPARACIONES POR ZONA -->
                      <div class={`p-4 rounded-md border ${appSession.isDarkMode ? 'bg-[#080d1a] border-slate-800' : 'bg-slate-50/70 border-slate-200'}`}>
                        <div class={`flex items-center justify-between gap-2 pb-2.5 mb-3 border-b ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
                          <div class="flex flex-wrap items-center gap-2">
                            <span class="w-2 h-2 rounded-sm bg-amber-500"></span>
                            <h5 class={`text-xs font-semibold ${appSession.isDarkMode ? 'text-amber-300' : 'text-amber-800'}`}>
                              Top {catalogsStore.dashboardTopLimit} zonas — Reparaciones
                            </h5>
                          </div>
                          <span class={`text-[11px] font-mono font-semibold tabular-nums ${appSession.isDarkMode ? 'text-amber-400' : 'text-amber-700'}`}>
                            {baseData.total_reparaciones} OTs
                          </span>
                        </div>

                        {#if baseData.top_repairs.length === 0}
                          <div class={`py-8 text-center text-xs ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                            Sin reparaciones registradas en este filtro para {baseData.base_name}.
                          </div>
                        {:else}
                          <div class="space-y-2">
                            {#each baseData.top_repairs as z, idx}
                              {@const pct = Math.max(6, Math.round((z.reparaciones / Math.max(1, maxRep)) * 100))}
                              <button
                                type="button"
                                onclick={() => store.openDrilldownForZone(z.zone_name, baseData.base_name, 'REPARACION')}
                                class={`w-full text-left p-2.5 rounded-md border transition-colors cursor-pointer group ${
                                  appSession.isDarkMode
                                    ? 'bg-[#0d1424] border-slate-800 hover:border-amber-500/60 hover:bg-amber-500/5'
                                    : 'bg-white border-slate-200 hover:border-amber-400 hover:bg-amber-50/60'
                                }`}
                                title="Clic para ver las {z.reparaciones} reparaciones en {z.zone_name}"
                              >
                                <div class="flex items-center justify-between gap-2 mb-1.5">
                                  <div class="flex items-center gap-2 min-w-0">
                                    <span class={`w-5 h-5 rounded font-mono tabular-nums text-[10px] font-semibold flex items-center justify-center flex-shrink-0 ${
                                      appSession.isDarkMode ? 'bg-amber-500/20 text-amber-300' : 'bg-amber-100 text-amber-700'
                                    }`}>
                                      {idx + 1}
                                    </span>
                                    <span class={`text-xs font-semibold truncate transition-colors ${appSession.isDarkMode ? 'text-slate-100 group-hover:text-amber-400' : 'text-slate-800 group-hover:text-amber-700'}`}>
                                      {z.zone_name}
                                    </span>
                                    {#if z.linked_sector_name}
                                      <span class={`px-1.5 py-0.2 rounded text-[9px] font-mono border flex-shrink-0 ${
                                        appSession.isDarkMode ? 'bg-emerald-500/15 text-emerald-300 border-emerald-500/30' : 'bg-emerald-50 text-emerald-700 border-emerald-200'
                                      }`}>
                                        {z.linked_sector_name}
                                      </span>
                                    {/if}
                                  </div>
                                  <div class="flex items-center gap-1.5 flex-shrink-0">
                                    <span class={`px-2 py-0.5 rounded border font-semibold font-mono tabular-nums text-xs transition-colors ${
                                      appSession.isDarkMode
                                        ? 'bg-amber-500/15 text-amber-300 border-amber-500/30 group-hover:bg-amber-500 group-hover:text-white'
                                        : 'bg-amber-50 text-amber-700 border-amber-200 group-hover:bg-amber-600 group-hover:text-white'
                                    }`}>
                                      {z.reparaciones} rep.
                                    </span>
                                    <svg class="w-3.5 h-3.5 text-slate-400 group-hover:text-amber-500 transition-colors" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 5l7 7-7 7"/></svg>
                                  </div>
                                </div>
                                <div class={`w-full h-1.5 rounded-sm overflow-hidden mb-1.5 ${appSession.isDarkMode ? 'bg-slate-800' : 'bg-slate-200'}`}>
                                  <div class="h-full rounded-sm bg-amber-500 transition-all" style="width: {pct}%"></div>
                                </div>
                                <div class={`flex items-center justify-between text-[10px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                                  <span>Total zona: <strong class={`font-mono tabular-nums ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>{z.total} OTs</strong></span>
                                  <div class="flex items-center gap-2 font-mono tabular-nums">
                                    {#if z.pendientes + z.programadas > 0}
                                      <span class={appSession.isDarkMode ? 'text-amber-400' : 'text-amber-700'}>{z.pendientes + z.programadas} abiertas</span>
                                    {/if}
                                    {#if z.finalizadas > 0}
                                      <span class={appSession.isDarkMode ? 'text-emerald-400' : 'text-emerald-700'}>{z.finalizadas} ejec.</span>
                                    {/if}
                                  </div>
                                </div>
                              </button>
                            {/each}
                          </div>
                        {/if}
                      </div>
                    </div>

                    <!-- EXPLORADOR COMPLETO DE TODAS LAS ZONAS EN ESTA BASE -->
                    <div class="px-4 sm:px-5 pb-5">
                      <div class={`rounded-md border overflow-hidden ${appSession.isDarkMode ? 'border-slate-800 bg-[#060a14]' : 'border-slate-200 bg-slate-50/50'}`}>
                        <div class={`px-4 py-2.5 border-b flex flex-wrap items-center justify-between gap-2 ${appSession.isDarkMode ? 'border-slate-800 bg-[#080d1a]' : 'border-slate-200 bg-slate-100'}`}>
                          <span class={`text-xs font-semibold ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>
                            Explorador completo de zonas en {baseData.base_name}
                          </span>
                          <span class={`text-[11px] font-mono tabular-nums ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                            Mostrando {matchingZones.length} de {baseData.top_all_zones.length} {store.dashboardZoneMode === 'sector' ? 'sectores' : 'colonias'} (clic en zona o número para ver OTs)
                          </span>
                        </div>

                        {#if matchingZones.length === 0}
                          <div class={`py-8 text-center text-xs ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                            Ninguna zona coincide con "{store.zoneSearchQuery}".
                          </div>
                        {:else}
                          <div class="max-h-[400px] overflow-y-auto overflow-x-auto">
                            <table class="w-full text-left text-xs border-collapse">
                              <thead class="sticky top-0 z-10">
                                <tr class={`border-b font-semibold text-[11px] ${appSession.isDarkMode ? 'bg-[#080d1a] text-slate-400 border-slate-800' : 'bg-slate-100 text-slate-600 border-slate-200'}`}>
                                  <th class="py-2.5 px-3">#</th>
                                  <th class="py-2.5 px-3">{store.dashboardZoneMode === 'sector' ? 'Sector operativo' : 'Colonia / Barrio'}</th>
                                  <th class="py-2.5 px-3 text-center">Total OTs</th>
                                  <th class={`py-2.5 px-3 text-center ${appSession.isDarkMode ? 'text-sky-400' : 'text-sky-700'}`}>Instalaciones</th>
                                  <th class={`py-2.5 px-3 text-center ${appSession.isDarkMode ? 'text-amber-400' : 'text-amber-700'}`}>Reparaciones</th>
                                  <th class={`py-2.5 px-3 text-center ${appSession.isDarkMode ? 'text-rose-400' : 'text-rose-700'}`}>Retiros</th>
                                  <th class={`py-2.5 px-3 text-center ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>Otros (Ad/Gar/Tr)</th>
                                  <th class="py-2.5 px-3 text-right">Pend. / Ejec.</th>
                                </tr>
                              </thead>
                              <tbody class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800/60' : 'divide-slate-200'}`}>
                                {#each matchingZones as z, zIdx}
                                  {@const otrosZona = z.adiciones + z.garantias + z.traslados + z.otras}
                                  {@const abiertasZona = z.pendientes + z.programadas}
                                  <tr class={`transition-colors ${appSession.isDarkMode ? 'hover:bg-slate-800/35' : 'hover:bg-slate-100/70'}`}>
                                    <td class="py-2 px-3 font-mono tabular-nums text-[11px] text-slate-500">{zIdx + 1}</td>
                                    <td class="py-2 px-3">
                                      <button
                                        type="button"
                                        onclick={() => store.openDrilldownForZone(z.zone_name, baseData.base_name)}
                                        class={`font-semibold text-left hover:text-[#0080FF] hover:underline cursor-pointer transition-colors ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}
                                        title="Ver todas las {z.total} OTs de {z.zone_name}"
                                      >
                                        {z.zone_name}
                                      </button>
                                      {#if z.linked_sector_name}
                                        <span class={`inline-block ml-1.5 px-1.5 py-0.2 rounded text-[9px] font-mono border ${
                                          appSession.isDarkMode ? 'bg-emerald-500/15 text-emerald-300 border-emerald-500/30' : 'bg-emerald-50 text-emerald-700 border-emerald-200'
                                        }`}>
                                          {z.linked_sector_name}
                                        </span>
                                      {/if}
                                    </td>
                                    <td class="py-2 px-3 text-center font-mono tabular-nums">
                                      <button
                                        type="button"
                                        onclick={() => store.openDrilldownForZone(z.zone_name, baseData.base_name)}
                                        class="px-2 py-0.5 rounded bg-[#0080FF]/12 text-[#0080FF] hover:bg-[#0080FF] hover:text-white font-semibold transition-colors cursor-pointer"
                                      >
                                        {z.total}
                                      </button>
                                    </td>
                                    <td class="py-2 px-3 text-center font-mono tabular-nums">
                                      {#if z.instalaciones > 0}
                                        <button
                                          type="button"
                                          onclick={() => store.openDrilldownForZone(z.zone_name, baseData.base_name, 'INSTALACION')}
                                          class={`px-2 py-0.5 rounded border font-semibold transition-colors cursor-pointer ${
                                            appSession.isDarkMode
                                              ? 'bg-sky-500/15 text-sky-300 border-sky-500/30 hover:bg-sky-500 hover:text-white'
                                              : 'bg-sky-50 text-sky-700 border-sky-200 hover:bg-sky-600 hover:text-white'
                                          }`}
                                        >
                                          {z.instalaciones}
                                        </button>
                                      {:else}
                                        <span class={appSession.isDarkMode ? 'text-slate-600' : 'text-slate-400'}>0</span>
                                      {/if}
                                    </td>
                                    <td class="py-2 px-3 text-center font-mono tabular-nums">
                                      {#if z.reparaciones > 0}
                                        <button
                                          type="button"
                                          onclick={() => store.openDrilldownForZone(z.zone_name, baseData.base_name, 'REPARACION')}
                                          class={`px-2 py-0.5 rounded border font-semibold transition-colors cursor-pointer ${
                                            appSession.isDarkMode
                                              ? 'bg-amber-500/15 text-amber-300 border-amber-500/30 hover:bg-amber-500 hover:text-white'
                                              : 'bg-amber-50 text-amber-700 border-amber-200 hover:bg-amber-600 hover:text-white'
                                          }`}
                                        >
                                          {z.reparaciones}
                                        </button>
                                      {:else}
                                        <span class={appSession.isDarkMode ? 'text-slate-600' : 'text-slate-400'}>0</span>
                                      {/if}
                                    </td>
                                    <td class="py-2 px-3 text-center font-mono tabular-nums">
                                      {#if z.retiros > 0}
                                        <button
                                          type="button"
                                          onclick={() => store.openDrilldownForZone(z.zone_name, baseData.base_name, 'DESCONEXION_POR_RETIRO')}
                                          class={`px-2 py-0.5 rounded border font-semibold transition-colors cursor-pointer ${
                                            appSession.isDarkMode
                                              ? 'bg-rose-500/15 text-rose-300 border-rose-500/30 hover:bg-rose-500 hover:text-white'
                                              : 'bg-rose-50 text-rose-700 border-rose-200 hover:bg-rose-600 hover:text-white'
                                          }`}
                                        >
                                          {z.retiros}
                                        </button>
                                      {:else}
                                        <span class={appSession.isDarkMode ? 'text-slate-600' : 'text-slate-400'}>0</span>
                                      {/if}
                                    </td>
                                    <td class="py-2 px-3 text-center font-mono tabular-nums">
                                      {#if otrosZona > 0}
                                        <button
                                          type="button"
                                          onclick={() => store.openDrilldownForZone(z.zone_name, baseData.base_name, 'OTROS_OPERATIVOS')}
                                          class={`px-2 py-0.5 rounded border font-semibold hover:bg-[#0080FF] hover:text-white hover:border-[#0080FF] transition-colors cursor-pointer ${
                                            appSession.isDarkMode
                                              ? 'bg-slate-800 text-slate-200 border-slate-700'
                                              : 'bg-slate-100 text-slate-700 border-slate-300'
                                          }`}
                                          title="Adiciones: {z.adiciones}, Garantías: {z.garantias}, Traslados: {z.traslados}, Otras: {z.otras}"
                                        >
                                          {otrosZona}
                                        </button>
                                      {:else}
                                        <span class={appSession.isDarkMode ? 'text-slate-600' : 'text-slate-400'}>0</span>
                                      {/if}
                                    </td>
                                    <td class="py-2 px-3 text-right font-mono tabular-nums text-[11px]">
                                      <span class={abiertasZona > 0 ? (appSession.isDarkMode ? 'text-amber-400 font-semibold' : 'text-amber-700 font-semibold') : 'text-slate-500'}>
                                        {abiertasZona} ab.
                                      </span>
                                      <span class={`mx-1 ${appSession.isDarkMode ? 'text-slate-600' : 'text-slate-400'}`}>/</span>
                                      <span class={z.finalizadas > 0 ? (appSession.isDarkMode ? 'text-emerald-400 font-semibold' : 'text-emerald-700 font-semibold') : 'text-slate-500'}>
                                        {z.finalizadas} ej.
                                      </span>
                                    </td>
                                  </tr>
                                {/each}
                              </tbody>
                            </table>
                          </div>
                        {/if}
                      </div>
                    </div>
                  </div>
                {/each}
              </div>
            {/if}
          {:else if store.activeDashboardTab === 'technicians'}
            <!-- BARRA COMPACTA DE FILTROS DE PRODUCTIVIDAD DE TÉCNICOS -->
            <div class={`p-2.5 rounded-xl border flex flex-wrap items-center justify-between gap-2 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200 shadow-xs'}`}>
              <div class="flex flex-wrap items-center gap-1.5">
                <SmartFilterDropdown
                  label="Empresas"
                  allLabel="Todas"
                  items={catalogsStore.companyOptions}
                  bind:selected={store.techProdContractors}
                  bind:mode={store.techProdContractorMode}
                  isDarkMode={appSession.isDarkMode}
                  dropdownWidthClass="w-64"
                  placeholder="Buscar empresa o proveedor..."
                  title="Filtrar por empresa o proveedor (Incluir / Excluir)"
                  onchange={() => {
                    if (store.techProdTechnicians.size > 0) {
                      const validTechIds = new Set(store.techProdFilteredTechOptions.map(t => t.id));
                      const next = new Set(Array.from(store.techProdTechnicians).filter(id => validTechIds.has(id)));
                      if (next.size !== store.techProdTechnicians.size) {
                        store.techProdTechnicians = next;
                      }
                    }
                    store.loadDashboardTechniciansProductivity();
                  }}
                />

                <SmartFilterDropdown
                  label="Técnicos"
                  allLabel={`Todos (${store.techProdTechOptions.length})`}
                  items={store.techProdTechOptions}
                  bind:selected={store.techProdTechnicians}
                  bind:mode={store.techProdTechnicianMode}
                  isDarkMode={appSession.isDarkMode}
                  dropdownWidthClass="w-72"
                  placeholder="Buscar técnico por nombre o DNI..."
                  title="Filtrar por técnico JANTRAR (Incluir / Excluir)"
                  onchange={() => store.loadDashboardTechniciansProductivity()}
                />

                <SmartFilterDropdown
                  label="Trabajos"
                  items={catalogsStore.subcategoryFilterOptions}
                  bind:selected={store.techProdCategories}
                  bind:mode={store.techProdCategoryMode}
                  isDarkMode={appSession.isDarkMode}
                  dropdownWidthClass="w-64"
                  placeholder="Buscar tipo de trabajo..."
                  title="Filtrar por tipo de trabajo JANTRAR (Incluir / Excluir)"
                  onchange={() => store.loadDashboardTechniciansProductivity()}
                />

                <label
                  class={`flex items-center gap-1.5 px-3 py-1.5 rounded-full border text-xs font-medium cursor-pointer select-none transition-colors ${
                    store.techProdOnlyWithActivity
                      ? 'border-[#0080FF]/50 bg-[#0080FF]/12 text-[#0080FF] font-semibold'
                      : appSession.isDarkMode
                        ? 'border-white/[0.08] bg-white/[0.04] text-slate-300 hover:border-white/[0.18]'
                        : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300'
                  }`}
                >
                  <input
                    type="checkbox"
                    bind:checked={store.techProdOnlyWithActivity}
                    onchange={() => store.loadDashboardTechniciansProductivity()}
                    class="rounded border-slate-500 accent-[#0080FF]"
                  />
                  <span>Con actividad</span>
                </label>

                {#if store.techProdHighlightedDay !== null}
                  <button
                    type="button"
                    onclick={() => store.techProdHighlightedDay = null}
                    class="px-3 py-1.5 rounded-full text-xs font-semibold bg-[#0080FF]/12 text-[#0080FF] border border-[#0080FF]/40 hover:bg-[#0080FF]/20 transition-colors cursor-pointer tabular-nums"
                  >
                    Día {store.techProdHighlightedDay} ✕
                  </button>
                {/if}
                {#if store.techProdContractors.size > 0 || store.techProdTechnicians.size > 0 || store.techProdCategories.size > 0 || !store.techProdOnlyWithActivity}
                  <button
                    type="button"
                    onclick={() => {
                      store.techProdContractors = new Set();
                      store.techProdContractorMode = 'include';
                      store.techProdTechnicians = new Set();
                      store.techProdTechnicianMode = 'include';
                      store.techProdCategories = new Set();
                      store.techProdCategoryMode = 'include';
                      store.techProdOnlyWithActivity = true;
                      store.techProdHighlightedDay = null;
                      store.loadDashboardTechniciansProductivity();
                    }}
                    class={`px-3 py-1.5 rounded-full text-xs font-medium transition-colors flex items-center gap-1 cursor-pointer ${
                      appSession.isDarkMode
                        ? 'bg-rose-500/12 hover:bg-rose-500/20 text-rose-300'
                        : 'bg-rose-50 hover:bg-rose-100 text-rose-700'
                    }`}
                  >
                    <svg class="w-3.5 h-3.5 text-rose-400" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15"/>
                    </svg>
                    <span>Limpiar</span>
                  </button>
                {/if}
              </div>

              <div class="flex flex-wrap items-center gap-1.5">
                {#if store.techProdData}
                  <span
                    class="px-3 py-1 rounded-full text-[11px] font-mono font-semibold tabular-nums bg-[#0080FF]/10 text-[#0080FF] border border-[#0080FF]/25"
                    title="Ejecutadas mide Fecha Fin + estado Ejecutada. En Ruta conserva todas las OTs visitadas aunque reprogramaran."
                  >
                    {formatDate(store.techProdData.date_from)} — {formatDate(store.techProdData.date_to)}
                  </span>
                {/if}

                {#if store.dashboardPeriodMode === 'ALL' && store.availableMonths.length > 0}
                  <SingleFilterDropdown
                    label="Mes"
                    items={store.availableMonths.map((m) => ({
                      id: m.month_str,
                      label: store.formatMonthName(m.month_str),
                      sublabel: `${m.count} OTs`
                    }))}
                    bind:value={() => store.dashboardMonth || store.availableMonths[0]?.month_str || '', (val) => {
                      if (val !== (store.dashboardMonth || store.availableMonths[0]?.month_str || '')) {
                        store.dashboardMonth = val;
                        store.syncMonthToRange(store.dashboardMonth);
                        store.loadDashboardTechniciansProductivity();
                      }
                    }}
                    defaultId={store.availableMonths[0]?.month_str || ''}
                    isDarkMode={appSession.isDarkMode}
                    align="right"
                    dropdownWidthClass="w-56"
                    title="Seleccionar mes para la matriz diaria"
                  />
                {/if}

                <div class={`flex flex-wrap sm:inline-flex max-w-full gap-0.5 p-0.5 rounded-full border ${appSession.isDarkMode ? 'bg-white/[0.03] border-white/[0.08]' : 'bg-slate-100 border-slate-200'}`}>
                  <button
                    type="button"
                    onclick={() => store.techProdCellMode = 'meta'}
                    class={`h-6 px-2.5 rounded-full text-[11px] font-semibold transition-colors cursor-pointer ${
                      store.techProdCellMode === 'meta'
                        ? 'bg-[#0080FF] text-white'
                        : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                    }`}
                    title="Muestra Ejecutadas computables / Meta diaria de Bolsa (Ej: 15/7, 7/5)"
                  >
                    Ejec / Meta
                  </button>
                  <button
                    type="button"
                    onclick={() => store.techProdCellMode = 'ratio'}
                    class={`h-6 px-2.5 rounded-full text-[11px] font-semibold transition-colors cursor-pointer ${
                      store.techProdCellMode === 'ratio'
                        ? (appSession.isDarkMode ? 'bg-slate-700 text-white' : 'bg-slate-800 text-white')
                        : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                    }`}
                    title="Muestra Ejecutadas / En Ruta (Ej: 3/7)"
                  >
                    Ejec / Ruta
                  </button>
                  <button
                    type="button"
                    onclick={() => store.techProdCellMode = 'executed_only'}
                    class={`h-6 px-2.5 rounded-full text-[11px] font-semibold transition-colors cursor-pointer ${
                      store.techProdCellMode === 'executed_only'
                        ? 'bg-emerald-600 text-white'
                        : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                    }`}
                    title="Muestra solo el conteo de órdenes ejecutadas por día"
                  >
                    Solo Ejecutadas
                  </button>
                </div>
              </div>
            </div>

            {#if store.techProdLoading && !store.techProdData}
              <div class="flex flex-col items-center justify-center p-16 gap-3">
                <div class="w-7 h-7 border-2 border-[#0080FF]/30 border-t-[#0080FF] rounded-full animate-spin"></div>
                <span class={`text-xs font-medium ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Calculando productividad diaria y trazabilidad en ruta...</span>
              </div>
            {:else if store.techProdData}
              <!-- 4 TARJETAS KPI COMPACTAS DEL PERIODO -->
              <div class="grid grid-cols-2 lg:grid-cols-4 gap-2.5">
                <div class={`px-3 py-2.5 rounded-md border ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
                  <span class={`text-[11px] font-semibold ${appSession.isDarkMode ? 'text-emerald-400' : 'text-emerald-700'}`}>OTs ejecutadas</span>
                  <div class="flex items-baseline justify-between mt-1 gap-2">
                    <span class={`text-xl font-bold font-mono tabular-nums ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                      {store.techProdData.total_executed}
                    </span>
                    <span class={`text-[10px] truncate ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Con fecha fin</span>
                  </div>
                </div>

                <div class={`px-3 py-2.5 rounded-md border ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
                  <span class="text-[11px] font-semibold text-[#0080FF]">OTs atendidas en ruta</span>
                  <div class="flex items-baseline justify-between mt-1 gap-2">
                    <span class={`text-xl font-bold font-mono tabular-nums ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                      {store.techProdData.total_route}
                    </span>
                    <span class={`text-[10px] truncate ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Ejec. + visitas</span>
                  </div>
                </div>

                <div class={`px-3 py-2.5 rounded-md border ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
                  <span class={`text-[11px] font-semibold ${appSession.isDarkMode ? 'text-amber-400' : 'text-amber-700'}`}>No concretadas / Reprog.</span>
                  <div class="flex flex-wrap items-baseline justify-between mt-1 gap-x-2 gap-y-0.5">
                    <span class={`text-xl font-bold font-mono tabular-nums ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                      {store.techProdData.total_unassigned_route + store.techProdData.total_rescheduled}
                    </span>
                    <span class={`text-[10px] font-mono tabular-nums ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                      {store.techProdData.total_unassigned_route} desasig · {store.techProdData.total_rescheduled} repr
                    </span>
                  </div>
                </div>

                <div class={`px-3 py-2.5 rounded-md border ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
                  <span class="text-[11px] font-semibold text-[#0080FF]">Efectividad real en ruta</span>
                  <div class="flex flex-wrap items-baseline justify-between mt-1 gap-x-2 gap-y-0.5">
                    <span class={`text-xl font-bold font-mono tabular-nums ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                      {store.techProdData.global_effectiveness_pct.toFixed(1)}%
                    </span>
                    <span class={`text-[10px] tabular-nums ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                      {store.techProdData.active_technicians_count} téc. · {store.techProdData.total_counted_executed} comp.
                    </span>
                  </div>
                </div>
              </div>

              <!-- RESUMEN GLOBAL POR PROVEEDOR / CONTRATISTA (COMPUTABLES VS GARANTÍAS) -->
              {#if store.techProdData.contractor_totals && store.techProdData.contractor_totals.length > 0}
                <div class={`rounded-lg border overflow-hidden ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
                  <div class={`px-4 py-2 border-b flex flex-wrap items-center justify-between gap-2 ${appSession.isDarkMode ? 'bg-[#090e1a] border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                    <span class={`text-xs font-semibold ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                      Global por Proveedor / Contratista (OTs computables vs. Garantías exentas)
                    </span>
                    <span class="text-[11px] text-slate-400">
                      Garantías descartadas («No aplica») suman automáticamente al técnico y global del proveedor
                    </span>
                  </div>
                  <div class="overflow-x-auto">
                    <table class="w-full text-left text-xs border-collapse tabular-nums">
                      <thead class={`text-[10px] uppercase tracking-wider border-b ${appSession.isDarkMode ? 'text-slate-400 border-slate-800/80' : 'text-slate-500 border-slate-200'}`}>
                        <tr>
                          <th class="py-2 px-3">Proveedor</th>
                          <th class="py-2 px-3 text-center">Téc. activos</th>
                          <th class="py-2 px-3 text-center">Ejec. Computables</th>
                          <th class="py-2 px-3 text-center">Ruta Computable</th>
                          <th class="py-2 px-3 text-center">Garantías Exentas</th>
                          <th class="py-2 px-3 text-center">No Aplican (+OT)</th>
                          <th class="py-2 px-3 text-right">Efectividad</th>
                        </tr>
                      </thead>
                      <tbody class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800/60' : 'divide-slate-200'}`}>
                        {#each store.techProdData.contractor_totals as ct}
                          <tr class={appSession.isDarkMode ? 'hover:bg-slate-800/30' : 'hover:bg-slate-50'}>
                            <td class={`py-2 px-3 font-semibold ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>{ct.contractor_name}</td>
                            <td class="py-2 px-3 text-center font-mono text-slate-400">{ct.active_technicians_count}</td>
                            <td class="py-2 px-3 text-center font-mono font-bold text-emerald-400">
                              {ct.total_counted_executed}
                              {#if ct.total_executed !== ct.total_counted_executed}
                                <span class="text-[10px] text-slate-400 font-normal ml-1">({ct.total_executed} brutas)</span>
                              {/if}
                            </td>
                            <td class="py-2 px-3 text-center font-mono font-semibold text-[#0080FF]">{ct.total_counted_route}</td>
                            <td class="py-2 px-3 text-center font-mono">
                              <span class={ct.total_exempt_warranties > 0 ? 'text-amber-400 font-semibold' : 'text-slate-500'}>
                                {ct.total_exempt_warranties}
                              </span>
                            </td>
                            <td class="py-2 px-3 text-center font-mono">
                              <span class={ct.total_rejected_warranties > 0 ? 'text-emerald-400 font-semibold' : 'text-slate-500'}>
                                {ct.total_rejected_warranties > 0 ? `+${ct.total_rejected_warranties}` : '0'}
                              </span>
                            </td>
                            <td class="py-2 px-3 text-right font-mono font-semibold">{ct.effectiveness_pct.toFixed(1)}%</td>
                          </tr>
                        {/each}
                      </tbody>
                    </table>
                  </div>
                </div>
              {/if}

              <!-- GRÁFICA COMPARATIVA DIARIA (EJECUTADAS VS EN RUTA POR DÍA) -->
              <div class={`p-4 sm:p-5 rounded-lg border space-y-3 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
                <div class="flex flex-col sm:flex-row sm:items-center justify-between gap-2">
                  <div>
                    <h4 class={`text-xs sm:text-sm font-semibold tabular-nums ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                      Comportamiento diario de campo ({store.techProdData.daily_totals.length} días)
                    </h4>
                    <p class={`text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                      Haz clic en cualquier día para resaltarlo en la matriz de técnicos.
                    </p>
                  </div>
                  <div class="flex items-center gap-4 text-[11px] font-semibold tabular-nums">
                    <span class={`flex items-center gap-1.5 ${appSession.isDarkMode ? 'text-emerald-400' : 'text-emerald-700'}`}>
                      <span class="w-2.5 h-2.5 rounded-sm bg-emerald-500 inline-block"></span>
                      Ejecutadas ({store.techProdData.total_executed})
                    </span>
                    <span class={`flex items-center gap-1.5 ${appSession.isDarkMode ? 'text-amber-400' : 'text-amber-700'}`}>
                      <span class="w-2.5 h-2.5 rounded-sm bg-amber-500/40 border border-amber-500/70 inline-block"></span>
                      En ruta total ({store.techProdData.total_route})
                    </span>
                  </div>
                </div>

                <div class="overflow-x-auto pb-1">
                  <div class="flex items-end gap-1.5 min-w-[680px] h-36 pt-6 px-1">
                    {#each store.techProdData.daily_totals as d}
                      <button
                        type="button"
                        onclick={() => store.techProdHighlightedDay = store.techProdHighlightedDay === d.day ? null : d.day}
                        class={`flex-1 min-w-[18px] h-full flex flex-col items-center justify-end group cursor-pointer rounded px-0.5 py-1 transition-colors ${
                          store.techProdHighlightedDay === d.day
                            ? 'bg-[#0080FF]/12 ring-1 ring-[#0080FF]'
                            : appSession.isDarkMode ? 'hover:bg-slate-800/40' : 'hover:bg-slate-100'
                        }`}
                        title={`Día ${d.day} (${formatDate(d.date)}): ${d.executed_count} ejecutadas de ${d.route_total_count} en ruta (${d.unassigned_route_count} desasignadas en ruta, ${d.rescheduled_count} reprogramadas)`}
                      >
                        {#if d.route_total_count > 0 || d.executed_count > 0}
                          <span class={`text-[9px] font-mono font-semibold tabular-nums mb-0.5 leading-none ${
                            appSession.isDarkMode ? 'text-slate-400 group-hover:text-white' : 'text-slate-500 group-hover:text-slate-900'
                          }`}>
                            {d.executed_count}
                          </span>
                        {/if}
                        <div class={`w-full max-w-[18px] h-20 flex items-end justify-center relative rounded-t overflow-hidden ${appSession.isDarkMode ? 'bg-slate-800/50' : 'bg-slate-200/80'}`}>
                          {#if d.route_total_count > 0}
                            <div
                              class="w-full bg-amber-500/35 border-t border-amber-500/70 rounded-t-sm transition-all duration-300"
                              style={`height: ${Math.max(8, Math.round((d.route_total_count / store.techProdMaxDailyTotal) * 100))}%;`}
                            ></div>
                          {/if}
                          {#if d.executed_count > 0}
                            <div
                              class="w-full bg-emerald-500 group-hover:bg-emerald-400 rounded-t-sm transition-all duration-300 absolute bottom-0 left-0 right-0"
                              style={`height: ${Math.max(8, Math.round((d.executed_count / store.techProdMaxDailyTotal) * 100))}%;`}
                            ></div>
                          {/if}
                        </div>
                        <span class={`text-[10px] font-mono tabular-nums mt-1 ${
                          store.techProdHighlightedDay === d.day
                            ? 'text-[#0080FF] font-bold'
                            : appSession.isDarkMode ? 'text-slate-400 group-hover:text-slate-200' : 'text-slate-500 group-hover:text-slate-900'
                        }`}>
                          {String(d.day).padStart(2, '0')}
                        </span>
                      </button>
                    {/each}
                  </div>
                </div>
              </div>

              <!-- MATRIZ MENSUAL DE TÉCNICOS X DÍAS DEL MES -->
              <div class={`rounded-lg border overflow-hidden ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
                <div class={`px-5 py-3.5 border-b flex flex-col sm:flex-row sm:items-center justify-between gap-2 ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
                  <div>
                    <h4 class={`text-xs sm:text-sm font-semibold tabular-nums ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                      Matriz diaria de productividad ({store.techProdData.technicians.length} técnicos)
                    </h4>
                    <p class={`text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                      Haz clic en cualquier celda numérica para auditar las órdenes exactas de ese día o corregir registros marcados por error.
                    </p>
                  </div>
                  <div class="flex flex-wrap items-center gap-3 text-[10px] font-semibold">
                    {#if store.techProdCellMode === 'meta'}
                      <span class={`inline-flex items-center gap-1 ${appSession.isDarkMode ? 'text-emerald-400' : 'text-emerald-700'}`}>
                        <span class="w-2 h-2 rounded-full bg-emerald-500"></span> Meta de bolsa cumplida (≥ límite)
                      </span>
                      <span class={`inline-flex items-center gap-1 ${appSession.isDarkMode ? 'text-amber-300' : 'text-amber-700'}`}>
                        <span class="w-2 h-2 rounded-full bg-amber-500"></span> Bajo meta de bolsa
                      </span>
                      <span class={`inline-flex items-center gap-1 ${appSession.isDarkMode ? 'text-rose-300' : 'text-rose-700'}`}>
                        <span class="w-2 h-2 rounded-full bg-rose-500"></span> 0 Ejecutadas
                      </span>
                    {:else}
                      <span class={`inline-flex items-center gap-1 ${appSession.isDarkMode ? 'text-emerald-400' : 'text-emerald-700'}`}>
                        <span class="w-2 h-2 rounded-full bg-emerald-500"></span> 100% Concretado
                      </span>
                      <span class={`inline-flex items-center gap-1 ${appSession.isDarkMode ? 'text-amber-300' : 'text-amber-700'}`}>
                        <span class="w-2 h-2 rounded-full bg-amber-500"></span> Ruta c/ no concretadas
                      </span>
                      <span class={`inline-flex items-center gap-1 ${appSession.isDarkMode ? 'text-rose-300' : 'text-rose-700'}`}>
                        <span class="w-2 h-2 rounded-full bg-rose-500"></span> 0 Ejecutadas (solo ruta)
                      </span>
                    {/if}
                    <span class={`inline-flex items-center gap-1 ${appSession.isDarkMode ? 'text-amber-400' : 'text-amber-700'}`} title="Día con asignaciones por debajo del contrato">
                      <span class={`px-1 rounded border font-bold ${appSession.isDarkMode ? 'bg-amber-500/20 border-amber-500/40' : 'bg-amber-50 border-amber-300'}`}>!</span> {store.techProdCellMode === 'meta' ? 'Ruta < Meta (sin justificar)' : 'Bajo meta (sin justificar)'}
                    </span>
                    <span class={`inline-flex items-center gap-1 ${appSession.isDarkMode ? 'text-sky-300' : 'text-sky-700'}`} title="Baja demanda autorizada por supervisor MCT">
                      <span class={`px-1 rounded border font-bold ${appSession.isDarkMode ? 'bg-[#0080FF]/20 border-[#0080FF]/40 text-sky-300' : 'bg-sky-50 border-sky-300 text-sky-700'}`}>J</span> Baja carga justificada
                    </span>
                  </div>
                </div>

                {#if store.techProdData.technicians.length === 0}
                  <div class="p-12 text-center space-y-2">
                    <p class={`text-sm font-semibold ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>No se encontraron técnicos con los filtros seleccionados</p>
                    <p class="text-xs text-slate-500">
                      Prueba cambiando el mes en el filtro superior o desactiva "Con actividad" para ver todo el catálogo JANTRAR.
                    </p>
                  </div>
                {:else}
                  <div class="overflow-x-auto">
                    <table class="w-full border-collapse text-left">
                      <thead>
                        <tr class={`border-b text-[11px] font-semibold ${appSession.isDarkMode ? 'bg-[#090e1a] border-slate-800 text-slate-400' : 'bg-slate-50 border-slate-200 text-slate-600'}`}>
                          <th class={`sticky left-0 z-20 px-2.5 sm:px-4 py-2.5 min-w-[140px] sm:min-w-[215px] border-r ${appSession.isDarkMode ? 'bg-[#090e1a] border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                            Técnico JANTRAR
                          </th>
                          <th class={`px-2.5 py-2.5 text-center whitespace-nowrap ${appSession.isDarkMode ? 'text-emerald-400' : 'text-emerald-700'}`}>Ejec.</th>
                          <th class="px-2.5 py-2.5 text-center whitespace-nowrap text-[#0080FF]">Ruta</th>
                          <th class="px-2.5 py-2.5 text-center whitespace-nowrap">Efect.</th>
                          <th class="px-2.5 py-2.5 text-center whitespace-nowrap text-[#0080FF]" title="Cumplimiento frente a meta contractual ajustada">Meta %</th>
                          <th class={`px-2.5 py-2.5 text-center whitespace-nowrap border-r ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>Prom/Día</th>
                          {#each store.techProdData.daily_totals as d}
                            <th class={`px-1 py-2 text-center min-w-[44px] transition-colors tabular-nums ${
                              store.techProdHighlightedDay === d.day ? 'bg-[#0080FF]/15 text-[#0080FF]' : ''
                            }`}>
                              <button
                                type="button"
                                onclick={() => store.techProdHighlightedDay = store.techProdHighlightedDay === d.day ? null : d.day}
                                class={`w-full font-mono cursor-pointer transition-colors ${appSession.isDarkMode ? 'hover:text-white' : 'hover:text-slate-900'}`}
                                title={`Resaltar día ${formatDate(d.date)}`}
                              >
                                {String(d.day).padStart(2, '0')}
                              </button>
                            </th>
                          {/each}
                        </tr>
                      </thead>
                      <tbody class={`divide-y text-xs ${appSession.isDarkMode ? 'divide-slate-800/70' : 'divide-slate-200'}`}>
                        {#each store.techProdData.technicians as tech (tech.technician_id)}
                          <tr class={`transition-colors ${appSession.isDarkMode ? 'hover:bg-slate-800/25' : 'hover:bg-slate-50'}`}>
                            <td class={`sticky left-0 z-10 px-2.5 sm:px-4 py-2.5 border-r ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
                              <div class="flex flex-col min-w-0">
                                <div class="flex items-center gap-1.5 min-w-0">
                                  <span class={`font-semibold truncate max-w-[115px] sm:max-w-[195px] ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`} title={tech.full_name}>
                                    {tech.full_name}
                                  </span>
                                  {#if tech.is_active === false}
                                    <span class="text-[9px] px-1.5 py-0.2 rounded-full font-bold bg-rose-500/15 text-rose-400 border border-rose-500/30 flex-shrink-0">
                                      Inactivo
                                    </span>
                                  {/if}
                                </div>
                                <span class={`text-[10px] truncate max-w-[115px] sm:max-w-[195px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                                  {tech.code ? `${tech.code} · ` : ''}{tech.contractor_name} · {tech.base_name}
                                </span>
                              </div>
                            </td>

                            <td class="px-2 py-2 text-center">
                              <button
                                type="button"
                                onclick={() => store.openTechDayModal(tech)}
                                class={`px-2 py-0.5 rounded font-mono font-semibold tabular-nums transition-colors cursor-pointer ${
                                  appSession.isDarkMode
                                    ? 'bg-emerald-500/15 text-emerald-400 hover:bg-emerald-500/30'
                                    : 'bg-emerald-50 text-emerald-700 border border-emerald-200 hover:bg-emerald-100'
                                }`}
                                title={`Ejecutadas brutas: ${tech.total_executed} | Computables: ${tech.total_counted_executed} | Exentas garantía: ${tech.total_exempt_warranties}`}
                              >
                                {tech.total_counted_executed}
                              </button>
                              {#if tech.total_exempt_warranties > 0}
                                <div class="text-[9px] font-mono text-amber-400 mt-0.5" title="Garantías exentas de cupo">
                                  +{tech.total_exempt_warranties}G ex.
                                </div>
                              {/if}
                            </td>

                            <td class="px-2 py-2 text-center">
                              <button
                                type="button"
                                onclick={() => store.openTechDayModal(tech)}
                                class="px-2 py-0.5 rounded font-mono font-semibold tabular-nums bg-[#0080FF]/12 text-[#0080FF] hover:bg-[#0080FF]/25 transition-colors cursor-pointer"
                                title="Ver detalle en ruta del periodo"
                              >
                                {tech.total_route}
                              </button>
                            </td>

                            <td class={`px-2 py-2 text-center font-mono tabular-nums text-[11px] font-semibold ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>
                              {tech.effectiveness_pct.toFixed(0)}%
                            </td>

                            <td class="px-2 py-2 text-center font-mono tabular-nums text-[11px]">
                              {#if tech.quota_compliance_pct !== null && tech.quota_compliance_pct !== undefined}
                                <div class="flex flex-col items-center">
                                  <span class={`font-semibold ${
                                    tech.quota_compliance_pct >= 95
                                      ? appSession.isDarkMode ? 'text-emerald-400' : 'text-emerald-700'
                                      : tech.quota_compliance_pct >= 80
                                        ? appSession.isDarkMode ? 'text-sky-400' : 'text-sky-700'
                                        : appSession.isDarkMode ? 'text-amber-300' : 'text-amber-700'
                                  }`} title={`${tech.total_executed} ejecutadas vs ${tech.total_effective_target} meta operativa ajustada (contrato base: ${tech.total_contract_target})`}>
                                    {tech.quota_compliance_pct.toFixed(0)}%
                                  </span>
                                  {#if tech.under_quota_days_count > 0}
                                    <span class={`text-[9px] font-semibold ${appSession.isDarkMode ? 'text-amber-400' : 'text-amber-700'}`} title="Días por debajo de la meta sin justificar">
                                      {tech.under_quota_days_count} baj.
                                    </span>
                                  {/if}
                                </div>
                              {:else}
                                <span class="text-slate-500">—</span>
                              {/if}
                            </td>

                            <td class={`px-2 py-2 text-center font-mono tabular-nums text-[11px] border-r ${appSession.isDarkMode ? 'text-slate-400 border-slate-800' : 'text-slate-600 border-slate-200'}`}>
                              {tech.avg_executed_per_active_day.toFixed(1)}
                            </td>

                            {#each store.techProdData.daily_totals as d}
                              {@const cell = store.getTechCellForDate(tech, d.date)}
                              <td class={`px-1 py-1.5 text-center transition-colors ${
                                store.techProdHighlightedDay === d.day ? 'bg-[#0080FF]/10' : ''
                              }`}>
                                {#if !cell || (cell.route_total_count === 0 && cell.executed_count === 0)}
                                  <span class={`text-[11px] select-none ${appSession.isDarkMode ? 'text-slate-700' : 'text-slate-300'}`}>·</span>
                                {:else}
                                  {@const cellDisplay = classifyTechDayCellDisplay(cell, store.techProdCellMode)}
                                  <button
                                    type="button"
                                    onclick={() => store.openTechDayModal(tech, cell)}
                                    class={`px-1.5 py-0.5 rounded text-[11px] font-semibold font-mono tabular-nums transition-colors cursor-pointer relative inline-flex items-center justify-center gap-0.5 whitespace-nowrap ${store.getTechDayCellBtnClass(cell, store.techProdHighlightedDay === d.day)}`}
                                    title={`${tech.full_name} — ${formatDate(cell.date)}${cell.day_role_name ? ` [${cell.day_role_name}]` : ''}\nEjecutadas computables: ${cell.counted_executed_count ?? cell.executed_count} (Brutas: ${cell.executed_count})\nTotal en Ruta: ${cell.route_total_count}${cell.exempt_count ? ` (Computables cupo: ${cell.counted_route_count ?? cell.route_total_count}, Garantías exentas: +${cell.exempt_count})` : ''}${cell.contract_limit ? `\nMeta Bolsa: ${cell.contract_limit} (Efectiva: ${cell.effective_target})` : '\nMeta Bolsa: Sin límite configurado'}${cell.can_justify_shortage ? (cell.shortage_justified ? '\n✓ Baja carga justificada' : '\n! Ruta bajo meta sin justificar (clic para revisar)') : ''}`}
                                  >
                                    {cellDisplay.label}
                                    {#if store.techProdCellMode === 'executed_only' && cell.route_total_count > cell.executed_count}
                                      <span class="inline-block w-1.5 h-1.5 rounded-full bg-amber-400 ml-0.5 align-middle" title={`+${cell.route_total_count - cell.executed_count} en ruta sin ejecutar`}></span>
                                    {/if}
                                    {#if cell.exempt_count && cell.exempt_count > 0}
                                      <span class={`text-[9px] font-semibold ${appSession.isDarkMode ? 'text-amber-300' : 'text-amber-700'}`} title={`+${cell.exempt_count} Garantía(s) de proveedor (No consume cupo)`}>+{cell.exempt_count}G</span>
                                    {/if}
                                    {#if cell.shortage_justified}
                                      <span class={`text-[9px] font-bold ${appSession.isDarkMode ? 'text-sky-400' : 'text-sky-700'}`} title="Baja demanda justificada por supervisor">J</span>
                                    {:else if cell.can_justify_shortage}
                                      <span class={`text-[9px] font-bold ${appSession.isDarkMode ? 'text-amber-300' : 'text-amber-700'}`} title={`Bajo meta (${cell.counted_route_count ?? cell.route_total_count}/${cell.contract_limit})`}>!</span>
                                    {/if}
                                  </button>
                                {/if}
                              </td>
                            {/each}
                          </tr>
                        {/each}
                      </tbody>
                    </table>
                  </div>
                {/if}
              </div>
            {/if}
          {:else if store.activeDashboardTab === 'recurrence' && appSession.canViewDashRecurrence}
            <!-- PESTAÑA ESTADÍSTICA: REINCIDENCIA DE CLIENTES (> 1 OT) Y TIEMPO ENTRE OTs -->
            <div class={`px-3.5 py-2.5 rounded-lg border ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-wrap items-center gap-1.5">
                  <div class={`flex flex-wrap sm:inline-flex max-w-full gap-0.5 p-0.5 rounded-md border ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-100 border-slate-200'}`}>
                    <button
                      type="button"
                      data-recurrence-canceled="exclude"
                      onclick={() => { store.recurrenceIncludeCanceled = false; void store.loadDashboardCustomerRecurrence(); }}
                      class={`px-2.5 py-1 rounded text-[11px] font-semibold transition-colors cursor-pointer ${
                        !store.recurrenceIncludeCanceled
                          ? 'bg-[#0080FF] text-white'
                          : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                      }`}
                    >
                      Solo activas
                    </button>
                    <button
                      type="button"
                      data-recurrence-canceled="include"
                      onclick={() => { store.recurrenceIncludeCanceled = true; void store.loadDashboardCustomerRecurrence(); }}
                      class={`px-2.5 py-1 rounded text-[11px] font-semibold transition-colors cursor-pointer ${
                        store.recurrenceIncludeCanceled
                          ? 'bg-rose-600 text-white'
                          : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                      }`}
                    >
                      Incluir anuladas
                    </button>
                  </div>

                  <SmartFilterDropdown
                    label="OT Previa"
                    allLabel="Todas"
                    items={store.recurrenceCategoryFilterOptions}
                    bind:selected={store.recurrenceFromCategories}
                    bind:mode={store.recurrenceFromMode}
                    isDarkMode={appSession.isDarkMode}
                    dropdownWidthClass="w-64"
                    placeholder="Buscar categoría previa..."
                    title="Filtrar por categoría JANTRAR de la orden previa (Incluir / Excluir)"
                    onchange={() => store.loadDashboardCustomerRecurrence()}
                  />

                  <span class="text-xs text-slate-400 font-bold">&rarr;</span>

                  <SmartFilterDropdown
                    label="OT Posterior"
                    allLabel="Todas"
                    items={store.recurrenceCategoryFilterOptions}
                    bind:selected={store.recurrenceToCategories}
                    bind:mode={store.recurrenceToMode}
                    isDarkMode={appSession.isDarkMode}
                    dropdownWidthClass="w-64"
                    placeholder="Buscar categoría posterior..."
                    title="Filtrar por categoría JANTRAR de la orden posterior (Incluir / Excluir)"
                    onchange={() => store.loadDashboardCustomerRecurrence()}
                  />

                  <SingleFilterDropdown
                    label="Días entre OTs"
                    items={[
                      { id: '', label: 'Todos' },
                      { id: '0', label: 'Mismo día (0d)' },
                      { id: '1', label: '0–1 día' },
                      { id: '2', label: '0–2 días' },
                      { id: '3', label: 'Hasta 3 días' },
                      { id: '7', label: 'Hasta 7 días' },
                      { id: '15', label: 'Hasta 15 días' },
                      { id: '30', label: 'Hasta 30 días' },
                    ]}
                    bind:value={store.recurrenceMaxDays}
                    defaultId=""
                    isDarkMode={appSession.isDarkMode}
                    dropdownWidthClass="w-52"
                    title="Ventana máxima de días entre OT previa y OT posterior"
                    onchange={() => store.loadDashboardCustomerRecurrence()}
                  />
                </div>

                <div class="flex flex-wrap items-center gap-1.5">
                  <div
                    class={`inline-flex items-center gap-1.5 px-3 py-1 rounded-full border text-xs font-medium select-none ${
                      store.recurrenceEarlyAdditionOnly
                        ? 'border-[#0080FF]/50 bg-[#0080FF]/12 text-[#0080FF] font-semibold'
                        : appSession.isDarkMode
                          ? 'border-white/[0.08] bg-white/[0.04] text-slate-300'
                          : 'border-slate-200 bg-white text-slate-700'
                    }`}
                    title="Solo correlaciona Adición → Reparación si la reparación ocurre dentro de los días indicados"
                  >
                    <label class="inline-flex items-center gap-1.5 cursor-pointer">
                      <input
                        type="checkbox"
                        bind:checked={store.recurrenceEarlyAdditionOnly}
                        onchange={() => store.loadDashboardCustomerRecurrence()}
                        class="rounded accent-[#0080FF] cursor-pointer"
                      />
                      <span>Adición &rarr; Rep. &le;</span>
                    </label>
                    <div class="w-16 shrink-0">
                      <OrdexaSelect
                        ariaLabel="Días máximos post-adición"
                        options={[
                          { value: '1', label: '1d' },
                          { value: '2', label: '2d' },
                          { value: '3', label: '3d' },
                        ]}
                        value={String(store.recurrenceEarlyAdditionDays)}
                        disabled={!store.recurrenceEarlyAdditionOnly}
                        size="xs"
                        searchable={false}
                        minMenuWidth={90}
                        isDarkMode={appSession.isDarkMode}
                        triggerClass="h-5 min-h-[20px] px-1.5 py-0 text-[11px] font-mono font-bold border-0 bg-transparent"
                        onchange={(v) => {
                          store.recurrenceEarlyAdditionDays = Number(v);
                          void store.loadDashboardCustomerRecurrence();
                        }}
                      />
                    </div>
                  </div>

                  <form
                    onsubmit={(e) => { e.preventDefault(); void store.loadDashboardCustomerRecurrence(); }}
                    class="flex items-center gap-1.5 w-full sm:w-auto"
                  >
                    <div class="relative flex-1 sm:w-44 min-w-0">
                      <input
                        type="text"
                        bind:value={store.recurrenceSearch}
                        placeholder="Código o cliente..."
                        class={`h-8 sm:h-[30px] pl-8 pr-6 text-xs rounded-full border w-full focus:outline-none transition-colors ${
                          appSession.isDarkMode
                            ? 'bg-white/[0.03] border-white/[0.1] text-white placeholder-slate-400 focus:border-[#0080FF]/50'
                            : 'bg-slate-50 border-slate-200 text-slate-900 placeholder-slate-400 focus:border-[#0080FF]/60'
                        }`}
                      />
                      <svg class="w-3.5 h-3.5 text-slate-400 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                        <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"/>
                      </svg>
                      {#if store.recurrenceSearch}
                        <button
                          type="button"
                          onclick={() => {
                            store.recurrenceSearch = '';
                            void store.loadDashboardCustomerRecurrence();
                          }}
                          aria-label="Limpiar búsqueda"
                          class="absolute right-2.5 top-1/2 -translate-y-1/2 text-xs text-slate-400 hover:text-slate-200 cursor-pointer"
                        >
                          ✕
                        </button>
                      {/if}
                    </div>
                    <button
                      type="submit"
                      class={`h-8 sm:h-[30px] px-3 rounded-full text-xs font-medium cursor-pointer transition-colors ${
                        appSession.isDarkMode
                          ? 'bg-white/[0.08] hover:bg-white/[0.15] text-white'
                          : 'bg-slate-900 hover:bg-slate-800 text-white'
                      }`}
                    >
                      Filtrar
                    </button>
                  </form>

                  {#if store.recurrenceIncludeCanceled || store.recurrenceFromCategories.size > 0 || store.recurrenceToCategories.size > 0 || store.recurrenceMaxDays !== '' || store.recurrenceSearch.trim() !== '' || !store.recurrenceEarlyAdditionOnly}
                    <button
                      type="button"
                      onclick={store.resetRecurrenceFilters}
                      class={`px-3 py-1.5 rounded-full text-xs font-medium transition-colors flex items-center gap-1 cursor-pointer ${
                        appSession.isDarkMode
                          ? 'bg-rose-500/12 hover:bg-rose-500/20 text-rose-300'
                          : 'bg-rose-50 hover:bg-rose-100 text-rose-700'
                      }`}
                    >
                      <svg class="w-3.5 h-3.5 text-rose-400" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                        <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15"/>
                      </svg>
                      <span>Limpiar</span>
                    </button>
                  {/if}
                </div>
              </div>
            </div>

            {#if store.recurrenceLoading && !store.recurrenceData}
              <div class="flex flex-col items-center justify-center p-16 gap-3">
                <div class="w-7 h-7 border-2 border-blue-500/30 border-t-[#0080FF] rounded-full animate-spin"></div>
                <span class="text-xs text-slate-400 font-medium">Calculando reincidencia de clientes y días entre OTs...</span>
              </div>
            {:else if store.recurrenceData}
              <!-- RESUMEN ESTADÍSTICO CALMADO (3 BLOQUES SIMPLES) -->
              <div class={`rounded-lg border grid grid-cols-1 md:grid-cols-3 divide-y md:divide-y-0 md:divide-x tabular-nums ${
                appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800 divide-slate-800' : 'bg-white border-slate-200 divide-slate-200'
              }`}>
                <div class="px-4 py-3">
                  <div class="text-[11px] text-slate-400 font-medium">Clientes con más de 1 OT</div>
                  <div class="flex items-baseline justify-between gap-2 mt-0.5">
                    <span class={`text-2xl font-bold font-mono ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>{store.recurrenceData.total_multi_customers}</span>
                    <span class="text-[11px] text-slate-400">{store.recurrenceData.total_multi_orders} OTs en historial</span>
                  </div>
                </div>

                <div class="px-4 py-3">
                  <div class="text-[11px] text-slate-400 font-medium">Casos repetidos rápido (&le; 2 días)</div>
                  <div class="flex items-baseline justify-between gap-2 mt-0.5">
                    <span class={`text-2xl font-bold font-mono ${store.recurrenceData.early_transitions_count > 0 ? 'text-amber-400' : appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>
                      {store.recurrenceData.early_transitions_count}
                    </span>
                    <span class="text-[11px] text-slate-400">
                      {store.recurrenceData.early_addition_cases_count > 0 ? `${store.recurrenceData.early_addition_cases_count} tras Adición` : 'Entre fechas cercanas'}
                    </span>
                  </div>
                </div>

                <div class="px-4 py-3">
                  <div class="text-[11px] text-slate-400 font-medium">Secuencias JANTRAR detectadas</div>
                  <div class="flex items-baseline justify-between gap-2 mt-0.5">
                    <span class="text-2xl font-bold font-mono text-[#0080FF]">{store.recurrenceData.transitions_summary.length}</span>
                    <span class="text-[11px] text-slate-400 truncate max-w-[190px]">
                      {#if store.recurrenceData.transitions_summary[0]}
                        Top: {store.recurrenceData.transitions_summary[0].from_label} &rarr; {store.recurrenceData.transitions_summary[0].to_label}
                      {:else}
                        Según catálogo JANTRAR
                      {/if}
                    </span>
                  </div>
                </div>
              </div>

              {#if store.recurrenceData.transitions_summary.length > 0}
                {@const visibleCombos = store.recurrenceShowAllCombos ? store.recurrenceData.transitions_summary : store.recurrenceData.transitions_summary.slice(0, 6)}
                <div class={`px-3 py-2 rounded-lg border flex flex-wrap items-center gap-1.5 tabular-nums ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
                  <span class="text-[11px] font-semibold text-slate-400 mr-1">Patrones frecuentes:</span>
                  {#if store.recurrenceFromCategories.size > 0 || store.recurrenceToCategories.size > 0}
                    <button
                      type="button"
                      onclick={() => {
                        store.recurrenceFromCategories = new Set();
                        store.recurrenceFromMode = 'include';
                        store.recurrenceToCategories = new Set();
                        store.recurrenceToMode = 'include';
                        void store.loadDashboardCustomerRecurrence();
                      }}
                      class="px-2 py-0.5 rounded-full text-[11px] font-medium bg-slate-700/60 hover:bg-slate-600 text-slate-200 cursor-pointer"
                    >
                      Mostrar todos
                    </button>
                  {/if}
                  {#each visibleCombos as tr}
                    {@const isSelectedPair = store.recurrenceFromMode === 'include' && store.recurrenceToMode === 'include' && store.recurrenceFromCategories.size === 1 && store.recurrenceToCategories.size === 1 && store.recurrenceFromCategories.has(tr.from_category) && store.recurrenceToCategories.has(tr.to_category)}
                    <button
                      type="button"
                      onclick={() => {
                        if (isSelectedPair) {
                          store.recurrenceFromCategories = new Set();
                          store.recurrenceToCategories = new Set();
                        } else {
                          store.recurrenceFromCategories = new Set([tr.from_category]);
                          store.recurrenceFromMode = 'include';
                          store.recurrenceToCategories = new Set([tr.to_category]);
                          store.recurrenceToMode = 'include';
                        }
                        void store.loadDashboardCustomerRecurrence();
                      }}
                      title={`Promedio ${tr.avg_days}d · Mínimo ${tr.min_days}d · Máximo ${tr.max_days}d`}
                      class={`inline-flex items-center gap-1 px-2.5 py-0.5 rounded-full border text-[11px] font-medium transition-colors cursor-pointer ${
                        isSelectedPair
                          ? 'ring-1 ring-[#0080FF] bg-[#0080FF]/15 border-[#0080FF] text-white'
                          : appSession.isDarkMode
                            ? 'bg-[#060a14] border-slate-800 hover:border-slate-600 text-slate-200'
                            : 'bg-slate-50 border-slate-200 hover:border-slate-400 text-slate-800'
                      }`}
                    >
                      <span class="w-1.5 h-1.5 rounded-full flex-shrink-0" style={`background-color: ${sanitizeHexColor(tr.to_color, '#0080FF')};`}></span>
                      <span>{tr.from_label}</span>
                      <span class="text-slate-500">&rarr;</span>
                      <span>{tr.to_label}</span>
                      <span class={`ml-0.5 px-1 rounded font-mono text-[10px] font-bold ${appSession.isDarkMode ? 'bg-slate-800 text-slate-100' : 'bg-white border border-slate-300 text-slate-900'}`}>
                        {tr.total_cases}
                      </span>
                      <span class="text-[10px] font-mono text-slate-400">{tr.avg_days}d</span>
                    </button>
                  {/each}
                  {#if store.recurrenceData.transitions_summary.length > 6}
                    <button
                      type="button"
                      onclick={() => store.recurrenceShowAllCombos = !store.recurrenceShowAllCombos}
                      class="px-2 py-0.5 rounded-full text-[11px] font-semibold text-[#0080FF] hover:bg-[#0080FF]/12 cursor-pointer"
                    >
                      {store.recurrenceShowAllCombos ? 'Mostrar menos' : `+${store.recurrenceData.transitions_summary.length - 6} más`}
                    </button>
                  {/if}
                </div>
              {/if}

              <!-- SUB-VISTAS DE ESTADÍSTICA DE REINCIDENCIA -->
              <div class={`rounded-lg border overflow-hidden ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
                <div class={`px-3.5 py-2 border-b flex flex-wrap items-center justify-between gap-2 ${
                  appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
                }`}>
                  <div class={`inline-flex flex-wrap p-0.5 rounded-md border gap-0.5 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-300'}`}>
                    <button
                      type="button"
                      data-recurrence-subview="customers"
                      onclick={() => store.recurrenceSubView = 'customers'}
                      class={`px-3 py-1 rounded text-xs font-semibold transition-colors cursor-pointer ${
                        store.recurrenceSubView === 'customers'
                          ? 'bg-[#0080FF] text-white'
                          : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                      }`}
                    >
                      Clientes con &gt; 1 OT ({store.recurrenceData.customers.length})
                    </button>
                    <button
                      type="button"
                      data-recurrence-subview="transitions"
                      onclick={() => store.recurrenceSubView = 'transitions'}
                      class={`px-3 py-1 rounded text-xs font-semibold transition-colors cursor-pointer ${
                        store.recurrenceSubView === 'transitions'
                          ? 'bg-[#0080FF] text-white'
                          : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                      }`}
                    >
                      Por Días entre OTs ({store.recurrenceData.transitions.length})
                    </button>
                    {#if store.recurrenceData.transitions_summary.length > 0}
                      <button
                        type="button"
                        data-recurrence-subview="combos"
                        onclick={() => store.recurrenceSubView = 'combos'}
                        class={`px-3 py-1 rounded text-xs font-semibold transition-colors cursor-pointer ${
                          store.recurrenceSubView === 'combos'
                            ? 'bg-[#0080FF] text-white'
                            : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                        }`}
                      >
                        Combinaciones ({store.recurrenceData.transitions_summary.length})
                      </button>
                    {/if}
                  </div>

                  <span class="text-[11px] text-slate-400">
                    {#if store.recurrenceSubView === 'customers'}
                      Haz clic en un cliente para consultar sus órdenes de la más nueva a la más vieja
                    {:else if store.recurrenceSubView === 'transitions'}
                      Ordenado de menor a mayor tiempo entre órdenes (incluye comentario y acceso directo a ficha)
                    {:else}
                      Haz clic en una secuencia para filtrar los clientes asociados
                    {/if}
                  </span>
                </div>

                {#if store.recurrenceSubView === 'customers'}
                  {#if store.recurrenceData.customers.length === 0}
                    <div class="p-10 text-center text-xs text-slate-400">
                      No hay clientes con más de 1 orden que cumplan con los filtros actuales.
                      {#if !store.recurrenceIncludeCanceled}
                        <button
                          type="button"
                          onclick={() => { store.recurrenceIncludeCanceled = true; void store.loadDashboardCustomerRecurrence(); }}
                          class="ml-1 text-[#0080FF] hover:underline font-semibold cursor-pointer"
                        >
                          Probar incluyendo anuladas
                        </button>
                      {/if}
                    </div>
                  {:else}
                    <div class="overflow-x-auto max-h-[480px] overflow-y-auto">
                      <table class="w-full text-left text-xs border-collapse tabular-nums">
                        <thead class={`sticky top-0 z-10 text-[11px] border-b ${
                          appSession.isDarkMode ? 'bg-[#060a14] text-slate-400 border-slate-800' : 'bg-slate-50 text-slate-600 border-slate-200'
                        }`}>
                          <tr>
                            <th class="py-2.5 px-3">Cliente</th>
                            <th class="py-2.5 px-3">Base</th>
                            <th class="py-2.5 px-3 text-center">OTs</th>
                            <th class="py-2.5 px-3">Secuencia Categorías JANTRAR</th>
                            <th class="py-2.5 px-3 text-center">Brecha mín.</th>
                            <th class="py-2.5 px-3">Rango de fechas</th>
                            <th class="py-2.5 px-3 text-right">Detalle</th>
                          </tr>
                        </thead>
                        <tbody class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800/70' : 'divide-slate-200'}`}>
                          {#each store.recurrenceData.customers as cust (cust.customer_code)}
                            <tr
                              onclick={() => store.selectedRecurrenceCustomer = cust}
                              class={`cursor-pointer transition-colors ${
                                appSession.isDarkMode ? 'hover:bg-slate-800/50 text-slate-200' : 'hover:bg-blue-50/60 text-slate-800'
                              }`}
                            >
                              <td class="py-2.5 px-3">
                                <div class="flex flex-wrap items-center gap-1.5">
                                  <span class="font-mono font-bold text-[#0080FF]">{cust.customer_code}</span>
                                  {#if cust.has_early_post_addition}
                                    <span class="px-1.5 py-0.5 rounded-full text-[9px] font-semibold bg-rose-500/15 text-rose-400">
                                      Post-Adición
                                    </span>
                                  {/if}
                                </div>
                                <div class="text-[11px] text-slate-400 truncate max-w-[240px]" title={cust.customer_name}>
                                  {cust.customer_name}
                                </div>
                              </td>
                              <td class="py-2.5 px-3 text-[11px] text-slate-400 whitespace-nowrap">
                                {cust.base_name}
                              </td>
                              <td class="py-2.5 px-3 text-center">
                                <span class="px-2 py-0.5 rounded-full font-mono font-bold bg-[#0080FF]/15 text-[#0080FF]">
                                  {cust.total_orders} OTs
                                </span>
                              </td>
                              <td class="py-2.5 px-3">
                                <div class="flex flex-wrap items-center gap-1 text-[10px]">
                                  {#each cust.categories_sequence as catName, i}
                                    {#if i > 0}
                                      <span class="text-slate-500">&rarr;</span>
                                    {/if}
                                    <span class={`px-2 py-0.5 rounded-full font-medium ${
                                      appSession.isDarkMode ? 'bg-white/[0.06] text-slate-200' : 'bg-slate-100 text-slate-800'
                                    }`}>
                                      {catName}
                                    </span>
                                  {/each}
                                </div>
                              </td>
                              <td class="py-2.5 px-3 text-center">
                                <span class={`px-2 py-0.5 rounded-full font-mono font-bold text-[11px] ${
                                  cust.min_gap_days <= 2
                                    ? 'bg-amber-500/15 text-amber-400'
                                    : appSession.isDarkMode ? 'bg-white/[0.06] text-slate-300' : 'bg-slate-100 text-slate-700'
                                }`}>
                                  {cust.min_gap_days}d
                                </span>
                              </td>
                              <td class="py-2.5 px-3 text-[11px] font-mono text-slate-400 whitespace-nowrap">
                                {formatDate(cust.oldest_order_date)} &rarr; {formatDate(cust.latest_order_date)}
                              </td>
                              <td class="py-2.5 px-3 text-right">
                                <button
                                  type="button"
                                  onclick={(e) => { e.stopPropagation(); store.selectedRecurrenceCustomer = cust; }}
                                  class={`px-2.5 py-1 rounded-full text-[11px] font-semibold transition-colors cursor-pointer ${
                                    appSession.isDarkMode
                                      ? 'bg-white/[0.07] hover:bg-[#0080FF] text-slate-200 hover:text-white'
                                      : 'bg-slate-100 hover:bg-[#0080FF] text-slate-800 hover:text-white'
                                  }`}
                                >
                                  Ver OTs ({cust.total_orders})
                                </button>
                              </td>
                            </tr>
                          {/each}
                        </tbody>
                      </table>
                    </div>
                  {/if}
                {:else if store.recurrenceSubView === 'transitions'}
                  {#if store.recurrenceData.transitions.length === 0}
                    <div class="p-10 text-center text-xs text-slate-400">
                      No se encontraron transiciones entre categorías con los filtros actuales.
                    </div>
                  {:else}
                    <div class="overflow-x-auto max-h-[500px] overflow-y-auto">
                      <table class="w-full text-left text-xs border-collapse tabular-nums">
                        <thead class={`sticky top-0 z-10 text-[11px] border-b ${
                          appSession.isDarkMode ? 'bg-[#060a14] text-slate-400 border-slate-800' : 'bg-slate-50 text-slate-600 border-slate-200'
                        }`}>
                          <tr>
                            <th class="py-2.5 px-3 text-center">Tiempo</th>
                            <th class="py-2.5 px-3">Cliente</th>
                            <th class="py-2.5 px-3">OT Previa (A)</th>
                            <th class="py-2.5 px-3">OT Posterior (B) y Comentario</th>
                            <th class="py-2.5 px-3 text-right">Acciones</th>
                          </tr>
                        </thead>
                        <tbody class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800/70' : 'divide-slate-200'}`}>
                          {#each store.recurrenceData.transitions as pair, idx (`${pair.from_order.id}-${pair.to_order.id}-${idx}`)}
                            <tr
                              class={`transition-colors ${
                                appSession.isDarkMode ? 'hover:bg-slate-800/40 text-slate-200' : 'hover:bg-blue-50/50 text-slate-800'
                              }`}
                            >
                              <td class="py-2.5 px-3 text-center whitespace-nowrap align-top">
                                <span class={`px-2.5 py-0.5 rounded-full font-mono font-bold text-xs ${
                                  pair.days_between <= 2
                                    ? 'bg-rose-500/15 text-rose-400'
                                    : pair.days_between <= 7
                                      ? 'bg-amber-500/15 text-amber-400'
                                      : appSession.isDarkMode ? 'bg-white/[0.06] text-slate-300' : 'bg-slate-100 text-slate-700'
                                }`}>
                                  {pair.days_between}d
                                </span>
                                <div class="text-[9px] text-slate-500 mt-0.5">
                                  {pair.anchor_mode === 'POST_CIERRE' ? 'Post-cierre' : 'Desde reg.'}
                                </div>
                              </td>
                              <td class="py-2.5 px-3 align-top">
                                <div class="font-mono font-bold text-[#0080FF]">{pair.customer_code}</div>
                                <div class="text-[11px] text-slate-400 max-w-[190px]" title={pair.customer_name}>
                                  {pair.customer_name}
                                </div>
                                <div class="text-[10px] text-slate-500">{pair.base_name}</div>
                              </td>
                              <td class="py-2.5 px-3 align-top">
                                <span
                                  class="px-2 py-0.5 rounded-full text-[10px] font-semibold inline-block"
                                  style={getDynamicBadgeStyle(pair.from_order.category_color)}
                                >
                                  {pair.from_order.category_label}
                                </span>
                                <div class="text-[11px] font-medium mt-0.5">{pair.from_order.order_type}</div>
                                <div class="text-[10px] text-slate-500 font-mono">
                                  {formatDate(pair.from_order.completed_at || pair.from_order.order_date)}
                                  {#if pair.from_order.tech_name}
                                    · {formatShortName(pair.from_order.tech_name)}
                                  {/if}
                                </div>
                              </td>
                              <td class="py-2.5 px-3 align-top max-w-[340px]">
                                <div class="flex flex-wrap items-center gap-1.5">
                                  <span
                                    class="px-2 py-0.5 rounded-full text-[10px] font-semibold inline-block"
                                    style={getDynamicBadgeStyle(pair.to_order.category_color)}
                                  >
                                    {pair.to_order.category_label}
                                  </span>
                                  {#if pair.is_early_post_addition}
                                    <span class="px-1.5 py-0.5 rounded-full text-[9px] font-semibold bg-rose-500/15 text-rose-400">
                                      Post-Adición
                                    </span>
                                  {/if}
                                  {#if pair.same_technician}
                                    <span class="px-1.5 py-0.5 rounded-full text-[9px] font-medium bg-sky-500/15 text-sky-400">
                                      Mismo técnico
                                    </span>
                                  {/if}
                                </div>
                                <div class="text-[11px] font-medium mt-0.5">{pair.to_order.order_type}</div>
                                <div class="text-[10px] text-slate-500 font-mono">
                                  {formatDate(pair.to_order.order_date)} · {pair.to_order.status_label}
                                </div>
                                {#if pair.to_order.notes_summary}
                                  <div class={`mt-1.5 p-2 rounded text-[11px] whitespace-pre-line break-words leading-relaxed border ${
                                    appSession.isDarkMode ? 'bg-[#060a14] border-slate-800 text-slate-300' : 'bg-slate-50 border-slate-200 text-slate-700'
                                  }`}>
                                    {pair.to_order.notes_summary}
                                  </div>
                                {/if}
                              </td>
                              <td class="py-2.5 px-3 text-right whitespace-nowrap align-top">
                                <div class="inline-flex items-center gap-1.5">
                                  <button
                                    type="button"
                                    onclick={() => void store.openOrderFromRecurrence(pair.to_order.id, pair.customer_code, pair.to_order.sequential)}
                                    class="px-2.5 py-1 rounded-md text-[11px] font-semibold bg-[#0080FF]/15 hover:bg-[#0080FF] text-[#0080FF] hover:text-white transition-colors cursor-pointer"
                                  >
                                    Ver ficha
                                  </button>
                                  <button
                                    type="button"
                                    onclick={() => {
                                      const matchCust = store.recurrenceData?.customers.find(c => c.customer_code === pair.customer_code);
                                      if (matchCust) store.selectedRecurrenceCustomer = matchCust;
                                    }}
                                    class={`px-2 py-1 rounded-md text-[11px] font-semibold transition-colors cursor-pointer ${
                                      appSession.isDarkMode ? 'bg-slate-800 hover:bg-slate-700 text-slate-300' : 'bg-slate-100 hover:bg-slate-200 text-slate-700'
                                    }`}
                                  >
                                    Historial
                                  </button>
                                </div>
                              </td>
                            </tr>
                          {/each}
                        </tbody>
                      </table>
                    </div>
                  {/if}
                {:else}
                  <!-- RESUMEN DE COMBINACIONES DE CATEGORÍAS JANTRAR -->
                  <div class="overflow-x-auto max-h-[460px] overflow-y-auto">
                    <table class="w-full text-left text-xs border-collapse tabular-nums">
                      <thead class={`sticky top-0 z-10 text-[11px] border-b ${
                        appSession.isDarkMode ? 'bg-[#060a14] text-slate-400 border-slate-800' : 'bg-slate-50 text-slate-600 border-slate-200'
                      }`}>
                        <tr>
                          <th class="py-2.5 px-3">OT Previa (JANTRAR)</th>
                          <th class="py-2.5 px-3">OT Posterior (JANTRAR)</th>
                          <th class="py-2.5 px-3 text-center">Casos</th>
                          <th class="py-2.5 px-3 text-center">Rápidas (&le; 2d)</th>
                          <th class="py-2.5 px-3 text-center">Promedio</th>
                          <th class="py-2.5 px-3 text-center">Mín / Máx</th>
                          <th class="py-2.5 px-3 text-right">Filtro</th>
                        </tr>
                      </thead>
                      <tbody class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800/70' : 'divide-slate-200'}`}>
                        {#each store.recurrenceData.transitions_summary as tr}
                          <tr
                            onclick={() => {
                              store.recurrenceFromCategories = new Set([tr.from_category]);
                              store.recurrenceFromMode = 'include';
                              store.recurrenceToCategories = new Set([tr.to_category]);
                              store.recurrenceToMode = 'include';
                              store.recurrenceSubView = 'customers';
                              void store.loadDashboardCustomerRecurrence();
                            }}
                            class={`cursor-pointer transition-colors ${appSession.isDarkMode ? 'hover:bg-slate-800/40' : 'hover:bg-blue-50/50'}`}
                          >
                            <td class="py-2.5 px-3">
                              <span class="px-2 py-0.5 rounded-full text-[11px] font-semibold" style={getDynamicBadgeStyle(tr.from_color)}>{tr.from_label}</span>
                            </td>
                            <td class="py-2.5 px-3">
                              <span class="px-2 py-0.5 rounded-full text-[11px] font-semibold" style={getDynamicBadgeStyle(tr.to_color)}>{tr.to_label}</span>
                            </td>
                            <td class="py-2.5 px-3 text-center font-mono font-bold">{tr.total_cases}</td>
                            <td class="py-2.5 px-3 text-center font-mono">
                              <span class={tr.early_cases > 0 ? 'text-amber-400 font-bold' : 'text-slate-500'}>{tr.early_cases}</span>
                            </td>
                            <td class="py-2.5 px-3 text-center font-mono">{tr.avg_days}d</td>
                            <td class="py-2.5 px-3 text-center font-mono text-slate-400">{tr.min_days}d – {tr.max_days}d</td>
                            <td class="py-2.5 px-3 text-right">
                              <span class="text-[11px] text-[#0080FF] font-semibold">Aplicar filtro &rarr;</span>
                            </td>
                          </tr>
                        {/each}
                      </tbody>
                    </table>
                  </div>
                {/if}
              </div>
            {/if}

          {:else if store.activeDashboardTab === 'warranties' && appSession.canViewDashWarranties}
            <!-- PESTAÑA CLASIFICABLE: AUDITORÍA DE GARANTÍAS DE SERVICIO -->
            <div class={`px-3.5 py-2.5 rounded-lg border ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-wrap items-center gap-2">
                  <div class={`flex flex-wrap sm:inline-flex max-w-full gap-0.5 p-0.5 rounded-md border ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-100 border-slate-200'}`}>
                    <button
                      type="button"
                      onclick={() => { store.recurrenceIncludeCanceled = false; void store.loadDashboardCustomerRecurrence(); }}
                      class={`px-2.5 py-1 rounded text-[11px] font-semibold transition-colors cursor-pointer ${
                        !store.recurrenceIncludeCanceled
                          ? 'bg-[#0080FF] text-white'
                          : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                      }`}
                    >
                      Solo OTs activas
                    </button>
                    <button
                      type="button"
                      onclick={() => { store.recurrenceIncludeCanceled = true; void store.loadDashboardCustomerRecurrence(); }}
                      class={`px-2.5 py-1 rounded text-[11px] font-semibold transition-colors cursor-pointer ${
                        store.recurrenceIncludeCanceled
                          ? 'bg-rose-600 text-white'
                          : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                      }`}
                    >
                      Incluir anuladas
                    </button>
                  </div>

                  <input
                    type="text"
                    bind:value={store.warrantyAuditSearch}
                    placeholder="Buscar cliente, ticket, técnico o comentario..."
                    class={`h-7 px-2.5 text-xs rounded-md border w-full sm:w-72 ${
                      appSession.isDarkMode
                        ? 'bg-[#060a14] border-slate-700 text-white placeholder-slate-500'
                        : 'bg-white border-slate-300 text-slate-900 placeholder-slate-400'
                    }`}
                  />
                  {#if store.warrantyAuditSearch.trim() !== ''}
                    <button
                      type="button"
                      onclick={() => store.warrantyAuditSearch = ''}
                      class="h-7 px-2 rounded-md text-xs font-medium text-rose-400 bg-rose-500/12 hover:bg-rose-500/20 cursor-pointer"
                    >
                      Limpiar
                    </button>
                  {/if}
                </div>

                <div class="flex flex-wrap items-center gap-2">
                  {#if store.recurrenceData?.warranty_audit?.policy}
                    {@const wp = store.recurrenceData.warranty_audit.policy}
                    {#if appSession.canViewGovernance}
                      <button
                        type="button"
                        onclick={() => { appSession.activeView = 'catalogs'; appSession.adminScope = 'governance'; appSession.adminGovSubtab = 'warranty_rules'; appSession.adminCatalogSubtab = 'warranty_rules'; void catalogsStore.loadWarrantyRulesConfig(); }}
                        class={`h-7 px-2.5 rounded-md border text-[11px] font-medium transition-colors cursor-pointer ${
                          appSession.isDarkMode
                            ? 'bg-[#060a14] border-slate-700 text-amber-300 hover:border-amber-500/60'
                            : 'bg-amber-50 border-amber-200 text-amber-800 hover:border-amber-400'
                        }`}
                        title="Configurar período base y esquemas JANTRAR en Gobernanza"
                      >
                        Regla: {wp.default_warranty_days}d {wp.use_execution_date_anchor ? 'post-ejecución' : 'desde reg.'} · {wp.active_rules_count} esquemas ⚙
                      </button>
                    {:else}
                      <span class={`h-7 px-2.5 rounded-md border text-[11px] font-medium inline-flex items-center ${
                        appSession.isDarkMode ? 'bg-[#060a14] border-slate-800 text-slate-400' : 'bg-slate-50 border-slate-200 text-slate-600'
                      }`}>
                        Regla: {wp.default_warranty_days}d {wp.use_execution_date_anchor ? 'post-ejecución' : 'desde reg.'} · {wp.active_rules_count} esquemas
                      </span>
                    {/if}
                  {/if}

                  <button
                    type="button"
                    onclick={() => {
                      store.warrantyActorView = store.warrantyActorView === 'hidden' ? 'contractors' : 'hidden';
                    }}
                    class={`h-7 px-3 rounded-md border text-[11px] font-semibold transition-colors cursor-pointer ${
                      store.warrantyActorView !== 'hidden'
                        ? 'bg-[#0080FF]/15 border-[#0080FF] text-[#0080FF]'
                        : appSession.isDarkMode
                          ? 'bg-[#060a14] border-slate-700 text-slate-300 hover:border-slate-500'
                          : 'bg-slate-50 border-slate-300 text-slate-700 hover:bg-slate-100'
                    }`}
                  >
                    {store.warrantyActorView === 'hidden' ? 'Ver Resumen Proveedor y Técnico' : 'Ocultar Resumen Proveedor y Técnico'}
                  </button>
                </div>
              </div>
            </div>

            {#if store.recurrenceLoading && !store.recurrenceData}
              <div class="flex flex-col items-center justify-center p-16 gap-3">
                <div class="w-7 h-7 border-2 border-blue-500/30 border-t-[#0080FF] rounded-full animate-spin"></div>
                <span class="text-xs text-slate-400 font-medium">Cargando bandeja de auditoría de garantías...</span>
              </div>
            {:else if store.recurrenceData}
              {@const wa = store.recurrenceData.warranty_audit.summary}
              {@const pendingAuditTotal = wa.catalog_pending_count + wa.hidden_suspects_count}
              {@const notWarrantyTotal = wa.rejected_no_aplica_count + wa.hidden_dismissed_count}

              <!-- 3 TARJETAS CLARAS EN LENGUAJE SENCILLO -->
              <div class={`rounded-lg border grid grid-cols-1 md:grid-cols-3 divide-y md:divide-y-0 md:divide-x tabular-nums ${
                appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800 divide-slate-800' : 'bg-white border-slate-200 divide-slate-200'
              }`}>
                <button
                  type="button"
                  onclick={() => store.warrantyAuditFilter = 'is_warranty'}
                  class={`px-4 py-3 text-left transition-colors cursor-pointer ${
                    store.warrantyAuditFilter === 'is_warranty'
                      ? appSession.isDarkMode ? 'bg-rose-500/10' : 'bg-rose-50/80'
                      : appSession.isDarkMode ? 'hover:bg-slate-800/30' : 'hover:bg-slate-50'
                  }`}
                >
                  <div class="text-[11px] font-semibold text-rose-400">Garantías Reales (Exentas de cupo)</div>
                  <div class="flex flex-wrap items-baseline justify-between gap-x-2 gap-y-0.5 mt-0.5">
                    <span class="text-2xl font-bold font-mono text-rose-400">{wa.net_real_warranties}</span>
                    <span class="text-[11px] text-slate-400">
                      {wa.catalog_confirmed_count} conf. · {wa.catalog_pending_count} sin rev. · +{wa.hidden_warranties_count} ocultas
                    </span>
                  </div>
                </button>

                <button
                  type="button"
                  onclick={() => store.warrantyAuditFilter = 'not_warranty'}
                  class={`px-4 py-3 text-left transition-colors cursor-pointer ${
                    store.warrantyAuditFilter === 'not_warranty'
                      ? appSession.isDarkMode ? 'bg-emerald-500/10' : 'bg-emerald-50/80'
                      : appSession.isDarkMode ? 'hover:bg-slate-800/30' : 'hover:bg-slate-50'
                  }`}
                >
                  <div class="text-[11px] font-semibold text-emerald-400">No Aplican (Suman al técnico y proveedor)</div>
                  <div class="flex flex-wrap items-baseline justify-between gap-x-2 gap-y-0.5 mt-0.5">
                    <span class="text-2xl font-bold font-mono text-emerald-400">{notWarrantyTotal}</span>
                    <span class="text-[11px] text-slate-400">
                      {wa.rejected_no_aplica_count} externas · {wa.hidden_dismissed_count} descartadas
                    </span>
                  </div>
                </button>

                <button
                  type="button"
                  onclick={() => store.warrantyAuditFilter = 'pending'}
                  class={`px-4 py-3 text-left transition-colors cursor-pointer ${
                    store.warrantyAuditFilter === 'pending'
                      ? appSession.isDarkMode ? 'bg-amber-500/10' : 'bg-amber-50/80'
                      : appSession.isDarkMode ? 'hover:bg-slate-800/30' : 'hover:bg-slate-50'
                  }`}
                >
                  <div class="text-[11px] font-semibold text-amber-400">Pendientes de Revisar</div>
                  <div class="flex flex-wrap items-baseline justify-between gap-x-2 gap-y-0.5 mt-0.5">
                    <span class={`text-2xl font-bold font-mono ${pendingAuditTotal > 0 ? 'text-amber-400' : 'text-emerald-400'}`}>
                      {pendingAuditTotal}
                    </span>
                    <span class="text-[11px] text-slate-400">
                      {wa.catalog_pending_count} de catálogo · {wa.hidden_suspects_count} sospechosas
                    </span>
                  </div>
                </button>
              </div>

              <!-- RESUMEN OPCIONAL POR PROVEEDOR Y TÉCNICO -->
              {#if store.warrantyActorView !== 'hidden'}
                {@const actorRows = store.warrantyActorView === 'contractors' ? store.recurrenceData.warranty_audit.contractor_impacts : store.recurrenceData.warranty_audit.tech_impacts}
                <div class={`rounded-lg border overflow-hidden ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
                  <div class={`px-3.5 py-2 border-b flex flex-wrap items-center justify-between gap-2 ${
                    appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
                  }`}>
                    <div class="flex flex-wrap items-center gap-2">
                      <span class={`text-xs font-semibold ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>
                        Impacto en OTs computables vs. Garantías
                      </span>
                      <div class={`inline-flex p-0.5 rounded border text-[11px] ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-300'}`}>
                        <button
                          type="button"
                          onclick={() => store.warrantyActorView = 'contractors'}
                          class={`px-2.5 py-0.5 rounded font-semibold cursor-pointer ${
                            store.warrantyActorView === 'contractors' ? 'bg-[#0080FF] text-white' : 'text-slate-400 hover:text-white'
                          }`}
                        >
                          Por Proveedor ({store.recurrenceData.warranty_audit.contractor_impacts.length})
                        </button>
                        <button
                          type="button"
                          onclick={() => store.warrantyActorView = 'technicians'}
                          class={`px-2.5 py-0.5 rounded font-semibold cursor-pointer ${
                            store.warrantyActorView === 'technicians' ? 'bg-[#0080FF] text-white' : 'text-slate-400 hover:text-white'
                          }`}
                        >
                          Por Técnico ({store.recurrenceData.warranty_audit.tech_impacts.length})
                        </button>
                      </div>
                    </div>
                    <span class="text-[11px] text-slate-400">
                      Computables = Normales + No Aplican · Excluye Garantías Confirmadas y Ocultas
                    </span>
                  </div>

                  {#if actorRows.length > 0}
                    <div class="overflow-x-auto max-h-[240px] overflow-y-auto">
                      <table class="w-full text-left text-[11px] border-collapse tabular-nums">
                        <thead class={`sticky top-0 text-[10px] border-b ${appSession.isDarkMode ? 'bg-[#060a14] text-slate-400 border-slate-800' : 'bg-slate-100 text-slate-600 border-slate-200'}`}>
                          <tr>
                            <th class="py-2 px-3">{store.warrantyActorView === 'contractors' ? 'Proveedor' : 'Técnico / Origen'}</th>
                            <th class="py-2 px-2.5 text-center">OTs Totales</th>
                            <th class="py-2 px-2.5 text-center">Normales</th>
                            <th class="py-2 px-2.5 text-center text-emerald-400">+ No Aplican</th>
                            <th class="py-2 px-2.5 text-center text-[#0080FF]">= Computables</th>
                            <th class="py-2 px-2.5 text-center text-rose-400">Garantías Reales</th>
                            <th class="py-2 px-2.5 text-center text-fuchsia-400">Ocultas (-)</th>
                            <th class="py-2 px-2.5 text-center text-amber-400">Sospechas</th>
                          </tr>
                        </thead>
                        <tbody class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800/60' : 'divide-slate-200'}`}>
                          {#each actorRows as act}
                            <tr class={appSession.isDarkMode ? 'hover:bg-slate-800/30' : 'hover:bg-slate-50'}>
                              <td class="py-2 px-3">
                                <div class={`font-semibold truncate max-w-[230px] ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`} title={act.actor_name}>{act.actor_name}</div>
                                {#if store.warrantyActorView === 'technicians' && act.secondary_label}
                                  <div class="text-[10px] text-slate-400 truncate max-w-[230px]">{act.secondary_label}</div>
                                {/if}
                              </td>
                              <td class="py-2 px-2.5 text-center font-mono text-slate-400">{act.total_active_orders}</td>
                              <td class="py-2 px-2.5 text-center font-mono">{act.regular_orders}</td>
                              <td class="py-2 px-2.5 text-center font-mono font-semibold text-emerald-400">
                                {act.rejected_warranties_added > 0 ? `+${act.rejected_warranties_added}` : '0'}
                              </td>
                              <td class="py-2 px-2.5 text-center font-mono font-bold text-[#0080FF]">{act.computable_orders}</td>
                              <td class="py-2 px-2.5 text-center font-mono font-bold text-rose-400">
                                {act.net_real_warranties}
                                {#if act.pending_catalog_warranties > 0}
                                  <span class="text-[9px] text-slate-400 font-normal">({act.pending_catalog_warranties} p.)</span>
                                {/if}
                              </td>
                              <td class="py-2 px-2.5 text-center font-mono font-semibold text-fuchsia-400">
                                {act.hidden_warranties_deducted > 0 ? act.hidden_warranties_deducted : '0'}
                              </td>
                              <td class="py-2 px-2.5 text-center font-mono font-semibold text-amber-400">
                                {act.hidden_suspects_pending}
                              </td>
                            </tr>
                          {/each}
                        </tbody>
                      </table>
                    </div>
                  {/if}
                </div>
              {/if}

              <!-- LISTA DE CLIENTES CON CASOS DE GARANTÍA (REVISIÓN Y APROBACIÓN DENTRO DEL MODAL COMPARATIVO) -->
              {#if store.recurrenceData.warranty_audit.customer_cases}
                {@const allCases = store.recurrenceData.warranty_audit.customer_cases}
                {@const pendingCasesCount = allCases.filter(c => c.pending_count > 0).length}
                {@const confirmedCasesCount = allCases.filter(c => c.confirmed_count > 0).length}
                {@const rejectedCasesCount = allCases.filter(c => c.rejected_count > 0 && c.confirmed_count === 0 && c.pending_count === 0).length}
                <div class={`rounded-lg border overflow-hidden ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
                  <div class={`px-3.5 py-2.5 border-b flex flex-wrap items-center justify-between gap-2 ${
                    appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
                  }`}>
                    <div class={`inline-flex flex-wrap p-0.5 rounded-md border gap-0.5 text-xs ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-300'}`}>
                      <button
                        type="button"
                        onclick={() => store.warrantyAuditFilter = 'all'}
                        class={`px-3 py-1 rounded font-semibold cursor-pointer ${store.warrantyAuditFilter === 'all' ? 'bg-[#0080FF] text-white' : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'}`}
                      >
                        Todos ({allCases.length})
                      </button>
                      <button
                        type="button"
                        onclick={() => store.warrantyAuditFilter = 'pending'}
                        class={`px-3 py-1 rounded font-semibold cursor-pointer ${store.warrantyAuditFilter === 'pending' ? 'bg-amber-600 text-white' : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'}`}
                      >
                        Por Revisar ({pendingCasesCount})
                      </button>
                      <button
                        type="button"
                        onclick={() => store.warrantyAuditFilter = 'is_warranty'}
                        class={`px-3 py-1 rounded font-semibold cursor-pointer ${store.warrantyAuditFilter === 'is_warranty' ? 'bg-rose-600 text-white' : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'}`}
                      >
                        Sí son Garantía ({confirmedCasesCount})
                      </button>
                      <button
                        type="button"
                        onclick={() => store.warrantyAuditFilter = 'not_warranty'}
                        class={`px-3 py-1 rounded font-semibold cursor-pointer ${store.warrantyAuditFilter === 'not_warranty' ? 'bg-emerald-600 text-white' : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'}`}
                      >
                        No Aplican ({rejectedCasesCount})
                      </button>
                    </div>
                    <span class="text-[11px] text-slate-400">
                      Mostrando {store.filteredWarrantyCustomerCases.length} clientes · Haz clic en un cliente para comparar sus OTs y aprobar o descartar
                    </span>
                  </div>

                  {#if store.filteredWarrantyCustomerCases.length === 0}
                    <div class="p-10 text-center text-xs text-slate-400 space-y-2">
                      <div>No hay clientes con garantías pendientes o clasificadas en esta vista.</div>
                      {#if store.warrantyAuditFilter !== 'all'}
                        <button
                          type="button"
                          onclick={() => store.warrantyAuditFilter = 'all'}
                          class="text-[#0080FF] hover:underline font-semibold cursor-pointer"
                        >
                          Ver todos los clientes ({allCases.length})
                        </button>
                      {/if}
                    </div>
                  {:else}
                    <div class="overflow-x-auto max-h-[540px] overflow-y-auto">
                      <table class="w-full text-left text-xs border-collapse tabular-nums">
                        <thead class={`sticky top-0 z-10 text-[11px] border-b ${
                          appSession.isDarkMode ? 'bg-[#060a14] text-slate-400 border-slate-800' : 'bg-slate-50 text-slate-600 border-slate-200'
                        }`}>
                          <tr>
                            <th class="py-2.5 px-3">Cliente</th>
                            <th class="py-2.5 px-3">OTs Comparativa</th>
                            <th class="py-2.5 px-3">Hallazgo / Regla Detectada</th>
                            <th class="py-2.5 px-3">Último Comentario de Origen</th>
                            <th class="py-2.5 px-3">Estado</th>
                            <th class="py-2.5 px-3 text-right">Revisión</th>
                          </tr>
                        </thead>
                        <tbody class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800/70' : 'divide-slate-200'}`}>
                          {#each store.filteredWarrantyCustomerCases as custCase (custCase.customer_code)}
                            {@const caseMeta = store.getWarrantyCaseStatusMeta(custCase)}
                            <tr
                              onclick={() => store.selectedWarrantyCase = custCase}
                              class={`cursor-pointer transition-colors ${appSession.isDarkMode ? 'hover:bg-slate-800/50 text-slate-200' : 'hover:bg-blue-50/50 text-slate-800'}`}
                            >
                              <td class="py-2.5 px-3 align-top">
                                <div class="font-mono font-bold text-[#0080FF]">{custCase.customer_code}</div>
                                <div class="text-[11px] font-medium max-w-[200px] whitespace-normal leading-snug">
                                  {custCase.customer_name}
                                </div>
                                <div class="text-[10px] text-slate-500 mt-0.5">{custCase.base_name}</div>
                              </td>
                              <td class="py-2.5 px-3 align-top whitespace-nowrap">
                                <div class="flex items-center gap-1.5">
                                  <span class="px-2 py-0.5 rounded-full text-[11px] font-mono font-bold bg-[#0080FF]/15 text-[#0080FF]">
                                    {custCase.total_case_orders} {custCase.total_case_orders === 1 ? 'OT' : 'OTs'}
                                  </span>
                                  {#if custCase.orders.some(o => o.period_relation === 'PREV_REFERENCE')}
                                    <span class="px-1.5 py-0.5 rounded text-[10px] font-medium bg-slate-700/60 text-slate-300" title="Incluye OT ejecutada del período anterior como referencia">
                                      +Ref. previa
                                    </span>
                                  {/if}
                                  {#if custCase.orders.some(o => o.period_relation === 'POST_CONTINUATION')}
                                    <span class="px-1.5 py-0.5 rounded text-[10px] font-medium bg-violet-500/15 text-violet-300" title="Incluye continuación dentro de la ventana de garantía">
                                      +Cont.
                                    </span>
                                  {/if}
                                </div>
                                <div class="text-[10px] font-mono text-slate-400 mt-1">
                                  {formatDate(custCase.oldest_order_date)} &rarr; {formatDate(custCase.latest_order_date)}
                                </div>
                                <div class="text-[10px] text-slate-500 mt-0.5">
                                  {custCase.auditable_orders_count} en evaluación
                                </div>
                              </td>
                              <td class="py-2.5 px-3 align-top min-w-[200px] max-w-[260px]">
                                {#if custCase.primary_rule_summary}
                                  <div class="text-[11px] font-semibold text-amber-400 leading-snug">
                                    {custCase.primary_rule_summary}
                                  </div>
                                {:else}
                                  <span class="text-[11px] text-slate-400">Revisión de garantía</span>
                                {/if}
                                {#if custCase.min_gap_days !== null}
                                  <div class="text-[10px] text-slate-400 mt-0.5 font-mono">
                                    Brecha mínima: <strong>{custCase.min_gap_days}d</strong>
                                  </div>
                                {/if}
                              </td>
                              <td class="py-2.5 px-3 align-top min-w-[240px] max-w-[380px]">
                                {#if custCase.latest_notes_preview}
                                  <div class={`p-2 rounded text-[11px] whitespace-pre-line break-words leading-relaxed border ${
                                    appSession.isDarkMode ? 'bg-[#060a14] border-slate-800 text-slate-200' : 'bg-slate-50 border-slate-200 text-slate-800'
                                  }`}>
                                    {custCase.latest_notes_preview}
                                  </div>
                                {:else}
                                  <span class="text-[11px] text-slate-500 italic">Sin observaciones registradas en origen.</span>
                                {/if}
                              </td>
                              <td class="py-2.5 px-3 align-top whitespace-nowrap">
                                <span class={`px-2 py-0.5 rounded-full text-[10px] font-semibold ${caseMeta.cls}`}>
                                  {caseMeta.label}
                                </span>
                                <div class="text-[10px] text-slate-500 mt-1 font-mono">
                                  {custCase.confirmed_count}G · {custCase.rejected_count} No apl.
                                </div>
                              </td>
                              <td class="py-2.5 px-3 align-top text-right whitespace-nowrap">
                                <button
                                  type="button"
                                  onclick={(e) => { e.stopPropagation(); store.selectedWarrantyCase = custCase; }}
                                  class="px-3 py-1.5 rounded-lg text-[11px] font-semibold bg-[#0080FF]/15 hover:bg-[#0080FF] text-[#0080FF] hover:text-white transition-colors cursor-pointer"
                                >
                                  Revisar caso ({custCase.total_case_orders}) &rarr;
                                </button>
                              </td>
                            </tr>
                          {/each}
                        </tbody>
                      </table>
                    </div>
                  {/if}
                </div>
              {/if}
            {/if}
          {/if}
        </div>
