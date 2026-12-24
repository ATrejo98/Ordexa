<script lang="ts">
  import { onMount } from 'svelte';
  import EmptyState from './components/EmptyState.svelte';
  import PaginationBar from './components/PaginationBar.svelte';
  import { fetchSystemLogs } from './api';
  import { formatDateTimeExact } from './dateFormat';
  import SmartFilterDropdown, { type FilterOption } from './SmartFilterDropdown.svelte';
  import type {
    AuthUserProfile,
    Base,
    SystemActivityLogItem,
    SystemLogsPageResponse,
  } from './types';

  interface Props {
    isDarkMode: boolean;
    currentUser: AuthUserProfile;
    bases: Base[];
    notify: (
      msg: string,
      type?: 'success' | 'error' | 'info' | 'warning',
      title?: string
    ) => void;
    onOpenOrderHistory: (log: SystemActivityLogItem) => Promise<void>;
  }

  let { isDarkMode, currentUser, bases, notify, onOpenOrderHistory }: Props = $props();

  let data = $state<SystemLogsPageResponse | null>(null);
  let loading = $state<boolean>(false);

  let selectedModule = $state<string>('ALL');
  let selectedUserIds = $state<Set<string>>(new Set());
  let userFilterMode = $state<'include' | 'exclude'>('include');
  let selectedBaseIds = $state<Set<string>>(new Set());
  let baseFilterMode = $state<'include' | 'exclude'>('include');
  let dateFrom = $state<string>('');
  let dateTo = $state<string>('');
  let searchQuery = $state<string>('');
  let currentPage = $state<number>(1);
  let pageSize = $state<number>(50);

  const MODULE_TABS: Array<{ key: string; label: string }> = [
    { key: 'ALL', label: 'Todos' },
    { key: 'ORDENES', label: 'Órdenes' },
    { key: 'IMPORTACION', label: 'Importaciones' },
    { key: 'FUERA_ENSE', label: 'Fuera de Área' },
    { key: 'MAPA', label: 'Mapa' },
    { key: 'TECNICOS', label: 'Técnicos' },
    { key: 'CHECKLISTS', label: 'Checklists' },
    { key: 'SEGURIDAD', label: 'Seguridad' },
    { key: 'GOBERNANZA', label: 'Gobernanza' },
    { key: 'SESION', label: 'Sesiones' },
  ];

  function localTodayStr(): string {
    const d = new Date();
    const y = d.getFullYear();
    const m = String(d.getMonth() + 1).padStart(2, '0');
    const day = String(d.getDate()).padStart(2, '0');
    return `${y}-${m}-${day}`;
  }

  function localDaysAgoStr(days: number): string {
    const d = new Date();
    d.setDate(d.getDate() - days);
    const y = d.getFullYear();
    const m = String(d.getMonth() + 1).padStart(2, '0');
    const day = String(d.getDate()).padStart(2, '0');
    return `${y}-${m}-${day}`;
  }

  function moduleCountFor(modKey: string): number {
    if (!data) return 0;
    if (modKey === 'ALL') {
      return data.module_counts.reduce((acc, m) => acc + Number(m.count || 0), 0);
    }
    const found = data.module_counts.find((m) => m.module === modKey);
    return found ? Number(found.count || 0) : 0;
  }

  function getModuleBadgeClass(mod: string): string {
    switch (mod) {
      case 'ORDENES':
        return 'bg-sky-500/15 text-sky-500 border-sky-500/30';
      case 'IMPORTACION':
        return 'bg-emerald-500/15 text-emerald-500 border-emerald-500/30';
      case 'FUERA_ENSE':
        return 'bg-amber-500/15 text-amber-500 border-amber-500/35';
      case 'MAPA':
        return 'bg-indigo-500/15 text-indigo-400 border-indigo-500/30';
      case 'TECNICOS':
        return 'bg-cyan-500/15 text-cyan-500 border-cyan-500/30';
      case 'CHECKLISTS':
        return 'bg-teal-500/15 text-teal-500 border-teal-500/30';
      case 'SEGURIDAD':
        return 'bg-purple-500/15 text-purple-400 border-purple-500/35';
      case 'GOBERNANZA':
        return 'bg-orange-500/15 text-orange-400 border-orange-500/30';
      case 'SESION':
        return isDarkMode
          ? 'bg-slate-800 text-slate-300 border-slate-700'
          : 'bg-slate-100 text-slate-700 border-slate-300';
      default:
        return isDarkMode
          ? 'bg-slate-800 text-slate-300 border-slate-700'
          : 'bg-slate-100 text-slate-700 border-slate-300';
    }
  }

  function getActionBadgeClass(actionType: string): string {
    if (actionType.includes('RECHAZO') || actionType.includes('ELIMINAD') || actionType.includes('VACIADO')) {
      return 'bg-rose-500/15 text-rose-400 border-rose-500/35';
    }
    if (actionType.includes('DESASIGNACION') || actionType.includes('DESCARTE')) {
      return 'bg-amber-500/15 text-amber-400 border-amber-500/35';
    }
    if (actionType.includes('PROGRAMACION') || actionType.includes('APROB') || actionType.includes('IMPORTACION')) {
      return 'bg-emerald-500/15 text-emerald-400 border-emerald-500/35';
    }
    if (actionType.includes('SOLICITUD')) {
      return 'bg-amber-500/15 text-amber-400 border-amber-500/35';
    }
    return isDarkMode
      ? 'bg-slate-800/80 text-slate-300 border-slate-700'
      : 'bg-slate-100 text-slate-700 border-slate-300';
  }

  let scopedBases = $derived.by(() => {
    if (currentUser.all_bases) return bases;
    const allowedIds = new Set(currentUser.allowed_bases.map((b) => b.id));
    return bases.filter((b) => allowedIds.has(b.id));
  });

  let actorFilterOptions = $derived<FilterOption[]>([
    { id: 'SYSTEM', label: 'Sistema / Automático', sublabel: 'Procesos automáticos' },
    ...(data?.actors || []).map((actor) => ({
      id: actor.id,
      label: actor.full_name,
      sublabel: `@${actor.username} · ${actor.events_count}`,
    })),
  ]);

  let logBaseFilterOptions = $derived<FilterOption[]>(
    scopedBases.map((b) => ({
      id: b.id,
      label: b.name,
      sublabel: b.code,
    }))
  );

  export async function reloadLogs(resetPage = false) {
    if (resetPage) currentPage = 1;
    loading = true;
    try {
      data = await fetchSystemLogs({
        module: selectedModule,
        userIds: Array.from(selectedUserIds),
        userMode: userFilterMode,
        bases: Array.from(selectedBaseIds),
        baseMode: baseFilterMode,
        dateFrom: dateFrom || undefined,
        dateTo: dateTo || undefined,
        search: searchQuery,
        page: currentPage,
        limit: pageSize,
      });
    } catch (e: any) {
      notify(e?.message || 'Error cargando los logs del sistema', 'error', 'Error en Auditoría');
    } finally {
      loading = false;
    }
  }

  function applyPreset(preset: 'TODAY' | '7D' | 'ALL') {
    if (preset === 'TODAY') {
      const t = localTodayStr();
      dateFrom = t;
      dateTo = t;
    } else if (preset === '7D') {
      dateFrom = localDaysAgoStr(6);
      dateTo = localTodayStr();
    } else {
      dateFrom = '';
      dateTo = '';
    }
    void reloadLogs(true);
  }

  onMount(() => {
    void reloadLogs(true);
  });
</script>

<div class="max-w-7xl mx-auto space-y-4">
  <!-- CABECERA SMARTOLT LOGS -->
  <div
    class={`border rounded-xl p-4 shadow-sm transition-colors ${
      isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'
    }`}
  >
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div>
        <div class="flex items-center gap-2 min-w-0">
          <div class="w-8 h-8 rounded-lg bg-[#0080FF]/15 border border-[#0080FF]/30 text-[#0080FF] flex items-center justify-center flex-shrink-0">
            <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 5H7a2 2 0 00-2 2v12a2 2 0 002 2h10a2 2 0 002-2V7a2 2 0 00-2-2h-2M9 5a2 2 0 002 2h2a2 2 0 002-2M9 5a2 2 0 012-2h2a2 2 0 012 2m-3 7h3m-3 4h3m-6-4h.01M9 16h.01" />
            </svg>
          </div>
          <div class="min-w-0">
            <h2 class={`text-sm font-bold ${isDarkMode ? 'text-white' : 'text-slate-900'}`}>
              Panel General de Logs y Auditoría por Agente
            </h2>
            <p class={`text-[11px] ${isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
              Registro inmutable cronológico de asignaciones, desasignaciones, comentarios, importaciones, solicitudes, mapa y cambios administrativos.
            </p>
          </div>
        </div>
      </div>

      <div class="flex flex-wrap items-center gap-2">
        <div class={`inline-flex rounded-full p-0.5 border text-xs ${isDarkMode ? 'bg-white/[0.03] border-white/[0.08]' : 'bg-slate-100 border-slate-200'}`}>
          <button
            type="button"
            onclick={() => applyPreset('TODAY')}
            class={`px-3 py-1 rounded-full font-semibold transition cursor-pointer ${
              dateFrom && dateFrom === dateTo && dateFrom === localTodayStr()
                ? 'bg-[#0080FF] text-white'
                : isDarkMode ? 'text-slate-300 hover:text-white' : 'text-slate-600 hover:text-slate-900'
            }`}
          >
            Hoy
          </button>
          <button
            type="button"
            onclick={() => applyPreset('7D')}
            class={`px-3 py-1 rounded-full font-semibold transition cursor-pointer ${
              dateFrom === localDaysAgoStr(6) && dateTo === localTodayStr()
                ? 'bg-[#0080FF] text-white'
                : isDarkMode ? 'text-slate-300 hover:text-white' : 'text-slate-600 hover:text-slate-900'
            }`}
          >
            7 Días
          </button>
          <button
            type="button"
            onclick={() => applyPreset('ALL')}
            class={`px-3 py-1 rounded-full font-semibold transition cursor-pointer ${
              !dateFrom && !dateTo
                ? 'bg-[#0080FF] text-white'
                : isDarkMode ? 'text-slate-300 hover:text-white' : 'text-slate-600 hover:text-slate-900'
            }`}
          >
            Todo
          </button>
        </div>

        <button
          type="button"
          onclick={() => void reloadLogs(false)}
          disabled={loading}
          class={`h-8 px-3.5 rounded-full border text-xs font-medium flex items-center gap-1.5 transition cursor-pointer ${
            isDarkMode
              ? 'border-white/[0.08] bg-white/[0.04] hover:border-white/[0.18] text-slate-200'
              : 'border-slate-200 bg-white hover:bg-slate-50 text-slate-700 shadow-xs'
          }`}
        >
          <svg class={`w-3.5 h-3.5 ${loading ? 'animate-spin text-[#0080FF]' : ''}`} fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15" />
          </svg>
          <span>Actualizar</span>
        </button>
      </div>
    </div>

    <!-- TARJETAS RESUMEN -->
    <div class="grid grid-cols-2 md:grid-cols-4 gap-2.5 mt-3">
      <div class={`p-3 rounded-xl border ${isDarkMode ? 'bg-[#060a14]/70 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
        <div class="text-[10px] font-bold uppercase tracking-wider text-slate-400">Eventos Filtrados</div>
        <div class={`text-xl font-black font-mono mt-0.5 ${isDarkMode ? 'text-white' : 'text-slate-900'}`}>
          {data?.total ?? 0}
        </div>
      </div>
      <div class={`p-3 rounded-xl border ${isDarkMode ? 'bg-[#060a14]/70 border-sky-500/30' : 'bg-sky-50/70 border-sky-200'}`}>
        <div class="text-[10px] font-bold uppercase tracking-wider text-[#0080FF]">Actividad Hoy</div>
        <div class={`text-xl font-black font-mono mt-0.5 ${isDarkMode ? 'text-white' : 'text-slate-900'}`}>
          {data?.today_count ?? 0}
        </div>
      </div>
      <div class={`p-3 rounded-xl border ${isDarkMode ? 'bg-[#060a14]/70 border-emerald-500/30' : 'bg-emerald-50/70 border-emerald-200'}`}>
        <div class="text-[10px] font-bold uppercase tracking-wider text-emerald-500">Gestiones en OTs</div>
        <div class={`text-xl font-black font-mono mt-0.5 ${isDarkMode ? 'text-white' : 'text-slate-900'}`}>
          {moduleCountFor('ORDENES') + moduleCountFor('FUERA_ENSE')}
        </div>
      </div>
      <div class={`p-3 rounded-xl border ${isDarkMode ? 'bg-[#060a14]/70 border-purple-500/30' : 'bg-purple-50/70 border-purple-200'}`}>
        <div class="text-[10px] font-bold uppercase tracking-wider text-purple-400">Agentes Activos</div>
        <div class={`text-xl font-black font-mono mt-0.5 ${isDarkMode ? 'text-white' : 'text-slate-900'}`}>
          {data?.actors?.length ?? 0}
        </div>
      </div>
    </div>

    <!-- PILLS POR MÓDULO -->
    <div class="flex flex-wrap items-center gap-1.5 mt-3 pt-3 border-t border-slate-700/20">
      {#each MODULE_TABS as tab (tab.key)}
        {@const cnt = moduleCountFor(tab.key)}
        <button
          type="button"
          onclick={() => { selectedModule = tab.key; void reloadLogs(true); }}
          class={`px-2.5 py-1 rounded-lg text-[11px] font-bold flex items-center gap-1.5 border transition cursor-pointer ${
            selectedModule === tab.key
              ? 'bg-[#0080FF] text-white border-[#0080FF] shadow-xs'
              : isDarkMode
                ? 'bg-[#060a14] border-slate-800 text-slate-300 hover:border-slate-600'
                : 'bg-slate-50 border-slate-200 text-slate-600 hover:bg-slate-100'
          }`}
        >
          <span>{tab.label}</span>
          <span
            class={`px-1.5 py-0.2 rounded-full font-mono text-[10px] ${
              selectedModule === tab.key
                ? 'bg-white/20 text-white'
                : isDarkMode ? 'bg-slate-800 text-slate-400' : 'bg-slate-200 text-slate-700'
            }`}
          >
            {cnt}
          </span>
        </button>
      {/each}
    </div>

    <!-- FILTROS DE AGENTE, BASE, FECHAS Y BÚSQUEDA (ESTILO CENTRO DE CONTROL) -->
    <form
      onsubmit={(e) => { e.preventDefault(); void reloadLogs(true); }}
      class={`mt-3 pt-3 border-t space-y-2 ${isDarkMode ? 'border-white/[0.06]' : 'border-slate-200/80'}`}
    >
      <div class="flex flex-nowrap items-center gap-1.5 sm:gap-2 min-w-0">
        <div class="relative flex-1 min-w-0">
          <svg class="w-3.5 h-3.5 text-slate-400 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"/>
          </svg>
          <input
            id="logs-search-input"
            type="text"
            bind:value={searchQuery}
            placeholder="Buscar evento, código cliente, ticket, técnico o nota..."
            class={`w-full h-8 pl-8 pr-7 rounded-full border text-xs focus:outline-none transition-colors ${
              isDarkMode
                ? 'bg-white/[0.03] border-white/[0.1] text-white placeholder-slate-400 focus:border-[#0080FF]/50'
                : 'bg-slate-50 border-slate-200 text-slate-900 placeholder-slate-400 focus:border-[#0080FF]/60'
            }`}
          />
          {#if searchQuery}
            <button
              type="button"
              onclick={() => { searchQuery = ''; void reloadLogs(true); }}
              aria-label="Limpiar búsqueda"
              class="absolute right-2.5 top-1/2 -translate-y-1/2 text-xs text-slate-400 hover:text-slate-200 cursor-pointer"
            >
              ✕
            </button>
          {/if}
        </div>
        <button
          type="submit"
          class={`h-8 px-3 sm:px-4 rounded-full text-xs font-medium transition-colors cursor-pointer flex-shrink-0 ${
            isDarkMode
              ? 'bg-white/[0.08] hover:bg-white/[0.15] text-white'
              : 'bg-slate-900 hover:bg-slate-800 text-white'
          }`}
        >
          Filtrar
        </button>
      </div>

      <div class="flex flex-wrap items-center gap-1.5">
        <SmartFilterDropdown
          label="Agentes"
          items={actorFilterOptions}
          bind:selected={selectedUserIds}
          bind:mode={userFilterMode}
          {isDarkMode}
          dropdownWidthClass="w-64"
          placeholder="Buscar agente o usuario..."
          title="Filtrar por uno o varios agentes (Incluir / Excluir)"
          onchange={() => void reloadLogs(true)}
        />

        <SmartFilterDropdown
          label="Bases"
          allLabel="Todas"
          items={logBaseFilterOptions}
          bind:selected={selectedBaseIds}
          bind:mode={baseFilterMode}
          {isDarkMode}
          dropdownWidthClass="w-56"
          placeholder="Buscar base..."
          title="Filtrar por una o varias bases (Incluir / Excluir)"
          onchange={() => void reloadLogs(true)}
        />

        <label
          for="logs-date-from"
          class={`inline-flex items-center gap-1.5 px-3 py-1.5 sm:py-1 rounded-full text-xs font-medium border transition-colors ${
            dateFrom
              ? 'border-[#0080FF]/50 bg-[#0080FF]/12 text-[#0080FF] font-semibold'
              : isDarkMode
                ? 'border-white/[0.08] bg-white/[0.04] text-slate-300 hover:border-white/[0.18]'
                : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300'
          }`}
        >
          <span class="font-normal text-slate-400">Desde:</span>
          <input
            id="logs-date-from"
            type="date"
            bind:value={dateFrom}
            onchange={() => void reloadLogs(true)}
            class={`bg-transparent text-xs font-mono focus:outline-none cursor-pointer ${
              isDarkMode ? '[color-scheme:dark]' : ''
            }`}
          />
        </label>

        <label
          for="logs-date-to"
          class={`inline-flex items-center gap-1.5 px-3 py-1.5 sm:py-1 rounded-full text-xs font-medium border transition-colors ${
            dateTo
              ? 'border-[#0080FF]/50 bg-[#0080FF]/12 text-[#0080FF] font-semibold'
              : isDarkMode
                ? 'border-white/[0.08] bg-white/[0.04] text-slate-300 hover:border-white/[0.18]'
                : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300'
          }`}
        >
          <span class="font-normal text-slate-400">Hasta:</span>
          <input
            id="logs-date-to"
            type="date"
            bind:value={dateTo}
            onchange={() => void reloadLogs(true)}
            class={`bg-transparent text-xs font-mono focus:outline-none cursor-pointer ${
              isDarkMode ? '[color-scheme:dark]' : ''
            }`}
          />
        </label>
      </div>
    </form>
  </div>

  <!-- TABLA CRONOLÓGICA SMARTOLT -->
  <div
    class={`border rounded-xl overflow-hidden shadow-sm transition-colors ${
      isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'
    }`}
  >
    {#if loading && !data}
      <div class="py-16 text-center text-xs text-slate-400">
        Cargando historial global de actividad...
      </div>
    {:else if !data || data.logs.length === 0}
      <EmptyState
        variant="plain"
        paddingClass="py-16"
        messageClass="font-semibold"
        message="No se encontraron eventos con los filtros seleccionados"
        hint={`Prueba ampliando el rango de fechas o seleccionando "Todos los Agentes".`}
      />
    {:else}
      <!-- Vista móvil en tarjetas (< md) -->
      <div class={`md:hidden divide-y ${isDarkMode ? 'divide-slate-800/70' : 'divide-slate-200'}`}>
        {#each data.logs as log (log.id)}
          {@const dt = formatDateTimeExact(log.created_at)}
          <div class="p-3.5 space-y-2 text-xs">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-1.5 flex-wrap">
                <span class={`px-2 py-0.5 rounded text-[9px] font-extrabold uppercase tracking-wider border ${getModuleBadgeClass(log.module)}`}>
                  {log.module}
                </span>
                <span class={`px-1.5 py-0.5 rounded text-[9px] font-mono border ${getActionBadgeClass(log.action_type)}`}>
                  {log.action_type}
                </span>
              </div>
              <span class="text-[10px] font-mono text-slate-400">
                {dt.date} · {dt.time}
              </span>
            </div>

            <div class={`font-bold text-xs ${isDarkMode ? 'text-white' : 'text-slate-900'}`}>
              {log.title}
            </div>

            {#if log.details}
              <div class={`text-[11px] whitespace-pre-wrap leading-relaxed ${isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>
                {log.details}
              </div>
            {/if}

            <div class="flex flex-wrap items-center justify-between gap-2 pt-1 text-[11px]">
              <div class="flex items-center gap-1.5 min-w-0">
                <span class="w-5 h-5 rounded-full bg-[#0080FF]/15 border border-[#0080FF]/30 text-[#0080FF] font-bold text-[9px] flex items-center justify-center shrink-0">
                  {(log.actor_full_name || 'S').slice(0, 1).toUpperCase()}
                </span>
                <span class={`font-semibold truncate ${isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>
                  {log.actor_full_name || 'Sistema ORDEXA'}
                </span>
                {#if log.actor_username}
                  <span class="text-[10px] font-mono text-slate-400">@{log.actor_username}</span>
                {/if}
              </div>

              {#if log.customer_code}
                {#if log.work_order_id}
                  <button
                    type="button"
                    onclick={() => void onOpenOrderHistory(log)}
                    class="px-2.5 py-1 rounded bg-[#0080FF]/15 hover:bg-[#0080FF] text-[#0080FF] hover:text-white border border-[#0080FF]/35 font-mono font-bold text-[11px] cursor-pointer"
                  >
                    Cód. {log.customer_code}
                  </button>
                {:else}
                  <span class="px-2 py-0.5 rounded bg-slate-500/15 text-slate-400 border border-slate-500/30 font-mono text-[10px]">
                    Cód. {log.customer_code}
                  </span>
                {/if}
              {:else if log.target_label}
                <span class="text-[10px] text-slate-400 truncate max-w-[180px]">{log.target_label}</span>
              {/if}
            </div>
          </div>
        {/each}
      </div>

      <!-- Tabla escritorio (>= md) -->
      <div class="hidden md:block overflow-x-auto">
        <table class="w-full text-left text-xs border-collapse">
          <thead>
            <tr
              class={`border-b text-[10px] font-bold uppercase tracking-wider ${
                isDarkMode ? 'bg-[#060a14] text-slate-400 border-slate-800' : 'bg-slate-100 text-slate-600 border-slate-200'
              }`}
            >
              <th class="py-2.5 px-3 whitespace-nowrap">Fecha / Hora</th>
              <th class="py-2.5 px-3 whitespace-nowrap">Agente / Usuario</th>
              <th class="py-2.5 px-3 whitespace-nowrap">Módulo / Acción</th>
              <th class="py-2.5 px-3 whitespace-nowrap">Cód. Cliente / Ticket</th>
              <th class="py-2.5 px-3">Descripción y Detalle Completo</th>
            </tr>
          </thead>
          <tbody class={`divide-y ${isDarkMode ? 'divide-slate-800/70' : 'divide-slate-200'}`}>
            {#each data.logs as log (log.id)}
              {@const dt = formatDateTimeExact(log.created_at)}
              <tr class={isDarkMode ? 'hover:bg-slate-800/35' : 'hover:bg-slate-50'}>
                <td class="py-2.5 px-3 align-top whitespace-nowrap font-mono">
                  <div class={`text-[11px] font-bold ${isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>
                    {dt.date}
                  </div>
                  <div class="text-[10px] text-slate-400">{dt.time}</div>
                </td>

                <td class="py-2.5 px-3 align-top min-w-[170px]">
                  <div class="flex items-center gap-2">
                    <div
                      class="w-6 h-6 rounded-full bg-[#0080FF]/15 border border-[#0080FF]/30 text-[#0080FF] font-bold text-[10px] flex items-center justify-center flex-shrink-0"
                    >
                      {(log.actor_full_name || 'S').slice(0, 1).toUpperCase()}
                    </div>
                    <div class="min-w-0">
                      <div class={`font-bold text-[11px] truncate ${isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>
                        {log.actor_full_name || 'Sistema ORDEXA'}
                      </div>
                      <div class="text-[10px] text-slate-400 flex items-center gap-1 flex-wrap">
                        {#if log.actor_username}
                          <span class="font-mono">@{log.actor_username}</span>
                        {/if}
                        {#if log.actor_role_name}
                          <span>· {log.actor_role_name}</span>
                        {/if}
                      </div>
                    </div>
                  </div>
                </td>

                <td class="py-2.5 px-3 align-top whitespace-nowrap">
                  <div class="flex flex-col items-start gap-1">
                    <span class={`px-2 py-0.5 rounded text-[9px] font-extrabold uppercase tracking-wider border ${getModuleBadgeClass(log.module)}`}>
                      {log.module}
                    </span>
                    <span class={`px-1.5 py-0.5 rounded text-[9px] font-mono border ${getActionBadgeClass(log.action_type)}`}>
                      {log.action_type}
                    </span>
                  </div>
                </td>

                <td class="py-2.5 px-3 align-top min-w-[160px]">
                  {#if log.customer_code}
                    <div class="flex flex-wrap items-center gap-1">
                      {#if log.work_order_id}
                        <button
                          type="button"
                          onclick={() => void onOpenOrderHistory(log)}
                          class="px-2 py-0.5 rounded bg-[#0080FF]/15 hover:bg-[#0080FF] text-[#0080FF] hover:text-white border border-[#0080FF]/35 font-mono font-bold text-[11px] whitespace-nowrap transition cursor-pointer"
                          title="Abrir ficha e historial completo de esta orden"
                        >
                          Cód. Cliente: {log.customer_code}
                        </button>
                      {:else}
                        <span class="px-2 py-0.5 rounded bg-slate-500/15 text-slate-400 border border-slate-500/30 font-mono text-[11px] whitespace-nowrap">
                          Cód. Cliente: {log.customer_code}
                        </span>
                      {/if}
                    </div>
                    {#if log.order_sequential}
                      <div class="text-[10px] font-mono text-slate-400 mt-0.5">
                        Ticket: {log.order_sequential}
                      </div>
                    {/if}
                  {:else if log.target_label}
                    <div class={`text-[11px] font-semibold truncate max-w-[170px] ${isDarkMode ? 'text-slate-200' : 'text-slate-700'}`} title={log.target_label}>
                      {log.target_label}
                    </div>
                  {:else}
                    <span class="text-[10px] text-slate-500 italic">—</span>
                  {/if}
                  <div class="text-[10px] text-slate-400 mt-0.5 flex items-center gap-1 flex-wrap">
                    {#if log.base_name}
                      <span>{log.base_name}</span>
                    {/if}
                    {#if log.source_system}
                      <span class="font-mono">({log.source_system})</span>
                    {/if}
                  </div>
                </td>

                <td class="py-2.5 px-3 align-top min-w-[260px]">
                  <div class={`font-bold text-xs ${isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                    {log.title}
                  </div>
                  {#if log.details}
                    <div class={`text-[11px] mt-1 whitespace-pre-wrap leading-relaxed ${isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>
                      {log.details}
                    </div>
                  {/if}
                  {#if log.target_label && log.customer_code}
                    <div class="text-[10px] text-slate-400 mt-0.5">
                      Cliente: {log.target_label}
                    </div>
                  {/if}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>

      <!-- PAGINACIÓN -->
      <PaginationBar
        currentCount={data.logs.length}
        totalItems={data.total}
        currentPage={currentPage}
        pageSize={pageSize}
        isLoading={loading}
        {isDarkMode}
        itemLabel="eventos"
        pageSizeOptions={[25, 50, 100, 200]}
        variant="compact"
        onPageChange={(nextPage) => { currentPage = nextPage; void reloadLogs(false); }}
        onPageSizeChange={(sz) => { pageSize = sz; void reloadLogs(true); }}
      />
    {/if}
  </div>
</div>
