<script lang="ts">
  import { onMount } from 'svelte';
  import EmptyState from '../components/EmptyState.svelte';
  import SingleFilterDropdown from '../SingleFilterDropdown.svelte';
  import SmartFilterDropdown, { type FilterOption } from '../SmartFilterDropdown.svelte';
  import {
    exportFieldVisibilityExcelFile,
    fetchFieldVisibility,
    isIgnorableSessionOrAbortError,
  } from '../api';
  import { formatIsoDate as formatDate } from '../dateFormat';
  import {
    generateFieldVisibilityPngFiles,
    generatePerCompanyPngFiles,
    isPngGenerationAbortError,
    type GeneratedPngFile,
  } from '../fieldVisibilityPng';
  import {
    formatFieldVisibilityPlan,
    formatLocalDownloadTimestamp,
    getLocalIsoDateOffset,
    groupFieldVisibilityByCompanyAndTech,
    sortFieldVisibilityOrders,
    type FieldVisibilityDatePreset,
    type FieldVisibilitySortKey,
    type FieldVisibilityViewMode,
  } from '../fieldVisibilityUtils';
  import { appSession } from '../state/appSession.svelte';
  import { catalogsStore } from '../state/catalogsStore.svelte';
  import { onDomainEvent } from '../state/domainEvents';
  import type { FieldVisibilityOrderRow, FieldVisibilityResponse } from '../types';
  import { getOrderTypeBadgeStyle as uiOrderTypeBadgeStyle, getSystemBadgeClass as uiSystemBadgeClass } from '../uiHelpers';

  let loading = $state<boolean>(false);
  let errorText = $state<string | null>(null);
  let exportingPng = $state<boolean>(false);
  let exportingCompPngs = $state<boolean>(false);
  let exportingExcel = $state<boolean>(false);

  let data = $state<FieldVisibilityResponse | null>(null);

  function getPlanPillClass(planName: string | null | undefined, compact = false): string {
    const hasPlan = formatFieldVisibilityPlan(planName, '') !== '';
    const sizeCls = compact
      ? 'inline-block max-w-[180px] truncate align-middle px-2 py-0.5 rounded-full text-[10px] font-medium border'
      : 'inline-block max-w-full truncate px-2 py-0.5 rounded-full text-[10px] font-medium border';
    if (hasPlan) {
      return `${sizeCls} ${
        appSession.isDarkMode
          ? 'bg-indigo-950/50 border-indigo-800/70 text-indigo-300'
          : 'bg-indigo-50 border-indigo-200 text-indigo-700'
      }`;
    }
    return `${sizeCls} ${
      appSession.isDarkMode
        ? 'bg-slate-800/60 border-slate-700 text-slate-400'
        : 'bg-slate-100 border-slate-200 text-slate-500'
    }`;
  }

  // Filtros locales (sincronizados con las bases seleccionadas arriba)
  let viewMode = $state<FieldVisibilityViewMode>('flat');
  let sortKey = $state<FieldVisibilitySortKey>('company_tech');
  let datePreset = $state<FieldVisibilityDatePreset>('all');
  let customSchedFrom = $state<string>('');
  let customSchedTo = $state<string>('');
  let searchQuery = $state<string>('');
  let showAddressAndNotes = $state<boolean>(false);

  let selectedCompanies = $state<Set<string>>(new Set());
  let companyMode = $state<'include' | 'exclude'>('include');
  let selectedTechnicians = $state<Set<string>>(new Set());
  let technicianMode = $state<'include' | 'exclude'>('include');
  let selectedOrderTypes = $state<Set<string>>(new Set());
  let orderTypeMode = $state<'include' | 'exclude'>('include');

  let copiedKey = $state<string | null>(null);
  let copyTimer: ReturnType<typeof setTimeout> | null = null;
  let activeAbortCtrl: AbortController | null = null;
  let pngExportAbortCtrl: AbortController | null = null;
  let excelExportAbortCtrl: AbortController | null = null;
  const activeDownloadUrls = new Set<string>();

  const getOrderTypeBadgeStyle = (orderTypeName?: string | null) =>
    uiOrderTypeBadgeStyle(orderTypeName, catalogsStore.orderTypes, catalogsStore.subcategories, appSession.isDarkMode);

  const getSystemBadgeClass = (sys?: string | null) =>
    uiSystemBadgeClass(sys, appSession.isDarkMode);

  let companyOptions = $derived<FilterOption[]>([
    { id: 'PROPIA', label: 'Empresa Propia (Interna)' },
    ...catalogsStore.companies.map((c) => ({
      id: c.id,
      label: c.name,
      sublabel: `${c.technicians_count} téc.`,
    })),
  ]);

  let technicianOptions = $derived<FilterOption[]>(
    catalogsStore.technicians
      .filter((t) => t.is_active)
      .map((t) => ({
        id: t.id,
        label: t.full_name,
        sublabel: `${t.contractor_name || 'Empresa Propia'} · ${t.active_orders_count ?? 0} OT`,
      }))
  );

  let hasActiveFilters = $derived(
    datePreset !== 'all' ||
      selectedCompanies.size > 0 ||
      selectedTechnicians.size > 0 ||
      selectedOrderTypes.size > 0 ||
      searchQuery.trim().length > 0
  );

  let sortedOrders = $derived<FieldVisibilityOrderRow[]>(
    sortFieldVisibilityOrders(data?.orders ?? [], sortKey)
  );

  let groupedCompanies = $derived(groupFieldVisibilityByCompanyAndTech(sortedOrders));

  function buildParams() {
    let scheduledDate: string | undefined;
    let schedFrom: string | undefined;
    let schedTo: string | undefined;

    if (datePreset === 'today') {
      scheduledDate = getLocalIsoDateOffset(0);
    } else if (datePreset === 'tomorrow') {
      scheduledDate = getLocalIsoDateOffset(1);
    } else if (datePreset === 'range') {
      if (customSchedFrom) schedFrom = customSchedFrom;
      if (customSchedTo) schedTo = customSchedTo;
    }

    return {
      bases: appSession.selectedBases.size > 0 ? Array.from(appSession.selectedBases) : undefined,
      baseMode: appSession.selectedBases.size > 0 ? appSession.baseFilterMode : undefined,
      companies: selectedCompanies.size > 0 ? Array.from(selectedCompanies) : undefined,
      companyMode: selectedCompanies.size > 0 ? companyMode : undefined,
      technicians: selectedTechnicians.size > 0 ? Array.from(selectedTechnicians) : undefined,
      technicianMode: selectedTechnicians.size > 0 ? technicianMode : undefined,
      orderTypes: selectedOrderTypes.size > 0 ? Array.from(selectedOrderTypes) : undefined,
      orderTypeMode: selectedOrderTypes.size > 0 ? orderTypeMode : undefined,
      scheduledDate,
      schedFrom,
      schedTo,
      search: searchQuery.trim() || undefined,
    };
  }

  function buildFiltersSummaryText(): string {
    const parts: string[] = [];
    if (appSession.selectedBases.size > 0) {
      const bList = Array.from(appSession.selectedBases).join(', ');
      parts.push(appSession.baseFilterMode === 'exclude' ? `Sin bases: ${bList}` : `Bases: ${bList}`);
    } else {
      parts.push('Todas las bases autorizadas');
    }
    if (datePreset === 'today') parts.push(`Prog. Hoy (${getLocalIsoDateOffset(0)})`);
    else if (datePreset === 'tomorrow') parts.push(`Prog. Mañana (${getLocalIsoDateOffset(1)})`);
    else if (datePreset === 'range' && (customSchedFrom || customSchedTo)) {
      parts.push(`Prog.: ${customSchedFrom || '...'} a ${customSchedTo || '...'}`);
    }
    if (selectedCompanies.size > 0) {
      const names = Array.from(selectedCompanies).map((cid) =>
        cid === 'PROPIA'
          ? 'Empresa Propia'
          : catalogsStore.companies.find((c) => c.id === cid)?.name || cid
      );
      parts.push(`${companyMode === 'exclude' ? 'Sin empresas' : 'Empresas'}: ${names.join(', ')}`);
    }
    if (selectedTechnicians.size > 0) {
      const names = Array.from(selectedTechnicians).map(
        (tid) => catalogsStore.technicians.find((t) => t.id === tid)?.full_name || tid
      );
      parts.push(`${technicianMode === 'exclude' ? 'Sin técnicos' : 'Técnicos'}: ${names.join(', ')}`);
    }
    if (selectedOrderTypes.size > 0) {
      parts.push(
        `${orderTypeMode === 'exclude' ? 'Sin tipos' : 'Tipos'}: ${Array.from(selectedOrderTypes).join(', ')}`
      );
    }
    if (searchQuery.trim()) {
      parts.push(`Búsqueda: "${searchQuery.trim()}"`);
    }
    return parts.join(' · ');
  }

  async function loadVisibility() {
    if (!appSession.currentUser || !appSession.canViewFieldVisibility) return;
    if (activeAbortCtrl) {
      activeAbortCtrl.abort('superseded');
    }
    const ctrl = new AbortController();
    activeAbortCtrl = ctrl;
    const gen = appSession.sessionGeneration;

    loading = true;
    errorText = null;
    try {
      const res = await fetchFieldVisibility(buildParams(), { signal: ctrl.signal });
      if (gen !== appSession.sessionGeneration || ctrl.signal.aborted) return;
      data = res;
    } catch (err: any) {
      if (isIgnorableSessionOrAbortError(err)) return;
      errorText = err?.message || 'Error al cargar las asignaciones de Visibilidad en Campo';
    } finally {
      if (activeAbortCtrl === ctrl) {
        activeAbortCtrl = null;
        loading = false;
      }
    }
  }

  function applyDatePreset(preset: FieldVisibilityDatePreset) {
    datePreset = preset;
    if (preset === 'range' && !customSchedFrom && !customSchedTo) {
      const today = getLocalIsoDateOffset(0);
      customSchedFrom = today;
      customSchedTo = today;
    }
    if (preset !== 'range' || (customSchedFrom && customSchedTo)) {
      void loadVisibility();
    }
  }

  function resetAllFilters() {
    datePreset = 'all';
    customSchedFrom = '';
    customSchedTo = '';
    searchQuery = '';
    selectedCompanies = new Set();
    companyMode = 'include';
    selectedTechnicians = new Set();
    technicianMode = 'include';
    selectedOrderTypes = new Set();
    orderTypeMode = 'include';
    void loadVisibility();
  }

  function quickFilterCompany(contractorId: string | null) {
    const token = contractorId || 'PROPIA';
    if (selectedCompanies.size === 1 && selectedCompanies.has(token) && companyMode === 'include') {
      selectedCompanies = new Set();
    } else {
      companyMode = 'include';
      selectedCompanies = new Set([token]);
    }
    void loadVisibility();
  }

  function triggerBlobDownload(blob: Blob, filename: string) {
    const url = URL.createObjectURL(blob);
    activeDownloadUrls.add(url);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    window.setTimeout(() => {
      URL.revokeObjectURL(url);
      activeDownloadUrls.delete(url);
    }, 4000);
  }

  function revokeAllPendingDownloadUrls() {
    for (const url of activeDownloadUrls) {
      try {
        URL.revokeObjectURL(url);
      } catch {
        // ignore
      }
    }
    activeDownloadUrls.clear();
  }

  async function triggerSequentialPngDownloads(
    files: GeneratedPngFile[],
    signal?: AbortSignal,
    startGen?: number
  ) {
    for (let i = 0; i < files.length; i++) {
      if (signal?.aborted || (startGen !== undefined && appSession.sessionGeneration !== startGen)) {
        return;
      }
      triggerBlobDownload(files[i].blob, files[i].filename);
      if (i + 1 < files.length) {
        await new Promise((r) => setTimeout(r, 220));
      }
    }
  }

  async function handleDownloadPng() {
    if (!appSession.canExportFieldVisibility || !data || sortedOrders.length === 0 || exportingPng || exportingCompPngs) return;
    if (pngExportAbortCtrl) pngExportAbortCtrl.abort('superseded');
    const ctrl = new AbortController();
    pngExportAbortCtrl = ctrl;
    const startGen = appSession.sessionGeneration;
    exportingPng = true;
    try {
      const files = await generateFieldVisibilityPngFiles({
        appName: appSession.brandAppName,
        brandSubtitle: appSession.brandSubtitle,
        logoUrl: appSession.cornerLogoUrl,
        filtersLabel: buildFiltersSummaryText(),
        generatedAtLabel: formatLocalDownloadTimestamp(),
        mode: viewMode,
        orders: sortedOrders,
        totalOrders: data.total_orders,
        totalTechnicians: data.total_technicians,
        totalCompanies: data.total_companies,
        signal: ctrl.signal,
      });
      if (ctrl.signal.aborted || appSession.sessionGeneration !== startGen) return;
      await triggerSequentialPngDownloads(files, ctrl.signal, startGen);
      if (ctrl.signal.aborted || appSession.sessionGeneration !== startGen) return;
      appSession.showNotification(
        files.length > 1
          ? `Se generaron ${files.length} imágenes PNG de Visibilidad en Campo.`
          : `Imagen PNG descargada (${sortedOrders.length} OTs en campo).`,
        'success',
        'PNG Generado'
      );
    } catch (err: any) {
      if (!isPngGenerationAbortError(err) && !ctrl.signal.aborted) {
        appSession.showNotification(err?.message || 'Error al generar la imagen PNG', 'error');
      }
    } finally {
      if (pngExportAbortCtrl === ctrl) {
        pngExportAbortCtrl = null;
        exportingPng = false;
      }
    }
  }

  async function handleDownloadPngPerCompany() {
    if (!appSession.canExportFieldVisibility || !data || sortedOrders.length === 0 || exportingCompPngs || exportingPng) return;
    if (pngExportAbortCtrl) pngExportAbortCtrl.abort('superseded');
    const ctrl = new AbortController();
    pngExportAbortCtrl = ctrl;
    const startGen = appSession.sessionGeneration;
    exportingCompPngs = true;
    try {
      const files = await generatePerCompanyPngFiles({
        appName: appSession.brandAppName,
        brandSubtitle: appSession.brandSubtitle,
        logoUrl: appSession.cornerLogoUrl,
        filtersLabel: buildFiltersSummaryText(),
        generatedAtLabel: formatLocalDownloadTimestamp(),
        mode: 'grouped',
        orders: sortedOrders,
        totalOrders: data.total_orders,
        totalTechnicians: data.total_technicians,
        totalCompanies: data.total_companies,
        signal: ctrl.signal,
      });
      if (ctrl.signal.aborted || appSession.sessionGeneration !== startGen) return;
      await triggerSequentialPngDownloads(files, ctrl.signal, startGen);
      if (ctrl.signal.aborted || appSession.sessionGeneration !== startGen) return;
      appSession.showNotification(
        `Se descargaron ${files.length} imagen(es) PNG organizadas por empresa y técnico.`,
        'success',
        'PNG por Empresa Listo'
      );
    } catch (err: any) {
      if (!isPngGenerationAbortError(err) && !ctrl.signal.aborted) {
        appSession.showNotification(err?.message || 'Error al generar PNG por empresa', 'error');
      }
    } finally {
      if (pngExportAbortCtrl === ctrl) {
        pngExportAbortCtrl = null;
        exportingCompPngs = false;
      }
    }
  }

  async function handleDownloadExcel() {
    if (!appSession.canExportFieldVisibility || exportingExcel) return;
    if (excelExportAbortCtrl) excelExportAbortCtrl.abort('superseded');
    const ctrl = new AbortController();
    excelExportAbortCtrl = ctrl;
    const startGen = appSession.sessionGeneration;
    exportingExcel = true;
    try {
      const { blob, filename } = await exportFieldVisibilityExcelFile(
        {
          ...buildParams(),
          tzOffsetMinutes: -new Date().getTimezoneOffset(),
        },
        { signal: ctrl.signal }
      );
      if (ctrl.signal.aborted || appSession.sessionGeneration !== startGen) return;
      triggerBlobDownload(blob, filename);
      appSession.showNotification(
        `Archivo Excel "${filename}" generado con el detalle plano y resumen por empresa.`,
        'success',
        'Excel Descargado'
      );
    } catch (err: any) {
      if (!isIgnorableSessionOrAbortError(err) && appSession.sessionGeneration === startGen) {
        appSession.showNotification(err?.message || 'No se pudo exportar Excel', 'error');
      }
    } finally {
      if (excelExportAbortCtrl === ctrl) {
        excelExportAbortCtrl = null;
        exportingExcel = false;
      }
    }
  }

  async function handleCopyText(val: string, key: string) {
    if (!val) return;
    try {
      await navigator.clipboard.writeText(val);
      copiedKey = key;
      if (copyTimer) clearTimeout(copyTimer);
      copyTimer = setTimeout(() => {
        copiedKey = null;
      }, 1500);
    } catch {
      // Silencio si el navegador bloquea portapapeles sin foco
    }
  }

  let lastSeenSessionGen = appSession.sessionGeneration;

  $effect(() => {
    const gen = appSession.sessionGeneration;
    if (gen !== lastSeenSessionGen) {
      lastSeenSessionGen = gen;
      if (activeAbortCtrl) activeAbortCtrl.abort('session_reset');
      if (pngExportAbortCtrl) pngExportAbortCtrl.abort('session_reset');
      if (excelExportAbortCtrl) excelExportAbortCtrl.abort('session_reset');
      revokeAllPendingDownloadUrls();
      exportingPng = false;
      exportingCompPngs = false;
      exportingExcel = false;
      data = null;
      errorText = null;
      datePreset = 'all';
      customSchedFrom = '';
      customSchedTo = '';
      searchQuery = '';
      selectedCompanies = new Set();
      companyMode = 'include';
      selectedTechnicians = new Set();
      technicianMode = 'include';
      selectedOrderTypes = new Set();
      orderTypeMode = 'include';
    }
  });

  onMount(() => {
    void loadVisibility();
    const unsub = onDomainEvent('fieldVisibility:reload', () => {
      void loadVisibility();
    });
    return () => {
      unsub();
      if (activeAbortCtrl) activeAbortCtrl.abort('unmount');
      if (pngExportAbortCtrl) pngExportAbortCtrl.abort('unmount');
      if (excelExportAbortCtrl) excelExportAbortCtrl.abort('unmount');
      revokeAllPendingDownloadUrls();
      if (copyTimer) clearTimeout(copyTimer);
    };
  });
</script>

{#snippet fvElapsedBadge(daysElapsed: number)}
  <span
    class={`inline-flex items-center px-2 py-0.5 rounded-full text-[10px] font-semibold tabular-nums ${
      daysElapsed >= 4
        ? appSession.isDarkMode
          ? 'bg-rose-500/15 text-rose-300'
          : 'bg-rose-50 text-rose-700'
        : daysElapsed >= 2
          ? appSession.isDarkMode
            ? 'bg-amber-500/15 text-amber-300'
            : 'bg-amber-50 text-amber-700'
          : appSession.isDarkMode
            ? 'bg-emerald-500/15 text-emerald-300'
            : 'bg-emerald-50 text-emerald-700'
    }`}
  >
    {daysElapsed}d
  </span>
{/snippet}

<div class="flex flex-col flex-1 lg:min-h-0 gap-2">
  <!-- PANEL COMPACTO: TÍTULO, ACCIONES, BÚSQUEDA Y FILTROS ESENCIALES -->
  <div
    class={`border rounded-xl px-3 py-2 flex flex-col gap-1.5 flex-shrink-0 ${
      appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'
    }`}
  >
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="flex items-center gap-2 min-w-0">
        <h2 class={`text-[13px] font-bold tracking-tight truncate ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
          Visibilidad de Asignaciones en Campo
        </h2>
        <span
          class={`px-2 py-0.5 rounded-full text-[10px] font-semibold whitespace-nowrap ${
            appSession.isDarkMode
              ? 'bg-sky-500/15 text-sky-300 border border-sky-500/30'
              : 'bg-sky-50 text-sky-700 border border-sky-200'
          }`}
        >
          Solo lectura
        </span>
      </div>

      <div class="flex flex-wrap items-center gap-1.5">
        <div
          class={`inline-flex items-center rounded-lg p-0.5 border ${
            appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-100 border-slate-200'
          }`}
        >
          <button
            type="button"
            onclick={() => (viewMode = 'flat')}
            class={`px-2 py-0.5 rounded-md text-[11px] font-semibold transition-colors cursor-pointer ${
              viewMode === 'flat'
                ? 'bg-[#0080FF] text-white'
                : appSession.isDarkMode
                  ? 'text-slate-300 hover:text-white'
                  : 'text-slate-600 hover:text-slate-900'
            }`}
          >
            Vista Plana
          </button>
          <button
            type="button"
            onclick={() => (viewMode = 'grouped')}
            class={`px-2 py-0.5 rounded-md text-[11px] font-semibold transition-colors cursor-pointer ${
              viewMode === 'grouped'
                ? 'bg-[#0080FF] text-white'
                : appSession.isDarkMode
                  ? 'text-slate-300 hover:text-white'
                  : 'text-slate-600 hover:text-slate-900'
            }`}
          >
            Por Empresa y Técnico
          </button>
        </div>

        <button
          type="button"
          onclick={() => void loadVisibility()}
          disabled={loading}
          class={`h-7 px-2.5 rounded-lg text-[11px] font-semibold border flex items-center gap-1 transition-colors cursor-pointer disabled:opacity-50 ${
            appSession.isDarkMode
              ? 'bg-white/[0.04] border-slate-700 text-slate-200 hover:bg-white/[0.08]'
              : 'bg-slate-50 border-slate-300 text-slate-700 hover:bg-slate-100'
          }`}
          title="Actualizar datos desde el servidor"
        >
          <svg class={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15" />
          </svg>
          <span>Actualizar</span>
        </button>

        {#if appSession.canExportFieldVisibility}
          <button
            type="button"
            data-testid="fv-download-png-btn"
            onclick={() => void handleDownloadPng()}
            disabled={loading || exportingPng || exportingCompPngs || sortedOrders.length === 0}
            class="h-7 px-2.5 rounded-lg bg-sky-600 hover:bg-sky-500 disabled:opacity-50 text-white text-[11px] font-semibold flex items-center gap-1 transition-colors cursor-pointer"
            title="Descargar imagen PNG de la vista actual con los filtros aplicados"
          >
            <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 16l4.586-4.586a2 2 0 012.828 0L16 16m-2-2l1.586-1.586a2 2 0 012.828 0L20 14m-6-6h.01M6 20h12a2 2 0 002-2V6a2 2 0 00-2-2H6a2 2 0 00-2 2v12a2 2 0 002 2z" />
            </svg>
            <span>{exportingPng ? 'Generando PNG...' : 'Descargar PNG'}</span>
          </button>

          {#if groupedCompanies.length > 1}
            <button
              type="button"
              data-testid="fv-download-png-companies-btn"
              onclick={() => void handleDownloadPngPerCompany()}
              disabled={loading || exportingCompPngs || exportingPng || sortedOrders.length === 0}
              class={`h-7 px-2.5 rounded-lg text-[11px] font-semibold border flex items-center gap-1 transition-colors cursor-pointer disabled:opacity-50 ${
                appSession.isDarkMode
                  ? 'bg-indigo-500/15 border-indigo-500/40 text-indigo-300 hover:bg-indigo-500/25'
                  : 'bg-indigo-50 border-indigo-200 text-indigo-700 hover:bg-indigo-100'
              }`}
              title="Descarga una imagen PNG individual por cada empresa con sus técnicos asignados"
            >
              <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 11H5m14 0a2 2 0 012 2v6a2 2 0 01-2 2H5a2 2 0 01-2-2v-6a2 2 0 012-2m14 0V9a2 2 0 00-2-2M5 11V9a2 2 0 012-2m0 0V5a2 2 0 012-2h6a2 2 0 012 2v2M7 7h10" />
              </svg>
              <span>{exportingCompPngs ? 'Generando...' : `PNG x Empresa (${groupedCompanies.length})`}</span>
            </button>
          {/if}

          <button
            type="button"
            data-testid="fv-download-excel-btn"
            onclick={() => void handleDownloadExcel()}
            disabled={loading || exportingExcel}
            class="h-7 px-2.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-white text-[11px] font-semibold flex items-center gap-1 transition-colors cursor-pointer"
            title="Descargar libro Excel (.xlsx) con detalle plano y resumen por empresa y técnico"
          >
            <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 10v6m0 0l-3-3m3 3l3-3m2 8H7a2 2 0 01-2-2V5a2 2 0 012-2h5.586a1 1 0 01.707.293l5.414 5.414a1 1 0 01.293.707V19a2 2 0 01-2 2z" />
            </svg>
            <span>{exportingExcel ? 'Generando Excel...' : 'Descargar Excel'}</span>
          </button>
        {/if}
      </div>
    </div>

    <!-- FILA ÚNICA COMPACTA DE BÚSQUEDA, FECHAS Y FILTROS ESENCIALES -->
    <div class={`flex flex-wrap items-center gap-1.5 pt-1.5 border-t ${appSession.isDarkMode ? 'border-slate-800/70' : 'border-slate-200/80'}`}>
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void loadVisibility();
        }}
        class="flex items-center gap-1 w-full sm:w-auto sm:flex-1 min-w-0 sm:max-w-sm"
      >
        <div class="relative flex-1 min-w-0">
          <input
            type="text"
            bind:value={searchQuery}
            placeholder="Buscar cliente, código, ticket, plan, dirección, técnico..."
            class={`w-full h-8 rounded-full pl-8 pr-7 text-xs border transition-colors focus:outline-none ${
              appSession.isDarkMode
                ? 'bg-white/[0.03] border-white/[0.1] text-white placeholder-slate-400 focus:border-[#0080FF]/50'
                : 'bg-slate-50 border-slate-200 text-slate-900 placeholder-slate-400 focus:border-[#0080FF]/60'
            }`}
          />
          <svg class="w-3.5 h-3.5 absolute left-3 top-1/2 -translate-y-1/2 text-slate-400 pointer-events-none" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z" />
          </svg>
          {#if searchQuery}
            <button
              type="button"
              onclick={() => {
                searchQuery = '';
                void loadVisibility();
              }}
              aria-label="Limpiar búsqueda"
              class="absolute right-2.5 top-1/2 -translate-y-1/2 text-xs text-slate-400 hover:text-slate-200 cursor-pointer"
            >
              ✕
            </button>
          {/if}
        </div>
        <button
          type="submit"
          class={`h-8 px-3 sm:px-4 rounded-full text-xs font-medium cursor-pointer flex-shrink-0 transition-colors ${
            appSession.isDarkMode
              ? 'bg-white/[0.08] hover:bg-white/[0.15] text-white'
              : 'bg-slate-900 hover:bg-slate-800 text-white'
          }`}
        >
          Buscar
        </button>
      </form>

      <div class="flex flex-wrap items-center gap-1">
        {#each [
          { id: 'all', label: 'Todas' },
          { id: 'today', label: 'Prog. Hoy' },
          { id: 'tomorrow', label: 'Prog. Mañana' },
          { id: 'range', label: 'Rango Fecha' },
        ] as p (p.id)}
          <button
            type="button"
            onclick={() => applyDatePreset(p.id as FieldVisibilityDatePreset)}
            class={`h-7 px-2 rounded-full text-[11px] font-semibold transition-colors cursor-pointer ${
              datePreset === p.id
                ? 'bg-[#0080FF] text-white'
                : appSession.isDarkMode
                  ? 'bg-white/[0.05] text-slate-300 hover:bg-white/[0.1]'
                  : 'bg-slate-100 text-slate-600 hover:bg-slate-200'
            }`}
          >
            {p.label}
          </button>
        {/each}
      </div>

      {#if datePreset === 'range'}
        <div class="flex flex-wrap items-center gap-1 text-[11px]">
          <input
            type="date"
            bind:value={customSchedFrom}
            onchange={() => void loadVisibility()}
            class={`h-7 px-1.5 rounded-lg border text-[11px] ${
              appSession.isDarkMode
                ? 'bg-[#060a14] border-slate-700 text-slate-100'
                : 'bg-white border-slate-300 text-slate-800'
            }`}
          />
          <span class="text-slate-400">a</span>
          <input
            type="date"
            bind:value={customSchedTo}
            onchange={() => void loadVisibility()}
            class={`h-7 px-1.5 rounded-lg border text-[11px] ${
              appSession.isDarkMode
                ? 'bg-[#060a14] border-slate-700 text-slate-100'
                : 'bg-white border-slate-300 text-slate-800'
            }`}
          />
        </div>
      {/if}

      <SmartFilterDropdown
        label="Empresas"
        items={companyOptions}
        bind:selected={selectedCompanies}
        bind:mode={companyMode}
        isDarkMode={appSession.isDarkMode}
        align="left"
        placeholder="Buscar empresa / proveedor..."
        onchange={() => void loadVisibility()}
      />

      <SmartFilterDropdown
        label="Técnicos"
        items={technicianOptions}
        bind:selected={selectedTechnicians}
        bind:mode={technicianMode}
        isDarkMode={appSession.isDarkMode}
        align="left"
        dropdownWidthClass="w-80"
        placeholder="Buscar técnico..."
        onchange={() => void loadVisibility()}
      />

      <SmartFilterDropdown
        label="Tipo Orden"
        items={catalogsStore.orderTypeOptions}
        bind:selected={selectedOrderTypes}
        bind:mode={orderTypeMode}
        isDarkMode={appSession.isDarkMode}
        align="left"
        placeholder="Buscar tipo de orden..."
        onchange={() => void loadVisibility()}
      />

      <div class="w-full sm:w-auto sm:ml-auto flex flex-wrap items-center gap-1.5">
        <label class="inline-flex items-center gap-1 text-[11px] font-medium cursor-pointer select-none">
          <input
            type="checkbox"
            bind:checked={showAddressAndNotes}
            class="rounded accent-[#0080FF] cursor-pointer"
          />
          <span class={appSession.isDarkMode ? 'text-slate-300' : 'text-slate-600'}>
            Dirección y notas
          </span>
        </label>

        <SingleFilterDropdown
          label="Orden"
          items={[
            { id: 'company_tech', label: 'Empresa → Técnico' },
            { id: 'scheduled_date', label: 'Fecha Programada' },
            { id: 'days_desc', label: 'Mayor Antigüedad' },
            { id: 'order_type', label: 'Tipo de Orden' },
            { id: 'base_sector', label: 'Base / Sector' },
          ]}
          bind:value={sortKey}
          defaultId="company_tech"
          isDarkMode={appSession.isDarkMode}
          dropdownWidthClass="w-56"
          title="Ordenar asignaciones"
        />

        {#if hasActiveFilters}
          <button
            type="button"
            onclick={resetAllFilters}
            class="h-7 px-2 rounded-full text-[11px] font-semibold bg-rose-500/12 text-rose-400 hover:bg-rose-500/20 cursor-pointer"
          >
            Limpiar
          </button>
        {/if}
      </div>
    </div>
  </div>

  <!-- RESUMEN KPI COMPACTO + ACCESOS RÁPIDOS POR EMPRESA -->
  <div class="grid grid-cols-2 lg:grid-cols-4 gap-2 flex-shrink-0">
    <div class={`border rounded-lg px-3 py-1.5 flex items-baseline justify-between gap-2 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
      <span class="text-[10px] font-semibold uppercase tracking-wide text-slate-400">OTs en Campo</span>
      <span class="text-base font-extrabold tabular-nums text-[#0080FF]">{data?.total_orders ?? 0}</span>
    </div>
    <div class={`border rounded-lg px-3 py-1.5 flex items-baseline justify-between gap-2 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
      <span class="text-[10px] font-semibold uppercase tracking-wide text-slate-400">Técnicos Asignados</span>
      <span class={`text-base font-extrabold tabular-nums ${appSession.isDarkMode ? 'text-emerald-400' : 'text-emerald-600'}`}>
        {data?.total_technicians ?? 0}
      </span>
    </div>
    <div class={`border rounded-lg px-3 py-1.5 flex items-baseline justify-between gap-2 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
      <span class="text-[10px] font-semibold uppercase tracking-wide text-slate-400">Empresas / Proveedores</span>
      <span class={`text-base font-extrabold tabular-nums ${appSession.isDarkMode ? 'text-indigo-400' : 'text-indigo-600'}`}>
        {data?.total_companies ?? 0}
      </span>
    </div>
    <div class={`border rounded-lg px-3 py-1.5 flex items-baseline justify-between gap-2 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
      <span class="text-[10px] font-semibold uppercase tracking-wide text-slate-400">Tipos de Orden</span>
      <span class={`text-base font-extrabold tabular-nums ${appSession.isDarkMode ? 'text-amber-400' : 'text-amber-600'}`}>
        {data?.order_types_summary.length ?? 0}
      </span>
    </div>
  </div>

  {#if data && data.companies_summary.length > 0}
    <div class="flex flex-wrap items-center gap-1.5 flex-shrink-0">
      <span class={`text-[11px] font-semibold mr-1 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
        Filtro rápido por empresa:
      </span>
      {#each data.companies_summary as comp (`${comp.contractor_id || 'PROPIA'}-${comp.contractor_name}`)}
        {@const tok = comp.contractor_id || 'PROPIA'}
        {@const active = companyMode === 'include' && selectedCompanies.size === 1 && selectedCompanies.has(tok)}
        <button
          type="button"
          onclick={() => quickFilterCompany(comp.contractor_id)}
          class={`px-2.5 py-1 rounded-full text-[11px] font-semibold border transition-colors cursor-pointer flex items-center gap-1.5 ${
            active
              ? 'bg-[#0080FF] border-[#0080FF] text-white'
              : appSession.isDarkMode
                ? 'bg-[#0d1424] border-slate-800 text-slate-300 hover:border-slate-600'
                : 'bg-white border-slate-200 text-slate-700 hover:bg-slate-50'
          }`}
        >
          <span>{comp.contractor_name}</span>
          <span class={`px-1.5 py-0.2 rounded-full text-[10px] tabular-nums ${active ? 'bg-white/20 text-white' : 'bg-[#0080FF]/15 text-[#0080FF]'}`}>
            {comp.orders_count} OT · {comp.technicians_count} téc.
          </span>
        </button>
      {/each}
    </div>
  {/if}

  <!-- CONTENIDO PRINCIPAL -->
  <div
    class={`flex-1 lg:min-h-0 border rounded-xl overflow-hidden flex flex-col ${
      appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'
    }`}
  >
    {#if errorText}
      <div class="p-4 text-xs text-rose-400 font-medium">{errorText}</div>
    {:else if loading && !data}
      <div class="flex-1 flex flex-col items-center justify-center gap-2.5 py-12">
        <div class="w-8 h-8 border-2 border-[#0080FF]/30 border-t-[#0080FF] rounded-full animate-spin"></div>
        <span class="text-xs text-slate-400">Cargando visibilidad en campo...</span>
      </div>
    {:else if sortedOrders.length === 0}
      <div class="flex-1 flex items-center justify-center p-6">
        <EmptyState
          message="Sin órdenes asignadas en campo"
          hint="No hay OTs activas asignadas a técnicos que coincidan con los filtros actuales."
          isDarkMode={appSession.isDarkMode}
        />
      </div>
    {:else if viewMode === 'flat'}
      <!-- VISUALIZACIÓN PLANA MÓVIL / TABLET (< 1024px) -->
      <div class="lg:hidden grid grid-cols-1 md:grid-cols-2 gap-2.5 p-2.5">
        {#each sortedOrders as row, idx (row.id)}
          <div class={`rounded-xl border p-3 space-y-2 ${
            appSession.isDarkMode ? 'bg-[#091020] border-slate-800' : 'bg-slate-50/70 border-slate-200'
          }`}>
            <div class="flex items-start justify-between gap-2">
              <div class="min-w-0">
                <div class="flex flex-wrap items-center gap-1.5">
                  <span class="text-[10px] font-mono text-slate-400 tabular-nums">#{idx + 1}</span>
                  <span class="font-bold text-[#0080FF] tabular-nums text-xs">{row.customer_code}</span>
                  <button
                    type="button"
                    onclick={() => void handleCopyText(row.customer_code, `c-${row.id}`)}
                    class="p-1.5 -m-1 lg:p-0 lg:m-0 text-[10px] text-slate-400 hover:text-[#0080FF] cursor-pointer"
                    title="Copiar código"
                  >
                    {copiedKey === `c-${row.id}` ? '✓' : '⧉'}
                  </button>
                  {#if row.source_system}
                    <span class={`px-1.5 py-0.5 rounded-full text-[9px] font-medium ${getSystemBadgeClass(row.source_system)}`}>
                      {row.source_system}
                    </span>
                  {/if}
                </div>
                <div class="text-[10px] text-slate-400 tabular-nums">
                  Tk: {row.sequential || '—'} · Prog: {row.scheduled_date ? formatDate(row.scheduled_date) : 'Sin fecha'}
                </div>
              </div>
              <div class="flex flex-col items-end gap-0.5 flex-shrink-0">
                {@render fvElapsedBadge(row.days_elapsed)}
                {#if row.mct_status_name}
                  <span class="text-[10px] text-slate-400">{row.mct_status_name}</span>
                {/if}
              </div>
            </div>

            <div>
              <div class={`font-semibold text-xs ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>
                {row.customer_name || 'Sin Nombre'}
              </div>
              <div class="flex flex-wrap items-center gap-1.5 mt-1">
                <span class="px-2 py-0.5 rounded-full text-[10px] font-semibold inline-block" style={getOrderTypeBadgeStyle(row.order_type)}>
                  {row.order_type}
                </span>
                <span class={getPlanPillClass(row.plan_name, true)} title={formatFieldVisibilityPlan(row.plan_name)}>
                  {formatFieldVisibilityPlan(row.plan_name)}
                </span>
                {#if row.order_reason}
                  <span class="text-[10px] text-slate-400 truncate max-w-full">{row.order_reason}</span>
                {/if}
              </div>
            </div>

            <div class={`text-[11px] px-2.5 py-1.5 rounded-lg border space-y-0.5 ${
              appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'
            }`}>
              <div class="flex flex-wrap items-center justify-between gap-1.5">
                <span class={`font-semibold ${row.contractor_id ? (appSession.isDarkMode ? 'text-indigo-300' : 'text-indigo-700') : (appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700')}`}>
                  {row.contractor_name}
                </span>
                <span class={`font-semibold ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>
                  {row.scheduled_technician_name}
                </span>
              </div>
              <div class="text-[10px] text-slate-400 flex flex-wrap items-center gap-1">
                <span class={`font-semibold ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>{row.colonia || 'Sin Barrio'}</span>
                <span>·</span>
                <span class="text-sky-400 font-semibold">{row.base_name || row.base_code || 'Sin base'}</span>
                <span>·</span>
                <span>{row.sector_name || 'Sin sector'}</span>
              </div>
            </div>

            {#if showAddressAndNotes && (row.address_detail || row.origin_notes)}
              <div class="text-[10px] space-y-0.5">
                {#if row.address_detail}
                  <div class={appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}>{row.address_detail}</div>
                {/if}
                {#if row.origin_notes}
                  <div class="text-amber-400/90">Obs: {row.origin_notes}</div>
                {/if}
              </div>
            {/if}
          </div>
        {/each}
      </div>

      <!-- VISUALIZACIÓN PLANA DESKTOP (>= 1024px) -->
      <div class="hidden lg:block flex-1 min-h-0 overflow-auto">
        <table class="w-full text-left border-collapse">
          <thead
            class={`sticky top-0 z-10 text-[10px] uppercase tracking-wider font-bold border-b ${
              appSession.isDarkMode
                ? 'bg-[#091020] border-slate-800 text-slate-400'
                : 'bg-slate-50 border-slate-200 text-slate-500'
            }`}
          >
            <tr>
              <th class="py-2.5 px-3 text-center w-10">#</th>
              <th class="py-2.5 px-3">Empresa / Proveedor</th>
              <th class="py-2.5 px-3">Técnico Asignado</th>
              <th class="py-2.5 px-3 text-center">Fecha Prog.</th>
              <th class="py-2.5 px-3 text-center">Antig. / Sit.</th>
              <th class="py-2.5 px-3">Código / Ticket</th>
              <th class="py-2.5 px-3">Cliente</th>
              <th class="py-2.5 px-3">Tipo de Orden</th>
              <th class="py-2.5 px-3">Plan / Paquete</th>
              <th class="py-2.5 px-3">Ubicación</th>
              {#if showAddressAndNotes}
                <th class="py-2.5 px-3">Dirección / Notas</th>
              {/if}
            </tr>
          </thead>
          <tbody class={`divide-y text-xs ${appSession.isDarkMode ? 'divide-slate-800/70' : 'divide-slate-100'}`}>
            {#each sortedOrders as row, idx (row.id)}
              <tr class={appSession.isDarkMode ? 'hover:bg-slate-800/35' : 'hover:bg-slate-50'}>
                <td class="py-2 px-3 text-center text-[11px] text-slate-400 tabular-nums">{idx + 1}</td>
                <td class="py-2 px-3">
                  <span
                    class={`font-semibold text-[11px] ${
                      row.contractor_id
                        ? appSession.isDarkMode
                          ? 'text-indigo-300'
                          : 'text-indigo-700'
                        : appSession.isDarkMode
                          ? 'text-slate-300'
                          : 'text-slate-700'
                    }`}
                  >
                    {row.contractor_name}
                  </span>
                </td>
                <td class="py-2 px-3">
                  <div class={`font-semibold text-[11px] ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>
                    {row.scheduled_technician_name}
                  </div>
                  {#if row.scheduled_technician_code}
                    <div class="text-[10px] text-slate-400 font-mono">{row.scheduled_technician_code}</div>
                  {/if}
                </td>
                <td class={`py-2 px-3 text-center text-[11px] font-medium tabular-nums ${appSession.isDarkMode ? 'text-emerald-400' : 'text-emerald-700'}`}>
                  {row.scheduled_date ? formatDate(row.scheduled_date) : 'Sin fecha'}
                </td>
                <td class="py-2 px-3 text-center">
                  {@render fvElapsedBadge(row.days_elapsed)}
                  {#if row.mct_status_name}
                    <div class="text-[10px] text-slate-400 mt-0.5">{row.mct_status_name}</div>
                  {/if}
                </td>
                <td class="py-2 px-3 whitespace-nowrap">
                  <div class="flex items-center gap-1.5">
                    <span class="font-semibold text-[#0080FF] tabular-nums text-[11px]">{row.customer_code}</span>
                    <button
                      type="button"
                      onclick={() => void handleCopyText(row.customer_code, `c-${row.id}`)}
                      class="text-[10px] text-slate-400 hover:text-[#0080FF] cursor-pointer"
                      title="Copiar código"
                    >
                      {copiedKey === `c-${row.id}` ? '✓' : '⧉'}
                    </button>
                    {#if row.source_system}
                      <span class={`px-1.5 py-0.5 rounded-full text-[9px] font-medium ${getSystemBadgeClass(row.source_system)}`}>
                        {row.source_system}
                      </span>
                    {/if}
                  </div>
                  <div class="text-[10px] text-slate-400 tabular-nums">Tk: {row.sequential || '—'}</div>
                </td>
                <td class="py-2 px-3 max-w-[200px]">
                  <div
                    class={`font-medium text-[11px] line-clamp-2 ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}
                    title={row.customer_name || ''}
                  >
                    {row.customer_name || 'Sin Nombre'}
                  </div>
                </td>
                <td class="py-2 px-3">
                  <span class="px-2 py-0.5 rounded-full text-[10px] font-semibold inline-block" style={getOrderTypeBadgeStyle(row.order_type)}>
                    {row.order_type}
                  </span>
                  {#if row.order_reason}
                    <div class="text-[10px] text-slate-400 truncate max-w-[180px] mt-0.5" title={row.order_reason}>
                      {row.order_reason}
                    </div>
                  {/if}
                </td>
                <td class="py-2 px-3 max-w-[190px]">
                  <span class={getPlanPillClass(row.plan_name)} title={formatFieldVisibilityPlan(row.plan_name)}>
                    {formatFieldVisibilityPlan(row.plan_name)}
                  </span>
                </td>
                <td class="py-2 px-3">
                  <div class={`font-semibold text-[11px] truncate max-w-[180px] ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>
                    {row.colonia || 'Sin Barrio'}
                  </div>
                  <div class="text-[10px] text-slate-400 flex items-center gap-1 flex-wrap mt-0.5">
                    <span class="text-sky-400 font-semibold">{row.base_name || row.base_code || 'Sin base'}</span>
                    <span>·</span>
                    <span>{row.sector_name || 'Sin sector'}</span>
                  </div>
                </td>
                {#if showAddressAndNotes}
                  <td class="py-2 px-3 max-w-[240px] text-[10px]">
                    {#if row.address_detail}
                      <div class={appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}>{row.address_detail}</div>
                    {/if}
                    {#if row.origin_notes}
                      <div class="text-amber-400/90 mt-0.5">Obs: {row.origin_notes}</div>
                    {/if}
                    {#if !row.address_detail && !row.origin_notes}
                      <span class="text-slate-500">—</span>
                    {/if}
                  </td>
                {/if}
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {:else}
      <!-- VISTA AGRUPADA POR EMPRESA Y TÉCNICO -->
      <div class="flex-1 lg:min-h-0 lg:overflow-auto p-2.5 sm:p-3 space-y-4">
        {#each groupedCompanies as comp (comp.companyKey)}
          <div class={`border rounded-xl overflow-hidden ${appSession.isDarkMode ? 'border-slate-800 bg-[#091020]' : 'border-slate-200 bg-slate-50/70'}`}>
            <div class="px-3 sm:px-4 py-2.5 bg-[#0F2942] text-white flex flex-wrap items-center justify-between gap-2">
              <div class="font-bold text-xs tracking-wide">{comp.contractorName}</div>
              <div class="flex items-center gap-2 text-[11px]">
                <span class="px-2 py-0.5 rounded-full bg-white/15 font-semibold tabular-nums">{comp.totalOrders} OT(s)</span>
                <span class="px-2 py-0.5 rounded-full bg-sky-500/30 font-semibold tabular-nums">{comp.technicians.length} Técnico(s)</span>
              </div>
            </div>

            <div class="p-2.5 sm:p-3 space-y-3">
              {#each comp.technicians as tech (tech.technicianId)}
                <div class={`border rounded-lg overflow-hidden ${appSession.isDarkMode ? 'border-slate-800 bg-[#0d1424]' : 'border-slate-200 bg-white'}`}>
                  <div class={`px-3 py-2 border-b flex items-center justify-between text-xs font-semibold ${
                    appSession.isDarkMode ? 'border-slate-800 bg-sky-950/30 text-sky-300' : 'border-slate-200 bg-sky-50 text-sky-900'
                  }`}>
                    <span class="truncate pr-2">{tech.technicianName}</span>
                    <span class="text-[11px] tabular-nums flex-shrink-0">{tech.orders.length} OT(s)</span>
                  </div>
                  <!-- Móvil (< 768px): filas compactas apiladas -->
                  <div class={`md:hidden divide-y ${appSession.isDarkMode ? 'divide-slate-800/60' : 'divide-slate-100'}`}>
                    {#each tech.orders as r, i (r.id)}
                      <div class="p-2.5 space-y-1 text-[11px]">
                        <div class="flex items-center justify-between gap-2">
                          <div class="flex items-center gap-1.5 min-w-0">
                            <span class="text-slate-400 font-mono">#{i + 1}</span>
                            <span class="font-semibold text-[#0080FF] tabular-nums">{r.customer_code}</span>
                            <span class="text-slate-400 tabular-nums truncate">· Tk {r.sequential || '—'}</span>
                          </div>
                          <span class="tabular-nums text-[10px] font-medium flex-shrink-0">{r.scheduled_date ? formatDate(r.scheduled_date) : 'Sin fecha'}</span>
                        </div>
                        <div class="font-medium">{r.customer_name || 'Sin Nombre'}</div>
                        <div class="flex flex-wrap items-center gap-1.5">
                          <span class="px-2 py-0.5 rounded-full text-[10px] font-semibold" style={getOrderTypeBadgeStyle(r.order_type)}>
                            {r.order_type}
                          </span>
                          <span class={getPlanPillClass(r.plan_name, true)} title={formatFieldVisibilityPlan(r.plan_name)}>
                            {formatFieldVisibilityPlan(r.plan_name)}
                          </span>
                          <span class="text-[10px] text-slate-400">
                            {r.colonia || 'Sin Barrio'} · <span class="text-sky-400">{r.base_name || r.base_code || ''}</span>
                          </span>
                        </div>
                        {#if showAddressAndNotes && (r.address_detail || r.origin_notes)}
                          <div class="text-[10px] text-slate-400">
                            {[r.address_detail, r.origin_notes].filter(Boolean).join(' · ')}
                          </div>
                        {/if}
                      </div>
                    {/each}
                  </div>
                  <!-- Tablet y Escritorio (>= 768px) -->
                  <div class="hidden md:block overflow-x-auto">
                    <table class="w-full text-left border-collapse text-[11px]">
                      <thead class={appSession.isDarkMode ? 'text-slate-400 bg-white/[0.02]' : 'text-slate-500 bg-slate-50'}>
                        <tr>
                          <th class="py-1.5 px-3 w-8 text-center">#</th>
                          <th class="py-1.5 px-3">Fecha Prog.</th>
                          <th class="py-1.5 px-3">Código / Ticket</th>
                          <th class="py-1.5 px-3">Cliente</th>
                          <th class="py-1.5 px-3">Tipo de Orden</th>
                          <th class="py-1.5 px-3">Plan / Paquete</th>
                          <th class="py-1.5 px-3">Ubicación</th>
                          {#if showAddressAndNotes}
                            <th class="py-1.5 px-3">Dirección / Notas</th>
                          {/if}
                        </tr>
                      </thead>
                      <tbody class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800/60' : 'divide-slate-100'}`}>
                        {#each tech.orders as r, i (r.id)}
                          <tr>
                            <td class="py-1.5 px-3 text-center text-slate-400 tabular-nums">{i + 1}</td>
                            <td class="py-1.5 px-3 tabular-nums font-medium">{r.scheduled_date ? formatDate(r.scheduled_date) : 'Sin fecha'}</td>
                            <td class="py-1.5 px-3 whitespace-nowrap">
                              <span class="font-semibold text-[#0080FF] tabular-nums">{r.customer_code}</span>
                              <span class="text-slate-400 ml-1 tabular-nums">· Tk {r.sequential || '—'}</span>
                            </td>
                            <td class="py-1.5 px-3 font-medium">{r.customer_name || 'Sin Nombre'}</td>
                            <td class="py-1.5 px-3">
                              <span class="px-2 py-0.5 rounded-full text-[10px] font-semibold" style={getOrderTypeBadgeStyle(r.order_type)}>
                                {r.order_type}
                              </span>
                            </td>
                            <td class="py-1.5 px-3 max-w-[190px]">
                              <span class={getPlanPillClass(r.plan_name)} title={formatFieldVisibilityPlan(r.plan_name)}>
                                {formatFieldVisibilityPlan(r.plan_name)}
                              </span>
                            </td>
                            <td class="py-1.5 px-3 max-w-[340px]">
                              <div class="truncate">
                                {r.colonia || 'Sin Barrio'}{#if r.address_detail} · <span class={appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}>{r.address_detail}</span>{/if} · <span class="text-sky-400">{r.base_name || r.base_code || ''}</span>
                              </div>
                            </td>
                            {#if showAddressAndNotes}
                              <td class="py-1.5 px-3 text-[10px] text-slate-400">
                                {[r.address_detail, r.origin_notes].filter(Boolean).join(' · ') || '—'}
                              </td>
                            {/if}
                          </tr>
                        {/each}
                      </tbody>
                    </table>
                  </div>
                </div>
              {/each}
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </div>
</div>
