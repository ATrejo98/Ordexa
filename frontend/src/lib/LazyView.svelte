<script lang="ts">
  import { untrack, type Component } from 'svelte';
  import {
    classifyLazyLoadError,
    getCachedLazyComponent,
    loadLazyComponent,
    type ComponentLoader,
    type LazyLoadErrorInfo,
  } from './lazyLoader';

  interface Props {
    chunkKey: string;
    loader: ComponentLoader<any>;
    componentProps?: Record<string, any>;
    label?: string;
    isDarkMode?: boolean;
    sessionGeneration?: number;
    compact?: boolean;
    onReloadApp?: () => void;
  }

  let {
    chunkKey,
    loader,
    componentProps = {},
    label = 'módulo',
    isDarkMode = false,
    sessionGeneration = 0,
    compact = false,
    onReloadApp,
  }: Props = $props();

  let loadedComponent = $state<Component<any> | null>(null);
  let loadError = $state<LazyLoadErrorInfo | null>(null);
  let showSpinner = $state<boolean>(false);
  let retryNonce = $state<number>(0);

  let effectiveComponent = $derived(
    loadError || retryNonce > 0
      ? loadedComponent
      : (loadedComponent ?? getCachedLazyComponent(chunkKey))
  );

  $effect(() => {
    const currentKey = chunkKey;
    const startGen = sessionGeneration;
    const currentNonce = retryNonce;
    const forceRetry = currentNonce > 0;

    const cached = !forceRetry ? getCachedLazyComponent(currentKey) : null;
    if (cached) {
      loadedComponent = cached;
      loadError = null;
      showSpinner = false;
      return;
    }

    loadedComponent = null;
    loadError = null;
    showSpinner = false;

    let cancelled = false;
    const spinnerTimer = window.setTimeout(() => {
      if (!cancelled && !loadedComponent && !loadError) {
        showSpinner = true;
      }
    }, 120);

    loadLazyComponent(currentKey, loader, forceRetry)
      .then((comp) => {
        if (cancelled || untrack(() => sessionGeneration) !== startGen) return;
        loadedComponent = comp;
        loadError = null;
        showSpinner = false;
      })
      .catch((err) => {
        if (cancelled || untrack(() => sessionGeneration) !== startGen) return;
        console.error(`[LazyView] Error al cargar módulo "${currentKey}":`, err);
        loadedComponent = null;
        loadError = classifyLazyLoadError(err);
        showSpinner = false;
      });

    return () => {
      cancelled = true;
      window.clearTimeout(spinnerTimer);
    };
  });

  function handleRetry() {
    retryNonce += 1;
  }

  function handleReloadApp() {
    if (onReloadApp) {
      onReloadApp();
    } else if (typeof window !== 'undefined') {
      window.location.reload();
    }
  }
</script>

{#if effectiveComponent}
  {@const Loaded = effectiveComponent}
  <Loaded {...componentProps} />
{:else if loadError}
  <div
    data-testid="lazy-load-error"
    data-chunk-key={chunkKey}
    role="alert"
    class={`${
      compact ? 'p-3.5 rounded-xl' : 'p-6 rounded-2xl max-w-md mx-auto my-8'
    } border text-xs space-y-3 shadow-sm ${
      isDarkMode
        ? 'bg-[#0d1424] border-rose-500/40 text-slate-200'
        : 'bg-white border-rose-300 text-slate-800'
    }`}
  >
    <div class="flex items-start gap-2.5">
      <svg
        class="w-5 h-5 text-rose-500 flex-shrink-0 mt-0.5"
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
      <div class="space-y-1 min-w-0">
        <div class="font-semibold text-sm">No se pudo cargar {label}</div>
        <p class={`leading-relaxed ${isDarkMode ? 'text-slate-300' : 'text-slate-600'}`}>
          {loadError.message}
        </p>
      </div>
    </div>
    <div class="flex flex-wrap items-center gap-2 pt-1">
      <button
        type="button"
        data-testid="lazy-retry-button"
        onclick={handleRetry}
        class="px-3 py-1.5 rounded-lg bg-[#0080FF] hover:bg-blue-600 text-white font-semibold transition-colors cursor-pointer"
      >
        Reintentar carga
      </button>
      {#if loadError.isVersionSkew}
        <button
          type="button"
          data-testid="lazy-reload-button"
          onclick={handleReloadApp}
          class={`px-3 py-1.5 rounded-lg border font-medium transition-colors cursor-pointer ${
            isDarkMode
              ? 'border-slate-700 bg-slate-800/80 text-slate-200 hover:bg-slate-800'
              : 'border-slate-300 bg-slate-50 text-slate-700 hover:bg-slate-100'
          }`}
        >
          Recargar aplicación
        </button>
      {/if}
    </div>
  </div>
{:else if showSpinner}
  <div
    data-testid="lazy-load-spinner"
    data-chunk-key={chunkKey}
    class={`${
      compact ? 'py-3 px-4' : 'py-16 px-6 flex-1'
    } flex flex-col items-center justify-center gap-2.5 text-xs ${
      isDarkMode ? 'text-slate-400' : 'text-slate-500'
    }`}
  >
    <div class="w-5 h-5 rounded-full border-2 border-[#0080FF] border-t-transparent animate-spin"></div>
    <span>Cargando {label}...</span>
  </div>
{/if}
