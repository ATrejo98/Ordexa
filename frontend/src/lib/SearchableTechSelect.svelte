<script lang="ts">
  import { onMount, tick } from 'svelte';
  import {
    computeFloatingMenuLayout,
    FLOATING_SELECT_OPEN_EVENT,
    isCoarsePointerDevice,
    isWidthStableResize,
    portalToBody,
    readViewportMetrics,
    shouldIgnoreScrollClose,
  } from './floatingMenu';

  export type TechPillTone = 'emerald' | 'violet' | 'sky' | 'amber' | 'slate';

  export interface TechSelectBadge {
    label: string;
    tone?: TechPillTone;
    title?: string;
  }

  export interface TechSelectItem {
    id: string;
    full_name: string;
    search_text?: string;
    badges?: TechSelectBadge[];
  }

  function getBadgeClasses(tone: TechPillTone | undefined, dark: boolean): string {
    switch (tone) {
      case 'emerald':
        return dark
          ? 'bg-emerald-500/10 text-emerald-300/95 border-emerald-500/25'
          : 'bg-emerald-50 text-emerald-700 border-emerald-200/90';
      case 'violet':
        return dark
          ? 'bg-violet-500/12 text-violet-300/95 border-violet-500/30'
          : 'bg-violet-50 text-violet-700 border-violet-200/90';
      case 'sky':
        return dark
          ? 'bg-sky-500/10 text-sky-300/95 border-sky-500/25'
          : 'bg-sky-50 text-sky-700 border-sky-200/90';
      case 'amber':
        return dark
          ? 'bg-amber-500/10 text-amber-300/95 border-amber-500/25'
          : 'bg-amber-50 text-amber-700 border-amber-200/90';
      case 'slate':
      default:
        return dark
          ? 'bg-slate-800/80 text-slate-300 border-slate-700/80'
          : 'bg-slate-100 text-slate-600 border-slate-200/90';
    }
  }

  let {
    id = undefined,
    items = [],
    value = $bindable(''),
    onchange,
    emptyLabel = '-- Sin Asignar --',
    allowClear = true,
    placeholder = 'Buscar técnico...',
    variant = 'table',
    isDarkMode = true,
    disabled = false,
    commitOnSelect = true,
  }: {
    id?: string;
    items: TechSelectItem[];
    value?: string;
    onchange?: (newTechId: string) => void;
    emptyLabel?: string;
    allowClear?: boolean;
    placeholder?: string;
    variant?: 'table' | 'modal' | 'compact';
    isDarkMode?: boolean;
    disabled?: boolean;
    commitOnSelect?: boolean;
  } = $props();

  let isOpen = $state(false);
  let searchTerm = $state('');
  let highlightedIndex = $state(0);
  let triggerRef = $state<HTMLButtonElement | null>(null);
  let menuRef = $state<HTMLDivElement | null>(null);
  let searchInputRef = $state<HTMLInputElement | null>(null);
  let menuStyle = $state('');
  let listMaxHeight = $state(224);
  let openedAtMs = 0;
  let lastViewportWidth = 0;
  const instanceId = Math.random().toString(36).slice(2);

  function normalizeText(str: string): string {
    return str
      .normalize('NFD')
      .replace(/[\u0300-\u036f]/g, '')
      .toLowerCase()
      .trim();
  }

  let selectedItem = $derived(items.find((t) => t.id === value) || null);

  let filteredItems = $derived.by(() => {
    const term = normalizeText(searchTerm);
    if (!term) return items;
    const tokens = term.split(/\s+/).filter(Boolean);
    return items.filter((t) => {
      const haystack = normalizeText(
        `${t.full_name} ${t.search_text || ''} ${(t.badges || []).map((b) => b.label).join(' ')}`
      );
      return tokens.every((tok) => haystack.includes(tok));
    });
  });

  let hasAnyBadges = $derived(items.some((t) => Boolean(t.badges && t.badges.length > 0)));

  function updateMenuPosition() {
    if (!triggerRef) return;
    const rect = triggerRef.getBoundingClientRect();
    const vp = readViewportMetrics();
    const layout = computeFloatingMenuLayout(rect, vp, {
      minWidth: hasAnyBadges ? 360 : 250,
      maxPanelHeight: 300,
      hasSearch: true,
      preferredMinSpaceBelow: 220,
    });
    menuStyle = layout.style;
    listMaxHeight = layout.listMaxHeight;
  }

  async function toggleOpen(e: MouseEvent) {
    e.stopPropagation();
    if (disabled) return;
    if (!isOpen) {
      openedAtMs = Date.now();
      lastViewportWidth = typeof window !== 'undefined' ? window.innerWidth : 0;
      updateMenuPosition();
      searchTerm = '';
      highlightedIndex = 0;
      isOpen = true;
      window.dispatchEvent(new CustomEvent('searchable-tech-select-opened', { detail: instanceId }));
      window.dispatchEvent(new CustomEvent(FLOATING_SELECT_OPEN_EVENT, { detail: instanceId }));
      await tick();
      // En dispositivos táctiles no forzamos apertura automática del teclado para evitar reacomodos bruscos;
      // el usuario puede tocar "Buscar..." cuando quiera filtrar escribiendo.
      if (!isCoarsePointerDevice()) {
        searchInputRef?.focus();
      }
    } else {
      isOpen = false;
    }
  }

  function closeMenu() {
    isOpen = false;
  }

  function choose(newVal: string, e?: MouseEvent) {
    e?.stopPropagation();
    isOpen = false;
    searchTerm = '';
    if (newVal !== value) {
      if (commitOnSelect) {
        value = newVal;
      }
      onchange?.(newVal);
    }
  }

  function handleSearchKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      closeMenu();
      triggerRef?.focus();
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (filteredItems.length > 0) {
        highlightedIndex = (highlightedIndex + 1) % filteredItems.length;
      }
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      if (filteredItems.length > 0) {
        highlightedIndex = (highlightedIndex - 1 + filteredItems.length) % filteredItems.length;
      }
    } else if (e.key === 'Enter') {
      e.preventDefault();
      const target = filteredItems[highlightedIndex];
      if (target) {
        choose(target.id);
      } else if (allowClear && !searchTerm.trim()) {
        choose('');
      }
    }
  }

  function handleOtherOpened(e: Event) {
    const custom = e as CustomEvent<string>;
    if (custom.detail !== instanceId && isOpen) {
      isOpen = false;
    }
  }

  function handleDocumentPointerDown(e: PointerEvent) {
    if (!isOpen) return;
    const target = e.target as Node | null;
    if (target && (triggerRef?.contains(target) || menuRef?.contains(target))) return;
    closeMenu();
  }

  function handleWindowScroll(e: Event) {
    if (!isOpen) return;
    const target = e.target as Node | null;
    const isWithinMenu = Boolean(target && menuRef?.contains(target));
    if (isWithinMenu) return;

    const searchFocused = Boolean(
      typeof document !== 'undefined' &&
      searchInputRef &&
      document.activeElement === searchInputRef
    );
    if (
      shouldIgnoreScrollClose({
        isWithinMenu,
        openedAgoMs: Date.now() - openedAtMs,
        searchFocused,
        isCoarsePointer: isCoarsePointerDevice(),
      })
    ) {
      updateMenuPosition();
      return;
    }
    closeMenu();
  }

  function handleViewportResize() {
    if (!isOpen) return;
    const nextW = typeof window !== 'undefined' ? window.innerWidth : lastViewportWidth;
    if (isWidthStableResize(lastViewportWidth, nextW)) {
      updateMenuPosition();
      return;
    }
    lastViewportWidth = nextW;
    closeMenu();
  }

  function handleSearchFocus() {
    openedAtMs = Date.now();
    window.setTimeout(() => {
      if (isOpen) updateMenuPosition();
    }, 120);
    window.setTimeout(() => {
      if (isOpen) updateMenuPosition();
    }, 320);
  }

  onMount(() => {
    document.addEventListener('pointerdown', handleDocumentPointerDown);
    window.addEventListener('searchable-tech-select-opened', handleOtherOpened);
    window.addEventListener(FLOATING_SELECT_OPEN_EVENT, handleOtherOpened);
    window.addEventListener('smart-filter-opened', handleOtherOpened);
    window.addEventListener('scroll', handleWindowScroll, true);
    window.addEventListener('resize', handleViewportResize);
    window.visualViewport?.addEventListener('resize', handleViewportResize);
    window.visualViewport?.addEventListener('scroll', updateMenuPosition);
    return () => {
      document.removeEventListener('pointerdown', handleDocumentPointerDown);
      window.removeEventListener('searchable-tech-select-opened', handleOtherOpened);
      window.removeEventListener(FLOATING_SELECT_OPEN_EVENT, handleOtherOpened);
      window.removeEventListener('smart-filter-opened', handleOtherOpened);
      window.removeEventListener('scroll', handleWindowScroll, true);
      window.removeEventListener('resize', handleViewportResize);
      window.visualViewport?.removeEventListener('resize', handleViewportResize);
      window.visualViewport?.removeEventListener('scroll', updateMenuPosition);
    };
  });

  $effect(() => {
    if (highlightedIndex >= filteredItems.length) {
      highlightedIndex = 0;
    }
  });
</script>

<button
  {id}
  type="button"
  bind:this={triggerRef}
  onclick={toggleOpen}
  {disabled}
  aria-expanded={isOpen}
  aria-haspopup="listbox"
  title={selectedItem
    ? [selectedItem.full_name, ...(selectedItem.badges?.map((b) => b.title || b.label) ?? [])].join(' · ')
    : emptyLabel}
  class={variant === 'modal'
    ? `w-full border rounded-md px-3 py-2 text-xs flex items-center justify-between gap-2 transition-colors cursor-pointer text-left ${
        isDarkMode ? 'bg-slate-900' : 'bg-white'
      } ${
        isOpen
          ? 'border-[#0080FF] ring-1 ring-[#0080FF]'
          : isDarkMode ? 'border-slate-700 hover:border-slate-500' : 'border-slate-300 hover:border-slate-400'
      } ${selectedItem ? (isDarkMode ? 'text-white font-semibold' : 'text-slate-900 font-semibold') : 'text-slate-400'} disabled:opacity-50 disabled:cursor-not-allowed`
    : variant === 'compact'
      ? `w-full p-1.5 rounded border text-xs flex items-center justify-between gap-1.5 transition-colors cursor-pointer text-left ${
          isDarkMode
            ? 'bg-[#060a14] border-slate-700 text-white hover:border-slate-500'
            : 'bg-white border-slate-300 text-slate-800 hover:border-slate-400'
        } disabled:opacity-50 disabled:cursor-not-allowed`
      : `w-full min-w-[165px] max-w-[205px] text-xs font-medium px-3 py-1 rounded-full border flex items-center justify-between gap-1.5 transition-colors cursor-pointer text-left ${
          value
            ? 'bg-[#0080FF]/12 border-[#0080FF]/40 text-[#0080FF] font-semibold'
            : isDarkMode
              ? 'bg-white/[0.04] border-white/[0.1] text-slate-300 hover:border-white/[0.22] hover:text-white'
              : 'bg-white border-slate-200 text-slate-600 hover:border-slate-300 hover:bg-slate-50'
        } disabled:opacity-50 disabled:cursor-not-allowed`}
>
  <span class="flex items-center justify-between gap-1.5 min-w-0 flex-1">
    <span class="truncate">{selectedItem ? selectedItem.full_name : emptyLabel}</span>
    {#if selectedItem?.badges && selectedItem.badges.length > 0}
      <span class="inline-flex items-center gap-1 shrink-0 min-w-0">
        {#each selectedItem.badges as badge, bIdx (badge.label + '::' + bIdx)}
          <span
            title={badge.title || badge.label}
            class={`inline-flex items-center px-1.5 py-[1px] rounded-full text-[9.5px] font-semibold border leading-tight truncate ${
              badge.tone === 'slate' ? 'max-w-[78px] sm:max-w-[115px]' : 'shrink-0'
            } ${getBadgeClasses(badge.tone, isDarkMode)}`}
          >
            {badge.label}
          </span>
        {/each}
      </span>
    {/if}
  </span>
  <svg
    class={`w-3.5 h-3.5 flex-shrink-0 transition-transform duration-150 ${isOpen ? 'rotate-180 text-[#0080FF]' : 'opacity-70'}`}
    fill="none"
    stroke="currentColor"
    viewBox="0 0 24 24"
  >
    <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 9l-7 7-7-7" />
  </svg>
</button>

{#if isOpen}
  <div
    use:portalToBody
    bind:this={menuRef}
    style={menuStyle}
    role="listbox"
    tabindex="-1"
    class={`rounded-xl shadow-xl border overflow-hidden flex flex-col text-xs ${
      isDarkMode
        ? 'bg-[#0d1424] border-slate-700 text-slate-200 shadow-black/60'
        : 'bg-white border-slate-300 text-slate-800 shadow-slate-900/15'
    }`}
  >
    <div class={`p-2 border-b shrink-0 ${isDarkMode ? 'border-slate-800 bg-[#060a14]' : 'border-slate-200 bg-slate-50'}`}>
      <div class="relative">
        <svg
          class="w-3.5 h-3.5 text-slate-400 absolute left-2.5 top-2 pointer-events-none"
          fill="none"
          stroke="currentColor"
          viewBox="0 0 24 24"
        >
          <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z" />
        </svg>
        <input
          type="text"
          bind:this={searchInputRef}
          bind:value={searchTerm}
          onfocus={handleSearchFocus}
          onkeydown={handleSearchKeydown}
          {placeholder}
          class={`w-full text-[11px] pl-7 pr-6 py-1.5 rounded-md border focus:outline-none focus:ring-1 focus:ring-[#0080FF] ${
            isDarkMode
              ? 'bg-[#0d1424] border-slate-700 text-white placeholder-slate-500 focus:border-[#0080FF]'
              : 'bg-white border-slate-300 text-slate-800 placeholder-slate-400 focus:border-[#0080FF]'
          }`}
        />
        {#if searchTerm}
          <button
            type="button"
            onclick={() => { searchTerm = ''; searchInputRef?.focus(); }}
            class="absolute right-2 top-1.5 text-slate-400 hover:text-white cursor-pointer"
            title="Limpiar búsqueda"
          >
            <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12" />
            </svg>
          </button>
        {/if}
      </div>
    </div>

    <div
      style={`max-height:${listMaxHeight}px; overscroll-behavior:contain;`}
      class="overflow-y-auto p-1 space-y-0.5"
    >
      {#if allowClear && !searchTerm.trim()}
        <button
          type="button"
          onclick={(e) => choose('', e)}
          class={`w-full text-left px-2.5 py-1.5 rounded-md text-[11px] flex items-center justify-between transition-colors cursor-pointer ${
            value === ''
              ? 'bg-[#0080FF]/18 text-[#0080FF] font-semibold'
              : isDarkMode
                ? 'text-slate-400 hover:bg-slate-800 hover:text-slate-200'
                : 'text-slate-500 hover:bg-slate-100 hover:text-slate-800'
          }`}
        >
          <span class="truncate">{emptyLabel}</span>
          {#if value === ''}
            <svg class="w-3.5 h-3.5 text-[#0080FF] flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5" d="M5 13l4 4L19 7" />
            </svg>
          {/if}
        </button>
      {/if}

      {#if filteredItems.length === 0}
        <div class="px-3 py-4 text-center text-[11px] text-slate-400">
          Sin coincidencias para "{searchTerm}"
        </div>
      {:else}
        {#each filteredItems as tech, idx (tech.id)}
          <button
            type="button"
            onclick={(e) => choose(tech.id, e)}
            onmouseenter={() => { highlightedIndex = idx; }}
            class={`w-full text-left px-2.5 py-1.5 rounded-md text-[11px] flex items-center justify-between gap-2 transition-colors cursor-pointer ${
              value === tech.id
                ? isDarkMode
                  ? 'bg-[#0080FF]/18 text-white font-semibold border border-[#0080FF]/40'
                  : 'bg-blue-50 text-[#0080FF] font-semibold border border-blue-300'
                : idx === highlightedIndex
                  ? isDarkMode
                    ? 'bg-slate-800 text-white'
                    : 'bg-slate-100 text-slate-900'
                  : isDarkMode
                    ? 'text-slate-200 hover:bg-slate-800/80'
                    : 'text-slate-700 hover:bg-slate-100'
            }`}
          >
            {#if tech.badges && tech.badges.length > 0}
              <div class="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-1 sm:gap-2 min-w-0 flex-1">
                <span class="truncate">{tech.full_name}</span>
                <span class="inline-flex flex-wrap sm:flex-nowrap items-center gap-1 shrink-0">
                  {#each tech.badges as badge, bIdx (badge.label + '::' + bIdx)}
                    <span
                      title={badge.title || badge.label}
                      class={`inline-flex items-center px-1.5 py-[1px] rounded-full text-[9.5px] font-semibold border leading-tight truncate ${
                        badge.tone === 'slate' ? 'max-w-[130px]' : 'shrink-0'
                      } ${getBadgeClasses(badge.tone, isDarkMode)}`}
                    >
                      {badge.label}
                    </span>
                  {/each}
                </span>
              </div>
            {:else}
              <span class="truncate">{tech.full_name}</span>
            {/if}
            {#if value === tech.id}
              <svg class="w-3.5 h-3.5 text-[#0080FF] flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5" d="M5 13l4 4L19 7" />
              </svg>
            {/if}
          </button>
        {/each}
      {/if}
    </div>
  </div>
{/if}
