<script lang="ts">
  interface Props {
    currentCount: number;
    totalItems: number;
    currentPage: number;
    pageSize: number;
    isLoading?: boolean;
    isDarkMode?: boolean;
    itemLabel?: string;
    pageSizeOptions?: readonly number[];
    sizeButtonTitlePrefix?: string;
    variant?: 'pill' | 'compact' | 'preview';
    dataOrdersPagination?: boolean;
    onPageChange: (nextPage: number) => void;
    onPageSizeChange?: (nextSize: number) => void;
  }

  let {
    currentCount,
    totalItems,
    currentPage,
    pageSize,
    isLoading = false,
    isDarkMode = true,
    itemLabel = 'registros',
    pageSizeOptions,
    sizeButtonTitlePrefix = 'Mostrar',
    variant = 'pill',
    dataOrdersPagination = false,
    onPageChange,
    onPageSizeChange,
  }: Props = $props();

  let totalPages = $derived(Math.max(1, Math.ceil(totalItems / Math.max(1, pageSize))));
  let isFirstPage = $derived(currentPage <= 1);
  let isLastPage = $derived(currentPage >= totalPages);
</script>

{#if variant === 'preview'}
  <div class="flex flex-wrap items-center justify-between gap-2 px-3 sm:px-4 py-2.5 rounded-xl bg-[#060a14] border border-slate-800 text-xs mt-3">
    <div class="text-slate-400 text-xs">
      Página <strong class="text-white font-mono">{currentPage}</strong> de <strong class="text-white font-mono">{totalPages}</strong> ({totalItems} {itemLabel} totales)
    </div>
    <div class="flex items-center gap-2 w-full sm:w-auto justify-between sm:justify-end">
      <button
        type="button"
        onclick={() => onPageChange(Math.max(1, currentPage - 1))}
        disabled={isFirstPage || isLoading}
        class="px-3 py-2 sm:py-1 rounded-lg border border-slate-700 hover:bg-slate-800 disabled:opacity-30 disabled:cursor-not-allowed text-xs font-semibold text-slate-300 transition cursor-pointer"
      >
        &larr; Anterior
      </button>
      <button
        type="button"
        onclick={() => onPageChange(Math.min(totalPages, currentPage + 1))}
        disabled={isLastPage || isLoading}
        class="px-3 py-2 sm:py-1 rounded-lg border border-slate-700 hover:bg-slate-800 disabled:opacity-30 disabled:cursor-not-allowed text-xs font-semibold text-slate-300 transition cursor-pointer"
      >
        Siguiente &rarr;
      </button>
    </div>
  </div>
{:else}
  <div
    data-orders-pagination={dataOrdersPagination ? 'true' : undefined}
    class={`${
      variant === 'pill' ? 'px-3 py-2 flex-shrink-0 tabular-nums' : 'px-3.5 py-2.5'
    } border-t flex flex-wrap items-center justify-between gap-2 text-xs ${
      isDarkMode
        ? 'bg-[#060a14]/90 border-slate-800 text-slate-400'
        : 'bg-slate-50 border-slate-200 text-slate-600'
    }`}
  >
    <div class="flex flex-wrap items-center gap-3">
      <span>
        Mostrando <strong class={isDarkMode ? 'text-white' : 'text-slate-900'}>{currentCount}</strong> de <strong class={isDarkMode ? 'text-white' : 'text-slate-900'}>{totalItems}</strong> {itemLabel} (Página {currentPage} de {totalPages})
      </span>

      {#if pageSizeOptions && pageSizeOptions.length > 0 && onPageSizeChange}
        {#if variant === 'pill'}
          <div class={`flex items-center gap-1.5 sm:pl-3 sm:border-l ${isDarkMode ? 'border-slate-700/60' : 'border-slate-300'}`}>
            <span class={`text-[11px] font-medium ${isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>Mostrar:</span>
            <div class={`inline-flex rounded-full p-0.5 ${isDarkMode ? 'bg-white/[0.05]' : 'bg-slate-100'}`}>
              {#each pageSizeOptions as sizeOpt}
                <button
                  type="button"
                  onclick={() => onPageSizeChange(sizeOpt)}
                  class={`px-2.5 py-1.5 sm:py-0.5 rounded-full text-[11px] font-semibold tabular-nums transition-colors cursor-pointer ${
                    pageSize === sizeOpt
                      ? 'bg-[#0080FF] text-white'
                      : isDarkMode
                        ? 'text-slate-400 hover:text-white hover:bg-white/[0.08]'
                        : 'text-slate-700 hover:text-slate-900 hover:bg-slate-200/70'
                  }`}
                  title={`${sizeButtonTitlePrefix} ${sizeOpt} ${itemLabel === 'registros' ? 'órdenes' : itemLabel} por página`}
                >
                  {sizeOpt}
                </button>
              {/each}
            </div>
            <span class={`text-[11px] ${isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>por pág.</span>
          </div>
        {:else}
          <div class="inline-flex rounded-lg p-0.5 border border-slate-700/40 gap-0.5">
            {#each pageSizeOptions as sizeOpt}
              <button
                type="button"
                onclick={() => onPageSizeChange(sizeOpt)}
                class={`px-2.5 py-1.5 sm:px-2 sm:py-0.5 rounded text-[11px] font-mono font-bold cursor-pointer ${
                  pageSize === sizeOpt
                    ? 'bg-[#0080FF] text-white'
                    : isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                }`}
              >
                {sizeOpt}
              </button>
            {/each}
          </div>
        {/if}
      {/if}
    </div>

    <div class="flex items-center justify-between sm:justify-end gap-1.5 text-xs w-full sm:w-auto">
      <button
        type="button"
        disabled={isFirstPage || isLoading}
        onclick={() => onPageChange(currentPage - 1)}
        class={variant === 'pill'
          ? `px-3 py-2 sm:py-1 rounded-full font-medium transition-colors flex items-center gap-1 ${
              isFirstPage
                ? isDarkMode
                  ? 'opacity-40 cursor-not-allowed bg-white/[0.04] text-slate-500'
                  : 'opacity-50 cursor-not-allowed bg-slate-100 text-slate-400'
                : isDarkMode
                  ? 'cursor-pointer bg-white/[0.07] hover:bg-white/[0.13] text-slate-200'
                  : 'cursor-pointer bg-slate-100 hover:bg-slate-200 text-slate-800'
            }`
          : `px-3 py-2 sm:py-1 rounded-lg border text-xs font-semibold cursor-pointer disabled:opacity-60 disabled:cursor-not-allowed ${
              isDarkMode ? 'bg-slate-800 border-slate-700 text-slate-200 hover:bg-slate-700' : 'bg-white border-slate-300 text-slate-800 hover:bg-slate-100'
            }`}
      >
        {#if variant === 'pill'}
          <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15 19l-7-7 7-7"/></svg>
        {/if}
        <span>Anterior</span>
      </button>

      <span
        class={variant === 'pill'
          ? `px-2.5 text-xs font-semibold tabular-nums ${isDarkMode ? 'text-slate-300' : 'text-slate-800'}`
          : 'px-2 font-mono text-xs font-bold'}
      >
        {currentPage} / {totalPages}
      </span>

      <button
        type="button"
        disabled={isLastPage || isLoading}
        onclick={() => onPageChange(currentPage + 1)}
        class={variant === 'pill'
          ? `px-3 py-2 sm:py-1 rounded-full font-medium transition-colors flex items-center gap-1 ${
              isLastPage
                ? isDarkMode
                  ? 'opacity-40 cursor-not-allowed bg-white/[0.04] text-slate-500'
                  : 'opacity-50 cursor-not-allowed bg-slate-100 text-slate-400'
                : isDarkMode
                  ? 'cursor-pointer bg-white/[0.07] hover:bg-white/[0.13] text-slate-200'
                  : 'cursor-pointer bg-slate-100 hover:bg-slate-200 text-slate-800'
            }`
          : `px-3 py-2 sm:py-1 rounded-lg border text-xs font-semibold cursor-pointer disabled:opacity-60 disabled:cursor-not-allowed ${
              isDarkMode ? 'bg-slate-800 border-slate-700 text-slate-200 hover:bg-slate-700' : 'bg-white border-slate-300 text-slate-800 hover:bg-slate-100'
            }`}
      >
        <span>Siguiente</span>
        {#if variant === 'pill'}
          <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 5l7 7-7 7"/></svg>
        {/if}
      </button>
    </div>
  </div>
{/if}
