<script lang="ts">
  import LazyView from '../LazyView.svelte';
  import SearchableTechSelect from '../SearchableTechSelect.svelte';
  import ConflictReviewBanner from '../components/ConflictReviewBanner.svelte';
  import ModalShell from '../components/ModalShell.svelte';
  import OrdexaSelect from '../components/OrdexaSelect.svelte';
  import { formatIsoDate as formatDate } from '../dateFormat';
  import { appendQuickReasonChip, RESCHEDULE_REASON_CHIPS } from '../uiHelpers';
  import { appSession } from '../state/appSession.svelte';
  import { catalogsStore } from '../state/catalogsStore.svelte';
  import { ordersStore as store } from '../state/ordersStore.svelte';

  const loadThemedTransferProgress = () => import('../ThemedTransferProgress.svelte');

  $effect(() => {
    if (store.pendingAssignment?.techId && store.pendingAssignDate) {
      void catalogsStore.loadMctDailyAvailability(store.pendingAssignDate, 'assign');
      store.inlineAssignAllowException = false;
    }
  });

  $effect(() => {
    if (store.isBatchScheduleModalOpen && store.batchScheduledDate) {
      void catalogsStore.loadMctDailyAvailability(store.batchScheduledDate, 'batch');
      store.batchAllowException = false;
    }
  });
</script>

<!-- MODAL DE CONFIRMACIÓN DE ASIGNACIÓN DE TÉCNICO (SIN EMOJIS) -->
{#if store.pendingAssignment}
  <ModalShell
    zIndexClass="z-[9998]"
    ariaLabelledby="confirm-assign-title"
    backdropClass="fixed inset-0 z-[9998] flex items-center justify-center p-4 bg-black/80 backdrop-blur-sm"
    panelClass="w-full max-w-md max-h-[92vh] overflow-y-auto rounded-2xl border border-sky-500/30 bg-[#0d1424] shadow-2xl shadow-sky-950/40 p-4 sm:p-6 space-y-4 text-white"
  >
      <div class="flex items-start gap-4">
        <div class={`w-11 h-11 rounded-xl flex items-center justify-center flex-shrink-0 ${
          !store.pendingAssignment.techId ? 'bg-amber-500/10 border border-amber-500/30 text-amber-400' : 'bg-sky-500/10 border border-sky-500/30 text-sky-400'
        }`}>
          {#if !store.pendingAssignment.techId}
            <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"></path></svg>
          {:else}
            <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M16 7a4 4 0 11-8 0 4 4 0 018 0zM12 14a7 7 0 00-7 7h14a7 7 0 00-7-7z"></path></svg>
          {/if}
        </div>
        <div class="space-y-1">
          <h3 id="confirm-assign-title" class="text-base font-bold text-white tracking-tight">
            {!store.pendingAssignment.techId ? '¿Confirmar Desasignación de Técnico?' : '¿Confirmar Asignación de Técnico?'}
          </h3>
          <p class="text-xs text-slate-300 leading-relaxed">
            {!store.pendingAssignment.techId 
              ? 'Se retirará el técnico de esta orden y regresará a la pestaña de "Pendientes sin Asignar".'
              : 'Por seguridad, verifica los datos de la orden antes de guardar la asignación.'}
          </p>
        </div>
      </div>

      <div class="rounded-xl p-3.5 border border-slate-800 bg-[#060a14] space-y-2 text-xs">
        <div class="flex justify-between items-center gap-2 text-slate-400">
          <span class="shrink-0">Orden:</span>
          <span class="font-bold text-white font-mono truncate min-w-0 text-right">#{store.pendingAssignment.order.internal_number} ({store.pendingAssignment.order.customer_code})</span>
        </div>
        <div class="flex justify-between items-center gap-2 text-slate-400">
          <span class="shrink-0">Cliente:</span>
          <span class="font-medium text-slate-200 truncate min-w-0 max-w-[60%] sm:max-w-[200px] text-right" title={store.pendingAssignment.order.customer_name}>{store.pendingAssignment.order.customer_name}</span>
        </div>
        <div class="flex justify-between items-center gap-2 text-slate-400">
          <span class="shrink-0">Barrio / Colonia:</span>
          <span class="text-slate-300 truncate min-w-0 max-w-[60%] sm:max-w-[200px] text-right">{store.pendingAssignment.order.colonia || store.pendingAssignment.order.sector || 'SPS'}</span>
        </div>
        <div class="flex justify-between items-center gap-2 pt-2 border-t border-slate-800">
          <span class={`shrink-0 ${!store.pendingAssignment.techId ? 'text-amber-400' : 'text-sky-400'} font-semibold`}>
            {!store.pendingAssignment.techId ? 'Acción Programada:' : 'Técnico Destino:'}
          </span>
          <span class={`font-bold text-sm truncate min-w-0 max-w-[60%] sm:max-w-[220px] text-right ${!store.pendingAssignment.techId ? 'text-amber-300' : 'text-sky-300'}`} title={store.pendingAssignment.techName}>
            {store.pendingAssignment.techName}
          </span>
        </div>

        {#if store.pendingAssignment.techId}
          <div class="pt-2.5 border-t border-slate-800 space-y-1.5">
            <label class="block font-semibold text-slate-300 text-xs" for="inline-assign-date">
              Fecha de Programación <span class="text-rose-400">*</span>
            </label>
            <input 
              id="inline-assign-date"
              type="date"
              bind:value={store.pendingAssignDate}
              min={store.pendingAssignment.minDate}
              required
              class={`w-full bg-[#0d1424] border rounded-xl px-3 py-2 text-xs text-white font-mono font-bold focus:outline-none transition-colors ${
                store.pendingAssignDate && store.pendingAssignment.minDate && store.pendingAssignDate < store.pendingAssignment.minDate
                  ? 'border-rose-500 focus:border-rose-500 ring-1 ring-rose-500'
                  : 'border-slate-700 focus:border-[#0080FF] focus:ring-1 focus:ring-[#0080FF]'
              }`}
            />
            <div class="flex flex-wrap items-center justify-between gap-1 text-[11px] text-slate-400 pt-0.5">
              <span>Fecha detectada en sistema: <strong class="text-slate-200 font-mono">{formatDate(store.pendingAssignment.minDate)}</strong></span>
              {#if store.pendingAssignDate && store.pendingAssignment.minDate && store.pendingAssignDate < store.pendingAssignment.minDate}
                <span class="text-rose-400 font-bold">No se permiten fechas anteriores</span>
              {/if}
            </div>
          </div>
        {/if}
      </div>

      {#if store.pendingAssignment.techId && store.inlineDispatchPreview}
        <div class={`p-3 rounded-xl border text-xs space-y-2.5 ${
          store.inlineDispatchPreview.hasViolation
            ? 'bg-rose-950/30 border-rose-500/40'
            : store.inlineDispatchPreview.needsWarrantyChoice
              ? 'bg-amber-950/25 border-amber-500/40'
              : 'bg-slate-900/90 border-slate-700/80'
        }`}>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span class="font-bold text-slate-200">
              {store.inlineDispatchPreview.avail.contractor_name || 'Empresa Propia'} · {store.inlineDispatchPreview.avail.allow_mixed_categories ? 'Mixto' : 'Exclusivo por día'}
            </span>
            {#if store.inlineDispatchPreview.warrantyIsExempt}
              <span class="px-2 py-0.5 rounded font-mono text-[11px] font-bold bg-amber-500/20 text-amber-300 border border-amber-500/40">
                Exenta de cupo (Obligación Garantía Proveedor)
              </span>
            {:else if store.inlineDispatchPreview.primaryLimit}
              <span class={`px-2 py-0.5 rounded font-mono text-[11px] font-bold ${
                store.inlineDispatchPreview.hasViolation
                  ? 'bg-rose-500/20 text-rose-300 border border-rose-500/40'
                  : store.inlineDispatchPreview.primaryCountAfter >= store.inlineDispatchPreview.primaryLimit
                    ? 'bg-emerald-500/20 text-emerald-300 border border-emerald-500/40'
                    : 'bg-blue-500/20 text-[#0080FF] border border-blue-500/40'
              }`}>
                Cupo tras asignar: {store.inlineDispatchPreview.primaryCountAfter}/{store.inlineDispatchPreview.primaryLimit} {store.inlineDispatchPreview.primaryCatName || ''}
              </span>
            {:else}
              <span class="px-2 py-0.5 rounded bg-slate-800 text-slate-300 font-mono text-[11px]">
                {store.inlineDispatchPreview.avail.current_assigned_count + (store.inlineDispatchPreview.needsWarrantyChoice ? 0 : 1)} OTs ese día
              </span>
            {/if}
          </div>

          {#if (store.inlineDispatchPreview.avail.prior_open_orders_count ?? 0) > 0}
            <div class="p-2.5 rounded-xl bg-amber-500/10 border border-amber-500/40 space-y-1.5">
              <div class="flex flex-wrap items-center justify-between gap-1.5 sm:gap-2 text-[11px] font-bold text-amber-300">
                <span>
                  ⚠ Alerta preventiva: arrastra {store.inlineDispatchPreview.avail.prior_open_orders_count} OT(s) abierta(s) de días anteriores sin cierre
                </span>
                {#if store.inlineDispatchPreview.avail.oldest_prior_open_date}
                  <span class="font-mono text-[10px] text-amber-200/90">
                    Desde {formatDate(store.inlineDispatchPreview.avail.oldest_prior_open_date)}
                  </span>
                {/if}
              </div>
              {#if store.inlineDispatchPreview.avail.prior_open_sample && store.inlineDispatchPreview.avail.prior_open_sample.length > 0}
                <div class="flex flex-wrap gap-1">
                  {#each store.inlineDispatchPreview.avail.prior_open_sample as prev (prev.id)}
                    <span class="px-1.5 py-0.5 rounded bg-amber-950/50 border border-amber-500/30 text-[10px] font-mono text-amber-200">
                      #{prev.customer_code}{prev.sequential ? ` · Tkt ${prev.sequential}` : ''} · {prev.order_type} ({prev.scheduled_date ? formatDate(prev.scheduled_date) : 'Sin fecha'})
                    </span>
                  {/each}
                </div>
              {/if}
              <p class="text-[10px] text-amber-200/80">
                Informativo (no bloquea la asignación): verifica si las órdenes previas siguen pendientes de liquidación.
              </p>
            </div>
          {/if}

          {#if store.inlineDispatchPreview.hasIncomingWarranty}
            <div class="p-2.5 rounded-xl bg-amber-950/30 border border-amber-500/35 space-y-2">
              <div class="font-bold text-amber-300 text-[11px] flex items-center justify-between gap-2">
                <span>Validación de Garantía ({store.inlineDispatchPreview.warrantyCategoryNames.join(', ')}) *</span>
                {#if store.inlineDispatchPreview.needsWarrantyChoice}
                  <span class="text-[10px] text-amber-300 font-semibold">Selecciona origen</span>
                {/if}
              </div>
              <div class="grid grid-cols-1 gap-1.5">
                <button
                  type="button"
                  onclick={() => store.inlineWarrantyAttribution = 'provider'}
                  class={`p-2 rounded-lg border text-left transition cursor-pointer ${
                    store.inlineWarrantyAttribution === 'provider'
                      ? 'bg-amber-500/20 border-amber-400 ring-1 ring-amber-400/50 text-white'
                      : 'bg-[#060a14] border-slate-700 text-slate-300 hover:border-slate-500'
                  }`}
                >
                  <div class="font-bold text-amber-300 text-[11px]">Responsabilidad / Falla del Proveedor (Exenta)</div>
                  <div class="text-[10px] text-slate-400">Es obligación contractual repararla: NO consume cupo diario ni mixtea su turno.</div>
                </button>
                <button
                  type="button"
                  onclick={() => store.inlineWarrantyAttribution = 'external'}
                  class={`p-2 rounded-lg border text-left transition cursor-pointer ${
                    store.inlineWarrantyAttribution === 'external'
                      ? 'bg-sky-500/20 border-sky-400 ring-1 ring-sky-400/50 text-white'
                      : 'bg-[#060a14] border-slate-700 text-slate-300 hover:border-slate-500'
                  }`}
                >
                  <div class="font-bold text-sky-300 text-[11px]">Ajena al Proveedor (Computable)</div>
                  <div class="text-[10px] text-slate-400">No fue error de su cuadrilla: SÍ cuenta dentro de su bolsa/límite operativo diario.</div>
                </button>
              </div>
            </div>
          {/if}

          {#if store.inlineDispatchPreview.willAutoDefineRole}
            <div class="text-[11px] text-sky-300 bg-sky-500/10 border border-sky-500/30 rounded-lg px-2.5 py-1.5">
              Primera OT computable del día: fijará automáticamente el turno del {formatDate(store.pendingAssignDate)} en <strong>{store.inlineDispatchPreview.primaryCatName}</strong>{store.inlineDispatchPreview.primaryLimit ? ` (máx ${store.inlineDispatchPreview.primaryLimit})` : ''}.
            </div>
          {/if}

          {#if store.inlineDispatchPreview.hasViolation}
            <div class="space-y-1.5 text-[11px] text-rose-200">
              {#each store.inlineDispatchPreview.violations as v}
                <div class="flex items-start gap-1.5">
                  <span class="text-rose-400 font-bold">!</span>
                  <span>{v}</span>
                </div>
              {/each}
            </div>

            {#if store.inlineDispatchPreview.allowException}
              <div class="pt-2 border-t border-rose-500/30 space-y-2">
                <label class="flex items-center gap-2 font-bold text-amber-300 cursor-pointer select-none">
                  <input
                    type="checkbox"
                    bind:checked={store.inlineAssignAllowException}
                    class="rounded border-amber-500/60 text-amber-500 focus:ring-amber-400"
                  />
                  <span>Autorizar Excepción MCT (requiere motivo obligatorio)</span>
                </label>
                {#if store.inlineAssignAllowException}
                  <textarea
                    rows="2"
                    bind:value={store.inlineAssignExceptionReason}
                    placeholder="Motivo obligatorio de la excepción (ej: Autorizado por supervisor por emergencia / apoyo en ruta)..."
                    class="w-full bg-[#060a14] border border-amber-500/50 rounded-lg p-2 text-xs text-white placeholder-slate-500 focus:outline-none focus:border-amber-400"
                  ></textarea>
                {/if}
              </div>
            {:else}
              <div class="text-[11px] font-bold text-rose-400 pt-1">
                Bloqueo estricto: esta empresa no admite excepciones MCT.
              </div>
            {/if}
          {/if}
        </div>
      {/if}

      {#if !store.pendingAssignment.techId && store.pendingAssignment.previousTechId}
        <div class="p-3.5 rounded-xl bg-slate-900/90 border border-slate-700/80 space-y-3 text-xs">
          <div class="flex flex-wrap items-center justify-between gap-1.5">
            <span class="font-bold text-amber-300 flex items-center gap-1.5">
              <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12l2 2 4-4m5.618-4.016A11.955 11.955 0 0112 2.944a11.955 11.955 0 01-8.618 3.04A12.02 12.02 0 003 9c0 5.591 3.824 10.29 9 11.622 5.176-1.332 9-6.03 9-11.622 0-1.042-.133-2.052-.382-3.016z"/></svg>
              <span>Validación de Ruta MCT <span class="text-rose-400">*</span></span>
            </span>
            <span class="text-[10px] text-slate-400">Elige una opción para continuar</span>
          </div>

          <div class="grid grid-cols-1 gap-2">
            <button
              type="button"
              onclick={() => store.pendingUnassignWasInRoute = true}
              class={`p-2.5 rounded-xl border text-left transition cursor-pointer ${
                store.pendingUnassignWasInRoute === true
                  ? 'bg-amber-500/15 border-amber-400 ring-1 ring-amber-400/50 text-white'
                  : 'bg-[#060a14] border-slate-700/80 text-slate-300 hover:border-slate-500'
              }`}
            >
              <div class="font-bold text-amber-300 flex items-center justify-between">
                <span>SÍ la anduvo en ruta el técnico</span>
                {#if store.pendingUnassignWasInRoute === true}
                  <span class="text-[10px] px-1.5 py-0.5 rounded bg-amber-400/20 text-amber-200 font-bold">Seleccionado</span>
                {/if}
              </div>
              <p class="text-[11px] text-slate-400 mt-0.5 leading-snug">
                Conserva el registro en el Dashboard del día del técnico (ej: cliente no respondió, sin acceso). Podrás etiquetarla opcionalmente.
              </p>
            </button>

            <button
              type="button"
              onclick={() => { store.pendingUnassignWasInRoute = false; store.pendingUnassignMctStatusId = ''; }}
              class={`p-2.5 rounded-xl border text-left transition cursor-pointer ${
                store.pendingUnassignWasInRoute === false
                  ? 'bg-emerald-500/15 border-emerald-400 ring-1 ring-emerald-400/50 text-white'
                  : 'bg-[#060a14] border-slate-700/80 text-slate-300 hover:border-slate-500'
              }`}
            >
              <div class="font-bold text-emerald-300 flex items-center justify-between">
                <span>NO salió a ruta (Asignada de más / Corrección)</span>
                {#if store.pendingUnassignWasInRoute === false}
                  <span class="text-[10px] px-1.5 py-0.5 rounded bg-emerald-400/20 text-emerald-200 font-bold">Seleccionado</span>
                {/if}
              </div>
              <p class="text-[11px] text-slate-400 mt-0.5 leading-snug">
                Limpia la asignación de su historial diario para no manchar ni afectar la efectividad real del técnico.
              </p>
            </button>
          </div>

          {#if store.pendingUnassignWasInRoute === true}
            <div>
              <label class="block text-[11px] font-semibold text-amber-200 mb-1" for="pending-unassign-mct">
                Etiqueta MCT de seguimiento (Opcional)
              </label>
              <OrdexaSelect
                id="pending-unassign-mct"
                options={[
                  { value: '', label: '-- Sin etiqueta / Solo nota --' },
                  ...catalogsStore.statuses.map((st) => ({ value: st.id, label: st.name })),
                ]}
                bind:value={store.pendingUnassignMctStatusId}
                isDarkMode={true}
                triggerClass="rounded-xl px-3 py-2"
              />
            </div>
          {/if}

          {#if store.pendingUnassignWasInRoute !== null}
            <div>
              <label class="block text-[11px] font-semibold text-slate-300 mb-1" for="pending-unassign-notes">
                Observación / Detalle (Opcional)
              </label>
              <input
                id="pending-unassign-notes"
                type="text"
                bind:value={store.pendingUnassignNotes}
                placeholder={store.pendingUnassignWasInRoute ? 'Ej: Cliente no atendió timbre tras 2 visitas...' : 'Ej: Sobre-asignación corregida antes de salir a ruta...'}
                class="w-full bg-[#060a14] border border-slate-700 rounded-xl px-3 py-2 text-xs text-white placeholder-slate-500 focus:outline-none focus:border-[#0080FF]"
              />
            </div>
          {/if}
        </div>
      {:else if store.pendingAssignment.techId && store.pendingAssignment.previousTechId && store.pendingAssignment.techId !== store.pendingAssignment.previousTechId}
        <div class="p-3 rounded-xl bg-slate-900/80 border border-slate-700/80 space-y-2.5 text-xs">
          <div class="font-semibold text-slate-200">
            ¿{store.pendingAssignment.order.scheduled_technician_name || 'El técnico anterior'} alcanzó a llevarla en ruta antes del traspaso?
          </div>
          <div class="grid grid-cols-2 gap-2">
            <button
              type="button"
              onclick={() => { store.pendingSwapOldTechWasInRoute = false; store.pendingUnassignMctStatusId = ''; }}
              class={`px-2.5 py-2 rounded-lg border text-left text-[11px] font-semibold transition cursor-pointer ${
                !store.pendingSwapOldTechWasInRoute
                  ? 'bg-[#0080FF]/15 border-[#0080FF] text-white'
                  : 'bg-[#060a14] border-slate-700 text-slate-400 hover:text-white'
              }`}
            >
              No, traspaso antes de salir (Limpio)
            </button>
            <button
              type="button"
              onclick={() => store.pendingSwapOldTechWasInRoute = true}
              class={`px-2.5 py-2 rounded-lg border text-left text-[11px] font-semibold transition cursor-pointer ${
                store.pendingSwapOldTechWasInRoute
                  ? 'bg-amber-500/15 border-amber-400 text-amber-200'
                  : 'bg-[#060a14] border-slate-700 text-slate-400 hover:text-white'
              }`}
            >
              Sí la llevó en ruta primero
            </button>
          </div>
          {#if store.pendingSwapOldTechWasInRoute}
            <OrdexaSelect
              ariaLabel="Etiqueta MCT opcional"
              options={[
                { value: '', label: '-- Etiqueta MCT opcional --' },
                ...catalogsStore.statuses.map((st) => ({ value: st.id, label: st.name })),
              ]}
              bind:value={store.pendingUnassignMctStatusId}
              isDarkMode={true}
            />
          {/if}
        </div>
      {/if}

      <div class="flex flex-col-reverse sm:flex-row sm:items-center sm:justify-end gap-2 sm:gap-3 pt-2">
        <button
          type="button"
          onclick={store.cancelInlineAssignment}
          disabled={store.isConfirmingAssign}
          class="w-full sm:w-auto px-4 py-2.5 rounded-xl border border-slate-700 hover:bg-slate-800 text-slate-300 font-medium text-xs transition"
        >
          Cancelar
        </button>

        <button
          type="button"
          onclick={store.confirmInlineAssignment}
          disabled={store.isConfirmingAssign || (!store.pendingAssignment.techId && Boolean(store.pendingAssignment.previousTechId) && store.pendingUnassignWasInRoute === null) || (Boolean(store.pendingAssignment.techId) && (!store.pendingAssignDate || Boolean(store.inlineDispatchPreview?.needsWarrantyChoice) || (Boolean(store.pendingAssignment.minDate) && store.pendingAssignDate < store.pendingAssignment.minDate) || (Boolean(store.inlineDispatchPreview?.hasViolation) && (!store.inlineDispatchPreview?.allowException || !store.inlineAssignAllowException || !store.inlineAssignExceptionReason.trim()))))}
          class={`w-full sm:w-auto justify-center px-5 py-2.5 rounded-xl text-xs font-bold transition-all shadow-lg cursor-pointer active:scale-95 flex items-center gap-2 text-white disabled:opacity-40 disabled:cursor-not-allowed ${
            !store.pendingAssignment.techId
              ? 'bg-amber-600 hover:bg-amber-500 shadow-amber-950/50'
              : 'bg-[#0080FF] hover:bg-[#0070E0] shadow-sky-900/50'
          }`}
        >
          {#if store.isConfirmingAssign}
            <span>Procesando...</span>
          {:else if !store.pendingAssignment.techId}
            <span>Confirmar Desasignación</span>
          {:else}
            <span>Confirmar Asignación</span>
          {/if}
        </button>
      </div>
  </ModalShell>
{/if}

<!-- MODAL: REPROGRAMACIÓN RÁPIDA DE ORDEN (DIRECTO EN DASHBOARD) -->
{#if store.rescheduleOrder}
  <ModalShell
    zIndexClass="z-[1200]"
    ariaLabelledby="reschedule-modal-title"
    panelClass="bg-[#0f172a] border border-purple-500/50 rounded-2xl max-w-lg w-full max-h-[92vh] overflow-y-auto p-4 sm:p-6 shadow-2xl space-y-4 animate-in zoom-in-95 duration-150"
  >
      
      <!-- CABECERA -->
      <div class="flex items-start justify-between pb-3 border-b border-slate-700/80">
        <div class="flex items-center gap-3">
          <div class="w-10 h-10 rounded-xl bg-purple-500/20 border border-purple-500/40 text-purple-400 flex items-center justify-center flex-shrink-0">
            <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M8 7V3m8 4V3m-9 8h10M5 21h14a2 2 0 002-2V7a2 2 0 00-2-2H5a2 2 0 00-2 2v12a2 2 0 002 2z" />
            </svg>
          </div>
          <div class="min-w-0">
            <h3 id="reschedule-modal-title" class="text-base font-bold text-white tracking-tight flex flex-wrap items-center gap-2">
              <span>Reprogramar Fecha de Orden</span>
              <span class="text-xs px-2 py-0.5 rounded-full bg-purple-500/20 text-purple-300 font-mono font-bold">
                Cita con Cliente
              </span>
            </h3>
            <p class="text-xs text-slate-400 mt-0.5">
              Al reprogramar la orden para una fecha acordada, el SLA se calculará respecto a la nueva fecha pactada.
            </p>
          </div>
        </div>
        <button 
          type="button" 
          onclick={store.closeRescheduleModal}
          class="text-slate-400 hover:text-white p-1 rounded-md hover:bg-slate-800 transition"
          aria-label="Cerrar modal de reprogramación"
          title="Cerrar"
        >
          <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"/></svg>
        </button>
      </div>

      <!-- DETALLE DE LA ORDEN -->
      <div class="p-3.5 rounded-xl bg-slate-900/80 border border-slate-800 text-xs space-y-2">
        <div class="flex justify-between items-center gap-2">
          <span class="text-slate-400 font-medium shrink-0">Ticket / Cód. Cliente:</span>
          <span class="font-bold text-white font-mono truncate min-w-0 text-right">#{store.rescheduleOrder.internal_number} ({store.rescheduleOrder.customer_code})</span>
        </div>
        <div class="flex justify-between items-center gap-2">
          <span class="text-slate-400 font-medium shrink-0">Abonado / Cliente:</span>
          <span class="font-semibold text-slate-200 truncate min-w-0 max-w-[60%] sm:max-w-[260px] text-right">{store.rescheduleOrder.customer_name}</span>
        </div>
        <div class="flex justify-between items-center gap-2">
          <span class="text-slate-400 font-medium shrink-0">Ubicación:</span>
          <span class="text-slate-300 truncate min-w-0 max-w-[65%] sm:max-w-none text-right">{store.rescheduleOrder.base_name || 'SPS'} • {store.rescheduleOrder.colonia || store.rescheduleOrder.sector || 'SPS'}</span>
        </div>
        <div class="flex justify-between items-center gap-2 pt-1 border-t border-slate-800">
          <span class="text-slate-400 font-medium shrink-0">Fecha Programada Actual:</span>
          <span class="font-mono text-amber-400 font-semibold text-right">{store.rescheduleOrder.scheduled_date ? formatDate(store.rescheduleOrder.scheduled_date) : 'Sin fecha asignada'}</span>
        </div>
      </div>

      <!-- FORMULARIO DE REPROGRAMACIÓN -->
      <div class="space-y-3.5 text-xs">
        <div>
          <label class="block font-semibold text-purple-300 mb-1" for="reschedule-date">
            Nueva Fecha Solicitada por el Cliente <span class="text-rose-400">*</span>:
          </label>
          <input 
            id="reschedule-date"
            type="date"
            bind:value={store.rescheduleDate}
            min={store.getOrderDetectedDate(store.rescheduleOrder)}
            class={`w-full bg-slate-900 border rounded-xl px-3 py-2 text-xs text-white font-mono font-bold focus:outline-none transition-colors ${
              store.rescheduleDate && store.getOrderDetectedDate(store.rescheduleOrder) && store.rescheduleDate < store.getOrderDetectedDate(store.rescheduleOrder)
                ? 'border-rose-500 ring-1 ring-rose-500'
                : 'border-purple-500/50 focus:border-purple-400 focus:ring-1 focus:ring-purple-400'
            }`}
          />
          <div class="flex flex-wrap items-center justify-between gap-1 text-[10px] text-slate-400 mt-1">
            <span>Fecha detectada en sistema: <strong class="text-slate-300 font-mono">{formatDate(store.getOrderDetectedDate(store.rescheduleOrder))}</strong></span>
            {#if store.rescheduleDate && store.getOrderDetectedDate(store.rescheduleOrder) && store.rescheduleDate < store.getOrderDetectedDate(store.rescheduleOrder)}
              <span class="text-rose-400 font-semibold">No se permiten fechas anteriores</span>
            {/if}
          </div>
        </div>

        <div>
          <label class="block font-semibold text-slate-300 mb-1" for="reschedule-tech">
            Técnico Asignado (Opcional):
          </label>
          <SearchableTechSelect
            id="reschedule-tech"
            items={catalogsStore.technicians}
            bind:value={store.rescheduleTechId}
            emptyLabel="-- Sin Técnico Asignado --"
            allowClear={true}
            variant="modal"
            isDarkMode={appSession.isDarkMode}
          />
        </div>

        <div>
          <label class="block font-semibold text-amber-300 mb-1" for="reschedule-notes">
            Motivo de Reprogramación (Obligatorio) <span class="text-rose-400">*</span>:
          </label>
          <div class="flex flex-wrap gap-1 mb-1.5">
            {#each RESCHEDULE_REASON_CHIPS as chip}
              <button
                type="button"
                onclick={() => { store.rescheduleNotes = appendQuickReasonChip(store.rescheduleNotes, chip); }}
                class="px-2 py-0.5 rounded-md border bg-slate-900 border-slate-700 text-slate-300 hover:border-purple-400 hover:text-purple-200 text-[10px] font-medium transition cursor-pointer"
              >
                + {chip}
              </button>
            {/each}
          </div>
          <textarea 
            id="reschedule-notes"
            rows="3"
            bind:value={store.rescheduleNotes}
            placeholder="Ej: Cliente solicita visita para fecha posterior por no encontrarse en la vivienda / motivos personales..."
            class="w-full bg-slate-900 border border-slate-700 rounded-xl p-2.5 text-xs text-white placeholder-slate-500 focus:outline-none focus:border-purple-400 focus:ring-1 focus:ring-purple-400"
          ></textarea>
        </div>

        {#if store.rescheduleOrder.scheduled_technician_id && store.rescheduleOrder.scheduled_date}
          <div class="p-3 rounded-xl bg-slate-900/90 border border-slate-700/80 space-y-2.5">
            <div class="font-semibold text-amber-300 flex items-center justify-between gap-2">
              <span>¿{store.rescheduleOrder.scheduled_technician_name || 'El técnico'} salió con esta OT el {formatDate(store.rescheduleOrder.scheduled_date)}?</span>
            </div>
            <div class="grid grid-cols-1 sm:grid-cols-2 gap-2">
              <button
                type="button"
                onclick={() => { store.rescheduleWasInRoute = false; store.rescheduleRouteMctStatusId = ''; }}
                class={`p-2 rounded-lg border text-left transition cursor-pointer ${
                  !store.rescheduleWasInRoute
                    ? 'bg-emerald-500/15 border-emerald-400 text-white'
                    : 'bg-[#060a14] border-slate-700 text-slate-400 hover:text-white'
                }`}
              >
                <div class="font-bold text-[11px] text-emerald-300">No salió a ruta</div>
                <div class="text-[10px] text-slate-400">Reprogramación administrativa previa.</div>
              </button>
              <button
                type="button"
                onclick={() => store.rescheduleWasInRoute = true}
                class={`p-2 rounded-lg border text-left transition cursor-pointer ${
                  store.rescheduleWasInRoute
                    ? 'bg-purple-500/20 border-purple-400 text-white'
                    : 'bg-[#060a14] border-slate-700 text-slate-400 hover:text-white'
                }`}
              >
                <div class="font-bold text-[11px] text-purple-300">Sí la anduvo en ruta</div>
                <div class="text-[10px] text-slate-400">Queda registrada como Reprogramada en ruta ese día.</div>
              </button>
            </div>
            {#if store.rescheduleWasInRoute}
              <div>
                <label class="block text-[11px] font-semibold text-purple-300 mb-1" for="reschedule-route-mct">
                  Etiqueta MCT de seguimiento (Opcional)
                </label>
                <OrdexaSelect
                  id="reschedule-route-mct"
                  options={[
                    { value: '', label: '-- Sin etiqueta / Solo nota --' },
                    ...catalogsStore.statuses.map((st) => ({ value: st.id, label: st.name })),
                  ]}
                  bind:value={store.rescheduleRouteMctStatusId}
                  isDarkMode={true}
                  triggerClass="rounded-xl px-3 py-2"
                />
              </div>
            {/if}
          </div>
        {/if}
      </div>

      <ConflictReviewBanner scope="reschedule" forceDark={true} />

      <!-- BOTONES DE ACCIÓN -->
      <div class="flex flex-col-reverse sm:flex-row sm:items-center sm:justify-end gap-2 sm:gap-3 pt-3 border-t border-slate-800">
        <button 
          type="button" 
          onclick={store.closeRescheduleModal}
          disabled={store.isSavingReschedule}
          class="w-full sm:w-auto px-4 py-2.5 rounded-xl border border-slate-700 hover:bg-slate-800 text-slate-300 font-medium text-xs transition cursor-pointer"
        >
          Cancelar
        </button>

        <button 
          type="button" 
          onclick={store.handleConfirmReschedule}
          disabled={store.isSavingReschedule || !store.rescheduleDate || !store.rescheduleNotes.trim() || appSession.isScopeConflictBlocked('reschedule')}
          class="w-full sm:w-auto justify-center px-5 py-2.5 rounded-xl text-xs font-bold transition-all bg-purple-600 hover:bg-purple-500 text-white shadow-lg shadow-purple-900/50 disabled:opacity-40 disabled:cursor-not-allowed cursor-pointer active:scale-95 flex items-center gap-2"
        >
          {#if store.isSavingReschedule}
            <span class="w-3.5 h-3.5 border-2 border-white border-t-transparent rounded-full animate-spin"></span>
            <span>Guardando...</span>
          {:else}
            <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 13l4 4L19 7"/></svg>
            <span>Confirmar Reprogramación</span>
          {/if}
        </button>
      </div>
  </ModalShell>
{/if}

<!-- MODAL: PROGRAMACIÓN MASIVA DE LOTE (SIN EMOJIS) -->
{#if store.isBatchScheduleModalOpen}
  <ModalShell
    zIndexClass="z-[1200]"
    panelClass="bg-[#0f172a] border border-slate-700/80 rounded-2xl max-w-lg w-full max-h-[92vh] overflow-y-auto p-4 sm:p-6 shadow-2xl space-y-5 animate-in zoom-in-95 duration-150"
  >
      <div class="flex items-center gap-3">
        <div class="w-10 h-10 rounded-xl bg-[#0080FF]/15 text-[#0080FF] flex items-center justify-center border border-blue-500/30 flex-shrink-0">
          <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M8 7V3m8 4V3m-9 8h10M5 21h14a2 2 0 002-2V7a2 2 0 00-2-2H5a2 2 0 00-2 2v12a2 2 0 002 2z"></path></svg>
        </div>
        <div>
          <h3 class="text-base font-bold text-white">Programación Masiva de Órdenes</h3>
          <p class="text-xs text-slate-400">Asignar técnico y fecha para <strong class="text-[#0080FF]">{store.selectedOrderIds.size}</strong> {store.selectedOrderIds.size === 1 ? 'orden seleccionada' : 'órdenes seleccionadas'}</p>
        </div>
      </div>

      <div class="space-y-4 text-xs">
        <div>
          <label class="block font-semibold text-slate-300 mb-1.5" for="batch-tech-select">
            Técnico Asignado <span class="text-rose-400">*</span>
          </label>
          <SearchableTechSelect
            id="batch-tech-select"
            items={catalogsStore.technicians}
            bind:value={store.batchTechnicianId}
            emptyLabel="-- Selecciona un Técnico del Catálogo --"
            allowClear={false}
            variant="modal"
            isDarkMode={appSession.isDarkMode}
          />
        </div>

        <div>
          <label class="block font-semibold text-slate-300 mb-1.5" for="batch-date-input">
            Fecha Programada de Visita <span class="text-rose-400">*</span>
          </label>
          <input
            id="batch-date-input"
            type="date"
            bind:value={store.batchScheduledDate}
            min={store.batchMinDate}
            required
            class={`w-full bg-slate-900 border rounded-xl px-3 py-2.5 text-xs text-white font-mono font-bold focus:outline-none transition-colors ${
              store.batchScheduledDate && store.batchMinDate && store.batchScheduledDate < store.batchMinDate
                ? 'border-rose-500 focus:border-rose-500 ring-1 ring-rose-500'
                : 'border-slate-700 focus:border-[#0080FF] focus:ring-1 focus:ring-[#0080FF]'
            }`}
          />
          <div class="flex flex-wrap items-center justify-between gap-1 text-[11px] text-slate-400 mt-1">
            <span>Fecha mínima permitida: <strong class="text-slate-200 font-mono">{formatDate(store.batchMinDate)}</strong></span>
            {#if store.batchScheduledDate && store.batchMinDate && store.batchScheduledDate < store.batchMinDate}
              <span class="text-rose-400 font-bold">No se permiten fechas anteriores</span>
            {/if}
          </div>
        </div>

        {#if store.batchDispatchPreview}
          <div class={`p-3 rounded-xl border space-y-2.5 ${
            store.batchDispatchPreview.hasViolation
              ? 'bg-rose-950/30 border-rose-500/40'
              : store.batchDispatchPreview.needsWarrantyChoice
                ? 'bg-amber-950/25 border-amber-500/40'
                : 'bg-slate-900/90 border-slate-700/80'
          }`}>
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="font-bold text-slate-200">
                {store.batchDispatchPreview.avail.contractor_name || 'Empresa Propia'} · {store.batchDispatchPreview.avail.allow_mixed_categories ? 'Mixto' : 'Exclusivo por día'}
              </span>
              {#if store.batchDispatchPreview.warrantyIsExempt && store.batchDispatchPreview.primaryLimit && store.batchDispatchPreview.primaryCatName}
                <span class="px-2 py-0.5 rounded font-mono text-[11px] font-bold bg-amber-500/20 text-amber-300 border border-amber-500/40">
                  Cupo: {store.batchDispatchPreview.primaryCountAfter}/{store.batchDispatchPreview.primaryLimit} {store.batchDispatchPreview.primaryCatName} (+{store.batchDispatchPreview.warrantyCount}G exenta)
                </span>
              {:else if store.batchDispatchPreview.warrantyIsExempt}
                <span class="px-2 py-0.5 rounded font-mono text-[11px] font-bold bg-amber-500/20 text-amber-300 border border-amber-500/40">
                  +{store.batchDispatchPreview.warrantyCount} Garantía(s) exenta(s)
                </span>
              {:else if store.batchDispatchPreview.primaryLimit}
                <span class={`px-2 py-0.5 rounded font-mono text-[11px] font-bold ${
                  store.batchDispatchPreview.hasViolation
                    ? 'bg-rose-500/20 text-rose-300 border border-rose-500/40'
                    : store.batchDispatchPreview.primaryCountAfter >= store.batchDispatchPreview.primaryLimit
                      ? 'bg-emerald-500/20 text-emerald-300 border border-emerald-500/40'
                      : 'bg-blue-500/20 text-[#0080FF] border border-blue-500/40'
                }`}>
                  Cupo tras asignar: {store.batchDispatchPreview.primaryCountAfter}/{store.batchDispatchPreview.primaryLimit} {store.batchDispatchPreview.primaryCatName || ''}
                </span>
              {/if}
            </div>

            {#if (store.batchDispatchPreview.avail.prior_open_orders_count ?? 0) > 0}
              <div class="p-2.5 rounded-xl bg-amber-500/10 border border-amber-500/40 space-y-1.5">
                <div class="flex flex-wrap items-center justify-between gap-1.5 sm:gap-2 text-[11px] font-bold text-amber-300">
                  <span>
                    ⚠ Alerta preventiva: este técnico arrastra {store.batchDispatchPreview.avail.prior_open_orders_count} OT(s) abierta(s) de días anteriores
                  </span>
                  {#if store.batchDispatchPreview.avail.oldest_prior_open_date}
                    <span class="font-mono text-[10px] text-amber-200/90">
                      Desde {formatDate(store.batchDispatchPreview.avail.oldest_prior_open_date)}
                    </span>
                  {/if}
                </div>
                {#if store.batchDispatchPreview.avail.prior_open_sample && store.batchDispatchPreview.avail.prior_open_sample.length > 0}
                  <div class="flex flex-wrap gap-1">
                    {#each store.batchDispatchPreview.avail.prior_open_sample as prev (prev.id)}
                      <span class="px-1.5 py-0.5 rounded bg-amber-950/50 border border-amber-500/30 text-[10px] font-mono text-amber-200">
                        #{prev.customer_code}{prev.sequential ? ` · Tkt ${prev.sequential}` : ''} · {prev.order_type} ({prev.scheduled_date ? formatDate(prev.scheduled_date) : 'Sin fecha'})
                      </span>
                    {/each}
                  </div>
                {/if}
                <p class="text-[10px] text-amber-200/80">
                  Informativo (no bloquea la programación masiva): confirma que el técnico pueda absorber la carga adicional.
                </p>
              </div>
            {/if}

            {#if store.batchDispatchPreview.hasIncomingWarranty}
              <div class="p-2.5 rounded-xl bg-amber-950/30 border border-amber-500/35 space-y-2">
                <div class="font-bold text-amber-300 text-[11px] flex items-center justify-between gap-2">
                  <span>El lote incluye {store.batchDispatchPreview.warrantyCount} OT de Garantía ({store.batchDispatchPreview.warrantyCategoryNames.join(', ')}) *</span>
                </div>
                <div class="grid grid-cols-1 gap-1.5">
                  <button
                    type="button"
                    onclick={() => store.batchWarrantyAttribution = 'provider'}
                    class={`p-2 rounded-lg border text-left transition cursor-pointer ${
                      store.batchWarrantyAttribution === 'provider'
                        ? 'bg-amber-500/20 border-amber-400 ring-1 ring-amber-400/50 text-white'
                        : 'bg-[#060a14] border-slate-700 text-slate-300 hover:border-slate-500'
                    }`}
                  >
                    <div class="font-bold text-amber-300 text-[11px]">Responsabilidad / Falla del Proveedor (Exenta)</div>
                    <div class="text-[10px] text-slate-400">Obligación contractual: NO consume cupo ni mixtea con su bolsa del día.</div>
                  </button>
                  <button
                    type="button"
                    onclick={() => store.batchWarrantyAttribution = 'external'}
                    class={`p-2 rounded-lg border text-left transition cursor-pointer ${
                      store.batchWarrantyAttribution === 'external'
                        ? 'bg-sky-500/20 border-sky-400 ring-1 ring-sky-400/50 text-white'
                        : 'bg-[#060a14] border-slate-700 text-slate-300 hover:border-slate-500'
                    }`}
                  >
                    <div class="font-bold text-sky-300 text-[11px]">Ajena al Proveedor (Computable)</div>
                    <div class="text-[10px] text-slate-400">SÍ suma dentro de su límite y respeta la bolsa asignada del día.</div>
                  </button>
                </div>
              </div>
            {/if}

            {#if store.batchDispatchPreview.willAutoDefineRole}
              <div class="text-[11px] text-sky-300 bg-sky-500/10 border border-sky-500/30 rounded-lg px-2.5 py-1.5">
                Fijará el turno del {formatDate(store.batchScheduledDate)} en <strong>{store.batchDispatchPreview.primaryCatName}</strong>{store.batchDispatchPreview.primaryLimit ? ` (máx ${store.batchDispatchPreview.primaryLimit})` : ''}.
              </div>
            {/if}

            {#if store.batchDispatchPreview.hasViolation}
              <div class="space-y-1 text-[11px] text-rose-200">
                {#each store.batchDispatchPreview.violations as v}
                  <div class="flex items-start gap-1.5">
                    <span class="text-rose-400 font-bold">!</span>
                    <span>{v}</span>
                  </div>
                {/each}
              </div>

              {#if store.batchDispatchPreview.allowException}
                <div class="pt-2 border-t border-rose-500/30 space-y-2">
                  <label class="flex items-center gap-2 font-bold text-amber-300 cursor-pointer select-none">
                    <input
                      type="checkbox"
                      bind:checked={store.batchAllowException}
                      class="rounded border-amber-500/60 text-amber-500 focus:ring-amber-400"
                    />
                    <span>Autorizar Excepción MCT para este lote</span>
                  </label>
                  {#if store.batchAllowException}
                    <textarea
                      rows="2"
                      bind:value={store.batchExceptionReason}
                      placeholder="Motivo obligatorio de la excepción (ej: Emergencia operativa autorizada por supervisión)..."
                      class="w-full bg-[#060a14] border border-amber-500/50 rounded-lg p-2 text-xs text-white placeholder-slate-500 focus:outline-none focus:border-amber-400"
                    ></textarea>
                  {/if}
                </div>
              {:else}
                <div class="text-[11px] font-bold text-rose-400 pt-1">
                  Bloqueo estricto: esta empresa no admite excepciones MCT.
                </div>
              {/if}
            {/if}
          </div>
        {/if}

        <div class="grid grid-cols-1 md:grid-cols-3 gap-3">
          <div class="md:col-span-2">
            <label class="block font-semibold text-slate-300 mb-1.5" for="batch-notes-input">
              Nota de Programación / Observación (Opcional)
            </label>
            <textarea
              id="batch-notes-input"
              bind:value={store.batchNotes}
              placeholder="Ej: Programación masiva cuadrilla sector Este..."
              rows="2"
              class="w-full bg-slate-900 border border-slate-700 rounded-xl p-3 text-xs text-white focus:outline-none focus:border-[#0080FF] focus:ring-1 focus:ring-[#0080FF] placeholder:text-slate-500"
            ></textarea>
          </div>
          <div>
            <label class="block font-semibold text-slate-300 mb-1.5" for="batch-priority-select">
              Prioridad Lote (Opcional)
            </label>
            <OrdexaSelect
              id="batch-priority-select"
              options={[
                { value: '', label: '-- Mantener actual --' },
                ...catalogsStore.priorityConfigs.map((p) => ({
                  value: String(p.level),
                  label: `${p.level}. ${p.name}`,
                })),
              ]}
              bind:value={store.batchPriorityLevel}
              isDarkMode={true}
              triggerClass="rounded-xl px-3 py-2.5 bg-slate-900"
            />
          </div>
        </div>
      </div>

      <ConflictReviewBanner scope="batch_schedule" forceDark={true} />

      <div class="flex flex-col-reverse sm:flex-row sm:items-center sm:justify-end gap-2 sm:gap-3 pt-2">
        <button
          type="button"
          onclick={store.closeBatchScheduleModal}
          disabled={store.isBatchScheduling}
          class="w-full sm:w-auto px-4 py-2.5 rounded-xl border border-slate-700 hover:bg-slate-800 text-slate-300 font-medium text-xs transition"
        >
          Cancelar
        </button>
        <button
          type="button"
          onclick={store.handleBatchSchedule}
          disabled={store.isBatchScheduling || !store.batchTechnicianId || !store.batchScheduledDate || Boolean(store.batchDispatchPreview?.needsWarrantyChoice) || (Boolean(store.batchMinDate) && store.batchScheduledDate < store.batchMinDate) || (Boolean(store.batchDispatchPreview?.hasViolation) && (!store.batchDispatchPreview?.allowException || !store.batchAllowException || !store.batchExceptionReason.trim())) || appSession.isScopeConflictBlocked('batch_schedule')}
          class="w-full sm:w-auto justify-center px-5 py-2.5 rounded-xl bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-40 disabled:cursor-not-allowed text-white font-bold text-xs transition-all shadow-lg shadow-blue-500/25 flex items-center gap-2 cursor-pointer active:scale-95"
        >
          {#if store.isBatchScheduling}
            <div class="w-3.5 h-3.5 border-2 border-white/30 border-t-white rounded-full animate-spin"></div>
            <span>Programando...</span>
          {:else}
            <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 13l4 4L19 7"></path></svg>
            <span>Confirmar Programación ({store.selectedOrderIds.size})</span>
          {/if}
        </button>
      </div>
  </ModalShell>
{/if}

<!-- MODAL: DESASIGNACIÓN MASIVA DE LOTE (SIN EMOJIS) -->
{#if store.isBatchUnassignModalOpen}
  <ModalShell
    zIndexClass="z-[1200]"
    panelClass="bg-[#0f172a] border border-amber-500/40 rounded-2xl max-w-lg w-full max-h-[92vh] overflow-y-auto p-4 sm:p-6 shadow-2xl space-y-5 animate-in zoom-in-95 duration-150"
  >
      <div class="flex items-center gap-3">
        <div class="w-10 h-10 rounded-xl bg-amber-500/15 text-amber-400 flex items-center justify-center border border-amber-500/30 flex-shrink-0">
          <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 9v2m0 4h.01m-6.938 4h13.856c1.54 0 2.502-1.667 1.732-3L13.732 4c-.77-1.333-2.694-1.333-3.464 0L3.34 16c-.77 1.333.192 3 1.732 3z"></path></svg>
        </div>
        <div>
          <h3 class="text-base font-bold text-white">Desasignación Masiva de Órdenes</h3>
          <p class="text-xs text-slate-400">Retirar asignación de <strong class="text-amber-400">{store.selectedOrderIds.size}</strong> {store.selectedOrderIds.size === 1 ? 'orden' : 'órdenes'}</p>
        </div>
      </div>

      <div class="p-3.5 rounded-xl bg-amber-500/10 border border-amber-500/20 text-xs text-amber-200/90 leading-relaxed space-y-1.5">
        <p>
          Las <strong>{store.selectedOrderIds.size}</strong> órdenes seleccionadas perderán el técnico y la fecha programada actualmente asignados y regresarán a <strong>Pendientes sin Asignar</strong>.
        </p>
      </div>

      <div class="p-3.5 rounded-xl bg-slate-900/90 border border-slate-700/80 space-y-3 text-xs">
        <div class="flex flex-wrap items-center justify-between gap-1.5 sm:gap-2">
          <span class="font-bold text-amber-300">
            Validación de Ruta MCT <span class="text-rose-400">*</span>
          </span>
          <span class="text-[10px] text-slate-400">Obligatorio para auditar efectividad</span>
        </div>

        <div class="grid grid-cols-1 gap-2">
          <button
            type="button"
            onclick={() => store.batchUnassignWasInRoute = true}
            class={`p-2.5 rounded-xl border text-left transition cursor-pointer ${
              store.batchUnassignWasInRoute === true
                ? 'bg-amber-500/15 border-amber-400 ring-1 ring-amber-400/50 text-white'
                : 'bg-[#060a14] border-slate-700/80 text-slate-300 hover:border-slate-500'
            }`}
          >
            <div class="font-bold text-amber-300 flex items-center justify-between">
              <span>SÍ las anduvieron en ruta</span>
              {#if store.batchUnassignWasInRoute === true}
                <span class="text-[10px] px-1.5 py-0.5 rounded bg-amber-400/20 text-amber-200 font-bold">Seleccionado</span>
              {/if}
            </div>
            <p class="text-[11px] text-slate-400 mt-0.5">
              Mantiene el registro en el Dashboard diario de los técnicos (ej: cliente ausente / sin acceso).
            </p>
          </button>

          <button
            type="button"
            onclick={() => { store.batchUnassignWasInRoute = false; store.batchUnassignMctStatusId = ''; }}
            class={`p-2.5 rounded-xl border text-left transition cursor-pointer ${
              store.batchUnassignWasInRoute === false
                ? 'bg-emerald-500/15 border-emerald-400 ring-1 ring-emerald-400/50 text-white'
                : 'bg-[#060a14] border-slate-700/80 text-slate-300 hover:border-slate-500'
            }`}
          >
            <div class="font-bold text-emerald-300 flex items-center justify-between">
              <span>NO salieron a ruta (Asignadas de más / Corrección)</span>
              {#if store.batchUnassignWasInRoute === false}
                <span class="text-[10px] px-1.5 py-0.5 rounded bg-emerald-400/20 text-emerald-200 font-bold">Seleccionado</span>
              {/if}
            </div>
            <p class="text-[11px] text-slate-400 mt-0.5">
              Elimina el registro de ruta de sus expedientes para no manchar sus estadísticas diarias.
            </p>
          </button>
        </div>

        {#if store.batchUnassignWasInRoute === true}
          <div>
            <label class="block text-[11px] font-semibold text-amber-200 mb-1" for="batch-unassign-mct">
              Etiqueta MCT de seguimiento (Opcional)
            </label>
            <OrdexaSelect
              id="batch-unassign-mct"
              options={[
                { value: '', label: '-- Sin etiqueta / Solo nota --' },
                ...catalogsStore.statuses.map((st) => ({ value: st.id, label: st.name })),
              ]}
              bind:value={store.batchUnassignMctStatusId}
              isDarkMode={true}
              triggerClass="rounded-xl px-3 py-2"
            />
          </div>
        {/if}

        {#if store.batchUnassignWasInRoute !== null}
          <div>
            <label class="block text-[11px] font-semibold text-slate-300 mb-1" for="batch-unassign-notes">
              Observación / Motivo (Opcional)
            </label>
            <input
              id="batch-unassign-notes"
              type="text"
              bind:value={store.batchUnassignNotes}
              placeholder={store.batchUnassignWasInRoute ? 'Ej: Visitas fallidas en sector norte...' : 'Ej: Rebalanceo previo antes de iniciar ruta...'}
              class="w-full bg-[#060a14] border border-slate-700 rounded-xl px-3 py-2 text-xs text-white placeholder-slate-500 focus:outline-none focus:border-[#0080FF]"
            />
          </div>
        {/if}
      </div>

      <ConflictReviewBanner scope="batch_unassign" forceDark={true} />

      <div class="flex flex-col-reverse sm:flex-row sm:items-center sm:justify-end gap-2 sm:gap-3 pt-2">
        <button
          type="button"
          onclick={store.closeBatchUnassignModal}
          disabled={store.isBatchUnassigning}
          class="w-full sm:w-auto px-4 py-2.5 rounded-xl border border-slate-700 hover:bg-slate-800 text-slate-300 font-medium text-xs transition cursor-pointer"
        >
          Cancelar
        </button>
        <button
          type="button"
          onclick={store.handleBatchUnassign}
          disabled={store.isBatchUnassigning || store.batchUnassignWasInRoute === null || appSession.isScopeConflictBlocked('batch_unassign')}
          class="w-full sm:w-auto justify-center px-5 py-2.5 rounded-xl bg-amber-600 hover:bg-amber-500 disabled:opacity-50 disabled:cursor-not-allowed text-white font-bold text-xs transition-all shadow-lg shadow-amber-950/50 flex items-center gap-2 cursor-pointer active:scale-95"
        >
          {#if store.isBatchUnassigning}
            <div class="w-3.5 h-3.5 border-2 border-white/30 border-t-white rounded-full animate-spin"></div>
            <span>Desasignando...</span>
          {:else}
            <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"></path></svg>
            <span>Confirmar Desasignación ({store.selectedOrderIds.size})</span>
          {/if}
        </button>
      </div>
  </ModalShell>
{/if}

{#if store.isExcludeModalOpen}
  <ModalShell
    zIndexClass="z-[1200]"
    panelClass="bg-[#0f172a] border border-slate-700/80 rounded-2xl max-w-lg w-full max-h-[92vh] overflow-y-auto p-4 sm:p-6 shadow-2xl space-y-5 animate-in zoom-in-95 duration-150"
  >
      <div class="flex items-center gap-3">
        <div class={`w-10 h-10 rounded-xl flex items-center justify-center border flex-shrink-0 ${
          appSession.canMoveOutOfEnse
            ? 'bg-slate-800 text-slate-300 border-slate-700'
            : 'bg-amber-500/15 text-amber-400 border-amber-500/35'
        }`}>
          <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M13 7l5 5m0 0l-5 5m5-5H6"></path></svg>
        </div>
        <div>
          <h3 class="text-base font-bold text-white">
            {appSession.canMoveOutOfEnse ? 'Trasladar a Fuera de Área' : 'Solicitar Traslado a Fuera de Área'}
          </h3>
          <p class="text-xs text-slate-400">
            {#if appSession.canMoveOutOfEnse}
              Aislamiento operativo de <strong class="text-white">{store.excludeOrderIds.length}</strong> {store.excludeOrderIds.length === 1 ? 'orden' : 'órdenes'}
            {:else}
              Solicitud para aprobación de Supervisión (<strong class="text-amber-300">{store.excludeOrderIds.length}</strong> {store.excludeOrderIds.length === 1 ? 'orden' : 'órdenes'})
            {/if}
          </p>
        </div>
      </div>

      <div class="p-4 rounded-xl bg-slate-900/80 border border-slate-700/80 text-xs text-slate-200 leading-relaxed space-y-2">
        {#if appSession.canMoveOutOfEnse}
          <p>
            Las órdenes trasladadas <strong>no computarán en ninguna métrica operativa ni del Dashboard</strong> (Pendientes, Programadas, Ejecutadas, Anuladas ni Total Activo).
          </p>
          <p class="text-[11px] text-slate-400">
            Quedarán archivadas en la pestaña <strong>"Fuera de Área"</strong> para auditoría histórica, y podrán ser reincorporadas en cualquier momento si fue un error.
          </p>
        {:else}
          <p>
            Como <strong>Oficial de MCT</strong>, esta acción envía una solicitud a tu Supervisor / Jefatura en <strong>Ingestión y Solicitudes</strong> y en <strong>Alertas MCT</strong>.
          </p>
          <p class="text-[11px] text-amber-300">
            Mientras la solicitud no sea aprobada (o si es rechazada), las órdenes <strong>permanecerán visibles en tu cuadro y sumando en los conteos operativos</strong>.
          </p>
        {/if}
      </div>

      <div class="space-y-2">
        <label for="exclude-reason-input" class="block text-xs font-semibold text-slate-300">
          {appSession.canMoveOutOfEnse ? 'Motivo del Traslado / Destino:' : 'Motivo obligatorio de la Solicitud:'}
        </label>
        <textarea
          id="exclude-reason-input"
          bind:value={store.excludeReason}
          rows="3"
          placeholder="Ej: Corresponde a Corporativo, Planta Externa o Redes..."
          class="w-full bg-[#060a14] border border-slate-700 rounded-xl p-3 text-xs text-slate-200 placeholder-slate-500 focus:outline-none focus:border-[#0080FF] transition-colors"
        ></textarea>

        <!-- Sugerencias rápidas de motivos -->
        <div class="flex flex-wrap gap-1.5 pt-1">
          <span class="text-[10px] text-slate-400 self-center mr-1">Rápidos:</span>
          {#each ['Corporativo', 'Planta Externa / Redes', 'Fuera de Cobertura / Área', 'Asignación Incorrecta en Origen'] as suggestion}
            <button
              type="button"
              onclick={() => {
                store.excludeReason = store.excludeReason ? `${store.excludeReason} - ${suggestion}` : suggestion;
              }}
              class="px-2 py-0.5 rounded-lg text-[10px] font-medium bg-slate-800 hover:bg-slate-700 text-slate-300 border border-slate-700 transition cursor-pointer"
            >
              + {suggestion}
            </button>
          {/each}
        </div>
      </div>

      {#if store.excludeTransferProgress?.active}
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
            forceDarkSurface: true,
          }}
        />
      {/if}

      <ConflictReviewBanner scope="exclude" forceDark={true} />

      <div class="flex flex-col-reverse sm:flex-row sm:items-center sm:justify-end gap-2 sm:gap-3 pt-2">
        <button
          type="button"
          onclick={store.closeExcludeModal}
          disabled={store.isExcludingOrders}
          class="w-full sm:w-auto px-4 py-2.5 rounded-xl border border-slate-700 hover:bg-slate-800 text-slate-300 font-medium text-xs transition cursor-pointer"
        >
          Cancelar
        </button>
        <button
          type="button"
          onclick={store.handleConfirmExclude}
          disabled={store.isExcludingOrders || (!appSession.canMoveOutOfEnse && !store.excludeReason.trim()) || appSession.isScopeConflictBlocked('exclude')}
          class={`w-full sm:w-auto justify-center px-5 py-2.5 rounded-xl disabled:opacity-50 disabled:cursor-not-allowed text-white font-bold text-xs transition-all shadow-lg flex items-center gap-2 cursor-pointer active:scale-95 ${
            appSession.canMoveOutOfEnse
              ? 'bg-[#0080FF] hover:bg-[#0070E0]'
              : 'bg-amber-600 hover:bg-amber-500'
          }`}
        >
          {#if store.isExcludingOrders}
            <div class="w-3.5 h-3.5 border-2 border-white/30 border-t-white rounded-full animate-spin"></div>
            <span>{appSession.canMoveOutOfEnse ? 'Trasladando...' : 'Enviando Solicitud...'}</span>
          {:else}
            <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M13 7l5 5m0 0l-5 5m5-5H6"></path></svg>
            <span>
              {appSession.canMoveOutOfEnse
                ? `Confirmar Traslado (${store.excludeOrderIds.length})`
                : `Enviar Solicitud (${store.excludeOrderIds.length})`}
            </span>
          {/if}
        </button>
      </div>
  </ModalShell>
{/if}
