<script lang="ts">
  import {
    BRAND_LOGO_MAX_BYTES,
    DEFAULT_ORDEXA_FALLBACK_ICON,
    REQUIRED_BRAND_LOGO_DIM,
    formatLogoBytes,
    prepareBrandLogoUpload,
    type PreparedBrandLogoUpload,
  } from '../brandingUtils';
  import { formatDateTimeExact } from '../dateFormat';
  import { appSession } from '../state/appSession.svelte';
  import { catalogsStore } from '../state/catalogsStore.svelte';

  let logoName = $state<string>('');
  let activateNow = $state<boolean>(true);
  let preparedUpload = $state<PreparedBrandLogoUpload | null>(null);
  let validationError = $state<string | null>(null);
  let isPreparingFile = $state<boolean>(false);
  let isDragging = $state<boolean>(false);
  let fileInputEl: HTMLInputElement | null = $state(null);

  let gallery = $derived(catalogsStore.brandLogosGallery);
  let logos = $derived(gallery?.logos ?? []);
  let maxSavedLogos = $derived(gallery?.max_saved_logos ?? 20);
  let maxSizeBytes = $derived(gallery?.max_size_bytes ?? BRAND_LOGO_MAX_BYTES);
  let requiredDim = $derived(gallery?.required_width_px ?? REQUIRED_BRAND_LOGO_DIM);
  let canManage = $derived(appSession.canManageGovernance);

  let cardBg = $derived(
    appSession.isDarkMode
      ? 'bg-[#0d1424] border-slate-800/80'
      : 'bg-white border-slate-200'
  );
  let mutedPanelBg = $derived(
    appSession.isDarkMode
      ? 'bg-slate-900/60 border-slate-800'
      : 'bg-slate-50 border-slate-200/80'
  );
  let inputClass = $derived(
    appSession.isDarkMode
      ? 'bg-[#060a14] border-slate-700 text-white placeholder-slate-500 focus:border-[#0080FF]'
      : 'bg-white border-slate-300 text-slate-900 placeholder-slate-400 focus:border-[#0080FF]'
  );

  function deriveDefaultName(fileName: string): string {
    const stem = fileName.replace(/\.png$/i, '').replace(/[_-]+/g, ' ').trim();
    return (stem || 'Logo Personalizado').slice(0, 80);
  }

  function clearPendingUpload(): void {
    preparedUpload = null;
    validationError = null;
    if (fileInputEl) {
      fileInputEl.value = '';
    }
  }

  async function processCandidateFile(file: File | null | undefined): Promise<void> {
    if (!file) return;
    validationError = null;
    preparedUpload = null;
    isPreparingFile = true;
    try {
      const prepared = await prepareBrandLogoUpload(file);
      preparedUpload = prepared;
      if (!logoName.trim()) {
        logoName = deriveDefaultName(file.name);
      }
    } catch (err: any) {
      validationError = err?.message || 'El archivo seleccionado no cumple el formato PNG 512 × 512 px.';
    } finally {
      isPreparingFile = false;
    }
  }

  function handleFileInputChange(e: Event): void {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    void processCandidateFile(file);
  }

  function handleDrop(e: DragEvent): void {
    e.preventDefault();
    isDragging = false;
    if (!canManage) return;
    const file = e.dataTransfer?.files?.[0];
    void processCandidateFile(file);
  }

  async function handleSubmitUpload(e: SubmitEvent): Promise<void> {
    e.preventDefault();
    if (!canManage || !preparedUpload || catalogsStore.isUploadingBrandLogo) return;
    const cleanName = logoName.trim() || deriveDefaultName(preparedUpload.file.name);
    if (cleanName.length < 2) {
      validationError = 'Ingresa un nombre descriptivo de al menos 2 caracteres.';
      return;
    }
    const ok = await catalogsStore.handleUploadBrandLogo({
      name: cleanName.slice(0, 80),
      activateNow,
      file: preparedUpload.file,
      icon192Blob: preparedUpload.icon192Blob,
      iconMaskable512Blob: preparedUpload.iconMaskable512Blob,
    });
    if (ok) {
      logoName = '';
      activateNow = true;
      clearPendingUpload();
    }
  }

  function handleCornerPreviewError(e: Event): void {
    const img = e.currentTarget as HTMLImageElement;
    if (!img.src.includes(DEFAULT_ORDEXA_FALLBACK_ICON)) {
      img.src = DEFAULT_ORDEXA_FALLBACK_ICON;
    }
  }
</script>

<div class="space-y-6" data-testid="branding-governance-panel">
  <!-- PANEL SUPERIOR: IDENTIDAD ACTIVA Y VISTA PREVIA EN VIVO -->
  <div class={`border rounded-xl p-5 shadow-sm transition-colors duration-200 ${cardBg}`}>
    <div class="flex flex-wrap items-start justify-between gap-4 pb-4 border-b border-slate-700/30">
      <div>
        <div class="flex items-center gap-2">
          <h3 class={`text-sm font-bold tracking-tight ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
            Marca y Logos de {appSession.brandAppName}
          </h3>
          <span class={`text-[10px] font-bold uppercase tracking-wider px-2 py-0.5 rounded-full border ${
            appSession.hasCustomBrandLogo
              ? appSession.isDarkMode
                ? 'bg-emerald-500/15 text-emerald-300 border-emerald-500/30'
                : 'bg-emerald-50 text-emerald-700 border-emerald-200'
              : appSession.isDarkMode
                ? 'bg-sky-500/15 text-sky-300 border-sky-500/30'
                : 'bg-sky-50 text-sky-700 border-sky-200'
          }`}>
            {appSession.hasCustomBrandLogo ? 'Logo Personalizado Activo' : 'Predeterminado ORDEXA'}
          </span>
        </div>
        <p class={`text-xs mt-1 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
          La aplicación conserva el nombre comercial <strong>{appSession.brandAppName}</strong> ({appSession.brandSubtitle}).
          El logotipo marcado como <strong>Activo</strong> se aplica automáticamente en todos los temas: esquina del panel y login,
          ícono de pestaña del navegador y barra de tareas al instalar como PWA.
        </p>
      </div>

      <div class="flex items-center gap-2">
        <button
          type="button"
          onclick={() => void catalogsStore.loadBrandLogos()}
          disabled={catalogsStore.brandLogosLoading}
          class={`px-3 py-1.5 rounded-lg border text-xs font-semibold transition-colors cursor-pointer disabled:opacity-50 ${
            appSession.isDarkMode
              ? 'border-slate-700 text-slate-300 hover:bg-slate-800'
              : 'border-slate-300 text-slate-700 hover:bg-slate-100'
          }`}
        >
          {catalogsStore.brandLogosLoading ? 'Actualizando...' : 'Actualizar'}
        </button>

        {#if appSession.hasCustomBrandLogo && canManage}
          <button
            type="button"
            data-testid="brand-logo-restore-default-btn"
            onclick={() => void catalogsStore.handleDeactivateBrandLogos()}
            disabled={catalogsStore.brandLogoActionId !== null}
            class="px-3 py-1.5 rounded-lg bg-slate-700 hover:bg-slate-600 text-white text-xs font-semibold transition-colors cursor-pointer disabled:opacity-50"
          >
            {catalogsStore.brandLogoActionId === 'default'
              ? 'Restaurando...'
              : 'Restaurar predeterminado ORDEXA'}
          </button>
        {/if}
      </div>
    </div>

    <!-- SUPERFICIES EN VIVO -->
    <div class="grid grid-cols-1 md:grid-cols-3 gap-4 mt-4">
      <!-- Superficie 1: Esquina del programa -->
      <div class={`rounded-xl border p-4 ${mutedPanelBg}`}>
        <div class={`text-[10px] font-bold uppercase tracking-wider mb-2.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
          1. Esquina del Panel y Acceso
        </div>
        <div class={`flex items-center gap-2.5 px-3 py-2.5 rounded-lg border ${
          appSession.isDarkMode ? 'bg-[#030712] border-slate-800' : 'bg-white border-slate-200'
        }`}>
          <img
            src={appSession.cornerLogoUrl}
            alt={appSession.brandAppName}
            onerror={handleCornerPreviewError}
            class="w-8 h-8 object-contain rounded-md shrink-0"
          />
          <div class="min-w-0">
            <div class={`text-sm font-black tracking-tight leading-tight ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
              {appSession.brandAppName}
            </div>
            <div class={`text-[10px] font-medium truncate ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
              {appSession.brandSubtitle}
            </div>
          </div>
        </div>
      </div>

      <!-- Superficie 2: Pestaña del navegador -->
      <div class={`rounded-xl border p-4 ${mutedPanelBg}`}>
        <div class={`text-[10px] font-bold uppercase tracking-wider mb-2.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
          2. Ícono de Pestaña (Favicon)
        </div>
        <div class={`rounded-lg border px-3 py-2.5 ${
          appSession.isDarkMode ? 'bg-[#0b1120] border-slate-800' : 'bg-slate-200/70 border-slate-300'
        }`}>
          <div class={`inline-flex items-center gap-2 px-2.5 py-1.5 rounded-t-md border max-w-full ${
            appSession.isDarkMode ? 'bg-[#030712] border-slate-700 text-slate-200' : 'bg-white border-slate-300 text-slate-800'
          }`}>
            <img
              src={appSession.tabIconUrl}
              alt="Favicon activo"
              onerror={handleCornerPreviewError}
              class="w-4 h-4 object-contain shrink-0"
            />
            <span class="text-[11px] font-semibold truncate">{appSession.activeThemeMeta.tabTitle}</span>
          </div>
        </div>
      </div>

      <!-- Superficie 3: Barra de tareas / PWA -->
      <div class={`rounded-xl border p-4 ${mutedPanelBg}`}>
        <div class={`text-[10px] font-bold uppercase tracking-wider mb-2.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
          3. Barra de Tareas / App PWA
        </div>
        <div class="flex items-center gap-3">
          <div class="w-12 h-12 rounded-xl bg-[#060a14] border border-slate-700 flex items-center justify-center p-1.5 shadow-inner shrink-0">
            <img
              src={appSession.pwa192Url}
              alt="Icono PWA"
              onerror={handleCornerPreviewError}
              class="w-full h-full object-contain"
            />
          </div>
          <div class="min-w-0 text-[11px]">
            <div class={`font-bold truncate ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>
              {appSession.activeBranding?.active_logo_name || 'ORDEXA Oficial'}
            </div>
            <div class={`font-mono text-[10px] truncate ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
              192×192 · 512×512 · maskable
            </div>
            <div class={`text-[10px] truncate ${appSession.isDarkMode ? 'text-slate-500' : 'text-slate-500'}`}>
              v/{appSession.brandingVersionTag}
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>

  <!-- PANEL DE CARGA Y VALIDACIÓN ESTRICTA -->
  {#if canManage}
    <form onsubmit={handleSubmitUpload} class={`border rounded-xl p-5 shadow-sm transition-colors duration-200 ${cardBg}`}>
      <div class="flex flex-wrap items-center justify-between gap-2 mb-4">
        <div>
          <h4 class={`text-sm font-bold ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
            Subir Nuevo Logo Personalizado
          </h4>
          <p class={`text-xs mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
            Las especificaciones se validan tanto en el navegador como en el backend antes de guardar.
          </p>
        </div>

        <div class="flex flex-wrap items-center gap-2 text-[11px] font-mono">
          <span class={`px-2 py-1 rounded-md border ${appSession.isDarkMode ? 'bg-slate-900 border-slate-700 text-sky-300' : 'bg-sky-50 border-sky-200 text-sky-800'}`}>
            Formato: PNG (.png)
          </span>
          <span class={`px-2 py-1 rounded-md border ${appSession.isDarkMode ? 'bg-slate-900 border-slate-700 text-sky-300' : 'bg-sky-50 border-sky-200 text-sky-800'}`}>
            Medida exacta: {requiredDim} × {requiredDim} px
          </span>
          <span class={`px-2 py-1 rounded-md border ${appSession.isDarkMode ? 'bg-slate-900 border-slate-700 text-slate-300' : 'bg-slate-100 border-slate-300 text-slate-700'}`}>
            Máximo: {formatLogoBytes(maxSizeBytes)}
          </span>
        </div>
      </div>

      <div class="grid grid-cols-1 lg:grid-cols-12 gap-5 items-start">
        <!-- Controles izquierda -->
        <div class="lg:col-span-7 space-y-4">
          <div>
            <label
              for="brand-logo-name-input"
              class={`block text-xs font-semibold mb-1.5 ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}
            >
              Nombre identificador del logo
            </label>
            <input
              id="brand-logo-name-input"
              data-testid="brand-logo-name-input"
              type="text"
              maxlength="80"
              bind:value={logoName}
              placeholder="Ej. Logo Corporativo ORDEXA 2026"
              class={`w-full px-3.5 py-2 rounded-lg border text-xs outline-none transition-colors ${inputClass}`}
            />
          </div>

          <div
            role="region"
            aria-label="Zona para cargar archivo PNG de 512 por 512 píxeles"
            ondragover={(e) => { e.preventDefault(); isDragging = true; }}
            ondragleave={() => { isDragging = false; }}
            ondrop={handleDrop}
            class={`rounded-xl border-2 border-dashed p-5 text-center transition-colors ${
              isDragging
                ? 'border-[#0080FF] bg-[#0080FF]/10'
                : appSession.isDarkMode
                  ? 'border-slate-700 bg-slate-900/40 hover:border-slate-600'
                  : 'border-slate-300 bg-slate-50/80 hover:border-slate-400'
            }`}
          >
            <input
              bind:this={fileInputEl}
              id="brand-logo-file-input"
              data-testid="brand-logo-file-input"
              type="file"
              accept=".png,image/png"
              onchange={handleFileInputChange}
              class="sr-only"
            />
            <div class="flex flex-col items-center gap-2">
              <svg class="w-8 h-8 text-[#0080FF]" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="1.8" d="M4 16v1a3 3 0 003 3h10a3 3 0 003-3v-1m-4-8l-4-4m0 0L8 8m4-4v12" />
              </svg>
              <div class={`text-xs font-semibold ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>
                Arrastra tu imagen PNG de {requiredDim} × {requiredDim} px aquí o
                <label for="brand-logo-file-input" class="text-[#0080FF] hover:underline cursor-pointer font-bold">
                  selecciona un archivo
                </label>
              </div>
              <div class={`text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                Se recomienda fondo transparente para adaptarse correctamente al tema claro, oscuro y barra PWA.
              </div>
            </div>
          </div>

          {#if validationError}
            <div
              data-testid="brand-logo-validation-error"
              class={`rounded-lg border px-3.5 py-2.5 text-xs font-medium flex items-start gap-2 ${
                appSession.isDarkMode
                  ? 'bg-red-950/50 border-red-700/60 text-red-200'
                  : 'bg-red-50 border-red-200 text-red-700'
              }`}
            >
              <svg class="w-4 h-4 shrink-0 mt-0.5 text-red-500" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 8v4m0 4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z" />
              </svg>
              <span>{validationError}</span>
            </div>
          {/if}

          <label class="flex items-center gap-2.5 cursor-pointer select-none">
            <input
              data-testid="brand-logo-activate-checkbox"
              type="checkbox"
              bind:checked={activateNow}
              class="w-4 h-4 rounded border-slate-500 text-[#0080FF] focus:ring-[#0080FF]"
            />
            <span class={`text-xs font-medium ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>
              Establecer inmediatamente como logo <strong>Activo</strong> al guardar
            </span>
          </label>
        </div>

        <!-- Previsualización derecha -->
        <div class={`lg:col-span-5 rounded-xl border p-4 ${mutedPanelBg}`}>
          <div class={`text-[11px] font-bold uppercase tracking-wider mb-3 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
            Validación y Previsualización previa
          </div>

          {#if isPreparingFile}
            <div class="py-10 text-center text-xs text-slate-400">
              Validando firma PNG y generando miniaturas 192×192 / maskable...
            </div>
          {:else if preparedUpload}
            <div class="flex items-center gap-4">
              <div class="w-20 h-20 rounded-xl border border-slate-700/60 bg-[linear-gradient(45deg,#1e293b_25%,transparent_25%),linear-gradient(-45deg,#1e293b_25%,transparent_25%),linear-gradient(45deg,transparent_75%,#1e293b_75%),linear-gradient(-45deg,transparent_75%,#1e293b_75%)] bg-[length:12px_12px] bg-[position:0_0,0_6px,6px_-6px,-6px_0] bg-slate-900 p-1.5 flex items-center justify-center shrink-0">
                <img
                  src={preparedUpload.previewDataUrl}
                  alt="Vista previa PNG 512x512"
                  class="w-full h-full object-contain"
                />
              </div>
              <div class="min-w-0 space-y-1 text-xs">
                <div class="inline-flex items-center gap-1.5 text-emerald-500 font-bold text-[11px]">
                  <span>✓ PNG válido ({preparedUpload.width} × {preparedUpload.height} px)</span>
                </div>
                <div class={`truncate ${appSession.isDarkMode ? 'text-slate-300' : 'text-slate-700'}`}>
                  Archivo: <span class="font-mono">{preparedUpload.file.name}</span>
                </div>
                <div class={`font-mono text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                  Peso: {formatLogoBytes(preparedUpload.file.size)}
                </div>
                <div class={`text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                  Variantes PWA listas: {preparedUpload.icon192Blob ? '192×192' : 'fallback'} y {preparedUpload.iconMaskable512Blob ? 'maskable 512×512' : 'fallback'}
                </div>
              </div>
            </div>

            <div class="mt-4 flex flex-wrap items-center gap-2">
              <button
                type="submit"
                data-testid="brand-logo-upload-btn"
                disabled={catalogsStore.isUploadingBrandLogo}
                class="flex-1 px-4 py-2 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] text-white text-xs font-bold transition-colors cursor-pointer disabled:opacity-50"
              >
                {catalogsStore.isUploadingBrandLogo
                  ? 'Guardando logo...'
                  : activateNow
                    ? 'Guardar y Activar Logo'
                    : 'Guardar en Galería'}
              </button>
              <button
                type="button"
                onclick={clearPendingUpload}
                disabled={catalogsStore.isUploadingBrandLogo}
                class={`px-3 py-2 rounded-lg border text-xs font-semibold cursor-pointer ${
                  appSession.isDarkMode
                    ? 'border-slate-700 text-slate-300 hover:bg-slate-800'
                    : 'border-slate-300 text-slate-700 hover:bg-slate-100'
                }`}
              >
                Limpiar
              </button>
            </div>
          {:else}
            <div class={`py-8 text-center text-xs ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
              Selecciona un archivo <span class="font-mono font-semibold">.png</span> de exactamente
              <span class="font-mono font-semibold">{requiredDim} × {requiredDim} px</span> para previsualizarlo y subirlo.
            </div>
          {/if}
        </div>
      </div>
    </form>
  {/if}

  <!-- GALERÍA DE LOGOS GUARDADOS -->
  <div class={`border rounded-xl p-5 shadow-sm transition-colors duration-200 ${cardBg}`}>
    <div class="flex flex-wrap items-center justify-between gap-2 mb-4">
      <div>
        <h4 class={`text-sm font-bold ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
          Galería de Logos Disponibles ({logos.length} personalizados / máx. {maxSavedLogos})
        </h4>
        <p class={`text-xs mt-0.5 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
          Solo un logotipo puede permanecer activo a la vez. Puedes alternar entre el oficial de ORDEXA y cualquiera de tus diseños guardados.
        </p>
      </div>
    </div>

    <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-4">
      <!-- Tarjeta fija del logo predeterminado de ORDEXA -->
      <div
        data-testid="brand-logo-default-card"
        class={`rounded-xl border p-4 flex flex-col justify-between gap-3 transition-all ${
          !appSession.hasCustomBrandLogo
            ? appSession.isDarkMode
              ? 'border-[#0080FF] bg-[#0080FF]/10 ring-1 ring-[#0080FF]/40'
              : 'border-[#0080FF] bg-blue-50/70 ring-1 ring-[#0080FF]/30'
            : mutedPanelBg
        }`}
      >
        <div class="flex items-start gap-3">
          <div class="w-16 h-16 rounded-xl bg-[#060a14] border border-slate-700 p-2 flex items-center justify-center shrink-0">
            <img src={DEFAULT_ORDEXA_FALLBACK_ICON} alt="Logo predeterminado ORDEXA" class="w-full h-full object-contain" />
          </div>
          <div class="min-w-0 flex-1">
            <div class="flex items-center justify-between gap-2">
              <span class={`text-xs font-bold truncate ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                ORDEXA Oficial
              </span>
              {#if !appSession.hasCustomBrandLogo}
                <span class="px-2 py-0.5 rounded-full text-[10px] font-bold bg-emerald-500/20 text-emerald-500 border border-emerald-500/30 shrink-0">
                  Activo
                </span>
              {/if}
            </div>
            <div class={`text-[11px] mt-1 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
              Icono integrado de sistema · by JANTRAR
            </div>
            <div class={`text-[10px] font-mono mt-1 ${appSession.isDarkMode ? 'text-slate-500' : 'text-slate-500'}`}>
              512 × 512 px · Predeterminado
            </div>
          </div>
        </div>

        <div class="flex items-center justify-end gap-2 pt-2 border-t border-slate-700/20">
          {#if !appSession.hasCustomBrandLogo}
            <span class={`text-[11px] font-semibold ${appSession.isDarkMode ? 'text-emerald-400' : 'text-emerald-700'}`}>
              En uso actualmente
            </span>
          {:else if canManage}
            <button
              type="button"
              onclick={() => void catalogsStore.handleDeactivateBrandLogos()}
              disabled={catalogsStore.brandLogoActionId !== null}
              class="px-3 py-1.5 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] text-white text-xs font-bold transition-colors cursor-pointer disabled:opacity-50"
            >
              {catalogsStore.brandLogoActionId === 'default' ? 'Activando...' : 'Activar Oficial'}
            </button>
          {:else}
            <span class="text-[11px] text-slate-500">Solo lectura</span>
          {/if}
        </div>
      </div>

      <!-- Tarjetas de logos personalizados subidos -->
      {#each logos as logo (logo.id)}
        {@const dt = formatDateTimeExact(logo.created_at)}
        <div
          data-testid={`brand-logo-card-${logo.id}`}
          class={`rounded-xl border p-4 flex flex-col justify-between gap-3 transition-all ${
            logo.is_active
              ? appSession.isDarkMode
                ? 'border-emerald-500 bg-emerald-500/10 ring-1 ring-emerald-500/40'
                : 'border-emerald-500 bg-emerald-50/70 ring-1 ring-emerald-500/30'
              : mutedPanelBg
          }`}
        >
          <div class="flex items-start gap-3">
            <div class="w-16 h-16 rounded-xl border border-slate-700/60 bg-[linear-gradient(45deg,#1e293b_25%,transparent_25%),linear-gradient(-45deg,#1e293b_25%,transparent_25%),linear-gradient(45deg,transparent_75%,#1e293b_75%),linear-gradient(-45deg,transparent_75%,#1e293b_75%)] bg-[length:10px_10px] bg-[position:0_0,0_5px,5px_-5px,-5px_0] bg-slate-900 p-1.5 flex items-center justify-center shrink-0">
              <img
                src={logo.preview_url}
                alt={logo.name}
                class="w-full h-full object-contain"
              />
            </div>

            <div class="min-w-0 flex-1">
              <div class="flex items-center justify-between gap-2">
                <span class={`text-xs font-bold truncate ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`} title={logo.name}>
                  {logo.name}
                </span>
                {#if logo.is_active}
                  <span class="px-2 py-0.5 rounded-full text-[10px] font-bold bg-emerald-500/20 text-emerald-500 border border-emerald-500/30 shrink-0">
                    Activo
                  </span>
                {/if}
              </div>
              <div class={`text-[10px] font-mono mt-1 ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
                {logo.width_px} × {logo.height_px} px · {formatLogoBytes(logo.file_size_bytes)}
              </div>
              <div class={`text-[10px] font-mono truncate mt-0.5 ${appSession.isDarkMode ? 'text-slate-500' : 'text-slate-500'}`}>
                SHA {logo.sha256_hex.slice(0, 12)} · {dt.date} {dt.time}
              </div>
            </div>
          </div>

          <div class="flex items-center justify-between gap-2 pt-2 border-t border-slate-700/20">
            {#if canManage}
              {#if logo.is_active}
                <button
                  type="button"
                  onclick={() => void catalogsStore.handleDeactivateBrandLogos()}
                  disabled={catalogsStore.brandLogoActionId !== null}
                  class={`px-3 py-1.5 rounded-lg border text-xs font-semibold transition-colors cursor-pointer disabled:opacity-50 ${
                    appSession.isDarkMode
                      ? 'border-slate-700 text-slate-200 hover:bg-slate-800'
                      : 'border-slate-300 text-slate-700 hover:bg-slate-100'
                  }`}
                >
                  Desactivar
                </button>
              {:else}
                <button
                  type="button"
                  data-testid={`brand-logo-activate-${logo.id}`}
                  onclick={() => void catalogsStore.handleActivateBrandLogo(logo)}
                  disabled={catalogsStore.brandLogoActionId !== null}
                  class="px-3 py-1.5 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] text-white text-xs font-bold transition-colors cursor-pointer disabled:opacity-50"
                >
                  {catalogsStore.brandLogoActionId === logo.id ? 'Activando...' : 'Activar'}
                </button>
              {/if}

              <button
                type="button"
                data-testid={`brand-logo-delete-${logo.id}`}
                onclick={() => catalogsStore.handleDeleteBrandLogo(logo)}
                disabled={catalogsStore.brandLogoActionId !== null}
                class={`px-3 py-1.5 rounded-lg border text-xs font-semibold transition-colors cursor-pointer disabled:opacity-50 ${
                  appSession.isDarkMode
                    ? 'border-red-800/70 text-red-300 hover:bg-red-950/60'
                    : 'border-red-200 text-red-600 hover:bg-red-50'
                }`}
              >
                Eliminar
              </button>
            {:else}
              <span class="text-[11px] text-slate-500">Solo lectura</span>
            {/if}
          </div>
        </div>
      {/each}
    </div>
  </div>
</div>
