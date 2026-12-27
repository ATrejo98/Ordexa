<script lang="ts">
  import SearchableTechSelect from '../SearchableTechSelect.svelte';
  import ConflictReviewBanner from '../components/ConflictReviewBanner.svelte';
  import EmptyState from '../components/EmptyState.svelte';
  import ModalShell from '../components/ModalShell.svelte';
  import { formatIsoDate as formatDate } from '../dateFormat';
  import { sanitizeHexColor } from '../filterUtils';
  import {
    drilldownOrderToWorkOrder,
    formatShortName,
    getCategoryBadgeClass as uiCategoryBadgeClass,
    getCategoryLabelBySubcategories,
    getDynamicBadgeStyle as uiDynamicBadgeStyle,
    getSystemBadgeClass as uiSystemBadgeClass,
  } from '../uiHelpers';
  import { appSession } from '../state/appSession.svelte';
  import { catalogsStore } from '../state/catalogsStore.svelte';
  import { dashboardStore as store } from '../state/dashboardStore.svelte';
  import { onDomainEvent } from '../state/domainEvents';
  import { ordersStore } from '../state/ordersStore.svelte';

  const getDynamicBadgeStyle = (hex?: string | null, borderStrong = false) =>
    uiDynamicBadgeStyle(hex, appSession.isDarkMode, borderStrong);
  const getCategoryBadgeClass = (cat?: string | null) =>
    uiCategoryBadgeClass(cat, appSession.isDarkMode);
  const getCategoryLabel = (cat?: string | null) =>
    getCategoryLabelBySubcategories(cat, catalogsStore.subcategories);
  const getSystemBadgeClass = (sys?: string | null) =>
    uiSystemBadgeClass(sys, appSession.isDarkMode);

  let selectedDrilldownIds = $state<Set<string>>(new Set());

  let isDrilldownOpenTab = $derived(
    store.activeDrilldownZoneParams?.statusScope === 'OPEN'
  );
  let canManageDrilldownOrders = $derived(
    isDrilldownOpenTab && appSession.canManageOrders
  );
  let drilldownOpenRows = $derived.by(() =>
    canManageDrilldownOrders ? store.filteredDrilldownOrders : []
  );
  let selectedDrilldownWorkOrders = $derived.by(() =>
    drilldownOpenRows
      .filter((o) => selectedDrilldownIds.has(o.id))
      .map(drilldownOrderToWorkOrder)
  );
  let hasAssignedInDrilldownSelection = $derived(
    selectedDrilldownWorkOrders.some((o) => Boolean(o.scheduled_technician_id))
  );
  let allVisibleOpenSelected = $derived(
    drilldownOpenRows.length > 0 &&
      drilldownOpenRows.every((o) => selectedDrilldownIds.has(o.id))
  );

  $effect(() => {
    return onDomainEvent('dashboard:techProdReload', () => {
      selectedDrilldownIds = new Set();
    });
  });

  function closeDrilldownModal() {
    store.isDrilldownModalOpen = false;
    store.activeDrilldownZoneParams = null;
    selectedDrilldownIds = new Set();
  }

  function switchDrilldownScope(scope: 'ALL' | 'OPEN' | 'EXECUTED') {
    const p = store.activeDrilldownZoneParams;
    if (!p) return;
    selectedDrilldownIds = new Set();
    void store.openDrilldownForZone(
      p.zoneName,
      p.baseName,
      p.category,
      scope,
      p.zoneMode,
      p.ignoreDateFilter
    );
  }

  function toggleDrilldownRow(id: string) {
    const next = new Set(selectedDrilldownIds);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    selectedDrilldownIds = next;
  }

  function toggleAllDrilldownOpen() {
    const next = new Set(selectedDrilldownIds);
    if (allVisibleOpenSelected) {
      for (const row of drilldownOpenRows) next.delete(row.id);
    } else {
      for (const row of drilldownOpenRows) next.add(row.id);
    }
    selectedDrilldownIds = next;
  }
</script>

<!-- MODAL DRILL-DOWN DE ÓRDENES DE TRABAJO (DASHBOARD) -->
{#if store.isDrilldownModalOpen}
  <ModalShell
    zIndexClass="z-[1100]"
    panelClass={`border rounded-2xl max-w-6xl w-full p-4 sm:p-6 shadow-2xl space-y-4 animate-in zoom-in-95 duration-150 max-h-[92vh] sm:max-h-[90vh] flex flex-col ${
      appSession.isDarkMode ? 'bg-[#0f172a] border-slate-700 text-slate-100' : 'bg-white border-slate-300 text-slate-900'
    }`}
  >
      
      <!-- CABECERA -->
      <div class={`flex items-start justify-between gap-2 pb-3 border-b ${appSession.isDarkMode ? 'border-slate-700/80' : 'border-slate-200'}`}>
        <div class="flex items-center gap-3 min-w-0 flex-1">
          <div class="w-10 h-10 rounded-xl bg-[#0080FF]/20 border border-[#0080FF]/40 text-[#0080FF] flex items-center justify-center flex-shrink-0">
            <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 5H7a2 2 0 00-2 2v12a2 2 0 002 2h10a2 2 0 002-2V7a2 2 0 00-2-2h-2M9 5a2 2 0 002 2h2a2 2 0 002-2M9 5a2 2 0 012-2h2a2 2 0 012 2m-3 7h3m-3 4h3m-6-4h.01M9 16h.01"/></svg>
          </div>
          <div class="min-w-0 flex-1">
            <h3 class={`text-sm sm:text-base font-bold tracking-tight flex flex-wrap items-center gap-2 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
              <span>{store.drilldownTitle}</span>
              <span class="text-xs px-2 py-0.5 rounded-full bg-sky-500/20 text-[#0080FF] font-mono font-bold">
                {store.drilldownOrders.length} OTs
              </span>
            </h3>
            <p class="text-xs text-slate-400 mt-0.5">
              {store.drilldownSubtitle}
            </p>
          </div>
        </div>
        <button 
          type="button" 
          onclick={closeDrilldownModal}
          class={`p-1 rounded-md transition cursor-pointer flex-shrink-0 ${appSession.isDarkMode ? 'text-slate-400 hover:text-white hover:bg-slate-800' : 'text-slate-500 hover:text-slate-900 hover:bg-slate-100'}`}
          title="Cerrar ventana"
        >
          <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"/></svg>
        </button>
      </div>

      <!-- BUSCADOR INTERNO Y FILTRO RÁPIDO DENTRO DEL DRILLDOWN -->
      <div class="flex flex-wrap items-center justify-between gap-2.5">
        <div class="relative flex-1 min-w-[200px]">
          <input
            type="text"
            bind:value={store.drilldownSearchQuery}
            placeholder="Buscar por cliente, código, colonia, técnico..."
            class={`w-full px-3 py-1.5 pl-8 text-xs rounded-lg border transition-colors ${
              appSession.isDarkMode ? 'bg-slate-900 border-slate-700 text-white placeholder-slate-500' : 'bg-slate-50 border-slate-300 text-slate-900'
            }`}
          />
          <svg class="w-4 h-4 text-slate-400 absolute left-2.5 top-2" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"/></svg>
        </div>
        {#if store.activeDrilldownZoneParams}
          <div class={`inline-flex p-0.5 rounded-lg border ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-100 border-slate-300'}`}>
            <button
              type="button"
              onclick={() => switchDrilldownScope('ALL')}
              class={`px-2 py-1 rounded text-[11px] font-bold transition cursor-pointer ${
                store.activeDrilldownZoneParams.statusScope === 'ALL'
                  ? 'bg-slate-700 text-white'
                  : 'text-slate-400 hover:text-white'
              }`}
            >
              Todas
            </button>
            <button
              type="button"
              onclick={() => switchDrilldownScope('OPEN')}
              class={`px-2 py-1 rounded text-[11px] font-bold transition cursor-pointer ${
                store.activeDrilldownZoneParams.statusScope === 'OPEN'
                  ? 'bg-amber-600 text-white'
                  : 'text-slate-400 hover:text-white'
              }`}
            >
              Solo Abiertas
            </button>
            <button
              type="button"
              onclick={() => switchDrilldownScope('EXECUTED')}
              class={`px-2 py-1 rounded text-[11px] font-bold transition cursor-pointer ${
                store.activeDrilldownZoneParams.statusScope === 'EXECUTED'
                  ? 'bg-emerald-600 text-white'
                  : 'text-slate-400 hover:text-white'
              }`}
            >
              Solo Ejecutadas
            </button>
          </div>
        {/if}
        <span class="text-xs text-slate-400 font-mono">
          Mostrando {store.filteredDrilldownOrders.length} de {store.drilldownOrders.length}
        </span>
      </div>

      {#if canManageDrilldownOrders && selectedDrilldownWorkOrders.length > 0}
        <div class={`px-3 py-2 rounded-xl border flex flex-wrap items-center justify-between gap-2 text-xs ${
          appSession.isDarkMode
            ? 'bg-[#081020] border-[#0080FF]/40 text-slate-100'
            : 'bg-sky-50 border-sky-300 text-slate-900'
        }`}>
          <div class="flex items-center gap-2 font-semibold">
            <span class="px-2 py-0.5 rounded-full bg-[#0080FF] text-white font-mono text-[11px] font-bold">
              {selectedDrilldownWorkOrders.length}
            </span>
            <span>{selectedDrilldownWorkOrders.length === 1 ? 'orden abierta seleccionada' : 'órdenes abiertas seleccionadas'}</span>
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onclick={() => ordersStore.openBatchScheduleModalForOrders(selectedDrilldownWorkOrders)}
              class="h-8 px-3 rounded-md bg-[#0080FF] hover:bg-[#0070E0] text-white text-xs font-semibold flex items-center gap-1.5 transition-colors cursor-pointer"
              title="Asignar técnico y fecha usando el diálogo de programación masiva"
            >
              <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M8 7V3m8 4V3m-9 8h10M5 21h14a2 2 0 002-2V7a2 2 0 00-2-2H5a2 2 0 00-2 2v12a2 2 0 002 2z"></path></svg>
              <span>Programar lote</span>
            </button>
            {#if hasAssignedInDrilldownSelection}
              <button
                type="button"
                onclick={() => ordersStore.openBatchUnassignModalForOrders(selectedDrilldownWorkOrders.filter((o) => Boolean(o.scheduled_technician_id)))}
                class={`h-8 px-3 rounded-md border text-xs font-semibold flex items-center gap-1.5 transition-colors cursor-pointer ${
                  appSession.isDarkMode
                    ? 'bg-amber-500/12 hover:bg-amber-500/20 text-amber-300 border-amber-500/30'
                    : 'bg-amber-50 hover:bg-amber-100 text-amber-800 border-amber-300'
                }`}
                title="Retirar técnico asignado de las órdenes seleccionadas"
              >
                <svg class="w-3.5 h-3.5 text-amber-400" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"></path></svg>
                <span>Desasignar</span>
              </button>
            {/if}
            <button
              type="button"
              onclick={() => { selectedDrilldownIds = new Set(); }}
              class={`h-8 px-2.5 rounded-md border text-xs font-medium cursor-pointer transition-colors ${
                appSession.isDarkMode ? 'border-slate-700 text-slate-300 hover:bg-slate-800' : 'border-slate-300 text-slate-700 hover:bg-white'
              }`}
            >
              Limpiar
            </button>
          </div>
        </div>
      {/if}

      <!-- TABLA DE ÓRDENES DRILLDOWN -->
      <div class={`flex-1 overflow-auto border rounded-xl min-h-[240px] sm:min-h-[300px] max-h-[520px] ${appSession.isDarkMode ? 'border-slate-700/60' : 'border-slate-200'}`}>
        {#if store.drilldownLoading}
          <div class="py-20 text-center text-xs text-slate-400">
            <span class="inline-block w-5 h-5 border-2 border-[#0080FF] border-t-transparent rounded-full animate-spin mr-2 align-middle"></span>
            Cargando órdenes del grupo seleccionado...
          </div>
        {:else if store.filteredDrilldownOrders.length === 0}
          <EmptyState
            variant="plain"
            paddingClass="py-20"
            messageClass="text-xs"
            message="No se encontraron órdenes que coincidan con la búsqueda."
          />
        {:else}
          <table class="w-full text-left text-xs border-collapse">
            <thead class="sticky top-0 z-10">
              <tr class={`border-b font-semibold ${appSession.isDarkMode ? 'bg-[#060a14] text-slate-400 border-slate-800' : 'bg-slate-100 text-slate-600 border-slate-200'}`}>
                {#if canManageDrilldownOrders}
                  <th class="p-2.5 w-8 text-center">
                    <input
                      type="checkbox"
                      checked={allVisibleOpenSelected}
                      onchange={toggleAllDrilldownOpen}
                      aria-label="Seleccionar todas las órdenes abiertas visibles"
                      class="rounded border-slate-500 text-[#0080FF] focus:ring-[#0080FF] cursor-pointer"
                    />
                  </th>
                {/if}
                <th class="p-2.5 text-center">Antigüedad</th>
                <th class="p-2.5">Cód. Cliente / Ticket</th>
                <th class="p-2.5">Abonado / Cliente</th>
                <th class="p-2.5">Tipo de Orden</th>
                <th class="p-2.5">Colonia / Sector</th>
                <th class="p-2.5">Técnico Asignado</th>
                <th class="p-2.5">Estado Origen / MCT</th>
              </tr>
            </thead>
            <tbody class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800/60 text-slate-200' : 'divide-slate-200 text-slate-800'}`}>
              {#each store.filteredDrilldownOrders as o (o.id)}
                {@const isCritical = o.antiquity_days >= 4}
                {@const isWarning = o.antiquity_days >= 2 && o.antiquity_days < 4}
                {@const isSelected = canManageDrilldownOrders && selectedDrilldownIds.has(o.id)}
                <tr
                  onclick={() => void store.openOrderFromRecurrence(o.id, o.customer_code, o.sequential)}
                  class={`transition-colors cursor-pointer ${
                    isSelected
                      ? appSession.isDarkMode ? 'bg-blue-950/35 hover:bg-blue-950/50' : 'bg-sky-50 hover:bg-sky-100/70'
                      : appSession.isDarkMode ? 'hover:bg-slate-800/40' : 'hover:bg-slate-50'
                  }`}
                  title="Clic para abrir ficha completa de la orden"
                >
                  {#if canManageDrilldownOrders}
                    <td class="p-2.5 text-center" onclick={(e) => e.stopPropagation()}>
                      <input
                        type="checkbox"
                        checked={isSelected}
                        onchange={() => toggleDrilldownRow(o.id)}
                        aria-label={`Seleccionar orden ${o.customer_code}`}
                        class="rounded border-slate-500 text-[#0080FF] focus:ring-[#0080FF] cursor-pointer"
                      />
                    </td>
                  {/if}
                  <td class="p-2.5 text-center font-mono">
                    <span class={`inline-block px-2 py-0.5 rounded text-[10px] font-bold border ${
                      isCritical ? 'bg-rose-500/20 text-rose-400 border-rose-500/40' :
                      isWarning ? 'bg-amber-500/20 text-amber-500 border-amber-500/40' :
                      'bg-emerald-500/20 text-emerald-500 border-emerald-500/40'
                    }`}>
                      {o.antiquity_days}d
                    </span>
                  </td>
                  <td class="p-2.5 font-bold font-mono">
                    <span class={appSession.isDarkMode ? 'text-white' : 'text-slate-900'}>#{o.customer_code}</span>
                    {#if o.sequential}
                      <span class="text-slate-400 block text-[10px] font-normal">Ticket: {o.sequential}</span>
                    {/if}
                  </td>
                  <td class={`p-2.5 font-semibold max-w-[200px] truncate ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`} title={o.customer_name || ''}>
                    {o.customer_name || 'Sin Nombre'}
                  </td>
                  <td class="p-2.5">
                    <span class={`font-medium ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>{o.order_type}</span>
                    {#if o.operation_category}
                      <span class={`inline-block ml-1 px-1.5 py-0.2 rounded text-[9px] font-bold border ${getCategoryBadgeClass(o.operation_category)}`}>
                        {getCategoryLabel(o.operation_category)}
                      </span>
                    {/if}
                  </td>
                  <td class={`p-2.5 ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>
                    <div>{o.colonia || 'Sin Colonia'}</div>
                    <div class="text-[10px] text-slate-500 font-mono">{o.base_name}</div>
                  </td>
                  <td class="p-2.5 min-w-[205px]" onclick={(e) => e.stopPropagation()}>
                    {#if canManageDrilldownOrders}
                      <SearchableTechSelect
                        items={catalogsStore.technicians}
                        value={o.scheduled_technician_id || ''}
                        emptyLabel="-- Sin Asignar --"
                        allowClear={true}
                        variant="table"
                        commitOnSelect={false}
                        isDarkMode={appSession.isDarkMode}
                        onchange={(newTechId) => ordersStore.promptInlineAssignTechnician(drilldownOrderToWorkOrder(o), newTechId)}
                      />
                      {#if o.jireh_official_tech}
                        <div class="text-[10px] text-slate-500 mt-1 truncate max-w-[190px]" title={`${o.source_system || 'ORIGEN'}: ${o.jireh_official_tech}`}>
                          <span class="font-medium">{o.source_system || 'ORIGEN'}:</span> {formatShortName(o.jireh_official_tech)}
                        </div>
                      {/if}
                      <div class="mt-1 flex items-center justify-between gap-1.5">
                        {#if o.mct_status_code === 'REPROGRAMADA'}
                          <span class="text-[10px] text-purple-400 font-semibold truncate tabular-nums" title={`Cita pactada con cliente: ${formatDate(o.scheduled_date)}`}>
                            Cita: {formatDate(o.scheduled_date)}
                          </span>
                        {:else if o.scheduled_date}
                          <span class={`text-[10px] font-medium truncate tabular-nums ${appSession.isDarkMode ? 'text-emerald-400' : 'text-emerald-700'}`} title={`Fecha programada: ${formatDate(o.scheduled_date)}`}>
                            Prog: {formatDate(o.scheduled_date)}
                          </span>
                        {:else}
                          <span class="text-[10px] text-slate-500">Sin fecha</span>
                        {/if}
                        <button
                          type="button"
                          onclick={(e) => { e.stopPropagation(); ordersStore.openRescheduleModal(drilldownOrderToWorkOrder(o)); }}
                          class={`text-[10px] px-2 py-0.5 rounded-full transition-colors font-medium cursor-pointer flex-shrink-0 ${
                            appSession.isDarkMode
                              ? 'bg-purple-500/14 hover:bg-purple-600 text-purple-300 hover:text-white'
                              : 'bg-purple-50 hover:bg-purple-600 text-purple-700 hover:text-white'
                          }`}
                          title="Reprogramar fecha solicitada por el cliente"
                        >
                          Reprogramar
                        </button>
                      </div>
                    {:else if o.scheduled_technician_name}
                      <span class="text-[#0080FF] font-semibold">{o.scheduled_technician_name}</span>
                      {#if o.scheduled_date}
                        <div class="text-[10px] text-slate-500 font-mono">Prog: {formatDate(o.scheduled_date)}</div>
                      {/if}
                    {:else}
                      <span class="text-amber-500/90 italic text-[11px]">Sin técnico</span>
                    {/if}
                  </td>
                  <td class="p-2.5">
                    <span class={`px-2 py-0.5 rounded text-[10px] font-bold border ${
                      appSession.isDarkMode ? 'bg-slate-800 text-slate-300 border-slate-700' : 'bg-slate-100 text-slate-700 border-slate-300'
                    }`}>
                      {o.mct_status_name || o.jireh_official_status || 'PENDIENTE'}
                    </span>
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
      </div>

      <!-- PIE DE MODAL -->
      <div class={`flex items-center justify-between pt-2 border-t text-xs ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
        <span class="text-slate-400">
          Total de órdenes recuperadas: <strong class={`font-mono ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>{store.filteredDrilldownOrders.length}</strong>
        </span>
        <button
          type="button"
          onclick={closeDrilldownModal}
          class="px-4 py-2 rounded-xl bg-slate-800 hover:bg-slate-700 text-white font-bold transition cursor-pointer"
        >
          Cerrar
        </button>
      </div>
  </ModalShell>
{/if}

<!-- MODAL CRONOLÓGICO DE CLIENTE CON MÚLTIPLES OT (MÁS NUEVA -> MÁS VIEJA) -->
{#if store.selectedRecurrenceCustomer}
  <ModalShell
    zIndexClass="z-50"
    closeOnBackdrop={true}
    closeOnEscape={true}
    onClose={() => store.selectedRecurrenceCustomer = null}
    panelClass={`border rounded-2xl max-w-3xl w-full p-4 sm:p-6 shadow-2xl space-y-4 max-h-[88vh] flex flex-col ${
      appSession.isDarkMode ? 'bg-[#0f172a] border-slate-700 text-slate-100' : 'bg-white border-slate-300 text-slate-900'
    }`}
  >
      <div class={`flex items-start justify-between gap-2 pb-3 border-b ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
        <div class="min-w-0">
          <div class="flex flex-wrap items-center gap-2">
            <span class="font-mono text-sm font-bold text-[#0080FF]">#{store.selectedRecurrenceCustomer.customer_code}</span>
            <h3 class="text-base font-bold">{store.selectedRecurrenceCustomer.customer_name}</h3>
            <span class="px-2 py-0.5 rounded-full text-[11px] font-mono font-bold bg-[#0080FF]/15 text-[#0080FF]">
              {store.selectedRecurrenceCustomer.total_orders} OTs
            </span>
          </div>
          <p class="text-xs text-slate-400 mt-1 tabular-nums">
            Base: {store.selectedRecurrenceCustomer.base_name} · Brecha mínima entre OTs: <strong>{store.selectedRecurrenceCustomer.min_gap_days}d</strong> · Ordenado de la más nueva a la más vieja
          </p>
        </div>
        <button
          type="button"
          onclick={() => store.selectedRecurrenceCustomer = null}
          class="text-slate-400 hover:text-white p-1 rounded-md hover:bg-slate-800 transition cursor-pointer"
          title="Cerrar historial del cliente"
        >
          <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"/></svg>
        </button>
      </div>

      <div class="flex-1 overflow-y-auto space-y-2.5 pr-1 tabular-nums">
        {#each store.selectedRecurrenceCustomer.orders as ord, idx (ord.id)}
          <div class={`p-3.5 rounded-xl border space-y-2 ${
            appSession.isDarkMode ? 'bg-[#080d1a] border-slate-800' : 'bg-slate-50 border-slate-200'
          }`}>
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex flex-wrap items-center gap-2">
                <span class="text-[11px] font-mono text-slate-400 font-semibold">
                  {idx === 0 ? 'Más reciente' : `#${store.selectedRecurrenceCustomer.orders.length - idx}`}
                </span>
                <span
                  class="px-2.5 py-0.5 rounded-full text-[11px] font-semibold"
                  style={getDynamicBadgeStyle(ord.category_color)}
                >
                  {ord.category_label}
                </span>
                <span class="text-xs font-semibold">{ord.order_type}</span>
                {#if ord.source_system}
                  <span data-system-badge="true" class={`px-2 py-0.5 rounded-full text-[10px] font-medium ${getSystemBadgeClass(ord.source_system)}`}>
                    {ord.source_system}
                  </span>
                {/if}
              </div>

              <div class="flex items-center gap-2">
                <span class={`px-2 py-0.5 rounded-full text-[10px] font-semibold ${
                  ord.resolved_tab === 'EJECUTADA'
                    ? 'bg-emerald-500/15 text-emerald-400'
                    : ord.resolved_tab === 'ANULADA'
                      ? 'bg-rose-500/15 text-rose-400'
                      : 'bg-amber-500/15 text-amber-400'
                }`}>
                  {ord.status_label}
                </span>
                <button
                  type="button"
                  onclick={() => {
                    const cust = store.selectedRecurrenceCustomer!;
                    store.selectedRecurrenceCustomer = null;
                    void store.openOrderFromRecurrence(ord.id, cust.customer_code, ord.sequential);
                  }}
                  class="px-2.5 py-1 rounded-full text-[10px] font-semibold bg-[#0080FF]/15 hover:bg-[#0080FF] text-[#0080FF] hover:text-white transition-colors cursor-pointer"
                >
                  Abrir ficha
                </button>
              </div>
            </div>

            {#if ord.days_since_previous !== null || ord.is_catalog_warranty || ord.warranty_audit_status !== 'SIN_REVISAR'}
              {@const modalAuditBadge = store.getWarrantyAuditBadgeMeta(ord.warranty_audit_status, ord.is_catalog_warranty, ord.is_hidden_warranty_suspect)}
              <div class="flex flex-wrap items-center justify-between gap-2 text-[11px]">
                <div class="flex flex-wrap items-center gap-1.5">
                  {#if ord.days_since_previous !== null}
                    <span class={`px-2.5 py-0.5 rounded-full font-semibold ${
                      ord.days_since_previous <= 2
                        ? 'bg-amber-500/15 text-amber-400'
                        : appSession.isDarkMode ? 'bg-slate-800 text-slate-300' : 'bg-white border border-slate-300 text-slate-700'
                    }`}>
                      +{ord.days_since_previous} {ord.days_since_previous === 1 ? 'día' : 'días'} después de {ord.previous_category_label || 'OT previa'}
                      ({ord.anchor_mode === 'POST_CIERRE' ? 'post-cierre' : 'desde registro'})
                    </span>
                  {/if}
                  {#if ord.is_early_post_addition}
                    <span class="px-2 py-0.5 rounded-full text-[10px] font-semibold bg-rose-500/15 text-rose-400">
                      Posible relación post-Adición
                    </span>
                  {/if}
                  {#if modalAuditBadge}
                    <span class={`px-2 py-0.5 rounded-full text-[10px] font-semibold ${modalAuditBadge.cls}`}>
                      {modalAuditBadge.label}
                    </span>
                  {/if}
                </div>

                {#if !appSession.canAuditWarranties}
                  <span class={`text-[10px] italic ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                    Solo lectura
                  </span>
                {:else if ord.is_catalog_warranty}
                  <div class="flex flex-wrap items-center gap-1">
                    <button
                      type="button"
                      disabled={store.updatingWarrantyOrderId === ord.id}
                      onclick={() => store.requestWarrantyAuditAction(ord.id, 'CONFIRMADA', store.selectedRecurrenceCustomer!.customer_code, ord.order_type, ord.warranty_audit_notes)}
                      class="px-2.5 py-1 sm:px-2 sm:py-0.5 rounded text-[10px] font-semibold bg-rose-500/15 hover:bg-rose-600 text-rose-300 hover:text-white transition-colors cursor-pointer"
                    >
                      Sí Garantía
                    </button>
                    <button
                      type="button"
                      disabled={store.updatingWarrantyOrderId === ord.id}
                      onclick={() => store.requestWarrantyAuditAction(ord.id, 'NO_APLICA', store.selectedRecurrenceCustomer!.customer_code, ord.order_type, ord.warranty_audit_notes)}
                      class="px-2.5 py-1 sm:px-2 sm:py-0.5 rounded text-[10px] font-semibold bg-emerald-500/15 hover:bg-emerald-600 text-emerald-300 hover:text-white transition-colors cursor-pointer"
                    >
                      No Aplica
                    </button>
                  </div>
                {:else if ord.is_hidden_warranty_suspect || ord.warranty_audit_status !== 'SIN_REVISAR'}
                  <div class="flex flex-wrap items-center gap-1">
                    <button
                      type="button"
                      disabled={store.updatingWarrantyOrderId === ord.id}
                      onclick={() => store.requestWarrantyAuditAction(ord.id, 'GARANTIA_OCULTA', store.selectedRecurrenceCustomer!.customer_code, ord.order_type, ord.warranty_audit_notes)}
                      class="px-2.5 py-1 sm:px-2 sm:py-0.5 rounded text-[10px] font-semibold bg-fuchsia-500/15 hover:bg-fuchsia-600 text-fuchsia-300 hover:text-white transition-colors cursor-pointer"
                    >
                      Es Garantía Oculta
                    </button>
                    <button
                      type="button"
                      disabled={store.updatingWarrantyOrderId === ord.id}
                      onclick={() => store.requestWarrantyAuditAction(ord.id, 'DESCARTADA_SOSPECHA', store.selectedRecurrenceCustomer!.customer_code, ord.order_type, ord.warranty_audit_notes)}
                      class="px-2.5 py-1 sm:px-2 sm:py-0.5 rounded text-[10px] font-semibold bg-slate-700/70 hover:bg-emerald-600 text-slate-300 hover:text-white transition-colors cursor-pointer"
                    >
                      No es Garantía
                    </button>
                  </div>
                {/if}
              </div>
            {/if}

            {#if ord.warranty_audit_notes}
              <div class="text-[11px] px-2.5 py-1 rounded bg-sky-500/10 border border-sky-500/20 text-sky-300">
                Nota auditoría: {ord.warranty_audit_notes}
              </div>
            {/if}

            <div class="grid grid-cols-1 sm:grid-cols-3 gap-2 text-[11px] text-slate-400">
              <div>Fecha orden: <strong class={`font-mono ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>{formatDate(ord.order_date)}</strong></div>
              <div>Ticket: <strong class="font-mono">{ord.sequential || '—'}</strong></div>
              <div>Técnico: <strong>{ord.tech_name || 'Sin asignar'}</strong></div>
            </div>

            {#if ord.completed_at || ord.colonia}
              <div class="flex flex-wrap gap-3 text-[11px] text-slate-400">
                {#if ord.completed_at}
                  <span>Fin origen: <strong class="font-mono text-emerald-400">{formatDate(ord.completed_at)}</strong></span>
                {/if}
                {#if ord.colonia}
                  <span>Ubicación: {ord.colonia}{ord.sector_name ? ` (${ord.sector_name})` : ''}</span>
                {/if}
              </div>
            {/if}

            {#if ord.notes_summary}
              <div class={`text-[11px] px-2.5 py-1.5 rounded-md ${
                appSession.isDarkMode ? 'bg-[#060a14] text-slate-300' : 'bg-white border border-slate-200 text-slate-700'
              }`}>
                {ord.notes_summary}
              </div>
            {/if}
          </div>
        {/each}
      </div>

      <div class={`flex items-center justify-end pt-2 border-t ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
        <button
          type="button"
          onclick={() => store.selectedRecurrenceCustomer = null}
          class="px-4 py-2 rounded-xl bg-slate-800 hover:bg-slate-700 text-white text-xs font-bold transition cursor-pointer"
        >
          Cerrar
        </button>
      </div>
  </ModalShell>
{/if}

<!-- MODAL COMPARATIVO POR CLIENTE PARA AUDITORÍA DE GARANTÍAS -->
{#if store.selectedWarrantyCase}
  {@const caseStatus = store.getWarrantyCaseStatusMeta(store.selectedWarrantyCase)}
  {@const policySummary = store.recurrenceData?.warranty_audit?.policy}
  {@const inPeriodCount = store.selectedWarrantyCase.orders.filter(o => o.period_relation === 'IN_PERIOD').length}
  {@const continuationCount = store.selectedWarrantyCase.orders.filter(o => o.period_relation === 'POST_CONTINUATION').length}
  {@const prevRefCount = store.selectedWarrantyCase.orders.filter(o => o.period_relation === 'PREV_REFERENCE').length}
  <ModalShell
    zIndexClass="z-50"
    backdropClass="fixed inset-0 z-50 flex items-center justify-center p-3 sm:p-5 bg-black/75 backdrop-blur-xs"
    closeOnBackdrop={true}
    closeOnEscape={true}
    onClose={() => store.selectedWarrantyCase = null}
    panelClass={`relative z-10 w-full max-w-5xl max-h-[92vh] rounded-2xl border shadow-2xl flex flex-col overflow-hidden ${appSession.isDarkMode ? 'bg-slate-900 border-slate-700/80 text-slate-100' : 'bg-white border-slate-200 text-slate-900'}`}
  >
      <!-- Cabecera fija del caso del cliente -->
      <div class={`px-4 sm:px-5 py-3.5 sm:py-4 border-b flex flex-wrap items-start justify-between gap-3 ${appSession.isDarkMode ? 'bg-slate-950/60 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
        <div class="space-y-1.5 min-w-0 flex-1">
          <div class="flex flex-wrap items-center gap-2">
            <span class="px-2 py-0.5 rounded-md text-xs font-mono font-bold bg-indigo-500/15 text-indigo-400 border border-indigo-500/30">
              #{store.selectedWarrantyCase.customer_code}
            </span>
            <h3 class="text-base sm:text-lg font-extrabold tracking-tight truncate">
              {store.selectedWarrantyCase.customer_name}
            </h3>
            {#if store.selectedWarrantyCase.base_name}
              <span class={`px-2 py-0.5 rounded-md text-[11px] font-semibold border ${appSession.isDarkMode ? 'bg-slate-800 border-slate-700 text-slate-300' : 'bg-slate-100 border-slate-300 text-slate-700'}`}>
                Base: {store.selectedWarrantyCase.base_name}
              </span>
            {/if}
            <span class={`px-2.5 py-0.5 rounded-full text-[11px] font-bold border ${caseStatus.cls}`}>
              {caseStatus.label}
            </span>
          </div>
          <div class="flex flex-wrap items-center gap-2 text-xs">
            <span class={appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}>
              Total en vista: <strong class={appSession.isDarkMode ? 'text-slate-200' : 'text-slate-900'}>{store.selectedWarrantyCase.total_case_orders} OTs</strong>
            </span>
            <span class={`px-2 py-0.5 rounded-md text-[11px] font-semibold ${appSession.isDarkMode ? 'bg-slate-800/90 text-slate-300' : 'bg-slate-200/70 text-slate-700'}`}>
              {inPeriodCount} en período
            </span>
            {#if continuationCount > 0}
              <span class="px-2 py-0.5 rounded-md text-[11px] font-semibold bg-cyan-500/15 text-cyan-400 border border-cyan-500/30">
                +{continuationCount} {continuationCount === 1 ? 'continuación' : 'continuaciones'} en ventana
              </span>
            {/if}
            {#if prevRefCount > 0}
              <span class="px-2 py-0.5 rounded-md text-[11px] font-semibold bg-violet-500/15 text-violet-400 border border-violet-500/30">
                {prevRefCount} {prevRefCount === 1 ? 'referencia previa ejecutada' : 'referencias previas ejecutadas'}
              </span>
            {/if}
            {#if store.selectedWarrantyCase.pending_count > 0}
              <span class="px-2 py-0.5 rounded-md text-[11px] font-bold bg-amber-500/15 text-amber-400 border border-amber-500/30">
                {store.selectedWarrantyCase.pending_count} por auditar
              </span>
            {/if}
          </div>
        </div>
        <button
          type="button"
          onclick={() => store.selectedWarrantyCase = null}
          class={`w-8 h-8 rounded-lg flex items-center justify-center text-sm font-bold border transition cursor-pointer ${appSession.isDarkMode ? 'border-slate-700 bg-slate-800 hover:bg-slate-700 text-slate-300' : 'border-slate-300 bg-white hover:bg-slate-100 text-slate-700'}`}
          aria-label="Cerrar comparativa de garantías"
        >
          ✕
        </button>
      </div>

      <!-- Barra informativa de reglas activas -->
      <div class={`px-5 py-2.5 border-b text-[11px] flex flex-wrap items-center justify-between gap-2 ${appSession.isDarkMode ? 'bg-indigo-950/20 border-slate-800 text-slate-300' : 'bg-indigo-50/70 border-indigo-100 text-slate-700'}`}>
        <div class="flex flex-wrap items-center gap-2">
          <span class="font-bold text-indigo-400">Comparativa cronológica (más reciente → más antigua):</span>
          <span>Revisa fechas de registro y ejecución, regla aplicada, técnico/contratista y comentarios antes de aprobar o descartar.</span>
        </div>
        {#if policySummary}
          <span class={`px-2 py-0.5 rounded-md font-semibold border ${appSession.isDarkMode ? 'bg-slate-900 border-slate-700 text-indigo-300' : 'bg-white border-indigo-200 text-indigo-700'}`}>
            Política: {policySummary.default_warranty_days}d · Ancla: {policySummary.use_execution_date_anchor ? 'Fecha ejecución OT previa' : 'Fecha registro OT previa'} · {policySummary.active_rules_count} reglas
          </span>
        {/if}
      </div>

      <!-- Lista comparativa scrolleable de OTs del cliente -->
      <div class="flex-1 overflow-y-auto p-4 sm:p-5 space-y-3">
        {#each store.selectedWarrantyCase.orders as ord, idx (ord.id)}
          {@const prevOrd = ord.previous_order_id ? store.selectedWarrantyCase.orders.find(p => p.id === ord.previous_order_id) : null}
          {@const auditBadge = store.getWarrantyAuditBadgeMeta(ord.warranty_audit_status, ord.is_catalog_warranty, ord.is_hidden_warranty_suspect)}
          {@const isPrevRef = ord.period_relation === 'PREV_REFERENCE'}
          {@const isContinuation = ord.period_relation === 'POST_CONTINUATION'}
          {@const isAnulada = ord.resolved_tab === 'ANULADA'}
          <div class={`rounded-xl border p-4 space-y-3 transition ${
            isPrevRef
              ? (appSession.isDarkMode ? 'bg-slate-950/60 border-violet-500/35' : 'bg-violet-50/40 border-violet-200')
              : ord.warranty_audit_status === 'CONFIRMADA' || ord.warranty_audit_status === 'GARANTIA_OCULTA'
                ? (appSession.isDarkMode ? 'bg-indigo-950/25 border-indigo-500/40' : 'bg-indigo-50/50 border-indigo-200')
                : ord.warranty_audit_status === 'NO_APLICA' || ord.warranty_audit_status === 'DESCARTADA_SOSPECHA'
                  ? (appSession.isDarkMode ? 'bg-emerald-950/20 border-emerald-500/35' : 'bg-emerald-50/40 border-emerald-200')
                  : (ord.is_catalog_warranty || ord.is_hidden_warranty_suspect) && !isAnulada
                    ? (appSession.isDarkMode ? 'bg-amber-950/20 border-amber-500/40' : 'bg-amber-50/50 border-amber-300')
                    : (appSession.isDarkMode ? 'bg-slate-800/45 border-slate-700/80' : 'bg-slate-50/80 border-slate-200')
          }`}>
            <!-- Encabezado de la OT -->
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex flex-wrap items-center gap-2">
                <span class={`w-6 h-6 rounded-full flex items-center justify-center text-[11px] font-bold ${appSession.isDarkMode ? 'bg-slate-800 text-slate-300 border border-slate-700' : 'bg-white text-slate-700 border border-slate-300'}`}>
                  #{idx + 1}
                </span>
                <span class="font-mono text-xs font-bold text-indigo-400">
                  Ticket #{ord.sequential}
                </span>
                <span class={`px-2 py-0.5 rounded-md text-[10px] font-bold uppercase ${getSystemBadgeClass(ord.source_system)}`}>
                  {ord.source_system}
                </span>
                {#if ord.category_label}
                  <span
                    class="px-2 py-0.5 rounded-md text-[11px] font-bold border"
                    style={getDynamicBadgeStyle(ord.category_color)}
                  >
                    {ord.category_label}
                  </span>
                {:else}
                  <span class={`px-2 py-0.5 rounded-md text-[11px] font-semibold border ${appSession.isDarkMode ? 'bg-slate-800 border-slate-700 text-slate-300' : 'bg-slate-200 border-slate-300 text-slate-700'}`}>
                    {ord.order_type}
                  </span>
                {/if}
                <span class={`px-2 py-0.5 rounded-md text-[10px] font-bold uppercase border ${
                  isAnulada
                    ? 'bg-rose-500/15 text-rose-400 border-rose-500/30'
                    : ord.resolved_tab === 'EJECUTADA'
                      ? 'bg-emerald-500/15 text-emerald-400 border-emerald-500/30'
                      : (appSession.isDarkMode ? 'bg-slate-800 text-slate-300 border-slate-700' : 'bg-slate-100 text-slate-700 border-slate-300')
                }`}>
                  {ord.status_label || ord.resolved_tab}
                </span>
              </div>

              <div class="flex flex-wrap items-center gap-1.5">
                {#if isPrevRef}
                  <span class="px-2 py-0.5 rounded-full text-[10px] font-bold bg-violet-500/15 text-violet-400 border border-violet-500/35">
                    Referencia previa ejecutada (fuera de período)
                  </span>
                {:else if isContinuation}
                  <span class="px-2 py-0.5 rounded-full text-[10px] font-bold bg-cyan-500/15 text-cyan-400 border border-cyan-500/35">
                    Continuación en ventana
                  </span>
                {:else}
                  <span class={`px-2 py-0.5 rounded-full text-[10px] font-semibold border ${appSession.isDarkMode ? 'bg-slate-800/80 text-slate-300 border-slate-700' : 'bg-white text-slate-600 border-slate-300'}`}>
                    En período filtrado
                  </span>
                {/if}
                {#if !isPrevRef && auditBadge}
                  <span class={`px-2.5 py-0.5 rounded-full text-[11px] font-bold border ${auditBadge.cls}`}>
                    {auditBadge.label}
                  </span>
                {/if}
              </div>
            </div>

            <!-- Vínculo comparativo con OT previa -->
            {#if ord.days_since_previous !== null && ord.days_since_previous !== undefined}
              <div class={`rounded-lg px-3 py-2 border text-xs flex flex-wrap items-center justify-between gap-2 ${
                ord.matched_rule_label || ord.is_hidden_warranty_suspect || ord.is_early_post_addition
                  ? (appSession.isDarkMode ? 'bg-amber-500/10 border-amber-500/30 text-amber-200' : 'bg-amber-50 border-amber-200 text-amber-900')
                  : (appSession.isDarkMode ? 'bg-slate-900/70 border-slate-700/70 text-slate-300' : 'bg-white border-slate-200 text-slate-700')
              }`}>
                <div class="flex flex-wrap items-center gap-2">
                  <span class="font-bold">
                    ↳ +{ord.days_since_previous}d {ord.anchor_mode === 'POST_CIERRE' ? 'post-ejecución' : 'desde registro'}
                  </span>
                  {#if ord.matched_rule_label}
                    <span class="px-2 py-0.5 rounded-md text-[11px] font-bold bg-indigo-500/20 text-indigo-300 border border-indigo-500/35">
                      Esquema: {ord.matched_rule_label}{ord.matched_rule_max_days ? ` (≤ ${ord.matched_rule_max_days}d)` : ''}
                    </span>
                  {:else if ord.previous_category_label}
                    <span class="text-[11px] opacity-90">
                      respecto a {ord.previous_category_label}
                    </span>
                  {/if}
                  {#if ord.is_early_post_addition}
                    <span class="px-2 py-0.5 rounded-md text-[10px] font-bold bg-rose-500/20 text-rose-300 border border-rose-500/35">
                      Alerta temprana post-adición
                    </span>
                  {/if}
                </div>
                {#if prevOrd}
                  <span class="text-[11px] font-medium opacity-90">
                    Comparada vs #{prevOrd.sequential} ({prevOrd.category_label || prevOrd.order_type} · {prevOrd.completed_at ? `Ejec: ${formatDate(prevOrd.completed_at)}` : `Reg: ${formatDate(prevOrd.origin_registered_at || prevOrd.order_date)}`})
                  </span>
                {/if}
              </div>
            {/if}

            <!-- Fechas, técnico, contratista y datos operativos -->
            <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-2.5 text-xs">
              <div class={`rounded-lg px-2.5 py-2 border ${appSession.isDarkMode ? 'bg-slate-900/60 border-slate-800' : 'bg-white border-slate-200'}`}>
                <div class={`text-[10px] uppercase font-bold tracking-wider ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Fecha registro</div>
                <div class="font-semibold mt-0.5">{formatDate(ord.origin_registered_at || ord.order_date)}</div>
              </div>
              <div class={`rounded-lg px-2.5 py-2 border ${appSession.isDarkMode ? 'bg-slate-900/60 border-slate-800' : 'bg-white border-slate-200'}`}>
                <div class={`text-[10px] uppercase font-bold tracking-wider ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Fecha ejecución (ancla)</div>
                <div class={`font-semibold mt-0.5 ${ord.completed_at ? 'text-emerald-400' : (appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500')}`}>
                  {ord.completed_at ? formatDate(ord.completed_at) : 'Sin cierre en origen'}
                </div>
              </div>
              <div class={`rounded-lg px-2.5 py-2 border ${appSession.isDarkMode ? 'bg-slate-900/60 border-slate-800' : 'bg-white border-slate-200'}`}>
                <div class={`text-[10px] uppercase font-bold tracking-wider ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Técnico / Proveedor</div>
                <div class="font-semibold mt-0.5 truncate" title={`${ord.tech_name || 'Sin técnico'}${ord.contractor_name ? ' · ' + ord.contractor_name : ''}`}>
                  {ord.tech_name || 'Sin técnico asignado'}
                </div>
                {#if ord.contractor_name}
                  <div class={`text-[11px] truncate ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>{ord.contractor_name}</div>
                {/if}
              </div>
              <div class={`rounded-lg px-2.5 py-2 border ${appSession.isDarkMode ? 'bg-slate-900/60 border-slate-800' : 'bg-white border-slate-200'}`}>
                <div class={`text-[10px] uppercase font-bold tracking-wider ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Tipo sistema / Ubicación</div>
                <div class="font-semibold mt-0.5 truncate" title={ord.order_type}>{ord.order_type}</div>
                <div class={`text-[11px] truncate ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                  {[ord.base_name, ord.sector_name, ord.colonia].filter(Boolean).join(' · ') || 'Sin ubicación'}
                </div>
              </div>
            </div>

            <!-- Comentarios completos de la OT -->
            <div class={`rounded-lg px-3 py-2.5 border text-xs space-y-1 ${appSession.isDarkMode ? 'bg-slate-950/60 border-slate-800' : 'bg-white border-slate-200'}`}>
              <div class={`text-[10px] uppercase font-bold tracking-wider ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                Observaciones y comentarios en OT
              </div>
              <p class={`whitespace-pre-wrap leading-relaxed ${ord.notes_summary ? (appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800') : (appSession.isDarkMode ? 'text-slate-500 italic' : 'text-slate-400 italic')}`}>
                {ord.notes_summary || 'Sin comentarios registrados en la orden.'}
              </p>
              {#if ord.warranty_audit_notes}
                <div class={`mt-2 pt-2 border-t text-[11px] ${appSession.isDarkMode ? 'border-slate-800 text-indigo-300' : 'border-slate-200 text-indigo-700'}`}>
                  <strong>Nota de auditoría:</strong> {ord.warranty_audit_notes}
                </div>
              {/if}
            </div>

            <!-- Pie de acciones por OT dentro del modal -->
            <div class="flex flex-wrap items-center justify-between gap-2 pt-1">
              <button
                type="button"
                onclick={() => store.openOrderFromRecurrence(ord.id, store.selectedWarrantyCase!.customer_code, ord.sequential)}
                class={`px-3 py-1.5 rounded-lg text-xs font-bold border transition cursor-pointer ${appSession.isDarkMode ? 'border-slate-700 bg-slate-900 hover:bg-slate-800 text-sky-400' : 'border-slate-300 bg-white hover:bg-slate-100 text-sky-700'}`}
              >
                Ver ficha completa →
              </button>

              {#if isPrevRef}
                <span class={`text-[11px] italic ${appSession.isDarkMode ? 'text-violet-300/80' : 'text-violet-700'}`}>
                  Solo lectura: orden ancla de referencia fuera del mes filtrado
                </span>
              {:else if isAnulada}
                <span class={`text-[11px] italic ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                  Orden anulada (no auditable como garantía)
                </span>
              {:else if !appSession.canAuditWarranties}
                <span class={`text-[11px] italic ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                  Solo lectura (requiere gestión de órdenes y autorización de garantías)
                </span>
              {:else}
                <div class="flex flex-wrap items-center gap-1.5">
                  {#if ord.is_catalog_warranty}
                    <button
                      type="button"
                      disabled={store.updatingWarrantyOrderId === ord.id}
                      onclick={() => store.requestWarrantyAuditAction(ord.id, 'CONFIRMADA', store.selectedWarrantyCase!.customer_code, ord.category_label || ord.order_type, ord.warranty_audit_notes || '')}
                      class={`px-3 py-1.5 rounded-lg text-xs font-bold border transition cursor-pointer disabled:opacity-50 ${
                        ord.warranty_audit_status === 'CONFIRMADA'
                          ? 'bg-indigo-600 text-white border-indigo-500'
                          : (appSession.isDarkMode ? 'bg-indigo-500/15 hover:bg-indigo-500/25 text-indigo-300 border-indigo-500/35' : 'bg-indigo-50 hover:bg-indigo-100 text-indigo-700 border-indigo-300')
                      }`}
                    >
                      ✓ Sí es Garantía
                    </button>
                    <button
                      type="button"
                      disabled={store.updatingWarrantyOrderId === ord.id}
                      onclick={() => store.requestWarrantyAuditAction(ord.id, 'NO_APLICA', store.selectedWarrantyCase!.customer_code, ord.category_label || ord.order_type, ord.warranty_audit_notes || '')}
                      class={`px-3 py-1.5 rounded-lg text-xs font-bold border transition cursor-pointer disabled:opacity-50 ${
                        ord.warranty_audit_status === 'NO_APLICA'
                          ? 'bg-emerald-600 text-white border-emerald-500'
                          : (appSession.isDarkMode ? 'bg-emerald-500/15 hover:bg-emerald-500/25 text-emerald-300 border-emerald-500/35' : 'bg-emerald-50 hover:bg-emerald-100 text-emerald-700 border-emerald-300')
                      }`}
                    >
                      ✕ No aplica
                    </button>
                  {:else}
                    <button
                      type="button"
                      disabled={store.updatingWarrantyOrderId === ord.id}
                      onclick={() => store.requestWarrantyAuditAction(ord.id, 'GARANTIA_OCULTA', store.selectedWarrantyCase!.customer_code, ord.category_label || ord.order_type, ord.warranty_audit_notes || '')}
                      class={`px-3 py-1.5 rounded-lg text-xs font-bold border transition cursor-pointer disabled:opacity-50 ${
                        ord.warranty_audit_status === 'GARANTIA_OCULTA'
                          ? 'bg-purple-600 text-white border-purple-500'
                          : (appSession.isDarkMode ? 'bg-purple-500/15 hover:bg-purple-500/25 text-purple-300 border-purple-500/35' : 'bg-purple-50 hover:bg-purple-100 text-purple-700 border-purple-300')
                      }`}
                    >
                      ✓ Es Garantía Oculta
                    </button>
                    <button
                      type="button"
                      disabled={store.updatingWarrantyOrderId === ord.id}
                      onclick={() => store.requestWarrantyAuditAction(ord.id, 'DESCARTADA_SOSPECHA', store.selectedWarrantyCase!.customer_code, ord.category_label || ord.order_type, ord.warranty_audit_notes || '')}
                      class={`px-3 py-1.5 rounded-lg text-xs font-bold border transition cursor-pointer disabled:opacity-50 ${
                        ord.warranty_audit_status === 'DESCARTADA_SOSPECHA'
                          ? 'bg-emerald-600 text-white border-emerald-500'
                          : (appSession.isDarkMode ? 'bg-slate-800 hover:bg-slate-700 text-slate-200 border-slate-600' : 'bg-white hover:bg-slate-100 text-slate-700 border-slate-300')
                      }`}
                    >
                      ✕ No es Garantía
                    </button>
                  {/if}
                  {#if ord.warranty_audit_status !== 'SIN_REVISAR'}
                    <button
                      type="button"
                      disabled={store.updatingWarrantyOrderId === ord.id}
                      title="Restablecer a Sin Revisar"
                      onclick={() => store.requestWarrantyAuditAction(ord.id, 'SIN_REVISAR', store.selectedWarrantyCase!.customer_code, ord.category_label || ord.order_type, ord.warranty_audit_notes || '')}
                      class={`px-2.5 py-1.5 rounded-lg text-xs font-bold border transition cursor-pointer disabled:opacity-50 ${appSession.isDarkMode ? 'bg-slate-900 hover:bg-slate-800 text-slate-300 border-slate-700' : 'bg-white hover:bg-slate-100 text-slate-700 border-slate-300'}`}
                    >
                      ↺
                    </button>
                  {/if}
                </div>
              {/if}
            </div>
          </div>
        {/each}
      </div>

      <!-- Pie fijo del modal -->
      <div class={`px-4 sm:px-5 py-3 border-t flex flex-wrap items-center justify-between gap-2.5 sm:gap-3 ${appSession.isDarkMode ? 'bg-slate-950/60 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
        <span class={`text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
          Cada aprobación o descarte actualiza de inmediato las métricas netas del proveedor y del técnico.
        </span>
        <button
          type="button"
          onclick={() => store.selectedWarrantyCase = null}
          class="px-4 py-2 rounded-xl bg-slate-800 hover:bg-slate-700 text-white text-xs font-bold transition cursor-pointer"
        >
          Cerrar
        </button>
      </div>
  </ModalShell>
{/if}

<!-- MODAL COMPACTO DE MOTIVO PARA AUDITORÍA DE GARANTÍA -->
{#if store.warrantyNoteModal}
  <ModalShell
    zIndexClass="z-[60]"
    backdropClass="fixed inset-0 z-[60] flex items-center justify-center p-4 bg-black/75 backdrop-blur-sm animate-in fade-in duration-150"
    closeOnBackdrop={true}
    closeOnEscape={true}
    onClose={() => { appSession.clearConflictReview('warranty'); store.warrantyNoteModal = null; }}
  >
    <form
      onsubmit={(e) => {
        e.preventDefault();
        if (store.warrantyNoteModal && !appSession.isScopeConflictBlocked('warranty')) {
          void store.commitWarrantyAudit(store.warrantyNoteModal.orderId, store.warrantyNoteModal.auditStatus, store.warrantyNoteModal.notes);
        }
      }}
      class={`border rounded-xl max-w-md w-full p-5 shadow-2xl space-y-3.5 ${
        appSession.isDarkMode ? 'bg-[#0f172a] border-slate-700 text-slate-100' : 'bg-white border-slate-300 text-slate-900'
      }`}
    >
      <div>
        <h4 class="text-sm font-bold">{store.warrantyNoteModal.title}</h4>
        <p class="text-xs text-slate-400 mt-1">{store.warrantyNoteModal.subtitle}</p>
      </div>
      <div>
        <label for="warranty-audit-note-input" class="block text-[11px] font-semibold text-slate-400 mb-1">
          Observación / Sustento operativo (opcional)
        </label>
        <input
          id="warranty-audit-note-input"
          type="text"
          bind:value={store.warrantyNoteModal.notes}
          placeholder={store.warrantyNoteModal.placeholder}
          class={`w-full px-3 py-2 text-xs rounded-lg border focus:outline-none focus:border-[#0080FF] ${
            appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-900'
          }`}
        />
      </div>
      <ConflictReviewBanner scope="warranty" forceDark={false} />
      <div class="flex items-center justify-end gap-2 pt-1">
        <button
          type="button"
          onclick={() => { appSession.clearConflictReview('warranty'); store.warrantyNoteModal = null; }}
          class={`px-3 py-1.5 rounded-lg text-xs font-medium cursor-pointer ${
            appSession.isDarkMode ? 'bg-slate-800 hover:bg-slate-700 text-slate-300' : 'bg-slate-100 hover:bg-slate-200 text-slate-700'
          }`}
        >
          Cancelar
        </button>
        <button
          type="submit"
          disabled={Boolean(store.updatingWarrantyOrderId) || appSession.isScopeConflictBlocked('warranty')}
          class="px-4 py-1.5 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] text-white text-xs font-semibold cursor-pointer disabled:opacity-50"
        >
          {store.updatingWarrantyOrderId ? 'Guardando...' : 'Confirmar clasificación'}
        </button>
      </div>
    </form>
  </ModalShell>
{/if}

<!-- MODAL: DETALLE DIARIO DE PRODUCTIVIDAD Y RUTA POR TÉCNICO JANTRAR -->
{#if store.techDayModalData}
  <ModalShell
    zIndexClass="z-50"
    panelClass="bg-[#0f172a] border border-slate-700/80 rounded-2xl max-w-4xl w-full max-h-[90vh] flex flex-col shadow-2xl overflow-hidden animate-in zoom-in-95 duration-150"
  >
      <!-- Header -->
      <div class="px-4 sm:px-6 py-3 sm:py-4 bg-[#090e1a] border-b border-slate-800 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
        <div class="flex items-start gap-3 min-w-0 flex-1">
          <div class="w-10 h-10 rounded-xl bg-blue-500/15 text-[#0080FF] border border-blue-500/30 flex items-center justify-center flex-shrink-0">
            <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M16 7a4 4 0 11-8 0 4 4 0 018 0zM12 14a7 7 0 00-7 7h14a7 7 0 00-7-7z"/></svg>
          </div>
          <div class="min-w-0 flex-1">
            <div class="flex items-start justify-between gap-2">
              <div class="flex flex-wrap items-center gap-2 min-w-0">
                <h3 class="text-base font-bold text-white tracking-tight">
                  {store.techDayModalData.full_name}
                </h3>
                {#if store.techDayModalData.code}
                  <span class="px-2 py-0.5 rounded bg-slate-800 border border-slate-700 text-[10px] font-mono text-slate-300">
                    {store.techDayModalData.code}
                  </span>
                {/if}
              </div>
              <button
                type="button"
                onclick={() => { store.techDayModalData = null; store.techDayModalCell = null; store.confirmDiscardRouteId = null; }}
                class="sm:hidden p-1.5 rounded-xl text-slate-400 hover:text-white hover:bg-slate-800 transition cursor-pointer shrink-0"
                title="Cerrar detalle"
              >
                <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"/></svg>
              </button>
            </div>
            <p class="text-xs text-slate-400 mt-0.5">
              {store.techDayModalData.contractor_name} · {store.techDayModalData.base_name} · <strong class="text-slate-200">{store.techDayModalData.title_date}</strong>
            </p>
          </div>
        </div>

        <div class="flex flex-wrap items-center gap-2 self-start sm:self-center">
          <span class="px-2.5 py-1 rounded-lg bg-emerald-500/15 border border-emerald-500/30 text-emerald-300 text-xs font-bold">
            {store.techDayModalData.total_executed} Ejecutadas
          </span>
          <span class="px-2.5 py-1 rounded-lg bg-blue-500/15 border border-blue-500/30 text-[#0080FF] text-xs font-bold">
            {store.techDayModalData.total_route} en Ruta
          </span>
          <button
            type="button"
            onclick={() => { store.techDayModalData = null; store.techDayModalCell = null; store.confirmDiscardRouteId = null; }}
            class="hidden sm:inline-flex p-2 rounded-xl text-slate-400 hover:text-white hover:bg-slate-800 transition cursor-pointer"
            title="Cerrar detalle"
          >
            <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"/></svg>
          </button>
        </div>
      </div>

      {#if store.techDayModalCell && store.techDayModalCell.contract_limit}
        <div class={`px-4 sm:px-6 py-3 border-b text-xs ${
          store.techDayModalCell.can_justify_shortage
            ? (store.techDayModalCell.shortage_justified
                ? 'bg-blue-950/25 border-[#0080FF]/35'
                : 'bg-amber-950/25 border-amber-500/30')
            : 'bg-emerald-950/20 border-emerald-500/25'
        }`}>
          <div class="flex flex-col lg:flex-row lg:items-center justify-between gap-3">
            <div class="space-y-1">
              <div class="flex flex-wrap items-center gap-2">
                <span class="font-bold text-white">
                  Evaluación de Meta del Día{store.techDayModalCell.day_role_name ? ` (${store.techDayModalCell.day_role_name})` : ''}:
                </span>
                <span class="px-2 py-0.5 rounded bg-slate-800 border border-slate-700 font-mono text-[11px] text-slate-200">
                  Computables en Cupo: {store.techDayModalCell.counted_route_count ?? store.techDayModalCell.route_total_count} / Meta Contrato: {store.techDayModalCell.contract_limit}
                  {#if store.techDayModalCell.exempt_count && store.techDayModalCell.exempt_count > 0}
                    · +{store.techDayModalCell.exempt_count} Garantía exenta
                  {/if}
                </span>
                {#if store.techDayModalCell.shortage_justified}
                  <span class="px-2 py-0.5 rounded bg-[#0080FF]/20 border border-[#0080FF]/40 text-sky-300 font-bold text-[11px]">
                    Baja Demanda Justificada (Meta Ajustada: {store.techDayModalCell.effective_target})
                  </span>
                {:else if store.techDayModalCell.can_justify_shortage}
                  <span class="px-2 py-0.5 rounded bg-amber-500/20 border border-amber-500/40 text-amber-200 font-bold text-[11px]">
                    Bajo Meta ({store.techDayModalCell.counted_route_count ?? store.techDayModalCell.route_total_count} &lt; {store.techDayModalCell.contract_limit}) — Pendiente de Revisión MCT
                  </span>
                {:else}
                  <span class="px-2 py-0.5 rounded bg-emerald-500/20 border border-emerald-500/40 text-emerald-300 font-bold text-[11px]">
                    Cupo Contractual Completo ({store.techDayModalCell.counted_route_count ?? store.techDayModalCell.route_total_count}/{store.techDayModalCell.contract_limit})
                  </span>
                {/if}
              </div>

              {#if store.techDayModalCell.shortage_justified && store.techDayModalCell.shortage_justification_note}
                <p class="text-[11px] text-sky-200/90">
                  Motivo autorizado: <strong>{store.techDayModalCell.shortage_justification_note}</strong>
                </p>
              {:else if store.techDayModalCell.can_justify_shortage}
                <p class="text-[11px] text-amber-200/80">
                  Este técnico no recibió suficientes órdenes computables hasta completar {store.techDayModalCell.contract_limit} en el día. Si se debió a falta de trabajo en bandeja, autoriza la justificación para evaluar su cumplimiento sobre {store.techDayModalCell.counted_route_count ?? store.techDayModalCell.route_total_count}.
                </p>
              {/if}
            </div>

            {#if store.techDayModalCell.can_justify_shortage}
              <div class="flex flex-col sm:flex-row items-stretch sm:items-center gap-2 flex-shrink-0">
                {#if store.techDayModalCell.shortage_justified}
                  <button
                    type="button"
                    disabled={store.isSavingShortageJustification}
                    onclick={() => store.handleToggleShortageJustification(false)}
                    class="px-3 py-1.5 rounded-xl bg-rose-600/20 hover:bg-rose-600/35 border border-rose-500/40 text-rose-200 font-bold text-[11px] transition cursor-pointer disabled:opacity-50"
                  >
                    {store.isSavingShortageJustification ? 'Procesando...' : 'Rechazar / Revocar Justificación'}
                  </button>
                {:else}
                  <input
                    type="text"
                    bind:value={store.shortageJustificationNote}
                    placeholder="Motivo (ej: Solo había 3 OTs en bandeja)..."
                    class="bg-[#060a14] border border-slate-700 rounded-xl px-3 py-1.5 text-[11px] text-white placeholder-slate-500 focus:outline-none focus:border-[#0080FF] sm:w-64"
                  />
                  <button
                    type="button"
                    disabled={store.isSavingShortageJustification}
                    onclick={() => store.handleToggleShortageJustification(true)}
                    class="px-3.5 py-1.5 rounded-xl bg-[#0080FF] hover:bg-[#0070E0] text-white font-bold text-[11px] transition shadow-sm cursor-pointer disabled:opacity-50 whitespace-nowrap"
                  >
                    {store.isSavingShortageJustification ? 'Guardando...' : `Justificar Baja Carga (Meta = ${store.techDayModalCell.counted_route_count ?? store.techDayModalCell.route_total_count})`}
                  </button>
                {/if}
              </div>
            {/if}
          </div>
        </div>
      {/if}

      <!-- Barra de filtros interna -->
      <div class="px-4 sm:px-6 py-3 bg-[#0b1120] border-b border-slate-800/80 flex flex-col md:flex-row md:items-center justify-between gap-2.5">
        <div class="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            onclick={() => store.techDayStatusFilter = 'ALL'}
            class={`px-2.5 py-1 rounded-lg text-[11px] font-bold transition cursor-pointer ${
              store.techDayStatusFilter === 'ALL'
                ? 'bg-[#0080FF] text-white'
                : 'bg-slate-900 text-slate-400 hover:text-white border border-slate-800'
            }`}
          >
            Todas ({store.techDayOrders.length})
          </button>
          <button
            type="button"
            onclick={() => store.techDayStatusFilter = 'EJECUTADA'}
            class={`px-2.5 py-1 rounded-lg text-[11px] font-bold transition cursor-pointer ${
              store.techDayStatusFilter === 'EJECUTADA'
                ? 'bg-emerald-600 text-white'
                : 'bg-slate-900 text-emerald-400/80 hover:text-emerald-300 border border-slate-800'
            }`}
          >
            Ejecutadas ({store.techDayOrders.filter(o => o.day_status === 'EJECUTADA').length})
          </button>
          <button
            type="button"
            onclick={() => store.techDayStatusFilter = 'NO_CONCRETADA_RUTA'}
            class={`px-2.5 py-1 rounded-lg text-[11px] font-bold transition cursor-pointer ${
              store.techDayStatusFilter === 'NO_CONCRETADA_RUTA'
                ? 'bg-amber-600 text-white'
                : 'bg-slate-900 text-amber-300/80 hover:text-amber-200 border border-slate-800'
            }`}
          >
            No Concretadas ({store.techDayOrders.filter(o => o.day_status === 'NO_CONCRETADA_RUTA').length})
          </button>
          <button
            type="button"
            onclick={() => store.techDayStatusFilter = 'REPROGRAMADA'}
            class={`px-2.5 py-1 rounded-lg text-[11px] font-bold transition cursor-pointer ${
              store.techDayStatusFilter === 'REPROGRAMADA'
                ? 'bg-purple-600 text-white'
                : 'bg-slate-900 text-purple-300/80 hover:text-purple-200 border border-slate-800'
            }`}
          >
            Reprogramadas ({store.techDayOrders.filter(o => o.day_status === 'REPROGRAMADA').length})
          </button>
        </div>

        <input
          type="text"
          bind:value={store.techDaySearchQuery}
          placeholder="Buscar OT, cliente, colonia o etiqueta..."
          class="bg-slate-950 border border-slate-700 rounded-xl px-3 py-1.5 text-xs text-white placeholder-slate-500 focus:outline-none focus:border-[#0080FF] md:w-64"
        />
      </div>

      <!-- Contenido -->
      <div class="flex-1 overflow-y-auto p-3.5 sm:p-5 space-y-2.5">
        {#if store.techDayOrdersLoading}
          <div class="flex flex-col items-center justify-center py-14 gap-3">
            <div class="w-8 h-8 border-3 border-blue-500/30 border-t-[#0080FF] rounded-full animate-spin"></div>
            <span class="text-xs text-slate-400">Cargando expediente operativo...</span>
          </div>
        {:else if store.filteredTechDayOrders.length === 0}
          <div class="py-12 text-center text-slate-400 text-xs">
            No hay órdenes para mostrar con el filtro actual.
          </div>
        {:else}
          {#each store.filteredTechDayOrders as ord (`${ord.work_order_id}-${ord.route_date}-${ord.day_status}`)}
            <div class="p-3.5 rounded-xl bg-[#090e1a] border border-slate-800 hover:border-slate-700 transition flex flex-col sm:flex-row sm:items-center justify-between gap-3">
              <div class="space-y-1 min-w-0 flex-1">
                <div class="flex flex-wrap items-center gap-2">
                  <span class={`px-2 py-0.5 rounded-md text-[10px] font-bold border ${store.getTechDayStatusMeta(ord.day_status).badgeClass}`}>
                    {store.getTechDayStatusMeta(ord.day_status).label}
                  </span>
                  <span class="font-mono font-bold text-xs text-white">
                    Cód. Cliente: {ord.customer_code}
                  </span>
                  {#if ord.sequential}
                    <span class="text-[10px] font-mono text-slate-500">Ticket: {ord.sequential}</span>
                  {/if}
                  <span class="px-2 py-0.5 rounded bg-slate-800 text-[10px] font-semibold text-slate-300">
                    {ord.order_type}
                  </span>
                  {#if ord.counts_toward_quota === false}
                    <span class="px-2 py-0.5 rounded-full text-[10px] font-bold bg-amber-500/15 text-amber-300 border border-amber-500/30">
                      Garantía Proveedor (No consume cupo)
                    </span>
                  {/if}
                  {#if ord.mct_label}
                    <span class="px-2 py-0.5 rounded-full text-[10px] font-bold bg-amber-500/15 text-amber-200 border border-amber-500/30 inline-flex items-center gap-1">
                      <span class="w-1.5 h-1.5 rounded-full" style={`background-color: ${sanitizeHexColor(ord.mct_color, '#f59e0b')};`}></span>
                      {ord.mct_label}
                    </span>
                  {/if}
                </div>

                <div class="text-xs text-slate-200 font-semibold truncate">
                  {ord.customer_name || 'Cliente sin nombre'}
                </div>

                <div class="flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-slate-400">
                  <span>{ord.base_name} · {ord.colonia || ord.sector || 'Sin colonia'}</span>
                  <span>Fecha ruta: <strong class="text-slate-300 font-mono">{formatDate(ord.route_date)}</strong></span>
                  {#if ord.jireh_official_status}
                    <span>Origen: <strong class="text-slate-300">{ord.jireh_official_status}</strong></span>
                  {/if}
                  {#if ord.jireh_completed_at}
                    <span>Fin: <strong class="text-emerald-400 font-mono">{ord.jireh_completed_at.slice(0, 10)}</strong></span>
                  {/if}
                </div>

                {#if ord.notes}
                  <p class="text-[11px] text-amber-200/80 bg-amber-500/5 border border-amber-500/20 rounded-lg px-2.5 py-1.5 mt-1">
                    {ord.notes}
                  </p>
                {/if}
              </div>

              {#if ord.can_discard_from_route && ord.route_history_id}
                <div class="flex items-center gap-2 flex-shrink-0">
                  {#if store.confirmDiscardRouteId === ord.route_history_id}
                    <button
                      type="button"
                      onclick={() => store.handleDiscardRouteFromModal(ord.route_history_id!)}
                      disabled={store.discardingRouteId === ord.route_history_id}
                      class="px-3 py-1.5 rounded-lg bg-rose-600 hover:bg-rose-500 disabled:opacity-50 text-white text-[11px] font-bold transition cursor-pointer"
                    >
                      {store.discardingRouteId === ord.route_history_id ? 'Quitando...' : 'Sí, descartar'}
                    </button>
                    <button
                      type="button"
                      onclick={() => store.confirmDiscardRouteId = null}
                      disabled={store.discardingRouteId === ord.route_history_id}
                      class="px-2.5 py-1.5 rounded-lg border border-slate-700 text-slate-300 hover:bg-slate-800 text-[11px] font-medium cursor-pointer"
                    >
                      No
                    </button>
                  {:else}
                    <button
                      type="button"
                      onclick={() => store.confirmDiscardRouteId = ord.route_history_id}
                      class="px-3 py-1.5 rounded-lg bg-slate-800/80 hover:bg-rose-500/20 border border-slate-700 hover:border-rose-500/40 text-slate-300 hover:text-rose-300 text-[11px] font-semibold transition cursor-pointer"
                      title="Quitar del historial de ruta de este técnico (si fue marcada en ruta por error)"
                    >
                      Descartar de ruta
                    </button>
                  {/if}
                </div>
              {/if}
            </div>
          {/each}
        {/if}
      </div>
  </ModalShell>
{/if}
