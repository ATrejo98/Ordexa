<script lang="ts">
  import LazyView from '../LazyView.svelte';
  import OrdexaSelect from '../components/OrdexaSelect.svelte';
  import PaginationBar from '../components/PaginationBar.svelte';
  import SearchableTechSelect from '../SearchableTechSelect.svelte';
  import SmartFilterDropdown from '../SmartFilterDropdown.svelte';
  import { formatIsoDate as formatDate, formatSweepDate } from '../dateFormat';
  import { matchesSmartFilter, sanitizeHexColor } from '../filterUtils';
  import {
    buildActiveSweepTooltip,
    computeActiveSweepSummary,
    formatShortName,
    getDynamicBadgeStyle as uiDynamicBadgeStyle,
    getOrderTypeBadgeStyle as uiOrderTypeBadgeStyle,
    getSystemBadgeClass as uiSystemBadgeClass,
    resolvePriorityMeta,
  } from '../uiHelpers';
  import { appSession } from '../state/appSession.svelte';
  import { catalogsStore } from '../state/catalogsStore.svelte';
  import { emitDomainEvent } from '../state/domainEvents';
  import { importStore } from '../state/importStore.svelte';
  import { ordersStore as store } from '../state/ordersStore.svelte';
  import type { WorkOrder } from '../types';

  const loadThemedTransferProgress = () => import('../ThemedTransferProgress.svelte');
  const openOutsideEnseRequestsModule = (status?: 'PENDING' | 'ALL') =>
    emitDomainEvent('nav:openOutsideRequests', status ? { status } : undefined);

  const getDynamicBadgeStyle = (hex?: string | null, borderStrong = false) =>
    uiDynamicBadgeStyle(hex, appSession.isDarkMode, borderStrong);
  const getOrderTypeBadgeStyle = (orderTypeName?: string | null) =>
    uiOrderTypeBadgeStyle(orderTypeName, catalogsStore.orderTypes, catalogsStore.subcategories, appSession.isDarkMode);
  const getSystemBadgeClass = (sys?: string | null) =>
    uiSystemBadgeClass(sys, appSession.isDarkMode);
  const getPriorityMeta = (level?: number | null) =>
    resolvePriorityMeta(level, catalogsStore.priorityConfigs);

  let activeSweepSummary = $derived(
    computeActiveSweepSummary(
      importStore.systemSweeps,
      importStore.lastSweep,
      store.selectedSourceSystems.size > 0
        ? (code) => matchesSmartFilter(store.selectedSourceSystems, store.sourceSystemFilterMode, code)
        : undefined
    )
  );
  let activeSweepTooltip = $derived(buildActiveSweepTooltip(activeSweepSummary));
  let showSelectionCol = $derived(
    store.selectedTab === 'fuera_ense'
      ? appSession.canMoveOutOfEnse || appSession.canDeleteOrders
      : appSession.canManageOrders || appSession.canMoveOutOfEnse || appSession.canViewImport
  );
</script>

{#snippet mismatchTabBadge(count: number, tooltip: string)}
  {#if count > 0}
    <span
      class={`inline-flex items-center gap-1 text-[10px] px-2 py-0.5 rounded-full font-semibold tabular-nums leading-none ${
        appSession.isDarkMode
          ? 'bg-amber-500/15 text-amber-300'
          : 'bg-amber-100 text-amber-800'
      }`}
      title={tooltip}
    >
      <svg class="w-2.5 h-2.5 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/></svg>
      {count}
    </span>
  {/if}
{/snippet}

{#snippet orderSlaBlock(order: WorkOrder, isCard = false)}
  {#if store.isOrderFinished(order)}
    <span 
      class={`inline-flex items-center gap-1.5 text-[11px] tabular-nums ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}
      title={`Orden concluida en ${order.days_elapsed ?? 0} día(s). Registro: ${formatDate(order.origin_registered_at)} → Fin: ${formatDate(order.jireh_completed_at || order.updated_at)}`}
    >
      <span class="w-1.5 h-1.5 rounded-full bg-slate-500 flex-shrink-0"></span>
      <span>{order.days_elapsed ?? 0}d · Concluida</span>
    </span>
  {:else if store.isOrderCanceled(order)}
    <span 
      class={`inline-flex items-center gap-1.5 text-[11px] tabular-nums ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}
      title={`Orden anulada en ${order.source_system || 'origen'} tras ${order.days_elapsed ?? 0} día(s).`}
    >
      <span class="w-1.5 h-1.5 rounded-full bg-slate-500 flex-shrink-0"></span>
      <span>{order.days_elapsed ?? 0}d · Anulada</span>
    </span>
  {:else if order.mct_status_code === 'REPROGRAMADA'}
    {#if (order.days_elapsed ?? 0) < 0}
      <button 
        type="button"
        disabled={!appSession.canManageOrders}
        class={`inline-flex items-center gap-1 px-2.5 py-0.5 rounded-full text-[11px] font-medium tabular-nums transition-colors ${
          appSession.canManageOrders ? 'cursor-pointer' : 'cursor-default'
        } ${
          appSession.isDarkMode
            ? `bg-purple-500/14 text-purple-300 ${appSession.canManageOrders ? 'hover:bg-purple-500/24' : ''}`
            : `bg-purple-50 text-purple-700 ${appSession.canManageOrders ? 'hover:bg-purple-100' : ''}`
        }`} 
        title={`OT reprogramada a solicitud del cliente para el ${formatDate(order.scheduled_date)}. Faltan ${Math.abs(order.days_elapsed ?? 0)} días para la cita.`}
        onclick={(e) => { if (!appSession.canManageOrders) return; e.stopPropagation(); store.openRescheduleModal(order); }}
      >
        <svg class="w-3 h-3 text-purple-400 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M8 7V3m8 4V3m-9 8h10M5 21h14a2 2 0 002-2V7a2 2 0 00-2-2H5a2 2 0 00-2 2v12a2 2 0 002 2z"/></svg>
        <span>Reprog. ({order.days_elapsed}d)</span>
      </button>
    {:else if (order.days_elapsed ?? 0) === 0}
      <button 
        type="button"
        disabled={!appSession.canManageOrders}
        class={`inline-flex items-center gap-1.5 px-2.5 py-0.5 rounded-full text-[11px] font-medium tabular-nums transition-colors ${
          appSession.canManageOrders ? 'cursor-pointer' : 'cursor-default'
        } ${
          appSession.isDarkMode
            ? `bg-purple-500/16 text-purple-300 ${appSession.canManageOrders ? 'hover:bg-purple-500/26' : ''}`
            : `bg-purple-50 text-purple-700 ${appSession.canManageOrders ? 'hover:bg-purple-100' : ''}`
        }`} 
        title={`OT reprogramada para atención HOY (${formatDate(order.scheduled_date)}).`}
        onclick={(e) => { if (!appSession.canManageOrders) return; e.stopPropagation(); store.openRescheduleModal(order); }}
      >
        <span class="w-1.5 h-1.5 rounded-full bg-purple-400 flex-shrink-0"></span>
        <span>Reprog. (Hoy)</span>
      </button>
    {:else if (order.days_elapsed ?? 0) >= catalogsStore.slaSettings.red_min_days}
      <button 
        type="button"
        disabled={!appSession.canManageOrders}
        data-sla-critical="true"
        class={`inline-flex items-center gap-1 px-2.5 py-0.5 rounded-full text-[11px] font-semibold tabular-nums transition-colors animate-pulse ${
          appSession.canManageOrders ? 'cursor-pointer' : 'cursor-default'
        } ${
          appSession.isDarkMode
            ? `bg-rose-500/15 text-rose-300 ${appSession.canManageOrders ? 'hover:bg-rose-500/25' : ''}`
            : `bg-rose-50 text-rose-700 ${appSession.canManageOrders ? 'hover:bg-rose-100' : ''}`
        }`} 
        title={`OT reprogramada vencida: ${order.days_elapsed} días de retraso respecto a la cita pactada (${formatDate(order.scheduled_date)}).`}
        onclick={(e) => { if (!appSession.canManageOrders) return; e.stopPropagation(); store.openRescheduleModal(order); }}
      >
        <svg class="w-3 h-3 text-rose-400 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/></svg>
        <span>Reprog. (+{order.days_elapsed}d)</span>
      </button>
    {:else if (order.days_elapsed ?? 0) > catalogsStore.slaSettings.green_max_days}
      <button 
        type="button"
        disabled={!appSession.canManageOrders}
        class={`inline-flex items-center gap-1.5 px-2.5 py-0.5 rounded-full text-[11px] font-medium tabular-nums transition-colors ${
          appSession.canManageOrders ? 'cursor-pointer' : 'cursor-default'
        } ${
          appSession.isDarkMode
            ? `bg-amber-500/14 text-amber-300 ${appSession.canManageOrders ? 'hover:bg-amber-500/24' : ''}`
            : `bg-amber-50 text-amber-700 ${appSession.canManageOrders ? 'hover:bg-amber-100' : ''}`
        }`} 
        title={`OT reprogramada en atención: ${order.days_elapsed} días de retraso respecto a la cita pactada.`}
        onclick={(e) => { if (!appSession.canManageOrders) return; e.stopPropagation(); store.openRescheduleModal(order); }}
      >
        <span class="w-1.5 h-1.5 rounded-full bg-amber-400 flex-shrink-0"></span>
        <span>Reprog. (+{order.days_elapsed}d)</span>
      </button>
    {:else}
      <button 
        type="button"
        disabled={!appSession.canManageOrders}
        class={`inline-flex items-center gap-1.5 px-2.5 py-0.5 rounded-full text-[11px] font-medium tabular-nums transition-colors ${
          appSession.canManageOrders ? 'cursor-pointer' : 'cursor-default'
        } ${
          appSession.isDarkMode
            ? `bg-emerald-500/14 text-emerald-300 ${appSession.canManageOrders ? 'hover:bg-emerald-500/24' : ''}`
            : `bg-emerald-50 text-emerald-700 ${appSession.canManageOrders ? 'hover:bg-emerald-100' : ''}`
        }`} 
        title={`OT reprogramada: 1 día transcurrido desde la fecha pactada.`}
        onclick={(e) => { if (!appSession.canManageOrders) return; e.stopPropagation(); store.openRescheduleModal(order); }}
      >
        <span class="w-1.5 h-1.5 rounded-full bg-emerald-400 flex-shrink-0"></span>
        <span>Reprog. (+{order.days_elapsed}d)</span>
      </button>
    {/if}
  {:else if !catalogsStore.slaSettings.enabled_tabs || !catalogsStore.slaSettings.enabled_tabs.includes(store.selectedTab)}
    <span class="text-[11px] tabular-nums text-slate-400" title={`${order.days_elapsed ?? 0} días transcurridos`}>
      {order.days_elapsed ?? 0}d
    </span>
  {:else if (order.days_elapsed ?? 0) >= catalogsStore.slaSettings.red_min_days}
    <span
      data-sla-critical="true"
      class={`inline-flex items-center gap-1 px-2.5 py-0.5 rounded-full text-[11px] font-semibold tabular-nums animate-pulse ${
        appSession.isDarkMode ? 'bg-rose-500/14 text-rose-300' : 'bg-rose-50 text-rose-700'
      }`}
      title={`Orden crítica: ${order.days_elapsed} días sin atención (Umbral rojo ≥ ${catalogsStore.slaSettings.red_min_days}d).`}
    >
      <svg class="w-3 h-3 text-rose-400 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/></svg>
      <span>{order.days_elapsed}d · Crítica</span>
    </span>
  {:else if (order.days_elapsed ?? 0) > catalogsStore.slaSettings.green_max_days}
    <span class={`inline-flex items-center gap-1.5 text-[11px] font-medium tabular-nums ${appSession.isDarkMode ? 'text-amber-400' : 'text-amber-700'}`} title={`Orden en atención: ${order.days_elapsed} días transcurridos (${catalogsStore.slaSettings.green_max_days + 1} a ${catalogsStore.slaSettings.yellow_max_days}d).`}>
      <span class="w-1.5 h-1.5 rounded-full bg-amber-400 flex-shrink-0"></span>
      <span>{order.days_elapsed}d · Atención</span>
    </span>
  {:else}
    <span class={`inline-flex items-center gap-1.5 text-[11px] font-medium tabular-nums ${appSession.isDarkMode ? 'text-emerald-400' : 'text-emerald-700'}`} title={`Orden al día: ${order.days_elapsed} días transcurridos (0 a ${catalogsStore.slaSettings.green_max_days}d).`}>
      <span class="w-1.5 h-1.5 rounded-full bg-emerald-400 flex-shrink-0"></span>
      <span>{order.days_elapsed}d · Al día</span>
    </span>
  {/if}

  {#if order.mct_status_name}
    <div class={isCard ? '' : 'mt-1'}>
      <span 
        class="px-2.5 py-0.5 rounded-full text-[10px] font-medium inline-flex items-center gap-1"
        style={getDynamicBadgeStyle(order.mct_status_color || '#8B5CF6')}
        title={`Etiqueta de Bitácora MCT: ${order.mct_status_name}`}
      >
        <span>MCT: {order.mct_status_name}</span>
      </span>
    </div>
  {/if}
{/snippet}

{#snippet orderStatusBlock(order: WorkOrder, isCard = false)}
  <div class="flex flex-col gap-1 items-start">
    {#if order.is_excluded_from_ense}
      <span class={`px-2.5 py-0.5 rounded-full text-[11px] font-medium inline-block ${
        appSession.isDarkMode ? 'bg-white/[0.07] text-slate-300' : 'bg-slate-100 text-slate-700'
      }`}>
        Fuera de Área
      </span>
      {#if order.exclusion_reason}
        <span class={`text-[10px] text-slate-400 truncate ${isCard ? 'max-w-full' : 'max-w-[140px]'}`} title={order.exclusion_reason}>
          {order.exclusion_reason}
        </span>
      {/if}
    {:else}
      {@const statusHex = sanitizeHexColor(order.jantrar_status_color, order.operational_category === 'EJECUTADA' ? '#10B981' : order.operational_category === 'ANULADA' ? '#F43F5E' : '#F59E0B')}
      <div class="flex flex-wrap items-center gap-1.5">
        <span
          class={`inline-flex items-center gap-1.5 text-[11px] font-semibold ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-800'}`}
          title={`Estado homologado JANTRAR: ${order.jantrar_status_name || order.operational_category || 'ABIERTA'}`}
        >
          <span class="w-2 h-2 rounded-full flex-shrink-0" style={`background-color: ${statusHex};`}></span>
          <span>{order.jantrar_status_name || (order.operational_category === 'EJECUTADA' ? 'EJECUTADA' : order.operational_category === 'ANULADA' ? 'ANULADA' : 'ABIERTA')}</span>
        </span>
        {#if (order.priority_level ?? 3) <= 2}
          {@const pm = getPriorityMeta(order.priority_level)}
          <span
            class="px-2 py-0.5 rounded-full text-[10px] font-semibold"
            style={getDynamicBadgeStyle(pm.color_hex)}
            title={`Prioridad ${pm.name}`}
          >
            {pm.name}
          </span>
        {/if}
      </div>

      <div class={`text-[10px] text-slate-500 font-medium truncate ${isCard ? 'max-w-full' : 'max-w-[160px]'}`} title={`${order.source_system || 'ORIGEN'}: ${order.jireh_official_status || 'Sin estado'}`}>
        <span class="font-semibold">{order.source_system || 'ORIGEN'}:</span> {order.jireh_official_status || 'Sin estado'}
      </div>
      {#if order.pending_outside_ense_request_id}
        <button
          type="button"
          onclick={(e) => { e.stopPropagation(); openOutsideEnseRequestsModule(); }}
          class={`inline-flex items-center gap-1 px-2 py-0.5 rounded-full text-[10px] font-semibold transition-colors cursor-pointer ${
            appSession.isDarkMode ? 'bg-amber-500/15 text-amber-300 hover:bg-amber-500/25' : 'bg-amber-50 text-amber-800 hover:bg-amber-100'
          }`}
          title={`Solicitud Fuera de Área pendiente de aprobación (${order.pending_outside_ense_by_name || 'Oficial'}): ${order.pending_outside_ense_reason || ''}`}
        >
          <span class="w-1.5 h-1.5 rounded-full bg-amber-400 flex-shrink-0 animate-pulse"></span>
          <span>Sol. Fuera Área</span>
        </button>
      {/if}
    {/if}
  </div>
{/snippet}

{#snippet orderAssignmentBlock(order: WorkOrder, isCard = false)}
  {#if store.selectedTab === 'pendientes' || store.selectedTab === 'programadas'}
    {#if appSession.canManageOrders}
      <SearchableTechSelect
        items={catalogsStore.technicians}
        value={order.scheduled_technician_id || ''}
        emptyLabel="-- Sin Asignar --"
        allowClear={true}
        variant="table"
        commitOnSelect={false}
        isDarkMode={appSession.isDarkMode}
        onchange={(newTechId) => store.promptInlineAssignTechnician(order, newTechId)}
      />
    {:else if order.scheduled_technician_name}
      <div class={`font-semibold text-xs text-[#0080FF] truncate ${isCard ? 'max-w-full' : 'max-w-[200px]'}`}>
        {order.scheduled_technician_name}
      </div>
    {:else}
      <div class="text-xs text-slate-500">-- Sin Asignar --</div>
    {/if}

    {#if order.jireh_official_tech}
      <div class={`text-[10px] text-slate-500 mt-1 truncate ${isCard ? 'max-w-full' : 'max-w-[170px]'}`} title={`${order.source_system || 'ORIGEN'}: ${order.jireh_official_tech}`}>
        <span class="font-medium">{order.source_system || 'ORIGEN'}:</span> {formatShortName(order.jireh_official_tech)}
      </div>
    {/if}

    {#if store.selectedTab === 'programadas' && order.tech_completion_status === 'MISMATCH'}
      <div class="mt-1">
        <span
          class={`text-[10px] font-semibold px-2 py-0.5 rounded-full inline-flex items-center gap-1 ${isCard ? 'max-w-full' : 'max-w-[195px]'} ${
            appSession.isDarkMode
              ? 'bg-rose-500/14 text-rose-300 border border-rose-500/25'
              : 'bg-rose-50 text-rose-700 border border-rose-200'
          }`}
          title={`En ${order.source_system || 'origen'} figura ${order.jireh_mapped_technician_name || order.jireh_official_tech || 'otro técnico'}, distinto al técnico asignado en ORDEXA (${order.scheduled_technician_name || 'N/A'})`}
        >
          <svg class="w-3 h-3 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/></svg>
          <span class="truncate">Discrepancia vs {order.source_system || 'origen'}</span>
        </span>
      </div>
    {/if}

    <div class="mt-1 flex items-center justify-between gap-1.5 flex-wrap">
      {#if order.mct_status_code === 'REPROGRAMADA'}
        <span class="text-[10px] text-purple-300 font-semibold flex items-center gap-1 truncate tabular-nums" title={`Cita pactada con cliente: ${formatDate(order.scheduled_date)}`}>
          <svg class="w-3 h-3 text-purple-400 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M8 7V3m8 4V3m-9 8h10M5 21h14a2 2 0 002-2V7a2 2 0 00-2-2H5a2 2 0 00-2 2v12a2 2 0 002 2z"/></svg>
          <span>Cita: {formatDate(order.scheduled_date)}</span>
        </span>
      {:else if order.scheduled_date}
        <span class={`text-[10px] font-medium flex items-center gap-1 truncate tabular-nums ${appSession.isDarkMode ? 'text-emerald-400' : 'text-emerald-700'}`} title={`Fecha programada: ${formatDate(order.scheduled_date)}`}>
          <svg class="w-3 h-3 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M8 7V3m8 4V3m-9 8h10M5 21h14a2 2 0 002-2V7a2 2 0 00-2-2H5a2 2 0 00-2 2v12a2 2 0 002 2z"/></svg>
          <span>Prog: {formatDate(order.scheduled_date)}</span>
        </span>
      {:else}
        <span class="text-[10px] text-slate-500">Sin fecha</span>
      {/if}

      {#if appSession.canManageOrders}
        <button 
          type="button"
          onclick={(e) => { e.stopPropagation(); store.openRescheduleModal(order); }}
          class={`text-[10px] px-2.5 py-0.5 rounded-full transition-colors font-medium flex items-center gap-1 cursor-pointer flex-shrink-0 ${
            appSession.isDarkMode
              ? 'bg-purple-500/14 hover:bg-purple-600 text-purple-300 hover:text-white'
              : 'bg-purple-50 hover:bg-purple-600 text-purple-700 hover:text-white'
          }`}
          title="Reprogramar fecha solicitada por el cliente"
        >
          <svg class="w-2.5 h-2.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M8 7V3m8 4V3m-9 8h10M5 21h14a2 2 0 002-2V7a2 2 0 00-2-2H5a2 2 0 00-2 2v12a2 2 0 002 2z"/></svg>
          <span>Reprogramar</span>
        </button>
      {/if}
    </div>

  {:else if store.selectedTab === 'finalizadas'}
    <div class={`font-semibold text-xs truncate ${isCard ? 'max-w-full' : 'max-w-[220px]'} ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`} title={order.jireh_official_tech || 'Sin técnico registrado'}>
      <span class="text-slate-500 font-medium">{order.source_system || 'ORIGEN'}:</span> {order.jireh_official_tech || 'Sin técnico registrado'}
    </div>

    {#if order.is_admin_origin_tech}
      <div class="mt-1 flex items-center gap-1.5 flex-wrap">
        <span
          class={`text-[10px] font-semibold px-2.5 py-0.5 rounded-full inline-flex items-center gap-1 ${
            appSession.isDarkMode
              ? 'bg-violet-500/14 text-violet-300'
              : 'bg-violet-50 text-violet-700'
          }`}
          title="Cola administrativa de Mesa de Control en el sistema origen (excluida automáticamente del mapeo de técnicos de campo)"
        >
          Cola Administrativa (MCT)
        </span>
      </div>
    {:else if order.jireh_mapped_technician_name}
      <div class="mt-1 flex items-center gap-1.5 flex-wrap">
        <span
          class={`text-[10px] font-medium px-2.5 py-0.5 rounded-full inline-flex items-center gap-1 ${
            appSession.isDarkMode
              ? 'bg-emerald-500/14 text-emerald-300'
              : 'bg-emerald-50 text-emerald-800'
          }`}
          title="Técnico vinculado en catálogo"
        >
          <svg class="w-3 h-3 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M13.828 10.172a4 4 0 00-5.656 0l-4 4a4 4 0 105.656 5.656l1.102-1.101m-.758-4.899a4 4 0 005.656 0l4-4a4 4 0 00-5.656-5.656l-1.1 1.1"/></svg>
          Vinculado: {order.jireh_mapped_technician_name} {order.jireh_mapped_contractor_name ? `(${order.jireh_mapped_contractor_name})` : ''}
        </span>
      </div>
    {:else if order.jireh_official_tech}
      <div class="mt-1 flex items-center gap-1.5">
        {#if appSession.canViewGovernance}
          <button 
            type="button"
            onclick={(e) => {
              e.stopPropagation();
              appSession.activeView = 'catalogs';
              appSession.adminScope = 'governance';
              appSession.adminGovSubtab = 'tech_mappings';
              appSession.adminCatalogSubtab = 'jireh_mappings';
              catalogsStore.jirehTechSearch = order.jireh_official_tech || '';
            }}
            class={`text-[10px] font-semibold px-2.5 py-0.5 rounded-full inline-flex items-center gap-1 transition-colors cursor-pointer ${
              appSession.isDarkMode
                ? 'bg-amber-500/14 hover:bg-amber-500/24 text-amber-300'
                : 'bg-amber-50 hover:bg-amber-100 text-amber-800'
            }`} 
            title={`Técnico de ${order.source_system || 'origen'} sin vincular al catálogo. Haz clic para vincularlo ahora.`}
          >
            <svg class="w-3 h-3 text-amber-500 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/></svg>
            <span>Sin vincular al catálogo</span>
          </button>
        {:else}
          <span class={`text-[10px] font-semibold px-2.5 py-0.5 rounded-full ${
            appSession.isDarkMode
              ? 'bg-amber-500/14 text-amber-300'
              : 'bg-amber-50 text-amber-800'
          }`}>
            Técnico sin homologar
          </span>
        {/if}
      </div>
    {/if}

    {#if order.scheduled_technician_name}
      <div class={`text-[10px] mt-1 truncate ${isCard ? 'max-w-full' : 'max-w-[200px]'} ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`} title={`Programado internamente a: ${order.scheduled_technician_name}`}>
        <span class="text-slate-500">Prog. Interno:</span> {order.scheduled_technician_name}
      </div>
    {/if}

    {#if order.tech_completion_status === 'MATCH'}
      <div class="mt-1">
        <span class={`text-[10px] font-medium px-2 py-0.5 rounded-full inline-flex items-center gap-1 ${
          appSession.isDarkMode
            ? 'bg-emerald-500/14 text-emerald-300'
            : 'bg-emerald-50 text-emerald-700'
        }`}>
          <svg class="w-3 h-3 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5" d="M5 13l4 4L19 7"/></svg>
          <span>Coincide con prog.</span>
        </span>
      </div>
    {:else if order.tech_completion_status === 'MISMATCH'}
      <div class="mt-1">
        <span
          class={`text-[10px] font-semibold px-2 py-0.5 rounded-full inline-flex items-center gap-1 ${
            appSession.isDarkMode
              ? 'bg-rose-500/14 text-rose-300'
              : 'bg-rose-50 text-rose-700'
          }`}
          title={`En origen liquidó ${order.jireh_mapped_technician_name || order.jireh_official_tech || 'otro técnico'}, distinto al programado (${order.scheduled_technician_name})`}
        >
          <svg class="w-3 h-3 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/></svg>
          <span>Discrepancia: prog. {formatShortName(order.scheduled_technician_name || '')}</span>
        </span>
      </div>
    {:else if order.tech_completion_status === 'UNLINKED'}
      <div class="mt-1">
        <span class={`text-[10px] font-semibold px-2 py-0.5 rounded-full inline-flex items-center gap-1 ${
          appSession.isDarkMode
            ? 'bg-amber-500/14 text-amber-300'
            : 'bg-amber-50 text-amber-800'
        }`}>
          <svg class="w-3 h-3 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/></svg>
          <span>Sin homologar vs prog.</span>
        </span>
      </div>
    {:else if order.tech_completion_status === 'ADMIN_ORIGIN'}
      <div class="mt-1">
        <span class={`text-[10px] font-semibold px-2 py-0.5 rounded-full inline-flex items-center gap-1 ${
          appSession.isDarkMode
            ? 'bg-amber-500/14 text-amber-300'
            : 'bg-amber-50 text-amber-800'
        }`}>
          <svg class="w-3 h-3 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/></svg>
          <span>Liquidada en Cola MCT</span>
        </span>
      </div>
    {/if}

  {:else if store.selectedTab === 'anuladas'}
    <div class={`font-semibold text-xs truncate ${isCard ? 'max-w-full' : 'max-w-[200px]'} ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`} title={order.jireh_official_tech || 'Sin técnico registrado'}>
      <span class="text-slate-500 font-medium">{order.source_system || 'ORIGEN'}:</span> {order.jireh_official_tech || 'Sin técnico'}
    </div>
    {#if order.scheduled_technician_name}
      <div class={`text-[10px] text-slate-400 mt-0.5 truncate ${isCard ? 'max-w-full' : 'max-w-[200px]'}`}>
        <span class="text-slate-500">Prog. Interno:</span> {order.scheduled_technician_name}
      </div>
    {/if}

  {:else if store.selectedTab === 'fuera_ense'}
    <div class={`space-y-1.5 ${isCard ? 'w-full' : 'max-w-[260px]'}`}>
      <div class={`text-xs font-medium truncate ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`} title={order.exclusion_reason || 'Sin motivo especificado'}>
        {order.exclusion_reason || 'Sin motivo especificado'}
      </div>
      <div class="flex items-center gap-1.5 flex-wrap">
        {#if appSession.canMoveOutOfEnse || appSession.canDeleteOrders}
          {#if appSession.canMoveOutOfEnse}
            <button
              type="button"
              onclick={(e) => { e.stopPropagation(); store.handleRestoreToEnse([order.id]); }}
              disabled={store.isRestoringToEnse}
              class={`inline-flex items-center gap-1 px-2.5 py-1 rounded-full text-[11px] font-medium transition-colors cursor-pointer ${
                appSession.isDarkMode
                  ? 'bg-emerald-500/14 hover:bg-emerald-600 text-emerald-300 hover:text-white'
                  : 'bg-emerald-50 hover:bg-emerald-600 text-emerald-700 hover:text-white'
              }`}
              title="Reincorporar esta orden a la Mesa de Control"
            >
              <svg class="w-3 h-3" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M3 10h10a8 8 0 018 8v2M3 10l6 6m-6-6l6-6"/></svg>
              <span>Reincorporar</span>
            </button>
          {/if}
          {#if appSession.canDeleteOrders}
            <button
              type="button"
              onclick={(e) => { e.stopPropagation(); store.handleDeleteOrder(order); }}
              disabled={store.isDeletingOrders}
              class={`inline-flex items-center gap-1 px-2.5 py-1 rounded-full text-[11px] font-medium transition-colors cursor-pointer ${
                appSession.isDarkMode
                  ? 'bg-rose-500/14 hover:bg-rose-600 text-rose-300 hover:text-white'
                  : 'bg-rose-50 hover:bg-rose-600 text-rose-700 hover:text-white'
              }`}
              title="Eliminar permanentemente esta orden de la base de datos"
            >
              <svg class="w-3 h-3" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"/></svg>
              <span>Eliminar</span>
            </button>
          {/if}
        {:else}
          <span class="text-[10px] text-slate-400">Solo lectura (Supervisión)</span>
        {/if}
      </div>
    </div>

  {:else}
    {#if order.scheduled_technician_name}
      <div class={`font-semibold text-xs text-[#0080FF] truncate ${isCard ? 'max-w-full' : 'max-w-[200px]'}`}>{order.scheduled_technician_name}</div>
    {:else}
      <div class="text-xs text-slate-500">-- Sin Asignar --</div>
    {/if}
    {#if order.jireh_official_tech}
      <div class={`text-[10px] text-slate-400 mt-0.5 truncate ${isCard ? 'max-w-full' : 'max-w-[200px]'}`} title={`${order.source_system || 'ORIGEN'}: ${order.jireh_official_tech}`}>
        <span class="text-slate-500 font-medium">{order.source_system || 'ORIGEN'}:</span> {formatShortName(order.jireh_official_tech)}
      </div>
    {/if}
    {#if order.scheduled_date}
      <div class={`text-[10px] font-medium mt-0.5 tabular-nums ${appSession.isDarkMode ? 'text-emerald-400' : 'text-emerald-700'}`}>
        Prog: {formatDate(order.scheduled_date)}
      </div>
    {/if}
  {/if}
{/snippet}

{#snippet orderActionButtons(order: WorkOrder, fullWidth = false)}
  <div class={`flex items-center gap-1.5 ${fullWidth ? 'w-full' : 'justify-center'}`}>
    <button 
      type="button"
      onclick={() => store.openOrderDetail(order, 'overview')}
      class={`${fullWidth ? 'flex-1 py-1.5' : 'px-3 py-1'} rounded-full font-medium text-[11px] transition-colors cursor-pointer whitespace-nowrap ${
        appSession.isDarkMode
          ? 'bg-white/[0.07] hover:bg-[#0080FF] text-slate-200 hover:text-white'
          : 'bg-slate-100 hover:bg-[#0080FF] text-slate-800 hover:text-white'
      }`}
      title="Ver ficha técnica completa, observaciones de origen y registrar gestión"
    >
      Ver ficha
    </button>
    <button
      type="button"
      onclick={() => store.openOrderDetail(order, 'history')}
      class={`${fullWidth ? 'flex-1 justify-center py-1.5' : 'px-2.5 py-1'} rounded-full font-medium text-[11px] transition-colors cursor-pointer inline-flex items-center gap-1 whitespace-nowrap ${
        appSession.isDarkMode
          ? 'bg-sky-500/12 hover:bg-sky-600 text-sky-300 hover:text-white'
          : 'bg-sky-50 hover:bg-[#0080FF] text-sky-700 hover:text-white'
      }`}
      title="Ver historial completo / logs de esta OT (SmartOLT)"
    >
      <svg class="w-3 h-3 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z"/></svg>
      <span>Historial</span>
    </button>
  </div>
{/snippet}

        <div data-orders-view="true" class="flex flex-col flex-1 lg:min-h-0 gap-2">
          
          <!-- PESTAÑAS OPERATIVAS PRINCIPALES (REORDENABLES COMO NAVEGADOR) -->
          <div class={`border-b flex flex-wrap sm:flex-nowrap items-center justify-between gap-x-2 gap-y-1 flex-shrink-0 ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
            <div
              data-orders-tabs="true"
              role="tablist"
              tabindex="-1"
              aria-label="Pestañas operativas de órdenes"
              ondragover={(e) => appSession.handleTabContainerDragOver('orders', e)}
              ondrop={(e) => appSession.commitTabReorder('orders', undefined, e)}
              class="w-full sm:w-auto sm:flex-1 min-w-0 flex items-center gap-0.5 overflow-x-auto [scrollbar-width:none] [-ms-overflow-style:none] [&::-webkit-scrollbar]:hidden"
            >
              {#each appSession.ordersTabOrder as tabKey (tabKey)}
                {@const isDraggingThis = appSession.draggingTabBar === 'orders' && appSession.draggingTabKey === tabKey}
                {@const dropSide = appSession.tabDropTarget?.bar === 'orders' && appSession.tabDropTarget.key === tabKey ? appSession.tabDropTarget.side : undefined}
                <button
                  type="button"
                  role="tab"
                  aria-selected={store.selectedTab === tabKey}
                  draggable="true"
                  data-tab-key={tabKey}
                  data-tab-dragging={isDraggingThis ? 'true' : undefined}
                  data-drop-side={dropSide}
                  ondragstart={(e) => appSession.handleTabDragStart('orders', tabKey, e)}
                  ondragover={(e) => appSession.handleTabDragOver('orders', tabKey, e)}
                  ondrop={(e) => appSession.commitTabReorder('orders', tabKey, e)}
                  ondragend={appSession.handleTabDragEnd}
                  onkeydown={(e) => appSession.handleTabKeyReorder('orders', tabKey, e)}
                  onclick={() => {
                    if (Date.now() < appSession.suppressTabClickUntil) return;
                    store.handleTabChange(tabKey);
                  }}
                  title={tabKey === 'fuera_ense'
                    ? 'Órdenes apartadas fuera del área operativa (aisladas) · Arrastra para acomodar esta pestaña'
                    : 'Arrastra para acomodar esta pestaña a tu gusto (se guarda automáticamente en tu cuenta)'}
                  class={`flex items-center gap-1 px-2 xl:px-2.5 py-2 text-xs border-b-2 transition-colors whitespace-nowrap select-none ${
                    isDraggingThis ? 'cursor-grabbing' : 'cursor-pointer'
                  } ${
                    store.selectedTab === tabKey
                      ? 'border-[#0080FF] text-[#0080FF] font-semibold'
                      : appSession.isDarkMode
                        ? 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-700 font-medium'
                        : 'border-transparent text-slate-600 hover:text-slate-900 hover:border-slate-300 font-medium'
                  }`}
                >
                {#if tabKey === 'todas'}
                  <svg class="w-3.5 h-3.5 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                    <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 6h16M4 10h16M4 14h16M4 18h16"/>
                  </svg>
                  <span>Todas las órdenes</span>
                  <span class={`text-[11px] px-2 py-0.5 rounded-full font-semibold tabular-nums leading-none ${
                    store.selectedTab === 'todas'
                      ? 'bg-[#0080FF]/15 text-[#0080FF]'
                      : appSession.isDarkMode ? 'bg-white/[0.06] text-slate-300' : 'bg-slate-200/80 text-slate-700'
                  }`}>
                    {store.countPendientes + store.countProgramadas + store.countFinalizadas + store.countAnuladas}
                  </span>
                {:else if tabKey === 'pendientes'}
                  <svg class="w-3.5 h-3.5 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                    <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z"/>
                  </svg>
                  <span>Abiertas</span>
                  <span class={`text-[11px] px-2 py-0.5 rounded-full font-semibold tabular-nums leading-none ${
                    store.selectedTab === 'pendientes'
                      ? 'bg-amber-500/18 text-amber-400'
                      : appSession.isDarkMode ? 'bg-white/[0.06] text-amber-400/90' : 'bg-amber-100 text-amber-800'
                  }`}>
                    {store.countPendientes}
                  </span>
                {:else if tabKey === 'programadas'}
                  <svg class="w-3.5 h-3.5 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                    <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M17 20h5v-2a3 3 0 00-5.356-1.857M17 20H7m10 0v-2c0-.656-.126-1.283-.356-1.857M7 20H2v-2a3 3 0 015.356-1.857M7 20v-2c0-.656.126-1.283.356-1.857m0 0a5.002 5.002 0 019.288 0M15 7a3 3 0 11-6 0 3 3 0 016 0z"/>
                  </svg>
                  <span>OT con técnicos</span>
                  <span class={`text-[11px] px-2 py-0.5 rounded-full font-semibold tabular-nums leading-none ${
                    store.selectedTab === 'programadas'
                      ? 'bg-sky-500/18 text-sky-400'
                      : appSession.isDarkMode ? 'bg-white/[0.06] text-sky-400/90' : 'bg-sky-100 text-sky-800'
                  }`}>
                    {store.countProgramadas}
                  </span>
                  {@render mismatchTabBadge(
                    store.countScheduledTechMismatch,
                    `${store.countScheduledTechMismatch} orden(es) con técnico homologado en origen distinto al técnico asignado en ORDEXA`
                  )}
                {:else if tabKey === 'finalizadas'}
                  <svg class="w-3.5 h-3.5 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                    <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12l2 2 4-4m6 2a9 9 0 11-18 0 9 9 0 0118 0z"/>
                  </svg>
                  <span>OT ejecutadas</span>
                  <span class={`text-[11px] px-2 py-0.5 rounded-full font-semibold tabular-nums leading-none ${
                    store.selectedTab === 'finalizadas'
                      ? 'bg-emerald-500/18 text-emerald-400'
                      : appSession.isDarkMode ? 'bg-white/[0.06] text-emerald-400/90' : 'bg-emerald-100 text-emerald-800'
                  }`}>
                    {store.countFinalizadas}
                  </span>
                  {@render mismatchTabBadge(
                    store.countTechMismatch,
                    `${store.countTechMismatch} orden(es) ejecutadas donde el técnico que liquidó en origen difiere del técnico programado internamente`
                  )}
                {:else if tabKey === 'anuladas'}
                  <svg class="w-3.5 h-3.5 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                    <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M10 14l2-2m0 0l2-2m-2 2l-2-2m2 2l2 2m7-2a9 9 0 11-18 0 9 9 0 0118 0z"/>
                  </svg>
                  <span>Anuladas</span>
                  <span class={`text-[11px] px-2 py-0.5 rounded-full font-semibold tabular-nums leading-none ${
                    store.selectedTab === 'anuladas'
                      ? 'bg-rose-500/18 text-rose-400'
                      : appSession.isDarkMode ? 'bg-white/[0.06] text-rose-400/90' : 'bg-rose-100 text-rose-800'
                  }`}>
                    {store.countAnuladas}
                  </span>
                {:else if tabKey === 'fuera_ense'}
                  <svg class="w-3.5 h-3.5 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                    <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M18.364 18.364A9 9 0 005.636 5.636m12.728 12.728A9 9 0 015.636 5.636m12.728 12.728L5.636 5.636"/>
                  </svg>
                  <span>Fuera de Área</span>
                  <span class={`text-[11px] px-2 py-0.5 rounded-full font-semibold tabular-nums leading-none ${
                    store.selectedTab === 'fuera_ense'
                      ? appSession.isDarkMode ? 'bg-slate-700 text-slate-100' : 'bg-slate-700 text-white'
                      : appSession.isDarkMode ? 'bg-white/[0.06] text-slate-300' : 'bg-slate-200/80 text-slate-700'
                  }`}>
                    {store.countFueraEnse}
                  </span>
                {/if}
              </button>
            {/each}
            </div>

            {#if !appSession.canManageOrders}
              <span
                class={`flex items-center gap-1 px-2.5 py-1 rounded-full text-[11px] font-semibold whitespace-nowrap flex-shrink-0 mb-1 border ${
                  appSession.isDarkMode
                    ? 'bg-sky-500/12 border-sky-500/30 text-sky-300'
                    : 'bg-sky-50 border-sky-200 text-sky-700'
                }`}
                title="Tu nivel de acceso permite consultar órdenes sin modificar programación ni prioridades"
              >
                Solo vista
              </span>
            {/if}
            {#if activeSweepSummary}
              <div
                class={`${appSession.canManageOrders ? 'ml-auto' : ''} flex items-center gap-1.5 px-2.5 py-1 rounded-full text-[11px] font-medium whitespace-nowrap flex-shrink-0 tabular-nums mb-1 ${
                  appSession.isDarkMode
                    ? 'bg-white/[0.05] text-slate-300'
                    : 'bg-slate-100 text-slate-700'
                }`}
                title={activeSweepTooltip}
              >
                <svg class="w-3.5 h-3.5 text-slate-400 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z"/>
                </svg>
                <span>
                  Corte <strong class={appSession.isDarkMode ? 'text-white' : 'text-slate-900'}>{activeSweepSummary.systemLabel}</strong>:
                  {activeSweepSummary.sweepAt ? formatSweepDate(activeSweepSummary.sweepAt, false) : 'Sin registro'}
                </span>
              </div>
            {/if}
          </div>

          <!-- BARRA COMPACTA DE BÚSQUEDA Y FILTROS -->
          <div class={`border rounded-xl p-2.5 flex flex-col gap-2 relative flex-shrink-0 ${
            appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'
          }`}>
            <!-- SECCIÓN 1: BÚSQUEDA LIMPIA + AUDITORÍA + IMPORTAR -->
            <div class="flex flex-wrap lg:flex-nowrap items-center gap-2 w-full">
              <form onsubmit={store.handleSearch} class="flex flex-nowrap items-center gap-1.5 sm:gap-2 w-full sm:flex-1 sm:min-w-[280px] lg:w-auto lg:min-w-0">
                <div class="relative flex-1 min-w-0 flex items-center">
                <!-- BOTÓN DESPLEGABLE DE FILTRO ESPECIAL / ÁMBITO -->
                <div class="relative shrink-0" bind:this={store.scopeDropdownRef}>
                  <button
                    type="button"
                    onclick={(e) => { e.stopPropagation(); store.isScopeMenuOpen = !store.isScopeMenuOpen; }}
                    class={`h-8 pl-2.5 sm:pl-3 pr-2 sm:pr-2.5 rounded-l-full border border-r-0 text-xs font-medium flex items-center gap-1 sm:gap-1.5 transition-colors cursor-pointer select-none whitespace-nowrap ${
                      store.searchScope === 'notes'
                        ? 'bg-amber-500/15 border-amber-500/60 text-amber-300 font-semibold'
                        : store.searchScope !== 'all'
                          ? 'bg-[#0080FF]/15 border-[#0080FF] text-[#0080FF] font-semibold'
                          : appSession.isDarkMode
                            ? 'bg-white/[0.06] border-white/[0.1] text-slate-300 hover:bg-white/[0.1] hover:text-white'
                            : 'bg-slate-100 border-slate-200 text-slate-700 hover:bg-slate-200/70'
                    }`}
                    title="Desplegar opciones de búsqueda especial para usar en este mismo campo"
                  >
                    <svg class="w-3.5 h-3.5 opacity-75" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 6V4m0 2a2 2 0 100 4m0-4a2 2 0 110 4m-6 8a2 2 0 100-4m0 4a2 2 0 110-4m0 4v2m0-6V4m6 6v10m6-2a2 2 0 100-4m0 4a2 2 0 110-4m0 4v2m0-6V4"/>
                    </svg>
                    <span>
                      <span class="hidden sm:inline">{store.searchScope === 'all' ? 'Buscar en: ' : 'En: '}</span>{store.searchScope === 'all' ? 'Todo' : store.getCurrentScopeOption(store.searchScope).badge}
                    </span>
                    <svg class={`w-3 h-3 opacity-60 ml-0.5 transition-transform duration-150 ${store.isScopeMenuOpen ? 'rotate-180' : ''}`} fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 9l-7 7-7-7"/>
                    </svg>
                  </button>

                  {#if store.isScopeMenuOpen}
                    <div 
                      class={`absolute left-0 top-full mt-1.5 z-40 w-64 max-w-[calc(100vw-2rem)] max-h-[65vh] overflow-y-auto rounded-xl border shadow-lg py-1 animate-in fade-in duration-100 ${
                        appSession.isDarkMode 
                          ? 'bg-[#0d1424] border-slate-700 text-slate-200 shadow-black/50' 
                          : 'bg-white border-slate-200 text-slate-800 shadow-slate-900/10'
                      }`}
                    >
                      <div class={`px-3 py-1.5 text-[11px] font-semibold border-b mb-1 flex items-center justify-between ${
                        appSession.isDarkMode ? 'text-slate-400 border-slate-800' : 'text-slate-500 border-slate-200'
                      }`}>
                        <span>Ámbito de búsqueda</span>
                        {#if store.searchScope !== 'all'}
                          <button
                            type="button"
                            onclick={(e) => { e.stopPropagation(); store.selectSearchScope('all'); }}
                            class="text-[11px] text-[#0080FF] hover:underline cursor-pointer font-medium"
                          >
                            Restablecer
                          </button>
                        {/if}
                      </div>

                      {#each store.scopeOptions as opt}
                        <button
                          type="button"
                          onclick={(e) => { e.stopPropagation(); store.selectSearchScope(opt.id); }}
                          class={`w-full text-left px-3 py-2 text-xs flex items-center justify-between transition-colors cursor-pointer ${
                            store.searchScope === opt.id
                              ? 'bg-[#0080FF]/12 text-[#0080FF] font-semibold border-l-2 border-[#0080FF]'
                              : appSession.isDarkMode
                                ? 'hover:bg-slate-800/80 text-slate-300 hover:text-white'
                                : 'hover:bg-slate-100 text-slate-700 hover:text-slate-900'
                          }`}
                        >
                          <div class="flex flex-col pr-2">
                            <span class="font-medium text-xs leading-snug">{opt.label}</span>
                            <span class={`text-[10px] ${store.searchScope === opt.id ? 'opacity-80' : 'text-slate-400'}`}>
                              {opt.description}
                            </span>
                          </div>
                          {#if store.searchScope === opt.id}
                            <svg class="w-4 h-4 text-[#0080FF] shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5" d="M5 13l4 4L19 7"/>
                            </svg>
                          {/if}
                        </button>
                      {/each}
                    </div>
                  {/if}
                </div>

                <!-- INPUT PRINCIPAL DEL BUSCADOR -->
                <div class="relative flex-1 min-w-0">
                  <input 
                    type="text" 
                    bind:this={store.searchInputRef}
                    bind:value={store.searchQuery}
                    placeholder={store.getCurrentScopeOption(store.searchScope).placeholder} 
                    class={`w-full h-8 rounded-r-full px-3 py-1.5 pl-8 pr-8 text-xs transition-colors focus:outline-none focus:ring-1 focus:ring-[#0080FF] ${
                      appSession.isDarkMode 
                        ? 'bg-white/[0.03] border border-white/[0.1] text-slate-100 placeholder-slate-500 focus:border-[#0080FF]' 
                        : 'bg-slate-50 border border-slate-200 text-slate-800 placeholder-slate-400 focus:border-[#0080FF]'
                    }`}
                  />
                  <svg class={`w-3.5 h-3.5 absolute left-2.5 top-2.5 ${appSession.isDarkMode ? 'text-slate-500' : 'text-slate-400'}`} fill="none" stroke="currentColor" viewBox="0 0 24 24">
                    <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"/>
                  </svg>
                  {#if store.searchQuery}
                    <button
                      type="button"
                      onclick={() => { store.searchQuery = ''; store.currentPage = 1; store.loadOrders(); }}
                      class="absolute right-2.5 top-2.5 text-slate-500 hover:text-white cursor-pointer"
                      title="Borrar texto de búsqueda"
                    >
                      <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                        <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"/>
                      </svg>
                    </button>
                  {/if}
                </div>
              </div>

                <button
                  type="submit"
                  class={`h-8 px-3 sm:px-4 rounded-full text-xs font-semibold cursor-pointer transition-colors whitespace-nowrap flex-shrink-0 ${
                    appSession.isDarkMode
                      ? 'bg-white/[0.08] hover:bg-white/[0.14] text-slate-100'
                      : 'bg-slate-100 hover:bg-slate-200 text-slate-800'
                  }`}
                >
                  Buscar
                </button>
              </form>

              {#if store.selectedTab === 'programadas' || store.selectedTab === 'finalizadas'}
                <!-- SMART FILTER: AUDITORÍA TÉCNICO EN PROGRAMADAS Y EJECUTADAS (INLINE CON BUSCADOR) -->
                <div class="flex-shrink-0">
                  <SmartFilterDropdown
                    label="Auditoría Técnico"
                    items={store.techAuditFilterOptions}
                    bind:selected={store.selectedTechAudits}
                    bind:mode={store.techAuditFilterMode}
                    isDarkMode={appSession.isDarkMode}
                    align="right"
                    dropdownAlignClass="left-0 lg:left-auto lg:right-0"
                    dropdownWidthClass="w-72"
                    triggerClass="h-8 px-3 whitespace-nowrap"
                    placeholder="Buscar criterio de auditoría..."
                    title={store.selectedTab === 'programadas'
                      ? 'Auditar coincidencia entre el técnico homologado del sistema de origen y el técnico asignado en ORDEXA (Incluir / Excluir)'
                      : 'Auditar coincidencia entre el técnico programado internamente y quien liquidó la OT en origen (Incluir / Excluir)'}
                    onchange={() => { store.currentPage = 1; store.loadOrders(); }}
                  />
                </div>
              {/if}

              {#if appSession.canViewImport}
                <!-- BOTÓN IMPORTAR -->
                <button
                  type="button"
                  onclick={() => appSession.activeView = 'import'}
                  data-import-btn="true"
                  class="h-8 px-4 bg-[#0080FF] hover:bg-[#0070E0] text-white font-semibold text-xs rounded-full transition-colors flex items-center gap-1.5 cursor-pointer whitespace-nowrap flex-shrink-0"
                  title="Importar archivo de órdenes de trabajo"
                >
                  <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 16v1a3 3 0 003 3h10a3 3 0 003-3v-1m-4-8l-4-4m0 0L8 8m4-4v12"></path></svg>
                  <span>Importar</span>
                </button>
              {/if}
            </div>

            <!-- SECCIÓN 2: BARRA DE FILTROS CATEGÓRICOS (ALINEADA Y UNIFORME) -->
            <div class={`flex flex-wrap items-center gap-1.5 pt-2 border-t ${appSession.isDarkMode ? 'border-slate-800/70' : 'border-slate-200/80'}`}>
              <!-- SMART FILTER: TIPO DE ORDEN -->
              <SmartFilterDropdown
                label="Tipo Orden"
                items={catalogsStore.orderTypeOptions}
                bind:selected={store.selectedOrderTypes}
                bind:mode={store.orderTypeFilterMode}
                isDarkMode={appSession.isDarkMode}
                align="left"
                placeholder="Buscar tipo de orden..."
                onchange={() => { store.currentPage = 1; store.loadOrders(); }}
              />

              <!-- SMART FILTER: TÉCNICOS -->
              <SmartFilterDropdown
                label="Técnicos"
                items={store.selectedTab === 'programadas'
                  ? catalogsStore.scheduledTechnicianOptions
                  : catalogsStore.technicianOptions}
                bind:selected={store.selectedTechnicians}
                bind:mode={store.technicianFilterMode}
                isDarkMode={appSession.isDarkMode}
                align="left"
                dropdownWidthClass="w-96"
                placeholder="Buscar técnico..."
                onchange={() => { store.currentPage = 1; store.loadOrders(); }}
              />

              <!-- SMART FILTER: EMPRESAS / PROVEEDORES -->
              <SmartFilterDropdown
                label="Empresas"
                items={catalogsStore.companyOptions}
                bind:selected={store.selectedCompanies}
                bind:mode={store.companyFilterMode}
                isDarkMode={appSession.isDarkMode}
                align="left"
                placeholder="Buscar empresa..."
                onchange={() => { store.currentPage = 1; store.loadOrders(); }}
              />

              <!-- SMART FILTER: SECTORES -->
              <SmartFilterDropdown
                label="Sectores"
                items={catalogsStore.sectorOptions}
                bind:selected={store.selectedSectors}
                bind:mode={store.sectorFilterMode}
                isDarkMode={appSession.isDarkMode}
                align="left"
                placeholder="Buscar sector..."
                title="Filtrar por sector operativo vinculado o sin sectorizar"
                onchange={() => { store.currentPage = 1; store.loadOrders(); }}
              />

              <!-- SMART FILTER: SITUACIÓN MCT -->
              <SmartFilterDropdown
                label="Situación MCT"
                items={catalogsStore.mctStatusOptions}
                bind:selected={store.selectedMctStatuses}
                bind:mode={store.mctStatusFilterMode}
                isDarkMode={appSession.isDarkMode}
                align="left"
                placeholder="Buscar situación MCT..."
                title="Filtrar por situación de gestión MCT"
                onchange={() => { store.currentPage = 1; store.loadOrders(); }}
              />

              <!-- SMART FILTER: SLA / ANTIGÜEDAD -->
              <SmartFilterDropdown
                label="SLA"
                items={catalogsStore.antiquityOptions}
                bind:selected={store.selectedAntiquities}
                bind:mode={store.antiquityFilterMode}
                isDarkMode={appSession.isDarkMode}
                align="left"
                placeholder="Buscar SLA..."
                title="Filtrar por tiempo transcurrido o reprogramación"
                onchange={() => { store.currentPage = 1; store.loadOrders(); }}
              />

              <!-- SMART FILTER: PRIORIDAD OPERATIVA (7.7) -->
              <SmartFilterDropdown
                label="Prioridad"
                items={catalogsStore.priorityOptions}
                bind:selected={store.selectedPriorities}
                bind:mode={store.priorityFilterMode}
                isDarkMode={appSession.isDarkMode}
                align="left"
                placeholder="Filtrar prioridad..."
                title="Filtrar órdenes por nivel de prioridad operativa"
                onchange={() => { store.currentPage = 1; store.loadOrders(); }}
              />

              <!-- SMART FILTER: SISTEMA DE ORIGEN -->
              {#if catalogsStore.systems.length > 0}
                <SmartFilterDropdown
                  label="Sistema"
                  items={catalogsStore.systemFilterOptions}
                  bind:selected={store.selectedSourceSystems}
                  bind:mode={store.sourceSystemFilterMode}
                  isDarkMode={appSession.isDarkMode}
                  dropdownWidthClass="w-60"
                  placeholder="Buscar sistema..."
                  title="Filtrar órdenes según el sistema de gestión de origen (Incluir / Excluir)"
                  onchange={() => { store.currentPage = 1; store.loadOrders(); }}
                />
              {/if}

              <!-- BOTÓN RESET RÁPIDO DE FILTROS (ORIGINAL Y ÚNICO) -->
              {#if store.hasActiveFilters}
                <button
                  type="button"
                  onclick={store.resetAllDashboardFilters}
                  title="Restablecer todos los filtros y búsqueda"
                  class={`px-3 py-1.5 rounded-full text-xs font-medium transition-colors flex items-center gap-1 cursor-pointer ${
                    appSession.isDarkMode
                      ? 'bg-rose-500/12 hover:bg-rose-500/20 text-rose-300'
                      : 'bg-rose-50 hover:bg-rose-100 text-rose-700'
                  }`}
                >
                  <svg class="w-3.5 h-3.5 text-rose-400" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                    <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"></path>
                  </svg>
                  <span>Limpiar</span>
                </button>
              {/if}
            </div>
          </div>

          <!-- TABLA CENTRAL (ESCRITORIO) Y TARJETAS TÁCTILES (MÓVIL/TABLET) -->
          <div class={`flex-1 lg:min-h-0 flex flex-col border rounded-xl overflow-hidden ${
            appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'
          }`}>
            {#if store.unlinkedBasesCount > 0}
              <!-- VISTA PROTEGIDA POR SUCURSALES JIREH SIN VINCULAR (PERFECTAMENTE CENTRADA) -->
              <div class="py-16 px-6 flex flex-col items-center justify-center text-center space-y-4 max-w-xl mx-auto animate-in fade-in duration-150">
                <div class="w-12 h-12 rounded-lg bg-rose-500/12 border border-rose-500/30 text-rose-400 flex items-center justify-center">
                  <svg class="w-6 h-6" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 15v2m-6 4h12a2 2 0 002-2v-6a2 2 0 00-2-2H6a2 2 0 00-2 2v6a2 2 0 002 2zm10-10V7a4 4 0 00-8 0v4h8z"/></svg>
                </div>
                <div class="space-y-1.5">
                  <h4 class={`text-sm font-semibold ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>Visualización protegida: bases sin vincular</h4>
                  <p class={`text-xs leading-relaxed max-w-lg mx-auto ${appSession.isDarkMode ? 'text-rose-200/90' : 'text-rose-700'}`}>
                    Se detectan <strong>{store.unlinkedOrdersCount} órdenes de trabajo</strong> correspondientes a sucursales de origen que aún no han sido vinculadas a una base interna ({store.unlinkedBaseNames.join(', ')}).
                  </p>
                  <p class="text-[11px] text-slate-400 leading-relaxed max-w-lg mx-auto">
                    Por políticas de seguridad y control operativo, los datos no se muestran hasta que la sucursal sea vinculada al catálogo interno.
                  </p>
                </div>
                <button
                  type="button"
                  onclick={appSession.goToBranchMappings}
                  class="inline-flex items-center gap-2 px-4 py-2 rounded-md bg-rose-600 hover:bg-rose-500 text-white font-semibold text-xs transition-colors cursor-pointer"
                >
                  <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M13.828 10.172a4 4 0 00-5.656 0l-4 4a4 4 0 105.656 5.656l1.102-1.101m-.758-4.899a4 4 0 005.656 0l4-4a4 4 0 00-5.656-5.656l-1.1 1.1"/></svg>
                  <span>Vincular sucursales en catálogo</span>
                </button>
              </div>
            {:else if store.unlinkedStatusesCount > 0}
              <!-- VISTA PROTEGIDA POR ESTADOS EXTERNOS SIN VINCULAR (PERFECTAMENTE CENTRADA) -->
              <div class="py-16 px-6 flex flex-col items-center justify-center text-center space-y-4 max-w-xl mx-auto animate-in fade-in duration-150">
                <div class="w-12 h-12 rounded-lg bg-amber-500/12 border border-amber-500/30 text-amber-400 flex items-center justify-center">
                  <svg class="w-6 h-6" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/></svg>
                </div>
                <div class="space-y-1.5">
                  <h4 class={`text-sm font-semibold ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>Visualización protegida: estados sin homologar</h4>
                  <p class={`text-xs leading-relaxed max-w-lg mx-auto ${appSession.isDarkMode ? 'text-amber-200/90' : 'text-amber-800'}`}>
                    Se detectan estados en los archivos de origen que aún no han sido homologados a las situaciones operativas de JANTRAR ({store.unlinkedStatusNames.join(', ')}).
                  </p>
                  <p class="text-[11px] text-slate-400 leading-relaxed max-w-lg mx-auto">
                    Para clasificar y visualizar correctamente las órdenes en sus pestañas operativas (Abiertas, En Ejecución, OT Ejecutadas, Anuladas), debes vincular los estados de origen.
                  </p>
                </div>
                <button
                  type="button"
                  onclick={appSession.goToStatusMappings}
                  class="inline-flex items-center gap-2 px-4 py-2 rounded-md bg-amber-600 hover:bg-amber-500 text-white font-semibold text-xs transition-colors cursor-pointer"
                >
                  <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M13.828 10.172a4 4 0 00-5.656 0l-4 4a4 4 0 105.656 5.656l1.102-1.101m-.758-4.899a4 4 0 005.656 0l4-4a4 4 0 00-5.656-5.656l-1.1 1.1"/></svg>
                  <span>Vincular estados en catálogo</span>
                </button>
              </div>
            {:else}
              {#if store.selectedTab === 'fuera_ense'}
                <!-- BANNER INFORMATIVO Y ACCIONES GLOBALES DE FUERA DE ÁREA -->
                <div class={`px-3.5 py-2 border-b flex flex-wrap items-center justify-between gap-3 text-xs ${
                  appSession.isDarkMode ? 'bg-slate-900/70 border-slate-800' : 'bg-slate-50 border-slate-200'
                }`}>
                  <div class={`flex items-center gap-2 ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>
                    <svg class="w-4 h-4 text-slate-400 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M13 16h-1v-4h-1m1-4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z"/></svg>
                    <span>
                      Órdenes apartadas en Fuera de Área (<strong class="tabular-nums">{store.countFueraEnse} OTs</strong>). No computan en el Dashboard analítico. {#if appSession.canMoveOutOfEnse}Puedes <strong>reincorporarlas</strong> a Mesa de Control{#if appSession.canDeleteOrders} o <strong>eliminarlas</strong> permanentemente{/if}.{/if}
                    </span>
                  </div>
                  {#if store.countFueraEnse > 0 && appSession.canDeleteOrders}
                    <button
                      type="button"
                      onclick={store.handleDeleteAllExcludedOrders}
                      disabled={store.isDeletingOrders}
                      class="px-2.5 py-1 rounded-md bg-rose-500/12 hover:bg-rose-500/20 text-rose-400 border border-rose-500/30 font-semibold text-xs flex items-center gap-1.5 transition-colors cursor-pointer"
                      title="Eliminar permanentemente todas las órdenes de esta pestaña"
                    >
                      <svg class="w-3.5 h-3.5 text-rose-400" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"/></svg>
                      <span>Vaciar pestaña ({store.countFueraEnse})</span>
                    </button>
                  {/if}
                </div>
              {/if}

              <!-- VISTA TARJETAS TÁCTILES PARA MÓVIL / TABLET (< 1024px) -->
              <div class="lg:hidden flex flex-col">
                {#if store.ordersLoading}
                  <div class="p-8 text-center text-slate-400">
                    <div class="inline-block animate-spin rounded-full h-5 w-5 border-2 border-[#0080FF] border-t-transparent mb-2"></div>
                    <div class="text-xs">Cargando órdenes de trabajo...</div>
                  </div>
                {:else if store.orders.length === 0}
                  <div class="p-8 text-center">
                    <div class="flex flex-col items-center justify-center space-y-2">
                      <div class={`w-9 h-9 rounded-md border flex items-center justify-center mx-auto mb-1 font-mono font-semibold text-xs ${
                        appSession.isDarkMode ? 'bg-slate-800/80 border-slate-700 text-slate-300' : 'bg-slate-100 border-slate-200 text-slate-600'
                      }`}>
                        OT
                      </div>
                      <div class={`text-xs font-semibold ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>
                        No hay órdenes en la pestaña "{store.selectedTab.toUpperCase()}" con los filtros seleccionados
                      </div>
                      <div class="text-xs text-slate-500">
                        Intenta ajustar los filtros seleccionados o realiza una búsqueda diferente.
                      </div>
                    </div>
                  </div>
                {:else}
                  <div class={`px-3 py-2 border-b flex flex-wrap items-center justify-between gap-2 text-[11px] ${
                    appSession.isDarkMode ? 'bg-[#060a14]/70 border-slate-800 text-slate-400' : 'bg-slate-50 border-slate-200 text-slate-600'
                  }`}>
                    {#if showSelectionCol}
                      <label class="inline-flex items-center gap-2 font-medium cursor-pointer select-none">
                        <input
                          type="checkbox"
                          onchange={store.toggleSelectAllOnPage}
                          checked={store.orders.length > 0 && store.orders.every(o => store.selectedOrderIds.has(o.id))}
                          class="rounded accent-[#0080FF] cursor-pointer"
                        />
                        <span>Seleccionar página ({store.orders.length})</span>
                      </label>
                    {:else}
                      <span class="font-medium">Modo solo vista ({store.orders.length} OTs)</span>
                    {/if}
                    <div class="flex items-center gap-1.5">
                      <button
                        type="button"
                        onclick={() => store.toggleSortColumn('date')}
                        class={`px-2 py-0.5 rounded-full border text-[10px] font-semibold cursor-pointer ${
                          store.sortField === 'date'
                            ? 'border-[#0080FF] text-[#0080FF] bg-[#0080FF]/10'
                            : appSession.isDarkMode ? 'border-slate-700 text-slate-400' : 'border-slate-300 text-slate-600'
                        }`}
                      >
                        Fecha {store.sortField === 'date' ? (store.sortDirection === 'desc' ? '▼' : '▲') : '↕'}
                      </button>
                      <button
                        type="button"
                        onclick={() => store.toggleSortColumn('antiquity')}
                        class={`px-2 py-0.5 rounded-full border text-[10px] font-semibold cursor-pointer ${
                          store.sortField === 'antiquity'
                            ? 'border-[#0080FF] text-[#0080FF] bg-[#0080FF]/10'
                            : appSession.isDarkMode ? 'border-slate-700 text-slate-400' : 'border-slate-300 text-slate-600'
                        }`}
                      >
                        SLA {store.sortField === 'antiquity' ? (store.sortDirection === 'desc' ? '▼' : '▲') : '↕'}
                      </button>
                    </div>
                  </div>

                  <div class="grid grid-cols-1 md:grid-cols-2 gap-2.5 p-2.5">
                    {#each store.orders as order (order.id)}
                      <div
                        role="button"
                        tabindex="0"
                        onclick={() => store.openOrderDetail(order)}
                        onkeydown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); store.openOrderDetail(order); } }}
                        class={`rounded-xl border p-3 space-y-2.5 transition-colors cursor-pointer text-left ${
                          store.selectedOrderIds.has(order.id)
                            ? appSession.isDarkMode ? 'bg-[#0080FF]/12 border-[#0080FF]/60' : 'bg-blue-50/90 border-blue-400'
                            : appSession.isDarkMode ? 'bg-[#091020] border-slate-800 hover:border-slate-700' : 'bg-white border-slate-200 hover:border-slate-300'
                        }`}
                      >
                        <!-- Cabecera tarjeta: Checkbox + Código + Ticket + Fecha/SLA -->
                        <div class="flex items-start justify-between gap-2">
                          <div class="flex items-start gap-2 min-w-0">
                            {#if showSelectionCol}
                              <div class="pt-0.5" onclick={(e) => e.stopPropagation()} role="none">
                                <input
                                  type="checkbox"
                                  checked={store.selectedOrderIds.has(order.id)}
                                  onchange={(e) => store.toggleSelectOrder(order.id, e)}
                                  class="rounded accent-[#0080FF] cursor-pointer"
                                  aria-label={`Seleccionar orden ${order.customer_code}`}
                                />
                              </div>
                            {/if}
                            <div class="min-w-0">
                              <div class="flex flex-wrap items-center gap-1.5">
                                <span class="font-bold tabular-nums text-[#0080FF] text-xs">{order.customer_code}</span>
                                {#if order.customer_code}
                                  <button
                                    type="button"
                                    onclick={(e) => { e.stopPropagation(); store.copyToClipboard(order.customer_code, `code-m-${order.id}`); }}
                                    title={`Copiar código (${order.customer_code})`}
                                    aria-label={`Copiar código ${order.customer_code}`}
                                    class={`p-0.5 rounded-full cursor-pointer ${
                                      store.copiedText === `code-m-${order.id}` ? 'text-emerald-400' : 'text-slate-400 hover:text-[#0080FF]'
                                    }`}
                                  >
                                    {#if store.copiedText === `code-m-${order.id}`}
                                      <svg class="w-3 h-3" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5" d="M5 13l4 4L19 7"/></svg>
                                    {:else}
                                      <svg class="w-3 h-3" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M8 16H6a2 2 0 01-2-2V6a2 2 0 012-2h8a2 2 0 012 2v2m-6 12h8a2 2 0 002-2v-8a2 2 0 00-2-2h-8a2 2 0 00-2 2v8a2 2 0 002 2z"/></svg>
                                    {/if}
                                  </button>
                                {/if}
                                {#if order.source_system}
                                  <span class={`px-2 py-0.5 rounded-full text-[10px] font-medium leading-none ${getSystemBadgeClass(order.source_system)}`}>
                                    {order.source_system}
                                  </span>
                                {/if}
                              </div>
                              <div class="text-[11px] text-slate-400 tabular-nums">
                                Ticket: {order.sequential || '—'} · {formatDate(order.origin_registered_at)}
                              </div>
                            </div>
                          </div>

                          <div class="flex flex-col items-end gap-1 flex-shrink-0">
                            {@render orderSlaBlock(order, true)}
                          </div>
                        </div>

                        <!-- Cliente + Tipo Orden + Motivo -->
                        <div class="space-y-1">
                          <div class="flex items-start justify-between gap-2">
                            <span class={`font-semibold text-xs leading-snug break-words flex-1 min-w-0 ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>
                              {order.customer_name || 'Sin Nombre'}
                            </span>
                            {#if order.customer_name}
                              <button
                                type="button"
                                onclick={(e) => { e.stopPropagation(); store.copyToClipboard(order.customer_name!, `name-m-${order.id}`); }}
                                title={`Copiar cliente (${order.customer_name})`}
                                class={`p-0.5 rounded-full flex-shrink-0 cursor-pointer ${
                                  store.copiedText === `name-m-${order.id}` ? 'text-emerald-400' : 'text-slate-400 hover:text-[#0080FF]'
                                }`}
                              >
                                {#if store.copiedText === `name-m-${order.id}`}
                                  <svg class="w-3 h-3" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5" d="M5 13l4 4L19 7"/></svg>
                                {:else}
                                  <svg class="w-3 h-3" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M8 16H6a2 2 0 01-2-2V6a2 2 0 012-2h8a2 2 0 012 2v2m-6 12h8a2 2 0 002-2v-8a2 2 0 00-2-2h-8a2 2 0 00-2 2v8a2 2 0 002 2z"/></svg>
                                {/if}
                              </button>
                            {/if}
                          </div>

                          <div class="flex flex-wrap items-center gap-1.5">
                            <span class="px-2.5 py-0.5 rounded-full text-[10px] font-semibold inline-block" style={getOrderTypeBadgeStyle(order.order_type)}>
                              {order.order_type}
                            </span>
                            {@render orderStatusBlock(order, true)}
                          </div>

                          {#if order.order_reason}
                            <div class="text-[11px] text-slate-400 line-clamp-1">Motivo: {order.order_reason}</div>
                          {/if}
                          {#if order.origin_notes}
                            <div class="text-[11px] text-amber-400/90 line-clamp-2"><span class="font-semibold text-amber-400">Obs:</span> {order.origin_notes}</div>
                          {/if}
                        </div>

                        <!-- Ubicación -->
                        <div class={`text-[11px] flex flex-wrap items-center gap-1.5 px-2.5 py-1.5 rounded-lg border ${
                          appSession.isDarkMode ? 'bg-[#060a14]/70 border-slate-800/80' : 'bg-slate-50 border-slate-200/80'
                        }`}>
                          <span class={`font-semibold ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>{order.colonia || 'Sin Barrio'}</span>
                          <span class="text-slate-500">·</span>
                          <span class={`font-semibold ${appSession.isDarkMode ? 'text-sky-400' : 'text-sky-700'}`}>{order.base_name || order.base_code || 'SPS'}</span>
                          <span class="text-slate-500">·</span>
                          <span class={`text-[10px] font-medium ${order.sectorization ? (appSession.isDarkMode ? 'text-sky-300' : 'text-sky-800') : 'text-amber-400'}`}>
                            {order.sectorization || 'Sin sector'}
                          </span>
                        </div>

                        <!-- Asignación / Programación -->
                        <div class={`pt-2 border-t text-xs ${appSession.isDarkMode ? 'border-slate-800/80' : 'border-slate-200'}`} onclick={(e) => e.stopPropagation()} role="none">
                          {@render orderAssignmentBlock(order, true)}
                        </div>

                        <!-- Acciones -->
                        <div class="pt-1" onclick={(e) => e.stopPropagation()} role="none">
                          {@render orderActionButtons(order, true)}
                        </div>
                      </div>
                    {/each}
                  </div>
                {/if}
              </div>

              <!-- VISTA TABLA DESKTOP (>= 1024px SIN CAMBIOS) -->
              <div class="hidden lg:block flex-1 min-h-0 overflow-auto">
                <table class="w-full text-left text-[11px] border-collapse whitespace-nowrap tabular-nums">
                  <thead class="sticky top-0 z-20">
                  <tr class={`border-b font-semibold text-[11px] ${
                    appSession.isDarkMode ? 'bg-[#060a14] text-slate-400 border-slate-800' : 'bg-slate-50 text-slate-600 border-slate-200'
                  }`}>
                    <!-- Checkbox de selección masiva (fijo a la izquierda al hacer scroll horizontal) -->
                    {#if showSelectionCol}
                      <th class={`sticky left-0 z-30 py-2.5 px-3 w-9 text-center ${
                        appSession.isDarkMode
                          ? 'bg-[#060a14] shadow-[inset_-1px_0_0_rgba(255,255,255,0.09)]'
                          : 'bg-slate-50 shadow-[inset_-1px_0_0_rgba(226,232,240,0.95)]'
                      }`}>
                        <input 
                          type="checkbox" 
                          onchange={store.toggleSelectAllOnPage}
                          checked={store.orders.length > 0 && store.orders.every(o => store.selectedOrderIds.has(o.id))}
                          class="rounded accent-[#0080FF] cursor-pointer"
                          title="Seleccionar todo en esta página"
                        />
                      </th>
                    {/if}
                    <th 
                      class={`py-2.5 px-3 cursor-pointer select-none transition-colors group ${appSession.isDarkMode ? 'hover:text-white' : 'hover:text-slate-900'}`}
                      onclick={() => store.toggleSortColumn('date')}
                      title="Haz clic para ordenar por fecha de orden"
                    >
                      <div class="inline-flex items-center gap-1">
                        <span>Fecha orden</span>
                        {#if store.sortField === 'date'}
                          <span class="text-[#0080FF] font-semibold text-[11px]">{store.sortDirection === 'desc' ? '▼' : '▲'}</span>
                        {:else}
                          <span class="text-slate-500 opacity-60 group-hover:opacity-100 text-[10px]">↕</span>
                        {/if}
                      </div>
                    </th>
                    <th 
                      class={`py-2.5 px-3 text-center cursor-pointer select-none transition-colors group ${appSession.isDarkMode ? 'hover:text-white' : 'hover:text-slate-900'}`}
                      onclick={() => store.toggleSortColumn('antiquity')}
                      title="Haz clic para ordenar por antigüedad (SLA)"
                    >
                      <div class="inline-flex items-center gap-1 justify-center">
                        <span>Antigüedad (SLA)</span>
                        {#if store.sortField === 'antiquity'}
                          <span class="text-[#0080FF] font-semibold text-[11px]">{store.sortDirection === 'desc' ? '▼' : '▲'}</span>
                        {:else}
                          <span class="text-slate-500 opacity-60 group-hover:opacity-100 text-[10px]">↕</span>
                        {/if}
                      </div>
                    </th>
                    <th class="py-2.5 px-3">Estado OT</th>
                    <th class="py-2.5 px-3">Cód. cliente / Ticket</th>
                    <th class="py-2.5 px-3 w-[180px] max-w-[180px]">Cliente</th>
                    <th class="py-2.5 px-3">Tipo orden / Motivo</th>
                    <th class="py-2.5 px-3">Ubicación</th>
                    <th class="py-2.5 px-3">{store.selectedTab === 'finalizadas' || store.selectedTab === 'anuladas' ? 'Técnico origen / Liquidación' : store.selectedTab === 'fuera_ense' ? 'Motivo exclusión / Acciones' : store.selectedTab === 'todas' ? 'Técnico asignado' : 'Asignación / Programación'}</th>
                    <th class="py-2.5 px-3 text-center">Acciones</th>
                  </tr>
                </thead>
                <tbody class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800/70 text-slate-300' : 'divide-slate-200/80 text-slate-700'}`}>
                  {#if store.ordersLoading}
                    <tr>
                      <td colspan={showSelectionCol ? 10 : 9} class="p-8 text-center text-slate-400">
                        <div class="inline-block animate-spin rounded-full h-5 w-5 border-2 border-[#0080FF] border-t-transparent mb-2"></div>
                        <div class="text-xs">Cargando órdenes de trabajo...</div>
                      </td>
                    </tr>
                  {:else if store.orders.length === 0}
                    <tr>
                      <td colspan={showSelectionCol ? 10 : 9} class="p-12 text-center">
                        <div class="flex flex-col items-center justify-center space-y-2">
                          <div class={`w-9 h-9 rounded-md border flex items-center justify-center mx-auto mb-1 font-mono font-semibold text-xs ${
                            appSession.isDarkMode ? 'bg-slate-800/80 border-slate-700 text-slate-300' : 'bg-slate-100 border-slate-200 text-slate-600'
                          }`}>
                            OT
                          </div>
                          <div class={`text-xs font-semibold ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>
                            No hay órdenes en la pestaña "{store.selectedTab.toUpperCase()}" con los filtros seleccionados
                          </div>
                          <div class={`text-xs ${appSession.isDarkMode ? 'text-slate-500' : 'text-slate-500'}`}>
                            Intenta ajustar los filtros seleccionados o realiza una búsqueda diferente.
                          </div>
                        </div>
                      </td>
                    </tr>
                  {:else}
                    {#each store.orders as order (order.id)}
                      <tr 
                        onclick={() => store.openOrderDetail(order)}
                        class={`group/row transition-colors cursor-pointer ${
                          store.selectedOrderIds.has(order.id)
                            ? appSession.isDarkMode ? 'bg-[#0080FF]/12' : 'bg-blue-50/90'
                            : appSession.isDarkMode ? 'hover:bg-slate-800/45' : 'hover:bg-slate-50/90'
                        }`}
                      >
                        <!-- Checkbox individual fijo al hacer scroll horizontal (fondo opaco para evitar superposición) -->
                        {#if showSelectionCol}
                          <td
                            class={`sticky left-0 z-10 w-9 py-2.5 px-3 text-center transition-colors ${
                              store.selectedOrderIds.has(order.id)
                                ? appSession.isDarkMode
                                  ? 'bg-[#0c2444] shadow-[inset_-1px_0_0_rgba(255,255,255,0.09)]'
                                  : 'bg-blue-50 shadow-[inset_-1px_0_0_rgba(203,213,225,0.9)]'
                                : appSession.isDarkMode
                                  ? 'bg-[#0d1424] group-hover/row:bg-slate-800 shadow-[inset_-1px_0_0_rgba(255,255,255,0.09)]'
                                  : 'bg-white group-hover/row:bg-slate-50 shadow-[inset_-1px_0_0_rgba(226,232,240,0.95)]'
                            }`}
                            onclick={(e) => e.stopPropagation()}
                          >
                            <input 
                              type="checkbox" 
                              checked={store.selectedOrderIds.has(order.id)}
                              onchange={(e) => store.toggleSelectOrder(order.id, e)}
                              class="rounded accent-[#0080FF] cursor-pointer"
                            />
                          </td>
                        {/if}

                        <!-- 1. Fecha Orden (Registro en sistema origen) y Fecha Fin si aplica -->
                        <td class={`py-2.5 px-3 text-[11px] tabular-nums ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>
                          <div>{formatDate(order.origin_registered_at)}</div>
                          {#if store.isOrderFinished(order) && order.jireh_completed_at}
                            <div class={`text-[10px] mt-0.5 ${appSession.isDarkMode ? 'text-emerald-400' : 'text-emerald-700'}`} title={`Fecha Fin registrada en ${order.source_system || 'origen'}`}>
                              Fin: {formatDate(order.jireh_completed_at)}
                            </div>
                          {/if}
                        </td>

                        <!-- 2. Días respecto a fecha objetivo (Antigüedad / SLA Semáforo Sobrio) -->
                        <td class="py-2.5 px-3 text-center">
                          {@render orderSlaBlock(order, false)}
                        </td>

                        <!-- 3. Estado de OT (Indicador de punto • + Estado de Origen discreto) -->
                        <td class="py-2.5 px-3">
                          {@render orderStatusBlock(order, false)}
                        </td>

                        <!-- 4. Código de Cliente + Ticket agrupados -->
                        <td class="py-2.5 px-3 group/code">
                          <div class="flex items-center gap-1.5 flex-nowrap whitespace-nowrap">
                            <span class="font-semibold tabular-nums text-[#0080FF] text-xs">
                              {order.customer_code}
                            </span>
                            {#if order.customer_code}
                              <button
                                type="button"
                                onclick={(e) => { e.stopPropagation(); store.copyToClipboard(order.customer_code, `code-${order.id}`); }}
                                title={`Copiar código (${order.customer_code})`}
                                aria-label={`Copiar código ${order.customer_code}`}
                                class={`p-0.5 rounded-full transition-colors cursor-pointer flex-shrink-0 ${
                                  store.copiedText === `code-${order.id}`
                                    ? 'text-emerald-400 bg-emerald-500/15 opacity-100'
                                    : appSession.isDarkMode
                                      ? 'text-slate-500 opacity-55 group-hover/code:opacity-100 hover:text-[#0080FF] hover:bg-slate-800'
                                      : 'text-slate-400 opacity-65 group-hover/code:opacity-100 hover:text-[#0080FF] hover:bg-slate-200'
                                }`}
                              >
                                {#if store.copiedText === `code-${order.id}`}
                                  <svg class="w-3 h-3" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5" d="M5 13l4 4L19 7"/></svg>
                                {:else}
                                  <svg class="w-3 h-3" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M8 16H6a2 2 0 01-2-2V6a2 2 0 012-2h8a2 2 0 012 2v2m-6 12h8a2 2 0 002-2v-8a2 2 0 00-2-2h-8a2 2 0 00-2 2v8a2 2 0 002 2z"/></svg>
                                {/if}
                              </button>
                            {/if}
                            {#if order.source_system}
                              <span
                                data-system-badge="true"
                                class={`px-2 py-0.5 rounded-full text-[10px] font-medium leading-none whitespace-nowrap ${getSystemBadgeClass(order.source_system)}`}
                                title={`Sistema de origen: ${order.source_system}`}
                              >
                                {order.source_system}
                              </span>
                            {/if}
                          </div>
                          <div class="text-[11px] text-slate-500 mt-0.5 tabular-nums">
                            Ticket: {order.sequential || '—'}
                          </div>
                        </td>

                        <!-- 5. Cliente (Nombre en hasta 2 líneas conservando botón copiar - Teléfono omitido por privacidad) -->
                        <td class="py-2.5 px-3 w-[180px] max-w-[180px] group/client align-middle">
                          <div class="flex items-start gap-1.5 w-[160px] max-w-[160px]">
                            <span
                              class={`font-semibold text-[11px] leading-snug whitespace-normal break-words line-clamp-2 flex-1 min-w-0 ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}
                              title={order.customer_name || ''}
                            >
                              {order.customer_name || 'Sin Nombre'}
                            </span>
                            {#if order.customer_name}
                              <button
                                type="button"
                                onclick={(e) => { e.stopPropagation(); store.copyToClipboard(order.customer_name!, `name-${order.id}`); }}
                                title={`Copiar cliente (${order.customer_name})`}
                                aria-label={`Copiar cliente ${order.customer_name}`}
                                class={`p-0.5 mt-0.5 rounded-full transition-colors cursor-pointer flex-shrink-0 ${
                                  store.copiedText === `name-${order.id}`
                                    ? 'text-emerald-400 bg-emerald-500/15 opacity-100'
                                    : appSession.isDarkMode
                                      ? 'text-slate-500 opacity-55 group-hover/client:opacity-100 hover:text-sky-400 hover:bg-slate-800'
                                      : 'text-slate-400 opacity-65 group-hover/client:opacity-100 hover:text-sky-600 hover:bg-slate-200'
                                }`}
                              >
                                {#if store.copiedText === `name-${order.id}`}
                                  <svg class="w-3 h-3" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5" d="M5 13l4 4L19 7"/></svg>
                                {:else}
                                  <svg class="w-3 h-3" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M8 16H6a2 2 0 01-2-2V6a2 2 0 012-2h8a2 2 0 012 2v2m-6 12h8a2 2 0 002-2v-8a2 2 0 00-2-2h-8a2 2 0 00-2 2v8a2 2 0 002 2z"/></svg>
                                {/if}
                              </button>
                            {/if}
                          </div>
                        </td>

                        <!-- 6. Tipo Orden (Cápsula suave sin borde duro) + Motivo + Observaciones agrupados -->
                        <td class="py-2.5 px-3">
                          <div class="mb-0.5">
                            <span
                              class="px-2.5 py-0.5 rounded-full text-[10px] font-semibold inline-block"
                              style={getOrderTypeBadgeStyle(order.order_type)}
                            >
                              {order.order_type}
                            </span>
                          </div>
                          {#if order.order_reason}
                            <div class="text-[10px] text-slate-400 font-medium truncate max-w-[200px]" title={`Motivo: ${order.order_reason}`}>
                              Motivo: {order.order_reason}
                            </div>
                          {/if}
                          {#if order.origin_notes}
                            <div class="text-[10px] text-amber-400/90 font-medium truncate max-w-[220px] mt-0.5" title={`Observaciones: ${order.origin_notes}`}>
                              <span class="font-semibold text-amber-400">Obs:</span> {order.origin_notes}
                            </div>
                          {/if}
                        </td>

                        <!-- 7. Ubicación: Barrio (Principal) + Base + Sector -->
                        <td class="py-2.5 px-3">
                          <div class={`font-semibold text-xs truncate max-w-[180px] ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`} title={order.colonia || ''}>
                            {order.colonia || 'Sin Barrio'}
                          </div>
                          <div class="text-[11px] text-slate-400 flex items-center gap-1.5 mt-0.5 flex-wrap">
                            <span class={`font-semibold ${appSession.isDarkMode ? 'text-sky-400' : 'text-sky-700'}`}>{order.base_name || order.base_code || 'SPS'}</span>
                            {#if order.sectorization}
                              <span class="text-slate-500">·</span>
                              <span class={`px-2 py-0.5 rounded-full text-[10px] font-medium leading-none ${
                                appSession.isDarkMode ? 'bg-sky-500/12 text-sky-300' : 'bg-sky-50 text-sky-800'
                              }`} title={`Sector: ${order.sectorization}`}>
                                {order.sectorization}
                              </span>
                            {:else}
                              <span class="text-slate-500">·</span>
                              {#if appSession.canViewGovernance}
                                <button
                                  type="button"
                                  onclick={(e) => {
                                    e.stopPropagation();
                                    appSession.activeView = 'catalogs';
                                    appSession.adminScope = 'governance';
                                    appSession.adminGovSubtab = 'colonia_mappings';
                                    appSession.adminCatalogSubtab = 'sectors';
                                    catalogsStore.coloniaSearchQuery = order.colonia || '';
                                    catalogsStore.coloniaFilterMode = 'unlinked';
                                  }}
                                  class={`text-[10px] font-medium hover:underline cursor-pointer ${
                                    appSession.isDarkMode ? 'text-amber-400 hover:text-amber-300' : 'text-amber-700 hover:text-amber-800'
                                  }`}
                                  title="Colonia sin sectorizar. Clic para vincular sector en catálogo."
                                >
                                  Sin sector
                                </button>
                              {:else}
                                <span class={`text-[10px] font-medium ${appSession.isDarkMode ? 'text-amber-400/80' : 'text-amber-700'}`}>
                                  Sin sector
                                </span>
                              {/if}
                            {/if}
                          </div>
                        </td>

                        <!-- 8. Asignación / Programación (Selector propio o Visualización según pestaña) -->
                        <td class="py-2.5 px-3 text-xs" onclick={(e) => e.stopPropagation()}>
                          {@render orderAssignmentBlock(order, false)}
                        </td>

                        <!-- 9. Botón Ver Ficha e Historial -->
                        <td class="py-2.5 px-3 text-center" onclick={(e) => e.stopPropagation()}>
                          {@render orderActionButtons(order, false)}
                        </td>
                      </tr>
                    {/each}
                  {/if}
                </tbody>
              </table>
            </div>

            <!-- PIE DE PAGINACIÓN INTERACTIVO Y FIJO AL PIE DE TABLA -->
            <PaginationBar
              currentCount={store.orders.length}
              totalItems={store.totalOrders}
              currentPage={store.currentPage}
              pageSize={store.pageSize}
              isLoading={store.ordersLoading}
              isDarkMode={appSession.isDarkMode}
              itemLabel="registros"
              pageSizeOptions={[25, 50, 100, 200]}
              variant="pill"
              dataOrdersPagination={true}
              onPageChange={(nextPage) => { store.currentPage = nextPage; store.loadOrders(); }}
              onPageSizeChange={(nextSize) => store.handlePageSizeChange(nextSize)}
            />
            {/if}
          </div>

          <!-- AVISO INFERIOR COMPACTO: SUCURSALES JIREH SIN VINCULAR (SEGURIDAD Y CONTROL DE ACCESO) -->
          {#if store.unlinkedBasesCount > 0}
            <div class={`mt-2 px-3 py-2 rounded-md border flex flex-col sm:flex-row sm:items-center justify-between gap-2.5 sm:gap-3 animate-in fade-in duration-150 text-xs ${
              appSession.isDarkMode
                ? 'border-rose-500/35 bg-rose-950/70 text-rose-100'
                : 'border-rose-300 bg-rose-50 text-rose-900'
            }`}>
              <div class="flex items-center gap-2 min-w-0">
                <svg class={`w-4 h-4 flex-shrink-0 ${appSession.isDarkMode ? 'text-rose-400' : 'text-rose-600'}`} fill="none" stroke="currentColor" viewBox="0 0 24 24">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/>
                </svg>
                <div class="flex items-center gap-2 flex-wrap min-w-0">
                  <span class="font-semibold">Seguridad:</span>
                  <span class="sm:truncate">
                    {store.unlinkedBasesCount} {store.unlinkedBasesCount === 1 ? 'sucursal' : 'sucursales'} sin vincular ({store.unlinkedBaseNames.join(', ')}). Datos restringidos.
                  </span>
                  <span class={`px-1.5 py-0.5 rounded text-[10px] font-mono border font-semibold whitespace-nowrap tabular-nums ${
                    appSession.isDarkMode
                      ? 'bg-rose-500/20 text-rose-300 border-rose-500/30'
                      : 'bg-rose-100 text-rose-800 border-rose-300'
                  }`}>
                    {store.unlinkedOrdersCount} OTs protegidas
                  </span>
                </div>
              </div>

              {#if store.orders.length > 0}
                <button
                  type="button"
                  onclick={appSession.goToBranchMappings}
                  class="px-2.5 py-1.5 sm:py-1 rounded-md bg-rose-600 hover:bg-rose-500 text-white text-xs font-semibold transition-colors flex items-center gap-1.5 cursor-pointer flex-shrink-0 self-start sm:self-auto sm:ml-auto"
                >
                  <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M13.828 10.172a4 4 0 00-5.656 0l-4 4a4 4 0 105.656 5.656l1.102-1.101m-.758-4.899a4 4 0 005.656 0l4-4a4 4 0 00-5.656-5.656l-1.1 1.1"/></svg>
                  <span>Vincular en catálogo</span>
                </button>
              {/if}
            </div>
          {:else if store.unlinkedStatusesCount > 0}
            <div class={`mt-2 px-3 py-2 rounded-md border flex flex-col sm:flex-row sm:items-center justify-between gap-2.5 sm:gap-3 animate-in fade-in duration-150 text-xs ${
              appSession.isDarkMode
                ? 'border-amber-500/35 bg-amber-950/70 text-amber-100'
                : 'border-amber-300 bg-amber-50 text-amber-900'
            }`}>
              <div class="flex items-center gap-2 min-w-0">
                <svg class={`w-4 h-4 flex-shrink-0 ${appSession.isDarkMode ? 'text-amber-400' : 'text-amber-600'}`} fill="none" stroke="currentColor" viewBox="0 0 24 24">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/>
                </svg>
                <div class="flex items-center gap-2 flex-wrap min-w-0">
                  <span class="font-semibold">Seguridad:</span>
                  <span class="sm:truncate">
                    {store.unlinkedStatusesCount} {store.unlinkedStatusesCount === 1 ? 'estado' : 'estados'} sin homologar ({store.unlinkedStatusNames.join(', ')}). Datos restringidos.
                  </span>
                </div>
              </div>

              {#if store.orders.length > 0}
                <button
                  type="button"
                  onclick={appSession.goToStatusMappings}
                  class="px-2.5 py-1.5 sm:py-1 rounded-md bg-amber-600 hover:bg-amber-500 text-white text-xs font-semibold transition-colors flex items-center gap-1.5 cursor-pointer flex-shrink-0 self-start sm:self-auto sm:ml-auto"
                >
                  <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M13.828 10.172a4 4 0 00-5.656 0l-4 4a4 4 0 105.656 5.656l1.102-1.101m-.758-4.899a4 4 0 005.656 0l4-4a4 4 0 00-5.656-5.656l-1.1 1.1"/></svg>
                  <span>Vincular en catálogo</span>
                </button>
              {/if}
            </div>
          {/if}

          <!-- BARRA FLOTANTE DE ACCIONES MASIVAS EN LOTE (OPERATIVO SOBRIO) -->
          {#if store.selectedOrderIds.size > 0}
            <div class="fixed bottom-3 lg:bottom-5 left-1/2 -translate-x-1/2 z-40 max-w-3xl w-full px-2 sm:px-4 animate-in fade-in slide-in-from-bottom-2 duration-150">
              <div class={`flex flex-wrap items-center justify-between gap-2 sm:gap-3 px-3 sm:px-3.5 py-2 sm:py-2.5 rounded-lg shadow-lg border max-h-[45vh] overflow-y-auto ${
                appSession.isDarkMode 
                  ? 'bg-[#0d1424] border-slate-700 shadow-black/50 text-white' 
                  : 'bg-white border-slate-300 shadow-slate-900/10 text-slate-900'
              }`}>
                <!-- Contador de seleccionados -->
                <div class="flex items-center gap-2.5">
                  <span class="flex h-8 w-8 items-center justify-center rounded-md bg-[#0080FF] text-white font-mono font-bold text-xs tabular-nums">
                    {store.selectedOrderIds.size}
                  </span>
                  <div>
                    <div class="text-xs font-semibold leading-tight tabular-nums">
                      {store.selectedOrderIds.size === 1 ? '1 orden seleccionada' : `${store.selectedOrderIds.size} órdenes seleccionadas`}
                    </div>
                    <div class="text-[11px] text-slate-400">
                      Acciones en lote
                    </div>
                  </div>
                </div>

                <!-- Botones de Acción -->
                <div class="flex flex-wrap items-center gap-1.5">
                  {#if store.selectedTab === 'fuera_ense'}
                    {#if appSession.canMoveOutOfEnse}
                      <button
                        type="button"
                        onclick={() => store.handleRestoreToEnse(Array.from(store.selectedOrderIds))}
                        disabled={store.isRestoringToEnse}
                        class="h-8 px-3 rounded-md bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-white text-xs font-semibold flex items-center gap-1.5 transition-colors cursor-pointer"
                        title="Reincorporar las órdenes seleccionadas a la Mesa de Control"
                      >
                        <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15"></path></svg>
                        <span>Reincorporar ({store.selectedOrderIds.size})</span>
                      </button>
                    {:else}
                      <span class={`px-2.5 py-1.5 rounded-md border text-xs ${
                        appSession.isDarkMode ? 'bg-slate-800/70 text-slate-300 border-slate-700' : 'bg-slate-100 text-slate-700 border-slate-300'
                      }`}>
                        Solo Supervisión/Jefatura administra órdenes en Fuera de Área
                      </span>
                    {/if}

                    {#if appSession.canDeleteOrders}
                      <button
                        type="button"
                        onclick={() => store.handleBatchDeleteOrders(Array.from(store.selectedOrderIds))}
                        disabled={store.isDeletingOrders}
                        class="h-8 px-3 rounded-md bg-rose-600 hover:bg-rose-500 disabled:opacity-50 text-white text-xs font-semibold flex items-center gap-1.5 transition-colors cursor-pointer"
                        title="Eliminar permanentemente las órdenes seleccionadas de la base de datos"
                      >
                        <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"></path></svg>
                        <span>Eliminar ({store.selectedOrderIds.size})</span>
                      </button>
                    {/if}
                  {:else}
                    {@const isClosedArchiveTab = store.selectedTab === 'finalizadas' || store.selectedTab === 'anuladas'}
                    {#if !isClosedArchiveTab && appSession.canManageOrders}
                      <button
                        type="button"
                        onclick={store.openBatchScheduleModal}
                        class="h-8 px-3 rounded-md bg-[#0080FF] hover:bg-[#0070E0] text-white text-xs font-semibold flex items-center gap-1.5 transition-colors cursor-pointer"
                        title="Asignar técnico y fecha a las órdenes seleccionadas"
                      >
                        <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M8 7V3m8 4V3m-9 8h10M5 21h14a2 2 0 002-2V7a2 2 0 00-2-2H5a2 2 0 00-2 2v12a2 2 0 002 2z"></path></svg>
                        <span>Programar lote</span>
                      </button>

                      <div class="w-40 max-w-full">
                        <OrdexaSelect
                          ariaLabel="Cambiar prioridad del lote"
                          placeholder="Prioridad lote..."
                          value=""
                          commitOnSelect={false}
                          disabled={store.isBatchUpdatingPriority}
                          isDarkMode={appSession.isDarkMode}
                          triggerClass="h-8"
                          title="Asignar nivel de prioridad en lote sin esperar programación"
                          options={catalogsStore.priorityConfigs.map((p) => ({
                            value: String(p.level),
                            label: `${p.level}. ${p.name}`,
                          }))}
                          onchange={(raw) => {
                            const val = Number(raw);
                            if (val >= 1 && val <= 4) {
                              void store.handleBatchPriorityChange(val);
                            }
                          }}
                        />
                      </div>

                      {#if store.selectedTab === 'programadas' || store.selectedTab === 'todas'}
                        <button
                          type="button"
                          onclick={store.openBatchUnassignModal}
                          class={`h-8 px-3 rounded-md border text-xs font-semibold flex items-center gap-1.5 transition-colors cursor-pointer ${
                            appSession.isDarkMode
                              ? 'bg-amber-500/12 hover:bg-amber-500/20 text-amber-300 border-amber-500/30'
                              : 'bg-amber-50 hover:bg-amber-100 text-amber-800 border-amber-300'
                          }`}
                          title="Retirar técnico y fecha de las órdenes seleccionadas"
                        >
                          <svg class="w-3.5 h-3.5 text-amber-400" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"></path></svg>
                          <span>Desasignar</span>
                        </button>
                      {/if}
                    {/if}

                    {#if appSession.canMoveOutOfEnse}
                      <button
                        type="button"
                        onclick={() => store.openExcludeModal(Array.from(store.selectedOrderIds))}
                        class={`h-8 px-3 rounded-md border text-xs font-semibold flex items-center gap-1.5 transition-colors cursor-pointer ${
                          appSession.isDarkMode
                            ? 'bg-rose-500/12 hover:bg-rose-500/20 text-rose-300 border-rose-500/30'
                            : 'bg-rose-50 hover:bg-rose-100 text-rose-700 border-rose-300'
                        }`}
                        title="Trasladar órdenes que no corresponden a la operación a pestaña 'Fuera de Área'"
                      >
                        <svg class="w-3.5 h-3.5 text-rose-400" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M13 7l5 5m0 0l-5 5m5-5H6"></path></svg>
                        <span>Fuera de Área ({store.selectedOrderIds.size})</span>
                      </button>
                    {:else if appSession.canManageOrders || appSession.canViewImport}
                      <button
                        type="button"
                        onclick={() => store.openExcludeModal(Array.from(store.selectedOrderIds))}
                        class={`h-8 px-3 rounded-md border text-xs font-semibold flex items-center gap-1.5 transition-colors cursor-pointer ${
                          appSession.isDarkMode
                            ? 'bg-amber-500/12 hover:bg-amber-500/20 text-amber-300 border-amber-500/30'
                            : 'bg-amber-50 hover:bg-amber-100 text-amber-800 border-amber-300'
                        }`}
                        title="Enviar solicitud de traslado Fuera de Área para aprobación de Supervisión"
                      >
                        <svg class="w-3.5 h-3.5 text-amber-400" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 19l9 2-9-18-9 18 9-2zm0 0v-8"></path></svg>
                        <span>Solicitar Fuera de Área ({store.selectedOrderIds.size})</span>
                      </button>
                    {/if}
                  {/if}

                  <button
                    type="button"
                    onclick={store.clearBatchSelection}
                    class={`h-8 px-2.5 rounded-md text-xs font-medium transition-colors cursor-pointer ${
                      appSession.isDarkMode
                        ? 'text-slate-400 hover:text-slate-200 hover:bg-slate-800'
                        : 'text-slate-600 hover:text-slate-900 hover:bg-slate-100'
                    }`}
                    title="Deseleccionar todas"
                  >
                    Desmarcar
                  </button>
                </div>
              </div>
            </div>
          {/if}

          {#if store.isRestoringToEnse && store.excludeTransferProgress?.active && !store.isExcludeModalOpen}
            <div class="fixed bottom-6 left-1/2 -translate-x-1/2 z-50 max-w-xl w-full px-4 animate-in fade-in slide-in-from-bottom-4 duration-200">
              <div class="shadow-2xl">
                <LazyView
                  chunkKey="transfer-progress"
                  loader={loadThemedTransferProgress}
                  label="progreso de transferencia"
                  compact={true}
                  isDarkMode={appSession.isDarkMode}
                  sessionGeneration={appSession.sessionGeneration}
                  componentProps={{
                    progress: store.excludeTransferProgress,
                    themeId: appSession.activeThemeId,
                    accentColor: appSession.activeThemeMeta.accentColor,
                    isDarkMode: appSession.isDarkMode,
                  }}
                />
              </div>
            </div>
          {/if}
        </div>
