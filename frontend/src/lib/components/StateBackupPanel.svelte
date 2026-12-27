<script lang="ts">
  import { onMount } from 'svelte';
  import ModalShell from './ModalShell.svelte';
  import {
    ApiHttpError,
    exportStateBackupFile,
    inspectStateBackupFile,
    isIgnorableSessionOrAbortError,
    restoreStateBackupFile,
  } from '../api';
  import { clearChecklistDraftFromStorage, isConcurrencyConflictStatus } from '../checklistScoring';
  import { broadcastCrossTabDomainEvent, emitDomainEvent } from '../state/domainEvents';
  import type {
    BackupInspectResponse,
    BackupRestoreResponse,
  } from '../types';
  import { alertsStore } from '../state/alertsStore.svelte';
  import { appSession } from '../state/appSession.svelte';
  import { catalogsStore } from '../state/catalogsStore.svelte';
  import { checklistsStore } from '../state/checklistsStore.svelte';
  import { dashboardStore } from '../state/dashboardStore.svelte';
  import { importStore } from '../state/importStore.svelte';
  import { ordersStore } from '../state/ordersStore.svelte';

  // Opciones de exportación
  let includeUsers = $state<boolean>(false);
  let includeOrders = $state<boolean>(false);
  let includeChecklists = $state<boolean>(false);
  let exportPassword = $state<string>('');
  let showExportPassword = $state<boolean>(false);
  let isExporting = $state<boolean>(false);
  let exportError = $state<string | null>(null);
  let lastExportFilename = $state<string | null>(null);

  // Estado de inspección / restauración
  let selectedFile = $state<File | null>(null);
  let isInspecting = $state<boolean>(false);
  let inspectError = $state<string | null>(null);
  let inspectData = $state<BackupInspectResponse | null>(null);

  let restoreConfig = $state<boolean>(true);
  let restoreUsers = $state<boolean>(false);
  let restoreOrders = $state<boolean>(false);
  let restoreChecklists = $state<boolean>(false);
  let replaceExistingOrders = $state<boolean>(false);
  let replaceExistingChecklists = $state<boolean>(false);

  let isRestoreModalOpen = $state<boolean>(false);
  let restorePassword = $state<string>('');
  let showRestorePassword = $state<boolean>(false);
  let isRestoring = $state<boolean>(false);
  let restoreModalError = $state<string | null>(null);
  let lastRestoreResult = $state<BackupRestoreResponse | null>(null);
  let fileInputEl = $state<HTMLInputElement | null>(null);

  let exportAbortCtrl: AbortController | null = null;
  let inspectAbortCtrl: AbortController | null = null;
  let restoreAbortCtrl: AbortController | null = null;
  let inspectSeq = 0;
  let lastSeenGen = appSession.sessionGeneration;
  const activeDownloadUrls = new Map<string, number>();

  function abortBackupRequests(reason: string): void {
    if (exportAbortCtrl) {
      exportAbortCtrl.abort(reason);
      exportAbortCtrl = null;
    }
    if (inspectAbortCtrl) {
      inspectAbortCtrl.abort(reason);
      inspectAbortCtrl = null;
    }
    if (restoreAbortCtrl) {
      restoreAbortCtrl.abort(reason);
      restoreAbortCtrl = null;
    }
  }

  function revokeActiveDownloadUrls(): void {
    for (const [url, timerId] of activeDownloadUrls.entries()) {
      window.clearTimeout(timerId);
      try {
        URL.revokeObjectURL(url);
      } catch {
        // ignorar
      }
    }
    activeDownloadUrls.clear();
  }

  function resetBackupPanelState(): void {
    inspectSeq += 1;
    abortBackupRequests('session-reset');
    revokeActiveDownloadUrls();
    isExporting = false;
    exportPassword = '';
    showExportPassword = false;
    exportError = null;
    lastExportFilename = null;
    selectedFile = null;
    isInspecting = false;
    inspectError = null;
    inspectData = null;
    restoreConfig = true;
    restoreUsers = false;
    restoreOrders = false;
    restoreChecklists = false;
    replaceExistingOrders = false;
    replaceExistingChecklists = false;
    isRestoreModalOpen = false;
    restorePassword = '';
    showRestorePassword = false;
    isRestoring = false;
    restoreModalError = null;
    lastRestoreResult = null;
    if (fileInputEl) {
      fileInputEl.value = '';
    }
  }

  $effect(() => {
    const gen = appSession.sessionGeneration;
    if (gen !== lastSeenGen) {
      lastSeenGen = gen;
      resetBackupPanelState();
    }
  });

  onMount(() => {
    return () => {
      abortBackupRequests('unmount');
      revokeActiveDownloadUrls();
    };
  });

  let cardBg = $derived(
    appSession.isDarkMode
      ? 'bg-[#0d1424] border-slate-800/80'
      : 'bg-white border-slate-200'
  );
  let subCardBg = $derived(
    appSession.isDarkMode
      ? 'bg-slate-900/55 border-slate-800'
      : 'bg-slate-50 border-slate-200/90'
  );
  let inputClass = $derived(
    appSession.isDarkMode
      ? 'bg-[#060a14] border-slate-700 text-white placeholder-slate-500 focus:border-[#0080FF]'
      : 'bg-white border-slate-300 text-slate-900 placeholder-slate-400 focus:border-[#0080FF]'
  );

  let canOpenRestoreModal = $derived(
    Boolean(
      selectedFile &&
        inspectData?.compatible &&
        (restoreConfig || restoreUsers || restoreOrders || restoreChecklists) &&
        !isInspecting &&
        !isRestoring
    )
  );

  let hasTargetOrderData = $derived(
    Boolean(
      inspectData &&
        (inspectData.target_current_counts.work_orders > 0 ||
          (inspectData.target_current_counts.existing_aux_orders_count ?? 0) > 0)
    )
  );

  let hasTargetChecklistData = $derived(
    Boolean(
      inspectData &&
        ((inspectData.target_current_counts.checklist_inspections ?? 0) > 0 ||
          (inspectData.target_current_counts.existing_aux_checklists_count ?? 0) > 0)
    )
  );

  let needsOrderReplaceNotice = $derived(
    Boolean(hasTargetOrderData && restoreOrders && !replaceExistingOrders)
  );

  let needsChecklistReplaceNotice = $derived(
    Boolean(hasTargetChecklistData && restoreChecklists && !replaceExistingChecklists)
  );

  async function handleExportBackup(e: SubmitEvent): Promise<void> {
    e.preventDefault();
    if (!appSession.canManageGovernance || isExporting) return;
    if (!exportPassword.trim()) {
      exportError = 'Ingresa tu contraseña de Gerente para autorizar la descarga.';
      return;
    }

    if (exportAbortCtrl) {
      exportAbortCtrl.abort('superseded');
    }
    const ctrl = new AbortController();
    exportAbortCtrl = ctrl;
    const startGen = appSession.sessionGeneration;

    isExporting = true;
    exportError = null;
    try {
      const { blob, filename } = await exportStateBackupFile(
        {
          includeUsers,
          includeOrders,
          includeChecklists,
          confirmPassword: exportPassword,
        },
        { signal: ctrl.signal }
      );
      if (ctrl.signal.aborted || startGen !== appSession.sessionGeneration) return;

      const url = URL.createObjectURL(blob);
      const timerId = window.setTimeout(() => {
        activeDownloadUrls.delete(url);
        try {
          URL.revokeObjectURL(url);
        } catch {
          // ignorar
        }
      }, 4000);
      activeDownloadUrls.set(url, timerId);

      const a = document.createElement('a');
      a.href = url;
      a.download = filename;
      document.body.appendChild(a);
      a.click();
      a.remove();

      lastExportFilename = filename;
      exportPassword = '';
      showExportPassword = false;
      appSession.showNotification(
        `Respaldo ${filename} generado y descargado correctamente.`,
        'success',
        'Respaldo Portátil Generado'
      );
    } catch (err: any) {
      if (
        isIgnorableSessionOrAbortError(err) ||
        ctrl.signal.aborted ||
        startGen !== appSession.sessionGeneration
      ) {
        return;
      }
      exportError = err?.message || 'No se pudo generar el respaldo portátil.';
    } finally {
      if (exportAbortCtrl === ctrl) {
        exportAbortCtrl = null;
        isExporting = false;
      }
    }
  }

  async function inspectSelectedFile(file: File): Promise<void> {
    if (inspectAbortCtrl) {
      inspectAbortCtrl.abort('superseded');
    }
    const ctrl = new AbortController();
    inspectAbortCtrl = ctrl;
    const seq = ++inspectSeq;
    const startGen = appSession.sessionGeneration;

    selectedFile = file;
    inspectData = null;
    inspectError = null;
    lastRestoreResult = null;
    isInspecting = true;

    try {
      const info = await inspectStateBackupFile(file, { signal: ctrl.signal });
      if (
        ctrl.signal.aborted ||
        seq !== inspectSeq ||
        startGen !== appSession.sessionGeneration
      ) {
        return;
      }
      inspectData = info;
      restoreConfig = true;
      restoreUsers = info.manifest.includes_users_roles;
      restoreOrders = info.manifest.includes_work_orders;
      restoreChecklists = Boolean(info.manifest.includes_checklists);
      replaceExistingOrders =
        (info.target_current_counts.work_orders > 0 ||
          (info.target_current_counts.existing_aux_orders_count ?? 0) > 0) &&
        info.manifest.includes_work_orders;
      replaceExistingChecklists =
        ((info.target_current_counts.checklist_inspections ?? 0) > 0 ||
          (info.target_current_counts.existing_aux_checklists_count ?? 0) > 0) &&
        Boolean(info.manifest.includes_checklists);
    } catch (err: any) {
      if (
        isIgnorableSessionOrAbortError(err) ||
        ctrl.signal.aborted ||
        seq !== inspectSeq ||
        startGen !== appSession.sessionGeneration
      ) {
        return;
      }
      inspectError = err?.message || 'No se pudo leer ni validar el archivo de respaldo.';
    } finally {
      if (inspectAbortCtrl === ctrl) {
        inspectAbortCtrl = null;
        isInspecting = false;
      }
    }
  }

  function handleFileInputChange(e: Event): void {
    const target = e.currentTarget as HTMLInputElement;
    const file = target.files?.[0];
    if (file) {
      void inspectSelectedFile(file);
    }
  }

  function handleFileDrop(e: DragEvent): void {
    e.preventDefault();
    const file = e.dataTransfer?.files?.[0];
    if (file) {
      void inspectSelectedFile(file);
    }
  }

  function clearSelectedFile(): void {
    selectedFile = null;
    inspectData = null;
    inspectError = null;
    restoreModalError = null;
    if (fileInputEl) {
      fileInputEl.value = '';
    }
  }

  function openRestoreModal(): void {
    if (!canOpenRestoreModal) return;
    restorePassword = '';
    showRestorePassword = false;
    restoreModalError = null;
    isRestoreModalOpen = true;
  }

  function closeRestoreModal(): void {
    if (isRestoring) return;
    isRestoreModalOpen = false;
    restorePassword = '';
    showRestorePassword = false;
    restoreModalError = null;
  }

  async function reloadStoresAfterRestore(
    startGen: number,
    flags: {
      restoreConfig: boolean;
      restoreUsers: boolean;
      restoreOrders: boolean;
      restoreChecklists: boolean;
    }
  ): Promise<void> {
    if (startGen !== appSession.sessionGeneration) return;
    clearChecklistDraftFromStorage(typeof sessionStorage !== 'undefined' ? sessionStorage : null);
    appSession.clearConflictReview();
    ordersStore.reset();
    importStore.reset();
    dashboardStore.reset();
    checklistsStore.reset(true);
    alertsStore.reset(false);

    await appSession.refreshCurrentProfile();
    if (startGen !== appSession.sessionGeneration || !appSession.currentUser) return;

    await Promise.allSettled([
      appSession.loadActiveBranding(),
      catalogsStore.loadBases(),
      catalogsStore.loadSystems(),
      catalogsStore.loadSectors(),
      catalogsStore.loadCompanies(),
      catalogsStore.loadTechnicians(),
      catalogsStore.loadStatuses(),
      catalogsStore.loadJantrarStatuses(),
      catalogsStore.loadStatusMappings(),
      catalogsStore.loadJirehBaseMappings(),
      catalogsStore.loadJirehMappings(),
      catalogsStore.loadJirehColonias(),
      catalogsStore.loadOrderTypes(),
      catalogsStore.loadSubcategories(),
      catalogsStore.loadSlaSettings(),
      catalogsStore.loadPriorities(),
      catalogsStore.loadDashboardSettingsData(),
      catalogsStore.loadWarrantyRulesConfig(),
      catalogsStore.loadBrandLogos(),
      ordersStore.loadOrders(),
      alertsStore.loadMctAlerts(),
      appSession.canViewChecklists ? checklistsStore.loadAuditTypes() : Promise.resolve(),
      appSession.canViewChecklists ? checklistsStore.loadTemplates() : Promise.resolve(),
      appSession.canViewChecklists ? checklistsStore.loadInspections(true) : Promise.resolve(),
      appSession.canViewDashboard
        ? dashboardStore.loadAllDashboardData()
        : Promise.resolve(),
    ]);

    if (startGen !== appSession.sessionGeneration) return;
    emitDomainEvent('accessControl:reload');
    emitDomainEvent('fieldVisibility:reload');
    emitDomainEvent('checklists:reload');
    emitDomainEvent('orders:reload');
    emitDomainEvent('dashboard:reload');
    emitDomainEvent('mctAlerts:reload');
    emitDomainEvent('backup:restored', flags);
    broadcastCrossTabDomainEvent('backup:restored', flags, appSession.currentUser?.id);
  }

  async function handleConfirmRestore(e: SubmitEvent): Promise<void> {
    e.preventDefault();
    if (!selectedFile || !inspectData || isRestoring) return;
    if (!restorePassword.trim()) {
      restoreModalError = 'Debes ingresar tu contraseña actual para confirmar.';
      return;
    }

    if (restoreAbortCtrl) {
      restoreAbortCtrl.abort('superseded');
    }
    const ctrl = new AbortController();
    restoreAbortCtrl = ctrl;
    const startGen = appSession.sessionGeneration;
    const restoredFlags = {
      restoreConfig,
      restoreUsers,
      restoreOrders,
      restoreChecklists,
    };

    isRestoring = true;
    restoreModalError = null;
    try {
      const res = await restoreStateBackupFile(
        {
          file: selectedFile,
          restoreConfig,
          restoreUsers,
          restoreOrders,
          restoreChecklists,
          replaceExistingOrders,
          replaceExistingChecklists,
          confirmPassword: restorePassword,
        },
        { signal: ctrl.signal }
      );
      if (ctrl.signal.aborted || startGen !== appSession.sessionGeneration) return;

      lastRestoreResult = res;
      isRestoreModalOpen = false;
      restorePassword = '';
      showRestorePassword = false;

      clearSelectedFile();
      await reloadStoresAfterRestore(startGen, restoredFlags);
      if (startGen !== appSession.sessionGeneration) return;

      appSession.showNotification(
        res.message,
        'success',
        'Respaldo Restaurado Correctamente'
      );
    } catch (err: any) {
      if (
        isIgnorableSessionOrAbortError(err) ||
        ctrl.signal.aborted ||
        startGen !== appSession.sessionGeneration
      ) {
        return;
      }
      if (err instanceof ApiHttpError && isConcurrencyConflictStatus(err.status) && selectedFile) {
        void inspectSelectedFile(selectedFile);
      }
      restoreModalError =
        err?.message || 'No se pudo completar la restauración del respaldo.';
    } finally {
      if (restoreAbortCtrl === ctrl) {
        restoreAbortCtrl = null;
        isRestoring = false;
      }
    }
  }
</script>

<div class="space-y-6">
  <div class={`border rounded-xl p-5 shadow-sm transition-colors duration-200 ${cardBg}`}>
    <div class="flex flex-wrap items-start justify-between gap-4 mb-5 pb-4 border-b border-slate-700/50">
      <div class="space-y-1 max-w-3xl">
        <div class="flex items-center gap-2.5 flex-wrap">
          <h2 class={`text-base font-bold flex items-center gap-2 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
            <svg class="w-5 h-5 text-[#0080FF] flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 16v1a3 3 0 003 3h10a3 3 0 003-3v-1m-4-8l-4-4m0 0L8 8m4-4v12" />
            </svg>
            <span>Respaldo Portátil y Migración de Estado ORDEXA</span>
          </h2>
          <span class="px-2 py-0.5 rounded-full text-[10px] font-bold uppercase tracking-wider bg-[#0080FF]/15 text-[#0080FF] border border-[#0080FF]/35">
            Portabilidad entre Servidores
          </span>
        </div>
        <p class={`text-xs leading-relaxed ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
          Exporta todo el estado de ORDEXA (bases, contratistas, técnicos, sectores y polígonos, homologaciones, sistemas, reglas SLA/garantías, logos y opcionalmente usuarios y órdenes de trabajo) en un archivo <code class="font-mono">.ordexa.zip</code> verificado por SHA-256 para restaurarlo en otro servidor u ordenador.
        </p>
      </div>
    </div>

    <div class="grid grid-cols-1 lg:grid-cols-2 gap-5">
      <!-- COLUMNA 1: EXPORTAR / GENERAR RESPALDO -->
      <form
        onsubmit={handleExportBackup}
        class={`p-4 rounded-xl border space-y-4 flex flex-col justify-between ${subCardBg}`}
      >
        <div class="space-y-3">
          <div class="flex items-center justify-between gap-2">
            <h3 class={`text-xs font-bold uppercase tracking-wider flex items-center gap-2 ${appSession.isDarkMode ? 'text-sky-300' : 'text-sky-800'}`}>
              <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 16v1a3 3 0 003 3h10a3 3 0 003-3v-1m-4-4l-4 4m0 0l-4-4m4 4V4" />
              </svg>
              <span>1. Generar y Descargar Respaldo</span>
            </h3>
          </div>

          <div class="space-y-2 text-xs">
            <label class={`flex items-start gap-2.5 p-2.5 rounded-lg border ${appSession.isDarkMode ? 'bg-slate-950/50 border-slate-800 text-slate-200' : 'bg-white border-slate-200 text-slate-800'}`}>
              <input type="checkbox" checked disabled class="mt-0.5 accent-[#0080FF]" />
              <div>
                <div class="font-semibold">Configuración, Catálogos, Mapeos, Plantillas y Marca</div>
                <div class={`text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                  Bases, sucursales, contratistas, cuotas, técnicos, sectores GeoJSON, colonias, caché geocodificación, sistemas, mapeos, tipos de orden, SLA, prioridades, garantías, plantillas de checklist y logos ORDEXA.
                </div>
              </div>
            </label>

            <label class={`flex items-start gap-2.5 p-2.5 rounded-lg border cursor-pointer ${appSession.isDarkMode ? 'bg-slate-950/50 border-slate-800 text-slate-200 hover:border-slate-700' : 'bg-white border-slate-200 text-slate-800 hover:border-slate-300'}`}>
              <input
                type="checkbox"
                data-testid="backup-export-include-orders"
                bind:checked={includeOrders}
                class="mt-0.5 accent-[#0080FF] cursor-pointer"
              />
              <div>
                <div class="font-semibold">Incluir Órdenes de Trabajo e Historial Operativo</div>
                <div class={`text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                  Todas las OTs actuales, lotes importados, bitácoras, solicitudes Fuera de Área y rutas/turnos diarios.
                </div>
              </div>
            </label>

            <label class={`flex items-start gap-2.5 p-2.5 rounded-lg border cursor-pointer ${appSession.isDarkMode ? 'bg-slate-950/50 border-slate-800 text-slate-200 hover:border-slate-700' : 'bg-white border-slate-200 text-slate-800 hover:border-slate-300'}`}>
              <input
                type="checkbox"
                data-testid="backup-export-include-checklists"
                bind:checked={includeChecklists}
                class="mt-0.5 accent-[#0080FF] cursor-pointer"
              />
              <div>
                <div class="font-semibold">Incluir Inspecciones, Fotos y Bitácoras de Checklists</div>
                <div class={`text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                  Auditorías de campo, respuestas por ítem, auxiliares de cuadrilla, fotografías WebP/JPEG y bitácoras inmutables.
                </div>
              </div>
            </label>

            <label class={`flex items-start gap-2.5 p-2.5 rounded-lg border cursor-pointer ${appSession.isDarkMode ? 'bg-slate-950/50 border-slate-800 text-slate-200 hover:border-slate-700' : 'bg-white border-slate-200 text-slate-800 hover:border-slate-300'}`}>
              <input
                type="checkbox"
                data-testid="backup-export-include-users"
                bind:checked={includeUsers}
                class="mt-0.5 accent-[#0080FF] cursor-pointer"
              />
              <div>
                <div class="font-semibold">Incluir Roles, Usuarios y Alcances</div>
                <div class={`text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                  Permite clonar cuentas y niveles de acceso en otro servidor (nunca exporta tokens ni sesiones activas).
                </div>
              </div>
            </label>
          </div>
        </div>

        <div class="space-y-3 pt-2 border-t border-slate-700/30">
          <div class="space-y-1">
            <label
              for="backup-export-password"
              class={`block text-[11px] font-semibold ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}
            >
              Contraseña de Gerencia para autorizar descarga:
            </label>
            <div class="relative">
              <input
                id="backup-export-password"
                data-testid="backup-export-password"
                type={showExportPassword ? 'text' : 'password'}
                bind:value={exportPassword}
                autocomplete="current-password"
                disabled={isExporting}
                placeholder="Contraseña actual"
                class={`w-full pr-16 pl-3 py-2 rounded-lg border text-xs outline-none transition ${inputClass}`}
              />
              <button
                type="button"
                onclick={() => { showExportPassword = !showExportPassword; }}
                class={`absolute right-2 top-1/2 -translate-y-1/2 text-[11px] font-semibold px-2 py-0.5 rounded cursor-pointer ${appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'}`}
              >
                {showExportPassword ? 'Ocultar' : 'Ver'}
              </button>
            </div>
          </div>

          {#if exportError}
            <div class={`p-2.5 rounded-lg border text-xs ${appSession.isDarkMode ? 'bg-rose-950/60 border-rose-500/40 text-rose-200' : 'bg-rose-50 border-rose-300 text-rose-800'}`}>
              {exportError}
            </div>
          {/if}

          {#if lastExportFilename}
            <div class={`p-2.5 rounded-lg border text-[11px] ${appSession.isDarkMode ? 'bg-emerald-950/40 border-emerald-500/35 text-emerald-200' : 'bg-emerald-50 border-emerald-200 text-emerald-900'}`}>
              Último archivo descargado: <span class="font-mono font-semibold">{lastExportFilename}</span>
            </div>
          {/if}

          <button
            type="submit"
            data-testid="backup-export-submit-btn"
            disabled={isExporting}
            class="w-full px-4 py-2.5 rounded-lg bg-[#0080FF] hover:bg-blue-500 disabled:opacity-50 text-white text-xs font-bold shadow-md transition cursor-pointer flex items-center justify-center gap-2"
          >
            {#if isExporting}
              <div class="w-3.5 h-3.5 border-2 border-white/30 border-t-white rounded-full animate-spin"></div>
              <span>Empaquetando respaldo...</span>
            {:else}
              <span>Generar y Descargar Respaldo (.zip)</span>
            {/if}
          </button>
        </div>
      </form>

      <!-- COLUMNA 2: CARGAR Y RESTAURAR RESPALDO -->
      <div class={`p-4 rounded-xl border space-y-4 flex flex-col justify-between ${subCardBg}`}>
        <div class="space-y-3">
          <div class="flex items-center justify-between gap-2">
            <h3 class={`text-xs font-bold uppercase tracking-wider flex items-center gap-2 ${appSession.isDarkMode ? 'text-emerald-300' : 'text-emerald-800'}`}>
              <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15" />
              </svg>
              <span>2. Cargar y Restaurar en Este Servidor</span>
            </h3>
            {#if selectedFile}
              <button
                type="button"
                onclick={clearSelectedFile}
                class={`text-[11px] font-semibold underline cursor-pointer ${appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'}`}
              >
                Limpiar
              </button>
            {/if}
          </div>

          <input
            bind:this={fileInputEl}
            id="backup-restore-file"
            data-testid="backup-restore-file-input"
            type="file"
            accept=".zip,.ordexa.zip"
            onchange={handleFileInputChange}
            class="hidden"
          />

          <div
            role="button"
            tabindex="0"
            ondragover={(e) => e.preventDefault()}
            ondrop={handleFileDrop}
            onclick={() => fileInputEl?.click()}
            onkeydown={(e) => {
              if (e.key === 'Enter' || e.key === ' ') {
                e.preventDefault();
                fileInputEl?.click();
              }
            }}
            class={`p-4 rounded-xl border-2 border-dashed text-center cursor-pointer transition ${
              appSession.isDarkMode
                ? 'border-slate-700 hover:border-[#0080FF] bg-slate-950/40 text-slate-300'
                : 'border-slate-300 hover:border-[#0080FF] bg-white text-slate-700'
            }`}
          >
            {#if isInspecting}
              <div class="text-xs font-semibold">Validando integridad SHA-256 y estructura del respaldo...</div>
            {:else if selectedFile}
              <div class="text-xs font-bold break-all">{selectedFile.name}</div>
              <div class="text-[11px] opacity-75 mt-1">
                {(selectedFile.size / 1024).toFixed(1)} KB · Haz clic para cambiar archivo
              </div>
            {:else}
              <div class="text-xs font-semibold">
                Arrastra tu archivo <code class="font-mono">.ordexa.zip</code> aquí o haz clic para seleccionarlo
              </div>
              <div class="text-[11px] opacity-70 mt-1">
                Se validará el manifiesto, esquema y checksum antes de modificar la base de datos.
              </div>
            {/if}
          </div>

          {#if inspectError}
            <div class={`p-2.5 rounded-lg border text-xs ${appSession.isDarkMode ? 'bg-rose-950/60 border-rose-500/40 text-rose-200' : 'bg-rose-50 border-rose-300 text-rose-800'}`}>
              {inspectError}
            </div>
          {/if}

          {#if inspectData}
            <div class={`p-3 rounded-xl border text-[11px] space-y-2.5 ${
              inspectData.compatible
                ? (appSession.isDarkMode ? 'bg-slate-950/70 border-slate-700 text-slate-200' : 'bg-white border-slate-200 text-slate-800')
                : (appSession.isDarkMode ? 'bg-rose-950/40 border-rose-500/40 text-rose-200' : 'bg-rose-50 border-rose-300 text-rose-900')
            }`}>
              <div class="flex flex-wrap items-center justify-between gap-2">
                <span class="font-bold">
                  {inspectData.compatible ? 'Respaldo Verificado (SHA-256 OK)' : 'Respaldo Incompatible'}
                </span>
                <span class="font-mono text-[10px] opacity-80">
                  Esquema v{inspectData.manifest.schema_migrations_max} · Origen: {inspectData.manifest.exported_by_username}
                </span>
              </div>
              <p class="opacity-85">{inspectData.compatibility_note}</p>

              <div class="grid grid-cols-3 sm:grid-cols-5 gap-1.5 font-mono text-[10px]">
                <div class="p-1.5 rounded bg-black/15">Bases: <strong>{inspectData.manifest.counts.bases}</strong></div>
                <div class="p-1.5 rounded bg-black/15">Sistemas: <strong>{inspectData.manifest.counts.external_systems}</strong></div>
                <div class="p-1.5 rounded bg-black/15">Técnicos: <strong>{inspectData.manifest.counts.technicians}</strong></div>
                <div class="p-1.5 rounded bg-black/15">Sectores: <strong>{inspectData.manifest.counts.sectors}</strong></div>
                <div class="p-1.5 rounded bg-black/15">Colonias: <strong>{inspectData.manifest.counts.jireh_colonia_sectors}</strong></div>
                <div class="p-1.5 rounded bg-black/15">Logos: <strong>{inspectData.manifest.counts.brand_logos}</strong></div>
                <div class="p-1.5 rounded bg-black/15">Usuarios: <strong>{inspectData.manifest.counts.users}</strong></div>
                <div class="p-1.5 rounded bg-black/15">Órdenes: <strong>{inspectData.manifest.counts.work_orders}</strong></div>
                <div class="p-1.5 rounded bg-black/15">Plantillas: <strong>{inspectData.manifest.counts.checklist_templates ?? 0}</strong></div>
                <div class="p-1.5 rounded bg-black/15">Checklists: <strong>{inspectData.manifest.counts.checklist_inspections ?? 0}</strong></div>
              </div>

              {#if inspectData.compatible}
                <div class="space-y-1.5 pt-2 border-t border-slate-700/30">
                  <label class="flex items-center gap-2 cursor-pointer">
                    <input type="checkbox" bind:checked={restoreConfig} class="accent-[#0080FF]" />
                    <span>Restaurar Configuración, Catálogos, Mapeos, Plantillas y Logos</span>
                  </label>

                  {#if inspectData.manifest.includes_users_roles}
                    <label class="flex items-center gap-2 cursor-pointer">
                      <input type="checkbox" bind:checked={restoreUsers} class="accent-[#0080FF]" />
                      <span>Restaurar Roles y Usuarios ({inspectData.manifest.counts.users}) — mantiene tu sesión activa</span>
                    </label>
                  {/if}

                  {#if inspectData.manifest.includes_work_orders}
                    <label class="flex items-center gap-2 cursor-pointer">
                      <input type="checkbox" bind:checked={restoreOrders} class="accent-[#0080FF]" />
                      <span>Restaurar Órdenes de Trabajo ({inspectData.manifest.counts.work_orders})</span>
                    </label>
                  {/if}

                  {#if inspectData.manifest.includes_checklists}
                    <label class="flex items-center gap-2 cursor-pointer">
                      <input type="checkbox" bind:checked={restoreChecklists} class="accent-[#0080FF]" />
                      <span>Restaurar Inspecciones de Checklists ({inspectData.manifest.counts.checklist_inspections ?? 0}, {inspectData.manifest.counts.checklist_attachments ?? 0} fotos)</span>
                    </label>
                  {/if}

                  {#if hasTargetOrderData && restoreOrders}
                    <label class={`flex items-start gap-2 p-2 rounded-lg border cursor-pointer ${
                      appSession.isDarkMode ? 'bg-amber-950/30 border-amber-500/35 text-amber-200' : 'bg-amber-50 border-amber-300 text-amber-900'
                    }`}>
                      <input
                        type="checkbox"
                        bind:checked={replaceExistingOrders}
                        class="mt-0.5 accent-amber-500"
                      />
                      <span>
                        Reemplazar las <strong>{inspectData.target_current_counts.work_orders}</strong> órdenes y <strong>{inspectData.target_current_counts.existing_aux_orders_count ?? 0}</strong> registros operativos auxiliares existentes antes de restaurar (permite clonar exactamente catálogos y OTs sin conflictos).
                      </span>
                    </label>
                  {/if}

                  {#if hasTargetChecklistData && restoreChecklists}
                    <label class={`flex items-start gap-2 p-2 rounded-lg border cursor-pointer ${
                      appSession.isDarkMode ? 'bg-amber-950/30 border-amber-500/35 text-amber-200' : 'bg-amber-50 border-amber-300 text-amber-900'
                    }`}>
                      <input
                        type="checkbox"
                        bind:checked={replaceExistingChecklists}
                        class="mt-0.5 accent-amber-500"
                      />
                      <span>
                        Reemplazar las <strong>{inspectData.target_current_counts.checklist_inspections ?? 0}</strong> inspecciones de checklist existentes antes de restaurar (evidencias y bitácoras).
                      </span>
                    </label>
                  {/if}

                  {#if needsOrderReplaceNotice}
                    <div class="text-[11px] text-amber-400 font-semibold">
                      Debes marcar "Reemplazar las órdenes existentes" para poder importar órdenes sobre una base con OTs previas.
                    </div>
                  {/if}
                  {#if needsChecklistReplaceNotice}
                    <div class="text-[11px] text-amber-400 font-semibold">
                      Debes marcar "Reemplazar las inspecciones existentes" para restaurar checklists sobre una base con auditorías previas.
                    </div>
                  {/if}
                </div>
              {/if}
            </div>
          {/if}
        </div>

        <div class="space-y-2.5 pt-2 border-t border-slate-700/30">
          {#if lastRestoreResult}
            <div class={`p-2.5 rounded-lg border text-[11px] ${appSession.isDarkMode ? 'bg-emerald-950/40 border-emerald-500/35 text-emerald-200' : 'bg-emerald-50 border-emerald-200 text-emerald-900'}`}>
              {lastRestoreResult.message}
            </div>
          {/if}

          <button
            type="button"
            data-testid="backup-open-restore-modal-btn"
            disabled={!canOpenRestoreModal || needsOrderReplaceNotice || needsChecklistReplaceNotice}
            onclick={openRestoreModal}
            class="w-full px-4 py-2.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-45 disabled:cursor-not-allowed text-white text-xs font-bold shadow-md transition cursor-pointer"
          >
            Restaurar Respaldo en Este Servidor...
          </button>
        </div>
      </div>
    </div>
  </div>
</div>

{#if isRestoreModalOpen && inspectData}
  <ModalShell
    zIndexClass="z-[10002]"
    ariaLabelledby="state-backup-restore-modal-title"
    closeOnEscape={!isRestoring}
    closeOnBackdrop={false}
    onClose={closeRestoreModal}
    panelClass={`w-full max-w-lg rounded-2xl border p-6 shadow-2xl space-y-4 ${
      appSession.isDarkMode
        ? 'bg-[#0f172a] border-[#0080FF]/45 text-white'
        : 'bg-white border-slate-300 text-slate-900'
    }`}
  >
    <div class="space-y-3">
      <h3 id="state-backup-restore-modal-title" class="text-base font-bold">
        Confirmar Restauración de Estado ORDEXA
      </h3>
      <p class={`text-xs leading-relaxed ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-600'}`}>
        Esta operación se ejecutará en una transacción atómica sobre PostgreSQL. Si ocurre cualquier fallo, todo se revertirá automáticamente sin dejar datos parciales.
      </p>

      <div class={`p-3 rounded-xl border text-xs space-y-1 ${subCardBg}`}>
        <div>• Configuración y Catálogos: <strong>{restoreConfig ? 'Sí' : 'No'}</strong></div>
        <div>• Roles y Usuarios: <strong>{restoreUsers ? `Sí (${inspectData.manifest.counts.users})` : 'No'}</strong></div>
        <div>• Órdenes de Trabajo: <strong>{restoreOrders ? `Sí (${inspectData.manifest.counts.work_orders})` : 'No'}</strong></div>
        {#if inspectData.manifest.includes_checklists}
          <div>• Inspecciones de Checklists: <strong>{restoreChecklists ? `Sí (${inspectData.manifest.counts.checklist_inspections ?? 0})` : 'No'}</strong></div>
        {/if}
        {#if inspectData.target_current_counts.work_orders > 0}
          <div>
            • Órdenes previas en destino ({inspectData.target_current_counts.work_orders}):
            <strong>{restoreOrders && replaceExistingOrders ? 'Se reemplazarán limpiamente' : 'Se conservan intactas (sincronización segura)'}</strong>
          </div>
        {/if}
        {#if (inspectData.target_current_counts.checklist_inspections ?? 0) > 0}
          <div>
            • Checklists previos en destino ({inspectData.target_current_counts.checklist_inspections}):
            <strong>{restoreChecklists && replaceExistingChecklists ? 'Se reemplazarán limpiamente' : 'Se conservan intactos'}</strong>
          </div>
        {/if}
      </div>

      <form onsubmit={handleConfirmRestore} class="space-y-4">
        <div class="space-y-1.5">
          <label
            for="backup-restore-password"
            class={`block text-xs font-semibold ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}
          >
            Ingresa tu contraseña actual de Gerente ({appSession.currentUser?.username || 'Gerencia'}):
          </label>
          <div class="relative">
            <input
              id="backup-restore-password"
              data-testid="backup-restore-password"
              type={showRestorePassword ? 'text' : 'password'}
              bind:value={restorePassword}
              autocomplete="current-password"
              required
              disabled={isRestoring}
              placeholder="Contraseña obligatoria para restaurar"
              class={`w-full pr-16 pl-3.5 py-2.5 rounded-xl border text-xs outline-none transition ${inputClass}`}
            />
            <button
              type="button"
              onclick={() => { showRestorePassword = !showRestorePassword; }}
              class={`absolute right-2.5 top-1/2 -translate-y-1/2 text-[11px] font-semibold px-2 py-1 rounded cursor-pointer ${appSession.isDarkMode ? 'text-slate-400 hover:text-white' : 'text-slate-600 hover:text-slate-900'}`}
            >
              {showRestorePassword ? 'Ocultar' : 'Ver'}
            </button>
          </div>
        </div>

        {#if restoreModalError}
          <div class={`p-3 rounded-xl border text-xs font-medium ${appSession.isDarkMode ? 'bg-rose-950/60 border-rose-500/45 text-rose-200' : 'bg-rose-50 border-rose-300 text-rose-800'}`}>
            {restoreModalError}
          </div>
        {/if}

        <div class="flex items-center justify-end gap-2.5 pt-2 border-t border-slate-700/40">
          <button
            type="button"
            onclick={closeRestoreModal}
            disabled={isRestoring}
            class={`px-4 py-2 rounded-xl border text-xs font-semibold transition cursor-pointer ${appSession.isDarkMode ? 'border-slate-700 text-slate-300 hover:bg-slate-800' : 'border-slate-300 text-slate-700 hover:bg-slate-100'}`}
          >
            Cancelar
          </button>
          <button
            type="submit"
            data-testid="backup-confirm-restore-btn"
            disabled={isRestoring || !restorePassword.trim()}
            class="px-4 py-2 rounded-xl bg-emerald-600 hover:bg-emerald-500 disabled:opacity-45 text-white text-xs font-bold shadow-lg transition cursor-pointer flex items-center gap-2"
          >
            {#if isRestoring}
              <div class="w-3.5 h-3.5 border-2 border-white/30 border-t-white rounded-full animate-spin"></div>
              <span>Restaurando...</span>
            {:else}
              <span>Confirmar Restauración</span>
            {/if}
          </button>
        </div>
      </form>
    </div>
  </ModalShell>
{/if}
