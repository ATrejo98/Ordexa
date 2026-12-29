<script lang="ts">
  import SearchableTechSelect from '../SearchableTechSelect.svelte';
  import ConflictReviewBanner from '../components/ConflictReviewBanner.svelte';
  import ModalShell from '../components/ModalShell.svelte';
  import OrdexaSelect from '../components/OrdexaSelect.svelte';
  import { formatIsoDate as formatDate } from '../dateFormat';
  import { sanitizeHexColor } from '../filterUtils';
  import {
    appendQuickReasonChip,
    classifyOrderLogCategory,
    formatCleanPhones,
    formatExactLogDateTime,
    getDynamicBadgeStyle as uiDynamicBadgeStyle,
    getOrderTypeBadgeStyle as uiOrderTypeBadgeStyle,
    RESCHEDULE_REASON_CHIPS,
  } from '../uiHelpers';
  import { appSession } from '../state/appSession.svelte';
  import { catalogsStore } from '../state/catalogsStore.svelte';
  import { dashboardStore } from '../state/dashboardStore.svelte';
  import { emitDomainEvent } from '../state/domainEvents';
  import { ordersStore as store } from '../state/ordersStore.svelte';

  const openOutsideEnseRequestsModule = (status?: 'PENDING' | 'ALL') =>
    emitDomainEvent('nav:openOutsideRequests', status ? { status } : undefined);
  const getDynamicBadgeStyle = (hex?: string | null, borderStrong = false) =>
    uiDynamicBadgeStyle(hex, appSession.isDarkMode, borderStrong);
  const getOrderTypeBadgeStyle = (orderTypeName?: string | null) =>
    uiOrderTypeBadgeStyle(orderTypeName, catalogsStore.orderTypes, catalogsStore.subcategories, appSession.isDarkMode);

  let lastDrawerDispatchKey = '';
  $effect(() => {
    const ord = store.detailedOrder;
    const techId = store.drawerDispatchTargetTechId;
    const dateStr = store.newLogDate;
    if (!ord || !techId || !dateStr) {
      lastDrawerDispatchKey = '';
      return;
    }
    const nextKey = `${ord.id}:${techId}:${dateStr}`;
    if (nextKey !== lastDrawerDispatchKey) {
      lastDrawerDispatchKey = nextKey;
      store.resetDrawerDispatchFields();
      void catalogsStore.loadMctDailyAvailability(dateStr, 'drawer');
    }
  });

  const applyOriginTechAndFocus = () => {
    store.applyOriginMappedTechnician();
    const el = document.getElementById('drawer-mct-form');
    el?.scrollIntoView({ behavior: 'smooth', block: 'nearest' });
  };

  let drawerNeedsWarranty = $derived(Boolean(store.drawerDispatchPreview?.needsWarrantyChoice));
  let drawerBlockedStrict = $derived(
    Boolean(store.drawerDispatchPreview?.hasViolation && !store.drawerDispatchPreview.allowException)
  );
  let drawerNeedsException = $derived(
    Boolean(
      store.drawerDispatchPreview?.hasViolation &&
        store.drawerDispatchPreview.allowException &&
        (!store.drawerAllowException || !store.drawerExceptionReason.trim())
    )
  );
</script>

{#if store.detailedOrder}
  {@const cleanPhoneText = formatCleanPhones(store.detailedOrder.phone_primary, store.detailedOrder.phone_secondary)}
  {@const cleanLocationPreview = [store.detailedOrder.base_name || 'SPS', store.detailedOrder.colonia || store.detailedOrder.sector].filter(Boolean).join(' · ')}
  <ModalShell
    variant="drawer"
    zIndexClass="z-[1250]"
    onClose={store.closeOrderDetail}
    closeOnBackdrop={true}
    closeOnEscape={true}
  >
    <div
      role="document"
      aria-label={`Ficha técnica OT ${store.detailedOrder.customer_code}`}
      class={`w-full max-w-2xl h-full shadow-2xl flex flex-col border-l overflow-hidden transition-all transform ${
        appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800 text-slate-100' : 'bg-white border-slate-200 text-slate-800'
      }`}
    >
      <!-- CABECERA COMPACTA Y ALINEADA -->
      <div class={`px-3.5 sm:px-5 py-3 sm:py-3.5 border-b flex flex-wrap sm:flex-nowrap items-center justify-between gap-2 sm:gap-4 flex-shrink-0 ${
        appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
      }`}>
        <div class="flex items-center gap-3 min-w-0 w-full sm:w-auto sm:flex-1">
          <div class="w-9 h-9 rounded-lg bg-[#0080FF] text-white flex items-center justify-center font-bold text-xs tracking-wide flex-shrink-0">
            OT
          </div>
          <div class="min-w-0 flex-1">
            <div class="flex items-start justify-between gap-2">
              <div class="flex items-center gap-2 flex-wrap min-w-0">
              <h2 class="text-sm font-bold font-mono text-[#0080FF] whitespace-nowrap leading-tight">
                Cód. {store.detailedOrder.customer_code}
              </h2>
              {#if store.detailedOrder.sequential}
                <span class={`text-xs font-mono whitespace-nowrap ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                  Ticket {store.detailedOrder.sequential}
                </span>
              {/if}
              {#if store.detailedOrder.source_system}
                <span
                  data-system-badge="true"
                  class={`px-1.5 py-0.5 rounded text-[10px] font-semibold border font-mono whitespace-nowrap leading-none ${
                    appSession.isDarkMode ? 'bg-slate-800/80 text-slate-300 border-slate-700' : 'bg-slate-100 text-slate-700 border-slate-300'
                  }`}
                >
                  {store.detailedOrder.source_system}
                </span>
              {/if}
              <span class={`inline-flex items-center gap-1 px-1.5 py-0.5 rounded text-[10px] font-semibold whitespace-nowrap leading-none ${
                store.detailedOrder.jireh_official_status === 'PENDIENTE'
                  ? appSession.isDarkMode ? 'bg-amber-500/15 text-amber-300' : 'bg-amber-100 text-amber-800'
                  : appSession.isDarkMode ? 'bg-emerald-500/15 text-emerald-300' : 'bg-emerald-100 text-emerald-800'
              }`}>
                <span class={`w-1.5 h-1.5 rounded-full ${store.detailedOrder.jireh_official_status === 'PENDIENTE' ? 'bg-amber-400' : 'bg-emerald-400'}`}></span>
                <span>{store.detailedOrder.jireh_official_status || 'PENDIENTE'}</span>
              </span>
              </div>
              <button
                type="button"
                onclick={store.closeOrderDetail}
                class={`sm:hidden w-8 h-8 rounded-lg flex items-center justify-center transition-colors cursor-pointer flex-shrink-0 ${
                  appSession.isDarkMode ? 'text-slate-400 hover:text-white hover:bg-slate-800' : 'text-slate-500 hover:text-slate-900 hover:bg-slate-200/80'
                }`}
                title="Cerrar ficha"
                aria-label="Cerrar ficha"
              >
                <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"></path></svg>
              </button>
            </div>
            <div class={`text-[13px] font-semibold truncate mt-0.5 ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`} title={store.detailedOrder.customer_name || ''}>
              {store.detailedOrder.customer_name}
            </div>
          </div>
        </div>

        <div class="flex items-center gap-2 flex-shrink-0">
          {#if store.detailedOrder.is_excluded_from_ense}
            {#if appSession.canMoveOutOfEnse}
              <button 
                type="button"
                onclick={() => store.detailedOrder && store.handleRestoreToEnse([store.detailedOrder.id])}
                disabled={store.isRestoringToEnse}
                class="h-8 px-3 rounded-lg text-xs font-semibold bg-emerald-600 hover:bg-emerald-500 text-white flex items-center gap-1.5 whitespace-nowrap transition cursor-pointer active:scale-95"
                title="Reincorporar esta orden a la Mesa de Control"
              >
                <svg class="w-3.5 h-3.5 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15"></path></svg>
                <span>Reincorporar</span>
              </button>
            {/if}
            {#if appSession.canDeleteOrders}
              <button 
                type="button"
                onclick={() => store.detailedOrder && store.handleDeleteOrder(store.detailedOrder)}
                disabled={store.isDeletingOrders}
                class="h-8 px-3 rounded-lg text-xs font-semibold bg-rose-600 hover:bg-rose-500 text-white flex items-center gap-1.5 whitespace-nowrap transition cursor-pointer active:scale-95"
                title="Eliminar permanentemente esta orden de la base de datos"
              >
                <svg class="w-3.5 h-3.5 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"></path></svg>
                <span>Eliminar</span>
              </button>
            {/if}
          {:else if appSession.canMoveOutOfEnse}
            <button 
              type="button"
              onclick={() => store.detailedOrder && store.openExcludeModal([store.detailedOrder.id])}
              class={`h-8 px-3 rounded-lg text-xs font-semibold border flex items-center gap-1.5 whitespace-nowrap transition cursor-pointer active:scale-95 ${
                appSession.isDarkMode
                  ? 'bg-rose-500/12 hover:bg-rose-500/22 text-rose-300 border-rose-500/35'
                  : 'bg-rose-50 hover:bg-rose-100 text-rose-700 border-rose-300'
              }`}
              title="Trasladar orden a Fuera de Área (se excluye del dashboard y no suma a métricas)"
            >
              <svg class="w-3.5 h-3.5 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M13 7l5 5m0 0l-5 5m5-5H6"></path></svg>
              <span>Fuera de Área</span>
            </button>
          {:else if store.detailedOrder.pending_outside_ense_request_id}
            <button
              type="button"
              onclick={() => { store.detailedOrder = null; openOutsideEnseRequestsModule(); }}
              class={`h-8 px-3 rounded-lg text-xs font-semibold border flex items-center gap-1.5 whitespace-nowrap transition cursor-pointer ${
                appSession.isDarkMode
                  ? 'bg-amber-500/15 hover:bg-amber-500/25 text-amber-300 border-amber-500/35'
                  : 'bg-amber-50 hover:bg-amber-100 text-amber-800 border-amber-300'
              }`}
              title="Esta orden ya tiene una solicitud Fuera de Área esperando aprobación"
            >
              <span class="w-1.5 h-1.5 rounded-full bg-amber-400 animate-pulse"></span>
              <span>Solicitud pendiente</span>
            </button>
          {:else if appSession.canManageOrders || appSession.canViewImport}
            <button
              type="button"
              onclick={() => store.detailedOrder && store.openExcludeModal([store.detailedOrder.id])}
              class={`h-8 px-3 rounded-lg text-xs font-semibold border flex items-center gap-1.5 whitespace-nowrap transition cursor-pointer active:scale-95 ${
                appSession.isDarkMode
                  ? 'bg-amber-500/12 hover:bg-amber-500/22 text-amber-300 border-amber-500/35'
                  : 'bg-amber-50 hover:bg-amber-100 text-amber-800 border-amber-300'
              }`}
              title="Solicitar a Supervisión mover esta orden a Fuera de Área"
            >
              <svg class="w-3.5 h-3.5 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 19l9 2-9-18-9 18 9-2zm0 0v-8"></path></svg>
              <span>Solicitar Fuera de Área</span>
            </button>
          {/if}

          <span class={`hidden sm:inline-block h-5 w-px ${appSession.isDarkMode ? 'bg-slate-800' : 'bg-slate-200'}`}></span>

          <button 
            type="button"
            onclick={store.closeOrderDetail} 
            class={`hidden sm:flex w-8 h-8 rounded-lg items-center justify-center transition-colors cursor-pointer flex-shrink-0 ${
              appSession.isDarkMode ? 'text-slate-400 hover:text-white hover:bg-slate-800' : 'text-slate-500 hover:text-slate-900 hover:bg-slate-200/80'
            }`}
            title="Cerrar ficha"
            aria-label="Cerrar ficha"
          >
            <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"></path></svg>
          </button>
        </div>
      </div>

      <!-- SUBNAVEGACIÓN LIMPIA (FICHA VS HISTORIAL / LOGS) -->
      <div data-orders-tabs="true" class={`px-3.5 sm:px-5 pt-1.5 border-b flex items-center justify-between gap-3 flex-shrink-0 ${
        appSession.isDarkMode ? 'bg-[#060a14]/70 border-slate-800' : 'bg-slate-50/80 border-slate-200'
      }`}>
        <div class="flex items-center gap-1 overflow-x-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
          <button
            type="button"
            onclick={() => { store.detailDrawerTab = 'overview'; }}
            class={`px-3 py-2 text-xs border-b-2 transition-colors cursor-pointer flex items-center gap-1.5 whitespace-nowrap ${
              store.detailDrawerTab === 'overview'
                ? 'border-[#0080FF] text-[#0080FF] font-semibold'
                : appSession.isDarkMode ? 'border-transparent text-slate-400 hover:text-slate-200 font-medium' : 'border-transparent text-slate-600 hover:text-slate-900 font-medium'
            }`}
          >
            <svg class="w-3.5 h-3.5 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12h6m-6 4h6m2 5H7a2 2 0 01-2-2V5a2 2 0 012-2h5.586a1 1 0 01.707.293l5.414 5.414a1 1 0 01.293.707V19a2 2 0 01-2 2z"/></svg>
            <span>Ficha y Gestión</span>
          </button>
          {#if appSession.canViewOrders}
          <button
            type="button"
            onclick={() => { store.detailDrawerTab = 'history'; }}
            class={`px-3 py-2 text-xs border-b-2 transition-colors cursor-pointer flex items-center gap-1.5 whitespace-nowrap ${
              store.detailDrawerTab === 'history'
                ? 'border-[#0080FF] text-[#0080FF] font-semibold'
                : appSession.isDarkMode ? 'border-transparent text-slate-400 hover:text-slate-200 font-medium' : 'border-transparent text-slate-600 hover:text-slate-900 font-medium'
            }`}
          >
            <svg class="w-3.5 h-3.5 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z"/></svg>
            <span>Historial / Logs</span>
            <span class={`px-1.5 py-0.5 rounded-full text-[10px] font-mono tabular-nums leading-none ${
              store.detailDrawerTab === 'history'
                ? 'bg-[#0080FF]/18 text-[#0080FF]'
                : appSession.isDarkMode ? 'bg-slate-800 text-slate-300' : 'bg-white text-slate-700 border border-slate-200'
            }`}>
              {store.orderLogs.length}
            </span>
          </button>
          {/if}
        </div>

        <span class={`text-[11px] truncate hidden sm:inline ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
          {store.detailedOrder.base_name || 'Sin base'} · {store.detailedOrder.order_type || store.detailedOrder.jantrar_status_name || 'ABIERTA'}
        </span>
      </div>

      {#if store.detailDrawerTab === 'history' && appSession.canViewOrders}
        <!-- PESTAÑA DEDICADA: HISTORIAL / LOGS DE LA OT -->
        <div class="flex-1 overflow-y-auto p-5 space-y-4 text-xs">
          <!-- RESUMEN RÁPIDO DEL CICLO DE VIDA DE LA OT -->
          <div class={`p-3.5 rounded-lg border grid grid-cols-2 sm:grid-cols-4 gap-3 ${
            appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
          }`}>
            <div>
              <div class={`text-[10px] font-medium ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Estado actual</div>
              <div class={`font-semibold mt-0.5 ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>
                {store.detailedOrder.mct_status_name || store.detailedOrder.jantrar_status_name || store.detailedOrder.operational_category || store.detailedOrder.jireh_official_status || 'PENDIENTE'}
              </div>
            </div>
            <div>
              <div class={`text-[10px] font-medium ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Técnico asignado</div>
              <div class={`font-semibold mt-0.5 truncate ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>
                {store.detailedOrder.scheduled_technician_name || 'Sin asignar'}
              </div>
            </div>
            <div>
              <div class={`text-[10px] font-medium ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Fecha programada</div>
              <div class={`font-mono font-semibold mt-0.5 ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>
                {store.detailedOrder.scheduled_date || 'N/A'}
              </div>
            </div>
            <div>
              <div class={`text-[10px] font-medium ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Eventos registrados</div>
              <div class="font-mono font-semibold text-[#0080FF] mt-0.5">
                {store.orderLogs.length} evento(s)
              </div>
            </div>
          </div>

          <!-- FILTROS POR CATEGORÍA + ACCESO DIRECTO A NUEVA GESTIÓN -->
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="flex flex-wrap items-center gap-1.5">
              {#each [
                { key: 'ALL', label: 'Todos' },
                { key: 'TECH', label: 'Técnicos / Prog.' },
                { key: 'IMPORT', label: 'Importación / Estado' },
                { key: 'NOTES', label: 'Notas / Comentarios' },
                { key: 'OUTSIDE', label: 'Fuera de Área' }
              ] as f}
                <button
                  type="button"
                  onclick={() => { store.orderHistoryFilter = f.key as 'ALL' | 'TECH' | 'IMPORT' | 'NOTES' | 'OUTSIDE'; }}
                  class={`px-2.5 py-1 rounded-md text-[11px] font-semibold border transition-colors cursor-pointer ${
                    store.orderHistoryFilter === f.key
                      ? 'bg-[#0080FF] text-white border-[#0080FF]'
                      : appSession.isDarkMode
                        ? 'bg-[#060a14] border-slate-700 text-slate-300 hover:bg-slate-800'
                        : 'bg-white border-slate-300 text-slate-700 hover:bg-slate-100'
                  }`}
                >
                  {f.label}
                </button>
              {/each}
            </div>

            <button
              type="button"
              onclick={() => { store.detailDrawerTab = 'overview'; }}
              class={`px-2.5 py-1 rounded-md text-[11px] font-semibold border transition-colors cursor-pointer ${
                appSession.isDarkMode
                  ? 'bg-emerald-500/15 border-emerald-500/30 text-emerald-300 hover:bg-emerald-500/25'
                  : 'bg-emerald-50 border-emerald-200 text-emerald-700 hover:bg-emerald-100'
              }`}
            >
              + Nueva gestión
            </button>
          </div>

          <!-- LÍNEA DE TIEMPO CRONOLÓGICA COMPLETA -->
          {#if store.logsLoading}
            <div class="py-10 text-center text-sky-500 font-medium text-xs">
              Cargando historial completo de la orden...
            </div>
          {:else if store.filteredOrderLogs.length === 0}
            <div class={`text-center py-10 rounded-lg border border-dashed text-xs italic ${
              appSession.isDarkMode ? 'border-slate-800 text-slate-500' : 'border-slate-300 text-slate-500'
            }`}>
              No hay eventos en esta categoría para la orden seleccionada.
            </div>
          {:else}
            <div class={`relative pl-5 space-y-3 border-l-2 ml-2 ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
              {#each store.filteredOrderLogs as log}
                {@const cat = classifyOrderLogCategory(log)}
                <div class="relative">
                  <span class={`absolute -left-[25px] top-3 w-3 h-3 rounded-full border-2 ${
                    appSession.isDarkMode ? 'border-[#0d1424]' : 'border-white'
                  } ${
                    cat === 'OUTSIDE' ? 'bg-rose-500'
                    : cat === 'IMPORT' ? 'bg-emerald-500'
                    : cat === 'TECH' ? 'bg-amber-500'
                    : 'bg-[#0080FF]'
                  }`}></span>

                  <div class={`p-3 rounded-lg border space-y-1.5 ${
                    appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
                  }`}>
                    <div class="flex flex-wrap items-center justify-between gap-2">
                      <div class="flex items-center gap-2 min-w-0">
                        <span class={`px-1.5 py-0.5 rounded text-[9px] font-bold uppercase tracking-wide ${
                          cat === 'OUTSIDE'
                            ? appSession.isDarkMode ? 'bg-rose-500/20 text-rose-300' : 'bg-rose-100 text-rose-700'
                            : cat === 'IMPORT'
                              ? appSession.isDarkMode ? 'bg-emerald-500/20 text-emerald-300' : 'bg-emerald-100 text-emerald-700'
                              : cat === 'TECH'
                                ? appSession.isDarkMode ? 'bg-amber-500/20 text-amber-300' : 'bg-amber-100 text-amber-800'
                                : appSession.isDarkMode ? 'bg-sky-500/20 text-sky-300' : 'bg-sky-100 text-sky-700'
                        }`}>
                          {cat === 'OUTSIDE' ? 'Fuera de Área' : cat === 'IMPORT' ? 'Import / Estado' : cat === 'TECH' ? 'Programación' : 'Gestión'}
                        </span>
                        <span class={`font-semibold truncate ${appSession.isDarkMode ? 'text-sky-400' : 'text-sky-700'}`}>
                          {log.title}
                        </span>
                      </div>
                      <span class={`font-mono text-[10px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                        {formatExactLogDateTime(log.created_at)}
                      </span>
                    </div>

                    <div class={`whitespace-pre-wrap leading-relaxed text-[11px] ${
                      appSession.isDarkMode ? 'text-slate-200' : 'text-slate-700'
                    }`}>
                      {log.notes || 'Sin nota adicional'}
                    </div>

                    <div class={`flex flex-wrap items-center gap-2 pt-1 text-[10px] border-t ${
                      appSession.isDarkMode ? 'border-slate-800/80 text-slate-400' : 'border-slate-200 text-slate-500'
                    }`}>
                      <span>Responsable:</span>
                      <strong class={appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}>
                        {log.user_name || 'Sistema / Motor JANTRAR'}
                      </strong>
                      {#if log.user_username}
                        <span class={`font-mono px-1.5 py-0.5 rounded ${
                          appSession.isDarkMode ? 'bg-slate-800 text-slate-300' : 'bg-white border border-slate-200 text-slate-600'
                        }`}>
                          @{log.user_username}
                        </span>
                      {/if}
                    </div>
                  </div>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      {:else}
      <!-- CONTENIDO SCROLLEABLE LIMPIO DE LA FICHA -->
      <div class="flex-1 overflow-y-auto p-4 sm:p-5 space-y-4 text-xs">
        {#if store.detailedOrder.is_excluded_from_ense}
          <div class={`px-3.5 py-3 rounded-lg border flex items-start gap-3 ${
            appSession.isDarkMode ? 'border-rose-500/30 bg-rose-950/20 text-rose-200' : 'border-rose-300 bg-rose-50 text-rose-900'
          }`}>
            <svg class="w-4 h-4 text-rose-500 flex-shrink-0 mt-0.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M18.364 18.364A9 9 0 005.636 5.636m12.728 12.728A9 9 0 015.636 5.636m12.728 12.728L5.636 5.636"/></svg>
            <div class="flex-1 min-w-0 text-xs">
              <div class="font-semibold flex items-center gap-2">
                <span>Orden en Fuera de Área</span>
                <span class={`px-1.5 py-0.5 rounded text-[10px] font-mono ${
                  appSession.isDarkMode ? 'bg-rose-500/25 text-rose-200' : 'bg-rose-200/80 text-rose-900'
                }`}>Aislada</span>
              </div>
              <p class={`text-[11px] mt-0.5 leading-relaxed ${appSession.isDarkMode ? 'text-rose-300/90' : 'text-rose-800'}`}>
                Excluida de la Mesa de Control y métricas operativas.
                {#if store.detailedOrder.exclusion_reason}
                  <strong class="ml-1">Motivo:</strong> {store.detailedOrder.exclusion_reason}
                {/if}
              </p>
            </div>
          </div>
        {:else if store.detailedOrder.pending_outside_ense_request_id}
          <div class={`px-3.5 py-3 rounded-lg border flex flex-col sm:flex-row sm:items-center justify-between gap-2.5 sm:gap-3 ${
            appSession.isDarkMode ? 'border-amber-500/35 bg-amber-950/20 text-amber-100' : 'border-amber-300 bg-amber-50 text-amber-900'
          }`}>
            <div class="flex items-start gap-2.5 min-w-0">
              <svg class="w-4 h-4 text-amber-500 flex-shrink-0 mt-0.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z"/></svg>
              <div class="min-w-0 text-xs">
                <div class="font-semibold flex items-center gap-2 flex-wrap">
                  <span>Solicitud Fuera de Área en revisión</span>
                  <span class={`text-[11px] font-normal ${appSession.isDarkMode ? 'text-amber-300/90' : 'text-amber-800'}`}>
                    por {store.detailedOrder.pending_outside_ense_by_name || 'Oficial MCT'}
                  </span>
                </div>
                {#if store.detailedOrder.pending_outside_ense_reason}
                  <p class={`text-[11px] mt-0.5 truncate ${appSession.isDarkMode ? 'text-amber-200/85' : 'text-amber-800'}`}>
                    Motivo: {store.detailedOrder.pending_outside_ense_reason}
                  </p>
                {/if}
              </div>
            </div>
            <button
              type="button"
              onclick={() => { store.detailedOrder = null; openOutsideEnseRequestsModule('PENDING'); }}
              class={`px-2.5 py-1.5 rounded-md border text-[11px] font-semibold whitespace-nowrap cursor-pointer flex-shrink-0 ${
                appSession.isDarkMode
                  ? 'bg-amber-500/15 hover:bg-amber-500/25 text-amber-300 border-amber-500/35'
                  : 'bg-white hover:bg-amber-100 text-amber-800 border-amber-300'
              }`}
            >
              {appSession.canMoveOutOfEnse ? 'Revisar cola' : 'Ver estado'}
            </button>
          </div>
        {/if}

        <!-- 1. REPORTE DE ORIGEN (SIN CAJAS ANIDADAS NI TÍTULOS ESTRIDENTES) -->
        {#if store.detailedOrder.origin_notes || store.detailedOrder.order_reason || store.detailedOrder.warranty_audit_notes}
          <div class={`rounded-lg border px-4 py-3 space-y-2 ${
            appSession.isDarkMode ? 'bg-[#060a14]/70 border-slate-800' : 'bg-slate-50 border-slate-200'
          }`}>
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2 min-w-0">
                <span class={`text-xs font-semibold ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>
                  Reporte de origen
                </span>
                {#if store.detailedOrder.source_system}
                  <span class={`text-[10px] font-mono ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                    ({store.detailedOrder.source_system})
                  </span>
                {/if}
              </div>
              {#if store.detailedOrder.order_type}
                <span
                  class="text-[10px] px-2 py-0.5 rounded-full font-semibold whitespace-nowrap"
                  style={getOrderTypeBadgeStyle(store.detailedOrder.order_type)}
                >
                  {store.detailedOrder.order_type}
                </span>
              {/if}
            </div>

            {#if store.detailedOrder.order_reason}
              <div class={`text-xs ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>
                <span class={appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}>Motivo:</span>
                <span class="font-medium ml-1">{store.detailedOrder.order_reason}</span>
              </div>
            {/if}

            {#if store.detailedOrder.origin_notes}
              <div class={`pl-3 border-l-2 border-amber-400/80 text-xs whitespace-pre-line break-words leading-relaxed ${
                appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'
              }`}>
                {store.detailedOrder.origin_notes}
              </div>
            {/if}

            {#if store.detailedOrder.warranty_audit_notes}
              <div class={`pl-3 border-l-2 border-sky-400/80 text-[11px] whitespace-pre-line break-words ${
                appSession.isDarkMode ? 'text-sky-300' : 'text-sky-800'
              }`}>
                <strong class="font-semibold">Nota garantía:</strong> {store.detailedOrder.warranty_audit_notes}
              </div>
            {/if}
          </div>
        {/if}

        <!-- 2. DATOS DEL CLIENTE Y SERVICIO (BLOQUE UNIFICADO CON DIVISORES LIMPIOS) -->
        <div class={`rounded-lg border divide-y overflow-hidden ${
          appSession.isDarkMode ? 'bg-[#060a14]/60 border-slate-800 divide-slate-800' : 'bg-white border-slate-200 divide-slate-200'
        }`}>
          <!-- Fila A: Cliente y Ubicación -->
          <div>
            <button 
              type="button"
              onclick={() => store.isClientDetailsOpen = !store.isClientDetailsOpen}
              class={`w-full px-4 py-2.5 flex items-center justify-between gap-3 text-left transition-colors cursor-pointer ${
                appSession.isDarkMode ? 'hover:bg-slate-800/35' : 'hover:bg-slate-50'
              }`}
            >
              <div class="flex items-center gap-2.5 min-w-0">
                <svg class={`w-4 h-4 flex-shrink-0 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`} fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M16 7a4 4 0 11-8 0 4 4 0 018 0zM12 14a7 7 0 00-7 7h14a7 7 0 00-7-7z"></path></svg>
                <div class="min-w-0">
                  <div class="flex items-center gap-2 flex-wrap">
                    <span class={`font-semibold text-xs ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>Cliente y ubicación</span>
                    <span class={`text-[11px] font-medium truncate ${appSession.isDarkMode ? 'text-sky-400' : 'text-sky-700'}`}>
                      {cleanLocationPreview}
                    </span>
                  </div>
                  <div class={`text-[11px] truncate mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                    {cleanPhoneText ? `Tel: ${cleanPhoneText}` : 'Sin teléfono'}{store.detailedOrder.identification ? ` · ID: ${store.detailedOrder.identification}` : ''}
                  </div>
                </div>
              </div>
              <div class={`flex items-center gap-1.5 flex-shrink-0 text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                <span>{store.isClientDetailsOpen ? 'Ocultar' : 'Detalle'}</span>
                <svg class={`w-3.5 h-3.5 transition-transform duration-150 ${store.isClientDetailsOpen ? 'rotate-180' : ''}`} fill="none" stroke="currentColor" viewBox="0 0 24 24">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 9l-7 7-7-7" />
                </svg>
              </div>
            </button>

            {#if store.isClientDetailsOpen}
              <div class={`px-4 pb-3 pt-2.5 border-t space-y-2.5 text-xs ${appSession.isDarkMode ? 'border-slate-800/70' : 'border-slate-100'}`}>
                <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  {#if store.detailedOrder.identification}
                    <div>
                      <span class={`text-[10px] block font-medium ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Identificación (DNI/RTN)</span>
                      <span class={`font-mono font-semibold ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-900'}`}>{store.detailedOrder.identification}</span>
                    </div>
                  {/if}
                  <div>
                    <span class={`text-[10px] block font-medium ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Teléfonos / Contactos</span>
                    {#if cleanPhoneText}
                      <div class="flex items-center gap-2 mt-0.5 flex-wrap">
                        <span class={`font-mono font-semibold ${appSession.isDarkMode ? 'text-emerald-400' : 'text-emerald-700'}`}>{cleanPhoneText}</span>
                        <button 
                          type="button"
                          onclick={() => store.copyToClipboard(cleanPhoneText, 'tel')}
                          class={`text-[10px] px-1.5 py-0.5 rounded border transition-colors cursor-pointer ${
                            appSession.isDarkMode ? 'bg-slate-800 hover:bg-slate-700 text-slate-300 border-slate-700' : 'bg-slate-100 hover:bg-slate-200 text-slate-700 border-slate-300'
                          }`}
                        >
                          {store.copiedText === 'tel' ? '✓ Copiado' : 'Copiar'}
                        </button>
                      </div>
                    {:else}
                      <span class="text-slate-500 italic">No disponible</span>
                    {/if}
                  </div>
                </div>

                <div>
                  <span class={`text-[10px] block font-medium ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Base operativa / Sector / Colonia</span>
                  <span class={`font-medium ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>
                    {store.detailedOrder.base_name || 'SPS'} · {store.detailedOrder.sector || 'Sin sector'} · <strong class={appSession.isDarkMode ? 'text-sky-400' : 'text-sky-700'}>{store.detailedOrder.colonia || 'Sin colonia'}</strong>
                  </span>
                </div>

                {#if store.detailedOrder.address_detail}
                  <div class={`pl-3 border-l-2 text-[11px] leading-relaxed ${
                    appSession.isDarkMode ? 'border-slate-700 text-slate-300' : 'border-slate-300 text-slate-700'
                  }`}>
                    <span class={`text-[10px] block font-medium mb-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Dirección detallada</span>
                    {store.detailedOrder.address_detail}
                  </div>
                {/if}
              </div>
            {/if}
          </div>

          <!-- Fila B: Servicio, Fechas y Red -->
          <div>
            <button 
              type="button"
              onclick={() => store.isServiceDetailsOpen = !store.isServiceDetailsOpen}
              class={`w-full px-4 py-2.5 flex items-center justify-between gap-3 text-left transition-colors cursor-pointer ${
                appSession.isDarkMode ? 'hover:bg-slate-800/35' : 'hover:bg-slate-50'
              }`}
            >
              <div class="flex items-center gap-2.5 min-w-0">
                <svg class={`w-4 h-4 flex-shrink-0 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`} fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 3v2m6-2v2M9 19v2m6-2v2M5 9H3m2 6H3m18-6h-2m2 6h-2M7 19h10a2 2 0 002-2V7a2 2 0 00-2-2H7a2 2 0 00-2 2v10a2 2 0 002 2zM9 9h6v6H9V9z"></path></svg>
                <div class="min-w-0">
                  <div class="flex items-center gap-2 flex-wrap">
                    <span class={`font-semibold text-xs ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>Servicio y red</span>
                    <span class={`text-[11px] font-mono ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                      Reg: {formatDate(store.detailedOrder.origin_registered_at)}{store.detailedOrder.jireh_completed_at ? ` · Fin: ${formatDate(store.detailedOrder.jireh_completed_at)}` : ''}
                    </span>
                  </div>
                  {#if store.detailedOrder.plan_name && store.detailedOrder.plan_name !== 'Sin plan reportado'}
                    <div class={`text-[11px] truncate mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                      Plan: {store.detailedOrder.plan_name}
                    </div>
                  {/if}
                </div>
              </div>
              <div class={`flex items-center gap-1.5 flex-shrink-0 text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                <span>{store.isServiceDetailsOpen ? 'Ocultar' : 'Detalle'}</span>
                <svg class={`w-3.5 h-3.5 transition-transform duration-150 ${store.isServiceDetailsOpen ? 'rotate-180' : ''}`} fill="none" stroke="currentColor" viewBox="0 0 24 24">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 9l-7 7-7-7" />
                </svg>
              </div>
            </button>

            {#if store.isServiceDetailsOpen}
              <div class={`px-4 pb-3 pt-2.5 border-t space-y-2.5 text-xs ${appSession.isDarkMode ? 'border-slate-800/70' : 'border-slate-100'}`}>
                <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
                  <div>
                    <span class={`text-[10px] block font-medium ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Fecha de registro ({store.detailedOrder.source_system || 'Origen'})</span>
                    <span class={`font-mono font-medium ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-900'}`}>{formatDate(store.detailedOrder.origin_registered_at)}</span>
                  </div>
                  <div>
                    <span class={`text-[10px] block font-medium ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Fecha fin ({store.detailedOrder.source_system || 'Origen'})</span>
                    {#if store.detailedOrder.jireh_completed_at}
                      <span class={`font-mono font-semibold ${appSession.isDarkMode ? 'text-emerald-400' : 'text-emerald-700'}`}>{formatDate(store.detailedOrder.jireh_completed_at)}</span>
                    {:else}
                      <span class="text-slate-500 italic">Sin cierre en origen</span>
                    {/if}
                  </div>
                </div>

                {#if store.detailedOrder.plan_name && store.detailedOrder.plan_name !== 'Sin plan reportado'}
                  <div>
                    <span class={`text-[10px] block font-medium ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Plan contratado</span>
                    <span class={`font-mono ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>{store.detailedOrder.plan_name}</span>
                  </div>
                {/if}

                {#if (store.detailedOrder.equipment_details && store.detailedOrder.equipment_details !== 'Sin datos de equipo') || (store.detailedOrder.nap && store.detailedOrder.nap !== 'Sin NAP') || store.detailedOrder.poste}
                  <div class={`grid grid-cols-1 sm:grid-cols-2 gap-3 pt-2 border-t ${appSession.isDarkMode ? 'border-slate-800/70' : 'border-slate-100'}`}>
                    {#if store.detailedOrder.equipment_details && store.detailedOrder.equipment_details !== 'Sin datos de equipo'}
                      <div>
                        <span class={`text-[10px] block font-medium ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Equipo (ONU/Router/MAC)</span>
                        <span class={`font-mono text-[11px] ${appSession.isDarkMode ? 'text-amber-300' : 'text-amber-700'}`}>{store.detailedOrder.equipment_details}</span>
                      </div>
                    {/if}
                    {#if (store.detailedOrder.nap && store.detailedOrder.nap !== 'Sin NAP') || store.detailedOrder.poste}
                      <div>
                        <span class={`text-[10px] block font-medium ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>NAP / Poste</span>
                        <span class={`font-mono ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>{store.detailedOrder.nap || 'Sin NAP'}{store.detailedOrder.poste ? ` · Poste: ${store.detailedOrder.poste}` : ''}</span>
                      </div>
                    {/if}
                  </div>
                {/if}
              </div>
            {/if}
          </div>
        </div>

        <!-- 3. CONTROL OPERATIVO MCT (TARJETA SOBRIA Y BOTONES ORDENADOS) -->
        <div class={`rounded-lg border px-4 py-3.5 space-y-3 ${
          appSession.isDarkMode ? 'bg-[#060a14]/70 border-slate-800' : 'bg-slate-50/70 border-slate-200'
        }`}>
          <div class={`flex flex-wrap sm:flex-nowrap items-center justify-between gap-2 pb-2.5 border-b ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
            <span class={`text-xs font-semibold flex items-center gap-2 ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>
              <svg class="w-4 h-4 text-[#0080FF] flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M8 7V3m8 4V3m-9 8h10M5 21h14a2 2 0 002-2V7a2 2 0 00-2-2H5a2 2 0 00-2 2v12a2 2 0 002 2z"></path></svg>
              <span>Control operativo MCT</span>
            </span>
            {#if store.detailedOrder.days_elapsed !== undefined && store.detailedOrder.days_elapsed !== null}
              <span class={`font-mono text-[11px] px-2 py-0.5 rounded border tabular-nums ${
                appSession.isDarkMode ? 'bg-slate-800/80 text-slate-300 border-slate-700' : 'bg-white text-slate-700 border-slate-300'
              }`}>
                {store.isOrderFinished(store.detailedOrder) ? 'Atención:' : 'Antigüedad:'} {store.detailedOrder.days_elapsed} {store.detailedOrder.days_elapsed === 1 ? 'día' : 'días'}
              </span>
            {/if}
          </div>

          <div class="grid grid-cols-1 sm:grid-cols-3 gap-3">
            <div>
              <span class={`text-[10px] font-medium block ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Situación MCT</span>
              <span 
                class="px-2 py-0.5 rounded text-[11px] font-semibold inline-block mt-1 border"
                style={getDynamicBadgeStyle(store.detailedOrder.mct_status_color || '#F59E0B')}
              >
                {store.detailedOrder.mct_status_name || 'Por Programar'}
              </span>
            </div>
            <div>
              <span class={`text-[10px] font-medium block ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Técnico programado</span>
              <span class={`font-semibold text-xs block truncate mt-1 ${
                store.detailedOrder.scheduled_technician_name
                  ? appSession.isDarkMode ? 'text-sky-400' : 'text-sky-700'
                  : appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'
              }`}>
                {store.detailedOrder.scheduled_technician_name || 'Sin Asignar'}
              </span>
            </div>
            <div>
              <span class={`text-[10px] font-medium block ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Fecha programada</span>
              <span class={`font-mono font-semibold text-xs block mt-1 ${
                store.detailedOrder.scheduled_date
                  ? appSession.isDarkMode ? 'text-amber-300' : 'text-amber-700'
                  : appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'
              }`}>
                {store.detailedOrder.scheduled_date || 'Sin Fecha'}
              </span>
            </div>
          </div>

          {#if store.detailedOrder.jireh_official_tech || store.detailedOrder.tech_completion_status}
            <div class={`pt-2.5 border-t flex flex-wrap items-center justify-between gap-2 text-[11px] ${
              appSession.isDarkMode ? 'border-slate-800/80' : 'border-slate-200'
            }`}>
              <div class="min-w-0 flex flex-wrap items-center gap-1.5">
                <span class={appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}>
                  Técnico en origen:
                </span>
                <span class={`font-semibold ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>
                  {store.detailedOrder.jireh_official_tech || 'Sin registro'}
                </span>
                {#if store.detailedOrder.is_admin_origin_tech}
                  <span class={`text-[10px] px-1.5 py-0.5 rounded border font-semibold ${
                    appSession.isDarkMode ? 'bg-violet-500/15 border-violet-500/35 text-violet-300' : 'bg-violet-50 border-violet-300 text-violet-700'
                  }`}>
                    Cola Administrativa
                  </span>
                {:else if store.detailedOrder.jireh_mapped_technician_name}
                  <span class={`text-[10px] px-1.5 py-0.5 rounded border font-semibold ${
                    appSession.isDarkMode ? 'bg-emerald-500/15 border-emerald-500/35 text-emerald-300' : 'bg-emerald-50 border-emerald-300 text-emerald-700'
                  }`}>
                    Homologado: {store.detailedOrder.jireh_mapped_technician_name}
                  </span>
                {/if}
              </div>
              {#if store.detailedOrder.tech_completion_status === 'MATCH'}
                <span class={`text-[10px] px-2 py-0.5 rounded border font-semibold ${appSession.isDarkMode ? 'bg-emerald-500/15 border-emerald-500/35 text-emerald-300' : 'bg-emerald-50 border-emerald-300 text-emerald-700'}`}>
                  ✓ Coincide
                </span>
              {:else if store.detailedOrder.tech_completion_status === 'MISMATCH'}
                <div class="flex flex-wrap items-center gap-1.5">
                  <span class={`text-[10px] px-2 py-0.5 rounded border font-semibold ${appSession.isDarkMode ? 'bg-rose-500/15 border-rose-500/35 text-rose-300' : 'bg-rose-50 border-rose-300 text-rose-700'}`}>
                    ⚠ {store.detailedOrder.operational_category === 'ABIERTA' ? 'Discrepancia vs ORDEXA' : 'Discrepancia vs programado'}
                  </span>
                  {#if store.detailedOrder.jireh_mapped_technician_id && store.newLogTechId !== store.detailedOrder.jireh_mapped_technician_id}
                    <button
                      type="button"
                      onclick={applyOriginTechAndFocus}
                      class={`text-[10px] px-2 py-0.5 rounded border font-semibold transition cursor-pointer ${
                        appSession.isDarkMode
                          ? 'bg-sky-500/15 border-sky-500/40 text-sky-300 hover:bg-sky-500/25'
                          : 'bg-sky-50 border-sky-300 text-sky-700 hover:bg-sky-100'
                      }`}
                      title="Preseleccionar al técnico homologado de origen en 'Registrar gestión MCT'"
                    >
                      Aplicar técnico en origen →
                    </button>
                  {/if}
                </div>
              {:else if store.detailedOrder.tech_completion_status === 'UNLINKED'}
                <span class={`text-[10px] px-2 py-0.5 rounded border font-semibold ${appSession.isDarkMode ? 'bg-amber-500/15 border-amber-500/35 text-amber-300' : 'bg-amber-50 border-amber-300 text-amber-800'}`}>
                  ⚠ Sin homologar
                </span>
              {:else if store.detailedOrder.tech_completion_status === 'ADMIN_ORIGIN'}
                <span class={`text-[10px] px-2 py-0.5 rounded border font-semibold ${appSession.isDarkMode ? 'bg-amber-500/15 border-amber-500/35 text-amber-300' : 'bg-amber-50 border-amber-300 text-amber-800'}`}>
                  ⚠ Cola Administrativa
                </span>
              {/if}
            </div>
          {/if}

          <!-- Controles ordenados: Prioridad segmentada + Auditoría de Garantía -->
          <div class={`pt-2.5 border-t space-y-2.5 ${appSession.isDarkMode ? 'border-slate-800/80' : 'border-slate-200'}`}>
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class={`text-[11px] font-medium ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>Prioridad operativa</span>
              {#if appSession.canManageOrders}
                <div class={`inline-flex flex-wrap items-center p-0.5 rounded-md border gap-0.5 ${
                  appSession.isDarkMode ? 'bg-[#0b1324]/70 border-slate-800' : 'bg-white border-slate-200'
                }`}>
                  {#each catalogsStore.priorityConfigs as p (p.level)}
                    {@const isActive = (store.detailedOrder.priority_level ?? 3) === p.level}
                    <button
                      type="button"
                      disabled={store.updatingOrderPriority}
                      onclick={() => void store.handleChangeOrderPriority(p.level)}
                      class="h-6 px-2.5 rounded text-[11px] font-semibold border transition cursor-pointer disabled:opacity-50 whitespace-nowrap"
                      style={isActive
                        ? getDynamicBadgeStyle(p.color_hex, true)
                        : appSession.isDarkMode
                          ? 'background-color: transparent; color: #94a3b8; border-color: transparent;'
                          : 'background-color: transparent; color: #475569; border-color: transparent;'}
                    >
                      {p.name}
                    </button>
                  {/each}
                </div>
              {:else}
                {@const curP = catalogsStore.priorityConfigs.find(p => p.level === (store.detailedOrder!.priority_level ?? 3))}
                <span
                  class="px-2.5 py-0.5 rounded text-[11px] font-semibold border"
                  style={getDynamicBadgeStyle(curP?.color_hex || '#64748b', true)}
                >
                  {curP?.name || `Nivel ${store.detailedOrder.priority_level ?? 3}`}
                </span>
              {/if}
            </div>

            {#if appSession.canViewDashWarranties}
              {@const detailWaItem = dashboardStore.recurrenceData?.warranty_audit?.items.find(i => i.id === store.detailedOrder!.id)}
              {@const detailOrderTypeMatch = catalogsStore.orderTypes.find(t => t.name === store.detailedOrder!.order_type)}
              {@const detailIsCatalogWarranty =
                detailWaItem?.is_catalog_warranty ??
                (((detailOrderTypeMatch?.operation_category || store.detailedOrder!.order_type || '').toUpperCase().includes('GARANT')))}
              {@const detailAuditMeta = dashboardStore.getWarrantyAuditBadgeMeta(store.detailedOrder.warranty_audit_status, detailIsCatalogWarranty, detailWaItem?.is_hidden_warranty_suspect)}
              <div class="flex flex-wrap items-center justify-between gap-2">
                <div class="flex flex-wrap items-center gap-2 min-w-0">
                  <span class={`text-[11px] font-medium ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>Auditoría de garantía</span>
                  {#if detailAuditMeta}
                    <span class={`px-2 py-0.5 rounded text-[10px] font-semibold ${detailAuditMeta.cls}`}>
                      {detailAuditMeta.label}
                    </span>
                  {:else}
                    <span class={`text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Sin clasificar</span>
                  {/if}
                </div>
                <div class="inline-flex flex-wrap items-center gap-1.5">
                  {#if !appSession.canAuditWarranties}
                    <span class={`text-[10px] italic ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                      Solo lectura (requiere gestión de órdenes y permiso de garantías)
                    </span>
                  {:else}
                  {#if detailIsCatalogWarranty}
                    <button
                      type="button"
                      disabled={dashboardStore.updatingWarrantyOrderId === store.detailedOrder.id}
                      onclick={() => dashboardStore.requestWarrantyAuditAction(store.detailedOrder!.id, 'CONFIRMADA', store.detailedOrder!.customer_code, store.detailedOrder!.order_type, store.detailedOrder!.warranty_audit_notes)}
                      class={`h-7 px-2.5 rounded-md border text-[11px] font-semibold transition cursor-pointer whitespace-nowrap ${
                        store.detailedOrder.warranty_audit_status === 'CONFIRMADA'
                          ? 'bg-rose-600 border-rose-600 text-white'
                          : appSession.isDarkMode
                            ? 'bg-transparent border-slate-700 text-slate-300 hover:border-rose-500/60 hover:text-rose-300'
                            : 'bg-white border-slate-300 text-slate-700 hover:border-rose-400 hover:text-rose-700'
                      }`}
                    >
                      Sí es garantía
                    </button>
                    <button
                      type="button"
                      disabled={dashboardStore.updatingWarrantyOrderId === store.detailedOrder.id}
                      onclick={() => dashboardStore.requestWarrantyAuditAction(store.detailedOrder!.id, 'NO_APLICA', store.detailedOrder!.customer_code, store.detailedOrder!.order_type, store.detailedOrder!.warranty_audit_notes)}
                      class={`h-7 px-2.5 rounded-md border text-[11px] font-semibold transition cursor-pointer whitespace-nowrap ${
                        store.detailedOrder.warranty_audit_status === 'NO_APLICA'
                          ? 'bg-emerald-600 border-emerald-600 text-white'
                          : appSession.isDarkMode
                            ? 'bg-transparent border-slate-700 text-slate-300 hover:border-emerald-500/60 hover:text-emerald-300'
                            : 'bg-white border-slate-300 text-slate-700 hover:border-emerald-500 hover:text-emerald-700'
                      }`}
                    >
                      No aplica
                    </button>
                  {:else}
                    <button
                      type="button"
                      disabled={dashboardStore.updatingWarrantyOrderId === store.detailedOrder.id}
                      onclick={() => dashboardStore.requestWarrantyAuditAction(store.detailedOrder!.id, 'GARANTIA_OCULTA', store.detailedOrder!.customer_code, store.detailedOrder!.order_type, store.detailedOrder!.warranty_audit_notes)}
                      class={`h-7 px-2.5 rounded-md border text-[11px] font-semibold transition cursor-pointer whitespace-nowrap ${
                        store.detailedOrder.warranty_audit_status === 'GARANTIA_OCULTA'
                          ? 'bg-purple-600 border-purple-600 text-white'
                          : appSession.isDarkMode
                            ? 'bg-transparent border-slate-700 text-slate-300 hover:border-purple-500/60 hover:text-purple-300'
                            : 'bg-white border-slate-300 text-slate-700 hover:border-purple-400 hover:text-purple-700'
                      }`}
                    >
                      Garantía oculta
                    </button>
                    <button
                      type="button"
                      disabled={dashboardStore.updatingWarrantyOrderId === store.detailedOrder.id}
                      onclick={() => dashboardStore.requestWarrantyAuditAction(store.detailedOrder!.id, 'DESCARTADA_SOSPECHA', store.detailedOrder!.customer_code, store.detailedOrder!.order_type, store.detailedOrder!.warranty_audit_notes)}
                      class={`h-7 px-2.5 rounded-md border text-[11px] font-semibold transition cursor-pointer whitespace-nowrap ${
                        store.detailedOrder.warranty_audit_status === 'DESCARTADA_SOSPECHA'
                          ? 'bg-emerald-600 border-emerald-600 text-white'
                          : appSession.isDarkMode
                            ? 'bg-transparent border-slate-700 text-slate-300 hover:border-emerald-500/60 hover:text-emerald-300'
                            : 'bg-white border-slate-300 text-slate-700 hover:border-emerald-500 hover:text-emerald-700'
                      }`}
                    >
                      No es garantía
                    </button>
                  {/if}
                  {#if store.detailedOrder.warranty_audit_status && store.detailedOrder.warranty_audit_status !== 'SIN_REVISAR'}
                    <button
                      type="button"
                      disabled={dashboardStore.updatingWarrantyOrderId === store.detailedOrder.id}
                      onclick={() => dashboardStore.requestWarrantyAuditAction(store.detailedOrder!.id, 'SIN_REVISAR', store.detailedOrder!.customer_code, store.detailedOrder!.order_type)}
                      class={`h-7 w-7 rounded-md border flex items-center justify-center text-xs transition cursor-pointer ${
                        appSession.isDarkMode
                          ? 'border-slate-700 text-slate-400 hover:text-white hover:bg-slate-800'
                          : 'border-slate-300 text-slate-500 hover:text-slate-900 hover:bg-slate-100'
                      }`}
                      title="Restablecer auditoría de garantía"
                    >
                      ↺
                    </button>
                  {/if}
                  {/if}
                </div>
              </div>
            {/if}
          </div>
        </div>

        <!-- 4. REGISTRAR NUEVA GESTIÓN DE MCT (SOLO NIVELES CON GESTIÓN DE ÓRDENES) -->
        {#if appSession.canManageOrders}
        <div id="drawer-mct-form" class={`rounded-lg border px-4 py-3.5 space-y-3 ${
          appSession.isDarkMode ? 'bg-[#060a14]/70 border-slate-800' : 'bg-white border-slate-200'
        }`}>
          <div class={`flex flex-wrap sm:flex-nowrap items-center justify-between gap-2 pb-2.5 border-b ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
            <span class={`text-xs font-semibold flex items-center gap-2 ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>
              <svg class="w-4 h-4 text-[#0080FF] flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M11 5H6a2 2 0 00-2 2v11a2 2 0 002 2h11a2 2 0 002-2v-5m-1.414-9.414a2 2 0 112.828 2.828L11.828 15H9v-2.828l8.586-8.586z"></path></svg>
              <span>Registrar gestión MCT</span>
            </span>
            {#if store.isReschedulingDate}
              <span class={`text-[10px] px-2 py-0.5 rounded border font-semibold ${
                appSession.isDarkMode ? 'bg-amber-500/15 text-amber-300 border-amber-500/35' : 'bg-amber-50 text-amber-800 border-amber-300'
              }`}>
                Nota obligatoria por cambio de fecha
              </span>
            {:else}
              <span class={`text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                Bitácora opcional
              </span>
            {/if}
          </div>

          <div class="grid grid-cols-1 sm:grid-cols-3 gap-2.5 text-xs">
            <div>
              <label for="drawer-status" class={`block text-[11px] mb-1 font-medium ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>Situación MCT</label>
              <OrdexaSelect
                id="drawer-status"
                options={[
                  { value: '', label: '-- Sin etiqueta MCT --' },
                  ...catalogsStore.statuses.map((s) => ({ value: s.code, label: s.name })),
                ]}
                bind:value={store.newLogStatus}
                isDarkMode={appSession.isDarkMode}
                triggerClass="h-8"
              />
            </div>

            <div>
              <label for="drawer-tech" class={`block text-[11px] mb-1 font-medium ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>Técnico asignado</label>
              <SearchableTechSelect
                id="drawer-tech"
                items={catalogsStore.technicians}
                bind:value={store.newLogTechId}
                emptyLabel={store.detailedOrder?.scheduled_technician_id ? '(Quitar técnico — Sin asignar)' : '(Sin técnico asignado)'}
                allowClear={true}
                variant="compact"
                isDarkMode={appSession.isDarkMode}
              />
            </div>

            <div>
              <div class="flex items-center justify-between mb-1">
                <label for="drawer-date" class={`text-[11px] font-medium ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>Fecha programación</label>
                {#if store.newLogDate}
                  <button
                    type="button"
                    onclick={() => { store.newLogDate = ''; }}
                    class={`text-[10px] font-medium transition cursor-pointer ${
                      appSession.isDarkMode ? 'text-slate-400 hover:text-amber-300' : 'text-slate-500 hover:text-amber-700'
                    }`}
                    title="Quitar fecha de programación"
                  >
                    Quitar fecha
                  </button>
                {/if}
              </div>
              <input 
                id="drawer-date"
                type="date" 
                bind:value={store.newLogDate}
                min={store.getOrderDetectedDate(store.detailedOrder)}
                class={`w-full h-8 px-2.5 rounded-md border text-xs ${
                  appSession.isDarkMode ? 'bg-[#0d1424] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-900'
                }`}
              />
              {#if store.detailedOrder}
                <span class={`text-[10px] block mt-0.5 ${appSession.isDarkMode ? 'text-slate-500' : 'text-slate-500'}`}>
                  Mín: {formatDate(store.getOrderDetectedDate(store.detailedOrder))}
                </span>
              {/if}
            </div>
          </div>

          <div>
            <div class="flex items-center justify-between mb-1.5">
              <label for="drawer-notes" class={`text-[11px] font-medium ${
                store.isReschedulingDate
                  ? appSession.isDarkMode ? 'text-amber-300' : 'text-amber-800'
                  : appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'
              }`}>
                {store.isReschedulingDate 
                  ? 'Motivo de reprogramación (obligatorio)' 
                  : 'Detalle de gestión / bitácora'}
              </label>
            </div>
            <div class="flex flex-wrap gap-1.5 mb-2">
              {#each RESCHEDULE_REASON_CHIPS as chip}
                <button
                  type="button"
                  onclick={() => { store.newLogNotes = appendQuickReasonChip(store.newLogNotes, chip); }}
                  class={`px-2 py-0.5 rounded border text-[11px] font-medium transition cursor-pointer ${
                    appSession.isDarkMode
                      ? 'bg-slate-900/80 border-slate-700 text-slate-300 hover:border-sky-500/60 hover:text-sky-300'
                      : 'bg-slate-50 border-slate-300 text-slate-700 hover:border-sky-500 hover:text-sky-700'
                  }`}
                >
                  + {chip}
                </button>
              {/each}
            </div>
            <textarea 
              id="drawer-notes"
              rows="2" 
              bind:value={store.newLogNotes}
              placeholder={store.isReschedulingDate 
                ? 'Escribe el motivo del cambio de fecha o reprogramación...' 
                : 'Opcional: escribe un apunte o seguimiento de bitácora...'}
              class={`w-full p-2.5 rounded-md border text-xs ${
                appSession.isDarkMode ? 'bg-[#0d1424] border-slate-700 text-white placeholder-slate-500' : 'bg-white border-slate-300 text-slate-900 placeholder-slate-400'
              }`}
            ></textarea>
          </div>

          {#if store.detailedOrder && store.detailedOrder.scheduled_technician_id && (!store.newLogTechId || store.isReschedulingDate || store.newLogTechId !== store.detailedOrder.scheduled_technician_id)}
            <div class={`p-3 rounded-lg border space-y-2 text-[11px] ${
              appSession.isDarkMode ? 'bg-amber-500/10 border-amber-500/30' : 'bg-amber-50 border-amber-200'
            }`}>
              <div class={`font-semibold flex items-center gap-1.5 ${appSession.isDarkMode ? 'text-amber-300' : 'text-amber-800'}`}>
                <svg class="w-3.5 h-3.5 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z"/></svg>
                <span>¿{store.detailedOrder.scheduled_technician_name || 'El técnico anterior'} la anduvo en ruta?</span>
              </div>
              <div class="grid grid-cols-2 gap-2">
                <button
                  type="button"
                  onclick={() => store.drawerRouteWasInRoute = false}
                  class={`px-2.5 py-1.5 rounded-md border text-left font-semibold transition cursor-pointer ${
                    !store.drawerRouteWasInRoute
                      ? appSession.isDarkMode ? 'bg-[#0080FF]/20 border-[#0080FF] text-white' : 'bg-blue-50 border-[#0080FF] text-[#0080FF]'
                      : appSession.isDarkMode ? 'bg-slate-900/70 border-slate-700 text-slate-400 hover:text-white' : 'bg-white border-slate-300 text-slate-600 hover:text-slate-900'
                  }`}
                >
                  No salió a ruta
                </button>
                <button
                  type="button"
                  onclick={() => store.drawerRouteWasInRoute = true}
                  class={`px-2.5 py-1.5 rounded-md border text-left font-semibold transition cursor-pointer ${
                    store.drawerRouteWasInRoute
                      ? appSession.isDarkMode ? 'bg-amber-500/20 border-amber-400 text-amber-200' : 'bg-amber-100 border-amber-500 text-amber-900'
                      : appSession.isDarkMode ? 'bg-slate-900/70 border-slate-700 text-slate-400 hover:text-white' : 'bg-white border-slate-300 text-slate-600 hover:text-slate-900'
                  }`}
                >
                  Sí la anduvo en ruta
                </button>
              </div>
              {#if store.drawerRouteWasInRoute}
                <div>
                  <label for="drawer-route-mct" class={`block text-[10px] font-medium mb-1 ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>
                    Etiqueta MCT en ruta (opcional)
                  </label>
                  <OrdexaSelect
                    id="drawer-route-mct"
                    options={[
                      { value: '', label: '-- Sin etiqueta / Solo nota --' },
                      ...catalogsStore.statuses.map((st) => ({ value: st.id, label: st.name })),
                    ]}
                    bind:value={store.drawerRouteMctStatusId}
                    isDarkMode={appSession.isDarkMode}
                    size="sm"
                    triggerClass="h-8"
                  />
                </div>
              {/if}
            </div>
          {/if}

          {#if store.drawerDispatchPreview}
            {@const preview = store.drawerDispatchPreview}
            <div class={`p-3 rounded-lg border text-xs space-y-2.5 ${
              preview.hasViolation
                ? appSession.isDarkMode ? 'bg-rose-950/30 border-rose-500/40' : 'bg-rose-50 border-rose-300'
                : preview.needsWarrantyChoice
                  ? appSession.isDarkMode ? 'bg-amber-950/25 border-amber-500/40' : 'bg-amber-50 border-amber-300'
                  : appSession.isDarkMode ? 'bg-slate-900/90 border-slate-700/80' : 'bg-slate-50 border-slate-200'
            }`}>
              <div class="flex flex-wrap items-center justify-between gap-2">
                <span class={`font-bold ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>
                  {preview.avail.contractor_name || 'Empresa Propia'} · {preview.avail.allow_mixed_categories ? 'Mixto' : 'Exclusivo por día'}
                </span>
                {#if preview.warrantyIsExempt}
                  <span class={`px-2 py-0.5 rounded font-mono text-[11px] font-bold border ${
                    appSession.isDarkMode ? 'bg-amber-500/20 text-amber-300 border-amber-500/40' : 'bg-amber-100 text-amber-800 border-amber-300'
                  }`}>
                    Exenta de cupo (Garantía Proveedor)
                  </span>
                {:else if preview.primaryLimit}
                  <span class={`px-2 py-0.5 rounded font-mono text-[11px] font-bold border ${
                    preview.hasViolation
                      ? appSession.isDarkMode ? 'bg-rose-500/20 text-rose-300 border-rose-500/40' : 'bg-rose-100 text-rose-800 border-rose-300'
                      : preview.primaryCountAfter >= preview.primaryLimit
                        ? appSession.isDarkMode ? 'bg-emerald-500/20 text-emerald-300 border-emerald-500/40' : 'bg-emerald-100 text-emerald-800 border-emerald-300'
                        : appSession.isDarkMode ? 'bg-blue-500/20 text-[#0080FF] border-blue-500/40' : 'bg-blue-50 text-blue-700 border-blue-300'
                  }`}>
                    Cupo tras asignar: {preview.primaryCountAfter}/{preview.primaryLimit} {preview.primaryCatName || ''}
                  </span>
                {:else}
                  <span class={`px-2 py-0.5 rounded font-mono text-[11px] ${
                    appSession.isDarkMode ? 'bg-slate-800 text-slate-300' : 'bg-slate-200 text-slate-700'
                  }`}>
                    {preview.avail.current_assigned_count + (preview.needsWarrantyChoice ? 0 : 1)} OTs ese día
                  </span>
                {/if}
              </div>

              {#if preview.hasIncomingWarranty}
                <div class={`p-2.5 rounded-lg border space-y-2 ${
                  appSession.isDarkMode ? 'bg-amber-950/30 border-amber-500/35' : 'bg-amber-50/80 border-amber-300'
                }`}>
                  <div class={`font-bold text-[11px] flex items-center justify-between gap-2 ${
                    appSession.isDarkMode ? 'text-amber-300' : 'text-amber-800'
                  }`}>
                    <span>Validación de Garantía ({preview.warrantyCategoryNames.join(', ')}) *</span>
                    {#if preview.needsWarrantyChoice}
                      <span class="text-[10px] font-semibold">Selecciona origen</span>
                    {/if}
                  </div>
                  <div class="grid grid-cols-1 sm:grid-cols-2 gap-1.5">
                    <button
                      type="button"
                      onclick={() => store.drawerWarrantyAttribution = 'provider'}
                      class={`p-2 rounded-md border text-left transition cursor-pointer ${
                        store.drawerWarrantyAttribution === 'provider'
                          ? appSession.isDarkMode
                            ? 'bg-amber-500/20 border-amber-400 ring-1 ring-amber-400/50 text-white'
                            : 'bg-amber-100 border-amber-500 ring-1 ring-amber-400 text-amber-950'
                          : appSession.isDarkMode
                            ? 'bg-[#060a14] border-slate-700 text-slate-300 hover:border-slate-500'
                            : 'bg-white border-slate-300 text-slate-700 hover:border-slate-400'
                      }`}
                    >
                      <div class={`font-bold text-[11px] ${appSession.isDarkMode ? 'text-amber-300' : 'text-amber-800'}`}>Falla del Proveedor (Exenta)</div>
                      <div class={`text-[10px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>NO consume cupo ni mixtea turno.</div>
                    </button>
                    <button
                      type="button"
                      onclick={() => store.drawerWarrantyAttribution = 'external'}
                      class={`p-2 rounded-md border text-left transition cursor-pointer ${
                        store.drawerWarrantyAttribution === 'external'
                          ? appSession.isDarkMode
                            ? 'bg-sky-500/20 border-sky-400 ring-1 ring-sky-400/50 text-white'
                            : 'bg-sky-50 border-sky-500 ring-1 ring-sky-400 text-sky-950'
                          : appSession.isDarkMode
                            ? 'bg-[#060a14] border-slate-700 text-slate-300 hover:border-slate-500'
                            : 'bg-white border-slate-300 text-slate-700 hover:border-slate-400'
                      }`}
                    >
                      <div class={`font-bold text-[11px] ${appSession.isDarkMode ? 'text-sky-300' : 'text-sky-800'}`}>Ajena al Proveedor (Computable)</div>
                      <div class={`text-[10px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>SÍ cuenta en su límite diario.</div>
                    </button>
                  </div>
                </div>
              {/if}

              {#if preview.willAutoDefineRole}
                <div class={`text-[11px] rounded-md px-2.5 py-1.5 border ${
                  appSession.isDarkMode ? 'text-sky-300 bg-sky-500/10 border-sky-500/30' : 'text-sky-800 bg-sky-50 border-sky-200'
                }`}>
                  Primera OT computable del día: fijará turno del {formatDate(store.newLogDate)} en <strong>{preview.primaryCatName}</strong>{preview.primaryLimit ? ` (máx ${preview.primaryLimit})` : ''}.
                </div>
              {/if}

              {#if preview.hasViolation}
                <div class={`space-y-1 text-[11px] ${appSession.isDarkMode ? 'text-rose-200' : 'text-rose-800'}`}>
                  {#each preview.violations as v}
                    <div class="flex items-start gap-1.5">
                      <span class="text-rose-500 font-bold">!</span>
                      <span>{v}</span>
                    </div>
                  {/each}
                </div>

                {#if preview.allowException}
                  <div class={`pt-2 border-t space-y-2 ${appSession.isDarkMode ? 'border-rose-500/30' : 'border-rose-200'}`}>
                    <label class={`flex items-center gap-2 font-bold cursor-pointer select-none ${appSession.isDarkMode ? 'text-amber-300' : 'text-amber-800'}`}>
                      <input
                        type="checkbox"
                        bind:checked={store.drawerAllowException}
                        class="rounded border-amber-500/60 text-amber-500 focus:ring-amber-400"
                      />
                      <span>Autorizar Excepción MCT (requiere motivo obligatorio)</span>
                    </label>
                    {#if store.drawerAllowException}
                      <textarea
                        rows="2"
                        bind:value={store.drawerExceptionReason}
                        placeholder="Motivo obligatorio de la excepción (ej: Orden ya liquidada por este técnico en campo / autorización de supervisión)..."
                        class={`w-full rounded-md border p-2 text-xs focus:outline-none ${
                          appSession.isDarkMode
                            ? 'bg-[#060a14] border-amber-500/50 text-white placeholder-slate-500 focus:border-amber-400'
                            : 'bg-white border-amber-400 text-slate-900 placeholder-slate-400 focus:border-amber-600'
                        }`}
                      ></textarea>
                    {/if}
                  </div>
                {:else}
                  <div class={`text-[11px] font-bold pt-1 ${appSession.isDarkMode ? 'text-rose-400' : 'text-rose-700'}`}>
                    Bloqueo estricto: esta empresa no admite excepciones MCT.
                  </div>
                {/if}
              {/if}
            </div>
          {/if}

          <ConflictReviewBanner scope="drawer" forceDark={false} />

          <div class="flex flex-col sm:flex-row sm:items-center justify-between gap-2 sm:gap-3 pt-1">
            <span class={`text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
              {#if drawerBlockedStrict}
                <span class={appSession.isDarkMode ? 'text-rose-400' : 'text-rose-700'}>Empresa sin excepciones MCT</span>
              {:else if drawerNeedsWarranty}
                <span class={appSession.isDarkMode ? 'text-amber-400' : 'text-amber-700'}>Selecciona origen de garantía</span>
              {:else if drawerNeedsException}
                <span class={appSession.isDarkMode ? 'text-amber-400' : 'text-amber-700'}>Autoriza Excepción MCT y escribe motivo</span>
              {:else if store.isReschedulingDate && !store.newLogNotes.trim()}
                <span class={appSession.isDarkMode ? 'text-amber-400' : 'text-amber-700'}>Escribe el motivo para guardar</span>
              {:else}
                Listo para registrar
              {/if}
            </span>
            <button 
              type="button"
              onclick={store.handleSaveManualLog}
              disabled={store.isSavingLog || drawerNeedsWarranty || drawerBlockedStrict || drawerNeedsException || (store.isReschedulingDate && !store.newLogNotes.trim()) || appSession.isScopeConflictBlocked('drawer')}
              class="w-full sm:w-auto h-9 sm:h-8 px-4 rounded-md bg-[#0080FF] hover:bg-[#0070E0] text-white font-semibold text-xs shadow-sm transition-all disabled:opacity-40 disabled:cursor-not-allowed cursor-pointer active:scale-95 whitespace-nowrap"
            >
              {store.isSavingLog ? 'Guardando...' : 'Guardar gestión'}
            </button>
          </div>
        </div>
        {/if}

        <!-- 5. BITÁCORA RECIENTE COMPACTA (SOLO CON PERMISO CONTROL DE ÓRDENES) / RESUMEN LIMITADO -->
        <div class={`space-y-2 pt-2 border-t ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
          {#if appSession.canViewOrders}
          <div class="flex items-center justify-between gap-2">
            <span class={`font-semibold text-xs flex items-center gap-1.5 ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>
              <svg class="w-3.5 h-3.5 text-slate-400" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z"></path></svg>
              <span>Bitácora ({store.orderLogs.length})</span>
            </span>
            <div class="flex items-center gap-2">
              {#if store.logsLoading}
                <span class="text-sky-400 text-[10px]">Cargando...</span>
              {/if}
              <button
                type="button"
                onclick={() => { store.detailDrawerTab = 'history'; }}
                class="text-[11px] font-semibold text-[#0080FF] hover:underline cursor-pointer"
              >
                Ver historial completo →
              </button>
            </div>
          </div>

          {#if store.orderLogs.length === 0}
            <div class={`text-center py-5 text-xs italic ${appSession.isDarkMode ? 'text-slate-500' : 'text-slate-500'}`}>
              Sin gestiones registradas aún.
            </div>
          {:else}
            <div class="space-y-2">
              {#each store.orderLogs as log}
                <div class={`px-3.5 py-2.5 rounded-lg border text-xs space-y-1 ${
                  appSession.isDarkMode ? 'bg-[#060a14]/70 border-slate-800' : 'bg-slate-50 border-slate-200'
                }`}>
                  <div class="flex flex-wrap items-center justify-between gap-2">
                    <span class={`font-semibold ${appSession.isDarkMode ? 'text-sky-400' : 'text-sky-700'}`}>{log.title}</span>
                    <div class={`flex items-center gap-2 font-mono text-[10px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                      {#if log.user_name}
                        <span class={`font-sans font-medium ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>
                          {log.user_name}
                        </span>
                      {/if}
                      <span>{formatExactLogDateTime(log.created_at)}</span>
                    </div>
                  </div>
                  <div class={`whitespace-pre-wrap leading-relaxed text-[11px] ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-700'}`}>
                    {log.notes || 'Sin nota adicional'}
                  </div>
                </div>
              {/each}
            </div>
          {/if}
          {:else}
            <div class={`px-3.5 py-2.5 rounded-lg border text-xs space-y-1 ${
              appSession.isDarkMode ? 'bg-[#060a14]/70 border-slate-800 text-slate-300' : 'bg-slate-50 border-slate-200 text-slate-700'
            }`}>
              <div class="flex flex-wrap items-center justify-between gap-2">
                <span class="font-semibold">Resumen operativo de actividad</span>
                {#if store.logsLoading}
                  <span class="text-sky-400 text-[10px]">Consultando...</span>
                {:else if store.orderLogsSummary}
                  <span class="font-mono text-[11px] text-[#0080FF] font-semibold">
                    {store.orderLogsSummary.total_events} evento(s)
                  </span>
                {/if}
              </div>
              {#if store.orderLogsSummary?.last_action_label}
                <div class={`text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                  Última actualización: <strong>{store.orderLogsSummary.last_action_label}</strong>
                  {#if store.orderLogsSummary.last_event_at}
                    · <span class="font-mono">{formatExactLogDateTime(store.orderLogsSummary.last_event_at)}</span>
                  {/if}
                </div>
              {/if}
              <div class={`text-[10px] italic ${appSession.isDarkMode ? 'text-slate-500' : 'text-slate-500'}`}>
                El historial detallado de bitácoras está restringido al módulo Control de Órdenes.
              </div>
            </div>
          {/if}
        </div>

      </div>
      {/if}
    </div>
  </ModalShell>
{/if}
