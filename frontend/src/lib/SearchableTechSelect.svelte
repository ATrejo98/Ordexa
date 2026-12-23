<script lang="ts">
  import { onMount, tick } from 'svelte';

  export interface TechSelectItem {
    id: string;
    full_name: string;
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
    return items.filter((t) => normalizeText(t.full_name).includes(term));
  });

  function updateMenuPosition() {
    if (!triggerRef) return;
    const rect = triggerRef.getBoundingClientRect();
    const menuWidth = Math.min(window.innerWidth - 16, Math.max(rect.width, 250));
    const maxLeft = Math.max(8, window.innerWidth - menuWidth - 12);
    const left = Math.max(8, Math.min(rect.left, maxLeft));
    const spaceBelow = window.innerHeight - rect.bottom;
    const openUpward = spaceBelow < 250 && rect.top > spaceBelow;

    if (openUpward) {
      const bottom = window.innerHeight - rect.top + 4;
      menuStyle = `position:fixed; left:${left}px; bottom:${bottom}px; width:${menuWidth}px; z-index:9999;`;
    } else {
      const top = rect.bottom + 4;
      menuStyle = `position:fixed; left:${left}px; top:${top}px; width:${menuWidth}px; z-index:9999;`;
    }
  }

  async function toggleOpen(e: MouseEvent) {
    e.stopPropagation();
    if (disabled) return;
    if (!isOpen) {
      updateMenuPosition();
      searchTerm = '';
      highlightedIndex = 0;
      isOpen = true;
      window.dispatchEvent(new CustomEvent('searchable-tech-select-opened', { detail: instanceId }));
      await tick();
      searchInputRef?.focus();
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

  function handleDocumentMouseDown(e: MouseEvent) {
    if (!isOpen) return;
    const target = e.target as Node;
    if (triggerRef?.contains(target) || menuRef?.contains(target)) return;
    closeMenu();
  }

  function handleWindowScroll(e: Event) {
    if (!isOpen) return;
    const target = e.target as Node | null;
    if (target && menuRef?.contains(target)) return;
    closeMenu();
  }

  onMount(() => {
    document.addEventListener('mousedown', handleDocumentMouseDown);
    window.addEventListener('searchable-tech-select-opened', handleOtherOpened);
    window.addEventListener('scroll', handleWindowScroll, true);
    window.addEventListener('resize', closeMenu);
    return () => {
      document.removeEventListener('mousedown', handleDocumentMouseDown);
      window.removeEventListener('searchable-tech-select-opened', handleOtherOpened);
      window.removeEventListener('scroll', handleWindowScroll, true);
      window.removeEventListener('resize', closeMenu);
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
  title={selectedItem ? selectedItem.full_name : emptyLabel}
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
  <span class="truncate">{selectedItem ? selectedItem.full_name : emptyLabel}</span>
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
    bind:this={menuRef}
    style={menuStyle}
    role="listbox"
    tabindex="-1"
    class={`rounded-lg shadow-lg border overflow-hidden text-xs ${
      isDarkMode
        ? 'bg-[#0d1424] border-slate-700 text-slate-200 shadow-black/50'
        : 'bg-white border-slate-300 text-slate-800 shadow-slate-900/10'
    }`}
  >
    <div class={`p-2 border-b ${isDarkMode ? 'border-slate-800 bg-[#060a14]' : 'border-slate-200 bg-slate-50'}`}>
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

    <div class="max-h-56 overflow-y-auto p-1 space-y-0.5">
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
            <span class="truncate">{tech.full_name}</span>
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
