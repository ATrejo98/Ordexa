<script lang="ts">
  import { formatEtaSeconds } from '../dateFormat';
  import ModalShell from '../components/ModalShell.svelte';
  import PaginationBar from '../components/PaginationBar.svelte';
  import LazyView from '../LazyView.svelte';
  import type { ImportPreviewUpdatedOrder } from '../types';
  import { appSession } from '../state/appSession.svelte';
  import { importStore as store, PREVIEW_PAGE_SIZE } from '../state/importStore.svelte';

  const loadThemedTransferProgress = () => import('../ThemedTransferProgress.svelte');
</script>

<!-- MODAL DE REVISIÓN Y APROBACIÓN DE IMPORTACIÓN JIREH (1 A 1 Y POR LOTES) -->
{#if store.isImportPreviewModalOpen && store.importPreviewData}
  <ModalShell
    zIndexClass="z-[9998]"
    ariaLabelledby="import-preview-title"
    backdropClass="fixed inset-0 z-[9998] flex items-center justify-center p-3 md:p-6 bg-black/85 backdrop-blur-sm animate-in fade-in duration-200"
    panelClass="w-full max-w-5xl h-[92vh] sm:h-[90vh] rounded-2xl border border-slate-700 bg-[#0d1424] shadow-2xl shadow-blue-950/60 flex flex-col text-white overflow-hidden animate-in zoom-in-95 duration-150"
  >
      
      <!-- ENCABEZADO SUPERIOR DEL MODAL -->
      <div class="px-3.5 sm:px-6 py-3 sm:py-4 border-b border-slate-800 bg-[#060a14] flex items-center justify-between gap-2 flex-shrink-0">
        <div class="flex items-center gap-3.5 min-w-0 flex-1">
          <div class="w-10 h-10 rounded-xl bg-[#0080FF]/15 border border-[#0080FF]/30 flex items-center justify-center text-[#0080FF] flex-shrink-0">
            <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 5H7a2 2 0 00-2 2v12a2 2 0 002 2h10a2 2 0 002-2V7a2 2 0 00-2-2h-2M9 5a2 2 0 002 2h2a2 2 0 002-2M9 5a2 2 0 012-2h2a2 2 0 012 2m-6 9l2 2 4-4"/>
            </svg>
          </div>
          <div class="min-w-0 flex-1">
            <div class="flex flex-wrap items-center gap-2">
              <h3 id="import-preview-title" class="text-sm sm:text-base font-bold text-white tracking-tight">
                Revisión y Aprobación de Importación
              </h3>
              <span class="text-[11px] font-mono text-slate-400 bg-slate-800/80 px-2 py-0.5 rounded border border-slate-700 truncate max-w-full">
                {store.importPreviewData.file_name}
              </span>
              <span class="px-2 py-0.5 rounded text-[10px] font-bold bg-slate-800/90 text-slate-300 border border-slate-700 font-mono">
                {store.importPreviewData.system_name || store.importPreviewData.system_code || 'ORIGEN'}
              </span>
            </div>
            <div class="flex flex-wrap items-center gap-x-2 gap-y-0.5 mt-1 text-xs text-slate-400">
              <span>{store.importPreviewData.total_rows} filas leídas</span>
              <span>•</span>
              <span class="text-slate-400">{store.importPreviewData.unchanged_count} sin cambios</span>
              {#if store.importPreviewData.skipped_non_ense > 0}
                <span>•</span>
                <span class="text-amber-400">{store.importPreviewData.skipped_non_ense} omitidas (Fuera de Área)</span>
              {/if}
            </div>
          </div>
        </div>

        <!-- Botón cerrar (pide confirmación antes de descartar cambios) -->
        <button
          type="button"
          onclick={store.requestDiscardPreview}
          disabled={store.isCommittingImport || store.isExcludingPreview}
          class="p-2 rounded-xl text-slate-400 hover:text-white hover:bg-slate-800 disabled:opacity-40 disabled:cursor-not-allowed transition cursor-pointer"
          title="Cerrar y descartar revisión"
        >
          <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"/>
          </svg>
        </button>
      </div>

      <!-- BARRA DE PESTAÑAS (TABS) Y BÚSQUEDA -->
      <div class="px-3.5 sm:px-6 py-2.5 sm:py-3 border-b border-slate-800 bg-[#0a101f] flex flex-wrap items-center justify-between gap-2.5 sm:gap-3 flex-shrink-0">
        
        <!-- Pestañas homogéneas: Nuevas vs Actualizaciones vs Requieren Validación -->
        <div class="w-full sm:w-auto flex items-center gap-2 border-b border-slate-700/60 pb-1 overflow-x-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
          <button
            type="button"
            onclick={() => { store.importPreviewTab = 'updated'; store.previewPage = 1; }}
            class={`flex items-center gap-2 px-3.5 py-2 text-xs font-bold uppercase tracking-wider border-b-2 transition-all cursor-pointer whitespace-nowrap ${
              store.importPreviewTab === 'updated'
                ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
                : 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-600'
            }`}
          >
            <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15"/></svg>
            <span>Con Actualizaciones</span>
            <span class={`font-mono text-[11px] px-2 py-0.5 rounded-full font-semibold ${
              store.importPreviewTab === 'updated' ? 'bg-blue-500/20 text-[#0080FF]' : 'bg-slate-800 text-slate-400'
            }`}>
              {store.previewValidUpdatedOrders.length}
            </span>
          </button>

          <button
            type="button"
            onclick={() => { store.importPreviewTab = 'new'; store.previewPage = 1; }}
            class={`flex items-center gap-2 px-3.5 py-2 text-xs font-bold uppercase tracking-wider border-b-2 transition-all cursor-pointer whitespace-nowrap ${
              store.importPreviewTab === 'new'
                ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
                : 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-600'
            }`}
          >
            <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 4v16m8-8H4"/></svg>
            <span>Órdenes Nuevas</span>
            <span class={`font-mono text-[11px] px-2 py-0.5 rounded-full font-semibold ${
              store.importPreviewTab === 'new' ? 'bg-emerald-500/20 text-emerald-400' : 'bg-slate-800 text-emerald-400/80'
            }`}>
              {store.previewValidNewOrders.length}
            </span>
          </button>

          <button
            type="button"
            onclick={() => { store.importPreviewTab = 'validation'; store.previewPage = 1; }}
            class={`flex items-center gap-2 px-3.5 py-2 text-xs font-bold uppercase tracking-wider border-b-2 transition-all cursor-pointer whitespace-nowrap ${
              store.importPreviewTab === 'validation'
                ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
                : 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-600'
            }`}
          >
            <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/></svg>
            <span>Requieren Validación</span>
            <span class={`font-mono text-[11px] px-2 py-0.5 rounded-full font-semibold ${
              store.previewValidationOrders.length > 0 ? 'bg-amber-500/20 text-amber-300' : 'bg-slate-800 text-slate-400'
            }`}>
              {store.previewValidationOrders.length}
            </span>
          </button>

          {#if (store.importPreviewData?.non_ense_orders && store.importPreviewData.non_ense_orders.length > 0) || (store.importPreviewData?.skipped_non_ense && store.importPreviewData.skipped_non_ense > 0)}
            <button
              type="button"
              onclick={() => { store.importPreviewTab = 'non_ense'; store.previewPage = 1; }}
              class={`flex items-center gap-2 px-3.5 py-2 text-xs font-bold uppercase tracking-wider border-b-2 transition-all cursor-pointer whitespace-nowrap ${
                store.importPreviewTab === 'non_ense'
                  ? 'border-[#0080FF] text-[#0080FF] bg-blue-500/10 rounded-t-lg shadow-sm'
                  : 'border-transparent text-slate-400 hover:text-slate-200 hover:border-slate-600'
              }`}
            >
              <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M18.364 18.364A9 9 0 005.636 5.636m12.728 12.728A9 9 0 015.636 5.636m12.728 12.728L5.636 5.636"/></svg>
              <span>No Aplica / Fuera de Área</span>
              <span class={`font-mono text-[11px] px-2 py-0.5 rounded-full font-semibold ${
                store.importPreviewTab === 'non_ense' ? 'bg-slate-700 text-slate-100' : 'bg-slate-800 text-slate-400'
              }`}>
                {store.importPreviewData?.non_ense_orders ? store.importPreviewData.non_ense_orders.length : store.importPreviewData?.skipped_non_ense ?? 0}
              </span>
            </button>
          {/if}
        </div>

        <!-- Buscador y Selección Rápida -->
        <div class="w-full sm:w-auto flex flex-wrap items-center gap-2 sm:gap-3">
          <div class="relative flex-1 sm:flex-initial">
            <input
              type="text"
              bind:value={store.previewSearchQuery}
              oninput={() => store.previewPage = 1}
              placeholder="Buscar por cliente, código, tipo..."
              class="w-full sm:w-64 pl-8 pr-3 py-1.5 rounded-lg border border-slate-700 bg-[#060a14] text-xs text-white placeholder-slate-500 focus:outline-none focus:border-[#0080FF]"
            />
            <svg class="w-3.5 h-3.5 text-slate-500 absolute left-2.5 top-1/2 -translate-y-1/2" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"/>
            </svg>
          </div>

          <button
            type="button"
            onclick={store.togglePreviewSelectAll}
            class="px-2.5 py-1.5 rounded-lg border border-slate-700 hover:bg-slate-800 text-slate-300 text-xs font-medium transition cursor-pointer flex items-center gap-1.5"
          >
            <input
              type="checkbox"
              checked={store.areAllVisiblePreviewSelected}
              class="rounded accent-[#0080FF] cursor-pointer"
              tabindex="-1"
            />
            <span>{store.areAllVisiblePreviewSelected ? 'Deseleccionar Visibles' : 'Seleccionar Visibles'}</span>
          </button>
        </div>
      </div>

      <!-- ÁREA DE CONTENIDO / LISTA SCROLLABLE -->
      <div class="flex-1 overflow-y-auto p-3.5 sm:p-6 space-y-3.5 bg-[#090d18]">

        <!-- CONTROLES DE PAGINACIÓN SUPERIOR -->
        <div class="flex flex-wrap items-center justify-between gap-2 px-3 sm:px-4 py-2.5 rounded-xl bg-[#060a14] border border-slate-800 text-xs">
          <div class="text-slate-400">
            Mostrando <strong class="text-white font-mono">{store.currentPreviewList.length === 0 ? 0 : ((store.previewPage - 1) * PREVIEW_PAGE_SIZE) + 1}</strong> - <strong class="text-white font-mono">{Math.min(store.previewPage * PREVIEW_PAGE_SIZE, store.currentPreviewList.length)}</strong> de <strong class="text-white font-mono">{store.currentPreviewList.length}</strong> {store.importPreviewTab === 'updated' ? 'actualizaciones' : store.importPreviewTab === 'new' ? 'órdenes nuevas' : 'órdenes para validar'}
          </div>
          {#if store.totalPreviewPages > 1}
            <div class="flex items-center gap-2">
              <button
                type="button"
                onclick={() => store.previewPage = Math.max(1, store.previewPage - 1)}
                disabled={store.previewPage <= 1}
                class="px-3 py-1 rounded-lg border border-slate-700 hover:bg-slate-800 disabled:opacity-30 disabled:cursor-not-allowed text-xs font-semibold text-slate-300 transition cursor-pointer"
              >
                &larr; Anterior
              </button>
              <span class="font-mono text-slate-300 font-bold px-1 text-xs">Pág. {store.previewPage} de {store.totalPreviewPages}</span>
              <button
                type="button"
                onclick={() => store.previewPage = Math.min(store.totalPreviewPages, store.previewPage + 1)}
                disabled={store.previewPage >= store.totalPreviewPages}
                class="px-3 py-1 rounded-lg border border-slate-700 hover:bg-slate-800 disabled:opacity-30 disabled:cursor-not-allowed text-xs font-semibold text-slate-300 transition cursor-pointer"
              >
                Siguiente &rarr;
              </button>
            </div>
          {/if}
        </div>
        
        {#if store.importPreviewTab === 'updated'}
          <!-- LISTA DE ÓRDENES CON ACTUALIZACIONES -->
          {#if store.filteredPreviewUpdatedOrders.length === 0}
            <div class="py-16 text-center text-slate-500 text-xs italic">
              {store.previewSearchQuery.trim() 
                ? 'No se encontraron órdenes con actualizaciones que coincidan con la búsqueda.'
                : 'No hay órdenes con actualizaciones pendientes de aprobación.'}
            </div>
          {:else}
            {#each store.paginatedPreviewUpdatedOrders as order (order.preview_id || `${order.customer_code}-${order.sequential}`)}
              {@const key = order.preview_id || `${order.customer_code}-${order.sequential}`}
              {@const isSelected = store.selectedPreviewKeys.has(key)}
              <div class={`p-4 rounded-xl border transition-all ${
                isSelected 
                  ? 'border-[#0080FF] bg-[#0080FF]/5 shadow-md shadow-blue-950/30' 
                  : 'border-slate-800 bg-[#0d1424] hover:border-slate-700'
              }`}>
                <!-- Cabecera de la Orden -->
                <div class="flex flex-wrap items-center justify-between gap-3 pb-3 border-b border-slate-800">
                  <div class="flex items-center gap-3">
                    <input
                      type="checkbox"
                      checked={isSelected}
                      onchange={() => store.togglePreviewOrder(key)}
                      class="w-4 h-4 rounded accent-[#0080FF] cursor-pointer"
                    />
                    <div class="min-w-0 flex-1">
                      <div class="flex flex-wrap items-center gap-2">
                        <span class="font-mono font-bold text-xs text-[#0080FF]">
                          Cód. Cliente: {order.customer_code}
                        </span>
                        {#if order.sequential && order.sequential !== '000000000'}
                          <span class="font-mono text-[10px] text-slate-400 bg-slate-800 px-1.5 py-0.2 rounded">
                            Ticket: {order.sequential}
                          </span>
                        {/if}
                        <span class="font-bold text-xs text-white">
                          {order.customer_name}
                        </span>
                      </div>
                      <div class="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[10px] text-slate-400 mt-0.5">
                        <span class="text-sky-300 font-semibold">{order.order_type}</span>
                        <span>•</span>
                        <span>Sucursal: <strong class="text-slate-300">{order.sucursal}</strong></span>
                        <span>•</span>
                        <span class="text-amber-400 font-medium">{order.changes.length} campo(s) modificado(s)</span>
                      </div>
                    </div>
                  </div>

                  <!-- Botones de Acción para esta OT -->
                  <div class="flex items-center gap-2">
                    <button
                      type="button"
                      onclick={() => store.openExcludePreviewSingle(order.raw_order)}
                      disabled={store.isCommittingImport}
                      class={`px-2.5 py-1.5 rounded-lg border text-xs font-semibold transition cursor-pointer flex items-center gap-1 active:scale-95 ${
                        appSession.canMoveOutOfEnse
                          ? 'border-rose-500/30 hover:bg-rose-500/20 text-rose-300'
                          : 'border-amber-500/35 hover:bg-amber-500/20 text-amber-300'
                      }`}
                      title={appSession.canMoveOutOfEnse ? 'Trasladar esta OT a Fuera de Área' : 'Ingresar OT y enviar solicitud Fuera de Área para aprobación'}
                    >
                      <svg class={`w-3.5 h-3.5 ${appSession.canMoveOutOfEnse ? 'text-rose-400' : 'text-amber-400'}`} fill="none" stroke="currentColor" viewBox="0 0 24 24">
                        <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M18.364 18.364A9 9 0 005.636 5.636m12.728 12.728A9 9 0 015.636 5.636m12.728 12.728L5.636 5.636"/>
                      </svg>
                      <span>{appSession.canMoveOutOfEnse ? 'Fuera de Área' : 'Solicitar Fuera'}</span>
                    </button>

                    <button
                      type="button"
                      onclick={() => store.handleApproveSingleOrder(order.raw_order, key)}
                      disabled={store.isCommittingImport || store.isFinalWithoutFechaFin(order.raw_order)}
                      class="px-3 py-1.5 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-40 disabled:cursor-not-allowed text-white text-xs font-bold transition shadow-sm flex items-center gap-1.5 cursor-pointer active:scale-95"
                      title={store.isFinalWithoutFechaFin(order.raw_order) ? 'Ingrese la Fecha Fin para habilitar la aprobación' : 'Aprobar únicamente esta orden'}
                    >
                      <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                        <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 13l4 4L19 7"/>
                      </svg>
                      <span>Aprobar esta OT</span>
                    </button>
                  </div>
                </div>

                <!-- ALERTA Y ASIGNACIÓN INLINE DE FECHA FIN PARA ÓRDENES FINALIZADAS -->
                {#if order.requires_fecha_fin || store.isFinalWithoutFechaFin(order.raw_order)}
                  <div class="mt-3 p-3 rounded-xl bg-amber-500/10 border border-amber-500/30 text-xs flex flex-wrap items-center justify-between gap-3 animate-in fade-in">
                    <div class="flex items-center gap-2 text-amber-300">
                      <svg class="w-4 h-4 flex-shrink-0 text-amber-400" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                        <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/>
                      </svg>
                      <div>
                        <span class="font-bold text-amber-200">Fecha Fin Obligatoria:</span>
                        <span class="text-amber-300/90 ml-1">Orden finalizada sin fecha registrada. Ingrese la fecha fin para habilitar la aprobación:</span>
                      </div>
                    </div>
                    
                    <div class="flex flex-wrap items-center gap-2 w-full sm:w-auto">
                      <input
                        type="datetime-local"
                        bind:value={order.raw_order.fecha_fin}
                        onchange={() => {
                          if (order.raw_order.fecha_fin) {
                            order.requires_fecha_fin = false;
                          }
                        }}
                        class="w-full sm:w-auto px-2.5 py-1.5 sm:py-1 text-xs rounded-lg border border-amber-500/40 bg-black/60 text-white font-mono focus:outline-none focus:border-amber-400"
                      />
                      <button
                        type="button"
                        onclick={() => store.setOrderFechaFinNow(order.raw_order, order)}
                        class="w-full sm:w-auto px-2.5 py-1.5 sm:py-1 text-xs font-semibold rounded-lg bg-amber-500/20 hover:bg-amber-500/30 text-amber-200 border border-amber-500/40 transition cursor-pointer"
                        title="Asignar fecha y hora actual automáticamente"
                      >
                        Establecer Hoy
                      </button>
                    </div>
                  </div>
                {/if}

                <!-- Tabla de Diffs / Campos Modificados -->
                <div class="mt-3 overflow-x-auto">
                  <table class="w-full text-xs text-left">
                    <thead>
                      <tr class="text-[10px] uppercase font-bold text-slate-400 border-b border-slate-800/60 pb-1">
                        <th class="py-1 px-2 w-36">Campo Modificado</th>
                        <th class="py-1 px-2">Valor Anterior en Sistema</th>
                        <th class="py-1 px-1 text-center w-8"></th>
                        <th class="py-1 px-2">Nuevo Valor en {store.importPreviewData?.system_code || 'Origen'}</th>
                      </tr>
                    </thead>
                    <tbody class="divide-y divide-slate-800/40">
                      {#each order.changes as diff}
                        <tr class="hover:bg-slate-800/20">
                          <td class="py-1.5 px-2 font-semibold text-slate-300 text-[11px]">
                            {diff.field_label}
                          </td>
                          <td class="py-1.5 px-2">
                            <span class="px-2 py-0.5 rounded text-[11px] font-mono bg-rose-500/10 text-rose-300 border border-rose-500/20 line-through">
                              {diff.old_value || '(Vacío)'}
                            </span>
                          </td>
                          <td class="py-1.5 px-1 text-center text-slate-500 font-bold">
                            &rarr;
                          </td>
                          <td class="py-1.5 px-2">
                            <span class="px-2 py-0.5 rounded text-[11px] font-mono bg-emerald-500/15 text-emerald-300 border border-emerald-500/30 font-semibold">
                              {diff.new_value || '(Vacío)'}
                            </span>
                          </td>
                        </tr>
                      {/each}
                    </tbody>
                  </table>
                </div>
              </div>
            {/each}
          {/if}

        {:else if store.importPreviewTab === 'new'}
          <!-- LISTA DE ÓRDENES NUEVAS -->
          {#if store.filteredPreviewNewOrders.length === 0}
            <div class="py-16 text-center text-slate-500 text-xs italic">
              {store.previewSearchQuery.trim() 
                ? 'No se encontraron órdenes nuevas que coincidan con la búsqueda.'
                : 'No hay órdenes nuevas pendientes de ingreso.'}
            </div>
          {:else}
            {#each store.paginatedPreviewNewOrders as order (order.preview_id || `${order.customer_code}-${order.sequential}`)}
              {@const key = order.preview_id || `${order.customer_code}-${order.sequential}`}
              {@const isSelected = store.selectedPreviewKeys.has(key)}
              <div class={`p-4 rounded-xl border transition-all ${
                isSelected 
                  ? 'border-emerald-500 bg-emerald-500/5 shadow-md shadow-emerald-950/30' 
                  : 'border-slate-800 bg-[#0d1424] hover:border-slate-700'
              }`}>
                <!-- Cabecera de la Orden Nueva -->
                <div class="flex flex-wrap items-center justify-between gap-3 pb-2 border-b border-slate-800">
                  <div class="flex items-center gap-3">
                    <input
                      type="checkbox"
                      checked={isSelected}
                      onchange={() => store.togglePreviewOrder(key)}
                      class="w-4 h-4 rounded accent-emerald-500 cursor-pointer"
                    />
                    <div class="min-w-0 flex-1">
                      <div class="flex flex-wrap items-center gap-2">
                        <span class="px-1.5 py-0.2 rounded text-[10px] font-bold bg-emerald-500/20 text-emerald-400 border border-emerald-500/30">
                          NUEVA OT
                        </span>
                        <span class="font-mono font-bold text-xs text-white">
                          #{order.customer_code}
                        </span>
                        {#if order.sequential && order.sequential !== '000000000'}
                          <span class="font-mono text-[10px] text-slate-400 bg-slate-800 px-1.5 py-0.2 rounded">
                            Ticket: {order.sequential}
                          </span>
                        {/if}
                        <span class="font-bold text-xs text-slate-200">
                          {order.customer_name}
                        </span>
                      </div>
                      <div class="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[10px] text-slate-400 mt-0.5">
                        <span class="text-sky-300 font-semibold">{order.order_type}</span>
                        <span>•</span>
                        <span>Sucursal: <strong class="text-slate-300">{order.sucursal}</strong></span>
                        {#if order.estado}
                          <span>•</span>
                          <span class="text-amber-300 font-mono">Estado {order.raw_order?.source_system || store.importPreviewData?.system_code || 'Origen'}: {order.estado}</span>
                        {/if}
                      </div>
                    </div>
                  </div>

                  <!-- Botones de Acción para esta Orden Nueva -->
                  <div class="flex items-center gap-2">
                    <button
                      type="button"
                      onclick={() => store.openExcludePreviewSingle(order.raw_order)}
                      disabled={store.isCommittingImport}
                      class={`px-2.5 py-1.5 rounded-lg border text-xs font-semibold transition cursor-pointer flex items-center gap-1 active:scale-95 ${
                        appSession.canMoveOutOfEnse
                          ? 'border-rose-500/30 hover:bg-rose-500/20 text-rose-300'
                          : 'border-amber-500/35 hover:bg-amber-500/20 text-amber-300'
                      }`}
                      title={appSession.canMoveOutOfEnse ? 'Trasladar esta OT a Fuera de Área' : 'Ingresar OT y enviar solicitud Fuera de Área para aprobación'}
                    >
                      <svg class={`w-3.5 h-3.5 ${appSession.canMoveOutOfEnse ? 'text-rose-400' : 'text-amber-400'}`} fill="none" stroke="currentColor" viewBox="0 0 24 24">
                        <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M18.364 18.364A9 9 0 005.636 5.636m12.728 12.728A9 9 0 015.636 5.636m12.728 12.728L5.636 5.636"/>
                      </svg>
                      <span>{appSession.canMoveOutOfEnse ? 'Fuera de Área' : 'Solicitar Fuera'}</span>
                    </button>

                    <button
                      type="button"
                      onclick={() => store.handleApproveSingleOrder(order.raw_order, key)}
                      disabled={store.isCommittingImport || store.isFinalWithoutFechaFin(order.raw_order)}
                      class="px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-40 disabled:cursor-not-allowed text-white text-xs font-bold transition shadow-sm flex items-center gap-1.5 cursor-pointer active:scale-95"
                      title={store.isFinalWithoutFechaFin(order.raw_order) ? 'Ingrese la Fecha Fin para habilitar la aprobación' : 'Aprobar e ingresar esta orden inmediatamente'}
                    >
                      <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                        <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 4v16m8-8H4"/>
                      </svg>
                      <span>Aprobar e Ingresar</span>
                    </button>
                  </div>
                </div>

                <!-- ALERTA Y ASIGNACIÓN INLINE DE FECHA FIN PARA ÓRDENES NUEVAS FINALIZADAS -->
                {#if order.requires_fecha_fin || store.isFinalWithoutFechaFin(order.raw_order)}
                  <div class="mt-3 p-3 rounded-xl bg-amber-500/10 border border-amber-500/30 text-xs flex flex-wrap items-center justify-between gap-3 animate-in fade-in">
                    <div class="flex items-center gap-2 text-amber-300">
                      <svg class="w-4 h-4 flex-shrink-0 text-amber-400" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                        <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/>
                      </svg>
                      <div>
                        <span class="font-bold text-amber-200">Fecha Fin Obligatoria:</span>
                        <span class="text-amber-300/90 ml-1">Orden con estado finalizado en {store.importPreviewData?.system_code || 'origen'} ({order.estado}) sin fecha fin. Ingrese fecha para habilitar aprobación:</span>
                      </div>
                    </div>
                    
                    <div class="flex flex-wrap items-center gap-2 w-full sm:w-auto">
                      <input
                        type="datetime-local"
                        bind:value={order.raw_order.fecha_fin}
                        onchange={() => {
                          if (order.raw_order.fecha_fin) {
                            order.requires_fecha_fin = false;
                            store.importPreviewData = store.importPreviewData;
                          }
                        }}
                        class="w-full sm:w-auto px-2.5 py-1.5 sm:py-1 text-xs rounded-lg border border-amber-500/40 bg-black/60 text-white font-mono focus:outline-none focus:border-amber-400"
                      />
                      <button
                        type="button"
                        onclick={() => store.setOrderFechaFinNow(order.raw_order, order)}
                        class="w-full sm:w-auto px-2.5 py-1.5 sm:py-1 text-xs font-semibold rounded-lg bg-amber-500/20 hover:bg-amber-500/30 text-amber-200 border border-amber-500/40 transition cursor-pointer"
                        title="Asignar fecha y hora actual automáticamente"
                      >
                        Establecer Hoy
                      </button>
                    </div>
                  </div>
                {/if}

                <!-- Detalles de la Orden Nueva -->
                <div class="grid grid-cols-2 md:grid-cols-4 gap-2 mt-2.5 text-[11px]">
                  <div>
                    <span class="text-[10px] text-slate-400 block">Sector / Barrio:</span>
                    <span class="text-slate-200 truncate block">{order.sector || 'Sin sector'} / {order.barrio || 'Sin colonia'}</span>
                  </div>
                  <div>
                    <span class="text-[10px] text-slate-400 block">Plan:</span>
                    <span class="text-slate-200 truncate block font-mono">{order.plan_name || 'Sin plan'}</span>
                  </div>
                  <div>
                    <span class="text-[10px] text-slate-400 block">Técnico {store.importPreviewData?.system_code || 'Origen'}:</span>
                    <span class="text-slate-200 truncate block">{order.tecnico || 'Sin asignar'}</span>
                  </div>
                  <div>
                    <span class="text-[10px] text-slate-400 block">Fecha Registro:</span>
                    <span class="text-slate-200 truncate block font-mono">{order.fecha_registro || '—'}</span>
                  </div>
                </div>

                {#if order.origin_notes}
                  <div class="mt-2 p-2 rounded bg-slate-900/80 border border-slate-800 text-[10px] text-amber-200/90 line-clamp-2">
                    <strong class="text-amber-400">Observaciones:</strong> {order.origin_notes}
                  </div>
                {/if}
              </div>
            {/each}
          {/if}

        {:else if store.importPreviewTab === 'validation'}
          <!-- LISTA DE ÓRDENES QUE REQUIEREN VALIDACIÓN DE FECHA FIN -->
          {#if store.filteredPreviewValidationOrders.length === 0}
            <div class="py-16 text-center text-slate-400 text-xs italic space-y-2">
              <div class="w-10 h-10 rounded-full bg-emerald-500/20 text-emerald-400 mx-auto flex items-center justify-center font-bold">
                ✓
              </div>
              <div class="text-white font-semibold text-sm">
                No hay órdenes pendientes de validación
              </div>
              <p class="text-slate-400 max-w-md mx-auto">
                Todas las órdenes finalizadas cuentan con su fecha fin válida y están listas en "Órdenes Nuevas" o "Con Actualizaciones".
              </p>
            </div>
          {:else}
            <!-- ACCIONES RÁPIDAS EN CABECERA DE VALIDACIÓN -->
            <div class="p-4 rounded-xl bg-amber-500/10 border border-amber-500/30 flex flex-wrap items-center justify-between gap-3 text-xs">
              <div class="flex items-center gap-2.5 text-amber-300">
                <svg class="w-5 h-5 flex-shrink-0 text-amber-400" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/>
                </svg>
                <div>
                  <span class="font-bold text-amber-200">
                    {store.previewValidationOrders.length} orden(es) finalizadas sin Fecha Fin asignada:
                  </span>
                  <span class="text-amber-300/90 ml-1">
                    Ingrese la fecha fin a cada orden o aplique la fecha/hora actual a todas para habilitar su aprobación.
                  </span>
                </div>
              </div>

              <button
                type="button"
                onclick={store.setAllValidationOrdersFechaFinNow}
                disabled={store.isCommittingImport}
                class="px-3.5 py-2 rounded-lg bg-amber-500 hover:bg-amber-400 text-slate-950 font-bold transition flex items-center gap-1.5 shadow-md active:scale-95 cursor-pointer text-xs"
                title="Asignar la fecha y hora actual a todas las órdenes de validación"
              >
                <svg class="w-4 h-4 text-slate-950" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z"/>
                </svg>
                <span>Establecer Fecha Fin Hoy a Todas ({store.previewValidationOrders.length})</span>
              </button>
            </div>

            {#each store.paginatedPreviewValidationOrders as order (order.preview_id || `${order.customer_code}-${order.sequential}`)}
              {@const key = order.preview_id || `${order.customer_code}-${order.sequential}`}
              {@const isSelected = store.selectedPreviewKeys.has(key)}
              {@const isUpdate = 'changes' in order}
              <div class={`p-4 rounded-xl border transition-all ${
                isSelected 
                  ? 'border-amber-500 bg-amber-500/5 shadow-md shadow-amber-950/30' 
                  : 'border-amber-500/40 bg-[#0d1424] hover:border-amber-500/70'
              }`}>
                <!-- Cabecera de la Orden para Validación -->
                <div class="flex flex-wrap items-center justify-between gap-3 pb-2 border-b border-slate-800">
                  <div class="flex items-center gap-3">
                    <input
                      type="checkbox"
                      checked={isSelected}
                      onchange={() => store.togglePreviewOrder(key)}
                      class="w-4 h-4 rounded accent-amber-500 cursor-pointer"
                    />
                    <div class="min-w-0 flex-1">
                      <div class="flex flex-wrap items-center gap-2">
                        {#if isUpdate}
                          <span class="px-1.5 py-0.2 rounded text-[10px] font-bold bg-blue-500/20 text-blue-400 border border-blue-500/30">
                            MODIFICACIÓN
                          </span>
                        {:else}
                          <span class="px-1.5 py-0.2 rounded text-[10px] font-bold bg-emerald-500/20 text-emerald-400 border border-emerald-500/30">
                            NUEVA OT
                          </span>
                        {/if}
                        <span class="font-mono font-bold text-xs text-white">
                          #{order.customer_code}
                        </span>
                        {#if order.sequential && order.sequential !== '000000000'}
                          <span class="font-mono text-[10px] text-slate-400 bg-slate-800 px-1.5 py-0.2 rounded">
                            Ticket: {order.sequential}
                          </span>
                        {/if}
                        <span class="font-bold text-xs text-slate-200">
                          {order.customer_name}
                        </span>
                      </div>
                      <div class="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[10px] text-slate-400 mt-0.5">
                        <span class="text-sky-300 font-semibold">{order.order_type}</span>
                        <span>•</span>
                        <span>Sucursal: <strong class="text-slate-300">{order.sucursal}</strong></span>
                        <span>•</span>
                        <span class="text-amber-300 font-mono font-semibold">Estado {order.raw_order?.source_system || store.importPreviewData?.system_code || 'Origen'}: {order.raw_order.estado || 'TERMINADO'}</span>
                        {#if order.raw_order.tecnico}
                          <span>•</span>
                          <span>Técnico: <strong class="text-slate-300">{order.raw_order.tecnico}</strong></span>
                        {/if}
                      </div>
                    </div>
                  </div>

                  <!-- Botones de Acción para esta OT en Validación -->
                  <div class="flex items-center gap-2">
                    <button
                      type="button"
                      onclick={() => store.openExcludePreviewSingle(order.raw_order)}
                      disabled={store.isCommittingImport}
                      class={`px-2.5 py-1.5 rounded-lg border text-xs font-semibold transition cursor-pointer flex items-center gap-1 active:scale-95 ${
                        appSession.canMoveOutOfEnse
                          ? 'border-rose-500/30 hover:bg-rose-500/20 text-rose-300'
                          : 'border-amber-500/35 hover:bg-amber-500/20 text-amber-300'
                      }`}
                      title={appSession.canMoveOutOfEnse ? 'Trasladar esta OT a Fuera de Área' : 'Ingresar OT y enviar solicitud Fuera de Área para aprobación'}
                    >
                      <svg class={`w-3.5 h-3.5 ${appSession.canMoveOutOfEnse ? 'text-rose-400' : 'text-amber-400'}`} fill="none" stroke="currentColor" viewBox="0 0 24 24">
                        <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M18.364 18.364A9 9 0 005.636 5.636m12.728 12.728A9 9 0 015.636 5.636m12.728 12.728L5.636 5.636"/>
                      </svg>
                      <span>{appSession.canMoveOutOfEnse ? 'Fuera de Área' : 'Solicitar Fuera'}</span>
                    </button>

                    <button
                      type="button"
                      onclick={() => store.handleApproveSingleOrder(order.raw_order, key)}
                      disabled={store.isCommittingImport || store.isFinalWithoutFechaFin(order.raw_order)}
                      class="px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-40 disabled:cursor-not-allowed text-white text-xs font-bold transition shadow-sm flex items-center gap-1.5 cursor-pointer active:scale-95"
                      title={store.isFinalWithoutFechaFin(order.raw_order) ? 'Asigne Fecha Fin primero para habilitar' : 'Aprobar e ingresar esta orden'}
                    >
                      <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                        <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 13l4 4L19 7"/>
                      </svg>
                      <span>Aprobar OT</span>
                    </button>
                  </div>
                </div>

                <!-- SELECTOR DE FECHA FIN INLINE -->
                <div class="mt-3 p-3 rounded-xl bg-black/40 border border-amber-500/30 text-xs flex flex-wrap items-center justify-between gap-2 sm:gap-3">
                  <div class="flex flex-wrap items-center gap-2 text-amber-300 w-full sm:w-auto">
                    <span class="font-bold text-amber-200">Fecha Fin Requerida:</span>
                    <input
                      type="datetime-local"
                      bind:value={order.raw_order.fecha_fin}
                      onchange={() => {
                        if (order.raw_order.fecha_fin) {
                          order.requires_fecha_fin = false;
                          if ('changes' in order) {
                            const idx = (order as ImportPreviewUpdatedOrder).changes.findIndex(c => c.field_key === 'fecha_fin_requerida');
                            if (idx !== -1) {
                              (order as ImportPreviewUpdatedOrder).changes[idx].new_value = order.raw_order.fecha_fin;
                            }
                          }
                          store.importPreviewData = store.importPreviewData;
                        }
                      }}
                      class="w-full sm:w-auto px-2.5 py-1.5 sm:py-1 text-xs rounded-lg border border-amber-500/40 bg-black/80 text-white font-mono focus:outline-none focus:border-amber-400"
                    />
                  </div>

                  <button
                    type="button"
                    onclick={() => store.setOrderFechaFinNow(order.raw_order, order)}
                    class="w-full sm:w-auto px-2.5 py-1.5 sm:py-1 text-xs font-semibold rounded-lg bg-amber-500/20 hover:bg-amber-500/30 text-amber-200 border border-amber-500/40 transition cursor-pointer"
                    title="Asignar fecha y hora actual automáticamente"
                  >
                    Establecer Hoy
                  </button>
                </div>
              </div>
            {/each}
          {/if}

        {:else if store.importPreviewTab === 'non_ense'}
          <!-- LISTA DE ÓRDENES FUERA DE ENSE / OMITIDAS POR TIPO NO HABILITADO -->
          <div class="space-y-4">
            
            <!-- TARJETA INFORMATIVA PRINCIPAL -->
            <div class="p-4 rounded-xl bg-slate-900/80 border border-slate-700/80 text-xs space-y-3">
              <div class="flex items-start justify-between gap-3 flex-wrap">
                <div class="flex items-center gap-2.5 text-slate-200">
                  <div class="w-8 h-8 rounded-lg bg-slate-800 text-slate-300 border border-slate-700 flex items-center justify-center flex-shrink-0 font-bold">
                    i
                  </div>
                  <div>
                    <h4 class="font-bold text-sm text-white">
                      Órdenes Fuera de Área Operativa ({store.previewNonEnseOrders.length} detectadas)
                    </h4>
                    <p class="text-slate-400 text-[11px] mt-0.5">
                      Estas órdenes pertenecen a tipos de ticket o labores que actualmente no están habilitados como operativos en el catálogo. Puedes habilitar cada labor aquí mismo para ingresarlas al flujo de trabajo, o trasladarlas formalmente a Fuera de Área.
                    </p>
                  </div>
                </div>

                <button
                  type="button"
                  onclick={store.goToOrderTypes}
                  class="px-3 py-1.5 rounded-lg border border-slate-700 bg-slate-800 hover:bg-slate-700 text-slate-200 text-xs font-semibold transition cursor-pointer flex items-center gap-1.5 flex-shrink-0"
                >
                  <svg class="w-3.5 h-3.5 text-[#0080FF]" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M10.325 4.317c.426-1.756 2.924-1.756 3.35 0a1.724 1.724 0 002.573 1.066c1.543-.94 3.31.826 2.37 2.37a1.724 1.724 0 001.065 2.572c1.756.426 1.756 2.924 0 3.35a1.724 1.724 0 00-1.066 2.573c.94 1.543-.826 3.31-2.37 2.37a1.724 1.724 0 00-2.572 1.065c-.426 1.756-2.924 1.756-3.35 0a1.724 1.724 0 00-2.573-1.066c-1.543.94-3.31-.826-2.37-2.37a1.724 1.724 0 00-1.065-2.572c-1.756-.426-1.756-2.924 0-3.35a1.724 1.724 0 001.066-2.573c-.94-1.543.826-3.31 2.37-2.37.996.608 2.296.07 2.572-1.065z"/><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15 12a3 3 0 11-6 0 3 3 0 016 0z"/></svg>
                  <span>Ir a Tipos de Orden</span>
                </button>
              </div>

              <!-- RESUMEN DE TIPOS OMITIDOS CON BOTÓN DE 1-CLIC -->
              {#if store.importPreviewData?.skipped_types && store.importPreviewData.skipped_types.length > 0}
                <div class="pt-2 border-t border-slate-800">
                  <span class="text-[11px] font-bold uppercase tracking-wider text-slate-300 block mb-2">
                    Tipos de ticket detectados en este archivo:
                  </span>
                  <div class="grid grid-cols-1 sm:grid-cols-2 md:grid-cols-3 gap-2">
                    {#each store.importPreviewData.skipped_types as st}
                      <div class="p-2.5 rounded-lg bg-[#060a14] border border-slate-800 flex items-center justify-between gap-2">
                        <div class="min-w-0">
                          <span class="font-bold text-white text-xs block truncate" title={st.name}>
                            {st.name}
                          </span>
                          <span class="text-[10px] text-slate-400 font-mono">
                            {st.count} {st.count === 1 ? 'orden' : 'órdenes'}
                          </span>
                        </div>
                        <button
                          type="button"
                          onclick={() => store.handleEnableOrderTypeForEnse(st)}
                          disabled={store.isCommittingImport}
                          class="px-2.5 py-1 rounded bg-[#0080FF] hover:bg-[#0070E0] text-white font-bold text-[11px] transition shadow flex items-center gap-1 active:scale-95 cursor-pointer flex-shrink-0"
                          title="Habilitar este tipo de labor para operación e incorporar las órdenes a la importación"
                        >
                          <svg class="w-3 h-3" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 4v16m8-8H4"/></svg>
                          <span>Habilitar Labor</span>
                        </button>
                      </div>
                    {/each}
                  </div>
                </div>
              {/if}
            </div>

            <!-- LISTA PAGINADA DE ÓRDENES NO APLICABLES -->
            {#if store.filteredPreviewNonEnseOrders.length === 0}
              <div class="py-12 text-center text-slate-500 text-xs italic">
                {store.previewSearchQuery.trim()
                  ? 'No se encontraron órdenes que coincidan con la búsqueda.'
                  : 'No hay órdenes Fuera de Área pendientes.'}
              </div>
            {:else}
              {#each store.paginatedPreviewNonEnseOrders as order (order.preview_id || `${order.customer_code}-${order.sequential}`)}
                {@const key = order.preview_id || `${order.customer_code}-${order.sequential}`}
                {@const isSelected = store.selectedPreviewKeys.has(key)}
                <div class={`p-3.5 rounded-xl border transition-all ${
                  isSelected 
                    ? 'border-[#0080FF] bg-blue-500/5 shadow-md' 
                    : 'border-slate-800 bg-[#0d1424] hover:border-slate-700'
                }`}>
                  <div class="flex flex-wrap items-center justify-between gap-3">
                    <div class="flex items-center gap-3">
                      <input
                        type="checkbox"
                        checked={isSelected}
                        onchange={() => store.togglePreviewOrder(key)}
                        class="w-4 h-4 rounded accent-[#0080FF] cursor-pointer"
                      />
                      <div>
                        <div class="flex items-center gap-2 flex-wrap">
                          <span class="px-1.5 py-0.2 rounded text-[10px] font-bold bg-slate-800 text-slate-300 border border-slate-700">
                            FUERA ÁREA
                          </span>
                          <span class="font-mono font-bold text-xs text-white">
                            #{order.customer_code}
                          </span>
                          {#if order.sequential && order.sequential !== '000000000'}
                            <span class="font-mono text-[10px] text-slate-400 bg-slate-800 px-1.5 py-0.2 rounded">
                              Ticket: {order.sequential}
                            </span>
                          {/if}
                          <span class="font-bold text-xs text-slate-200">
                            {order.customer_name}
                          </span>
                        </div>
                        <div class="flex items-center gap-2 text-[10px] text-slate-400 mt-0.5 flex-wrap">
                          <span class="text-slate-200 font-semibold">{order.order_type}</span>
                          <span>•</span>
                          <span>Sucursal: <strong class="text-slate-300">{order.sucursal}</strong></span>
                          {#if order.estado}
                            <span>•</span>
                            <span class="text-amber-300 font-mono">Estado: {order.estado}</span>
                          {/if}
                          {#if order.barrio}
                            <span>•</span>
                            <span class="text-slate-300">Colonia: {order.barrio}</span>
                          {/if}
                        </div>
                      </div>
                    </div>

                    <div class="flex items-center gap-2">
                      {#if appSession.canMoveOutOfEnse}
                        <button
                          type="button"
                          onclick={() => store.openExcludePreviewSingle(order.raw_order)}
                          disabled={store.isCommittingImport}
                          class="px-2.5 py-1.5 rounded-lg border border-rose-500/30 hover:bg-rose-500/20 text-rose-300 text-xs font-semibold transition cursor-pointer flex items-center gap-1 active:scale-95"
                          title="Trasladar esta OT a Fuera de Área"
                        >
                          <svg class="w-3.5 h-3.5 text-rose-400" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M18.364 18.364A9 9 0 005.636 5.636m12.728 12.728A9 9 0 015.636 5.636m12.728 12.728L5.636 5.636"/>
                          </svg>
                          <span>Fuera de Área</span>
                        </button>
                      {/if}

                      {#if appSession.canManageCatOrderTypes && store.importPreviewData?.skipped_types}
                        {@const matchType = store.importPreviewData.skipped_types.find(st => st.name.trim().toUpperCase() === order.order_type.trim().toUpperCase())}
                        {#if matchType}
                          <button
                            type="button"
                            onclick={() => store.handleEnableOrderTypeForEnse(matchType)}
                            disabled={store.isCommittingImport}
                            class="px-2.5 py-1.5 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] text-white text-xs font-semibold transition cursor-pointer flex items-center gap-1 active:scale-95"
                            title={`Habilitar el tipo "${order.order_type}" para operación`}
                          >
                            <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 4v16m8-8H4"/></svg>
                            <span>Habilitar Labor</span>
                          </button>
                        {/if}
                      {/if}
                    </div>
                  </div>
                </div>
              {/each}
            {/if}
          </div>
        {/if}

        <!-- CONTROLES DE PAGINACIÓN INFERIOR (SI HAY MÁS DE 1 PÁGINA) -->
        {#if store.totalPreviewPages > 1}
          <PaginationBar
            currentCount={store.currentPreviewList.length}
            totalItems={store.currentPreviewList.length}
            currentPage={store.previewPage}
            pageSize={PREVIEW_PAGE_SIZE}
            itemLabel="registros"
            variant="preview"
            onPageChange={(nextPage) => store.previewPage = nextPage}
          />
        {/if}

      </div>

      <!-- BARRA DE PROGRESO EN VIVO DURANTE APROBACIÓN MASIVA -->
      {#if store.importCommitProgress?.active}
        <div class="px-6 py-3 border-t border-slate-800 bg-[#081022] space-y-2 flex-shrink-0">
          <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
            <div class="flex items-center gap-2 font-bold text-white">
              <div class="w-3.5 h-3.5 border-2 border-emerald-400/30 border-t-emerald-400 rounded-full animate-spin"></div>
              <span>
                Importando lote {store.importCommitProgress.currentBatch} de {store.importCommitProgress.totalBatches} —
                <span class="text-emerald-400 font-mono">{store.importCommitProgress.processed} / {store.importCommitProgress.total}</span> OTs
              </span>
            </div>
            <div class="flex flex-wrap items-center gap-3 text-[11px] font-mono">
              <span class="text-sky-400">{store.importCommitProgress.newCount} nuevas</span>
              <span class="text-amber-400">{store.importCommitProgress.updatedCount} act.</span>
              {#if store.importCommitProgress.ratePerSecond > 0}
                <span class="text-slate-300">{store.importCommitProgress.ratePerSecond} OTs/s</span>
              {/if}
              <span class="text-slate-400">Transcurrido: {formatEtaSeconds(store.importCommitProgress.elapsedSeconds)}</span>
              <span class="px-2 py-0.5 rounded bg-emerald-500/15 text-emerald-300 border border-emerald-500/30 font-bold">
                Restante est.: {formatEtaSeconds(store.importCommitProgress.estimatedRemainingSeconds)}
              </span>
              <span class="font-black text-white text-sm">{store.importCommitProgress.percent}%</span>
            </div>
          </div>
          <div data-win98-progress-track="true" class="w-full h-2.5 rounded-full bg-slate-800 overflow-hidden">
            <div
              data-win98-progress-fill="true"
              class="h-full rounded-full bg-gradient-to-r from-[#0080FF] to-emerald-500 transition-all duration-300"
              style="width: {Math.max(2, store.importCommitProgress.percent)}%"
            ></div>
          </div>
        </div>
      {/if}

      <!-- PIE INFERIOR CON ACCIONES EN LOTE -->
      <div class="px-3.5 sm:px-6 py-3 sm:py-4 border-t border-slate-800 bg-[#060a14] flex flex-wrap items-center justify-between gap-2.5 sm:gap-3 flex-shrink-0">
        <div class="flex items-center gap-2 text-xs text-slate-400">
          <span class="font-bold text-white font-mono">{store.selectedPreviewKeys.size}</span>
          <span>órdenes seleccionadas</span>
        </div>

        <div class="flex flex-wrap items-center gap-2 sm:gap-3 w-full sm:w-auto justify-end">
          <button
            type="button"
            onclick={store.requestDiscardPreview}
            disabled={store.isCommittingImport || store.isExcludingPreview}
            class="px-4 py-2 rounded-xl border border-slate-700 hover:bg-slate-800 text-slate-300 text-xs font-semibold transition cursor-pointer"
          >
            Cerrar / Descartar
          </button>

          {#if appSession.canMoveOutOfEnse || store.importPreviewTab !== 'non_ense'}
            <!-- Botón de Traslado o Solicitud Fuera de ENSE en Lote -->
            <button
              type="button"
              onclick={store.openExcludePreviewSelected}
              disabled={store.selectedPreviewKeys.size === 0 || store.isCommittingImport || store.isExcludingPreview}
              class={`px-3.5 py-2 rounded-xl border disabled:opacity-40 disabled:cursor-not-allowed text-xs font-bold transition flex items-center gap-1.5 cursor-pointer active:scale-95 ${
                appSession.canMoveOutOfEnse
                  ? 'border-rose-500/40 hover:bg-rose-500/20 text-rose-300'
                  : 'border-amber-500/40 hover:bg-amber-500/20 text-amber-300'
              }`}
              title={appSession.canMoveOutOfEnse ? 'Trasladar las órdenes seleccionadas a la pestaña Fuera de Área' : 'Ingresar órdenes seleccionadas y enviar solicitud Fuera de Área'}
            >
              <svg class={`w-4 h-4 ${appSession.canMoveOutOfEnse ? 'text-rose-400' : 'text-amber-400'}`} fill="none" stroke="currentColor" viewBox="0 0 24 24">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M18.364 18.364A9 9 0 005.636 5.636m12.728 12.728A9 9 0 015.636 5.636m12.728 12.728L5.636 5.636"/>
              </svg>
              <span>{appSession.canMoveOutOfEnse ? 'Fuera de Área' : 'Solicitar Fuera'} ({store.selectedPreviewKeys.size})</span>
            </button>
          {/if}

          <button
            type="button"
            onclick={store.handleApproveSelectedOrders}
            disabled={store.selectedPreviewKeys.size === 0 || store.isCommittingImport || store.isExcludingPreview}
            class="px-4 py-2 rounded-xl bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-40 disabled:cursor-not-allowed text-white text-xs font-bold transition shadow-lg shadow-blue-500/20 flex items-center gap-1.5 cursor-pointer active:scale-95"
          >
            {#if store.isCommittingImport}
              <div class="w-3.5 h-3.5 border-2 border-white/30 border-t-white rounded-full animate-spin"></div>
              <span>{store.importCommitProgress ? `${store.importCommitProgress.percent}% (${store.importCommitProgress.processed}/${store.importCommitProgress.total})` : 'Procesando...'}</span>
            {:else}
              <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 13l4 4L19 7"/>
              </svg>
              <span>Aprobar Seleccionadas ({store.selectedPreviewKeys.size})</span>
            {/if}
          </button>

          <button
            type="button"
            onclick={store.handleApproveAllOrders}
            disabled={store.isCommittingImport || store.isExcludingPreview || (store.previewValidUpdatedOrders.length === 0 && store.previewValidNewOrders.length === 0)}
            class="px-5 py-2 rounded-xl bg-emerald-600 hover:bg-emerald-500 disabled:opacity-40 disabled:cursor-not-allowed text-white text-xs font-bold transition shadow-lg shadow-emerald-500/20 flex items-center gap-1.5 cursor-pointer active:scale-95"
          >
            {#if store.isCommittingImport}
              <div class="w-3.5 h-3.5 border-2 border-white/30 border-t-white rounded-full animate-spin"></div>
              <span>{store.importCommitProgress ? `Aprobando ${store.importCommitProgress.percent}% • ETA ${formatEtaSeconds(store.importCommitProgress.estimatedRemainingSeconds)}` : 'Aprobando Todo...'}</span>
            {:else}
              <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12l2 2 4-4m6 2a9 9 0 11-18 0 9 9 0 0118 0z"/>
              </svg>
              {#if store.previewValidationOrders.length > 0}
                <span>Aprobar Válidas ({store.previewValidUpdatedOrders.length + store.previewValidNewOrders.length})</span>
              {:else}
                <span>Aprobar Todo ({store.importPreviewData.updated_orders.length + store.importPreviewData.new_orders.length})</span>
              {/if}
            {/if}
          </button>
        </div>
      </div>

  </ModalShell>
{/if}

<!-- MODAL DE CONFIRMACIÓN PARA DESCARTAR / CERRAR PREVIEW DE IMPORTACIÓN -->
{#if store.isConfirmDiscardPreviewOpen}
  <ModalShell
    zIndexClass="z-[10001]"
    ariaLabelledby="confirm-discard-title"
    panelClass="w-full max-w-md rounded-2xl border border-amber-500/40 bg-[#0d1424] shadow-2xl shadow-amber-950/40 p-6 space-y-4 text-white animate-in zoom-in-95 duration-150"
  >
      <div class="flex items-start gap-3.5">
        <div class="w-10 h-10 rounded-xl bg-amber-500/15 border border-amber-500/30 flex items-center justify-center text-amber-400 flex-shrink-0">
          <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"/>
          </svg>
        </div>
        <div>
          <h3 id="confirm-discard-title" class="text-sm font-bold text-white">
            ¿Descartar revisión de importación?
          </h3>
          <p class="text-xs text-slate-300 mt-1">
            Si sales ahora se cancelará la revisión del archivo y no se aplicará ningún cambio ni inserción a la base de datos operativa.
          </p>
          {#if store.previewValidationOrders.length > 0}
            <div class="mt-2 text-[11px] text-amber-300 bg-amber-500/10 border border-amber-500/20 rounded-lg p-2 font-medium">
              Hay {store.previewValidationOrders.length} orden(es) pendientes en validación de Fecha Fin.
            </div>
          {/if}
        </div>
      </div>

      <div class="flex items-center justify-end gap-3 pt-2 border-t border-slate-800">
        <button
          type="button"
          onclick={() => store.isConfirmDiscardPreviewOpen = false}
          class="px-4 py-2 rounded-xl border border-slate-700 hover:bg-slate-800 text-slate-300 text-xs font-semibold transition cursor-pointer"
        >
          Continuar Revisando
        </button>
        <button
          type="button"
          onclick={store.confirmDiscardPreview}
          class="px-4 py-2 rounded-xl bg-rose-600 hover:bg-rose-500 text-white text-xs font-bold transition shadow-lg shadow-rose-600/20 cursor-pointer active:scale-95"
        >
          Sí, Descartar y Salir
        </button>
      </div>
  </ModalShell>
{/if}

<!-- MODAL DE CONFIRMACIÓN PARA TRASLADO FUERA DE ENSE DESDE PREVIEW (SIN EMOJIS) -->
{#if store.isExcludePreviewModalOpen}
  <ModalShell
    zIndexClass="z-[10000]"
    ariaLabelledby="exclude-preview-title"
    panelClass="w-full max-w-md rounded-2xl border border-rose-500/40 bg-[#0d1424] shadow-2xl shadow-rose-950/40 p-6 space-y-4 text-white animate-in zoom-in-95 duration-150"
  >
      <div class="flex items-start gap-3.5">
        <div class="w-10 h-10 rounded-xl bg-rose-500/15 border border-rose-500/30 flex items-center justify-center text-rose-400 flex-shrink-0">
          <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M18.364 18.364A9 9 0 005.636 5.636m12.728 12.728A9 9 0 015.636 5.636m12.728 12.728L5.636 5.636"/>
          </svg>
        </div>
        <div>
          <h3 id="exclude-preview-title" class="text-sm font-bold text-white">
            {appSession.canMoveOutOfEnse ? 'Trasladar a Fuera de Área' : 'Solicitar Traslado a Fuera de Área'}
          </h3>
          <p class="text-xs text-slate-400 mt-1">
            {#if appSession.canMoveOutOfEnse}
              Se trasladarán <strong class="text-rose-300 font-mono">{store.previewOrdersToExclude.length}</strong> orden(es). Quedarán archivadas en la pestaña "Fuera de Área" sin alterar las métricas operativas.
            {:else}
              Se ingresarán <strong class="text-amber-300 font-mono">{store.previewOrdersToExclude.length}</strong> orden(es) a operación y se enviará una solicitud a Supervisión. Permanecerán en tu cuadro y conteos hasta ser aprobadas.
            {/if}
          </p>
        </div>
      </div>

      <div class="space-y-2">
        <span class="block text-xs font-semibold text-slate-300">
          Motivo o destino del traslado:
        </span>
        <div class="grid grid-cols-2 gap-1.5 text-xs">
          <button
            type="button"
            onclick={() => store.previewExcludeReason = 'No corresponde al área operativa'}
            class={`px-2 py-1.5 rounded border text-left transition cursor-pointer ${store.previewExcludeReason === 'No corresponde al área operativa' ? 'border-[#0080FF] bg-[#0080FF]/15 text-white font-semibold' : 'border-slate-700 bg-slate-800/60 text-slate-400 hover:text-slate-200'}`}
          >
            Fuera de Área / Cobertura
          </button>
          <button
            type="button"
            onclick={() => store.previewExcludeReason = 'Área Corporativa'}
            class={`px-2 py-1.5 rounded border text-left transition cursor-pointer ${store.previewExcludeReason === 'Área Corporativa' ? 'border-[#0080FF] bg-[#0080FF]/15 text-white font-semibold' : 'border-slate-700 bg-slate-800/60 text-slate-400 hover:text-slate-200'}`}
          >
            Corporativo
          </button>
          <button
            type="button"
            onclick={() => store.previewExcludeReason = 'Planta Externa / Redes'}
            class={`px-2 py-1.5 rounded border text-left transition cursor-pointer ${store.previewExcludeReason === 'Planta Externa / Redes' ? 'border-[#0080FF] bg-[#0080FF]/15 text-white font-semibold' : 'border-slate-700 bg-slate-800/60 text-slate-400 hover:text-slate-200'}`}
          >
            Planta Externa
          </button>
          <button
            type="button"
            onclick={() => store.previewExcludeReason = 'Corte Masivo / Facturación'}
            class={`px-2 py-1.5 rounded border text-left transition cursor-pointer ${store.previewExcludeReason === 'Corte Masivo / Facturación' ? 'border-[#0080FF] bg-[#0080FF]/15 text-white font-semibold' : 'border-slate-700 bg-slate-800/60 text-slate-400 hover:text-slate-200'}`}
          >
            Corte Masivo
          </button>
        </div>

        <input
          type="text"
          bind:value={store.previewExcludeReason}
          placeholder="Escriba motivo personalizado..."
          class="w-full px-3 py-2 text-xs rounded-lg border border-slate-700 bg-[#060a14] text-white focus:outline-none focus:border-[#0080FF] mt-1"
        />
      </div>

      {#if store.previewExcludeProgress?.active}
        <LazyView
          chunkKey="transfer-progress"
          loader={loadThemedTransferProgress}
          label="progreso de transferencia"
          compact={true}
          isDarkMode={appSession.isDarkMode}
          sessionGeneration={appSession.sessionGeneration}
          componentProps={{
            progress: store.previewExcludeProgress,
            themeId: appSession.activeThemeId,
            accentColor: appSession.activeThemeMeta.accentColor,
            isDarkMode: appSession.isDarkMode,
            forceDarkSurface: true,
          }}
        />
      {/if}

      <div class="flex items-center justify-end gap-2 pt-2 border-t border-slate-800">
        <button
          type="button"
          onclick={() => { if (!store.isExcludingPreview) { store.isExcludePreviewModalOpen = false; store.previewOrdersToExclude = []; store.previewExcludeProgress = null; } }}
          disabled={store.isExcludingPreview}
          class="px-3.5 py-1.5 rounded-lg border border-slate-700 text-slate-300 hover:bg-slate-800 text-xs font-medium cursor-pointer"
        >
          Cancelar
        </button>
        <button
          type="button"
          onclick={store.handleConfirmExcludePreview}
          disabled={store.isExcludingPreview || !store.previewExcludeReason.trim()}
          class="px-4 py-1.5 rounded-lg bg-rose-600 hover:bg-rose-500 disabled:opacity-40 text-white text-xs font-bold transition flex items-center gap-1.5 cursor-pointer shadow-lg shadow-rose-900/30"
        >
          {#if store.isExcludingPreview}
            <div class="w-3.5 h-3.5 border-2 border-white/30 border-t-white rounded-full animate-spin"></div>
            <span>{appSession.canMoveOutOfEnse ? 'Trasladando...' : 'Enviando solicitud...'}</span>
          {:else}
            <span>{appSession.canMoveOutOfEnse ? 'Confirmar Traslado' : 'Enviar Solicitud'}</span>
          {/if}
        </button>
      </div>
  </ModalShell>
{/if}
