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
  } from '../floatingMenu';
  import { sanitizeHexColor } from '../filterUtils';

  export interface OrdexaSelectOption {
    value: string;
    label: string;
    badge?: string;
    dotColor?: string;
    disabled?: boolean;
  }

  let {
    id = undefined,
    testId = undefined,
    ariaLabel = undefined,
    title = undefined,
    options = [],
    value = $bindable(''),
    placeholder = 'Seleccionar...',
    disabled = false,
    isDarkMode = true,
    searchable = false,
    searchPlaceholder = 'Buscar opción...',
    size = 'md',
    minMenuWidth = 220,
    commitOnSelect = true,
    triggerClass = '',
    onchange,
  }: {
    id?: string;
    testId?: string;
    ariaLabel?: string;
    title?: string;
    options: OrdexaSelectOption[];
    value?: string;
    placeholder?: string;
    disabled?: boolean;
    isDarkMode?: boolean;
    searchable?: boolean;
    searchPlaceholder?: string;
    size?: 'xs' | 'sm' | 'md';
    minMenuWidth?: number;
    commitOnSelect?: boolean;
    triggerClass?: string;
    onchange?: (newValue: string) => void;
  } = $props();

  let isOpen = $state(false);
  let searchTerm = $state('');
  let highlightedIndex = $state(0);
  let triggerRef = $state<HTMLButtonElement | null>(null);
  let menuRef = $state<HTMLDivElement | null>(null);
  let searchInputRef = $state<HTMLInputElement | null>(null);
  let menuStyle = $state('');
  let listMaxHeight = $state(240);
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

  let selectedOption = $derived(options.find((opt) => opt.value === value) ?? null);
  let effectiveSearchable = $derived(searchable || options.length >= 10);

  let filteredOptions = $derived.by(() => {
    const term = normalizeText(searchTerm);
    if (!term) return options;
    return options.filter(
      (opt) =>
        normalizeText(opt.label).includes(term) ||
        (opt.badge ? normalizeText(opt.badge).includes(term) : false)
    );
  });

  function updateMenuPosition() {
    if (!triggerRef) return;
    const rect = triggerRef.getBoundingClientRect();
    const vp = readViewportMetrics();
    const layout = computeFloatingMenuLayout(rect, vp, {
      minWidth: minMenuWidth,
      maxPanelHeight: 310,
      hasSearch: effectiveSearchable,
      preferredMinSpaceBelow: effectiveSearchable ? 210 : 165,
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
      searchTerm = '';
      const activeIdx = options.findIndex((o) => o.value === value && !o.disabled);
      highlightedIndex = activeIdx >= 0 ? activeIdx : 0;
      updateMenuPosition();
      isOpen = true;
      window.dispatchEvent(new CustomEvent(FLOATING_SELECT_OPEN_EVENT, { detail: instanceId }));
      await tick();
      if (effectiveSearchable && !isCoarsePointerDevice()) {
        searchInputRef?.focus();
      }
    } else {
      isOpen = false;
    }
  }

  function closeMenu() {
    isOpen = false;
  }

  function selectOption(opt: OrdexaSelectOption, e?: MouseEvent) {
    e?.stopPropagation();
    if (opt.disabled) return;
    isOpen = false;
    searchTerm = '';
    const changed = opt.value !== value;
    if (commitOnSelect) {
      value = opt.value;
    }
    if (changed || !commitOnSelect) {
      onchange?.(opt.value);
    }
  }

  function handleMenuKeydown(e: KeyboardEvent) {
    if (!isOpen) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      closeMenu();
      triggerRef?.focus();
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (filteredOptions.length > 0) {
        highlightedIndex = (highlightedIndex + 1) % filteredOptions.length;
      }
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      if (filteredOptions.length > 0) {
        highlightedIndex = (highlightedIndex - 1 + filteredOptions.length) % filteredOptions.length;
      }
    } else if (e.key === 'Enter') {
      e.preventDefault();
      const target = filteredOptions[highlightedIndex];
      if (target && !target.disabled) {
        selectOption(target);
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
    const isCoarse = isCoarsePointerDevice();
    if (
      shouldIgnoreScrollClose({
        isWithinMenu,
        openedAgoMs: Date.now() - openedAtMs,
        searchFocused,
        isCoarsePointer: isCoarse,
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
    document.addEventListener('keydown', handleMenuKeydown);
    window.addEventListener(FLOATING_SELECT_OPEN_EVENT, handleOtherOpened);
    window.addEventListener('searchable-tech-select-opened', handleOtherOpened);
    window.addEventListener('smart-filter-opened', handleOtherOpened);
    window.addEventListener('scroll', handleWindowScroll, true);
    window.addEventListener('resize', handleViewportResize);
    window.visualViewport?.addEventListener('resize', handleViewportResize);
    window.visualViewport?.addEventListener('scroll', updateMenuPosition);
    return () => {
      document.removeEventListener('pointerdown', handleDocumentPointerDown);
      document.removeEventListener('keydown', handleMenuKeydown);
      window.removeEventListener(FLOATING_SELECT_OPEN_EVENT, handleOtherOpened);
      window.removeEventListener('searchable-tech-select-opened', handleOtherOpened);
      window.removeEventListener('smart-filter-opened', handleOtherOpened);
      window.removeEventListener('scroll', handleWindowScroll, true);
      window.removeEventListener('resize', handleViewportResize);
      window.visualViewport?.removeEventListener('resize', handleViewportResize);
      window.visualViewport?.removeEventListener('scroll', updateMenuPosition);
    };
  });

  $effect(() => {
    if (highlightedIndex >= filteredOptions.length) {
      highlightedIndex = 0;
    }
  });

  let sizeClasses = $derived(
    size === 'xs'
      ? 'px-2 py-1 text-[10px] rounded-md'
      : size === 'sm'
        ? 'px-2.5 py-1.5 text-[11px] rounded-lg'
        : 'px-2.5 py-1.5 text-xs rounded-lg'
  );
</script>

<button
  {id}
  data-testid={testId}
  type="button"
  bind:this={triggerRef}
  onclick={toggleOpen}
  {disabled}
  aria-label={ariaLabel}
  aria-expanded={isOpen}
  aria-haspopup="listbox"
  title={title ?? (selectedOption ? selectedOption.label : placeholder)}
  class={`w-full border flex items-center justify-between gap-2 transition-colors cursor-pointer text-left min-w-0 ${sizeClasses} ${
    isDarkMode
      ? 'bg-[#060a14] border-slate-700 text-white hover:border-slate-500'
      : 'bg-slate-50 border-slate-300 text-slate-900 hover:border-slate-400'
  } ${isOpen ? 'border-[#0080FF] ring-1 ring-[#0080FF]' : ''} disabled:opacity-55 disabled:cursor-not-allowed ${triggerClass}`}
>
  <span class="flex items-center gap-1.5 min-w-0 flex-1">
    {#if selectedOption?.dotColor}
      <span
        class="w-1.5 h-1.5 rounded-full shrink-0"
        style={`background-color: ${sanitizeHexColor(selectedOption.dotColor, '#64748b')};`}
      ></span>
    {/if}
    <span class={`truncate ${selectedOption ? '' : 'text-slate-400'}`}>
      {selectedOption ? selectedOption.label : placeholder}
    </span>
  </span>
  <svg
    class={`w-3.5 h-3.5 shrink-0 text-slate-400 transition-transform duration-150 ${
      isOpen ? 'rotate-180 text-[#0080FF]' : ''
    }`}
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
    {#if effectiveSearchable}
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
            placeholder={searchPlaceholder}
            class={`w-full text-[11px] pl-7 pr-6 py-1.5 rounded-md border focus:outline-none focus:ring-1 focus:ring-[#0080FF] ${
              isDarkMode
                ? 'bg-[#0d1424] border-slate-700 text-white placeholder-slate-500 focus:border-[#0080FF]'
                : 'bg-white border-slate-300 text-slate-800 placeholder-slate-400 focus:border-[#0080FF]'
            }`}
          />
          {#if searchTerm}
            <button
              type="button"
              onclick={() => {
                searchTerm = '';
                searchInputRef?.focus();
              }}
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
    {/if}

    <div
      style={`max-height:${listMaxHeight}px; overscroll-behavior:contain;`}
      class="overflow-y-auto p-1 space-y-0.5"
    >
      {#if filteredOptions.length === 0}
        <div class="px-3 py-3 text-center text-[11px] text-slate-400">
          Sin coincidencias
        </div>
      {:else}
        {#each filteredOptions as opt, idx (opt.value + '::' + idx)}
          {@const isSelected = opt.value === value}
          <button
            type="button"
            disabled={opt.disabled}
            onclick={(e) => selectOption(opt, e)}
            onmouseenter={() => {
              highlightedIndex = idx;
            }}
            class={`w-full text-left px-2.5 py-2 rounded-lg text-xs flex items-center justify-between gap-2 transition-colors cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed ${
              isSelected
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
            <span class="flex items-center gap-2 min-w-0 flex-1">
              {#if opt.dotColor}
                <span
                  class="w-2 h-2 rounded-full shrink-0"
                  style={`background-color: ${sanitizeHexColor(opt.dotColor, '#64748b')};`}
                ></span>
              {/if}
              <span class="truncate">{opt.label}</span>
            </span>
            <span class="flex items-center gap-1.5 shrink-0">
              {#if opt.badge}
                <span class={`text-[10px] font-mono ${isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                  {opt.badge}
                </span>
              {/if}
              {#if isSelected}
                <svg class="w-3.5 h-3.5 text-[#0080FF] shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5" d="M5 13l4 4L19 7" />
                </svg>
              {/if}
            </span>
          </button>
        {/each}
      {/if}
    </div>
  </div>
{/if}
