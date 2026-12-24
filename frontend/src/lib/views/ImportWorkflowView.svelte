<script lang="ts">
  import { formatEtaSeconds, formatSweepDate } from '../dateFormat';
  import LazyView from '../LazyView.svelte';
  import OrdexaSelect from '../components/OrdexaSelect.svelte';
  import { formatShortName, getSystemBadgeClass } from '../uiHelpers';
  import { appSession } from '../state/appSession.svelte';
  import { catalogsStore } from '../state/catalogsStore.svelte';
  import { importStore as store } from '../state/importStore.svelte';

  const loadImportPreviewModal = () => import('./ImportPreviewModal.svelte');

  interface Props {
    pendingOutsideEnseCount?: number;
    unseenOutsideDecisionsCount?: number;
  }

  let { pendingOutsideEnseCount = 0, unseenOutsideDecisionsCount = 0 }: Props = $props();
</script>

        <div class="max-w-6xl mx-auto space-y-4">
          <!-- BARRA SUPERIOR DE SUBMÓDULOS (IMPORTACIÓN EXCEL + BANDEJA DE SOLICITUDES FUERA DE ENSE) -->
          <div class={`rounded-xl px-3.5 py-2.5 border flex flex-wrap items-center justify-between gap-3 transition-colors duration-200 ${
            appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200 shadow-sm'
          }`}>
            <div class="flex flex-wrap items-center gap-2">
              {#if appSession.canViewImport}
                <button
                  type="button"
                  onclick={() => { store.activeImportSubtab = 'upload'; store.loadLastSweep(); store.loadSystemSweeps(); }}
                  class={`px-3 py-1.5 rounded-lg text-xs font-bold flex items-center gap-2 transition-all cursor-pointer ${
                    store.activeImportSubtab === 'upload'
                      ? 'bg-[#0080FF] text-white shadow-sm shadow-blue-500/25'
                      : appSession.isDarkMode
                        ? 'text-slate-300 hover:bg-slate-800 hover:text-white border border-slate-800'
                        : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900 border border-slate-200'
                  }`}
                >
                  <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 16v1a3 3 0 003 3h10a3 3 0 003-3v-1m-4-8l-4-4m0 0L8 8m4-4v12"/></svg>
                  <span>Importar Órdenes (Excel / CSV)</span>
                </button>
              {/if}

              <button
                type="button"
                onclick={() => store.openOutsideEnseRequestsModule()}
                class={`px-3 py-1.5 rounded-lg text-xs font-bold flex items-center gap-2 transition-all cursor-pointer ${
                  store.activeImportSubtab === 'outside_requests' || !appSession.canViewImport
                    ? 'bg-[#0080FF] text-white shadow-sm shadow-blue-500/25'
                    : appSession.isDarkMode
                      ? 'text-slate-300 hover:bg-slate-800 hover:text-white border border-slate-800'
                      : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900 border border-slate-200'
                }`}
              >
                <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12h6m-6 4h6m2 5H7a2 2 0 01-2-2V5a2 2 0 012-2h5.586a1 1 0 01.707.293l5.414 5.414a1 1 0 01.293.707V19a2 2 0 01-2 2z"/></svg>
                <span>Solicitudes Fuera de Área</span>
                {#if (appSession.canMoveOutOfEnse ? pendingOutsideEnseCount : (store.outsideEnseRequestsData?.count_pending ?? 0) + unseenOutsideDecisionsCount) > 0}
                  <span class={`px-1.5 py-0.2 rounded-full font-mono text-[10px] font-bold ${
                    store.activeImportSubtab === 'outside_requests' || !appSession.canViewImport
                      ? 'bg-white/20 text-white'
                      : appSession.canMoveOutOfEnse
                        ? 'bg-amber-500 text-slate-950'
                        : 'bg-rose-500 text-white'
                  }`}>
                    {appSession.canMoveOutOfEnse
                      ? (store.outsideEnseRequestsData?.count_pending ?? pendingOutsideEnseCount)
                      : unseenOutsideDecisionsCount > 0
                        ? `${unseenOutsideDecisionsCount} nuevas`
                        : (store.outsideEnseRequestsData?.count_pending ?? 0)}
                  </span>
                {/if}
              </button>
            </div>

            <div class={`text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
              {#if appSession.canMoveOutOfEnse}
                Bandeja de recepción e importaciones · <strong class={appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}>Control de Aprobación Supervisión</strong>
              {:else}
                Importación operativa y <strong class={appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}>seguimiento de tus solicitudes</strong>
              {/if}
            </div>
          </div>

          {#if store.activeImportSubtab === 'upload' && appSession.canViewImport}
            <div class="grid grid-cols-1 lg:grid-cols-12 gap-4 items-start">
              <!-- COLUMNA IZQUIERDA: SELECTOR MULTISISTEMA + ZONA DE CARGA -->
              <div class={`lg:col-span-7 border rounded-xl p-4 shadow-sm transition-colors duration-200 ${
                appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'
              }`}>
                <div class="flex flex-wrap items-center justify-between gap-2 mb-3">
                  <div>
                    <h2 class={`text-sm font-bold flex items-center gap-2 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                      <svg class="w-4 h-4 text-[#0080FF]" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 16v1a3 3 0 003 3h10a3 3 0 003-3v-1m-4-8l-4-4m0 0L8 8m4-4v12"></path></svg>
                      <span>Importar Órdenes de Trabajo (Multisistema)</span>
                    </h2>
                    <p class={`text-[11px] mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                      Auto-detecta el sistema por cabeceras configuradas y mapea las columnas canónicas de JANTRAR.
                    </p>
                  </div>
              {#if appSession.canViewGovernance}
                <button
                  type="button"
                  onclick={() => { appSession.activeView = 'catalogs'; appSession.adminScope = 'governance'; appSession.adminCatalogSubtab = 'systems'; catalogsStore.loadSystems(); }}
                  class="text-[11px] font-semibold text-sky-400 hover:text-sky-300 hover:underline flex items-center gap-1 cursor-pointer whitespace-nowrap"
                >
                  <span>Mapear Columnas</span>
                  <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 5l7 7-7 7"/></svg>
                </button>
              {/if}
            </div>

            <!-- SELECTOR MULTISISTEMA DE ORIGEN -->
            <div class={`mb-3 px-3 py-2 rounded-lg border flex flex-wrap items-center justify-between gap-2 ${
              appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
            }`}>
              <span class="text-xs font-semibold text-slate-300">Sistema / Gestión de Origen:</span>
              <div class="w-full sm:w-auto sm:flex-1 sm:min-w-[200px] sm:max-w-xs">
                <OrdexaSelect
                  ariaLabel="Sistema de origen"
                  options={[
                    { value: 'AUTO', label: 'Auto-detectar sistema por columnas' },
                    ...catalogsStore.systems.filter(s => s.is_active).map((sys) => ({
                      value: sys.code,
                      label: `${sys.name} (${sys.code})`,
                    })),
                  ]}
                  bind:value={store.importTargetSystemCode}
                  size="sm"
                  searchable={catalogsStore.systems.filter(s => s.is_active).length >= 6}
                  searchPlaceholder="Buscar sistema..."
                  isDarkMode={appSession.isDarkMode}
                  triggerClass="min-h-[34px] sm:min-h-[28px] sm:h-7 px-2.5 text-xs font-bold"
                />
              </div>
            </div>

            <input 
              type="file" 
              accept=".xlsx,.xls,.csv" 
              bind:this={store.fileInputRef} 
              onchange={store.handleFileUpload} 
              class="hidden" 
            />

            <!-- ZONA DE DROP COMPACTA -->
            <div 
              role="button"
              tabindex="0"
              onclick={() => !store.isImporting && store.fileInputRef?.click()}
              onkeydown={(e) => { if ((e.key === 'Enter' || e.key === ' ') && !store.isImporting) store.fileInputRef?.click(); }}
              ondragover={store.handleDragOver}
              ondragleave={store.handleDragLeave}
              ondrop={store.handleDrop}
              class={`w-full border-2 border-dashed rounded-xl py-7 px-5 text-center transition-all outline-none select-none ${
                store.isImporting
                  ? 'opacity-60 cursor-wait border-[#0080FF] bg-[#0080FF]/10'
                  : store.isDragOver
                    ? 'border-[#0080FF] bg-[#0080FF]/20 scale-[1.01] shadow-lg shadow-blue-500/10 cursor-copy'
                    : appSession.isDarkMode 
                      ? 'border-slate-700 hover:border-[#0080FF] bg-[#060a14]/60 hover:bg-slate-900/40 cursor-pointer' 
                      : 'border-slate-300 hover:border-[#0080FF] bg-slate-50 hover:bg-blue-50/50 cursor-pointer'
              }`}
            >
              {#if store.isImporting}
                <div class="max-w-md mx-auto space-y-2.5">
                  <div class="inline-block animate-spin rounded-full h-7 w-7 border-3 border-[#0080FF] border-t-transparent"></div>
                  <div class="font-bold text-xs text-[#0080FF]">
                    {#if store.importAnalyzeProgress?.stage === 'uploading'}
                      Subiendo archivo al servidor ({store.importAnalyzeProgress.uploadPercent}%)...
                    {:else}
                      Analizando Excel y comparando OTs contra la base de datos...
                    {/if}
                  </div>
                  {#if store.importAnalyzeProgress}
                    <div data-win98-progress-track="true" class="w-full h-2 rounded-full bg-slate-800/80 overflow-hidden">
                      <div
                        data-win98-progress-fill="true"
                        class={`h-full rounded-full transition-all duration-300 ${
                          store.importAnalyzeProgress.stage === 'uploading'
                            ? 'bg-[#0080FF]'
                            : 'bg-gradient-to-r from-[#0080FF] to-emerald-400 animate-pulse w-full'
                        }`}
                        style={store.importAnalyzeProgress.stage === 'uploading' ? `width: ${Math.max(8, store.importAnalyzeProgress.uploadPercent)}%` : 'width: 100%'}
                      ></div>
                    </div>
                    <div class="flex flex-wrap items-center justify-between gap-1.5 text-[11px] font-mono text-slate-400">
                      <span class="truncate min-w-0 max-w-full sm:max-w-[230px]">{store.importAnalyzeProgress.fileName} ({store.importAnalyzeProgress.fileSizeMB} MB)</span>
                      <span>Transcurrido: {formatEtaSeconds(store.importAnalyzeProgress.elapsedSeconds)}</span>
                    </div>
                  {/if}
                </div>
              {:else if store.isDragOver}
                <svg class="w-10 h-10 text-[#0080FF] mx-auto mb-1.5 animate-bounce" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M7 16a4 4 0 01-.88-7.903A5 5 0 1115.9 6L16 6a5 5 0 011 9.9M15 13l-3-3m0 0l-3 3m3-3v12"></path></svg>
                <div class="text-xs font-bold text-[#0080FF]">
                  ¡Suelta el archivo aquí para procesarlo!
                </div>
              {:else}
                <svg class="w-9 h-9 text-[#0080FF] mx-auto mb-1.5 opacity-80" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M7 16a4 4 0 01-.88-7.903A5 5 0 1115.9 6L16 6a5 5 0 011 9.9M15 13l-3-3m0 0l-3 3m3-3v12"></path></svg>
                <div class={`text-xs font-semibold ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>
                  Arrastra tu archivo aquí o haz clic para seleccionarlo
                </div>
                <div class={`text-[11px] mt-1 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                  Formatos soportados: Excel (.xlsx, .xls) o CSV (.csv)
                </div>
              {/if}
            </div>

            <!-- RESULTADO CUANDO NO HAY CAMBIOS -->
            {#if store.importNoChanges}
              <div class="mt-3 p-4 rounded-xl bg-emerald-950/30 border border-emerald-500/40 text-emerald-200 text-xs shadow-lg animate-in fade-in duration-200 relative">
                <button
                  type="button"
                  onclick={() => { store.importNoChanges = null; }}
                  class="absolute top-3 right-3 p-1 rounded-lg text-emerald-400/80 hover:text-white hover:bg-emerald-800/40 transition-colors cursor-pointer"
                  title="Cerrar aviso"
                >
                  <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"/></svg>
                </button>
                <div class="font-bold text-emerald-400 text-sm mb-1.5 flex items-center gap-2">
                  <div class="w-6 h-6 rounded-lg bg-emerald-500/20 flex items-center justify-center text-emerald-400">
                    <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5" d="M5 13l4 4L19 7"/></svg>
                  </div>
                  <span>Archivo Verificado: Sin actualizaciones u OTs nuevas relevantes</span>
                </div>
                <p class="text-slate-300 text-xs mb-2.5 leading-relaxed">
                  El archivo <strong class="text-white font-mono">{store.importNoChanges.fileName}</strong> fue analizado contra la base de datos de JANTRAR. Todas las órdenes operativas ya están sincronizadas al 100%.
                </p>
                <div class="grid grid-cols-1 sm:grid-cols-3 gap-2 py-2 border-y border-emerald-800/40 font-mono text-center">
                  <div>
                    <span class="block text-[10px] text-slate-400 uppercase">Filas Leídas</span>
                    <strong class="text-base text-white">{store.importNoChanges.totalRows}</strong>
                  </div>
                  <div>
                    <span class="block text-[10px] text-emerald-400 uppercase">Activas Idénticas</span>
                    <strong class="text-base text-emerald-400">{store.importNoChanges.unchangedCount}</strong>
                  </div>
                  <div>
                    <span class="block text-[10px] text-amber-400 uppercase">Omitidas (Fuera Área)</span>
                    <strong class="text-base text-amber-400">{store.importNoChanges.skippedNonEnse}</strong>
                  </div>
                </div>
                <div class="mt-3 flex justify-end">
                  <button 
                    onclick={store.dismissImportResultsAndGoToMct}
                    class="px-3.5 py-1.5 bg-emerald-600 hover:bg-emerald-500 text-white font-bold rounded-lg text-xs transition-colors flex items-center gap-1.5 cursor-pointer shadow-md"
                  >
                    <span>Ver Órdenes en Centro de Control</span>
                    <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M14 5l7 7m0 0l-7 7m7-7H3"/></svg>
                  </button>
                </div>
              </div>
            {/if}

            <!-- RESULTADO DE IMPORTACIÓN -->
            {#if store.importSummary}
              <div class="mt-3 p-4 rounded-lg bg-emerald-950/30 border border-emerald-500/40 text-emerald-200 text-xs relative">
                <button
                  type="button"
                  onclick={() => { store.importSummary = null; }}
                  class="absolute top-3 right-3 p-1 rounded-lg text-emerald-400/80 hover:text-white hover:bg-emerald-800/40 transition-colors cursor-pointer"
                  title="Cerrar resumen"
                >
                  <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"/></svg>
                </button>
                <div class="font-bold text-emerald-400 text-sm mb-2 flex items-center gap-1.5">
                  <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 13l4 4L19 7"></path></svg>
                  <span>¡Importación y filtrado completados!</span>
                </div>
                <div class="grid grid-cols-2 sm:grid-cols-4 gap-2 py-2 border-y border-emerald-800/40 font-mono text-center">
                  <div>
                    <span class="block text-[10px] text-emerald-400 uppercase">Filas Leídas</span>
                    <strong class="text-base text-white">{store.importSummary.total_rows}</strong>
                  </div>
                  <div>
                    <span class="block text-[10px] text-emerald-400 uppercase">Nuevas Operación</span>
                    <strong class="text-base text-emerald-400">{store.importSummary.imported_new}</strong>
                  </div>
                  <div>
                    <span class="block text-[10px] text-sky-400 uppercase">Actualizadas</span>
                    <strong class="text-base text-sky-400">{store.importSummary.updated}</strong>
                  </div>
                  <div>
                    <span class="block text-[10px] text-amber-400 uppercase">Omitidas (Fuera Área)</span>
                    <strong class="text-base text-amber-400">{store.importSummary.skipped_non_ense}</strong>
                  </div>
                </div>

                {#if store.importSummary.skipped_non_ense > 0}
                  <div class="mt-2.5 p-2 rounded bg-amber-500/10 border border-amber-500/20 text-amber-300 text-[11px] flex items-center gap-2">
                    <svg class="w-4 h-4 flex-shrink-0 text-amber-400" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12l2 2 4-4m5.618-4.016A11.955 11.955 0 0112 2.944a11.955 11.955 0 01-8.618 3.04A12.02 12.02 0 003 9c0 5.591 3.824 10.29 9 11.622 5.176-1.332 9-6.03 9-11.622 0-1.042-.133-2.052-.382-3.016z"></path></svg>
                    <span>Se omitieron <strong>{store.importSummary.skipped_non_ense}</strong> órdenes configuradas Fuera de Área para mantener la base enfocada.</span>
                  </div>
                {/if}

                <div class="mt-3 flex justify-end">
                  <button 
                    onclick={store.dismissImportResultsAndGoToMct}
                    class="px-3.5 py-1.5 bg-emerald-600 hover:bg-emerald-500 text-white font-bold rounded-lg text-xs transition-colors flex items-center gap-1.5 cursor-pointer shadow-md"
                  >
                    <span>Ver Órdenes en Centro de Control</span>
                    <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M14 5l7 7m0 0l-7 7m7-7H3"/></svg>
                  </button>
                </div>
              </div>
            {/if}

            {#if store.importError}
              <div class="mt-3 p-3.5 rounded-lg bg-rose-950/40 border border-rose-500/40 text-rose-200 text-xs relative">
                <button
                  type="button"
                  onclick={() => { store.importError = null; }}
                  class="absolute top-3 right-3 p-1 rounded-lg text-rose-400/80 hover:text-white hover:bg-rose-800/40 transition-colors cursor-pointer"
                  title="Cerrar error"
                >
                  <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"/></svg>
                </button>
                <div class="font-bold text-rose-400 mb-1">Error al importar</div>
                <p>{store.importError}</p>
              </div>
            {/if}
          </div>

          <!-- COLUMNA DERECHA: SISTEMAS EXTERNOS Y ÚLTIMO BARRIDO (LATERAL SIN SCROLL) -->
          <div class={`lg:col-span-5 border rounded-xl p-4 shadow-sm transition-colors duration-200 ${
            appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'
          }`}>
            <div class="flex items-center justify-between gap-2 mb-3">
              <div class="flex items-center gap-2 min-w-0">
                <div class="w-7 h-7 rounded-lg bg-[#0080FF]/15 border border-[#0080FF]/30 flex items-center justify-center text-[#0080FF] flex-shrink-0">
                  <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                    <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 11H5m14 0a2 2 0 012 2v6a2 2 0 01-2 2H5a2 2 0 01-2-2v-6a2 2 0 012-2m14 0V9a2 2 0 00-2-2M5 11V9a2 2 0 012-2m0 0V5a2 2 0 012-2h6a2 2 0 012 2v2M7 7h10"/>
                  </svg>
                </div>
                <div class="min-w-0">
                  <h3 class={`text-xs font-bold uppercase tracking-wider flex items-center gap-1.5 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                    <span class="truncate">Sistemas Externos</span>
                    <span class="text-[10px] font-semibold px-1.5 py-0.5 rounded-full bg-slate-700/60 text-slate-300 font-mono">
                      {store.systemSweeps.length}
                    </span>
                  </h3>
                  <p class={`text-[11px] truncate ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                    Último barrido por origen configurado
                  </p>
                </div>
              </div>

              <button
                type="button"
                onclick={store.loadSystemSweeps}
                class={`px-2 py-1 rounded-lg border text-[11px] font-semibold transition-all flex items-center gap-1 cursor-pointer flex-shrink-0 ${
                  appSession.isDarkMode
                    ? 'border-slate-700 bg-slate-800 text-slate-300 hover:text-white hover:bg-slate-700'
                    : 'border-slate-300 bg-white text-slate-600 hover:text-slate-900 hover:bg-slate-50 shadow-sm'
                }`}
                title="Actualizar estado de barridos"
              >
                <svg class={`w-3.5 h-3.5 ${store.isLoadingSystemSweeps ? 'animate-spin text-[#0080FF]' : ''}`} fill="none" stroke="currentColor" viewBox="0 0 24 24">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15"/>
                </svg>
                <span>Refrescar</span>
              </button>
            </div>

            {#if store.systemSweeps.length === 0}
              <div class={`p-5 rounded-xl border text-center ${
                appSession.isDarkMode ? 'bg-[#0a0f1d]/60 border-slate-800 text-slate-400' : 'bg-slate-50 border-slate-200 text-slate-500'
              }`}>
                <p class="text-xs">No hay sistemas externos registrados aún en la base de datos.</p>
              </div>
            {:else}
              <div class="space-y-2.5 max-h-[calc(100vh-12.5rem)] overflow-y-auto pr-0.5">
                {#each store.systemSweeps as sys}
                  <div class={`p-3 rounded-xl border transition-all ${
                    appSession.isDarkMode 
                      ? 'bg-[#060a14]/90 border-slate-800/90 hover:border-slate-700' 
                      : 'bg-slate-50 border-slate-200 hover:border-slate-300'
                  }`}>
                    <div class="flex items-center justify-between gap-2 mb-2 pb-1.5 border-b border-slate-700/40">
                      <div class="flex items-center gap-2 min-w-0">
                        <span class="px-2 py-0.5 rounded text-[10px] font-mono font-bold uppercase tracking-wider bg-sky-500/15 text-sky-400 border border-sky-500/30 shrink-0">
                          {sys.system_code}
                        </span>
                        <span class={`text-xs font-bold truncate ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`} title={sys.system_name}>
                          {sys.system_name}
                        </span>
                      </div>
                      <span class={`text-[10px] px-2 py-0.5 rounded-full font-medium shrink-0 ${
                        sys.is_active 
                          ? 'bg-emerald-500/15 text-emerald-400 border border-emerald-500/30' 
                          : 'bg-slate-500/15 text-slate-400 border border-slate-500/30'
                      }`}>
                        {sys.is_active ? 'Activo' : 'Inactivo'}
                      </span>
                    </div>

                    {#if sys.last_sweep_at}
                      <div class="space-y-1.5">
                        <div class="flex items-center justify-between gap-2 text-[11px]">
                          <span class={`font-mono flex items-center gap-1 ${appSession.isDarkMode ? 'text-emerald-300' : 'text-emerald-700'}`}>
                            <svg class="w-3.5 h-3.5 text-emerald-400 shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z"/>
                            </svg>
                            {formatSweepDate(sys.last_sweep_at, true)}
                          </span>
                          <span class="font-mono font-bold text-[#0080FF] shrink-0">{sys.orders_count} OTs</span>
                        </div>

                        {#if sys.file_name}
                          <div class="flex items-center gap-1.5 text-[11px] text-slate-400">
                            <svg class="w-3.5 h-3.5 text-slate-400 shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12h6m-6 4h6m2 5H7a2 2 0 01-2-2V5a2 2 0 012-2h5.586a1 1 0 01.707.293l5.414 5.414a1 1 0 01.293.707V19a2 2 0 01-2 2z"/>
                            </svg>
                            <span class="font-mono truncate text-slate-300 text-[11px]" title={sys.file_name}>
                              {sys.file_name}
                            </span>
                          </div>
                        {/if}

                        <div class="grid grid-cols-3 gap-1.5 pt-1 text-center font-mono text-[10px]">
                          <div class={`py-1.5 sm:py-1 px-1.5 rounded flex flex-col sm:block ${appSession.isDarkMode ? 'bg-slate-800/60' : 'bg-white border border-slate-200'}`}>
                            <span class="text-[9px] text-slate-400 uppercase sm:mr-1">Leídas:</span>
                            <span class="font-bold text-white">{sys.total_records ?? 0}</span>
                          </div>
                          <div class="py-1.5 sm:py-1 px-1.5 rounded bg-emerald-500/10 border border-emerald-500/20 flex flex-col sm:block">
                            <span class="text-[9px] text-emerald-400 uppercase sm:mr-1">Nuevas:</span>
                            <span class="font-bold text-emerald-400">+{sys.new_records ?? 0}</span>
                          </div>
                          <div class="py-1.5 sm:py-1 px-1.5 rounded bg-sky-500/10 border border-sky-500/20 flex flex-col sm:block">
                            <span class="text-[9px] text-sky-400 uppercase sm:mr-1">Act:</span>
                            <span class="font-bold text-sky-400">{sys.updated_records ?? 0}</span>
                          </div>
                        </div>
                      </div>
                    {:else}
                      <div class="py-2.5 px-2 text-center rounded-lg bg-slate-800/30 border border-dashed border-slate-700/50">
                        <p class="text-[11px] text-slate-400">Sin barridos registrados · <strong class="font-mono text-[#0080FF]">{sys.orders_count} OTs</strong></p>
                      </div>
                    {/if}
                  </div>
                {/each}
              </div>
            {/if}
          </div>
            </div>
          {:else}
            <!-- SUBMÓDULO: BANDEJA DE SOLICITUDES DE TRASLADO FUERA DE ÁREA ENSE -->
            <div class={`border rounded-xl p-4 shadow-sm space-y-4 transition-colors duration-200 ${
              appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800/80' : 'bg-white border-slate-200'
            }`}>
              <div class="flex flex-wrap items-start justify-between gap-3">
                <div>
                  <h2 class={`text-sm font-bold flex items-center gap-2 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                    <svg class="w-4 h-4 text-amber-400" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12h6m-6 4h6m2 5H7a2 2 0 01-2-2V5a2 2 0 012-2h5.586a1 1 0 01.707.293l5.414 5.414a1 1 0 01.293.707V19a2 2 0 01-2 2z"/></svg>
                    <span>
                      {appSession.canMoveOutOfEnse ? 'Bandeja de Solicitudes Fuera de Área (Aprobación)' : 'Mis Solicitudes de Traslado Fuera de Área'}
                    </span>
                  </h2>
                  <p class={`text-xs mt-1 max-w-3xl leading-relaxed ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                    {#if appSession.canMoveOutOfEnse}
                      Revisa las órdenes enviadas por Oficiales MCT antes de sacarlas del flujo operativo. Mientras no se apruebe la solicitud, cada orden <strong>sigue visible y contabilizada en su cuadro</strong>. Al aprobarla, se traslada a <strong>Fuera de Área</strong>; al rechazarla, se notifica al Oficial y permanece activa.
                    {:else}
                      Consulta aquí tus solicitudes enviadas a Supervisión / Jefatura. Mientras estén <strong>Pendientes</strong> o si son <strong>Rechazadas</strong>, tus órdenes continúan visibles y contándose en tu cuadro operativo.
                    {/if}
                  </p>
                </div>

                <div class="flex flex-wrap items-center gap-2">
                  {#if unseenOutsideDecisionsCount > 0}
                    <button
                      type="button"
                      onclick={() => void store.handleAcknowledgeOutsideDecisions()}
                      class="px-3 py-1.5 rounded-lg bg-sky-500/15 hover:bg-sky-500/25 text-sky-500 border border-sky-500/35 text-xs font-bold transition cursor-pointer"
                    >
                      Marcar {unseenOutsideDecisionsCount} resolución(es) vista(s)
                    </button>
                  {/if}
                  <button
                    type="button"
                    onclick={() => void store.loadOutsideEnseRequests()}
                    disabled={store.outsideEnseRequestsLoading}
                    class={`px-3 py-1.5 rounded-lg border text-xs font-semibold flex items-center gap-1.5 transition cursor-pointer ${
                      appSession.isDarkMode
                        ? 'border-slate-700 bg-slate-800 hover:bg-slate-700 text-slate-200'
                        : 'border-slate-300 bg-white hover:bg-slate-50 text-slate-700 shadow-xs'
                    }`}
                  >
                    <svg class={`w-3.5 h-3.5 ${store.outsideEnseRequestsLoading ? 'animate-spin text-[#0080FF]' : ''}`} fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15"/></svg>
                    <span>Actualizar</span>
                  </button>
                </div>
              </div>

              <!-- Tarjetas resumen -->
              <div class="grid grid-cols-2 sm:grid-cols-4 gap-2.5">
                <div class={`p-3 rounded-xl border ${appSession.isDarkMode ? 'bg-[#060a14]/70 border-amber-500/30' : 'bg-amber-50/70 border-amber-200'}`}>
                  <div class="text-[10px] font-bold uppercase tracking-wider text-amber-500">Pendientes</div>
                  <div class={`text-xl font-black font-mono mt-0.5 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                    {store.outsideEnseRequestsData?.count_pending ?? pendingOutsideEnseCount}
                  </div>
                </div>
                <div class={`p-3 rounded-xl border ${appSession.isDarkMode ? 'bg-[#060a14]/70 border-emerald-500/30' : 'bg-emerald-50/70 border-emerald-200'}`}>
                  <div class="text-[10px] font-bold uppercase tracking-wider text-emerald-500">Aprobadas</div>
                  <div class={`text-xl font-black font-mono mt-0.5 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                    {store.outsideEnseRequestsData?.count_approved ?? 0}
                  </div>
                </div>
                <div class={`p-3 rounded-xl border ${appSession.isDarkMode ? 'bg-[#060a14]/70 border-rose-500/30' : 'bg-rose-50/70 border-rose-200'}`}>
                  <div class="text-[10px] font-bold uppercase tracking-wider text-rose-500">Rechazadas</div>
                  <div class={`text-xl font-black font-mono mt-0.5 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                    {store.outsideEnseRequestsData?.count_rejected ?? 0}
                  </div>
                </div>
                <div class={`p-3 rounded-xl border ${appSession.isDarkMode ? 'bg-[#060a14]/70 border-slate-800' : 'bg-slate-50 border-slate-200'}`}>
                  <div class={`text-[10px] font-bold uppercase tracking-wider ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>Total Historial</div>
                  <div class={`text-xl font-black font-mono mt-0.5 ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                    {store.outsideEnseRequestsData?.count_all ?? 0}
                  </div>
                </div>
              </div>

              <!-- Filtros por estado + Búsqueda -->
              <div class="flex flex-wrap items-center justify-between gap-2.5">
                <div class={`inline-flex flex-wrap rounded-full p-0.5 border gap-1 ${
                  appSession.isDarkMode ? 'bg-white/[0.03] border-white/[0.08]' : 'bg-slate-100 border-slate-200'
                }`}>
                  {#each ([
                    { key: 'PENDING', label: 'Pendientes', count: store.outsideEnseRequestsData?.count_pending ?? 0 },
                    { key: 'APPROVED', label: 'Aprobadas', count: store.outsideEnseRequestsData?.count_approved ?? 0 },
                    { key: 'REJECTED', label: 'Rechazadas', count: store.outsideEnseRequestsData?.count_rejected ?? 0 },
                    { key: 'CANCELLED', label: 'Canceladas', count: store.outsideEnseRequestsData?.count_cancelled ?? 0 },
                    { key: 'ALL', label: 'Todas', count: store.outsideEnseRequestsData?.count_all ?? 0 },
                  ] as const) as f}
                    <button
                      type="button"
                      onclick={() => {
                        store.outsideEnseStatusFilter = f.key;
                        store.outsideEnseStatusFilterInitialized = true;
                        void store.loadOutsideEnseRequests(f.key);
                      }}
                      class={`px-3 py-1 rounded-full text-xs font-medium flex items-center gap-1.5 transition cursor-pointer ${
                        store.outsideEnseStatusFilter === f.key
                          ? 'bg-[#0080FF] text-white font-semibold'
                          : appSession.isDarkMode
                            ? 'text-slate-400 hover:text-white hover:bg-white/[0.06]'
                            : 'text-slate-600 hover:text-slate-900 hover:bg-white'
                      }`}
                    >
                      <span>{f.label}</span>
                      <span class={`px-1.5 py-0.2 rounded-full font-mono text-[10px] ${
                        store.outsideEnseStatusFilter === f.key
                          ? 'bg-white/20 text-white'
                          : appSession.isDarkMode ? 'bg-white/[0.08] text-slate-300' : 'bg-slate-200 text-slate-700'
                      }`}>
                        {f.count}
                      </span>
                    </button>
                  {/each}
                </div>

                <form
                  onsubmit={(e) => { e.preventDefault(); void store.loadOutsideEnseRequests(); }}
                  class="flex items-center gap-1.5 w-full sm:w-auto sm:flex-1 min-w-0 sm:max-w-sm"
                >
                  <div class="relative flex-1 min-w-0">
                    <svg class="w-3.5 h-3.5 text-slate-400 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z"/>
                    </svg>
                    <input
                      type="text"
                      bind:value={store.outsideEnseSearchQuery}
                      placeholder="Buscar código, cliente, solicitante o motivo..."
                      class={`h-8 w-full pl-8 pr-7 rounded-full border text-xs focus:outline-none transition-colors ${
                        appSession.isDarkMode
                          ? 'bg-white/[0.03] border-white/[0.1] text-white placeholder-slate-400 focus:border-[#0080FF]/50'
                          : 'bg-slate-50 border-slate-200 text-slate-900 placeholder-slate-400 focus:border-[#0080FF]/60'
                      }`}
                    />
                    {#if store.outsideEnseSearchQuery}
                      <button
                        type="button"
                        onclick={() => { store.outsideEnseSearchQuery = ''; void store.loadOutsideEnseRequests(); }}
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
                      appSession.isDarkMode
                        ? 'bg-white/[0.08] hover:bg-white/[0.15] text-white'
                        : 'bg-slate-900 hover:bg-slate-800 text-white'
                    }`}
                  >
                    Buscar
                  </button>
                </form>
              </div>

              <!-- Barra de acciones en lote para Supervisores / Jefatura / Gerencia -->
              {#if appSession.canMoveOutOfEnse && store.selectedOutsideRequestIds.size > 0}
                <div class={`p-3 rounded-xl border flex flex-wrap items-center justify-between gap-3 ${
                  appSession.isDarkMode ? 'bg-[#060a14] border-[#0080FF]/40' : 'bg-blue-50 border-blue-200'
                }`}>
                  <div class="flex items-center gap-2 text-xs font-bold">
                    <span class="px-2 py-0.5 rounded-full bg-[#0080FF] text-white font-mono">
                      {store.selectedOutsideRequestIds.size}
                    </span>
                    <span class={appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}>
                      solicitud(es) pendiente(s) seleccionada(s)
                    </span>
                  </div>
                  <div class="flex flex-wrap items-center gap-2">
                    <button
                      type="button"
                      onclick={() => store.openOutsideReviewModal('APPROVE', Array.from(store.selectedOutsideRequestIds), `${store.selectedOutsideRequestIds.size} solicitudes seleccionadas`)}
                      class="px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-white text-xs font-bold transition cursor-pointer flex items-center gap-1.5 shadow-sm"
                    >
                      <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 13l4 4L19 7"/></svg>
                      <span>Aprobar Lote ({store.selectedOutsideRequestIds.size})</span>
                    </button>
                    <button
                      type="button"
                      onclick={() => store.openOutsideReviewModal('REJECT', Array.from(store.selectedOutsideRequestIds), `${store.selectedOutsideRequestIds.size} solicitudes seleccionadas`)}
                      class="px-3 py-1.5 rounded-lg bg-rose-600 hover:bg-rose-500 text-white text-xs font-bold transition cursor-pointer flex items-center gap-1.5 shadow-sm"
                    >
                      <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12"/></svg>
                      <span>Rechazar Lote ({store.selectedOutsideRequestIds.size})</span>
                    </button>
                    <button
                      type="button"
                      onclick={store.clearOutsideRequestSelection}
                      class={`px-2.5 py-1.5 rounded-lg text-xs font-medium cursor-pointer ${
                        appSession.isDarkMode ? 'text-slate-400 hover:bg-slate-800' : 'text-slate-600 hover:bg-slate-200'
                      }`}
                    >
                      Desmarcar
                    </button>
                  </div>
                </div>
              {/if}

              <!-- Tabla de Solicitudes -->
              {#if store.outsideEnseRequestsLoading && !store.outsideEnseRequestsData}
                <div class="py-12 text-center text-xs text-slate-400">
                  Cargando solicitudes Fuera de Área...
                </div>
              {:else if !store.outsideEnseRequestsData || store.outsideEnseRequestsData.requests.length === 0}
                <div class={`py-12 text-center rounded-xl border border-dashed ${
                  appSession.isDarkMode ? 'border-slate-800 text-slate-400' : 'border-slate-300 text-slate-500'
                }`}>
                  <div class="text-xs font-semibold">No hay solicitudes en esta categoría</div>
                  <div class="text-[11px] mt-1 opacity-80">
                    {appSession.canMoveOutOfEnse
                      ? 'Cuando un Oficial de MCT solicite mover una orden a Fuera de Área aparecerá aquí y en Alertas MCT.'
                      : 'Puedes enviar una solicitud seleccionando órdenes en Control de Órdenes o desde su ficha técnica.'}
                  </div>
                </div>
              {:else}
                {@const pendingInView = store.outsideEnseRequestsData.requests.filter(r => r.status === 'PENDING')}

                <!-- Tarjetas móviles (< md) -->
                <div class="md:hidden space-y-2.5">
                  {#each store.outsideEnseRequestsData.requests as req (req.id)}
                    {@const isUnseenDecision = req.requested_by_user_id === appSession.currentUser?.id && !req.requester_seen_at && (req.status === 'APPROVED' || req.status === 'REJECTED')}
                    <div class={`rounded-xl border p-3 space-y-2 text-xs ${
                      isUnseenDecision
                        ? (appSession.isDarkMode ? 'border-amber-500/40 bg-amber-500/5' : 'border-amber-300 bg-amber-50/70')
                        : (appSession.isDarkMode ? 'border-slate-800 bg-[#060a14]' : 'border-slate-200 bg-slate-50/60')
                    }`}>
                      <div class="flex items-start justify-between gap-2">
                        <div class="min-w-0 flex-1">
                          <div class="flex flex-wrap items-center gap-1.5">
                            {#if appSession.canMoveOutOfEnse && req.status === 'PENDING'}
                              <input
                                type="checkbox"
                                checked={store.selectedOutsideRequestIds.has(req.id)}
                                onchange={() => store.toggleOutsideRequestSelection(req.id)}
                                class="rounded accent-[#0080FF] cursor-pointer"
                              />
                            {/if}
                            <span class="font-mono font-bold text-[#0080FF]">#{req.customer_code}</span>
                            {#if req.source_system}
                              <span class={`px-2 py-0.5 rounded-full text-[10px] font-semibold uppercase whitespace-nowrap ${getSystemBadgeClass(req.source_system, appSession.isDarkMode)}`}>
                                {req.source_system}
                              </span>
                            {/if}
                            {#if isUnseenDecision}
                              <span class="px-1.5 py-0.2 rounded text-[9px] font-black uppercase bg-sky-500 text-white">Nueva</span>
                            {/if}
                          </div>
                          <div class={`font-semibold mt-0.5 ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-800'}`}>
                            {req.customer_name || 'Sin nombre'}
                          </div>
                          <div class="text-[11px] text-slate-400">
                            {req.base_name || 'Sin base'} • {req.colonia || req.sector || 'Sin colonia'} • {req.order_type}
                          </div>
                        </div>

                        <div class="shrink-0">
                          {#if req.status === 'PENDING'}
                            <span class="px-2 py-0.5 rounded-full text-[10px] font-bold bg-amber-500/15 text-amber-500 border border-amber-500/35">Pendiente</span>
                          {:else if req.status === 'APPROVED'}
                            <span class="px-2 py-0.5 rounded-full text-[10px] font-bold bg-emerald-500/15 text-emerald-500 border border-emerald-500/35">Aprobada</span>
                          {:else if req.status === 'REJECTED'}
                            <span class="px-2 py-0.5 rounded-full text-[10px] font-bold bg-rose-500/15 text-rose-500 border border-rose-500/35">Rechazada</span>
                          {:else}
                            <span class="px-2 py-0.5 rounded-full text-[10px] font-bold bg-slate-500/15 text-slate-400 border border-slate-500/30">Cancelada</span>
                          {/if}
                        </div>
                      </div>

                      <div class={`p-2 rounded-lg border text-[11px] leading-snug ${appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800 text-slate-200' : 'bg-white border-slate-200 text-slate-700'}`}>
                        <div class="text-[10px] text-slate-400 mb-0.5">
                          {req.requested_by_name} (@{req.requested_by_username}) · {formatSweepDate(req.created_at, true)}
                        </div>
                        <span class="text-slate-400 font-semibold">Motivo:</span> {req.request_reason}
                      </div>

                      {#if req.review_note}
                        <div class={`p-2 rounded-lg border text-[11px] leading-snug ${
                          req.status === 'REJECTED'
                            ? (appSession.isDarkMode ? 'bg-rose-950/30 border-rose-500/30 text-rose-200' : 'bg-rose-50 border-rose-200 text-rose-800')
                            : (appSession.isDarkMode ? 'bg-emerald-950/20 border-emerald-500/30 text-emerald-200' : 'bg-emerald-50 border-emerald-200 text-emerald-800')
                        }`}>
                          <strong class="opacity-80">Nota Supervisión:</strong> {req.review_note}
                        </div>
                      {/if}

                      <div class="flex flex-wrap items-center justify-end gap-1.5 pt-1">
                        <button
                          type="button"
                          onclick={() => void store.openOutsideRequestOrderDetail(req)}
                          class={`px-3 py-1.5 rounded-lg border text-xs font-semibold cursor-pointer ${
                            appSession.isDarkMode ? 'bg-slate-800 hover:bg-slate-700 text-slate-200 border-slate-700' : 'bg-white hover:bg-slate-100 text-slate-700 border-slate-300'
                          }`}
                        >
                          Ver OT
                        </button>
                        {#if req.status === 'PENDING' && appSession.canMoveOutOfEnse}
                          <button
                            type="button"
                            onclick={() => store.openOutsideReviewModal('APPROVE', [req.id], `OT #${req.customer_code} (${req.customer_name || 'Sin nombre'})`)}
                            class="px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-white text-xs font-bold cursor-pointer"
                          >
                            Aprobar
                          </button>
                          <button
                            type="button"
                            onclick={() => store.openOutsideReviewModal('REJECT', [req.id], `OT #${req.customer_code} (${req.customer_name || 'Sin nombre'})`)}
                            class="px-3 py-1.5 rounded-lg bg-rose-600 hover:bg-rose-500 text-white text-xs font-bold cursor-pointer"
                          >
                            Rechazar
                          </button>
                        {:else if req.status === 'PENDING' && req.requested_by_user_id === appSession.currentUser?.id}
                          <button
                            type="button"
                            onclick={() => void store.handleCancelOutsideRequest(req)}
                            disabled={store.cancellingOutsideRequestId === req.id}
                            class="px-3 py-1.5 rounded-lg border border-slate-600 text-slate-300 text-xs font-semibold cursor-pointer disabled:opacity-50"
                          >
                            {store.cancellingOutsideRequestId === req.id ? 'Cancelando...' : 'Retirar'}
                          </button>
                        {/if}
                        {#if isUnseenDecision}
                          <button
                            type="button"
                            onclick={() => void store.handleAcknowledgeOutsideDecisions([req.id])}
                            class="px-3 py-1.5 rounded-lg bg-sky-600 text-white text-xs font-bold cursor-pointer"
                          >
                            Entendido
                          </button>
                        {/if}
                      </div>
                    </div>
                  {/each}
                </div>

                <!-- Tabla escritorio (>= md) -->
                <div class={`hidden md:block overflow-x-auto rounded-xl border ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
                  <table class="w-full text-left text-xs border-collapse">
                    <thead>
                      <tr class={`border-b text-[10px] font-bold uppercase tracking-wider ${
                        appSession.isDarkMode ? 'bg-[#060a14] text-slate-400 border-slate-800' : 'bg-slate-100 text-slate-600 border-slate-200'
                      }`}>
                        {#if appSession.canMoveOutOfEnse}
                          <th class="py-2.5 px-3 w-9 text-center">
                            <input
                              type="checkbox"
                              checked={pendingInView.length > 0 && pendingInView.every(r => store.selectedOutsideRequestIds.has(r.id))}
                              disabled={pendingInView.length === 0}
                              onchange={store.toggleSelectAllPendingOutsideRequests}
                              class="rounded accent-[#0080FF] cursor-pointer"
                              title="Seleccionar todas las pendientes visibles"
                            />
                          </th>
                        {/if}
                        <th class="py-2.5 px-3">Orden de Trabajo</th>
                        <th class="py-2.5 px-3">Solicitante y Motivo</th>
                        <th class="py-2.5 px-3">Estado y Resolución</th>
                        <th class="py-2.5 px-3 text-right">Acciones</th>
                      </tr>
                    </thead>
                    <tbody class={`divide-y ${appSession.isDarkMode ? 'divide-slate-800/70' : 'divide-slate-200'}`}>
                      {#each store.outsideEnseRequestsData.requests as req (req.id)}
                        {@const isUnseenDecision = req.requested_by_user_id === appSession.currentUser?.id && !req.requester_seen_at && (req.status === 'APPROVED' || req.status === 'REJECTED')}
                        <tr class={`transition-colors ${
                          isUnseenDecision
                            ? (appSession.isDarkMode ? 'bg-amber-500/5 hover:bg-amber-500/10' : 'bg-amber-50/70 hover:bg-amber-50')
                            : (appSession.isDarkMode ? 'hover:bg-slate-800/35' : 'hover:bg-slate-50')
                        }`}>
                          {#if appSession.canMoveOutOfEnse}
                            <td class="py-3 px-3 text-center align-top">
                              {#if req.status === 'PENDING'}
                                <input
                                  type="checkbox"
                                  checked={store.selectedOutsideRequestIds.has(req.id)}
                                  onchange={() => store.toggleOutsideRequestSelection(req.id)}
                                  class="rounded accent-[#0080FF] cursor-pointer mt-0.5"
                                />
                              {/if}
                            </td>
                          {/if}
                          <td class="py-3 px-3 align-top min-w-[230px]">
                            <div class="flex flex-wrap items-center gap-1.5">
                              <span class="font-mono font-bold text-[#0080FF]">#{req.customer_code}</span>
                              {#if req.sequential}
                                <span class={`font-mono text-[10px] px-1.5 py-0.2 rounded border ${
                                  appSession.isDarkMode ? 'bg-slate-800 text-slate-300 border-slate-700' : 'bg-slate-100 text-slate-700 border-slate-200'
                                }`}>
                                  Ticket: {req.sequential}
                                </span>
                              {/if}
                              {#if req.source_system}
                                <span data-system-badge="true" class={`px-2 py-0.5 rounded-full text-[10px] font-semibold uppercase tracking-wide whitespace-nowrap ${getSystemBadgeClass(req.source_system, appSession.isDarkMode)}`}>
                                  {req.source_system}
                                </span>
                              {/if}
                            </div>
                            <div class={`font-semibold mt-0.5 ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-800'}`}>
                              {req.customer_name || 'Sin nombre'}
                            </div>
                            <div class="text-[11px] text-slate-400 mt-0.5">
                              {req.base_name || 'Sin base'} • {req.colonia || req.sector || 'Sin colonia'} • <span class="font-semibold">{req.order_type}</span>
                            </div>
                            <div class="text-[10px] text-slate-500 mt-0.5">
                              Cuadro actual: <strong class="font-mono">{req.is_excluded_from_ense ? 'FUERA DE ÁREA' : req.resolved_tab}</strong>
                              {#if req.scheduled_technician_name}
                                • Técnico: {formatShortName(req.scheduled_technician_name)}
                              {/if}
                            </div>
                          </td>

                          <td class="py-3 px-3 align-top min-w-[240px] max-w-md">
                            <div class="flex flex-wrap items-center gap-1.5 text-[11px]">
                              <span class={`font-bold ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>{req.requested_by_name}</span>
                              <span class="font-mono text-[10px] text-slate-400">@{req.requested_by_username}</span>
                              {#if req.requested_by_role_name}
                                <span class={`text-[9px] px-1.5 py-0.2 rounded ${appSession.isDarkMode ? 'bg-slate-800 text-slate-400' : 'bg-slate-100 text-slate-600'}`}>
                                  {req.requested_by_role_name}
                                </span>
                              {/if}
                            </div>
                            <div class="text-[10px] text-slate-400 mt-0.5 font-mono">
                              Enviada: {formatSweepDate(req.created_at, true)}
                            </div>
                            <div class={`mt-1.5 p-2 rounded-lg border text-[11px] leading-snug ${
                              appSession.isDarkMode ? 'bg-[#060a14] border-slate-800 text-slate-200' : 'bg-slate-50 border-slate-200 text-slate-700'
                            }`}>
                              <span class="text-slate-400 font-semibold">Motivo:</span> {req.request_reason}
                            </div>
                          </td>

                          <td class="py-3 px-3 align-top min-w-[210px]">
                            <div class="flex flex-wrap items-center gap-1.5">
                              {#if req.status === 'PENDING'}
                                <span class="px-2 py-0.5 rounded-full text-[10px] font-bold bg-amber-500/15 text-amber-500 border border-amber-500/35">
                                  Pendiente de Aprobación
                                </span>
                              {:else if req.status === 'APPROVED'}
                                <span class="px-2 py-0.5 rounded-full text-[10px] font-bold bg-emerald-500/15 text-emerald-500 border border-emerald-500/35">
                                  Aprobada → Fuera de Área
                                </span>
                              {:else if req.status === 'REJECTED'}
                                <span class="px-2 py-0.5 rounded-full text-[10px] font-bold bg-rose-500/15 text-rose-500 border border-rose-500/35">
                                  Rechazada → Sigue en Cuadro
                                </span>
                              {:else}
                                <span class="px-2 py-0.5 rounded-full text-[10px] font-bold bg-slate-500/15 text-slate-400 border border-slate-500/30">
                                  Cancelada
                                </span>
                              {/if}

                              {#if isUnseenDecision}
                                <span class="px-1.5 py-0.2 rounded text-[9px] font-black uppercase bg-sky-500 text-white">
                                  Nueva
                                </span>
                              {/if}
                            </div>

                            {#if req.reviewed_at}
                              <div class="text-[10px] text-slate-400 mt-1">
                                Por <strong class={appSession.isDarkMode ? 'text-slate-200' : 'text-slate-700'}>{req.reviewed_by_name || 'Supervisión'}</strong> • <span class="font-mono">{formatSweepDate(req.reviewed_at, true)}</span>
                              </div>
                            {/if}
                            {#if req.review_note}
                              <div class={`mt-1.5 p-2 rounded-lg border text-[11px] leading-snug ${
                                req.status === 'REJECTED'
                                  ? (appSession.isDarkMode ? 'bg-rose-950/30 border-rose-500/30 text-rose-200' : 'bg-rose-50 border-rose-200 text-rose-800')
                                  : (appSession.isDarkMode ? 'bg-emerald-950/20 border-emerald-500/30 text-emerald-200' : 'bg-emerald-50 border-emerald-200 text-emerald-800')
                              }`}>
                                <strong class="opacity-80">Nota Supervisión:</strong> {req.review_note}
                              </div>
                            {/if}
                          </td>

                          <td class="py-3 px-3 align-top text-right whitespace-nowrap">
                            <div class="inline-flex flex-wrap items-center justify-end gap-1.5">
                              <button
                                type="button"
                                onclick={() => void store.openOutsideRequestOrderDetail(req)}
                                class={`px-2.5 py-1 rounded-lg border text-[11px] font-semibold transition cursor-pointer ${
                                  appSession.isDarkMode
                                    ? 'bg-slate-800 hover:bg-slate-700 text-slate-200 border-slate-700'
                                    : 'bg-white hover:bg-slate-100 text-slate-700 border-slate-300'
                                }`}
                              >
                                Ver OT
                              </button>

                              {#if req.status === 'PENDING' && appSession.canMoveOutOfEnse}
                                <button
                                  type="button"
                                  onclick={() => store.openOutsideReviewModal('APPROVE', [req.id], `OT #${req.customer_code} (${req.customer_name || 'Sin nombre'})`)}
                                  class="px-2.5 py-1 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-white text-[11px] font-bold transition cursor-pointer shadow-xs"
                                >
                                  Aprobar
                                </button>
                                <button
                                  type="button"
                                  onclick={() => store.openOutsideReviewModal('REJECT', [req.id], `OT #${req.customer_code} (${req.customer_name || 'Sin nombre'})`)}
                                  class="px-2.5 py-1 rounded-lg bg-rose-600 hover:bg-rose-500 text-white text-[11px] font-bold transition cursor-pointer shadow-xs"
                                >
                                  Rechazar
                                </button>
                              {:else if req.status === 'PENDING' && req.requested_by_user_id === appSession.currentUser?.id}
                                <button
                                  type="button"
                                  onclick={() => void store.handleCancelOutsideRequest(req)}
                                  disabled={store.cancellingOutsideRequestId === req.id}
                                  class="px-2.5 py-1 rounded-lg border border-slate-600 hover:bg-slate-700/60 text-slate-300 text-[11px] font-semibold transition cursor-pointer disabled:opacity-50"
                                >
                                  {store.cancellingOutsideRequestId === req.id ? 'Cancelando...' : 'Retirar'}
                                </button>
                              {/if}

                              {#if isUnseenDecision}
                                <button
                                  type="button"
                                  onclick={() => void store.handleAcknowledgeOutsideDecisions([req.id])}
                                  class="px-2.5 py-1 rounded-lg bg-sky-600 hover:bg-sky-500 text-white text-[11px] font-bold transition cursor-pointer"
                                >
                                  Entendido
                                </button>
                              {/if}
                            </div>
                          </td>
                        </tr>
                      {/each}
                    </tbody>
                  </table>
                </div>
              {/if}
            </div>
          {/if}
        </div>

        {#if store.isImportPreviewModalOpen && store.importPreviewData}
          <LazyView
            chunkKey="import-preview-modal"
            loader={loadImportPreviewModal}
            label="vista previa de importación"
            isDarkMode={appSession.isDarkMode}
            sessionGeneration={appSession.sessionGeneration}
            componentProps={{}}
          />
        {/if}
