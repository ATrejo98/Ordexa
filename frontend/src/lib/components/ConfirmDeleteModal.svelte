<script lang="ts">
  import { appSession } from '../state/appSession.svelte';
  import ConflictReviewBanner from './ConflictReviewBanner.svelte';
</script>

{#if appSession.deleteModalOpen}
  <div
    class="fixed inset-0 z-[9998] flex items-center justify-center p-4 bg-black/80 backdrop-blur-sm"
    role="dialog"
    aria-modal="true"
    aria-labelledby="delete-modal-title"
  >
    <div class="w-full max-w-md rounded-2xl border border-rose-500/30 bg-[#0d1424] shadow-2xl shadow-rose-950/40 p-6 space-y-5 text-white">
      <div class="flex items-start gap-4">
        <div class="w-12 h-12 rounded-xl bg-rose-500/10 border border-rose-500/30 flex items-center justify-center flex-shrink-0 text-rose-400">
          <svg class="w-6 h-6" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16"></path></svg>
        </div>
        <div class="space-y-1">
          <h3 id="delete-modal-title" class="text-base font-bold text-white tracking-tight">
            {appSession.deleteModalTitle}
          </h3>
          <p class="text-xs text-slate-300 leading-relaxed">
            {appSession.deleteModalMessage}
          </p>
        </div>
      </div>

      <div
        class="rounded-xl p-3.5 border text-xs space-y-2.5
        {appSession.deleteCountdown > 0
          ? 'bg-amber-500/10 border-amber-500/30 text-amber-200'
          : 'bg-emerald-500/10 border-emerald-500/30 text-emerald-200'}"
      >
        <div class="flex items-center justify-between font-medium">
          <span class="flex items-center gap-1.5">
            <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z"></path></svg>
            <span>
              {appSession.deleteCountdown > 0
                ? 'Protección contra borrado accidental:'
                : 'Confirmación autorizada:'}
            </span>
          </span>
          {#if appSession.deleteCountdown > 0}
            <span class="font-mono font-bold text-sm bg-amber-500/20 px-2.5 py-0.5 rounded-lg border border-amber-500/40 text-amber-300 animate-pulse">
              {appSession.deleteCountdown}s
            </span>
          {:else}
            <span class="font-mono font-bold text-xs bg-emerald-500/20 px-2.5 py-0.5 rounded-lg border border-emerald-500/40 text-emerald-300">
              Desbloqueado
            </span>
          {/if}
        </div>

        <div data-win98-progress-track="true" class="w-full bg-slate-800 rounded-full h-1.5 overflow-hidden">
          <div
            data-win98-progress-fill="true"
            class="h-full transition-all duration-1000 ease-linear {appSession.deleteCountdown > 0 ? 'bg-amber-400' : 'bg-emerald-400'}"
            style={`width: ${((5 - appSession.deleteCountdown) / 5) * 100}%`}
          ></div>
        </div>

        <p class="text-[11px] text-slate-400">
          {appSession.deleteCountdown > 0
            ? 'Espera a que finalice el conteo para habilitar el botón de eliminación.'
            : 'Conteo finalizado. Ya puedes confirmar la eliminación definitiva o cancelar.'}
        </p>
      </div>

      <ConflictReviewBanner scope="delete" forceDark={true} />

      <div class="flex items-center justify-end gap-3 pt-2">
        <button
          type="button"
          onclick={appSession.closeDeleteModal}
          class="px-4 py-2.5 rounded-xl border border-slate-700 hover:bg-slate-800 text-slate-300 font-medium text-xs transition"
        >
          Cancelar
        </button>

        <button
          type="button"
          onclick={appSession.executeDeleteAction}
          disabled={appSession.deleteCountdown > 0 || appSession.isExecutingDelete || appSession.isScopeConflictBlocked('delete')}
          class="px-5 py-2.5 rounded-xl text-xs font-bold transition-all flex items-center gap-2
            {appSession.deleteCountdown > 0 || appSession.isExecutingDelete || appSession.isScopeConflictBlocked('delete')
              ? 'bg-rose-950/40 border border-rose-800/30 text-rose-400/40 cursor-not-allowed'
              : 'bg-rose-600 hover:bg-rose-500 text-white shadow-lg shadow-rose-900/50 cursor-pointer active:scale-95'}"
        >
          {#if appSession.isExecutingDelete}
            <span>{appSession.deleteBusyLabel}</span>
          {:else if appSession.deleteCountdown > 0}
            <span>{appSession.deleteCountdownLabel} ({appSession.deleteCountdown}s)</span>
          {:else}
            <span>{appSession.deleteActionLabel}</span>
          {/if}
        </button>
      </div>
    </div>
  </div>
{/if}
