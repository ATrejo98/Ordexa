<script lang="ts">
  import { appSession } from '../state/appSession.svelte';
  import type { ConflictReviewScope } from '../state/domainEvents';

  interface Props {
    scope: ConflictReviewScope;
    forceDark?: boolean;
  }

  let { scope, forceDark = false }: Props = $props();
</script>

{#if appSession.activeConflictReview && appSession.activeConflictReview.scope === scope}
  <div
    data-testid={`conflict-review-banner-${scope}`}
    class={`rounded-xl border p-3.5 text-xs space-y-2.5 ${
      appSession.activeConflictReview.deletedRemotely
        ? appSession.isDarkMode || forceDark
          ? 'bg-rose-950/50 border-rose-500/60 text-rose-100'
          : 'bg-rose-50 border-rose-300 text-rose-900'
        : appSession.isDarkMode || forceDark
          ? 'bg-amber-950/45 border-amber-500/60 text-amber-100'
          : 'bg-amber-50 border-amber-300 text-amber-950'
    }`}
    role="alert"
  >
    <div class="flex items-start justify-between gap-2">
      <div class="flex items-start gap-2 min-w-0">
        <svg
          class="w-4 h-4 mt-0.5 flex-shrink-0 text-amber-400"
          fill="none"
          stroke="currentColor"
          viewBox="0 0 24 24"
        >
          <path
            stroke-linecap="round"
            stroke-linejoin="round"
            stroke-width="2"
            d="M12 9v2m0 4h.01M10.29 3.86L1.82 18a2 2 0 001.71 3h16.94a2 2 0 001.71-3L13.71 3.86a2 2 0 00-3.42 0z"
          />
        </svg>
        <div class="min-w-0 space-y-1">
          <div class="font-bold">
            {appSession.activeConflictReview.deletedRemotely
              ? 'Registro no disponible tras modificación concurrente'
              : 'Conflicto de concurrencia detectado — revisión obligatoria'}
          </div>
          <p class="text-[11px] opacity-90 leading-relaxed">
            {appSession.activeConflictReview.message}
          </p>
        </div>
      </div>
      <button
        type="button"
        onclick={() => appSession.clearConflictReview(scope)}
        class="text-[11px] px-2 py-0.5 rounded border border-current/25 hover:bg-black/15 flex-shrink-0 cursor-pointer"
      >
        Ocultar
      </button>
    </div>

    {#if appSession.activeConflictReview.loadingDiff}
      <div class="text-[11px] opacity-80 flex items-center gap-2">
        <span class="w-3 h-3 border-2 border-current border-t-transparent rounded-full animate-spin"></span>
        <span>Comparando estado actual del servidor...</span>
      </div>
    {:else if appSession.activeConflictReview.changes.length > 0}
      <ul class="list-disc pl-4 space-y-0.5 text-[11px] opacity-95">
        {#each appSession.activeConflictReview.changes as ch}
          <li>{ch}</li>
        {/each}
      </ul>
    {/if}

    {#if !appSession.activeConflictReview.deletedRemotely && !appSession.activeConflictReview.loadingDiff}
      <label class="flex items-start gap-2 pt-1.5 border-t border-current/20 cursor-pointer select-none">
        <input
          type="checkbox"
          data-testid={`conflict-confirm-checkbox-${scope}`}
          bind:checked={appSession.activeConflictReview.acknowledged}
          class="mt-0.5 rounded border-amber-500 text-amber-600 focus:ring-amber-500 cursor-pointer"
        />
        <span class="text-[11px] font-semibold leading-snug">
          Revisé los cambios realizados por otro usuario (tus notas en pantalla se conservaron) y confirmo aplicar esta acción sobre la versión actual.
        </span>
      </label>
    {/if}
  </div>
{/if}
