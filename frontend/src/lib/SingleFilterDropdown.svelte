<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { sanitizeHexColor } from './filterUtils';
  import {
    computeFloatingMenuLayout,
    portalToBody,
    readViewportMetrics,
  } from './floatingMenu';

  export interface SingleFilterOption {
    id: string;
    label: string;
    optionLabel?: string;
    sublabel?: string;
    description?: string;
    dotColor?: string;
  }

  let {
    label,
    items = [],
    value = $bindable(''),
    defaultId = '',
    activeVariant = 'brand',
    hasAttention = false,
    isDarkMode = true,
    align = 'left',
    title = '',
    dropdownWidthClass = 'w-60',
    triggerClass = '',
    testId = undefined,
    onchange,
  }: {
    label: string;
    items: SingleFilterOption[];
    value: string;
    defaultId?: string;
    activeVariant?: 'brand' | 'amber';
    hasAttention?: boolean;
    isDarkMode?: boolean;
    align?: 'left' | 'right';
    title?: string;
    dropdownWidthClass?: string;
    triggerClass?: string;
    testId?: string;
    onchange?: () => void;
  } = $props();

  let isOpen = $state(false);
  let dropdownRef = $state<HTMLDivElement | null>(null);
  let menuRef = $state<HTMLDivElement | null>(null);
  let isMobileViewport = $state(false);
  let mobileMenuStyle = $state('');
  const instanceId = Math.random().toString(36).slice(2);

  let selectedItem = $derived(items.find((item) => item.id === value) ?? items[0] ?? null);
  let isActive = $derived(value !== defaultId && value !== '');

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
    const mobile = viewport.width < 640;
    isMobileViewport = mobile;
    if (!mobile || !dropdownRef) {
      mobileMenuStyle = '';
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
      { minWidth: 200, maxPanelHeight: 256, hasSearch: false, preferredMinSpaceBelow: 160 }
    );
    mobileMenuStyle = layout.style;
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
      updateMobilePosition();
      isOpen = true;
      window.dispatchEvent(new CustomEvent('smart-filter-opened', { detail: instanceId }));
      await tick();
      updateMobilePosition();
    } else {
      isOpen = false;
    }
  }

  function selectOption(id: string) {
    const changed = value !== id;
    value = id;
    isOpen = false;
    if (changed) {
      onchange?.();
    }
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' && isOpen) {
      isOpen = false;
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
      isOpen = false;
    }
  }

  function handleViewportChange() {
    if (!isOpen) return;
    updateMobilePosition();
  }

  onMount(() => {
    document.addEventListener('click', handleClickOutside);
    document.addEventListener('keydown', handleKeydown);
    window.addEventListener('smart-filter-opened', handleDropdownOpened);
    window.addEventListener('resize', handleViewportChange);
    window.addEventListener('scroll', handleViewportChange, true);
    return () => {
      document.removeEventListener('click', handleClickOutside);
      document.removeEventListener('keydown', handleKeydown);
      window.removeEventListener('smart-filter-opened', handleDropdownOpened);
      window.removeEventListener('resize', handleViewportChange);
      window.removeEventListener('scroll', handleViewportChange, true);
    };
  });
</script>

<div class="relative inline-block max-w-full text-left" bind:this={dropdownRef}>
  <button
    type="button"
    data-testid={testId}
    onclick={toggleDropdown}
    aria-expanded={isOpen}
    aria-haspopup="listbox"
    {title}
    class={`${triggerClass || 'px-3 py-2 sm:py-1.5'} rounded-full text-xs font-medium border transition-colors flex items-center gap-1.5 max-w-full select-none cursor-pointer ${
      isActive
        ? activeVariant === 'amber'
          ? isDarkMode
            ? 'border-amber-500/50 bg-amber-500/15 text-amber-300 font-semibold'
            : 'border-amber-400 bg-amber-50 text-amber-800 font-semibold'
          : 'border-[#0080FF]/50 bg-[#0080FF]/12 text-[#0080FF] font-semibold'
        : hasAttention
          ? isDarkMode
            ? 'border-amber-500/35 bg-amber-500/8 text-amber-300 hover:border-amber-400'
            : 'border-amber-300 bg-amber-50/70 text-amber-800 hover:border-amber-400'
          : isOpen
            ? isDarkMode
              ? 'border-white/20 bg-white/10 text-white'
              : 'border-slate-300 bg-slate-100 text-slate-900'
            : isDarkMode
              ? 'border-white/[0.08] bg-white/[0.04] text-slate-300 hover:border-white/[0.18] hover:text-white'
              : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50'
    }`}
  >
    <div class="flex items-center gap-1.5 min-w-0 truncate">
      <span class={`font-normal shrink-0 ${hasAttention && !isActive ? 'opacity-80' : 'text-slate-400'}`}>{label}:</span>
      {#if selectedItem?.dotColor}
        <span
          class="w-2 h-2 rounded-full flex-shrink-0"
          style={`background-color: ${sanitizeHexColor(selectedItem.dotColor, '#0080FF')};`}
        ></span>
      {/if}
      <span class="truncate max-w-[160px] sm:max-w-[200px]">{selectedItem ? selectedItem.label : value}</span>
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

  {#if isOpen}
    <div
      bind:this={menuRef}
      use:portalOnMobile={isMobileViewport}
      role="listbox"
      style={isMobileViewport ? mobileMenuStyle : undefined}
      class={`${isMobileViewport ? 'overflow-y-auto rounded-lg shadow-xl border text-xs py-1' : `absolute ${align === 'right' ? 'right-0' : 'left-0'} mt-1.5 ${dropdownWidthClass} max-w-[calc(100vw-1.5rem)] max-h-64 overflow-y-auto rounded-lg shadow-lg border z-50 text-xs py-1`} ${
        isDarkMode
          ? 'bg-[#0d1424] border-slate-700 text-slate-200 shadow-black/50'
          : 'bg-white border-slate-300 text-slate-800 shadow-slate-900/10'
      }`}
    >
      {#each items as item (item.id)}
        {@const isSelected = item.id === value}
        <button
          type="button"
          onclick={() => selectOption(item.id)}
          class={`w-full text-left px-3 py-2 sm:py-1.5 text-[11px] flex items-center justify-between gap-2 transition-colors cursor-pointer ${
            isSelected
              ? activeVariant === 'amber' && item.id !== defaultId
                ? isDarkMode
                  ? 'bg-amber-500/15 text-amber-300 font-semibold'
                  : 'bg-amber-50 text-amber-800 font-semibold'
                : 'bg-[#0080FF]/12 text-[#0080FF] font-semibold'
              : isDarkMode
                ? 'text-slate-300 hover:bg-slate-800/80 hover:text-white'
                : 'text-slate-700 hover:bg-slate-100 hover:text-slate-900'
          }`}
        >
          <div class="flex items-center gap-2 min-w-0">
            {#if item.dotColor}
              <span
                class="w-2 h-2 rounded-full flex-shrink-0"
                style={`background-color: ${sanitizeHexColor(item.dotColor, '#0080FF')};`}
              ></span>
            {/if}
            <div class="flex flex-col min-w-0">
              <span class="truncate">{item.optionLabel ?? item.label}</span>
              {#if item.description}
                <span class="text-[10px] text-slate-400 truncate">{item.description}</span>
              {/if}
            </div>
          </div>
          <div class="flex items-center gap-1.5 flex-shrink-0">
            {#if item.sublabel}
              <span class="text-[10px] font-mono tabular-nums text-slate-400">{item.sublabel}</span>
            {/if}
            {#if isSelected}
              <svg class={`w-3.5 h-3.5 flex-shrink-0 ${activeVariant === 'amber' && item.id !== defaultId ? 'text-amber-400' : 'text-[#0080FF]'}`} fill="none" stroke="currentColor" viewBox="0 0 24 24">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5" d="M5 13l4 4L19 7"></path>
              </svg>
            {/if}
          </div>
        </button>
      {/each}
    </div>
  {/if}
</div>
