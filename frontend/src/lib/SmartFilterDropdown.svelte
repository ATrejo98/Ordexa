<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { sanitizeHexColor } from './filterUtils';
  import {
    computeFloatingMenuLayout,
    isCoarsePointerDevice,
    isWidthStableResize,
    portalToBody,
    readViewportMetrics,
    shouldIgnoreScrollClose,
  } from './floatingMenu';

  export type FilterSublabelTone = 'sky' | 'amber' | 'emerald' | 'muted';

  export interface FilterOption {
    id: string;
    label: string;
    sublabel?: string;
    sublabelVariant?: 'text' | 'pill';
    sublabelTone?: FilterSublabelTone;
    color?: string;
  }

  const SUBLABEL_PILL_TONE_CLASSES: Record<FilterSublabelTone, { dark: string; light: string }> = {
    sky: {
      dark: 'bg-sky-500/18 text-sky-300 border-sky-500/35',
      light: 'bg-sky-100 text-sky-800 border-sky-200',
    },
    amber: {
      dark: 'bg-amber-500/18 text-amber-300 border-amber-500/35',
      light: 'bg-amber-100 text-amber-800 border-amber-200',
    },
    emerald: {
      dark: 'bg-emerald-500/18 text-emerald-300 border-emerald-500/35',
      light: 'bg-emerald-100 text-emerald-800 border-emerald-200',
    },
    muted: {
      dark: 'bg-slate-800/80 text-slate-400 border-slate-700/70',
      light: 'bg-slate-100 text-slate-500 border-slate-200',
    },
  };

  function getSublabelPillClasses(tone: FilterSublabelTone | undefined, dark: boolean): string {
    const palette = SUBLABEL_PILL_TONE_CLASSES[tone ?? 'muted'] ?? SUBLABEL_PILL_TONE_CLASSES.muted;
    return dark ? palette.dark : palette.light;
  }

  let {
    label,
    items = [],
    selected = $bindable(new Set<string>()),
    mode = $bindable<'include' | 'exclude'>('include'),
    allLabel = 'Todos',
    isDarkMode = true,
    align = 'left',
    placeholder = 'Buscar...',
    title = '',
    isFullWidth = false,
    dropdownWidthClass = '',
    dropdownAlignClass = '',
    triggerClass = '',
    onchange,
  }: {
    label: string;
    items: FilterOption[];
    selected: Set<string>;
    mode: 'include' | 'exclude';
    allLabel?: string;
    isDarkMode?: boolean;
    align?: 'left' | 'right';
    placeholder?: string;
    title?: string;
    isFullWidth?: boolean;
    dropdownWidthClass?: string;
    dropdownAlignClass?: string;
    triggerClass?: string;
    onchange?: () => void;
  } = $props();

  let isOpen = $state(false);
  let searchTerm = $state('');
  let dropdownRef = $state<HTMLDivElement | null>(null);
  let menuRef = $state<HTMLDivElement | null>(null);
  let searchInputRef = $state<HTMLInputElement | null>(null);
  let isMobileSheet = $state(false);
  let mobileMenuStyle = $state('');
  let mobileListMaxHeight = $state(240);
  let lastViewportWidth = 1024;
  let openedAt = 0;
  const instanceId = Math.random().toString(36).slice(2);

  let filteredItems = $derived(
    items.filter((item) => {
      if (!searchTerm.trim()) return true;
      const term = searchTerm.toLowerCase();
      const matchLabel = item.label.toLowerCase().includes(term);
      const matchSublabel = item.sublabel ? item.sublabel.toLowerCase().includes(term) : false;
      return matchLabel || matchSublabel;
    })
  );

  function portalOnMobile(node: HTMLElement, enabled: boolean) {
    let portalHandle: { destroy: () => void } | null = null;
    function sync(nextEnabled: boolean) {
      if (nextEnabled && !portalHandle) {
        portalHandle = portalToBody(node);
      } else if (!nextEnabled && portalHandle) {
        portalHandle.destroy();
        portalHandle = null;
      }
    }
    sync(enabled);
    return {
      update(nextEnabled: boolean) {
        sync(nextEnabled);
      },
      destroy() {
        portalHandle?.destroy();
      },
    };
  }

  function updateMobilePosition() {
    if (typeof window === 'undefined') return;
    const viewport = readViewportMetrics();
    lastViewportWidth = viewport.width;
    const useSheet = !isFullWidth && viewport.width < 640;
    isMobileSheet = useSheet;
    if (!useSheet || !dropdownRef) {
      mobileMenuStyle = '';
      mobileListMaxHeight = 240;
      return;
    }
    const triggerEl = dropdownRef.firstElementChild as HTMLElement | null;
    const rect = (triggerEl ?? dropdownRef).getBoundingClientRect();
    const layout = computeFloatingMenuLayout(
      {
        left: 12,
        top: rect.top,
        bottom: rect.bottom,
        width: Math.max(200, viewport.width - 24),
      },
      viewport,
      { minWidth: 200, maxPanelHeight: 360, hasSearch: true, preferredMinSpaceBelow: 220 }
    );
    mobileMenuStyle = layout.style;
    mobileListMaxHeight = Math.max(110, Math.min(240, layout.listMaxHeight - 56));
  }

  function handleDropdownOpened(e: Event) {
    const custom = e as CustomEvent<string>;
    if (custom.detail !== instanceId && isOpen) {
      isOpen = false;
    }
  }

  async function toggleDropdown(e: MouseEvent) {
    e.stopPropagation();
    if (!isOpen) {
      openedAt = Date.now();
      updateMobilePosition();
      isOpen = true;
      searchTerm = '';
      window.dispatchEvent(new CustomEvent('smart-filter-opened', { detail: instanceId }));
      await tick();
      updateMobilePosition();
    } else {
      isOpen = false;
    }
  }

  function closeDropdown() {
    isOpen = false;
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' && isOpen) {
      closeDropdown();
    }
  }

  function handleClickOutside(e: MouseEvent) {
    const target = e.target as Node | null;
    if (
      isOpen &&
      target &&
      !dropdownRef?.contains(target) &&
      !menuRef?.contains(target)
    ) {
      closeDropdown();
    }
  }

  function handleViewportResize() {
    if (!isOpen) return;
    const viewport = readViewportMetrics();
    if (isCoarsePointerDevice() && isWidthStableResize(lastViewportWidth, viewport.width)) {
      updateMobilePosition();
      return;
    }
    updateMobilePosition();
  }

  function handleWindowScroll(e: Event) {
    if (!isOpen || !isMobileSheet) return;
    const target = e.target as Node | null;
    const isWithinMenu = Boolean(target && menuRef?.contains(target));
    if (isWithinMenu) return;
    const searchFocused = Boolean(searchInputRef && document.activeElement === searchInputRef);
    if (
      shouldIgnoreScrollClose({
        isWithinMenu,
        openedAgoMs: Date.now() - openedAt,
        searchFocused,
        isCoarsePointer: isCoarsePointerDevice(),
      })
    ) {
      updateMobilePosition();
      return;
    }
    updateMobilePosition();
  }

  onMount(() => {
    document.addEventListener('click', handleClickOutside);
    document.addEventListener('keydown', handleKeydown);
    window.addEventListener('smart-filter-opened', handleDropdownOpened);
    window.addEventListener('resize', handleViewportResize);
    window.addEventListener('scroll', handleWindowScroll, true);
    window.visualViewport?.addEventListener('resize', handleViewportResize);
    return () => {
      document.removeEventListener('click', handleClickOutside);
      document.removeEventListener('keydown', handleKeydown);
      window.removeEventListener('smart-filter-opened', handleDropdownOpened);
      window.removeEventListener('resize', handleViewportResize);
      window.removeEventListener('scroll', handleWindowScroll, true);
      window.visualViewport?.removeEventListener('resize', handleViewportResize);
    };
  });

  function toggleItem(id: string) {
    const next = new Set(selected);
    if (next.has(id)) {
      next.delete(id);
    } else {
      next.add(id);
    }
    selected = next;
    onchange?.();
  }

  function selectAll() {
    const next = new Set<string>();
    // Si hay búsqueda activa, agrega los filtrados a la selección
    if (searchTerm.trim()) {
      selected.forEach((id) => next.add(id));
      filteredItems.forEach((item) => next.add(item.id));
    } else {
      items.forEach((item) => next.add(item.id));
    }
    selected = next;
    onchange?.();
  }

  function clearAll() {
    if (searchTerm.trim()) {
      const next = new Set(selected);
      filteredItems.forEach((item) => next.delete(item.id));
      selected = next;
    } else {
      selected = new Set<string>();
      mode = 'include';
    }
    onchange?.();
  }

  function setMode(newMode: 'include' | 'exclude') {
    if (mode !== newMode) {
      mode = newMode;
      if (selected.size > 0) {
        onchange?.();
      }
    }
  }
</script>

<div class={`relative ${isFullWidth ? 'w-full' : 'inline-block'} text-left`} bind:this={dropdownRef}>
  <!-- BOTÓN DISPARADOR -->
  <button
    type="button"
    onclick={toggleDropdown}
    {title}
    class={`${triggerClass || 'px-3 py-2 sm:py-1.5'} ${isFullWidth ? 'w-full justify-between rounded-lg' : 'gap-1.5 rounded-full'} text-xs font-medium border transition-colors flex items-center select-none cursor-pointer ${
      selected.size > 0
        ? mode === 'include'
          ? 'border-[#0080FF]/50 bg-[#0080FF]/12 text-[#0080FF] font-semibold'
          : 'border-rose-500/50 bg-rose-500/12 text-rose-400 font-semibold'
        : isOpen
          ? isDarkMode ? 'border-white/20 bg-white/10 text-white' : 'border-slate-300 bg-slate-100 text-slate-900'
          : isDarkMode ? 'border-white/[0.08] bg-white/[0.04] text-slate-300 hover:border-white/[0.18] hover:text-white' : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50'
    }`}
  >
    <div class="flex items-center gap-1.5 min-w-0 truncate">
      <span class="text-slate-400 font-normal">{label}:</span>
      {#if selected.size === 0}
        <span class="truncate">{allLabel}</span>
      {:else if mode === 'include'}
        <span class="text-[#0080FF] font-semibold tabular-nums truncate">+{selected.size} incl.</span>
      {:else}
        <span class="text-rose-400 font-semibold tabular-nums truncate">-{selected.size} excl.</span>
      {/if}
    </div>
    <svg 
      class={`w-3 h-3 ml-0.5 text-slate-400 transition-transform duration-150 flex-shrink-0 ${
        isOpen ? (isDarkMode ? 'rotate-180 text-white' : 'rotate-180 text-slate-700') : ''
      }`} 
      fill="none" 
      stroke="currentColor" 
      viewBox="0 0 24 24"
    >
      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 9l-7 7-7-7"></path>
    </svg>
  </button>

  <!-- PANEL DESPLEGABLE SMART OLT -->
  {#if isOpen}
    <div
      bind:this={menuRef}
      use:portalOnMobile={isMobileSheet}
      style={isMobileSheet ? mobileMenuStyle : undefined}
      class={`${isMobileSheet ? 'flex flex-col rounded-lg shadow-xl border text-xs overflow-hidden' : `absolute ${dropdownAlignClass || (align === 'right' ? 'right-0' : 'left-0')} mt-1.5 ${dropdownWidthClass ? dropdownWidthClass : isFullWidth ? 'w-full' : 'w-80'} max-w-[calc(100vw-1.5rem)] rounded-lg shadow-lg border z-50 text-xs overflow-hidden`} ${
        isDarkMode 
          ? 'bg-[#0d1424] border-slate-700 text-slate-200 divide-slate-800' 
          : 'bg-white border-slate-300 text-slate-800 divide-slate-200'
      }`}
    >
      <!-- HEADER CON MODO INCLUIR / EXCLUIR Y ACCIONES -->
      <div class={`p-2 border-b flex items-center justify-between gap-1 flex-wrap ${isDarkMode ? 'border-slate-800 bg-[#060a14]' : 'border-slate-200 bg-slate-50'}`}>
        <!-- MODOS -->
        <div class={`flex items-center gap-0.5 p-0.5 rounded-md border ${
          isDarkMode ? 'bg-black/25 border-slate-700/60' : 'bg-slate-100 border-slate-300'
        }`}>
          <button
            type="button"
            onclick={() => setMode('include')}
            class={`px-2.5 py-1.5 sm:px-1.5 sm:py-0.5 rounded text-[10px] font-semibold transition-colors ${
              mode === 'include'
                ? 'bg-[#0080FF] text-white'
                : isDarkMode ? 'text-slate-400 hover:text-slate-200' : 'text-slate-600 hover:text-black'
            }`}
          >
            Incluir (+)
          </button>
          <button
            type="button"
            onclick={() => setMode('exclude')}
            class={`px-2.5 py-1.5 sm:px-1.5 sm:py-0.5 rounded text-[10px] font-semibold transition-colors ${
              mode === 'exclude'
                ? 'bg-rose-600 text-white'
                : isDarkMode ? 'text-slate-400 hover:text-rose-300' : 'text-slate-600 hover:text-rose-600'
            }`}
          >
            Excluir (-)
          </button>
        </div>

        <!-- ACCIONES RÁPIDAS -->
        <div class="flex items-center gap-1.5 text-[10px] whitespace-nowrap">
          <button 
            type="button" 
            onclick={selectAll} 
            class="px-1.5 py-1 sm:p-0 text-[#0080FF] hover:underline font-medium cursor-pointer"
          >
            Todos
          </button>
          <span class="text-slate-500">|</span>
          <button 
            type="button" 
            onclick={clearAll} 
            class="px-1.5 py-1 sm:p-0 text-slate-400 hover:underline hover:text-rose-400 font-medium cursor-pointer"
          >
            Limpiar
          </button>
        </div>
      </div>

      <!-- BUSCADOR INTERNO -->
      <div class={`p-2 border-b ${isDarkMode ? 'border-slate-800/80 bg-[#060a14]/60' : 'border-slate-200 bg-white'}`}>
        <div class="relative">
          <svg class="w-3.5 h-3.5 absolute left-2 top-2 text-slate-400" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"></path>
          </svg>
          <input
            bind:this={searchInputRef}
            type="text"
            bind:value={searchTerm}
            {placeholder}
            class={`w-full text-[11px] pl-7 pr-2 py-1.5 rounded-md transition-colors focus:outline-none focus:ring-1 focus:ring-[#0080FF] ${
              isDarkMode 
                ? 'bg-[#060a14] border border-slate-700 text-white placeholder-slate-500' 
                : 'bg-slate-50 border border-slate-300 text-slate-800 placeholder-slate-400'
            }`}
          />
        </div>
      </div>

      <!-- LISTA DE OPCIONES CON CHECKBOXES -->
      <div
        class="p-1.5 space-y-0.5 overflow-y-auto"
        style={isMobileSheet ? `max-height:${mobileListMaxHeight}px;` : undefined}
        class:max-h-60={!isMobileSheet}
      >
        {#if filteredItems.length === 0}
          <div class="p-3 text-center text-slate-400 text-[11px]">
            No se encontraron resultados
          </div>
        {:else}
          {#each filteredItems as item (item.id)}
            {@const isChecked = selected.has(item.id)}
            <label
              class={`flex items-center justify-between gap-2 px-2.5 py-2 sm:py-1.5 rounded-md cursor-pointer transition-colors select-none text-[11px] ${
                isChecked
                  ? mode === 'include'
                    ? isDarkMode
                      ? 'bg-[#0080FF]/18 text-white font-medium border border-[#0080FF]/40'
                      : 'bg-blue-50 text-[#0080FF] font-semibold border border-blue-300'
                    : isDarkMode
                      ? 'bg-rose-950/40 text-rose-300 line-through decoration-rose-500/70 border border-rose-600/30'
                      : 'bg-rose-50 text-rose-700 line-through decoration-rose-500/70 border border-rose-300'
                  : isDarkMode 
                    ? 'hover:bg-slate-800/60 text-slate-300 border border-transparent' 
                    : 'hover:bg-slate-100 text-slate-700 border border-transparent'
              }`}
            >
              <div class="flex items-center gap-2 min-w-0">
                <input
                  type="checkbox"
                  checked={isChecked}
                  onchange={() => toggleItem(item.id)}
                  class={`rounded cursor-pointer ${
                    mode === 'include' ? 'accent-[#0080FF]' : 'accent-rose-600'
                  }`}
                />

                <!-- BADGE O PUNTO DE COLOR OPCIONAL -->
                {#if item.color}
                  {#if item.color.startsWith('#')}
                    <span 
                      class="w-2.5 h-2.5 rounded-full flex-shrink-0" 
                      style={`background-color: ${sanitizeHexColor(item.color, '#0080FF')}`}
                    ></span>
                  {:else}
                    <span class={`w-2.5 h-2.5 rounded-full flex-shrink-0 ${item.color}`}></span>
                  {/if}
                {/if}

                <span class="truncate">{item.label}</span>
              </div>

              {#if item.sublabel}
                {#if item.sublabelVariant === 'pill'}
                  <span
                    class={`px-2 py-0.5 rounded-full text-[10px] font-bold tabular-nums leading-none flex-shrink-0 border ${getSublabelPillClasses(item.sublabelTone, isDarkMode)}`}
                  >
                    {item.sublabel}
                  </span>
                {:else}
                  <span class="text-[10px] text-slate-400 flex-shrink-0 font-mono">
                    {item.sublabel}
                  </span>
                {/if}
              {/if}
            </label>
          {/each}
        {/if}
      </div>

      <!-- FOOTER INDICADOR -->
      <div class={`px-2.5 py-1 text-[10px] flex items-center justify-between border-t ${
        isDarkMode ? 'border-slate-800/80 bg-[#060a14]/60 text-slate-400' : 'border-slate-200 bg-slate-50 text-slate-500'
      }`}>
        <span>{selected.size} de {items.length} seleccionados</span>
        <span class={`font-semibold ${mode === 'include' ? 'text-[#0080FF]' : 'text-rose-400'}`}>
          Modo: {mode === 'include' ? 'Incluir (+)' : 'Excluir (-)'}
        </span>
      </div>
    </div>
  {/if}
</div>
