<script lang="ts">
  import { onMount } from 'svelte';
  import LazyView from '../LazyView.svelte';
  import SearchableTechSelect from '../SearchableTechSelect.svelte';
  import EmptyState from '../components/EmptyState.svelte';
  import ModalShell from '../components/ModalShell.svelte';
  import OrdexaSelect, { type OrdexaSelectOption } from '../components/OrdexaSelect.svelte';
  import PaginationBar from '../components/PaginationBar.svelte';
  import SingleFilterDropdown, { type SingleFilterOption } from '../SingleFilterDropdown.svelte';
  import {
    getChecklistResultBadgeClasses,
    getChecklistResultLabel,
    isTemplateBase100Complete,
    type LiveAnswerDraft,
  } from '../checklistScoring';
  import { formatIsoDate } from '../dateFormat';
  import { sanitizeHexColor } from '../filterUtils';
  import { formatBytesCompact } from '../imageCompression';
  import { buildChecklistTechSelectItem } from '../uiHelpers';
  import { appSession, type ChecklistSubtab } from '../state/appSession.svelte';
  import { catalogsStore } from '../state/catalogsStore.svelte';
  import { checklistsStore } from '../state/checklistsStore.svelte';
  import type { ChecklistAnswerState } from '../types';

  const loadChecklistConfigTab = () => import('./ChecklistConfigTab.svelte');
  const loadChecklistDetailModal = () => import('./ChecklistDetailModal.svelte');

  type HistoryInnerTab = 'list' | 'ranking';
  let historyInnerTab = $state<HistoryInnerTab>('list');

  let cameraInputEl: HTMLInputElement | undefined = $state();
  let galleryInputEl: HTMLInputElement | undefined = $state();
  let activePhotoTargetItemId = $state<string>('');
  let collapsedCats = $state<Record<string, boolean>>({});
  let showCategoryBreakdown = $state<boolean>(false);
  let showSidebarFullGallery = $state<boolean>(false);
  let lastSessionGen = appSession.sessionGeneration;

  $effect(() => {
    const gen = appSession.sessionGeneration;
    if (gen !== lastSessionGen) {
      lastSessionGen = gen;
      collapsedCats = {};
      showCategoryBreakdown = false;
      showSidebarFullGallery = false;
      activePhotoTargetItemId = '';
      historyInnerTab = 'list';
    }
  });

  function toggleCategoryCollapse(catId: string) {
    collapsedCats = { ...collapsedCats, [catId]: !collapsedCats[catId] };
  }

  function setAllCategoriesCollapsed(collapse: boolean) {
    const next: Record<string, boolean> = {};
    for (const cat of currentTemplate?.categories ?? []) {
      next[cat.id] = collapse;
    }
    collapsedCats = next;
  }

  let scopedBases = $derived.by(() => {
    const user = appSession.currentUser;
    if (!user || user.all_bases) return catalogsStore.bases;
    const allowed = new Set(user.allowed_bases.map((b) => b.id));
    return catalogsStore.bases.filter((b) => allowed.has(b.id));
  });

  let filteredTechs = $derived.by(() => {
    const all = catalogsStore.allTechnicians.filter((t) => t.is_active);
    const sel = appSession.selectedBases;
    if (sel.size === 0) return all;
    return all.filter((t) => {
      const code = catalogsStore.bases.find((b) => b.id === t.base_id)?.code || '';
      const name = t.base_name || '';
      const matches = (code && sel.has(code)) || (name && sel.has(name));
      return appSession.baseFilterMode === 'exclude' ? !matches : matches;
    });
  });

  let baseCodeById = $derived.by(() => {
    const map = new Map<string, string>();
    for (const b of catalogsStore.bases) {
      if (b.id && b.code) map.set(b.id, b.code);
    }
    return map;
  });

  let techSelectItems = $derived(
    filteredTechs.map((t) => buildChecklistTechSelectItem(t, baseCodeById))
  );

  let selectedTech = $derived(
    catalogsStore.allTechnicians.find((t) => t.id === checklistsStore.selectedTechId) ?? null
  );

  let assistantSelectItems = $derived.by(() => {
    const excluded = new Set(checklistsStore.selectedAssistantIds);
    if (checklistsStore.selectedTechId) {
      excluded.add(checklistsStore.selectedTechId);
    }
    const candidates = filteredTechs
      .filter((t) => !excluded.has(t.id))
      .sort((a, b) => {
        const ra = a.crew_role === 'AUXILIAR' ? 0 : 1;
        const rb = b.crew_role === 'AUXILIAR' ? 0 : 1;
        if (ra !== rb) return ra - rb;
        return a.full_name.localeCompare(b.full_name, 'es', { sensitivity: 'base' });
      });
    return candidates.map((t) => buildChecklistTechSelectItem(t, baseCodeById));
  });

  let selectedAssistantObjects = $derived(
    checklistsStore.selectedAssistantIds
      .map((id) => catalogsStore.allTechnicians.find((t) => t.id === id))
      .filter((t): t is NonNullable<typeof t> => Boolean(t))
  );

  let currentTemplate = $derived(checklistsStore.selectedApplyTemplate);
  let liveScore = $derived(checklistsStore.liveScore);
  let allApplyItems = $derived.by(() => {
    if (!currentTemplate) return [];
    const list: Array<{ id: string; label: string; require_photo: boolean; categoryName: string }> = [];
    for (const cat of currentTemplate.categories) {
      for (const item of cat.items) {
        if (!item.is_active) continue;
        list.push({
          id: item.id,
          label: item.label,
          require_photo: item.require_photo,
          categoryName: cat.name,
        });
      }
    }
    return list;
  });

  let applyTemplateOptions = $derived<OrdexaSelectOption[]>(
    checklistsStore.activeTemplates.map((tpl) => ({
      value: tpl.id,
      label: tpl.name,
      badge: `Base 100% (${tpl.categories.length} cat.)`,
      dotColor: tpl.audit_type_color || undefined,
    }))
  );

  let applyBaseOptions = $derived<OrdexaSelectOption[]>([
    { value: '', label: '-- Seleccionar base --' },
    ...scopedBases.map((b) => ({ value: b.id, label: b.name })),
  ]);

  let photoItemSelectOptions = $derived<OrdexaSelectOption[]>([
    { value: '', label: 'General' },
    ...allApplyItems.map((it) => ({
      value: it.id,
      label: `${it.require_photo ? '[Req] ' : ''}${it.label}`,
      badge: it.categoryName,
    })),
  ]);

  let historyAuditTypeOptions = $derived<SingleFilterOption[]>([
    { id: '', label: 'Todos' },
    ...checklistsStore.auditTypes.map((at) => ({
      id: at.id,
      label: at.name,
      dotColor: at.color || undefined,
      sublabel: `${at.templates_count}`,
    })),
  ]);

  let historyTemplateOptions = $derived<SingleFilterOption[]>([
    { id: '', label: 'Todas' },
    ...checklistsStore.templates
      .filter((t) => !checklistsStore.historyAuditTypeId || t.audit_type_id === checklistsStore.historyAuditTypeId)
      .map((tpl) => ({
        id: tpl.id,
        label: tpl.name,
        dotColor: tpl.audit_type_color || undefined,
        description: tpl.audit_type_name || undefined,
      })),
  ]);

  const HISTORY_RESULT_OPTIONS: SingleFilterOption[] = [
    { id: '', label: 'Todos' },
    { id: 'APROBADO', label: 'Aprobado' },
    { id: 'APROBADO_OBS', label: 'Aprobado c/ Obs.' },
    { id: 'BAJO_META', label: 'Bajo Meta' },
    { id: 'REPROBADO_CRITICO', label: 'Reprobado Crítico' },
    { id: 'AUSENTE', label: 'Ausente (0%)' },
  ];

  const HISTORY_WORKFLOW_OPTIONS: SingleFilterOption[] = [
    { id: '', label: 'Todos' },
    { id: 'FINALIZADA', label: 'Finalizadas' },
    { id: 'EN_CURSO', label: 'En Curso' },
    { id: 'REABIERTA', label: 'Reabiertas' },
    { id: 'PENDIENTE_REAPERTURA', label: 'Reapertura Pendiente' },
  ];

  let generalExistingPhotos = $derived(
    checklistsStore.existingAttachments.filter(
      (a) =>
        !checklistsStore.removedAttachmentIds.includes(a.id) &&
        !(a.id in checklistsStore.existingAttachmentItemOverrides
          ? checklistsStore.existingAttachmentItemOverrides[a.id]
          : a.item_id)
    )
  );
  let generalPendingPhotos = $derived(checklistsStore.pendingPhotos.filter((p) => !p.itemId));
  let totalAllSidebarPhotos = $derived(
    checklistsStore.existingAttachments.filter(
      (a) => !checklistsStore.removedAttachmentIds.includes(a.id)
    ).length + checklistsStore.pendingPhotos.length
  );

  onMount(() => {
    if (!appSession.isChecklistSubtabAllowed(appSession.checklistSubtab)) {
      appSession.checklistSubtab = appSession.getFirstAllowedChecklistSubtab();
    }
    if (appSession.pendingChecklistWorkflowFilter) {
      checklistsStore.historyWorkflowStatus = appSession.pendingChecklistWorkflowFilter;
      appSession.pendingChecklistWorkflowFilter = null;
      if (appSession.isChecklistSubtabAllowed('history')) {
        appSession.checklistSubtab = 'history';
      }
    }
    const pendingOpenId = appSession.pendingOpenChecklistInspectionId;
    if (pendingOpenId) {
      appSession.pendingOpenChecklistInspectionId = null;
      if (appSession.isChecklistSubtabAllowed('history')) {
        appSession.checklistSubtab = 'history';
      }
    }
    if (catalogsStore.allTechnicians.length === 0) {
      void catalogsStore.loadTechnicians();
    }
    if (catalogsStore.bases.length === 0) {
      void catalogsStore.loadBases();
    }
    void checklistsStore.loadAuditTypes();
    void checklistsStore.loadTemplates();
    void checklistsStore.loadInspections(Boolean(pendingOpenId));
    if (pendingOpenId) {
      void checklistsStore.openInspectionDetail(pendingOpenId);
    }
  });

  $effect(() => {
    if (checklistsStore.isSessionUnlocked) return;
    if (
      filteredTechs.length > 0 &&
      !filteredTechs.some((t) => t.id === checklistsStore.selectedTechId)
    ) {
      checklistsStore.selectedTechId = filteredTechs[0].id;
    }
  });

  $effect(() => {
    if (checklistsStore.isSessionUnlocked) return;
    if (selectedTech && selectedTech.base_id) {
      checklistsStore.selectedBaseId = selectedTech.base_id;
    } else if (scopedBases.length === 1) {
      checklistsStore.selectedBaseId = scopedBases[0].id;
    }
  });

  $effect(() => {
    const _tech = checklistsStore.selectedTechId;
    const _tpl = checklistsStore.selectedTemplateId;
    const _date = checklistsStore.inspectionDate;
    const _unlocked = checklistsStore.isSessionUnlocked;
    const _tab = appSession.checklistSubtab;
    if (_tab === 'apply' && !_unlocked && _tech && _tpl && _date) {
      void checklistsStore.checkExistingForSelection();
    }
  });

  function switchSubtab(sub: ChecklistSubtab) {
    if (!appSession.isChecklistSubtabAllowed(sub)) return;
    appSession.checklistSubtab = sub;
    if (sub === 'history' && !checklistsStore.inspectionsData) {
      void checklistsStore.loadInspections();
    }
    if (sub === 'config') {
      void Promise.all([
        checklistsStore.loadAuditTypes(true),
        checklistsStore.loadTemplates(true),
      ]);
    }
  }

  function triggerPhotoUpload(mode: 'camera' | 'gallery', targetItemId = '') {
    activePhotoTargetItemId = targetItemId;
    if (mode === 'camera') {
      cameraInputEl?.click();
    } else {
      galleryInputEl?.click();
    }
  }

  async function handleFileSelection(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    if (!input.files || input.files.length === 0) return;
    const files = Array.from(input.files);
    const targetId = activePhotoTargetItemId;
    activePhotoTargetItemId = '';
    try {
      await checklistsStore.addFieldPhotos(files, targetId);
    } finally {
      input.value = '';
    }
  }

  function workflowMiniBadge(wf: string, reopenStatus?: string | null): { text: string; cls: string } | null {
    if (reopenStatus === 'PENDIENTE') {
      return { text: 'Reap. Pend.', cls: 'bg-amber-500/20 text-amber-300 border-amber-500/40' };
    }
    if (wf === 'EN_CURSO') {
      return { text: 'En Curso', cls: 'bg-sky-500/20 text-sky-300 border-sky-500/40' };
    }
    if (wf === 'REABIERTA') {
      return { text: 'Reabierta', cls: 'bg-amber-500/20 text-amber-300 border-amber-500/40' };
    }
    return null;
  }

  function scoreBarColor(status: string): string {
    if (status === 'REPROBADO_CRITICO' || status === 'AUSENTE') return '#EF4444';
    if (status === 'BAJO_META') return '#F59E0B';
    if (status === 'APROBADO_OBS') return '#0EA5E9';
    return '#10B981';
  }

  function stateBtnClass(current: ChecklistAnswerState, btnState: ChecklistAnswerState): string {
    const active = current === btnState;
    if (!active) {
      return appSession.isDarkMode
        ? 'border-slate-700 bg-[#060a14] text-slate-400 hover:text-white'
        : 'border-slate-200 bg-slate-50 text-slate-600 hover:bg-slate-100';
    }
    if (btnState === 'pass') {
      return appSession.isDarkMode
        ? 'border-emerald-500 bg-emerald-500/20 text-emerald-300 font-bold'
        : 'border-emerald-600 bg-emerald-50 text-emerald-700 font-bold';
    }
    if (btnState === 'minor') {
      return appSession.isDarkMode
        ? 'border-sky-500 bg-sky-500/20 text-sky-300 font-bold'
        : 'border-sky-600 bg-sky-50 text-sky-700 font-bold';
    }
    if (btnState === 'obs') {
      return appSession.isDarkMode
        ? 'border-amber-500 bg-amber-500/20 text-amber-300 font-bold'
        : 'border-amber-600 bg-amber-50 text-amber-800 font-bold';
    }
    if (btnState === 'fail') {
      return appSession.isDarkMode
        ? 'border-rose-500 bg-rose-500/20 text-rose-300 font-bold'
        : 'border-rose-600 bg-rose-50 text-rose-700 font-bold';
    }
    return appSession.isDarkMode
      ? 'border-slate-500 bg-slate-800 text-slate-200 font-bold'
      : 'border-slate-400 bg-slate-200 text-slate-800 font-bold';
  }

  let hasActiveHistoryFilters = $derived(
    Boolean(
      checklistsStore.historySearch.trim() ||
        checklistsStore.historyTechId ||
        checklistsStore.historyAuditTypeId ||
        checklistsStore.historyTemplateId ||
        checklistsStore.historyResultStatus ||
        checklistsStore.historyWorkflowStatus ||
        checklistsStore.historyDateFrom ||
        checklistsStore.historyDateTo
    )
  );

  function clearHistoryFilters() {
    checklistsStore.historySearch = '';
    checklistsStore.historyTechId = '';
    checklistsStore.historyAuditTypeId = '';
    checklistsStore.historyTemplateId = '';
    checklistsStore.historyResultStatus = '';
    checklistsStore.historyWorkflowStatus = '';
    checklistsStore.historyDateFrom = '';
    checklistsStore.historyDateTo = '';
    void checklistsStore.loadInspections(true);
  }
</script>

{#snippet assistantAttendanceRows(editable: boolean)}
  {#if selectedAssistantObjects.length > 0}
    <div class="space-y-1.5 pt-1">
      {#each selectedAssistantObjects as asst (asst.id)}
        {@const att = checklistsStore.assistantAttendanceById[asst.id] ?? { attendanceStatus: 'PRESENTE', absenceNote: '' }}
        {@const isAsstAbsent = att.attendanceStatus === 'AUSENTE'}
        <div class={`rounded-lg border px-2.5 py-1.5 space-y-1.5 ${
          isAsstAbsent
            ? appSession.isDarkMode
              ? 'bg-amber-950/20 border-amber-500/40'
              : 'bg-amber-50 border-amber-300'
            : appSession.isDarkMode
              ? 'bg-[#060a14] border-slate-800'
              : 'bg-slate-50 border-slate-200'
        }`}>
          <div class="flex flex-wrap items-center justify-between gap-1.5">
            <div class="min-w-0 flex-1 flex items-center gap-1.5">
              <span class="text-[11px] font-semibold truncate">{asst.full_name}</span>
              <span class="text-[10px] text-slate-400 shrink-0">({asst.crew_role === 'AUXILIAR' ? 'Aux.' : 'Líder'})</span>
            </div>
            <div class="flex items-center gap-1 shrink-0">
              {#if editable}
                <div class={`inline-flex rounded-md border p-0.5 text-[10px] font-semibold ${
                  appSession.isDarkMode ? 'border-slate-700 bg-[#0d1424]' : 'border-slate-300 bg-white'
                }`}>
                  <button
                    type="button"
                    onclick={() => checklistsStore.setAssistantAttendance(asst.id, 'PRESENTE')}
                    class={`px-2 py-0.5 rounded transition cursor-pointer ${
                      !isAsstAbsent
                        ? 'bg-emerald-600 text-white'
                        : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                    }`}
                  >
                    Presente
                  </button>
                  <button
                    type="button"
                    onclick={() => checklistsStore.setAssistantAttendance(asst.id, 'AUSENTE')}
                    class={`px-2 py-0.5 rounded transition cursor-pointer ${
                      isAsstAbsent
                        ? 'bg-amber-600 text-white'
                        : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                    }`}
                  >
                    Ausente
                  </button>
                </div>
                <button
                  type="button"
                  onclick={() => checklistsStore.removeAssistant(asst.id)}
                  aria-label={`Quitar a ${asst.full_name}`}
                  class="px-1.5 py-0.5 text-xs text-slate-400 hover:text-rose-400 cursor-pointer font-bold"
                >
                  ✕
                </button>
              {:else}
                <span class={`px-2 py-0.5 rounded-full text-[10px] font-bold border ${
                  isAsstAbsent
                    ? appSession.isDarkMode ? 'bg-amber-500/15 border-amber-500/40 text-amber-300' : 'bg-amber-100 border-amber-300 text-amber-800'
                    : appSession.isDarkMode ? 'bg-emerald-500/15 border-emerald-500/35 text-emerald-300' : 'bg-emerald-50 border-emerald-300 text-emerald-700'
                }`}>
                  {isAsstAbsent ? 'Ausente' : 'Presente'}
                </span>
              {/if}
            </div>
          </div>
          {#if isAsstAbsent}
            {#if editable}
              <input
                type="text"
                maxlength={250}
                value={att.absenceNote}
                oninput={(e) => checklistsStore.setAssistantAbsenceNote(asst.id, (e.currentTarget as HTMLInputElement).value)}
                placeholder="Motivo de ausencia (opcional, ej. Incapacidad / Faltó)..."
                class={`w-full rounded-md border px-2 py-1 text-[11px] ${
                  appSession.isDarkMode
                    ? 'bg-[#0b1220] border-amber-500/35 text-amber-100 placeholder:text-slate-500'
                    : 'bg-white border-amber-300 text-slate-900 placeholder:text-slate-400'
                }`}
              />
            {:else if att.absenceNote}
              <div class="text-[10px] text-amber-400">Motivo: {att.absenceNote}</div>
            {/if}
          {/if}
        </div>
      {/each}
    </div>
  {/if}
{/snippet}

<div class="space-y-2.5 w-full min-w-0">
  <!-- Barra superior compacta de submódulos -->
  <div class={`rounded-xl border px-3 py-2 flex flex-col sm:flex-row sm:items-center justify-between gap-2 ${
    appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'
  }`}>
    <h2 class="text-sm font-bold truncate min-w-0">Checklists e Inspecciones</h2>

    <div
      role="tablist"
      aria-label="Submódulos de Checklists"
      class="flex flex-wrap sm:flex-nowrap items-center gap-1.5 w-full sm:w-auto shrink-0"
    >
      {#if appSession.canApplyChecklists}
        <button
          type="button"
          role="tab"
          aria-selected={appSession.checklistSubtab === 'apply'}
          onclick={() => switchSubtab('apply')}
          class={`flex-1 sm:flex-initial min-w-[92px] px-2.5 sm:px-3 py-2 sm:py-1.5 rounded-lg text-[11px] sm:text-xs font-semibold border whitespace-nowrap transition cursor-pointer flex items-center justify-center gap-1.5 ${
            appSession.checklistSubtab === 'apply'
              ? 'bg-[#0080FF] border-[#0080FF] text-white'
              : appSession.isDarkMode
                ? 'border-slate-700 bg-[#060a14] text-slate-300 hover:bg-slate-800'
                : 'border-slate-200 bg-slate-50 text-slate-700 hover:bg-slate-100'
          }`}
        >
          <span>1. Aplicar</span>
          {#if checklistsStore.isSessionUnlocked}
            <span class="w-1.5 h-1.5 rounded-full bg-emerald-400 animate-pulse"></span>
          {/if}
        </button>
      {/if}

      <button
        type="button"
        role="tab"
        aria-selected={appSession.checklistSubtab === 'history'}
        onclick={() => switchSubtab('history')}
        class={`flex-1 sm:flex-initial min-w-[106px] px-2.5 sm:px-3 py-2 sm:py-1.5 rounded-lg text-[11px] sm:text-xs font-semibold border whitespace-nowrap transition cursor-pointer flex items-center justify-center gap-1 ${
          appSession.checklistSubtab === 'history'
            ? 'bg-[#0080FF] border-[#0080FF] text-white'
            : appSession.isDarkMode
              ? 'border-slate-700 bg-[#060a14] text-slate-300 hover:bg-slate-800'
              : 'border-slate-200 bg-slate-50 text-slate-700 hover:bg-slate-100'
        }`}
      >
        <span>2. Historial</span>
        {#if checklistsStore.inspectionsData}
          <span class="font-mono opacity-85">({checklistsStore.inspectionsData.kpis.total_inspections})</span>
        {/if}
        {#if appSession.canApproveChecklistReopen && (checklistsStore.inspectionsData?.kpis.pending_reopen_count ?? 0) > 0}
          <span class="px-1.5 py-0.2 rounded-full text-[10px] font-mono font-bold bg-amber-500 text-slate-950">
            {checklistsStore.inspectionsData?.kpis.pending_reopen_count}
          </span>
        {/if}
      </button>

      {#if appSession.canManageChecklistTemplates}
        <button
          type="button"
          role="tab"
          aria-selected={appSession.checklistSubtab === 'config'}
          onclick={() => switchSubtab('config')}
          class={`flex-1 sm:flex-initial min-w-[96px] px-2.5 sm:px-3 py-2 sm:py-1.5 rounded-lg text-[11px] sm:text-xs font-semibold border whitespace-nowrap transition cursor-pointer flex items-center justify-center ${
            appSession.checklistSubtab === 'config'
              ? 'bg-[#0080FF] border-[#0080FF] text-white'
              : appSession.isDarkMode
                ? 'border-slate-700 bg-[#060a14] text-slate-300 hover:bg-slate-800'
                : 'border-slate-200 bg-slate-50 text-slate-700 hover:bg-slate-100'
          }`}
        >
          <span>3. Plantillas</span>
        </button>
      {/if}
    </div>
  </div>

  <!-- SUBMÓDULO 1: APLICAR INSPECCIÓN EN CAMPO (MOBILE-FIRST + PC) -->
  {#if appSession.checklistSubtab === 'apply' && appSession.canApplyChecklists}
    {#if checklistsStore.loadingTemplates && !currentTemplate}
      <div class="p-8 text-center text-xs text-slate-400">Cargando plantillas de checklist...</div>
    {:else if !currentTemplate}
      <EmptyState
        isDarkMode={appSession.isDarkMode}
        message="No hay plantillas de checklist activas disponibles."
        hint={appSession.canManageChecklistTemplates
          ? 'Ve a "Plantillas y Puntajes" para crear o activar una plantilla.'
          : 'Solicita a Jefatura o Gerencia activar las plantillas de inspección.'}
      >
        {#if appSession.canManageChecklistTemplates}
          <button
            type="button"
            onclick={() => switchSubtab('config')}
            class="px-3 py-1.5 rounded-lg bg-[#0080FF] text-white text-xs font-semibold cursor-pointer"
          >
            Ir a Plantillas
          </button>
        {/if}
      </EmptyState>
    {:else}
      {@const templateReady100 = isTemplateBase100Complete(currentTemplate)}
      {@const unlocked = checklistsStore.isSessionUnlocked}
      {@const conflict = checklistsStore.existingConflict}
      <!-- Contexto técnico + Candado de inicio + Marcador en vivo -->
      <div class="grid grid-cols-1 lg:grid-cols-12 gap-2.5 sm:gap-3">
        <div class={`lg:col-span-8 rounded-xl border p-2.5 sm:p-3 space-y-2.5 min-w-0 ${
          appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'
        }`}>
          <div class="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
            <div class="min-w-0 space-y-1">
              <label for="chk-apply-tech" class="block text-[11px] font-semibold text-slate-400">
                Técnico Evaluado
              </label>
              <SearchableTechSelect
                id="chk-apply-tech"
                items={techSelectItems}
                bind:value={checklistsStore.selectedTechId}
                allowClear={false}
                disabled={unlocked}
                variant="modal"
                isDarkMode={appSession.isDarkMode}
                placeholder="Buscar por nombre o empresa..."
                emptyLabel="Seleccionar técnico..."
              />
            </div>

            <div class="min-w-0 space-y-1">
              <label for="chk-apply-tpl" class="block text-[11px] font-semibold text-slate-400">
                Plantilla de Checklist
              </label>
              <OrdexaSelect
                id="chk-apply-tpl"
                options={applyTemplateOptions}
                value={currentTemplate.id}
                disabled={unlocked}
                searchable={applyTemplateOptions.length >= 6}
                searchPlaceholder="Buscar plantilla..."
                isDarkMode={appSession.isDarkMode}
                onchange={(nextId) => checklistsStore.selectApplyTemplate(nextId)}
              />
            </div>
          </div>

          <div class={`pt-2 border-t grid grid-cols-2 sm:flex sm:flex-wrap sm:items-end gap-2 text-xs ${
            appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'
          }`}>
            <div class="min-w-0">
              <label for="chk-apply-date" class="block text-[10px] font-medium text-slate-400 mb-0.5">
                Fecha
              </label>
              <input
                id="chk-apply-date"
                type="date"
                disabled={unlocked}
                bind:value={checklistsStore.inspectionDate}
                class={`w-full sm:w-auto rounded-lg border px-2 py-1 text-xs font-mono disabled:opacity-65 ${
                  appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300 text-slate-900'
                }`}
              />
            </div>

            <div class="min-w-0">
              <label for="chk-apply-plate" class="block text-[10px] font-medium text-slate-400 mb-0.5">
                Placa / Vehículo
              </label>
              <input
                id="chk-apply-plate"
                type="text"
                maxlength={80}
                bind:value={checklistsStore.vehiclePlate}
                oninput={() => checklistsStore.persistActiveDraft()}
                placeholder="Opcional"
                class={`w-full sm:w-36 rounded-lg border px-2 py-1 text-xs ${
                  appSession.isDarkMode
                    ? 'bg-[#060a14] border-slate-700 text-white placeholder:text-slate-500'
                    : 'bg-slate-50 border-slate-300 text-slate-900 placeholder:text-slate-400'
                }`}
              />
            </div>

            {#if selectedTech && !selectedTech.base_id}
              <div class="col-span-2 sm:col-span-1 sm:w-44 min-w-0">
                <label for="chk-apply-base" class="block text-[10px] font-semibold text-amber-400 mb-0.5">
                  Base Operativa
                </label>
                <OrdexaSelect
                  id="chk-apply-base"
                  options={applyBaseOptions}
                  bind:value={checklistsStore.selectedBaseId}
                  disabled={unlocked}
                  size="sm"
                  isDarkMode={appSession.isDarkMode}
                />
              </div>
            {/if}

            <!-- Estado / Botón Comenzar o Sesión Activa -->
            <div class="col-span-2 sm:col-span-1 sm:ml-auto flex flex-wrap items-center justify-end gap-2">
              {#if unlocked}
                <span class={`px-2.5 py-1 rounded-lg border text-[11px] font-bold ${
                  checklistsStore.activeWorkflowStatus === 'REABIERTA'
                    ? 'border-amber-500/40 bg-amber-500/15 text-amber-300'
                    : 'border-emerald-500/40 bg-emerald-500/15 text-emerald-300'
                }`}>
                  {checklistsStore.activeWorkflowStatus === 'REABIERTA'
                    ? 'REABIERTA (EDICIÓN)'
                    : 'AUDITORÍA EN CURSO'}
                </span>
                <button
                  type="button"
                  onclick={checklistsStore.exitUnlockedSession}
                  class={`px-2.5 py-1 rounded-lg border text-[11px] font-semibold cursor-pointer ${
                    appSession.isDarkMode
                      ? 'border-rose-500/35 text-rose-300 hover:bg-rose-950/40'
                      : 'border-rose-300 text-rose-700 hover:bg-rose-50'
                  }`}
                >
                  {checklistsStore.activeWorkflowStatus === 'EN_CURSO' ? 'Cancelar / Descartar' : 'Salir de Edición'}
                </button>
              {:else}
                <button
                  type="button"
                  disabled={!selectedTech || !templateReady100 || Boolean(conflict?.exists) || checklistsStore.checkingExisting}
                  onclick={() => (checklistsStore.startConfirmModalOpen = true)}
                  class="w-full sm:w-auto px-4 py-1.5 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-45 text-white text-xs font-bold shadow-sm transition cursor-pointer"
                >
                  Comenzar Auditoría
                </button>
              {/if}
            </div>
          </div>

          {#if !unlocked}
            {#if !templateReady100}
              <div class={`rounded-lg border px-3 py-2 text-xs flex flex-wrap items-center justify-between gap-2 ${
                appSession.isDarkMode ? 'bg-amber-950/25 border-amber-500/40 text-amber-300' : 'bg-amber-50 border-amber-300 text-amber-800'
              }`}>
                <span>Esta plantilla tiene categorías que aún no suman exactamente <strong>100 pts</strong>. Ajústalas antes de iniciar auditoría.</span>
                {#if appSession.canManageChecklistTemplates}
                  <button
                    type="button"
                    onclick={() => {
                      checklistsStore.configTemplateId = currentTemplate.id;
                      switchSubtab('config');
                    }}
                    class="px-2.5 py-1 rounded bg-amber-600 text-white text-[11px] font-bold cursor-pointer"
                  >
                    Ajustar en Plantillas
                  </button>
                {/if}
              </div>
            {:else if conflict?.exists && conflict.existing_id}
              <div class={`rounded-lg border px-3 py-2 text-xs flex flex-wrap items-center justify-between gap-2 ${
                conflict.workflow_status === 'FINALIZADA'
                  ? appSession.isDarkMode ? 'bg-rose-950/25 border-rose-500/40 text-rose-200' : 'bg-rose-50 border-rose-300 text-rose-800'
                  : appSession.isDarkMode ? 'bg-sky-950/25 border-sky-500/40 text-sky-200' : 'bg-sky-50 border-sky-300 text-sky-800'
              }`}>
                <span>
                  {#if conflict.workflow_status === 'FINALIZADA'}
                    Ya existe una auditoría <strong>FINALIZADA</strong> para este técnico y plantilla en esta fecha ({conflict.inspector_name}). No se permiten duplicados.
                  {:else}
                    Este técnico ya tiene una auditoría <strong>{conflict.workflow_status === 'REABIERTA' ? 'REABIERTA' : 'EN CURSO'}</strong> en esta fecha ({conflict.inspector_name}).
                  {/if}
                </span>
                {#if conflict.workflow_status === 'EN_CURSO' || conflict.workflow_status === 'REABIERTA'}
                  <button
                    type="button"
                    onclick={() => checklistsStore.openResumeInApplyTab(conflict.existing_id!)}
                    class="px-3 py-1 rounded bg-[#0080FF] text-white text-[11px] font-bold cursor-pointer"
                  >
                    Retomar Auditoría
                  </button>
                {:else}
                  <button
                    type="button"
                    onclick={() => checklistsStore.openInspectionDetail(conflict.existing_id!)}
                    class="px-3 py-1 rounded bg-amber-600 text-white text-[11px] font-bold cursor-pointer"
                  >
                    Ver / Solicitar Reapertura
                  </button>
                {/if}
              </div>
            {/if}
          {:else if checklistsStore.activeWorkflowStatus === 'REABIERTA' && checklistsStore.activeReopenReason}
            <div class={`rounded-lg border px-3 py-1.5 text-[11px] ${
              appSession.isDarkMode ? 'bg-amber-950/20 border-amber-500/40 text-amber-300' : 'bg-amber-50 border-amber-300 text-amber-800'
            }`}>
              Auditoría reabierta para corrección / anexos · Motivo: <strong>{checklistsStore.activeReopenReason}</strong>
            </div>
          {/if}
        </div>

        <!-- Marcador de Puntaje en Vivo (Base 100 Promedio Categorías) -->
        <div class={`lg:col-span-4 rounded-xl border p-3 flex flex-col justify-between gap-2 min-w-0 ${
          appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'
        }`}>
          <div class="flex items-center justify-between gap-2">
            <span class="text-[11px] font-bold uppercase tracking-wider text-slate-400">
              Global (Prom. Categorías)
            </span>
            <span class={`px-2 py-0.5 rounded-full text-[10px] font-bold border ${getChecklistResultBadgeClasses(liveScore.status, appSession.isDarkMode)}`}>
              {getChecklistResultLabel(liveScore.status)}
            </span>
          </div>

          <div class="flex items-center justify-between gap-2">
            <div class="flex items-baseline gap-2">
              <span class="text-2xl sm:text-3xl font-extrabold font-mono tabular-nums">{liveScore.scorePct}%</span>
              <span class="text-[11px] font-mono text-slate-400 tabular-nums">
                {liveScore.earnedPoints}/{liveScore.maxPoints} pts
              </span>
            </div>
            {#if liveScore.categoryScoreList.length > 0}
              <button
                type="button"
                onclick={() => (showCategoryBreakdown = !showCategoryBreakdown)}
                class="text-[11px] font-semibold text-[#0080FF] hover:underline cursor-pointer shrink-0"
              >
                {showCategoryBreakdown
                  ? 'Ocultar categorías'
                  : `${liveScore.categoryScoreList.length} cat. · Ver detalle`}
              </button>
            {/if}
          </div>

          <div class={`w-full h-1.5 rounded-full overflow-hidden ${
            appSession.isDarkMode ? 'bg-slate-800' : 'bg-slate-200'
          }`}>
            <div
              class="h-full rounded-full transition-all duration-200"
              style={`width: ${Math.min(100, liveScore.scorePct)}%; background-color: ${scoreBarColor(liveScore.status)};`}
            ></div>
          </div>

          {#if showCategoryBreakdown && liveScore.categoryScoreList.length > 0}
            <div class={`pt-1.5 border-t grid grid-cols-1 sm:grid-cols-2 gap-x-3 gap-y-1 text-[11px] ${
              appSession.isDarkMode ? 'border-slate-800 text-slate-300' : 'border-slate-200 text-slate-700'
            }`}>
              {#each liveScore.categoryScoreList as cs (cs.category_name)}
                <div class="flex items-center justify-between gap-1.5 min-w-0">
                  <span class="truncate">{cs.category_name}</span>
                  <strong class="font-mono text-[#0080FF] shrink-0">{cs.score_pct}%</strong>
                </div>
              {/each}
            </div>
          {/if}

          <p class={`text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
            {#if liveScore.status === 'AUSENTE'}
              Inasistencia registrada: cerrará automáticamente en <strong>0%</strong> sin exigir fotos ni cantidades.
            {:else if liveScore.criticalFailures.length > 0}
              Falla crítica en: <strong class="text-rose-400">{liveScore.criticalFailures[0]}</strong>
            {:else if liveScore.maxPoints === 0}
              Marca al menos un ítem evaluable distinto de N/A.
            {:else if liveScore.status === 'APROBADO'}
              Cumple meta ({currentTemplate.pass_score_pct}%) sin observaciones ni hallazgos.
            {:else if liveScore.status === 'APROBADO_OBS'}
              Aprobado con {liveScore.minorCount + liveScore.obsCount + liveScore.failCount} observación(es) registrada(s).
            {:else}
              Debajo del {currentTemplate.pass_score_pct}% requerido en la plantilla.
            {/if}
          </p>
        </div>
      </div>

      <!-- Cuerpo bloqueado hasta "Comenzar Auditoría" -->
      <div class={`grid grid-cols-1 lg:grid-cols-12 gap-3 items-start transition-opacity ${
        !unlocked ? 'opacity-50 pointer-events-none select-none' : ''
      }`}>
        <div class="lg:col-span-8 space-y-3.5 sm:space-y-2.5 min-w-0">
          {#if unlocked && (currentTemplate.allow_absent_zero || checklistsStore.isInspectionAbsent)}
            <div class={`rounded-xl border px-3 py-2.5 flex flex-wrap items-center justify-between gap-2 ${
              checklistsStore.isInspectionAbsent
                ? appSession.isDarkMode ? 'bg-rose-950/25 border-rose-500/45' : 'bg-rose-50 border-rose-300'
                : appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'
            }`}>
              <div class="min-w-0">
                <div class="text-xs font-bold">Asistencia del técnico evaluado</div>
                <div class={`text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                  Si faltó a la jornada, marca Ausente para cerrar la auditoría en 0%.
                </div>
              </div>
              <div class={`inline-flex rounded-lg border p-0.5 text-xs font-semibold shrink-0 ${
                appSession.isDarkMode ? 'border-slate-700 bg-[#060a14]' : 'border-slate-300 bg-slate-100'
              }`}>
                <button
                  type="button"
                  onclick={() => checklistsStore.setInspectionAbsent(false)}
                  class={`px-2.5 py-1 rounded-md transition cursor-pointer ${
                    !checklistsStore.isInspectionAbsent
                      ? 'bg-emerald-600 text-white'
                      : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                  }`}
                >
                  Presente
                </button>
                {#if currentTemplate.allow_absent_zero}
                  <button
                    type="button"
                    onclick={() => checklistsStore.setInspectionAbsent(true)}
                    class={`px-2.5 py-1 rounded-md transition cursor-pointer ${
                      checklistsStore.isInspectionAbsent
                        ? 'bg-rose-600 text-white'
                        : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
                    }`}
                  >
                    Ausente (0%)
                  </button>
                {/if}
              </div>
            </div>
          {/if}

          {#if checklistsStore.isInspectionAbsent && (currentTemplate.allow_absent_zero || checklistsStore.activeWorkflowStatus === 'REABIERTA')}
            <div class={`rounded-xl border p-5 text-center space-y-2 ${
              appSession.isDarkMode ? 'bg-[#0d1424] border-rose-500/35 text-slate-200' : 'bg-white border-rose-200 text-slate-800'
            }`}>
              <div class="text-sm font-bold text-rose-400">Evaluación cerrada por inasistencia (0%)</div>
              <p class={`text-xs max-w-lg mx-auto ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                Los {liveScore.totalActiveItems} ítems quedan en estado <strong>Ausente (0/{liveScore.maxPoints} pts)</strong> y no se exigen fotografías ni cantidades para concluir. Puedes dejar un motivo en Observación General y presionar <strong>Concluir Auditoría</strong>.
              </p>
            </div>
          {:else if currentTemplate.categories.length === 0}
            <EmptyState
              isDarkMode={appSession.isDarkMode}
              message="Esta plantilla todavía no tiene categorías ni ítems activos."
            />
          {:else}
            {#if currentTemplate.categories.length > 1}
              <div class={`flex items-center justify-between px-1 text-[11px] ${
                appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'
              }`}>
                <span>
                  {currentTemplate.categories.length} categorías · {liveScore.answeredCount}/{liveScore.totalActiveItems} ítems
                </span>
                <div class="flex items-center gap-3">
                  <button
                    type="button"
                    onclick={() => setAllCategoriesCollapsed(false)}
                    class="hover:text-[#0080FF] font-semibold cursor-pointer"
                  >
                    Expandir
                  </button>
                  <button
                    type="button"
                    onclick={() => setAllCategoriesCollapsed(true)}
                    class="hover:text-[#0080FF] font-semibold cursor-pointer"
                  >
                    Colapsar
                  </button>
                </div>
              </div>
            {/if}

            {#each currentTemplate.categories as cat (cat.id)}
              {@const catScore = liveScore.categoryScores[cat.id]}
              {@const isCollapsed = Boolean(collapsedCats[cat.id])}
              {@const catReqItems = cat.items.filter((it) => it.is_active && it.require_photo && (checklistsStore.answersByItem[it.id]?.state ?? 'pass') !== 'na')}
              {@const catCoveredPhotos = catReqItems.filter((it) => checklistsStore.attachedPhotoItemIds.has(it.id)).length}
              <div class={`space-y-2.5 sm:space-y-0 sm:rounded-xl sm:border sm:overflow-hidden ${
                appSession.isDarkMode ? 'sm:bg-[#0d1424] sm:border-slate-800' : 'sm:bg-white sm:border-slate-200'
              }`}>
                <button
                  type="button"
                  onclick={() => toggleCategoryCollapse(cat.id)}
                  class={`w-full px-3.5 py-2.5 sm:px-3 sm:py-2 rounded-xl sm:rounded-none border sm:border-0 flex items-center justify-between gap-2 text-left cursor-pointer transition ${
                    !isCollapsed ? 'sm:border-b ' : ''
                  }${
                    appSession.isDarkMode
                      ? 'bg-[#0b1220] sm:bg-[#060a14] border-slate-800 hover:bg-slate-900/80'
                      : 'bg-slate-100/90 sm:bg-slate-50 border-slate-200 hover:bg-slate-100/80'
                  }`}
                >
                  <div class="flex items-center gap-2 min-w-0">
                    <svg
                      class={`w-3.5 h-3.5 text-slate-400 shrink-0 transition-transform ${isCollapsed ? '-rotate-90' : ''}`}
                      fill="none"
                      stroke="currentColor"
                      viewBox="0 0 24 24"
                    >
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 9l-7 7-7-7" />
                    </svg>
                    <span class="text-xs font-bold uppercase tracking-wide truncate">{cat.name}</span>
                    <span class="text-[10px] text-slate-400 font-mono shrink-0">({cat.items.length})</span>
                  </div>
                  <div class="flex items-center gap-2.5 text-[11px] font-mono shrink-0">
                    {#if catReqItems.length > 0 && currentTemplate.max_photos > 0}
                      <span class={catCoveredPhotos >= catReqItems.length ? 'text-emerald-500 font-bold' : 'text-amber-500 font-semibold'}>
                        Fotos {catCoveredPhotos}/{catReqItems.length}{catCoveredPhotos >= catReqItems.length ? ' ✓' : ''}
                      </span>
                    {/if}
                    <span class="text-slate-400">
                      {#if catScore}
                        <strong class="text-[#0080FF]">{catScore.score_pct}%</strong>
                      {:else}
                        N/A
                      {/if}
                    </span>
                  </div>
                </button>

                {#if !isCollapsed}
                <div class={`space-y-2.5 sm:space-y-0 sm:divide-y ${appSession.isDarkMode ? 'sm:divide-slate-800/80' : 'sm:divide-slate-100'}`}>
                  {#each cat.items as item (item.id)}
                    {@const ans: LiveAnswerDraft = checklistsStore.answersByItem[item.id] ?? { state: 'pass', note: '', actualQuantity: null }}
                    {@const qtyDiff = ans.actualQuantity !== null ? ans.actualQuantity - item.expected_quantity : null}
                    {@const itemExistingPhotos = checklistsStore.existingAttachments.filter(
                      (a) =>
                        !checklistsStore.removedAttachmentIds.includes(a.id) &&
                        ((a.id in checklistsStore.existingAttachmentItemOverrides
                          ? checklistsStore.existingAttachmentItemOverrides[a.id]
                          : a.item_id || '') === item.id)
                    )}
                    {@const itemPendingPhotos = checklistsStore.pendingPhotos.filter((p) => p.itemId === item.id)}
                    {@const itemTotalPhotos = itemExistingPhotos.length + itemPendingPhotos.length}
                    {@const totalAllPhotos = checklistsStore.existingAttachments.filter((a) => !checklistsStore.removedAttachmentIds.includes(a.id)).length + checklistsStore.pendingPhotos.length}
                    <div class={`rounded-xl border sm:rounded-none sm:border-0 p-3.5 sm:px-3 sm:py-2.5 space-y-3 sm:space-y-2 ${
                      appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/90 sm:bg-transparent' : 'bg-white border-slate-200 sm:bg-transparent'
                    }`}>
                      <!-- Fila 1: Nombre + metadatos sutiles a la izq · Botones de evaluación espaciados a la der -->
                      <div class="flex flex-col sm:flex-row sm:items-center justify-between gap-2.5 sm:gap-2">
                        <div class="min-w-0 flex-1">
                          <div class="text-[13.5px] sm:text-[13px] font-semibold leading-snug">{item.label}</div>
                          <div class={`text-[11px] flex flex-wrap items-center gap-x-2 gap-y-0.5 mt-1 sm:mt-0.5 ${
                            appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'
                          }`}>
                            <span class="font-mono font-semibold text-[#0080FF]">{item.points} pts</span>
                            {#if item.is_critical}
                              <span class="text-rose-500 font-semibold">· Crítico</span>
                            {/if}
                            {#if item.require_photo}
                              <span class={itemTotalPhotos > 0 ? 'text-emerald-500 font-medium' : 'text-sky-500 font-medium'}>
                                · Foto req.{itemTotalPhotos > 0 ? ' ✓' : ''}
                              </span>
                            {/if}
                          </div>
                        </div>

                        <div class={`grid gap-1.5 sm:gap-1 sm:inline-flex shrink-0 ${
                          currentTemplate.allow_na ? 'grid-cols-6 sm:inline-flex' : 'grid-cols-4 sm:inline-flex'
                        }`}>
                          <button
                            type="button"
                            disabled={!unlocked}
                            title="Cumple (100%)"
                            onclick={() => checklistsStore.setItemState(item.id, 'pass')}
                            class={`col-span-2 sm:col-span-1 rounded-lg border min-h-[36px] sm:min-h-[28px] px-2 sm:px-2.5 py-1 text-xs sm:text-[11px] whitespace-nowrap transition cursor-pointer ${stateBtnClass(ans.state, 'pass')}`}
                          >
                            Cumple
                          </button>
                          <button
                            type="button"
                            disabled={!unlocked}
                            title="Observación leve (80%)"
                            onclick={() => checklistsStore.setItemState(item.id, 'minor')}
                            class={`col-span-2 sm:col-span-1 rounded-lg border min-h-[36px] sm:min-h-[28px] px-2 sm:px-2.5 py-1 text-xs sm:text-[11px] whitespace-nowrap transition cursor-pointer ${stateBtnClass(ans.state, 'minor')}`}
                          >
                            Obs. leve
                          </button>
                          <button
                            type="button"
                            disabled={!unlocked}
                            title="Cumple parcial (50%)"
                            onclick={() => checklistsStore.setItemState(item.id, 'obs')}
                            class={`col-span-2 sm:col-span-1 rounded-lg border min-h-[36px] sm:min-h-[28px] px-2 sm:px-2.5 py-1 text-xs sm:text-[11px] whitespace-nowrap transition cursor-pointer ${stateBtnClass(ans.state, 'obs')}`}
                          >
                            Parcial
                          </button>
                          <button
                            type="button"
                            disabled={!unlocked}
                            title="No cumple (0%)"
                            onclick={() => checklistsStore.setItemState(item.id, 'fail')}
                            class={`${currentTemplate.allow_na ? 'col-span-3' : 'col-span-2'} sm:col-span-1 rounded-lg border min-h-[36px] sm:min-h-[28px] px-2 sm:px-2.5 py-1 text-xs sm:text-[11px] whitespace-nowrap transition cursor-pointer ${stateBtnClass(ans.state, 'fail')}`}
                          >
                            No cumple
                          </button>
                          {#if currentTemplate.allow_na}
                            <button
                              type="button"
                              disabled={!unlocked}
                              title="No aplica (excluir del total)"
                              onclick={() => checklistsStore.setItemState(item.id, 'na')}
                              class={`col-span-3 sm:col-span-1 rounded-lg border min-h-[36px] sm:min-h-[28px] px-2 sm:px-2.5 py-1 text-xs sm:text-[11px] whitespace-nowrap transition cursor-pointer ${stateBtnClass(ans.state, 'na')}`}
                            >
                              N/A
                            </button>
                          {/if}
                        </div>
                      </div>

                      <!-- Fila 2: Cantidades y Foto separadas en móvil (evita amontonamiento horizontal) -->
                      {#if ans.state !== 'na' && (currentTemplate.track_quantities || ((item.require_photo || itemTotalPhotos > 0) && currentTemplate.max_photos > 0))}
                        <div class={`flex flex-col sm:flex-row sm:items-center sm:justify-between gap-2.5 sm:gap-2 pt-2 border-t text-xs sm:text-[11px] ${
                          appSession.isDarkMode ? 'border-slate-800/70 sm:border-transparent sm:pt-0' : 'border-slate-100 sm:border-transparent sm:pt-0'
                        }`}>
                          {#if currentTemplate.track_quantities}
                            <div class={`flex items-center justify-between sm:justify-start gap-2 ${
                              appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'
                            }`}>
                              <div class="flex items-center gap-1.5">
                                <span class="text-slate-400">Cant.</span>
                                <span class="font-mono text-slate-400">(Req: {item.expected_quantity})</span>
                              </div>
                              <div class="flex items-center gap-1.5">
                                <div class={`inline-flex items-center rounded-lg sm:rounded-md border overflow-hidden ${
                                  qtyDiff === null
                                    ? 'border-amber-500/60'
                                    : qtyDiff < 0
                                      ? 'border-rose-500/60'
                                      : appSession.isDarkMode ? 'border-slate-700' : 'border-slate-300'
                                }`}>
                                  <button
                                    type="button"
                                    disabled={!unlocked}
                                    onclick={() => checklistsStore.setItemQuantity(item.id, Math.max(0, (ans.actualQuantity ?? item.expected_quantity) - 1))}
                                    class={`w-8 h-8 sm:w-6 sm:h-6 text-sm sm:text-xs font-bold cursor-pointer ${
                                      appSession.isDarkMode ? 'bg-slate-800 hover:bg-slate-700 text-slate-200' : 'bg-slate-100 hover:bg-slate-200 text-slate-700'
                                    }`}
                                  >-</button>
                                  <input
                                    type="number"
                                    min="0"
                                    max="9999"
                                    disabled={!unlocked}
                                    value={ans.actualQuantity ?? ''}
                                    placeholder="—"
                                    oninput={(e) => {
                                      const raw = (e.currentTarget as HTMLInputElement).value.trim();
                                      checklistsStore.setItemQuantity(item.id, raw === '' ? null : Number(raw));
                                    }}
                                    class={`w-12 sm:w-10 h-8 sm:h-6 text-center font-mono text-xs sm:text-[11px] outline-none ${
                                      appSession.isDarkMode
                                        ? 'bg-[#060a14] text-white placeholder:text-slate-500'
                                        : 'bg-white text-slate-900 placeholder:text-slate-400'
                                    }`}
                                  />
                                  <button
                                    type="button"
                                    disabled={!unlocked}
                                    onclick={() => checklistsStore.setItemQuantity(item.id, (ans.actualQuantity ?? 0) + 1)}
                                    class={`w-8 h-8 sm:w-6 sm:h-6 text-sm sm:text-xs font-bold cursor-pointer ${
                                      appSession.isDarkMode ? 'bg-slate-800 hover:bg-slate-700 text-slate-200' : 'bg-slate-100 hover:bg-slate-200 text-slate-700'
                                    }`}
                                  >+</button>
                                </div>
                                {#if qtyDiff !== null && qtyDiff < 0}
                                  <span class="font-mono font-bold text-rose-500">({qtyDiff})</span>
                                {:else if qtyDiff !== null}
                                  <span class="text-emerald-500 font-bold">✓</span>
                                {/if}
                              </div>
                            </div>
                          {:else}
                            <span class="hidden sm:inline"></span>
                          {/if}

                          {#if (item.require_photo || itemTotalPhotos > 0) && currentTemplate.max_photos > 0}
                            <div class="flex flex-wrap sm:flex-nowrap items-center justify-between sm:justify-end gap-2 sm:ml-auto">
                              <div class="flex flex-wrap items-center gap-1.5 min-w-0">
                                {#if itemTotalPhotos > 0}
                                  {#each itemExistingPhotos as att (att.id)}
                                    <div class="group relative w-9 h-9 sm:w-7 sm:h-7 rounded-md overflow-hidden border border-emerald-500/50 shrink-0">
                                      <img src={att.preview_url} alt={item.label} class="w-full h-full object-cover" />
                                      <button
                                        type="button"
                                        disabled={!unlocked}
                                        onclick={() => checklistsStore.toggleRemoveExistingAttachment(att.id)}
                                        title="Quitar foto"
                                        class="absolute inset-0 bg-black/50 sm:bg-black/55 opacity-85 sm:opacity-0 sm:group-hover:opacity-100 hover:opacity-100 text-white text-[11px] sm:text-[10px] font-bold flex items-center justify-center cursor-pointer transition-opacity"
                                      >✕</button>
                                    </div>
                                  {/each}
                                  {#each itemPendingPhotos as p (p.id)}
                                    <div class="group relative w-9 h-9 sm:w-7 sm:h-7 rounded-md overflow-hidden border border-sky-500/60 shrink-0">
                                      <img src={p.previewUrl} alt={item.label} class="w-full h-full object-cover" />
                                      <button
                                        type="button"
                                        disabled={!unlocked}
                                        onclick={() => checklistsStore.removePendingPhoto(p.id)}
                                        title="Quitar foto"
                                        class="absolute inset-0 bg-black/50 sm:bg-black/55 opacity-85 sm:opacity-0 sm:group-hover:opacity-100 hover:opacity-100 text-white text-[11px] sm:text-[10px] font-bold flex items-center justify-center cursor-pointer transition-opacity"
                                      >✕</button>
                                    </div>
                                  {/each}
                                  <span class="text-[11px] font-semibold text-emerald-500">{itemTotalPhotos} foto ✓</span>
                                {:else}
                                  <span class={`inline-flex items-center gap-1.5 text-[11px] font-medium ${
                                    appSession.isDarkMode ? 'text-amber-300' : 'text-amber-700'
                                  }`}>
                                    <span class="w-1.5 h-1.5 rounded-full bg-amber-500"></span>
                                    <span>Sin foto</span>
                                  </span>
                                {/if}
                              </div>

                              <div class="flex items-center gap-1.5 shrink-0">
                                <button
                                  type="button"
                                  disabled={!unlocked || checklistsStore.compressingPhotos || totalAllPhotos >= currentTemplate.max_photos}
                                  onclick={() => triggerPhotoUpload('camera', item.id)}
                                  class="min-h-[32px] sm:min-h-[26px] px-2.5 sm:px-2 py-1 rounded-lg sm:rounded-md bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-45 text-white text-[11px] sm:text-[10px] font-semibold cursor-pointer"
                                >
                                  Cámara
                                </button>
                                <button
                                  type="button"
                                  disabled={!unlocked || checklistsStore.compressingPhotos || totalAllPhotos >= currentTemplate.max_photos}
                                  onclick={() => triggerPhotoUpload('gallery', item.id)}
                                  class={`min-h-[32px] sm:min-h-[26px] px-2.5 sm:px-2 py-1 rounded-lg sm:rounded-md border text-[11px] sm:text-[10px] font-semibold cursor-pointer disabled:opacity-45 ${
                                    appSession.isDarkMode
                                      ? 'border-slate-700 bg-[#060a14] text-slate-300 hover:bg-slate-800'
                                      : 'border-slate-300 bg-white text-slate-700 hover:bg-slate-50'
                                  }`}
                                >
                                  Galería
                                </button>
                              </div>
                            </div>
                          {/if}
                        </div>
                      {/if}

                      {#if ans.state === 'minor' || ans.state === 'obs' || ans.state === 'fail' || ans.note.trim().length > 0}
                        <input
                          type="text"
                          disabled={!unlocked}
                          value={ans.note}
                          maxlength={500}
                          oninput={(e) =>
                            checklistsStore.setItemNote(item.id, (e.currentTarget as HTMLInputElement).value)}
                          placeholder="Describe el hallazgo o detalle encontrado..."
                          class={`w-full rounded-lg border px-3 py-2 sm:px-2.5 sm:py-1.5 text-xs outline-none ${
                            appSession.isDarkMode
                              ? 'bg-[#060a14] border-slate-700 text-white placeholder:text-slate-500 focus:border-[#0080FF]'
                              : 'bg-slate-50 border-slate-200 text-slate-900 placeholder:text-slate-400 focus:border-[#0080FF]'
                          }`}
                        />
                      {/if}
                    </div>
                  {/each}
                </div>
                {/if}
              </div>
            {/each}
          {/if}
        </div>

        <!-- Barra lateral limpia: Resumen Evidencias + Auxiliares + Notas (botones desktop) -->
        <aside class={`lg:col-span-4 rounded-xl border p-4 sm:p-3.5 space-y-3.5 sm:space-y-3 min-w-0 lg:sticky lg:top-4 ${
          appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'
        }`}>
          <div class="flex items-center justify-between gap-2">
            <h3 class="text-xs font-bold">Evidencias y Cierre</h3>
            <div class="flex items-center gap-2 font-mono text-[11px]">
              {#if liveScore.requiredPhotoCount > 0}
                <span class={`font-semibold ${
                  liveScore.coveredPhotoCount >= liveScore.requiredPhotoCount ? 'text-emerald-500' : 'text-amber-500'
                }`}>
                  Ítems {liveScore.coveredPhotoCount}/{liveScore.requiredPhotoCount}
                </span>
                <span class="text-slate-500">·</span>
              {/if}
              <span class={`font-bold ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-900'}`}>
                {totalAllSidebarPhotos}/{currentTemplate.max_photos}
              </span>
            </div>
          </div>

          {#if unlocked && liveScore.requiredPhotoCount > 0 && currentTemplate.max_photos < liveScore.requiredPhotoCount}
            <div class={`rounded-lg border px-2.5 py-1.5 text-[11px] ${
              appSession.isDarkMode ? 'bg-rose-950/30 border-rose-500/40 text-rose-200' : 'bg-rose-50 border-rose-300 text-rose-800'
            }`}>
              Hay <strong>{liveScore.requiredPhotoCount}</strong> ítems con foto obligatoria y el límite es <strong>{currentTemplate.max_photos}</strong>. Marca N/A o sube <strong>Máx. Fotos</strong>.
            </div>
          {:else if unlocked && liveScore.missingPhotoLabels.length > 0}
            <div class={`rounded-lg border px-2.5 py-1.5 text-[11px] ${
              appSession.isDarkMode ? 'bg-amber-950/25 border-amber-500/35 text-amber-200' : 'bg-amber-50 border-amber-300 text-amber-900'
            }`}>
              Pendientes ({liveScore.missingPhotoLabels.length}): <strong>{liveScore.missingPhotoLabels.slice(0, 2).join(', ')}{liveScore.missingPhotoLabels.length > 2 ? ` +${liveScore.missingPhotoLabels.length - 2}` : ''}</strong>
            </div>
          {:else if unlocked && liveScore.requiredPhotoCount > 0}
            <div class={`rounded-lg border px-2.5 py-1.5 text-[11px] ${
              appSession.isDarkMode ? 'bg-emerald-950/25 border-emerald-500/35 text-emerald-300' : 'bg-emerald-50 border-emerald-200 text-emerald-800'
            }`}>
              Todas las fotos por ítem están completas ✓
            </div>
          {/if}

          {#if currentTemplate.max_photos > 0}
            <input
              bind:this={cameraInputEl}
              type="file"
              accept="image/*"
              capture="environment"
              onchange={handleFileSelection}
              class="hidden"
            />
            <input
              bind:this={galleryInputEl}
              type="file"
              accept="image/*"
              multiple
              onchange={handleFileSelection}
              class="hidden"
            />

            <div class="grid grid-cols-2 gap-2">
              <button
                type="button"
                disabled={!unlocked || checklistsStore.compressingPhotos || totalAllSidebarPhotos >= currentTemplate.max_photos}
                onclick={() => triggerPhotoUpload('camera', '')}
                class="min-h-[34px] py-1.5 px-2.5 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-50 text-white text-[11px] font-bold flex items-center justify-center gap-1.5 cursor-pointer transition"
              >
                <span>+ Foto General</span>
              </button>

              <button
                type="button"
                disabled={!unlocked || checklistsStore.compressingPhotos || totalAllSidebarPhotos >= currentTemplate.max_photos}
                onclick={() => triggerPhotoUpload('gallery', '')}
                class={`min-h-[34px] py-1.5 px-2.5 rounded-lg border text-[11px] font-semibold flex items-center justify-center gap-1.5 cursor-pointer transition disabled:opacity-50 ${
                  appSession.isDarkMode
                    ? 'border-slate-700 bg-[#060a14] text-slate-200 hover:bg-slate-800'
                    : 'border-slate-300 bg-slate-50 text-slate-800 hover:bg-slate-100'
                }`}
              >
                <span>Galería General</span>
              </button>
            </div>
          {/if}

          {#if checklistsStore.compressingPhotos}
            <div class="text-xs text-sky-400 font-medium animate-pulse">
              Comprimiendo fotografía...
            </div>
          {/if}

          <!-- Muestra fotos generales aquí y mantiene las fotos por ítem en su tarjeta (galería completa plegable) -->
          {#if generalExistingPhotos.length > 0 || generalPendingPhotos.length > 0}
            <div class="space-y-1.5">
              <div class="text-[10px] font-semibold text-slate-400 uppercase tracking-wide">
                Fotos Generales ({generalExistingPhotos.length + generalPendingPhotos.length})
              </div>
              <div class="grid grid-cols-3 gap-1.5">
                {#each generalExistingPhotos as att (att.id)}
                  <div class="relative aspect-square rounded-lg overflow-hidden border border-slate-700/60 bg-black/20">
                    <img src={att.preview_url} alt={att.caption || 'General'} class="w-full h-full object-cover" />
                    <button
                      type="button"
                      disabled={!unlocked}
                      onclick={() => checklistsStore.toggleRemoveExistingAttachment(att.id)}
                      class="absolute top-0.5 right-0.5 w-6 h-6 sm:w-4 sm:h-4 rounded-full bg-black/75 text-white text-[10px] sm:text-[9px] flex items-center justify-center hover:bg-rose-600 cursor-pointer"
                    >✕</button>
                  </div>
                {/each}
                {#each generalPendingPhotos as photo (photo.id)}
                  <div class="relative aspect-square rounded-lg overflow-hidden border border-sky-500/50 bg-black/20">
                    <img src={photo.previewUrl} alt={photo.caption || 'General'} class="w-full h-full object-cover" />
                    <button
                      type="button"
                      disabled={!unlocked}
                      onclick={() => checklistsStore.removePendingPhoto(photo.id)}
                      class="absolute top-0.5 right-0.5 w-6 h-6 sm:w-4 sm:h-4 rounded-full bg-black/75 text-white text-[10px] sm:text-[9px] flex items-center justify-center hover:bg-rose-600 cursor-pointer"
                    >✕</button>
                  </div>
                {/each}
              </div>
            </div>
          {/if}

          {#if checklistsStore.existingAttachments.length + checklistsStore.pendingPhotos.length > 0}
            <div>
              <button
                type="button"
                onclick={() => (showSidebarFullGallery = !showSidebarFullGallery)}
                class="text-[11px] font-semibold text-sky-500 hover:underline cursor-pointer"
              >
                {showSidebarFullGallery
                  ? 'Ocultar todas las evidencias'
                  : `Ver / reasignar todas las fotos (${checklistsStore.existingAttachments.length + checklistsStore.pendingPhotos.length})`}
              </button>

              {#if showSidebarFullGallery}
                <div class="mt-2 grid grid-cols-1 sm:grid-cols-2 gap-2 max-h-64 overflow-y-auto pr-1">
                  {#each checklistsStore.existingAttachments as att (att.id)}
                    {@const markedRemove = checklistsStore.removedAttachmentIds.includes(att.id)}
                    <div class={`rounded-lg border overflow-hidden transition ${
                      markedRemove ? 'opacity-40 border-rose-500/60' : ''
                    } ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                      <div class="relative aspect-video bg-black/30">
                        <img src={att.preview_url} alt={att.caption || 'Evidencia'} class="w-full h-full object-cover" />
                        <button
                          type="button"
                          disabled={!unlocked}
                          onclick={() => checklistsStore.toggleRemoveExistingAttachment(att.id)}
                          class="absolute top-1 right-1 px-2 sm:px-1.5 h-7 sm:h-5 rounded-full bg-black/80 text-white text-[11px] sm:text-[10px] hover:bg-rose-600 cursor-pointer"
                        >
                          {markedRemove ? 'Restaurar' : '✕'}
                        </button>
                      </div>
                      <div class="p-1.5">
                        <OrdexaSelect
                          options={photoItemSelectOptions}
                          value={att.id in checklistsStore.existingAttachmentItemOverrides ? checklistsStore.existingAttachmentItemOverrides[att.id] : att.item_id || ''}
                          disabled={!unlocked || markedRemove}
                          size="xs"
                          searchable={true}
                          searchPlaceholder="Buscar ítem..."
                          isDarkMode={appSession.isDarkMode}
                          onchange={(nextVal) => checklistsStore.setExistingAttachmentItem(att.id, nextVal)}
                        />
                      </div>
                    </div>
                  {/each}

                  {#each checklistsStore.pendingPhotos as photo (photo.id)}
                    <div class={`rounded-lg border overflow-hidden ${
                      appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
                    }`}>
                      <div class="relative aspect-video bg-black/30">
                        <img src={photo.previewUrl} alt={photo.caption || 'Previsualización'} class="w-full h-full object-cover" />
                        <button
                          type="button"
                          disabled={!unlocked}
                          onclick={() => checklistsStore.removePendingPhoto(photo.id)}
                          aria-label="Quitar foto"
                          class="absolute top-1 right-1 w-7 h-7 sm:w-5 sm:h-5 rounded-full bg-black/75 text-white text-[11px] sm:text-[10px] flex items-center justify-center hover:bg-rose-600 cursor-pointer"
                        >✕</button>
                      </div>
                      <div class="p-1.5 space-y-1">
                        <OrdexaSelect
                          options={photoItemSelectOptions}
                          bind:value={photo.itemId}
                          disabled={!unlocked}
                          size="xs"
                          searchable={true}
                          searchPlaceholder="Buscar ítem..."
                          isDarkMode={appSession.isDarkMode}
                        />
                        <div class="text-[9px] font-mono text-emerald-500">
                          {formatBytesCompact(photo.compressedSizeBytes)}
                        </div>
                      </div>
                    </div>
                  {/each}
                </div>
              {/if}
            </div>
          {/if}

          {#if currentTemplate.allow_assistants}
            <div class={`pt-3 border-t space-y-2 ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
              <span class="block text-[11px] font-semibold text-slate-400">
                Auxiliares en Cuadrilla <span class="font-normal opacity-80">(Opcional · {selectedAssistantObjects.length})</span>
              </span>
              <SearchableTechSelect
                id="chk-add-assistant"
                items={assistantSelectItems}
                value=""
                commitOnSelect={false}
                onchange={(newId) => {
                  if (newId) checklistsStore.addAssistant(newId);
                }}
                allowClear={false}
                disabled={!unlocked}
                variant="modal"
                isDarkMode={appSession.isDarkMode}
                placeholder="+ Agregar auxiliar / acompañante..."
                emptyLabel="+ Agregar auxiliar / acompañante..."
              />
              {#if selectedAssistantObjects.length > 0}
                {@render assistantAttendanceRows(unlocked)}
              {/if}
            </div>
          {/if}

          <div class={`pt-3 border-t space-y-1.5 ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
            <label for="chk-general-notes" class="block text-[11px] font-semibold text-slate-400">
              Observación General de Supervisión
            </label>
            <textarea
              id="chk-general-notes"
              rows="2"
              disabled={!unlocked}
              maxlength={1500}
              bind:value={checklistsStore.generalNotes}
              oninput={() => checklistsStore.persistActiveDraft()}
              placeholder="Ej. Supervisión en campo; técnico con maletín y EPP en orden..."
              class={`w-full rounded-lg border p-2.5 sm:p-2 text-xs ${
                appSession.isDarkMode
                  ? 'bg-[#060a14] border-slate-700 text-white placeholder:text-slate-500'
                  : 'bg-slate-50 border-slate-300 text-slate-900 placeholder:text-slate-400'
              }`}
            ></textarea>
          </div>

          <div class="hidden lg:grid lg:grid-cols-2 gap-2">
            <button
              type="button"
              disabled={!unlocked || checklistsStore.submittingInspection || checklistsStore.compressingPhotos}
              onclick={() => checklistsStore.saveOrConcludeInspection(false)}
              class={`min-h-[38px] py-2 px-3 rounded-xl border text-xs font-semibold transition cursor-pointer disabled:opacity-50 ${
                appSession.isDarkMode
                  ? 'border-slate-700 bg-[#060a14] text-slate-200 hover:bg-slate-800'
                  : 'border-slate-300 bg-slate-100 text-slate-800 hover:bg-slate-200'
              }`}
            >
              Guardar Avance
            </button>
            <button
              type="button"
              disabled={!unlocked || checklistsStore.submittingInspection || checklistsStore.compressingPhotos}
              onclick={() => checklistsStore.saveOrConcludeInspection(true)}
              class="min-h-[38px] py-2 px-3 rounded-xl bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-white text-xs font-bold shadow-sm transition cursor-pointer"
            >
              {checklistsStore.submittingInspection ? 'Concluyendo...' : 'Concluir Auditoría'}
            </button>
          </div>
        </aside>
      </div>

      {#if unlocked}
        <!-- Barra flotante inferior en móvil para guardar o concluir sin duplicar botones arriba -->
        <div class={`lg:hidden sticky bottom-2 z-30 rounded-xl border px-3.5 py-2.5 shadow-lg flex items-center justify-between gap-2 ${
          appSession.isDarkMode
            ? 'bg-[#0b1220]/95 border-slate-700 backdrop-blur-md'
            : 'bg-white/95 border-slate-300 backdrop-blur-md'
        }`}>
          <div class="min-w-0">
            <div class="text-sm font-extrabold font-mono">{liveScore.scorePct}%</div>
            {#if liveScore.requiredPhotoCount > 0}
              <div class={`text-[11px] font-mono font-semibold ${
                liveScore.coveredPhotoCount >= liveScore.requiredPhotoCount ? 'text-emerald-500' : 'text-amber-500'
              }`}>
                Fotos {liveScore.coveredPhotoCount}/{liveScore.requiredPhotoCount}
              </div>
            {/if}
          </div>
          <div class="flex items-center gap-2 shrink-0">
            <button
              type="button"
              disabled={checklistsStore.submittingInspection || checklistsStore.compressingPhotos}
              onclick={() => checklistsStore.saveOrConcludeInspection(false)}
              class={`min-h-[36px] px-3.5 py-1.5 rounded-lg border text-xs font-semibold cursor-pointer disabled:opacity-50 ${
                appSession.isDarkMode
                  ? 'border-slate-700 bg-[#060a14] text-slate-200'
                  : 'border-slate-300 bg-slate-100 text-slate-800'
              }`}
            >
              Guardar
            </button>
            <button
              type="button"
              disabled={checklistsStore.submittingInspection || checklistsStore.compressingPhotos}
              onclick={() => checklistsStore.saveOrConcludeInspection(true)}
              class="min-h-[36px] px-4 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-white text-xs font-bold shadow-sm cursor-pointer disabled:opacity-50"
            >
              {checklistsStore.submittingInspection ? 'Cerrando...' : 'Concluir'}
            </button>
          </div>
        </div>
      {/if}
    {/if}
  {/if}

  <!-- Modal de Confirmación Previa: Comenzar Auditoría -->
  {#if checklistsStore.startConfirmModalOpen && currentTemplate && selectedTech}
    <ModalShell
      zIndexClass="z-[75]"
      closeOnEscape={true}
      closeOnBackdrop={true}
      onClose={() => (checklistsStore.startConfirmModalOpen = false)}
      panelClass={`w-full max-w-md max-h-[92dvh] overflow-y-auto rounded-2xl border p-4 sm:p-5 shadow-2xl space-y-4 ${
        appSession.isDarkMode ? 'bg-[#0b1220] border-slate-700 text-slate-100' : 'bg-white border-slate-200 text-slate-900'
      }`}
    >
      <div class="space-y-1">
        <h3 class="text-sm sm:text-base font-bold">Confirmar Inicio de Auditoría</h3>
        <p class={`text-xs ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
          Verifica que el técnico, plantilla y fecha sean correctos antes de desbloquear el checklist.
        </p>
      </div>

      <div class={`rounded-xl border p-3 space-y-2 text-xs ${
        appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
      }`}>
        <div>
          <span class="text-slate-400">Técnico Evaluado:</span>
          <strong>{selectedTech.full_name}</strong>
          <span class="ml-1 text-[10px] opacity-75">({selectedTech.crew_role === 'AUXILIAR' ? 'Auxiliar' : 'Líder'})</span>
        </div>
        <div><span class="text-slate-400">Base / Empresa:</span> {selectedTech.base_name || 'Sin base fija'} · {selectedTech.contractor_name || 'Interno'}</div>
        <div><span class="text-slate-400">Plantilla:</span> <strong>{currentTemplate.name}</strong></div>
        <div><span class="text-slate-400">Fecha auditoría:</span> <strong class="font-mono">{formatIsoDate(checklistsStore.inspectionDate)}</strong></div>
        <label class="block space-y-1 pt-0.5">
          <span class="text-slate-400 text-[11px]">Vehículo / Placa (opcional · también editable luego):</span>
          <input
            type="text"
            maxlength={80}
            bind:value={checklistsStore.vehiclePlate}
            placeholder="Ej. Pick-up HAA-1234 (o dejar vacío)"
            class={`w-full rounded-lg border px-2.5 py-1.5 text-xs ${
              appSession.isDarkMode
                ? 'bg-[#0b1220] border-slate-700 text-white placeholder:text-slate-500'
                : 'bg-white border-slate-300 text-slate-900 placeholder:text-slate-400'
            }`}
          />
        </label>

        {#if currentTemplate.allow_absent_zero}
          <label class={`pt-2 border-t flex items-start gap-2 cursor-pointer ${
            appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'
          }`}>
            <input
              type="checkbox"
              bind:checked={checklistsStore.isInspectionAbsent}
              class="accent-rose-500 mt-0.5"
            />
            <div>
              <div class="text-[11px] font-semibold text-rose-400">El técnico faltó hoy (marcar Ausente · 0%)</div>
              <div class="text-[10px] text-slate-400">Desbloquea directo en 0% sin exigir fotos ni ítems.</div>
            </div>
          </label>
        {/if}

        {#if currentTemplate.allow_assistants}
          <div class={`pt-2 border-t space-y-1.5 ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
            <div class="text-[11px] font-semibold text-slate-400">
              ¿Acompañado por auxiliares hoy? (Opcional · {selectedAssistantObjects.length})
            </div>
            <SearchableTechSelect
              id="chk-start-modal-assistant"
              items={assistantSelectItems}
              value=""
              commitOnSelect={false}
              onchange={(newId) => {
                if (newId) checklistsStore.addAssistant(newId);
              }}
              allowClear={false}
              variant="modal"
              isDarkMode={appSession.isDarkMode}
              placeholder="+ Elegir auxiliar / ayudante (o dejar en 0)..."
              emptyLabel="+ Elegir auxiliar / ayudante..."
            />
            {#if selectedAssistantObjects.length > 0}
              {@render assistantAttendanceRows(true)}
            {/if}
          </div>
        {/if}
      </div>

      <div class="flex flex-col-reverse sm:flex-row sm:items-center sm:justify-end gap-2 pt-1">
        <button
          type="button"
          onclick={() => (checklistsStore.startConfirmModalOpen = false)}
          class={`w-full sm:w-auto px-3.5 py-2.5 sm:py-2 rounded-xl border text-xs font-semibold cursor-pointer ${
            appSession.isDarkMode ? 'border-slate-700 text-slate-300 hover:bg-slate-800' : 'border-slate-300 text-slate-700 hover:bg-slate-100'
          }`}
        >
          Cancelar
        </button>
        <button
          type="button"
          disabled={checklistsStore.startingInspection}
          onclick={() => checklistsStore.beginInspection(Boolean(selectedTech?.base_id))}
          class="w-full sm:w-auto px-4 py-2.5 sm:py-2 rounded-xl bg-[#0080FF] hover:bg-[#0070E0] text-white text-xs font-bold cursor-pointer disabled:opacity-50"
        >
          {checklistsStore.startingInspection ? 'Iniciando...' : 'Aceptar y Comenzar'}
        </button>
      </div>
    </ModalShell>
  {/if}

  <!-- SUBMÓDULO 2: HISTORIAL, RANKING POR TÉCNICO Y EXCEL (COMPACTO PARA VER MÁS TÉCNICOS) -->
  {#if appSession.checklistSubtab === 'history'}
    {@const hData = checklistsStore.inspectionsData}
    {#if appSession.canApproveChecklistReopen && (hData?.kpis.pending_reopen_count ?? 0) > 0}
      <div class={`rounded-xl border px-3 py-2 flex flex-wrap items-center justify-between gap-2 text-xs ${
        appSession.isDarkMode ? 'bg-amber-950/25 border-amber-500/40 text-amber-300' : 'bg-amber-50 border-amber-300 text-amber-900'
      }`}>
        <span>
          Tienes <strong>{hData?.kpis.pending_reopen_count}</strong> solicitud(es) de reapertura pendiente(s) de autorización.
        </span>
        <button
          type="button"
          onclick={() => {
            historyInnerTab = 'list';
            checklistsStore.historyWorkflowStatus = 'PENDIENTE_REAPERTURA';
            void checklistsStore.loadInspections(true);
          }}
          class="px-2.5 py-1 rounded-lg bg-amber-600 hover:bg-amber-500 text-white text-[11px] font-bold cursor-pointer"
        >
          Ver Pendientes
        </button>
      </div>
    {/if}

    <!-- KPIs compactos en 1 sola franja -->
    <div class="grid grid-cols-2 lg:grid-cols-4 gap-2">
      <div class={`rounded-xl border px-3 py-2 flex flex-col items-start sm:flex-row sm:items-center justify-between gap-1.5 sm:gap-2 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
        <div class="min-w-0">
          <div class="text-[11px] text-slate-400">Auditorías / Técs.</div>
          <div class="text-xs font-semibold text-emerald-400">{hData?.kpis.distinct_technicians ?? 0} evaluados</div>
        </div>
        <div class="text-lg sm:text-xl font-extrabold font-mono">{hData?.kpis.total_inspections ?? 0}</div>
      </div>

      <div class={`rounded-xl border px-3 py-2 flex flex-col items-start sm:flex-row sm:items-center justify-between gap-1.5 sm:gap-2 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
        <div class="min-w-0">
          <div class="text-[11px] text-slate-400">Promedio Global</div>
          <div class="text-[11px] text-slate-400">{(hData?.kpis.approved_count ?? 0) + (hData?.kpis.approved_obs_count ?? 0)} aprobadas</div>
        </div>
        <div class="text-lg sm:text-xl font-extrabold font-mono">{hData?.kpis.avg_score_pct ?? 0}%</div>
      </div>

      <div class={`rounded-xl border px-3 py-2 flex flex-col items-start sm:flex-row sm:items-center justify-between gap-1.5 sm:gap-2 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
        <div class="min-w-0">
          <div class="text-[11px] text-slate-400">Bajo Meta / Críticas / Aus.</div>
          <div class="text-[11px] text-slate-400">Seguimiento / En curso: {hData?.kpis.in_progress_count ?? 0}</div>
        </div>
        <div class="text-lg sm:text-xl font-extrabold font-mono text-rose-400">
          {hData?.kpis.below_goal_count ?? 0}/{hData?.kpis.critical_fail_count ?? 0}/{hData?.kpis.absent_count ?? 0}
        </div>
      </div>

      <div class={`rounded-xl border px-3 py-2 flex flex-col items-start sm:flex-row sm:items-center justify-between gap-1.5 sm:gap-2 ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'}`}>
        <div class="min-w-0">
          <div class="text-[11px] text-slate-400">Anexos Fotográficos</div>
          <div class="text-[11px] text-slate-400">WebP/JPEG comprimido</div>
        </div>
        <div class="text-lg sm:text-xl font-extrabold font-mono text-[#0080FF]">{hData?.kpis.total_attachments ?? 0}</div>
      </div>
    </div>

    <!-- Barra de filtros homogénea con Centro de Control de Órdenes -->
    <div class={`rounded-xl border p-2.5 sm:p-3 space-y-2.5 ${
      appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200 shadow-xs'
    }`}>
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class={`flex flex-wrap p-0.5 rounded-full border text-xs ${
          appSession.isDarkMode ? 'bg-white/[0.03] border-white/[0.08]' : 'bg-slate-100 border-slate-200'
        }`}>
          <button
            type="button"
            onclick={() => (historyInnerTab = 'list')}
            class={`px-3 py-1 rounded-full font-semibold cursor-pointer transition ${
              historyInnerTab === 'list'
                ? 'bg-[#0080FF] text-white'
                : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
            }`}
          >
            Historial ({hData?.total_count ?? 0})
          </button>
          <button
            type="button"
            onclick={() => (historyInnerTab = 'ranking')}
            class={`px-3 py-1 rounded-full font-semibold cursor-pointer transition ${
              historyInnerTab === 'ranking'
                ? 'bg-[#0080FF] text-white'
                : appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'
            }`}
          >
            Ranking por Técnico ({hData?.ranking.length ?? 0})
          </button>
        </div>

        <div class="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            onclick={() => checklistsStore.loadInspections()}
            class={`h-8 px-3.5 rounded-full border text-xs font-medium cursor-pointer transition ${
              appSession.isDarkMode
                ? 'border-white/[0.08] bg-white/[0.04] text-slate-300 hover:border-white/[0.18] hover:text-white'
                : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300 hover:bg-slate-50'
            }`}
          >
            Actualizar
          </button>
          {#if appSession.canExportChecklists}
            <button
              type="button"
              disabled={checklistsStore.exportingExcel}
              onclick={checklistsStore.handleExportExcel}
              class="h-8 px-3.5 rounded-full bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-white text-xs font-semibold cursor-pointer transition"
            >
              {checklistsStore.exportingExcel ? 'Generando...' : 'Exportar Excel'}
            </button>
          {/if}
        </div>
      </div>

      <form
        onsubmit={(e) => {
          e.preventDefault();
          void checklistsStore.loadInspections(true);
        }}
        class="flex flex-nowrap items-center gap-1.5 sm:gap-2 min-w-0"
      >
        <div class="relative flex-1 min-w-0">
          <svg
            class={`w-3.5 h-3.5 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none ${
              appSession.isDarkMode ? 'text-slate-400' : 'text-slate-400'
            }`}
            fill="none"
            stroke="currentColor"
            viewBox="0 0 24 24"
          >
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"/>
          </svg>
          <input
            type="text"
            bind:value={checklistsStore.historySearch}
            placeholder="Buscar por líder, auxiliar, plantilla u observación..."
            class={`w-full h-8 rounded-full pl-8 pr-7 text-xs border transition-colors focus:outline-none ${
              appSession.isDarkMode
                ? 'bg-white/[0.03] border-white/[0.1] text-white placeholder-slate-400 focus:border-[#0080FF]/50'
                : 'bg-slate-50 border-slate-200 text-slate-900 placeholder-slate-400 focus:border-[#0080FF]/60'
            }`}
          />
          {#if checklistsStore.historySearch}
            <button
              type="button"
              onclick={() => {
                checklistsStore.historySearch = '';
                void checklistsStore.loadInspections(true);
              }}
              aria-label="Limpiar búsqueda de historial"
              class="absolute right-2.5 top-1/2 -translate-y-1/2 text-xs text-slate-400 hover:text-slate-200 cursor-pointer"
            >
              ✕
            </button>
          {/if}
        </div>
        <button
          type="submit"
          class={`h-8 px-3 sm:px-4 rounded-full text-xs font-medium flex-shrink-0 transition-colors cursor-pointer ${
            appSession.isDarkMode
              ? 'bg-white/[0.08] hover:bg-white/[0.15] text-white'
              : 'bg-slate-900 hover:bg-slate-800 text-white'
          }`}
        >
          Buscar
        </button>
      </form>

      <div class={`flex flex-wrap items-center gap-1.5 pt-2 border-t ${
        appSession.isDarkMode ? 'border-white/[0.05]' : 'border-slate-200/80'
      }`}>
        <SingleFilterDropdown
          label="Tipo"
          items={historyAuditTypeOptions}
          bind:value={checklistsStore.historyAuditTypeId}
          defaultId=""
          isDarkMode={appSession.isDarkMode}
          dropdownWidthClass="w-64"
          title="Filtrar por tipo de auditoría"
          onchange={() => {
            if (
              checklistsStore.historyAuditTypeId &&
              checklistsStore.historyTemplateId &&
              !checklistsStore.templates.some(
                (t) =>
                  t.id === checklistsStore.historyTemplateId &&
                  t.audit_type_id === checklistsStore.historyAuditTypeId
              )
            ) {
              checklistsStore.historyTemplateId = '';
            }
            void checklistsStore.loadInspections(true);
          }}
        />

        <SingleFilterDropdown
          label="Plantilla"
          items={historyTemplateOptions}
          bind:value={checklistsStore.historyTemplateId}
          defaultId=""
          isDarkMode={appSession.isDarkMode}
          dropdownWidthClass="w-72"
          title="Filtrar por plantilla de checklist"
          onchange={() => checklistsStore.loadInspections(true)}
        />

        <SingleFilterDropdown
          label="Resultado"
          items={HISTORY_RESULT_OPTIONS}
          bind:value={checklistsStore.historyResultStatus}
          defaultId=""
          isDarkMode={appSession.isDarkMode}
          dropdownWidthClass="w-56"
          title="Filtrar por resultado de evaluación"
          onchange={() => checklistsStore.loadInspections(true)}
        />

        <SingleFilterDropdown
          label="Flujo"
          items={HISTORY_WORKFLOW_OPTIONS}
          bind:value={checklistsStore.historyWorkflowStatus}
          defaultId=""
          isDarkMode={appSession.isDarkMode}
          dropdownWidthClass="w-60"
          title="Filtrar por estado de flujo de la auditoría"
          onchange={() => checklistsStore.loadInspections(true)}
        />

        <label
          class={`inline-flex items-center gap-1.5 px-3 py-1.5 sm:py-1 rounded-full text-xs font-medium border transition-colors ${
            checklistsStore.historyDateFrom
              ? 'border-[#0080FF]/50 bg-[#0080FF]/12 text-[#0080FF] font-semibold'
              : appSession.isDarkMode
                ? 'border-white/[0.08] bg-white/[0.04] text-slate-300 hover:border-white/[0.18]'
                : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300'
          }`}
          title="Desde fecha"
        >
          <span class="font-normal text-slate-400">Desde:</span>
          <input
            type="date"
            bind:value={checklistsStore.historyDateFrom}
            onchange={() => checklistsStore.loadInspections(true)}
            class={`bg-transparent text-xs font-mono focus:outline-none cursor-pointer ${
              appSession.isDarkMode ? '[color-scheme:dark]' : ''
            }`}
          />
        </label>

        <label
          class={`inline-flex items-center gap-1.5 px-3 py-1.5 sm:py-1 rounded-full text-xs font-medium border transition-colors ${
            checklistsStore.historyDateTo
              ? 'border-[#0080FF]/50 bg-[#0080FF]/12 text-[#0080FF] font-semibold'
              : appSession.isDarkMode
                ? 'border-white/[0.08] bg-white/[0.04] text-slate-300 hover:border-white/[0.18]'
                : 'border-slate-200 bg-white text-slate-700 hover:border-slate-300'
          }`}
          title="Hasta fecha"
        >
          <span class="font-normal text-slate-400">Hasta:</span>
          <input
            type="date"
            bind:value={checklistsStore.historyDateTo}
            onchange={() => checklistsStore.loadInspections(true)}
            class={`bg-transparent text-xs font-mono focus:outline-none cursor-pointer ${
              appSession.isDarkMode ? '[color-scheme:dark]' : ''
            }`}
          />
        </label>

        {#if hasActiveHistoryFilters}
          <button
            type="button"
            onclick={clearHistoryFilters}
            title="Restablecer todos los filtros y búsqueda"
            class={`px-3 py-1.5 rounded-full text-xs font-medium transition-colors flex items-center gap-1 cursor-pointer ${
              appSession.isDarkMode
                ? 'bg-rose-500/12 hover:bg-rose-500/20 text-rose-300'
                : 'bg-rose-50 hover:bg-rose-100 text-rose-700'
            }`}
          >
            <svg class="w-3.5 h-3.5 text-rose-400" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15"/>
            </svg>
            <span>Limpiar</span>
          </button>
        {/if}
      </div>
    </div>

    {#if checklistsStore.loadingInspections && !hData}
      <div class="p-8 text-center text-xs text-slate-400">Cargando inspecciones registradas...</div>
    {:else if historyInnerTab === 'list'}
      {#if !hData || hData.items.length === 0}
        <EmptyState
          isDarkMode={appSession.isDarkMode}
          message="No se encontraron inspecciones de checklist con los filtros seleccionados."
        />
      {:else}
        <!-- Vista móvil en tarjetas (< lg) -->
        <div class="lg:hidden space-y-2">
          {#each hData.items as row (row.id)}
            {@const wfChip = workflowMiniBadge(row.workflow_status, row.reopen_request_status)}
            <div class={`rounded-xl border p-3 space-y-1.5 ${
              appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'
            }`}>
              <div class="flex flex-col sm:flex-row sm:items-start justify-between gap-2">
                <div class="min-w-0">
                  <div class="flex flex-wrap items-center gap-1.5">
                    <span class="text-xs font-bold truncate">{row.technician_name}</span>
                    {#if row.technician_crew_role === 'AUXILIAR'}
                      <span class="px-1.5 py-0.2 rounded bg-violet-500/15 text-violet-300 border border-violet-500/35 text-[9px] font-bold">Aux.</span>
                    {/if}
                    {#if row.assistants_count > 0}
                      <span
                        title={row.assistants_summary || ''}
                        class={`px-1.5 py-0.2 rounded border text-[9px] font-bold ${
                          row.absent_assistants_count > 0
                            ? 'bg-amber-500/15 text-amber-300 border-amber-500/35'
                            : 'bg-sky-500/15 text-sky-300 border-sky-500/30'
                        }`}
                      >
                        +{row.assistants_count} aux.{row.absent_assistants_count > 0 ? ` · ${row.absent_assistants_count} aus.` : ''}
                      </span>
                    {/if}
                  </div>
                  <div class="text-[11px] text-slate-400 truncate">
                    {row.template_name} · {row.template_category_tag} · {formatIsoDate(row.inspection_date)}
                  </div>
                </div>
                <div class="flex flex-row sm:flex-col flex-wrap items-center sm:items-end gap-1.5 sm:gap-1 shrink-0">
                  {#if row.workflow_status === 'FINALIZADA'}
                    <span class={`px-2 py-0.5 rounded-full text-[10px] font-bold border ${getChecklistResultBadgeClasses(row.result_status, appSession.isDarkMode)}`}>
                      {row.score_pct}% · {getChecklistResultLabel(row.result_status)}
                    </span>
                  {/if}
                  {#if wfChip}
                    <span class={`px-2 py-0.5 rounded-full text-[10px] font-bold border ${wfChip.cls}`}>
                      {wfChip.text}
                    </span>
                  {/if}
                </div>
              </div>

              <div class={`flex flex-wrap items-center justify-between gap-2 text-[11px] text-slate-400 pt-1 border-t ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
                <span>{row.base_name || 'Sin base'} · {row.contractor_name || 'Interno'}</span>
                <span class="font-mono text-[#0080FF]">{row.attachments_count} foto(s)</span>
              </div>

              <div class="flex items-center justify-end gap-2 pt-0.5">
                {#if (row.workflow_status === 'EN_CURSO' || row.workflow_status === 'REABIERTA') && appSession.canApplyChecklists}
                  <button
                    type="button"
                    onclick={() => checklistsStore.openResumeInApplyTab(row.id)}
                    class="px-3 py-1.5 rounded-lg bg-emerald-600 text-white text-xs font-semibold cursor-pointer"
                  >
                    Continuar
                  </button>
                {/if}
                <button
                  type="button"
                  onclick={() => checklistsStore.openInspectionDetail(row.id)}
                  class="px-3 py-1.5 rounded-lg bg-[#0080FF] text-white text-xs font-semibold cursor-pointer"
                >
                  Ver Detalle
                </button>
              </div>
            </div>
          {/each}
        </div>

        <!-- Tabla escritorio (>= lg) compacta -->
        <div class={`hidden lg:block rounded-xl border overflow-hidden ${
          appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'
        }`}>
          <div class="overflow-x-auto">
            <table class="w-full text-left text-[11px]">
              <thead class={`border-b ${
                appSession.isDarkMode ? 'bg-[#060a14] border-slate-800 text-slate-400' : 'bg-slate-50 border-slate-200 text-slate-600'
              }`}>
                <tr>
                  <th class="py-2 px-2.5 font-semibold">Fecha</th>
                  <th class="py-2 px-2.5 font-semibold">Técnico</th>
                  <th class="py-2 px-2.5 font-semibold">Plantilla / Tipo Auditoría</th>
                  <th class="py-2 px-2.5 font-semibold">Base / Empresa</th>
                  <th class="py-2 px-2.5 font-semibold">Inspector</th>
                  <th class="py-2 px-2.5 font-semibold">Puntaje</th>
                  <th class="py-2 px-2.5 font-semibold">Fotos</th>
                  <th class="py-2 px-2.5 font-semibold">Estado / Flujo</th>
                  <th class="py-2 px-2.5 font-semibold text-right">Acciones</th>
                </tr>
              </thead>
              <tbody class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800' : 'divide-slate-200'}`}>
                {#each hData.items as row (row.id)}
                  {@const wfChip = workflowMiniBadge(row.workflow_status, row.reopen_request_status)}
                  {@const rColor = sanitizeHexColor(row.audit_type_color || undefined, '#64748b')}
                  <tr class={appSession.isDarkMode ? 'hover:bg-white/[0.03]' : 'hover:bg-slate-50'}>
                    <td class="py-1.5 px-2.5 font-mono whitespace-nowrap">{formatIsoDate(row.inspection_date)}</td>
                    <td class="py-1.5 px-2.5 font-semibold max-w-[215px]">
                      <div class="flex items-center gap-1.5 min-w-0">
                        <span class="truncate" title={row.technician_name}>{row.technician_name}</span>
                        {#if row.technician_crew_role === 'AUXILIAR'}
                          <span class="px-1.5 py-0.2 rounded bg-violet-500/15 text-violet-300 border border-violet-500/35 text-[9px] font-bold shrink-0">Aux.</span>
                        {/if}
                        {#if row.assistants_count > 0}
                          <span
                            title={`Auxiliares: ${row.assistants_summary || ''}`}
                            class={`px-1.5 py-0.2 rounded border text-[9px] font-bold shrink-0 ${
                              row.absent_assistants_count > 0
                                ? 'bg-amber-500/15 text-amber-300 border-amber-500/35'
                                : 'bg-sky-500/15 text-sky-300 border-sky-500/30'
                            }`}
                          >
                            +{row.assistants_count} aux.{row.absent_assistants_count > 0 ? ` · ${row.absent_assistants_count} aus.` : ''}
                          </span>
                        {/if}
                      </div>
                    </td>
                    <td class="py-1.5 px-2.5 max-w-[230px]">
                      <div class="flex items-center gap-1.5 truncate" title={`${row.template_name} · ${row.template_category_tag}`}>
                        <span class="font-medium truncate">{row.template_name}</span>
                        {#if row.template_category_tag}
                          <span class="inline-flex items-center gap-1 text-[10px] shrink-0 font-semibold" style={`color: ${rColor};`}>
                            <span class="w-1.5 h-1.5 rounded-full" style={`background-color: ${rColor};`}></span>
                            <span class="truncate max-w-[110px]">{row.template_category_tag}</span>
                          </span>
                        {/if}
                      </div>
                    </td>
                    <td class="py-1.5 px-2.5 text-slate-400 max-w-[175px] truncate" title={`${row.base_name || 'Sin base'} · ${row.contractor_name || 'Interno'}`}>
                      {row.base_name || 'Sin base'} · {row.contractor_name || 'Interno'}
                    </td>
                    <td class="py-1.5 px-2.5 text-slate-400 max-w-[130px] truncate" title={row.inspector_name}>{row.inspector_name}</td>
                    <td class="py-1.5 px-2.5 font-mono font-bold whitespace-nowrap">
                      {row.score_pct}%
                    </td>
                    <td class="py-1.5 px-2.5 font-mono text-[#0080FF] whitespace-nowrap">{row.attachments_count}</td>
                    <td class="py-1.5 px-2.5 whitespace-nowrap">
                      <div class="inline-flex items-center gap-1">
                        {#if row.workflow_status === 'FINALIZADA'}
                          <span class={`px-2 py-0.5 rounded-full border text-[10px] font-bold ${getChecklistResultBadgeClasses(row.result_status, appSession.isDarkMode)}`}>
                            {getChecklistResultLabel(row.result_status)}
                          </span>
                        {/if}
                        {#if wfChip}
                          <span class={`px-1.5 py-0.5 rounded-full border text-[10px] font-bold ${wfChip.cls}`}>
                            {wfChip.text}
                          </span>
                        {/if}
                      </div>
                    </td>
                    <td class="py-1.5 px-2.5 text-right whitespace-nowrap space-x-1">
                      {#if (row.workflow_status === 'EN_CURSO' || row.workflow_status === 'REABIERTA') && appSession.canApplyChecklists}
                        <button
                          type="button"
                          onclick={() => checklistsStore.openResumeInApplyTab(row.id)}
                          class="px-2 py-1 rounded bg-emerald-600 hover:bg-emerald-500 text-white text-[10px] font-bold cursor-pointer"
                        >
                          Continuar
                        </button>
                      {/if}
                      <button
                        type="button"
                        onclick={() => checklistsStore.openInspectionDetail(row.id)}
                        class="px-2 py-1 rounded bg-[#0080FF] hover:bg-[#0070E0] text-white text-[10px] font-semibold cursor-pointer"
                      >
                        {row.reopen_request_status === 'PENDIENTE' && appSession.canApproveChecklistReopen ? 'Revisar' : 'Detalle'}
                      </button>
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        </div>

        <PaginationBar
          currentCount={hData.items.length}
          totalItems={hData.total_count}
          currentPage={hData.page}
          pageSize={hData.page_size}
          isLoading={checklistsStore.loadingInspections}
          isDarkMode={appSession.isDarkMode}
          itemLabel="inspecciones"
          onPageChange={(nextPage) => {
            checklistsStore.historyPage = nextPage;
            void checklistsStore.loadInspections();
          }}
          onPageSizeChange={(nextSize) => {
            checklistsStore.historyPageSize = nextSize;
            void checklistsStore.loadInspections(true);
          }}
        />
      {/if}
    {:else}
      <!-- RANKING POR TÉCNICO -->
      {#if !hData || hData.ranking.length === 0}
        <EmptyState
          isDarkMode={appSession.isDarkMode}
          message="No hay ranking calculado para los filtros actuales."
        />
      {:else}
        <!-- Tarjetas móvil ranking (< md) -->
        <div class="md:hidden space-y-2.5">
          {#each hData.ranking as r, idx (r.technician_id)}
            <div class={`rounded-xl border p-3.5 space-y-1.5 ${
              appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'
            }`}>
              <div class="flex items-center justify-between gap-2">
                <div class="min-w-0 font-bold text-xs truncate">
                  #{idx + 1} · {r.technician_name}
                </div>
                <span class="font-mono text-sm font-extrabold text-[#0080FF] shrink-0">
                  {r.avg_score_pct}%
                </span>
              </div>
              <div class="text-[11px] text-slate-400">
                {r.base_name || 'Sin base'} · {r.contractor_name || 'Interno'}
              </div>
              <div class="flex flex-wrap items-center gap-3 text-[11px] pt-1">
                <span>Eval: <strong class="font-mono">{r.inspections_count}</strong></span>
                <span class="text-emerald-400">Aprob: <strong class="font-mono">{r.approved_count}</strong></span>
                <span class="text-amber-400">Bajo meta: <strong class="font-mono">{r.below_goal_count}</strong></span>
                <span class="text-rose-400">Crít: <strong class="font-mono">{r.critical_fail_count}</strong></span>
                <span class="text-rose-300">Aus: <strong class="font-mono">{r.absent_count}</strong></span>
              </div>
            </div>
          {/each}
        </div>

        <!-- Tabla escritorio ranking (>= md) compacta -->
        <div class={`hidden md:block rounded-xl border overflow-hidden ${
          appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800' : 'bg-white border-slate-200'
        }`}>
          <div class="overflow-x-auto">
            <table class="w-full text-left text-[11px]">
              <thead class={`border-b ${
                appSession.isDarkMode ? 'bg-[#060a14] border-slate-800 text-slate-400' : 'bg-slate-50 border-slate-200 text-slate-600'
              }`}>
                <tr>
                  <th class="py-2 px-2.5 font-semibold">#</th>
                  <th class="py-2 px-2.5 font-semibold">Técnico</th>
                  <th class="py-2 px-2.5 font-semibold">Base / Empresa</th>
                  <th class="py-2 px-2.5 font-semibold">Auditorías</th>
                  <th class="py-2 px-2.5 font-semibold">Promedio</th>
                  <th class="py-2 px-2.5 font-semibold">Aprobadas</th>
                  <th class="py-2 px-2.5 font-semibold">Bajo Meta</th>
                  <th class="py-2 px-2.5 font-semibold">Críticas</th>
                  <th class="py-2 px-2.5 font-semibold">Ausencias</th>
                  <th class="py-2 px-2.5 font-semibold">Última Eval.</th>
                </tr>
              </thead>
              <tbody class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800' : 'divide-slate-200'}`}>
                {#each hData.ranking as r, idx (r.technician_id)}
                  <tr class={appSession.isDarkMode ? 'hover:bg-white/[0.03]' : 'hover:bg-slate-50'}>
                    <td class="py-1.5 px-2.5 font-mono font-bold text-slate-400">{idx + 1}</td>
                    <td class="py-1.5 px-2.5 font-semibold max-w-[220px] truncate" title={r.technician_name}>{r.technician_name}</td>
                    <td class="py-1.5 px-2.5 text-slate-400 max-w-[200px] truncate">{r.base_name || 'Sin base'} · {r.contractor_name || 'Interno'}</td>
                    <td class="py-1.5 px-2.5 font-mono">{r.inspections_count}</td>
                    <td class="py-1.5 px-2.5 font-mono font-bold text-[#0080FF]">{r.avg_score_pct}%</td>
                    <td class="py-1.5 px-2.5 font-mono text-emerald-400">{r.approved_count}</td>
                    <td class="py-1.5 px-2.5 font-mono text-amber-400">{r.below_goal_count}</td>
                    <td class="py-1.5 px-2.5 font-mono text-rose-400">{r.critical_fail_count}</td>
                    <td class="py-1.5 px-2.5 font-mono text-rose-300">{r.absent_count}</td>
                    <td class="py-1.5 px-2.5 font-mono text-slate-400">{formatIsoDate(r.last_inspection_date)}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        </div>
      {/if}
    {/if}
  {/if}

  <!-- SUBMÓDULO 3: CONFIGURACIÓN DE PLANTILLAS Y PUNTAJES -->
  {#if appSession.checklistSubtab === 'config' && appSession.canManageChecklistTemplates}
    <LazyView
      chunkKey="checklist-config"
      loader={loadChecklistConfigTab}
      label="Configuración de Plantillas"
      isDarkMode={appSession.isDarkMode}
      sessionGeneration={appSession.sessionGeneration}
      compact={true}
    />
  {/if}
</div>

{#if checklistsStore.selectedDetail || checklistsStore.lightboxAttachment}
  <LazyView
    chunkKey="checklist-detail-modal"
    loader={loadChecklistDetailModal}
    label="Detalle de Inspección"
    isDarkMode={appSession.isDarkMode}
    sessionGeneration={appSession.sessionGeneration}
    compact={true}
  />
{/if}
