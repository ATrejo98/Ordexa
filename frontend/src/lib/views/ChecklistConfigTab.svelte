<script lang="ts">
  import EmptyState from '../components/EmptyState.svelte';
  import OrdexaSelect, { type OrdexaSelectOption } from '../components/OrdexaSelect.svelte';
  import {
    countTemplateRequiredPhotoItems,
    isTemplateBase100Complete,
  } from '../checklistScoring';
  import { sanitizeHexColor } from '../filterUtils';
  import { appSession } from '../state/appSession.svelte';
  import { checklistsStore } from '../state/checklistsStore.svelte';
  import type { ChecklistAuditType, ChecklistTemplateView } from '../types';

  const AUDIT_SWATCHES = [
    '#0080FF',
    '#10b981',
    '#f59e0b',
    '#ef4444',
    '#8b5cf6',
    '#ec4899',
    '#06b6d4',
    '#64748b',
  ];

  // Gestión desplegable de Tipos de Auditoría
  let showAuditTypesManager = $state(false);
  let showAuditTypeForm = $state(false);
  let editingAuditTypeId = $state<string | null>(null);
  let auditName = $state('');
  let auditCode = $state('');
  let auditColor = $state('#0080FF');
  let auditDesc = $state('');
  let auditActive = $state(true);

  // Filtro en lista lateral de plantillas
  let templateSearch = $state('');
  let filterAuditTypeId = $state('');

  // Modal de Nueva Plantilla + creación rápida de Tipo dentro del modal
  let showCreateTemplateModal = $state(false);
  let showQuickAuditTypeInModal = $state(false);
  let quickAuditTypeName = $state('');
  let quickAuditTypeColor = $state('#0080FF');
  let newTplName = $state('');
  let newTplAuditTypeId = $state('');
  let newTplPassScore = $state(85);
  let newTplMaxPhotos = $state(6);
  let newTplAllowNa = $state(true);
  let newTplTrackQty = $state(false);
  let newTplAllowAssistants = $state(true);
  let newTplAllowAbsentZero = $state(false);
  let newTplStarterCat = $state('');
  let newTplDesc = $state('');

  // Edición de reglas generales (plegable con resumen visible)
  let showRulesPanel = $state(false);
  let editTplName = $state('');
  let editTplAuditTypeId = $state('');
  let editTplDesc = $state('');
  let editTplPass = $state(85);
  let editTplMaxPhotos = $state(6);
  let editTplAllowNa = $state(true);
  let editTplTrackQty = $state(false);
  let editTplAllowAssistants = $state(true);
  let editTplAllowAbsentZero = $state(false);
  let editTplActive = $state(true);
  let lastSyncedTplKey = $state('');
  let lastAutoOpenedTplId = $state('');

  // Nueva categoría + formulario contextual por categoría
  let newCatName = $state('');
  let openAddCatId = $state<string | null>(null);
  let newItemLabel = $state('');
  let newItemPoints = $state(25);
  let newItemExpectedQty = $state(1);
  let newItemCritical = $state(false);
  let newItemRequirePhoto = $state(false);

  // Renombrar categoría inline
  let renamingCatId = $state<string | null>(null);
  let renameCatDraft = $state('');

  // Edición inline de ítem
  let editingItemId = $state<string | null>(null);
  let editItemLabel = $state('');
  let editItemPoints = $state(25);
  let editItemExpectedQty = $state(1);

  let selectedTpl: ChecklistTemplateView | null = $derived(checklistsStore.selectedConfigTemplate);
  let lastConfigSessionGen = appSession.sessionGeneration;

  $effect(() => {
    const gen = appSession.sessionGeneration;
    if (gen !== lastConfigSessionGen) {
      lastConfigSessionGen = gen;
      showAuditTypesManager = false;
      showAuditTypeForm = false;
      editingAuditTypeId = null;
      auditName = '';
      auditCode = '';
      auditDesc = '';
      templateSearch = '';
      filterAuditTypeId = '';
      showCreateTemplateModal = false;
      showQuickAuditTypeInModal = false;
      showRulesPanel = false;
      openAddCatId = null;
      renamingCatId = null;
      editingItemId = null;
    }
  });
  let activeAuditTypes: ChecklistAuditType[] = $derived(
    checklistsStore.auditTypes.filter((a) => a.is_active)
  );

  let editAuditTypeOptions = $derived<OrdexaSelectOption[]>([
    { value: '', label: '-- Sin tipo asignado --' },
    ...(selectedTpl?.audit_type_id && !activeAuditTypes.some((a) => a.id === selectedTpl?.audit_type_id)
      ? [{
          value: selectedTpl.audit_type_id,
          label: `${selectedTpl.audit_type_name || selectedTpl.category_tag} (Inactivo)`,
          dotColor: selectedTpl.audit_type_color || undefined,
        }]
      : []),
    ...activeAuditTypes.map((at) => ({
      value: at.id,
      label: at.name,
      dotColor: at.color || undefined,
    })),
  ]);

  let modalAuditTypeOptions = $derived<OrdexaSelectOption[]>([
    { value: '', label: '-- Sin tipo asignado --' },
    ...activeAuditTypes.map((at) => ({
      value: at.id,
      label: at.name,
      dotColor: at.color || undefined,
    })),
  ]);
  let filteredTemplates: ChecklistTemplateView[] = $derived.by(() => {
    const q = templateSearch.trim().toLowerCase();
    return checklistsStore.templates.filter((tpl) => {
      if (filterAuditTypeId && tpl.audit_type_id !== filterAuditTypeId) return false;
      if (q) {
        const hay = `${tpl.name} ${tpl.code} ${tpl.audit_type_name || tpl.category_tag}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  });

  function suggestedPointsForRemaining(rem: number): number {
    if (rem <= 0) return 10;
    if (rem <= 25) return rem;
    return 25;
  }

  $effect(() => {
    const tpl = selectedTpl;
    if (!tpl) return;
    const key = `${tpl.id}:${tpl.updated_at}:${tpl.categories.length}:${tpl.audit_type_id || ''}:${tpl.category_tag}:${tpl.track_quantities}:${tpl.allow_assistants}:${tpl.allow_absent_zero}`;
    if (key !== lastSyncedTplKey) {
      lastSyncedTplKey = key;
      editTplName = tpl.name;
      editTplAuditTypeId = tpl.audit_type_id || '';
      editTplDesc = tpl.description || '';
      editTplPass = tpl.pass_score_pct;
      editTplMaxPhotos = tpl.max_photos;
      editTplAllowNa = tpl.allow_na;
      editTplTrackQty = tpl.track_quantities;
      editTplAllowAssistants = tpl.allow_assistants;
      editTplAllowAbsentZero = tpl.allow_absent_zero;
      editTplActive = tpl.is_active;

      if (tpl.id !== lastAutoOpenedTplId) {
        lastAutoOpenedTplId = tpl.id;
        showRulesPanel = false;
        renamingCatId = null;
        editingItemId = null;
        const firstIncomplete = tpl.categories.find((c) => Number(c.total_points) < 100);
        if (firstIncomplete) {
          openAddCatId = firstIncomplete.id;
          newItemPoints = suggestedPointsForRemaining(Math.max(0, 100 - Number(firstIncomplete.total_points)));
        } else {
          openAddCatId = null;
        }
      } else if (openAddCatId && !tpl.categories.some((c) => c.id === openAddCatId)) {
        openAddCatId = null;
      }
    }
  });

  function resetAuditTypeForm() {
    editingAuditTypeId = null;
    auditName = '';
    auditCode = '';
    auditColor = '#0080FF';
    auditDesc = '';
    auditActive = true;
    showAuditTypeForm = false;
  }

  function startEditAuditType(auditType: ChecklistAuditType) {
    showAuditTypesManager = true;
    editingAuditTypeId = auditType.id;
    auditName = auditType.name;
    auditCode = auditType.code;
    auditColor = auditType.color || '#0080FF';
    auditDesc = auditType.description || '';
    auditActive = auditType.is_active;
    showAuditTypeForm = true;
  }

  async function handleSaveAuditType(e: SubmitEvent) {
    e.preventDefault();
    const clean = auditName.trim();
    if (clean.length < 2) return;
    if (editingAuditTypeId) {
      const ok = await checklistsStore.updateAuditType(editingAuditTypeId, {
        name: clean,
        code: auditCode.trim() || null,
        color: auditColor,
        description: auditDesc.trim() || null,
        is_active: auditActive,
      });
      if (ok) {
        lastSyncedTplKey = '';
        resetAuditTypeForm();
      }
      return;
    }
    const created = await checklistsStore.createAuditType({
      name: clean,
      code: auditCode.trim() || null,
      color: auditColor,
      description: auditDesc.trim() || null,
      is_active: auditActive,
    });
    if (created) {
      if (!newTplAuditTypeId) {
        newTplAuditTypeId = created.id;
      }
      resetAuditTypeForm();
    }
  }

  async function handleQuickAuditTypeCreate() {
    const clean = quickAuditTypeName.trim();
    if (clean.length < 2) return;
    const created = await checklistsStore.createAuditType({
      name: clean,
      color: quickAuditTypeColor,
      is_active: true,
    });
    if (created) {
      newTplAuditTypeId = created.id;
      quickAuditTypeName = '';
      showQuickAuditTypeInModal = false;
    }
  }

  function openCreateTemplateModal() {
    newTplName = '';
    newTplAuditTypeId =
      filterAuditTypeId || activeAuditTypes[0]?.id || '';
    newTplPassScore = 85;
    newTplMaxPhotos = 6;
    newTplAllowNa = true;
    newTplTrackQty = false;
    newTplAllowAssistants = true;
    newTplStarterCat = '';
    newTplDesc = '';
    showQuickAuditTypeInModal = false;
    quickAuditTypeName = '';
    showCreateTemplateModal = true;
  }

  async function handleCreateTemplate(e: SubmitEvent) {
    e.preventDefault();
    const clean = newTplName.trim();
    if (clean.length < 2) return;
    const created = await checklistsStore.createTemplate({
      name: clean,
      audit_type_id: newTplAuditTypeId || null,
      description: newTplDesc.trim() || null,
      pass_score_pct: Math.max(1, Math.min(100, Number(newTplPassScore) || 85)),
      max_photos: Math.max(0, Math.min(30, Number(newTplMaxPhotos) ?? 6)),
      allow_na: newTplAllowNa,
      track_quantities: newTplTrackQty,
      allow_assistants: newTplAllowAssistants,
      allow_absent_zero: newTplAllowAbsentZero,
      starter_category_name: newTplStarterCat.trim() || 'Categoría Principal',
    });
    if (created) {
      showCreateTemplateModal = false;
      filterAuditTypeId = '';
      templateSearch = '';
      lastAutoOpenedTplId = '';
      if (created.categories.length > 0) {
        openAddCatId = created.categories[0].id;
        newItemPoints = 25;
      }
    }
  }

  async function handleSaveTemplateMeta(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedTpl || editTplName.trim().length < 2) return;
    const ok = await checklistsStore.updateTemplate(selectedTpl.id, {
      name: editTplName.trim(),
      audit_type_id: editTplAuditTypeId || null,
      description: editTplDesc.trim() || null,
      pass_score_pct: Math.max(1, Math.min(100, Number(editTplPass) || 85)),
      max_photos: Math.max(0, Math.min(30, Number(editTplMaxPhotos) ?? 6)),
      allow_na: editTplAllowNa,
      track_quantities: editTplTrackQty,
      allow_assistants: editTplAllowAssistants,
      allow_absent_zero: editTplAllowAbsentZero,
      is_active: editTplActive,
    });
    if (ok) {
      showRulesPanel = false;
    }
  }

  async function adjustMaxPhotosToRequired(tpl: ChecklistTemplateView, targetCount: number) {
    const clamped = Math.max(1, Math.min(30, targetCount));
    const ok = await checklistsStore.updateTemplate(tpl.id, {
      name: tpl.name,
      audit_type_id: tpl.audit_type_id,
      description: tpl.description,
      pass_score_pct: tpl.pass_score_pct,
      max_photos: clamped,
      allow_na: tpl.allow_na,
      track_quantities: tpl.track_quantities,
      allow_assistants: tpl.allow_assistants,
      allow_absent_zero: tpl.allow_absent_zero,
      is_active: tpl.is_active,
    });
    if (ok) {
      editTplMaxPhotos = clamped;
    }
  }

  function openCategoryItemForm(catId: string, totalPoints: number) {
    if (openAddCatId === catId) {
      openAddCatId = null;
      return;
    }
    openAddCatId = catId;
    newItemLabel = '';
    newItemExpectedQty = 1;
    newItemCritical = false;
    newItemRequirePhoto = false;
    newItemPoints = suggestedPointsForRemaining(Math.max(0, 100 - Number(totalPoints)));
  }

  async function handleAddCategory(e: SubmitEvent) {
    e.preventDefault();
    if (!selectedTpl || newCatName.trim().length < 2) return;
    const ok = await checklistsStore.addCategory(selectedTpl.id, newCatName.trim());
    if (ok) {
      newCatName = '';
      const updatedTpl = checklistsStore.selectedConfigTemplate;
      if (updatedTpl && updatedTpl.categories.length > 0) {
        const added = updatedTpl.categories[updatedTpl.categories.length - 1];
        openCategoryItemForm(added.id, added.total_points);
      }
    }
  }

  async function handleSaveCategoryRename(catId: string) {
    const clean = renameCatDraft.trim();
    if (clean.length < 2) return;
    const ok = await checklistsStore.renameCategory(catId, clean);
    if (ok) {
      renamingCatId = null;
    }
  }

  async function handleAddItemToCategory(e: SubmitEvent, categoryId: string) {
    e.preventDefault();
    if (newItemLabel.trim().length < 2) return;
    const pts = Math.max(1, Math.min(100, Number(newItemPoints) || 10));
    const ok = await checklistsStore.addItem(categoryId, {
      label: newItemLabel.trim(),
      points: pts,
      expected_quantity: Math.max(0, Math.min(9999, Math.trunc(Number(newItemExpectedQty) || 0))),
      is_critical: newItemCritical,
      require_photo: newItemRequirePhoto,
    });
    if (ok) {
      newItemLabel = '';
      newItemExpectedQty = 1;
      newItemCritical = false;
      newItemRequirePhoto = false;
      const catAfter = checklistsStore.selectedConfigTemplate?.categories.find((c) => c.id === categoryId);
      const rem = catAfter ? Math.max(0, 100 - Number(catAfter.total_points)) : 0;
      if (rem > 0) {
        newItemPoints = suggestedPointsForRemaining(rem);
      } else {
        openAddCatId = null;
      }
    }
  }

  function startEditItem(item: {
    id: string;
    label: string;
    points: number;
    expected_quantity: number;
  }) {
    editingItemId = item.id;
    editItemLabel = item.label;
    editItemPoints = item.points;
    editItemExpectedQty = item.expected_quantity ?? 1;
  }

  async function saveEditItem(item: {
    id: string;
    is_critical: boolean;
    require_photo: boolean;
    is_active: boolean;
  }) {
    if (editItemLabel.trim().length < 2) return;
    const ok = await checklistsStore.patchItem(item.id, {
      label: editItemLabel.trim(),
      points: Math.max(1, Math.min(100, Number(editItemPoints) || 10)),
      expected_quantity: Math.max(0, Math.min(9999, Math.trunc(Number(editItemExpectedQty) || 0))),
      is_critical: item.is_critical,
      require_photo: item.require_photo,
      is_active: item.is_active,
    });
    if (ok) editingItemId = null;
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' && showCreateTemplateModal) {
      showCreateTemplateModal = false;
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div class="space-y-3">
  <!-- Barra compacta y colapsable de Tipos de Auditoría -->
  <section class={`rounded-xl border px-3.5 py-2.5 shadow-sm ${
    appSession.isDarkMode ? 'bg-[#0b1220] border-slate-800' : 'bg-white border-slate-200'
  }`}>
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="order-1 flex items-center gap-1.5 shrink-0">
        <span class="text-xs font-bold">Tipos de Auditoría</span>
        <span class={`px-1.5 py-0.5 rounded-full text-[10px] font-bold font-mono ${
          appSession.isDarkMode ? 'bg-slate-800 text-sky-300' : 'bg-sky-100 text-sky-700'
        }`}>
          {checklistsStore.auditTypes.length}
        </span>
      </div>

      <div class="order-2 lg:order-3 flex flex-wrap items-center gap-1.5 sm:gap-2 shrink-0">
        {#if checklistsStore.auditTypes.length > 0}
          <button
            type="button"
            onclick={() => {
              showAuditTypesManager = !showAuditTypesManager;
              if (!showAuditTypesManager) resetAuditTypeForm();
            }}
            class={`px-2 py-1 sm:px-2.5 sm:py-1.5 rounded-lg text-[11px] font-semibold border transition cursor-pointer ${
              showAuditTypesManager
                ? appSession.isDarkMode
                  ? 'border-slate-600 bg-slate-800 text-white'
                  : 'border-slate-400 bg-slate-100 text-slate-900'
                : appSession.isDarkMode
                  ? 'border-slate-700 text-slate-300 hover:bg-slate-800'
                  : 'border-slate-300 text-slate-700 hover:bg-slate-50'
            }`}
          >
            {showAuditTypesManager ? 'Ocultar catálogo' : 'Gestionar tipos'}
          </button>
        {/if}
        <button
          type="button"
          onclick={() => {
            if (showAuditTypeForm) {
              resetAuditTypeForm();
            } else {
              resetAuditTypeForm();
              showAuditTypesManager = true;
              showAuditTypeForm = true;
            }
          }}
          class="px-2 py-1 sm:px-2.5 sm:py-1.5 rounded-lg text-[11px] font-bold bg-[#0080FF]/15 text-[#0080FF] border border-[#0080FF]/35 hover:bg-[#0080FF] hover:text-white transition cursor-pointer"
        >
          {showAuditTypeForm ? 'Cerrar' : '+ Nuevo Tipo'}
        </button>
      </div>

      {#if checklistsStore.auditTypes.length === 0}
        <span class={`order-3 lg:order-2 w-full lg:w-auto lg:flex-1 min-w-0 text-[11px] ${appSession.isDarkMode ? 'text-amber-300' : 'text-amber-700'}`}>
          Crea al menos un tipo (ej. Herramientas, EPP, Vehículo, NAP) para clasificar tus plantillas.
        </span>
      {:else}
        <div class="order-3 lg:order-2 w-full lg:w-auto lg:flex-1 flex flex-wrap items-center gap-1.5 min-w-0 max-w-full">
          <button
            type="button"
            onclick={() => (filterAuditTypeId = '')}
            class={`px-2 py-0.5 rounded-full text-[11px] font-semibold border transition cursor-pointer ${
              filterAuditTypeId === ''
                ? 'border-[#0080FF] bg-[#0080FF]/15 text-[#0080FF]'
                : appSession.isDarkMode
                  ? 'border-slate-700 text-slate-300 hover:bg-slate-800'
                  : 'border-slate-300 text-slate-600 hover:bg-slate-100'
            }`}
          >
            Todos
          </button>
          {#each checklistsStore.auditTypes as at (at.id)}
            {@const c = sanitizeHexColor(at.color, '#0080FF')}
            {@const isFiltered = filterAuditTypeId === at.id}
            <button
              type="button"
              onclick={() => (filterAuditTypeId = isFiltered ? '' : at.id)}
              title={`${at.name} (${at.templates_count} plantillas) · Clic para filtrar`}
              class={`inline-flex items-center gap-1.5 px-2.5 py-0.5 rounded-full text-[11px] font-semibold border transition cursor-pointer min-w-0 max-w-full sm:max-w-[220px] ${
                isFiltered
                  ? 'ring-1 ring-[#0080FF]'
                  : 'opacity-90 hover:opacity-100'
              } ${!at.is_active ? 'opacity-50 line-through' : ''}`}
              style={`background-color: ${c}18; border-color: ${isFiltered ? '#0080FF' : `${c}55`}; color: ${c};`}
            >
              <span class="w-1.5 h-1.5 rounded-full shrink-0" style={`background-color: ${c};`}></span>
              <span class="truncate">{at.name}</span>
              <span class="text-[10px] opacity-80 font-mono shrink-0">{at.templates_count}</span>
            </button>
          {/each}
        </div>
      {/if}
    </div>

    {#if showAuditTypesManager || checklistsStore.auditTypes.length === 0}
      {#if showAuditTypeForm}
        <form
          onsubmit={handleSaveAuditType}
          class={`mt-3 rounded-xl border p-3.5 space-y-3 ${
            appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
          }`}
        >
          <div class="text-xs font-bold">
            {editingAuditTypeId ? 'Editar Tipo de Auditoría' : 'Nuevo Tipo de Auditoría'}
          </div>
          <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3">
            <div>
              <label for="audit-type-name" class="block text-[11px] font-semibold text-slate-400 mb-1">
                Nombre *
              </label>
              <input
                id="audit-type-name"
                type="text"
                required
                minlength="2"
                maxlength="100"
                bind:value={auditName}
                placeholder="Ej. Herramientas Fibra"
                class={`w-full px-3 py-1.5 rounded-lg border text-xs outline-none ${
                  appSession.isDarkMode
                    ? 'bg-[#0b1220] border-slate-700 text-slate-100 focus:border-[#0080FF]'
                    : 'bg-white border-slate-300 text-slate-900 focus:border-[#0080FF]'
                }`}
              />
            </div>
            <div>
              <label for="audit-type-code" class="block text-[11px] font-semibold text-slate-400 mb-1">
                Código (Opcional)
              </label>
              <input
                id="audit-type-code"
                type="text"
                maxlength="64"
                bind:value={auditCode}
                placeholder="Autogenerado si se omite"
                class={`w-full px-3 py-1.5 rounded-lg border text-xs font-mono outline-none ${
                  appSession.isDarkMode
                    ? 'bg-[#0b1220] border-slate-700 text-slate-100 focus:border-[#0080FF]'
                    : 'bg-white border-slate-300 text-slate-900 focus:border-[#0080FF]'
                }`}
              />
            </div>
            <div>
              <span class="block text-[11px] font-semibold text-slate-400 mb-1">
                Color
              </span>
              <div class="flex flex-wrap items-center gap-1.5 min-h-[30px]">
                <input
                  type="color"
                  aria-label="Selector de color del tipo de auditoría"
                  bind:value={auditColor}
                  class="w-6 h-6 rounded cursor-pointer border-0 bg-transparent p-0"
                />
                {#each AUDIT_SWATCHES as sw (sw)}
                  <button
                    type="button"
                    aria-label={`Color ${sw}`}
                    onclick={() => (auditColor = sw)}
                    class={`w-4.5 h-4.5 rounded-full border-2 transition cursor-pointer ${
                      auditColor.toLowerCase() === sw.toLowerCase()
                        ? 'border-white scale-110 ring-1 ring-[#0080FF]'
                        : 'border-transparent opacity-80 hover:opacity-100'
                    }`}
                    style={`background-color: ${sw};`}
                  ></button>
                {/each}
              </div>
            </div>
            <div>
              <label for="audit-type-desc" class="block text-[11px] font-semibold text-slate-400 mb-1">
                Descripción (Opcional)
              </label>
              <input
                id="audit-type-desc"
                type="text"
                maxlength="300"
                bind:value={auditDesc}
                placeholder="Alcance operativo..."
                class={`w-full px-3 py-1.5 rounded-lg border text-xs outline-none ${
                  appSession.isDarkMode
                    ? 'bg-[#0b1220] border-slate-700 text-slate-100 focus:border-[#0080FF]'
                    : 'bg-white border-slate-300 text-slate-900 focus:border-[#0080FF]'
                }`}
              />
            </div>
          </div>

          <div class="flex flex-wrap items-center justify-between gap-2">
            {#if editingAuditTypeId}
              <label class="inline-flex items-center gap-2 text-xs font-medium cursor-pointer">
                <input type="checkbox" bind:checked={auditActive} class="accent-emerald-500" />
                <span>Tipo activo</span>
              </label>
            {:else}
              <span class="text-[11px] text-slate-400">Quedará disponible al crear o editar plantillas.</span>
            {/if}
            <div class="flex items-center gap-2">
              <button
                type="button"
                onclick={resetAuditTypeForm}
                class={`px-3 py-1.5 rounded-lg text-xs font-semibold border cursor-pointer ${
                  appSession.isDarkMode
                    ? 'border-slate-700 text-slate-300 hover:bg-slate-800'
                    : 'border-slate-300 text-slate-700 hover:bg-slate-100'
                }`}
              >
                Cancelar
              </button>
              <button
                type="submit"
                disabled={checklistsStore.savingConfig || auditName.trim().length < 2}
                class="px-4 py-1.5 rounded-lg text-xs font-bold bg-[#0080FF] text-white hover:bg-blue-600 disabled:opacity-50 cursor-pointer"
              >
                {editingAuditTypeId ? 'Guardar Cambios' : 'Crear Tipo'}
              </button>
            </div>
          </div>
        </form>
      {/if}

      {#if showAuditTypesManager && checklistsStore.auditTypes.length > 0}
        <div class="mt-3 grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-2.5">
          {#each checklistsStore.auditTypes as at (at.id)}
            {@const c = sanitizeHexColor(at.color, '#0080FF')}
            <div class={`rounded-xl border p-2.5 flex flex-wrap sm:flex-nowrap items-center justify-between gap-2 ${
              appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
            } ${!at.is_active ? 'opacity-60' : ''}`}>
              <div class="min-w-0 flex-1">
                <div class="flex items-center gap-1.5 min-w-0">
                  <span class="w-2.5 h-2.5 rounded-full shrink-0" style={`background-color: ${c};`}></span>
                  <span class="text-xs font-bold truncate" title={at.name}>{at.name}</span>
                </div>
                <div class="text-[10px] text-slate-400 font-mono truncate mt-0.5">
                  {at.code} · {at.templates_count} plantillas
                </div>
              </div>
              <div class="flex items-center gap-1 shrink-0">
                <button
                  type="button"
                  onclick={() => startEditAuditType(at)}
                  class="px-2.5 py-1.5 sm:px-2 sm:py-1 rounded text-[11px] font-semibold text-sky-400 hover:bg-sky-500/15 cursor-pointer"
                >
                  Editar
                </button>
                <button
                  type="button"
                  onclick={() => checklistsStore.requestDeleteAuditType(at)}
                  class="px-2.5 py-1.5 sm:px-2 sm:py-1 rounded text-[11px] font-semibold text-rose-400 hover:bg-rose-500/15 cursor-pointer"
                >
                  Eliminar
                </button>
              </div>
            </div>
          {/each}
        </div>
      {/if}
    {/if}
  </section>

  <!-- Espacio principal Maestro - Detalle -->
  <div class="grid grid-cols-1 lg:grid-cols-12 gap-4 items-start">
    <!-- Columna izquierda: Selector limpio de plantillas + Botón "+ Nueva Plantilla" -->
    <aside class={`lg:col-span-4 rounded-xl border p-3.5 space-y-3 min-w-0 ${
      appSession.isDarkMode ? 'bg-[#0b1220] border-slate-800' : 'bg-white border-slate-200'
    }`}>
      <div class="flex items-center justify-between gap-2">
        <div class="flex items-center gap-2 min-w-0">
          <h2 class="text-sm font-bold truncate">Plantillas</h2>
          <span class="px-2 py-0.5 rounded-full text-[11px] font-mono bg-[#0080FF]/15 text-[#0080FF] font-bold">
            {filteredTemplates.length}
          </span>
        </div>
        <button
          type="button"
          onclick={openCreateTemplateModal}
          class="px-3 py-1.5 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] text-white text-xs font-bold shadow-sm transition cursor-pointer shrink-0"
        >
          + Nueva Plantilla
        </button>
      </div>

      {#if checklistsStore.templates.length >= 3 || filterAuditTypeId}
        <div class="flex items-center gap-1.5">
          <div class="relative flex-1 min-w-0">
            <svg class="w-3.5 h-3.5 text-slate-400 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z" />
            </svg>
            <input
              type="text"
              bind:value={templateSearch}
              placeholder="Buscar plantilla..."
              class={`w-full h-8 rounded-full border pl-8 pr-7 text-xs outline-none transition-colors ${
                appSession.isDarkMode
                  ? 'bg-white/[0.03] border-white/[0.1] text-white placeholder:text-slate-400 focus:border-[#0080FF]/50'
                  : 'bg-slate-50 border-slate-200 text-slate-900 placeholder:text-slate-400 focus:border-[#0080FF]/60'
              }`}
            />
            {#if templateSearch}
              <button
                type="button"
                onclick={() => (templateSearch = '')}
                aria-label="Limpiar búsqueda"
                class="absolute right-2.5 top-1/2 -translate-y-1/2 text-xs text-slate-400 hover:text-slate-200 cursor-pointer"
              >
                ✕
              </button>
            {/if}
          </div>
          {#if filterAuditTypeId || templateSearch}
            <button
              type="button"
              onclick={() => {
                filterAuditTypeId = '';
                templateSearch = '';
              }}
              class={`px-3 py-1.5 rounded-full text-xs font-medium transition-colors cursor-pointer shrink-0 ${
                appSession.isDarkMode
                  ? 'bg-rose-500/12 hover:bg-rose-500/20 text-rose-300'
                  : 'bg-rose-50 hover:bg-rose-100 text-rose-700'
              }`}
            >
              Limpiar
            </button>
          {/if}
        </div>
      {/if}

      {#if filteredTemplates.length === 0}
        <div class={`rounded-xl border border-dashed p-5 text-center space-y-2.5 ${
          appSession.isDarkMode ? 'border-slate-800 bg-[#060a14]/60' : 'border-slate-300 bg-slate-50'
        }`}>
          <p class={`text-xs ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
            {checklistsStore.templates.length === 0
              ? 'Todavía no tienes plantillas configuradas.'
              : 'Ninguna plantilla coincide con el filtro actual.'}
          </p>
          <button
            type="button"
            onclick={openCreateTemplateModal}
            class="px-3.5 py-1.5 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] text-white text-xs font-bold cursor-pointer"
          >
            + Crear Plantilla
          </button>
        </div>
      {:else}
        <div class="space-y-2 max-h-64 lg:max-h-[620px] overflow-y-auto pr-0.5">
          {#each filteredTemplates as tpl (tpl.id)}
            {@const isSelected = selectedTpl?.id === tpl.id}
            {@const readyBase100 = isTemplateBase100Complete(tpl)}
            <button
              type="button"
              onclick={() => (checklistsStore.configTemplateId = tpl.id)}
              class={`w-full text-left p-3 rounded-xl border transition cursor-pointer ${
                isSelected
                  ? appSession.isDarkMode
                    ? 'border-[#0080FF] bg-[#060a14] ring-1 ring-[#0080FF]/40'
                    : 'border-[#0080FF] bg-sky-50/70 ring-1 ring-[#0080FF]/30'
                  : appSession.isDarkMode
                    ? 'border-slate-800 hover:bg-slate-800/40'
                    : 'border-slate-200 hover:bg-slate-50'
              }`}
            >
              <div class="flex items-start justify-between gap-2">
                <span class="text-xs font-bold leading-snug line-clamp-2 min-w-0">
                  {tpl.name}
                </span>
                <span class={`shrink-0 px-1.5 py-0.5 rounded text-[10px] font-mono font-bold ${
                  readyBase100
                    ? 'bg-emerald-500/15 text-emerald-400'
                    : 'bg-amber-500/15 text-amber-300'
                }`}>
                  {readyBase100 ? 'Base 100% ✓' : 'Ajustar pts'}
                </span>
              </div>

              <div class="flex flex-wrap items-center gap-x-2 gap-y-0.5 mt-1 min-w-0 text-[11px]">
                {#if tpl.audit_type_color}
                  {@const tColor = sanitizeHexColor(tpl.audit_type_color, '#64748b')}
                  <span
                    class="inline-flex items-center gap-1 font-medium min-w-0"
                    title={tpl.audit_type_name || tpl.category_tag}
                    style={`color: ${tColor};`}
                  >
                    <span class="w-1.5 h-1.5 rounded-full shrink-0" style={`background-color: ${tColor};`}></span>
                    <span class="truncate">{tpl.audit_type_name || tpl.category_tag}</span>
                  </span>
                {:else}
                  <span class={`truncate ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                    {tpl.category_tag}
                  </span>
                {/if}
                {#if !tpl.is_active}
                  <span class="px-1.5 py-0.2 rounded bg-rose-500/15 text-rose-400 font-semibold text-[10px]">
                    Inactiva
                  </span>
                {/if}
              </div>

              <div class={`text-[11px] mt-1.5 flex items-center justify-between gap-2 ${
                appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'
              }`}>
                <span>{tpl.categories.length} cat. · {tpl.active_items_count} ítems · {tpl.inspections_count} aplic.</span>
                <span class="font-mono">Mín {tpl.pass_score_pct}%</span>
              </div>
            </button>
          {/each}
        </div>
      {/if}
    </aside>

    <!-- Columna derecha: Constructor guiado de la Plantilla seleccionada -->
    <main class={`lg:col-span-8 rounded-xl border p-4 space-y-4 min-w-0 ${
      appSession.isDarkMode ? 'bg-[#0b1220] border-slate-800' : 'bg-white border-slate-200'
    }`}>
      {#if !selectedTpl}
        <div class="py-8 text-center space-y-3">
          <EmptyState
            isDarkMode={appSession.isDarkMode}
            message="Selecciona una plantilla de la izquierda o crea una nueva para configurar sus categorías e ítems."
          />
          <button
            type="button"
            onclick={openCreateTemplateModal}
            class="px-4 py-2 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] text-white text-xs font-bold shadow-sm cursor-pointer"
          >
            + Nueva Plantilla de Checklist
          </button>
        </div>
      {:else}
        {@const readyBase100 = isTemplateBase100Complete(selectedTpl)}
        {@const reqPhotoItemsCount = countTemplateRequiredPhotoItems(selectedTpl)}
        <!-- 1. Encabezado + Resumen compacto de Reglas -->
        <div class={`pb-3 border-b space-y-2.5 ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
          <div class="flex flex-col sm:flex-row sm:items-start justify-between gap-2.5">
            <div class="flex-1 min-w-0 space-y-1">
              <div class="flex flex-wrap items-center gap-2">
                <h2 class="text-sm sm:text-base font-bold truncate" title={selectedTpl.name}>
                  {selectedTpl.name}
                </h2>
                <span class={`px-2 py-0.5 rounded-full font-semibold text-[10px] border shrink-0 ${
                  readyBase100
                    ? 'bg-emerald-500/15 text-emerald-400 border-emerald-500/30'
                    : 'bg-amber-500/15 text-amber-300 border-amber-500/30'
                }`}>
                  {readyBase100 ? 'Base 100% ✓' : 'Ajustar a 100 pts'}
                </span>
                {#if !selectedTpl.is_active}
                  <span class="px-2 py-0.5 rounded-full bg-rose-500/15 text-rose-400 border border-rose-500/30 font-semibold text-[10px] shrink-0">
                    Inactiva
                  </span>
                {/if}
              </div>

              <div class={`text-[11px] flex flex-wrap items-center gap-x-2 gap-y-0.5 ${
                appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'
              }`}>
                {#if selectedTpl.audit_type_color}
                  {@const sColor = sanitizeHexColor(selectedTpl.audit_type_color, '#0080FF')}
                  <span class="inline-flex items-center gap-1.5 font-medium truncate">
                    <span class="w-1.5 h-1.5 rounded-full shrink-0" style={`background-color: ${sColor};`}></span>
                    <span class="truncate">{selectedTpl.audit_type_name || selectedTpl.category_tag}</span>
                  </span>
                  <span>·</span>
                {/if}
                <span>{selectedTpl.categories.length} categoría{selectedTpl.categories.length === 1 ? '' : 's'}</span>
              </div>

              {#if selectedTpl.description && !showRulesPanel}
                <p class={`text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                  {selectedTpl.description}
                </p>
              {/if}
            </div>

            <div class="flex items-center gap-2 shrink-0">
              <button
                type="button"
                onclick={() => (showRulesPanel = !showRulesPanel)}
                class={`px-3 py-1.5 rounded-lg border text-xs font-semibold transition cursor-pointer ${
                  showRulesPanel
                    ? appSession.isDarkMode
                      ? 'border-[#0080FF] bg-[#0080FF]/15 text-[#0080FF]'
                      : 'border-[#0080FF] bg-sky-50 text-[#0080FF]'
                    : appSession.isDarkMode
                      ? 'border-slate-700 bg-slate-800/70 text-slate-200 hover:bg-slate-800'
                      : 'border-slate-300 bg-slate-50 text-slate-700 hover:bg-slate-100'
                }`}
              >
                {showRulesPanel ? 'Ocultar Reglas' : 'Editar Reglas'}
              </button>
              <button
                type="button"
                onclick={() => checklistsStore.requestDeleteTemplate(selectedTpl!)}
                class={`px-2.5 py-1.5 rounded-lg border text-xs font-semibold transition cursor-pointer ${
                  appSession.isDarkMode
                    ? 'border-rose-500/35 bg-rose-950/35 text-rose-300 hover:bg-rose-900/50'
                    : 'border-rose-300 bg-rose-50 text-rose-700 hover:bg-rose-100'
                }`}
              >
                Eliminar
              </button>
            </div>
          </div>

          {#if !showRulesPanel}
            <div class={`rounded-lg px-2.5 py-1.5 flex flex-wrap items-center gap-x-3.5 gap-y-1 text-[11px] ${
              appSession.isDarkMode ? 'bg-[#060a14]/70 text-slate-400' : 'bg-slate-50 text-slate-600'
            }`}>
              <span>
                Meta <strong class={`font-mono ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-900'}`}>{selectedTpl.pass_score_pct}%</strong>
              </span>
              <span>
                Fotos <strong class={`font-mono ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-900'}`}>{selectedTpl.max_photos}</strong>{#if reqPhotoItemsCount > 0} ({reqPhotoItemsCount} oblig.){/if}
              </span>
              <span>
                N/A <strong class={appSession.isDarkMode ? 'text-slate-200' : 'text-slate-900'}>{selectedTpl.allow_na ? 'Sí' : 'No'}</strong>
              </span>
              <span>
                Cantidades <strong class={appSession.isDarkMode ? 'text-slate-200' : 'text-slate-900'}>{selectedTpl.track_quantities ? 'Sí' : 'No'}</strong>
              </span>
              <span>
                Auxiliares <strong class={appSession.isDarkMode ? 'text-slate-200' : 'text-slate-900'}>{selectedTpl.allow_assistants ? 'Sí' : 'No'}</strong>
              </span>
              <span>
                Ausente 0% <strong class={appSession.isDarkMode ? 'text-slate-200' : 'text-slate-900'}>{selectedTpl.allow_absent_zero ? 'Sí' : 'No'}</strong>
              </span>
            </div>
          {:else}
            <form
              onsubmit={handleSaveTemplateMeta}
              class={`rounded-xl border p-3.5 space-y-3 ${
                appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
              }`}
            >
              <div class="flex flex-wrap sm:flex-nowrap items-center justify-between gap-2">
                <span class="text-xs font-bold">Reglas Generales de la Plantilla</span>
                <div class="flex items-center gap-2">
                  <button
                    type="button"
                    onclick={() => (showRulesPanel = false)}
                    class={`px-2.5 py-1 rounded-lg border text-xs font-semibold cursor-pointer ${
                      appSession.isDarkMode ? 'border-slate-700 text-slate-300' : 'border-slate-300 text-slate-700'
                    }`}
                  >
                    Cancelar
                  </button>
                  <button
                    type="submit"
                    disabled={checklistsStore.savingConfig}
                    class="px-3 py-1 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-white text-xs font-bold cursor-pointer"
                  >
                    Guardar Reglas
                  </button>
                </div>
              </div>

              <div class="grid grid-cols-1 sm:grid-cols-12 gap-2.5 text-xs">
                <label class="sm:col-span-6 space-y-1">
                  <span class="font-semibold text-[11px] text-slate-400">Nombre del Checklist *</span>
                  <input
                    type="text"
                    bind:value={editTplName}
                    required
                    maxlength={120}
                    class={`w-full rounded-lg border px-2.5 py-1.5 text-xs ${
                      appSession.isDarkMode ? 'bg-[#0b1220] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-900'
                    }`}
                  />
                </label>
                <div class="sm:col-span-4 space-y-1">
                  <span class="block font-semibold text-[11px] text-slate-400">Tipo de Auditoría</span>
                  <OrdexaSelect
                    ariaLabel="Tipo de Auditoría"
                    options={editAuditTypeOptions}
                    bind:value={editTplAuditTypeId}
                    isDarkMode={appSession.isDarkMode}
                  />
                </div>
                <label class="sm:col-span-2 space-y-1">
                  <span class="font-semibold text-[11px] text-slate-400">Meta mín. %</span>
                  <input
                    type="number"
                    min="1"
                    max="100"
                    bind:value={editTplPass}
                    class={`w-full rounded-lg border px-2.5 py-1.5 text-xs font-mono ${
                      appSession.isDarkMode ? 'bg-[#0b1220] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-900'
                    }`}
                  />
                </label>

                <label class="sm:col-span-6 space-y-1">
                  <span class="font-semibold text-[11px] text-slate-400">Descripción breve</span>
                  <input
                    type="text"
                    bind:value={editTplDesc}
                    maxlength={500}
                    placeholder="Instrucción u objetivo de esta inspección..."
                    class={`w-full rounded-lg border px-2.5 py-1.5 text-xs ${
                      appSession.isDarkMode ? 'bg-[#0b1220] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-900'
                    }`}
                  />
                </label>
                <label class="sm:col-span-2 space-y-1">
                  <span class="font-semibold text-[11px] text-slate-400">Máx. Fotos</span>
                  <input
                    type="number"
                    min="0"
                    max="30"
                    bind:value={editTplMaxPhotos}
                    class={`w-full rounded-lg border px-2.5 py-1.5 text-xs font-mono ${
                      appSession.isDarkMode ? 'bg-[#0b1220] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-900'
                    }`}
                  />
                </label>
                <div class="sm:col-span-4 flex flex-wrap items-center gap-3 pt-4">
                  <label class="flex items-center gap-1.5 cursor-pointer">
                    <input type="checkbox" bind:checked={editTplAllowNa} class="accent-[#0080FF]" />
                    <span>Permitir N/A</span>
                  </label>
                  <label
                    class="flex items-center gap-1.5 cursor-pointer"
                    title="Exige comparar cantidad requerida vs real en herramientas/inventario (no altera el %)"
                  >
                    <input type="checkbox" bind:checked={editTplTrackQty} class="accent-sky-400" />
                    <span>Cantidades</span>
                  </label>
                  <label
                    class="flex items-center gap-1.5 cursor-pointer"
                    title="Permite agregar 0..N auxiliares acompañantes en auditorías de cuadrilla"
                  >
                    <input type="checkbox" bind:checked={editTplAllowAssistants} class="accent-violet-400" />
                    <span>Auxiliares</span>
                  </label>
                  <label
                    class="flex items-center gap-1.5 cursor-pointer"
                    title="Si el técnico evaluado falta en la jornada, permite cerrar la auditoría en 0% (Ausente) sin pedir fotos ni cantidades"
                  >
                    <input type="checkbox" bind:checked={editTplAllowAbsentZero} class="accent-rose-400" />
                    <span>Ausente = 0%</span>
                  </label>
                  <label class="flex items-center gap-1.5 cursor-pointer">
                    <input type="checkbox" bind:checked={editTplActive} class="accent-emerald-500" />
                    <span>Activa</span>
                  </label>
                </div>
              </div>
            </form>
          {/if}

          {#if reqPhotoItemsCount > selectedTpl.max_photos}
            <div class={`rounded-lg border px-3 py-2 flex flex-wrap items-center justify-between gap-2 text-xs ${
              appSession.isDarkMode
                ? 'bg-amber-950/25 border-amber-500/40 text-amber-200'
                : 'bg-amber-50 border-amber-300 text-amber-900'
            }`}>
              <span>
                Tienes <strong>{reqPhotoItemsCount}</strong> ítem(s) con fotografía obligatoria, pero <strong>Máx. Fotos</strong> está en <strong>{selectedTpl.max_photos}</strong>. Ajusta el límite para evitar bloqueos al concluir.
              </span>
              <button
                type="button"
                disabled={checklistsStore.savingConfig}
                onclick={() => adjustMaxPhotosToRequired(selectedTpl!, reqPhotoItemsCount)}
                class="px-3 py-1 rounded-lg bg-amber-600 hover:bg-amber-500 text-white text-[11px] font-bold cursor-pointer shrink-0 disabled:opacity-50"
              >
                Ajustar Máx. Fotos a {Math.min(30, reqPhotoItemsCount)}
              </button>
            </div>
          {/if}
        </div>

        <!-- 2. Paso único para construir Categorías e Ítems -->
        <div class="space-y-3">
          <div class="flex flex-wrap items-center justify-between gap-3">
            <div>
              <h3 class="text-xs sm:text-sm font-bold">
                Categorías e Ítems <span class="font-normal text-slate-400">(100 pts por categoría)</span>
              </h3>
              <p class={`text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                Agrega una categoría y añade sus ítems directamente dentro de su tarjeta.
              </p>
            </div>

            <form onsubmit={handleAddCategory} class="flex flex-col sm:flex-row items-stretch sm:items-center gap-2 w-full sm:w-auto">
              <input
                type="text"
                bind:value={newCatName}
                maxlength={120}
                placeholder="Nueva categoría (ej. Herramientas Fibra)"
                class={`w-full sm:w-64 rounded-lg border px-3 py-2 sm:py-1.5 text-xs outline-none ${
                  appSession.isDarkMode
                    ? 'bg-[#060a14] border-slate-700 text-white placeholder:text-slate-500 focus:border-[#0080FF]'
                    : 'bg-slate-50 border-slate-300 text-slate-900 placeholder:text-slate-400 focus:border-[#0080FF]'
                }`}
              />
              <button
                type="submit"
                disabled={checklistsStore.savingConfig || newCatName.trim().length < 2}
                class="w-full sm:w-auto px-3 py-2 sm:py-1.5 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] text-white text-xs font-bold shrink-0 cursor-pointer disabled:opacity-50"
              >
                + Añadir Categoría
              </button>
            </form>
          </div>

          {#if selectedTpl.categories.length === 0}
            <EmptyState
              isDarkMode={appSession.isDarkMode}
              message="Esta plantilla aún no tiene categorías. Escribe el nombre arriba y haz clic en '+ Añadir Categoría'."
            />
          {:else}
            <div class="space-y-3">
              {#each selectedTpl.categories as cat (cat.id)}
                {@const remPts = Math.max(0, 100 - Number(cat.total_points))}
                {@const isAddOpen = openAddCatId === cat.id}
                <section class={`rounded-xl border overflow-hidden transition ${
                  isAddOpen
                    ? 'border-[#0080FF]/70 shadow-sm'
                    : appSession.isDarkMode
                      ? 'border-slate-800'
                      : 'border-slate-200'
                }`}>
                  <!-- Encabezado de categoría con progreso y acción directa + Agregar Ítem -->
                  <div class={`px-3.5 py-2.5 border-b space-y-2 ${
                    appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
                  }`}>
                    <div class="flex flex-wrap items-center justify-between gap-2">
                      <div class="flex flex-wrap items-center gap-2 min-w-0 flex-1">
                        {#if renamingCatId === cat.id}
                          <div class="flex items-center gap-1.5 flex-wrap">
                            <input
                              type="text"
                              bind:value={renameCatDraft}
                              maxlength={120}
                              class={`rounded-lg border px-2.5 py-1 text-xs font-semibold ${
                                appSession.isDarkMode ? 'bg-[#0b1220] border-slate-600 text-white' : 'bg-white border-slate-300 text-slate-900'
                              }`}
                            />
                            <button
                              type="button"
                              onclick={() => handleSaveCategoryRename(cat.id)}
                              class="px-2.5 py-1 rounded-lg bg-emerald-600 text-white text-[11px] font-bold cursor-pointer"
                            >
                              Guardar
                            </button>
                            <button
                              type="button"
                              onclick={() => (renamingCatId = null)}
                              class="px-2 py-1 rounded-lg border border-slate-600 text-[11px] cursor-pointer"
                            >
                              Cancelar
                            </button>
                          </div>
                        {:else}
                          <span class="text-xs sm:text-sm font-bold truncate">{cat.name}</span>
                          <button
                            type="button"
                            onclick={() => {
                              renamingCatId = cat.id;
                              renameCatDraft = cat.name;
                            }}
                            title="Renombrar categoría"
                            class="text-[11px] text-slate-400 hover:text-sky-400 cursor-pointer"
                          >
                            Renombrar
                          </button>
                        {/if}

                        {#if cat.total_points === 100}
                          <span class="px-2 py-0.5 rounded-full text-[10px] font-mono font-bold bg-emerald-500/15 text-emerald-400 border border-emerald-500/30">
                            100 / 100 pts ✓
                          </span>
                        {:else if cat.total_points < 100}
                          <span class="px-2 py-0.5 rounded-full text-[10px] font-mono font-bold bg-amber-500/15 text-amber-300 border border-amber-500/30">
                            {cat.total_points} / 100 pts · Faltan {remPts} pts
                          </span>
                        {:else}
                          <span class="px-2 py-0.5 rounded-full text-[10px] font-mono font-bold bg-rose-500/15 text-rose-400 border border-rose-500/35">
                            {cat.total_points} / 100 pts · Excede por {cat.total_points - 100}
                          </span>
                        {/if}
                      </div>

                      <div class="flex items-center gap-2 shrink-0">
                        <button
                          type="button"
                          onclick={() => openCategoryItemForm(cat.id, cat.total_points)}
                          class={`px-2.5 py-1 rounded-lg text-[11px] font-bold border transition cursor-pointer ${
                            isAddOpen
                              ? appSession.isDarkMode
                                ? 'border-slate-600 bg-slate-800 text-slate-200'
                                : 'border-slate-300 bg-white text-slate-700'
                              : cat.total_points < 100
                                ? 'border-[#0080FF]/50 bg-[#0080FF] text-white hover:bg-[#0070E0]'
                                : appSession.isDarkMode
                                  ? 'border-slate-700 text-sky-300 hover:bg-slate-800'
                                  : 'border-slate-300 text-sky-700 hover:bg-slate-100'
                          }`}
                        >
                          {isAddOpen ? 'Cerrar ítem' : '+ Agregar Ítem'}
                        </button>
                        <button
                          type="button"
                          onclick={() => checklistsStore.removeCategory(cat.id, cat.name)}
                          class="text-[11px] font-semibold text-rose-400 hover:underline cursor-pointer"
                        >
                          Eliminar
                        </button>
                      </div>
                    </div>

                    <!-- Barra de progreso Base 100 -->
                    <div class={`h-1.5 rounded-full overflow-hidden ${appSession.isDarkMode ? 'bg-slate-800' : 'bg-slate-200'}`}>
                      <div
                        class={`h-full transition-all duration-300 ${
                          cat.total_points === 100
                            ? 'bg-emerald-500'
                            : cat.total_points > 100
                              ? 'bg-rose-500'
                              : 'bg-[#0080FF]'
                        }`}
                        style={`width: ${Math.min(100, Math.max(0, Number(cat.total_points)))}%;`}
                      ></div>
                    </div>
                  </div>

                  <!-- Formulario contextual de Agregar Ítem DENTRO de esta categoría -->
                  {#if isAddOpen}
                    <form
                      onsubmit={(e) => handleAddItemToCategory(e, cat.id)}
                      class={`px-3.5 py-3 border-b space-y-2.5 ${
                        appSession.isDarkMode
                          ? 'bg-[#091224] border-slate-800'
                          : 'bg-sky-50/60 border-sky-200'
                      }`}
                    >
                      <div class="flex flex-wrap items-center justify-between gap-2">
                        <span class="text-xs font-bold text-[#0080FF]">
                          Nuevo ítem en "{cat.name}"
                        </span>
                        {#if remPts > 0}
                          <div class="flex flex-wrap items-center gap-1.5">
                            {#each [10, 20, 25, 50].filter((p) => p <= remPts && p !== remPts) as preset (preset)}
                              <button
                                type="button"
                                onclick={() => (newItemPoints = preset)}
                                class={`px-2 py-0.5 rounded border text-[10px] font-mono font-semibold cursor-pointer ${
                                  newItemPoints === preset
                                    ? 'border-[#0080FF] bg-[#0080FF]/20 text-[#0080FF]'
                                    : appSession.isDarkMode
                                      ? 'border-slate-700 text-slate-300 hover:bg-slate-800'
                                      : 'border-slate-300 bg-white text-slate-700 hover:bg-slate-100'
                                }`}
                              >
                                {preset} pts
                              </button>
                            {/each}
                            <button
                              type="button"
                              onclick={() => (newItemPoints = remPts)}
                              class="px-2 py-0.5 rounded bg-emerald-500/15 border border-emerald-500/35 text-emerald-400 text-[10px] font-mono font-bold hover:bg-emerald-500/25 cursor-pointer"
                            >
                              Usar {remPts} pts restantes
                            </button>
                          </div>
                        {:else}
                          <span class="text-[11px] font-semibold text-amber-300">
                            Categoría llena (100/100): edita el puntaje de otro ítem antes de añadir uno nuevo.
                          </span>
                        {/if}
                      </div>

                      <div class="grid grid-cols-1 sm:grid-cols-12 gap-2 items-end">
                        <label class="sm:col-span-7 space-y-1">
                          <span class="block text-[10px] font-semibold uppercase tracking-wide text-slate-400">
                            Descripción del ítem o herramienta *
                          </span>
                          <input
                            type="text"
                            bind:value={newItemLabel}
                            required
                            minlength="2"
                            maxlength={220}
                            placeholder="Ej. Fusionadora de fibra / Casco dieléctrico"
                            class={`w-full rounded-lg border px-2.5 py-1.5 text-xs outline-none ${
                              appSession.isDarkMode
                                ? 'bg-[#060a14] border-slate-700 text-white focus:border-[#0080FF]'
                                : 'bg-white border-slate-300 text-slate-900 focus:border-[#0080FF]'
                            }`}
                          />
                        </label>

                        <label class={selectedTpl.track_quantities ? 'sm:col-span-2 space-y-1' : 'sm:col-span-3 space-y-1'}>
                          <span class="block text-[10px] font-semibold uppercase tracking-wide text-slate-400">
                            Puntos (1-100)
                          </span>
                          <input
                            type="number"
                            min="1"
                            max="100"
                            bind:value={newItemPoints}
                            class={`w-full rounded-lg border px-2.5 py-1.5 text-xs font-mono ${
                              appSession.isDarkMode
                                ? 'bg-[#060a14] border-slate-700 text-white'
                                : 'bg-white border-slate-300 text-slate-900'
                            }`}
                          />
                        </label>

                        {#if selectedTpl.track_quantities}
                          <label class="sm:col-span-2 space-y-1">
                            <span class="block text-[10px] font-semibold uppercase tracking-wide text-sky-400">
                              Cant. Req.
                            </span>
                            <input
                              type="number"
                              min="0"
                              max="9999"
                              bind:value={newItemExpectedQty}
                              class={`w-full rounded-lg border px-2.5 py-1.5 text-xs font-mono ${
                                appSession.isDarkMode
                                  ? 'bg-[#060a14] border-slate-700 text-white'
                                  : 'bg-white border-slate-300 text-slate-900'
                              }`}
                            />
                          </label>
                        {/if}

                        <div class={selectedTpl.track_quantities ? 'sm:col-span-1 flex justify-end' : 'sm:col-span-2 flex justify-end'}>
                          <button
                            type="submit"
                            disabled={checklistsStore.savingConfig || newItemLabel.trim().length < 2 || remPts <= 0}
                            class="w-full py-1.5 px-3 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] text-white text-xs font-bold cursor-pointer disabled:opacity-50"
                          >
                            Guardar
                          </button>
                        </div>
                      </div>

                      <div class="flex flex-wrap items-center gap-4 text-[11px]">
                        <label class="flex items-center gap-1.5 cursor-pointer">
                          <input type="checkbox" bind:checked={newItemCritical} class="accent-rose-500" />
                          <span class="text-rose-400 font-semibold">Ítem crítico (reprueba la auditoría al fallar)</span>
                        </label>
                        <label class="flex items-center gap-1.5 cursor-pointer">
                          <input type="checkbox" bind:checked={newItemRequirePhoto} class="accent-[#0080FF]" />
                          <span>Foto obligatoria</span>
                        </label>
                      </div>
                    </form>
                  {/if}

                  <!-- Lista de ítems de la categoría -->
                  {#if cat.items.length === 0}
                    <div class="px-3.5 py-3 text-xs text-slate-400 flex flex-wrap items-center justify-between gap-2">
                      <span>Aún no hay ítems en esta categoría.</span>
                      {#if !isAddOpen}
                        <button
                          type="button"
                          onclick={() => openCategoryItemForm(cat.id, cat.total_points)}
                          class="text-xs font-bold text-[#0080FF] hover:underline cursor-pointer"
                        >
                          + Agregar primer ítem
                        </button>
                      {/if}
                    </div>
                  {:else}
                    <div class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800' : 'divide-slate-200'}`}>
                      {#each cat.items as item (item.id)}
                        <div class="px-3.5 py-2.5 sm:py-2 flex flex-wrap items-center justify-between gap-2 text-xs">
                          {#if editingItemId === item.id}
                            <div class="flex-1 flex flex-wrap items-center gap-2 min-w-0">
                              <input
                                type="text"
                                bind:value={editItemLabel}
                                maxlength={220}
                                class={`w-full sm:flex-1 sm:min-w-[180px] rounded border px-2.5 py-1.5 sm:px-2 sm:py-1 text-xs ${
                                  appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-900'
                                }`}
                              />
                              <label class="flex items-center gap-1 text-[11px] text-slate-400">
                                <span>Pts:</span>
                                <input
                                  type="number"
                                  min="1"
                                  max="100"
                                  bind:value={editItemPoints}
                                  class={`w-16 rounded border px-2 py-1 text-xs font-mono ${
                                    appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-900'
                                  }`}
                                />
                              </label>
                              {#if selectedTpl.track_quantities}
                                <label class="flex items-center gap-1 text-[11px] text-sky-400">
                                  <span>Req:</span>
                                  <input
                                    type="number"
                                    min="0"
                                    max="9999"
                                    bind:value={editItemExpectedQty}
                                    class={`w-14 rounded border px-1.5 py-1 text-xs font-mono ${
                                      appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-900'
                                    }`}
                                  />
                                </label>
                              {/if}
                              <button
                                type="button"
                                onclick={() => saveEditItem(item)}
                                class="px-3 py-1.5 sm:px-2.5 sm:py-1 rounded bg-emerald-600 text-white text-[11px] font-semibold cursor-pointer"
                              >
                                Guardar
                              </button>
                              <button
                                type="button"
                                onclick={() => (editingItemId = null)}
                                class="px-2.5 py-1.5 sm:px-2 sm:py-1 rounded border border-slate-600 text-[11px] cursor-pointer"
                              >
                                Cancelar
                              </button>
                            </div>
                          {:else}
                            <div class="basis-full sm:basis-auto sm:flex-1 min-w-0 sm:min-w-[180px]">
                              <span class={`font-medium ${!item.is_active ? 'line-through opacity-50' : ''}`}>
                                {item.label}
                              </span>
                            </div>
                            <div class="flex flex-wrap items-center gap-2.5 sm:gap-3">
                              <span class="font-mono font-bold text-[#0080FF] tabular-nums">{item.points} pts</span>
                              {#if selectedTpl.track_quantities}
                                <span class="px-1.5 py-0.5 rounded bg-sky-500/15 text-sky-300 font-mono text-[10px]">
                                  Req: {item.expected_quantity}
                                </span>
                              {/if}
                              <label class="flex items-center gap-1 cursor-pointer">
                                <input
                                  type="checkbox"
                                  checked={item.is_critical}
                                  onchange={(e) =>
                                    checklistsStore.patchItem(item.id, {
                                      label: item.label,
                                      is_critical: (e.currentTarget as HTMLInputElement).checked,
                                    })}
                                  class="accent-rose-500"
                                />
                                <span>Crítico</span>
                              </label>
                              <label class="flex items-center gap-1 cursor-pointer">
                                <input
                                  type="checkbox"
                                  checked={item.require_photo}
                                  onchange={(e) =>
                                    checklistsStore.patchItem(item.id, {
                                      label: item.label,
                                      require_photo: (e.currentTarget as HTMLInputElement).checked,
                                    })}
                                  class="accent-[#0080FF]"
                                />
                                <span>Foto req.</span>
                              </label>
                              <button
                                type="button"
                                onclick={() => startEditItem(item)}
                                class="px-2 py-1 sm:p-0 text-[11px] text-sky-400 hover:underline cursor-pointer"
                              >
                                Editar
                              </button>
                              <button
                                type="button"
                                onclick={() => checklistsStore.removeItem(item.id)}
                                class="px-2 py-1 sm:p-0 text-[11px] text-rose-400 hover:underline cursor-pointer"
                              >
                                Quitar
                              </button>
                            </div>
                          {/if}
                        </div>
                      {/each}
                    </div>
                  {/if}
                </section>
              {/each}
            </div>
          {/if}
        </div>
      {/if}
    </main>
  </div>
</div>

<!-- Modal limpio y guiado para crear Nueva Plantilla -->
{#if showCreateTemplateModal}
  <div
    class="fixed inset-0 z-50 bg-slate-950/75 backdrop-blur-sm flex items-center justify-center p-3 sm:p-4"
    role="dialog"
    aria-modal="true"
    aria-labelledby="modal-new-template-title"
  >
    <div
      class={`w-full max-w-lg rounded-2xl border shadow-2xl overflow-hidden flex flex-col max-h-[92vh] ${
        appSession.isDarkMode ? 'bg-[#0b1220] border-slate-700 text-slate-100' : 'bg-white border-slate-200 text-slate-900'
      }`}
    >
      <div class={`px-5 py-3.5 border-b flex items-center justify-between gap-3 ${
        appSession.isDarkMode ? 'border-slate-800 bg-[#060a14]' : 'border-slate-200 bg-slate-50'
      }`}>
        <div>
          <h3 id="modal-new-template-title" class="text-sm sm:text-base font-bold">
            Nueva Plantilla de Checklist
          </h3>
          <p class={`text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
            Define las reglas iniciales y luego agrega sus categorías e ítems (Base 100 c/u).
          </p>
        </div>
        <button
          type="button"
          onclick={() => (showCreateTemplateModal = false)}
          aria-label="Cerrar modal"
          class={`px-2 py-1 rounded-lg text-xs font-bold cursor-pointer ${
            appSession.isDarkMode ? 'text-slate-400 hover:bg-slate-800 hover:text-white' : 'text-slate-500 hover:bg-slate-200'
          }`}
        >
          ✕
        </button>
      </div>

      <form onsubmit={handleCreateTemplate} class="p-5 space-y-4 overflow-y-auto text-xs">
        <label class="block space-y-1">
          <span class="font-semibold text-[11px] text-slate-400">Nombre de la Plantilla *</span>
          <input
            type="text"
            bind:value={newTplName}
            required
            minlength={2}
            maxlength={120}
            placeholder="Ej. Auditoría Caja NAP / Inventario de Herramientas"
            class={`w-full rounded-lg border px-3 py-2 text-xs outline-none ${
              appSession.isDarkMode
                ? 'bg-[#060a14] border-slate-700 text-white placeholder:text-slate-500 focus:border-[#0080FF]'
                : 'bg-slate-50 border-slate-300 text-slate-900 placeholder:text-slate-400 focus:border-[#0080FF]'
            }`}
          />
        </label>

        <div class="space-y-1.5">
          <div class="flex items-center justify-between gap-2">
            <label for="new-tpl-audit-type" class="font-semibold text-[11px] text-slate-400">
              Tipo de Auditoría
            </label>
            <button
              type="button"
              onclick={() => (showQuickAuditTypeInModal = !showQuickAuditTypeInModal)}
              class="text-[11px] font-semibold text-sky-400 hover:underline cursor-pointer"
            >
              {showQuickAuditTypeInModal ? 'Cancelar nuevo tipo' : '+ Crear tipo rápido'}
            </button>
          </div>
          <OrdexaSelect
            id="new-tpl-audit-type"
            options={modalAuditTypeOptions}
            bind:value={newTplAuditTypeId}
            isDarkMode={appSession.isDarkMode}
          />

          {#if showQuickAuditTypeInModal}
            <div class={`p-2.5 rounded-lg border flex flex-wrap items-center gap-2 ${
              appSession.isDarkMode ? 'bg-[#060a14] border-slate-700' : 'bg-slate-50 border-slate-200'
            }`}>
              <input
                type="color"
                aria-label="Color rápido"
                bind:value={quickAuditTypeColor}
                class="w-7 h-7 rounded border-0 bg-transparent p-0 cursor-pointer"
              />
              <input
                type="text"
                bind:value={quickAuditTypeName}
                maxlength={100}
                placeholder="Nombre del nuevo tipo..."
                class={`flex-1 min-w-[160px] rounded-lg border px-2.5 py-1.5 text-xs ${
                  appSession.isDarkMode ? 'bg-[#0b1220] border-slate-700 text-white' : 'bg-white border-slate-300 text-slate-900'
                }`}
              />
              <button
                type="button"
                onclick={handleQuickAuditTypeCreate}
                disabled={checklistsStore.savingConfig || quickAuditTypeName.trim().length < 2}
                class="px-3 py-1.5 rounded-lg bg-[#0080FF] text-white text-[11px] font-bold cursor-pointer disabled:opacity-50"
              >
                Añadir
              </button>
            </div>
          {/if}
        </div>

        <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <label class="space-y-1">
            <span class="font-semibold text-[11px] text-slate-400">Meta Aprobatoria (%)</span>
            <input
              type="number"
              min="1"
              max="100"
              bind:value={newTplPassScore}
              class={`w-full rounded-lg border px-3 py-2 text-xs font-mono ${
                appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300 text-slate-900'
              }`}
            />
          </label>
          <label class="space-y-1">
            <span class="font-semibold text-[11px] text-slate-400">Máx. Fotos por Auditoría</span>
            <input
              type="number"
              min="0"
              max="30"
              bind:value={newTplMaxPhotos}
              class={`w-full rounded-lg border px-3 py-2 text-xs font-mono ${
                appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300 text-slate-900'
              }`}
            />
          </label>
        </div>

        <label class="block space-y-1">
          <span class="font-semibold text-[11px] text-slate-400">1.ª Categoría de Evaluación (Base 100 pts)</span>
          <input
            type="text"
            bind:value={newTplStarterCat}
            maxlength={120}
            placeholder="Ej. Medición y Diagnóstico (si se omite: Categoría Principal)"
            class={`w-full rounded-lg border px-3 py-2 text-xs outline-none ${
              appSession.isDarkMode
                ? 'bg-[#060a14] border-slate-700 text-white placeholder:text-slate-500 focus:border-[#0080FF]'
                : 'bg-slate-50 border-slate-300 text-slate-900 placeholder:text-slate-400 focus:border-[#0080FF]'
            }`}
          />
          <span class={`block text-[10px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
            Luego podrás agregar más categorías de 100 pts y asignar sus ítems dentro de cada tarjeta.
          </span>
        </label>

        <label class="block space-y-1">
          <span class="font-semibold text-[11px] text-slate-400">Descripción breve (Opcional)</span>
          <input
            type="text"
            bind:value={newTplDesc}
            maxlength={500}
            placeholder="Objetivo o instrucción visible en campo..."
            class={`w-full rounded-lg border px-3 py-2 text-xs ${
              appSession.isDarkMode
                ? 'bg-[#060a14] border-slate-700 text-white placeholder:text-slate-500'
                : 'bg-slate-50 border-slate-300 text-slate-900 placeholder:text-slate-400'
            }`}
          />
        </label>

        <div class="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
          <label class={`p-2.5 rounded-xl border flex items-start gap-2 cursor-pointer ${
            appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
          }`}>
            <input type="checkbox" bind:checked={newTplAllowNa} class="accent-[#0080FF] mt-0.5" />
            <div>
              <div class="font-semibold text-xs">Permitir "N/A"</div>
              <div class="text-[10px] text-slate-400">No penaliza ítems que no apliquen.</div>
            </div>
          </label>
          <label class={`p-2.5 rounded-xl border flex items-start gap-2 cursor-pointer ${
            appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
          }`}>
            <input type="checkbox" bind:checked={newTplTrackQty} class="accent-sky-400 mt-0.5" />
            <div>
              <div class="font-semibold text-xs">Control de Cantidades</div>
              <div class="text-[10px] text-slate-400">Compara Req. vs Real (sin alterar el %).</div>
            </div>
          </label>
          <label class={`p-2.5 rounded-xl border flex items-start gap-2 cursor-pointer ${
            appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
          }`}>
            <input type="checkbox" bind:checked={newTplAllowAssistants} class="accent-violet-400 mt-0.5" />
            <div>
              <div class="font-semibold text-xs">Auxiliares de Cuadrilla</div>
              <div class="text-[10px] text-slate-400">Habilita elegir 0..N acompañantes en campo.</div>
            </div>
          </label>
          <label class={`p-2.5 rounded-xl border flex items-start gap-2 cursor-pointer ${
            appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
          }`}>
            <input type="checkbox" bind:checked={newTplAllowAbsentZero} class="accent-rose-400 mt-0.5" />
            <div>
              <div class="font-semibold text-xs">Ausente = 0%</div>
              <div class="text-[10px] text-slate-400">Cierra en 0% sin fotos si el técnico falta (ej. Presentación).</div>
            </div>
          </label>
        </div>

        <div class={`pt-3 border-t flex flex-col-reverse sm:flex-row sm:items-center sm:justify-end gap-2 ${
          appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'
        }`}>
          <button
            type="button"
            onclick={() => (showCreateTemplateModal = false)}
            class={`w-full sm:w-auto px-3.5 py-2.5 sm:py-2 rounded-lg border text-xs font-semibold cursor-pointer ${
              appSession.isDarkMode ? 'border-slate-700 text-slate-300 hover:bg-slate-800' : 'border-slate-300 text-slate-700 hover:bg-slate-100'
            }`}
          >
            Cancelar
          </button>
          <button
            type="submit"
            disabled={checklistsStore.savingConfig || newTplName.trim().length < 2}
            class="w-full sm:w-auto px-4 py-2.5 sm:py-2 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] text-white text-xs font-bold shadow-sm cursor-pointer disabled:opacity-50"
          >
            Crear Plantilla y Configurar Ítems →
          </button>
        </div>
      </form>
    </div>
  </div>
{/if}
