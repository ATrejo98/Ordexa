<script lang="ts">
  import ConflictReviewBanner from '../components/ConflictReviewBanner.svelte';
  import ModalShell from '../components/ModalShell.svelte';
  import { appSession } from '../state/appSession.svelte';
  import { importStore as store } from '../state/importStore.svelte';
</script>

<!-- MODAL DE SUPERVISIÓN: APROBAR O RECHAZAR SOLICITUD FUERA DE ENSE (SIN EMOJIS) -->
{#if store.isReviewOutsideModalOpen}
  <ModalShell
    zIndexClass="z-[10002]"
    panelClass={`border rounded-2xl max-w-lg w-full max-h-[92vh] overflow-y-auto p-4 sm:p-6 shadow-2xl space-y-5 animate-in zoom-in-95 duration-150 ${
      appSession.isDarkMode
        ? 'bg-[#0f172a] border-slate-700/80 text-white'
        : 'bg-white border-slate-200 text-slate-900'
    }`}
  >
      <div class="flex items-center gap-3">
        <div class={`w-10 h-10 rounded-xl flex items-center justify-center border flex-shrink-0 ${
          store.reviewOutsideMode === 'APPROVE'
            ? 'bg-emerald-500/15 text-emerald-500 border-emerald-500/35'
            : 'bg-rose-500/15 text-rose-500 border-rose-500/35'
        }`}>
          {#if store.reviewOutsideMode === 'APPROVE'}
            <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5" d="M5 13l4 4L19 7"/></svg>
          {:else}
            <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5" d="M6 18L18 6M6 6l12 12"/></svg>
          {/if}
        </div>
        <div class="min-w-0">
          <h3 class="text-base font-bold">
            {store.reviewOutsideMode === 'APPROVE' ? 'Aprobar Solicitud Fuera de Área' : 'Rechazar Solicitud Fuera de Área'}
          </h3>
          <p class={`text-xs truncate ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
            {store.reviewOutsideTargetLabel}
          </p>
        </div>
      </div>

      <div class={`p-3.5 rounded-xl border text-xs leading-relaxed ${
        store.reviewOutsideMode === 'APPROVE'
          ? (appSession.isDarkMode ? 'bg-emerald-950/25 border-emerald-500/30 text-emerald-200' : 'bg-emerald-50 border-emerald-200 text-emerald-900')
          : (appSession.isDarkMode ? 'bg-rose-950/25 border-rose-500/30 text-rose-200' : 'bg-rose-50 border-rose-200 text-rose-900')
      }`}>
        {#if store.reviewOutsideMode === 'APPROVE'}
          Al aprobar, la(s) orden(es) saldrán del cuadro operativo y conteos principales y pasarán inmediatamente a la pestaña <strong>"Fuera de Área"</strong>. El Oficial será notificado.
        {:else}
          Al rechazar, la(s) orden(es) <strong>permanecerán visibles y contabilizadas en el cuadro del Oficial</strong>. El Oficial recibirá una notificación con el motivo del rechazo.
        {/if}
      </div>

      <div class="space-y-2">
        <label for="review-outside-note" class={`block text-xs font-semibold ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>
          {store.reviewOutsideMode === 'APPROVE' ? 'Observación de Supervisión (opcional):' : 'Motivo del rechazo (obligatorio para el Oficial):'}
        </label>
        <textarea
          id="review-outside-note"
          bind:value={store.reviewOutsideNote}
          rows="3"
          placeholder={store.reviewOutsideMode === 'APPROVE'
            ? 'Ej: Validado con Planta Externa, procede traslado...'
            : 'Ej: La orden sí corresponde al área operativa y debe programarse...'}
          class={`w-full border rounded-xl p-3 text-xs focus:outline-none focus:border-[#0080FF] transition-colors ${
            appSession.isDarkMode
              ? 'bg-[#060a14] border-slate-700 text-slate-200 placeholder-slate-500'
              : 'bg-slate-50 border-slate-300 text-slate-800 placeholder-slate-400'
          }`}
        ></textarea>

        {#if store.reviewOutsideMode === 'REJECT'}
          <div class="flex flex-wrap gap-1.5 pt-1">
            <span class="text-[10px] text-slate-400 self-center mr-1">Rápidos:</span>
            {#each ['Sí pertenece al área operativa / Cobertura activa', 'Cliente residencial (atender en MCT)', 'Falta verificación técnica / campo', 'Solicitud enviada por error'] as sug}
              <button
                type="button"
                onclick={() => { store.reviewOutsideNote = sug; }}
                class={`px-2.5 py-1.5 sm:px-2 sm:py-0.5 rounded-lg text-[10px] font-medium border transition cursor-pointer ${
                  appSession.isDarkMode
                    ? 'bg-slate-800 hover:bg-slate-700 text-slate-300 border-slate-700'
                    : 'bg-slate-100 hover:bg-slate-200 text-slate-700 border-slate-300'
                }`}
              >
                + {sug}
              </button>
            {/each}
          </div>
        {/if}
      </div>

      <ConflictReviewBanner scope="review_outside" forceDark={false} />

      <div class="flex flex-col-reverse sm:flex-row sm:items-center sm:justify-end gap-2 sm:gap-3 pt-2">
        <button
          type="button"
          onclick={store.closeOutsideReviewModal}
          disabled={store.isSubmittingOutsideReview}
          class={`w-full sm:w-auto px-4 py-2 rounded-xl border text-xs font-semibold transition cursor-pointer ${
            appSession.isDarkMode
              ? 'border-slate-700 hover:bg-slate-800 text-slate-300'
              : 'border-slate-300 hover:bg-slate-100 text-slate-700'
          }`}
        >
          Cancelar
        </button>
        <button
          type="button"
          onclick={store.handleSubmitOutsideReview}
          disabled={store.isSubmittingOutsideReview || (store.reviewOutsideMode === 'REJECT' && !store.reviewOutsideNote.trim()) || appSession.isScopeConflictBlocked('review_outside')}
          class={`w-full sm:w-auto justify-center px-5 py-2 rounded-xl disabled:opacity-50 disabled:cursor-not-allowed text-white font-bold text-xs transition-all shadow-lg flex items-center gap-2 cursor-pointer active:scale-95 ${
            store.reviewOutsideMode === 'APPROVE'
              ? 'bg-emerald-600 hover:bg-emerald-500'
              : 'bg-rose-600 hover:bg-rose-500'
          }`}
        >
          {#if store.isSubmittingOutsideReview}
            <div class="w-3.5 h-3.5 border-2 border-white/30 border-t-white rounded-full animate-spin"></div>
            <span>Procesando...</span>
          {:else if store.reviewOutsideMode === 'APPROVE'}
            <span>Confirmar Aprobación ({store.reviewOutsideTargetIds.length})</span>
          {:else}
            <span>Rechazar y Notificar ({store.reviewOutsideTargetIds.length})</span>
          {/if}
        </button>
      </div>
  </ModalShell>
{/if}
