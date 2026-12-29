<script lang="ts">
  import { formatIsoDate as formatDate } from '../dateFormat';
  import {
    ALL_THEME_OPTIONS,
    CHRISTMAS_SNOWFLAKES,
    FORMAL_THEMES,
    SPECIAL_THEMES,
  } from '../themeConfig';
  import { sanitizeHexColor } from '../filterUtils';
  import { alertsStore } from '../state/alertsStore.svelte';
  import { appCoordinator } from '../state/appCoordinator.svelte';
  import { appSession } from '../state/appSession.svelte';
  import { catalogsStore } from '../state/catalogsStore.svelte';
  import { importStore } from '../state/importStore.svelte';
  import { ordersStore } from '../state/ordersStore.svelte';

  interface Props {
    themeMenuRef?: HTMLDivElement | undefined;
    accountMenuRef?: HTMLDivElement | undefined;
    alertsBellRef?: HTMLDivElement | null;
  }

  let {
    themeMenuRef = $bindable<HTMLDivElement | undefined>(undefined),
    accountMenuRef = $bindable<HTMLDivElement | undefined>(undefined),
    alertsBellRef = $bindable<HTMLDivElement | null>(null),
  }: Props = $props();
</script>

    <!-- ENCABEZADO SUPERIOR -->
    <header class={`h-14 border-b px-3 sm:px-4 lg:px-6 flex items-center justify-between gap-2 flex-shrink-0 transition-colors duration-150 sticky top-0 lg:relative z-[35] ${
      appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-white border-slate-200'
    }`}>
      {#if appSession.activeThemeId === 'christmas'}
        <div class="jantrar-header-snow" aria-hidden="true">
          {#each CHRISTMAS_SNOWFLAKES as flake, idx (idx)}
            <svg
              class="jantrar-header-flake"
              style={`left:${flake.left}; width:${Math.max(8, flake.size - 2)}px; height:${Math.max(8, flake.size - 2)}px; animation-duration:${flake.duration}; animation-delay:${flake.delay};`}
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2.2"
              stroke-linecap="round"
            >
              <path d="M12 2v20M2 12h20M4.93 4.93l14.14 14.14M19.07 4.93L4.93 19.07" />
            </svg>
          {/each}
        </div>
      {:else if appSession.activeThemeId === 'dragon-ball'}
        <!-- Esferas del Dragón desvanecidas sobre la barra de título -->
        <div class="jantrar-header-snow opacity-35" aria-hidden="true">
          <svg class="w-full h-full" viewBox="0 0 1200 56" preserveAspectRatio="xMidYMid slice" fill="none">
            <defs>
              <radialGradient id="dbOrbGlow" cx="35%" cy="32%" r="70%">
                <stop offset="0%" stop-color="#FDE047" />
                <stop offset="45%" stop-color="#F97316" />
                <stop offset="100%" stop-color="#C2410C" stop-opacity="0.15" />
              </radialGradient>
            </defs>
            <!-- Esfera 1 estrella -->
            <g transform="translate(85, 28)">
              <circle r="21" fill="url(#dbOrbGlow)" stroke="#FDBA74" stroke-opacity="0.45" />
              <circle cx="0" cy="0" r="2.8" fill="#DC2626" />
            </g>
            <!-- Esfera 2 estrellas -->
            <g transform="translate(260, 18)">
              <circle r="17" fill="url(#dbOrbGlow)" stroke="#FDBA74" stroke-opacity="0.4" />
              <circle cx="-4" cy="-3" r="2.2" fill="#DC2626" />
              <circle cx="4" cy="3" r="2.2" fill="#DC2626" />
            </g>
            <!-- Esfera 3 estrellas -->
            <g transform="translate(445, 36)">
              <circle r="19" fill="url(#dbOrbGlow)" stroke="#FDBA74" stroke-opacity="0.42" />
              <circle cx="0" cy="-5" r="2.2" fill="#DC2626" />
              <circle cx="-5" cy="4" r="2.2" fill="#DC2626" />
              <circle cx="5" cy="4" r="2.2" fill="#DC2626" />
            </g>
            <!-- Esfera 4 estrellas (icónica) -->
            <g transform="translate(640, 26)">
              <circle r="23" fill="url(#dbOrbGlow)" stroke="#FDE047" stroke-opacity="0.55" />
              <circle cx="-5" cy="-5" r="2.5" fill="#DC2626" />
              <circle cx="5" cy="-5" r="2.5" fill="#DC2626" />
              <circle cx="-5" cy="5" r="2.5" fill="#DC2626" />
              <circle cx="5" cy="5" r="2.5" fill="#DC2626" />
            </g>
            <!-- Esfera 5 estrellas -->
            <g transform="translate(835, 34)">
              <circle r="18" fill="url(#dbOrbGlow)" stroke="#FDBA74" stroke-opacity="0.42" />
              <circle cx="-5" cy="-4" r="2" fill="#DC2626" />
              <circle cx="5" cy="-4" r="2" fill="#DC2626" />
              <circle cx="0" cy="0" r="2" fill="#DC2626" />
              <circle cx="-5" cy="5" r="2" fill="#DC2626" />
              <circle cx="5" cy="5" r="2" fill="#DC2626" />
            </g>
            <!-- Esfera 6 estrellas -->
            <g transform="translate(1010, 19)">
              <circle r="16" fill="url(#dbOrbGlow)" stroke="#FDBA74" stroke-opacity="0.38" />
              <circle cx="-5" cy="-4" r="1.9" fill="#DC2626" />
              <circle cx="0" cy="-5" r="1.9" fill="#DC2626" />
              <circle cx="5" cy="-4" r="1.9" fill="#DC2626" />
              <circle cx="-5" cy="4" r="1.9" fill="#DC2626" />
              <circle cx="0" cy="5" r="1.9" fill="#DC2626" />
              <circle cx="5" cy="4" r="1.9" fill="#DC2626" />
            </g>
            <!-- Esfera 7 estrellas -->
            <g transform="translate(1145, 32)">
              <circle r="20" fill="url(#dbOrbGlow)" stroke="#FDBA74" stroke-opacity="0.45" />
              <circle cx="0" cy="-6" r="1.9" fill="#DC2626" />
              <circle cx="-5.5" cy="-2" r="1.9" fill="#DC2626" />
              <circle cx="5.5" cy="-2" r="1.9" fill="#DC2626" />
              <circle cx="0" cy="0.5" r="1.9" fill="#DC2626" />
              <circle cx="-5" cy="5" r="1.9" fill="#DC2626" />
              <circle cx="5" cy="5" r="1.9" fill="#DC2626" />
              <circle cx="0" cy="7.5" r="1.9" fill="#DC2626" />
            </g>
          </svg>
        </div>
      {:else if appSession.activeThemeId === 'gears-eday'}
        <!-- Efecto de quiebre / grietas carmesí en la barra de título Gears of War: E-Day -->
        <div class="jantrar-header-snow opacity-75" aria-hidden="true">
          <svg class="w-full h-full" viewBox="0 0 1200 56" preserveAspectRatio="xMidYMid slice" fill="none">
            <defs>
              <radialGradient id="gearsEmberCore" cx="50%" cy="50%" r="50%">
                <stop offset="0%" stop-color="#FF1E1E" stop-opacity="0.45" />
                <stop offset="55%" stop-color="#990B0F" stop-opacity="0.18" />
                <stop offset="100%" stop-color="#090607" stop-opacity="0" />
              </radialGradient>
            </defs>
            <!-- Resplandor E-Hole detrás del sector central -->
            <ellipse cx="670" cy="28" rx="140" ry="42" fill="url(#gearsEmberCore)" />
            <!-- Doble franja vial desgastada sutil -->
            <path d="M35 0 L155 56 M52 0 L172 56" stroke="#A16207" stroke-width="2" stroke-opacity="0.22" />
            <!-- Red de grietas rojas irradiando fractura -->
            <path d="M520 56 L585 34 L635 42 L685 18 L735 28 L795 4 L860 16" stroke="#7F0909" stroke-width="3" stroke-opacity="0.7" />
            <path d="M520 56 L585 34 L635 42 L685 18 L735 28 L795 4 L860 16" stroke="#FF2424" stroke-width="1.2" stroke-opacity="0.9" />
            <path d="M685 18 L660 0 M685 18 L715 56 M735 28 L765 56 M585 34 L555 8" stroke="#DC141C" stroke-width="1.3" stroke-opacity="0.75" />
            <path d="M240 0 L285 24 L340 16 L390 42 L455 32" stroke="#B91116" stroke-width="1.5" stroke-opacity="0.55" />
            <path d="M285 24 L268 56 M340 16 L362 0" stroke="#FF2424" stroke-width="0.9" stroke-opacity="0.65" />
            <path d="M920 56 L975 30 L1025 38 L1085 12 L1145 24 L1195 6" stroke="#DC141C" stroke-width="1.6" stroke-opacity="0.65" />
            <path d="M975 30 L955 0 M1025 38 L1045 56 M1085 12 L1110 0" stroke="#FF3B30" stroke-width="0.9" stroke-opacity="0.7" />
          </svg>
        </div>
      {:else if appSession.activeThemeId === 'smart-olt' && !appSession.isDarkMode}
        <!-- Red geométrica óptica en barra superior SmartOLT Modo Claro -->
        <div class="jantrar-header-snow opacity-45" aria-hidden="true">
          <svg class="w-full h-full" viewBox="0 0 1200 56" preserveAspectRatio="xMidYMid slice" fill="none">
            <g stroke="#60A5FA" stroke-width="0.9" stroke-opacity="0.45">
              <line x1="140" y1="8" x2="290" y2="42" />
              <line x1="290" y1="42" x2="430" y2="14" />
              <line x1="430" y1="14" x2="590" y2="48" />
              <line x1="590" y1="48" x2="735" y2="12" />
              <line x1="735" y1="12" x2="890" y2="38" />
              <line x1="890" y1="38" x2="1050" y2="10" />
              <line x1="430" y1="14" x2="735" y2="12" stroke="#93C5FD" stroke-opacity="0.35" />
              <line x1="290" y1="42" x2="590" y2="48" stroke="#93C5FD" stroke-opacity="0.3" />
            </g>
            <g fill="#FFFFFF" fill-opacity="0.72">
              <circle cx="140" cy="8" r="2" />
              <circle cx="290" cy="42" r="2.2" />
              <circle cx="430" cy="14" r="2.5" />
              <circle cx="590" cy="48" r="2" />
              <circle cx="735" cy="12" r="2.6" />
              <circle cx="890" cy="38" r="2.1" />
              <circle cx="1050" cy="10" r="2" />
            </g>
          </svg>
        </div>
      {/if}
      <div class="flex items-center gap-2 sm:gap-3 relative z-10 min-w-0 flex-1" data-header-brand="true">
        <button
          type="button"
          onclick={appSession.toggleMobileSidebar}
          data-mobile-menu-btn="true"
          aria-label="Abrir menú de navegación"
          title="Abrir menú de navegación"
          class={`lg:hidden p-2 sm:p-1.5 -ml-0.5 rounded-lg border transition-colors cursor-pointer flex-shrink-0 ${
            appSession.isDarkMode
              ? 'border-slate-700/80 bg-white/[0.05] text-slate-200 hover:bg-white/[0.12]'
              : 'border-slate-200 bg-slate-100 text-slate-700 hover:bg-slate-200/80'
          }`}
        >
          <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 6h16M4 12h16M4 18h16" />
          </svg>
        </button>
        <h1 class={`text-[13px] leading-tight font-semibold truncate ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
          {#if appSession.activeView === 'orders'} Centro de Control de Trabajo
          {:else if appSession.activeView === 'technicians'} Centro de Control · Monitoreo de Técnicos
          {:else if appSession.activeView === 'field_visibility'} Centro de Control · Visibilidad en Campo
          {:else if appSession.activeView === 'dashboard'} Dashboard Estadístico
          {:else if appSession.activeView === 'map'} Centro de Control · Mapa de Cobertura
          {:else if appSession.activeView === 'checklists'} Inspecciones y Checklists
          {:else if appSession.activeView === 'import'} Ingestión y Solicitudes
          {:else if appSession.activeView === 'catalogs'} {appSession.adminScope === 'masters' ? 'Configuraciones Admin · Catálogos Maestros' : 'Configuraciones Admin · Gobernanza e Integraciones'}
          {:else if appSession.activeView === 'logs'} Logs de Actividad del Sistema · Auditoría SmartOLT
          {:else if appSession.activeView === 'access_control'} Seguridad Modular · Niveles de Acceso y Usuarios
          {/if}
        </h1>
        <span class={`hidden sm:inline ${appSession.isDarkMode ? 'text-slate-700' : 'text-slate-300'}`}>|</span>
        <span class={`inline-block text-[11px] sm:text-xs whitespace-nowrap truncate max-w-[95px] sm:max-w-none ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
          <span class="hidden sm:inline">Base: </span><strong class="text-[#0080FF] font-semibold">
            {#if appSession.selectedBases.size === 0}
              {#if appSession.currentUser?.all_bases}
                Todas las bases
              {:else if (appSession.currentUser?.allowed_bases || []).length === 1}
                {appSession.currentUser?.allowed_bases[0].name}
              {:else}
                {(appSession.currentUser?.allowed_bases || []).length} bases asignadas
              {/if}
            {:else if appSession.selectedBases.size === 1}
              {appSession.baseFilterMode === 'exclude' ? 'Sin ' : ''}{Array.from(appSession.selectedBases)[0]}
            {:else}
              {appSession.baseFilterMode === 'include' ? '+' : '-'}{appSession.selectedBases.size} seleccionadas
            {/if}
          </strong>
        </span>
        <span class={`hidden xl:inline ${appSession.isDarkMode ? 'text-slate-700' : 'text-slate-300'}`}>|</span>
        <button
          type="button"
          onclick={appCoordinator.loadSystemHealth}
          class="hidden md:inline-flex items-center gap-1.5 text-[11px] font-medium bg-transparent border-0 p-0 cursor-pointer opacity-90 hover:opacity-100 transition-opacity whitespace-nowrap"
          title={appSession.healthLoading
            ? 'Comprobando conexión a la base de datos...'
            : appSession.health && appSession.health.database.connected
              ? 'Conectado a la base de datos (clic para comprobar)'
              : 'Sin conexión a la base de datos (clic para reintentar)'}
          aria-label={appSession.healthLoading
            ? 'Comprobando conexión a la base de datos'
            : appSession.health && appSession.health.database.connected
              ? 'Conectado a la base de datos'
              : 'Sin conexión a la base de datos'}
        >
          <span class={`w-2 h-2 rounded-full flex-shrink-0 ${
            appSession.healthLoading
              ? 'bg-sky-400'
              : appSession.health && appSession.health.database.connected
                ? 'bg-emerald-500'
                : 'bg-rose-500'
          }`}></span>
          <span class={`hidden xl:inline ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
            {appSession.healthLoading
              ? 'Comprobando conexión...'
              : appSession.health && appSession.health.database.connected
                ? 'Conectado a la base de datos'
                : 'Sin conexión a la base de datos'}
          </span>
        </button>
      </div>

      <div class="flex items-center gap-1.5 sm:gap-3 relative z-10 flex-shrink-0" data-header-actions="true">
        <!-- SELECTOR DE TEMAS Y APARIENCIA (CLARO / OSCURO / SISTEMA) -->
        <div class="relative" bind:this={themeMenuRef}>
          <button 
            type="button"
            onclick={() => {
              appSession.closeMobileSidebar();
              appSession.isThemeMenuOpen = !appSession.isThemeMenuOpen;
              if (appSession.isThemeMenuOpen) {
                appSession.isAlertsBellOpen = false;
                appSession.isAccountMenuOpen = false;
              }
            }}
            aria-expanded={appSession.isThemeMenuOpen}
            aria-haspopup="true"
            class={`flex items-center gap-1.5 px-2.5 sm:px-3 py-2 sm:py-1.5 rounded-full text-xs font-medium border border-transparent transition-colors cursor-pointer whitespace-nowrap ${
              appSession.isDarkMode ? 'bg-white/[0.06] text-slate-200 hover:bg-white/[0.12]' : 'bg-slate-100 text-slate-700 hover:bg-slate-200/80'
            }`}
            title="Configurar apariencia y temas del sistema"
          >
            {#if appSession.activeThemeId !== 'jantrar-blue'}
              <span
                class="w-2.5 h-2.5 rounded-full inline-block shrink-0 border border-white/30"
                style={appSession.activeThemeMeta.swatchStyle}
              ></span>
              <span class="hidden sm:inline">
                {appSession.activeThemeMeta.shortLabel}{appSession.activeThemeMeta.modeLock === null ? ` · ${appSession.themeMode === 'dark' ? 'Oscuro' : appSession.themeMode === 'light' ? 'Claro' : 'Auto'}` : ''}
              </span>
            {:else if appSession.themeMode === 'system'}
              <svg class="w-3.5 h-3.5 text-[#0080FF]" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9.75 17L9 20l-1 1h8l-1-1-.75-3M3 13h18M5 17h14a2 2 0 002-2V5a2 2 0 00-2-2H5a2 2 0 00-2 2v10a2 2 0 002 2z"></path></svg>
              <span class="hidden sm:inline">Sistema</span>
            {:else if appSession.themeMode === 'dark'}
              <svg class="w-3.5 h-3.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M20.354 15.354A9 9 0 018.646 3.646 9.003 9.003 0 0012 21a9.03 9.03 0 008.354-5.646z"></path></svg>
              <span class="hidden sm:inline">Oscuro</span>
            {:else}
              <svg class="w-3.5 h-3.5 text-amber-600" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 3v1m0 16v1m9-9h-1M4 12H3m15.364 6.364l-.707-.707M6.343 6.343l-.707-.707m12.728 0l-.707.707M6.343 17.657l-.707.707M16 12a4 4 0 11-8 0 4 4 0 018 0z"></path></svg>
              <span class="hidden sm:inline">Claro</span>
            {/if}
            <svg class={`w-3 h-3 opacity-60 transition-transform ${appSession.isThemeMenuOpen ? 'rotate-180' : ''}`} fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 9l-7 7-7-7"/></svg>
          </button>

          {#if appSession.isThemeMenuOpen}
            <div class={`fixed sm:absolute right-2 sm:right-0 top-14 sm:top-auto sm:mt-1.5 w-[calc(100vw-1rem)] sm:w-80 max-h-[82vh] overflow-y-auto rounded-lg border shadow-lg z-50 p-3 space-y-3 ${
              appSession.isDarkMode ? 'bg-[#0d1424] border-slate-700 text-slate-100 shadow-black/50' : 'bg-white border-slate-300 text-slate-800 shadow-slate-900/10'
            }`}>
              <div class={`flex items-center justify-between pb-2 border-b ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
                <div>
                  <div class="text-xs font-semibold">Temas y apariencia</div>
                  <div class={`text-[11px] ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                    {appSession.activeThemeMeta.label} · {appSession.isDarkMode ? 'Oscuro' : 'Claro'}
                  </div>
                </div>
                <span
                  class="text-[10px] font-mono px-1.5 py-0.5 rounded font-semibold border"
                  style={`background-color: ${appSession.activeThemeMeta.accentColor}22; border-color: ${appSession.activeThemeMeta.accentColor}55; color: ${appSession.activeThemeMeta.accentColor};`}
                >
                  {appSession.activeThemeMeta.badge}
                </span>
              </div>

              <!-- Modo Claro / Oscuro / Sistema -->
              <div>
                <div class="flex items-center justify-between mb-1.5">
                  <span class={`text-[11px] font-semibold ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                    Modo de brillo
                  </span>
                  {#if appSession.activeThemeMeta.modeLock === 'light'}
                    <span class={`text-[10px] font-medium px-1.5 py-0.5 rounded border border-amber-500/35 bg-amber-500/10 ${appSession.isDarkMode ? 'text-amber-300' : 'text-amber-700'}`}>
                      Solo claro
                    </span>
                  {:else if appSession.activeThemeMeta.modeLock === 'dark'}
                    <span class={`text-[10px] font-medium px-1.5 py-0.5 rounded border border-purple-500/35 bg-purple-500/10 ${appSession.isDarkMode ? 'text-purple-300' : 'text-purple-700'}`}>
                      Solo oscuro
                    </span>
                  {:else}
                    <span class={`text-[10px] font-medium px-1.5 py-0.5 rounded border border-emerald-500/35 bg-emerald-500/10 ${appSession.isDarkMode ? 'text-emerald-400' : 'text-emerald-700'}`}>
                      Claro / Oscuro
                    </span>
                  {/if}
                </div>
                <div class="grid grid-cols-3 gap-1.5">
                  <button
                    type="button"
                    onclick={() => appSession.setThemeMode('light')}
                    class={`px-2 py-2 rounded-md border text-[11px] font-semibold flex flex-col items-center gap-1 transition-colors cursor-pointer ${
                      appSession.activeThemeMeta.modeLock === null && appSession.themeMode === 'light'
                        ? 'border-[#0080FF] bg-[#0080FF]/12 text-[#0080FF]'
                        : appSession.isDarkMode ? 'border-slate-800 bg-[#060a14] text-slate-300 hover:border-slate-600' : 'border-slate-200 bg-slate-50 text-slate-700 hover:border-slate-300'
                    }`}
                  >
                    <svg class="w-4 h-4 text-amber-500" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 3v1m0 16v1m9-9h-1M4 12H3m15.364 6.364l-.707-.707M6.343 6.343l-.707-.707m12.728 0l-.707.707M6.343 17.657l-.707.707M16 12a4 4 0 11-8 0 4 4 0 018 0z"/></svg>
                    <span>Claro</span>
                  </button>

                  <button
                    type="button"
                    onclick={() => appSession.setThemeMode('dark')}
                    class={`px-2 py-2 rounded-md border text-[11px] font-semibold flex flex-col items-center gap-1 transition-colors cursor-pointer ${
                      appSession.activeThemeMeta.modeLock === null && appSession.themeMode === 'dark'
                        ? 'border-[#0080FF] bg-[#0080FF]/12 text-[#0080FF]'
                        : appSession.isDarkMode ? 'border-slate-800 bg-[#060a14] text-slate-300 hover:border-slate-600' : 'border-slate-200 bg-slate-50 text-slate-700 hover:border-slate-300'
                    }`}
                  >
                    <svg class="w-4 h-4 text-sky-400" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M20.354 15.354A9 9 0 018.646 3.646 9.003 9.003 0 0012 21a9.03 9.03 0 008.354-5.646z"/></svg>
                    <span>Oscuro</span>
                  </button>

                  <button
                    type="button"
                    onclick={() => appSession.setThemeMode('system')}
                    class={`px-2 py-2 rounded-md border text-[11px] font-semibold flex flex-col items-center gap-1 transition-colors cursor-pointer ${
                      appSession.activeThemeMeta.modeLock === null && appSession.themeMode === 'system'
                        ? 'border-[#0080FF] bg-[#0080FF]/12 text-[#0080FF]'
                        : appSession.isDarkMode ? 'border-slate-800 bg-[#060a14] text-slate-300 hover:border-slate-600' : 'border-slate-200 bg-slate-50 text-slate-700 hover:border-slate-300'
                    }`}
                    title={`Sigue al sistema operativo (actual: ${appSession.systemPrefersDark ? 'Oscuro' : 'Claro'})`}
                  >
                    <svg class="w-4 h-4 text-[#0080FF]" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9.75 17L9 20l-1 1h8l-1-1-.75-3M3 13h18M5 17h14a2 2 0 002-2V5a2 2 0 00-2-2H5a2 2 0 00-2 2v10a2 2 0 002 2z"/></svg>
                    <span>Sistema</span>
                  </button>
                </div>
                {#if appSession.themeMode === 'system' && appSession.activeThemeMeta.modeLock === null}
                  <div class={`text-[10px] mt-1.5 text-center font-mono ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                    Detectado del sistema: <strong>{appSession.systemPrefersDark ? 'Oscuro' : 'Claro'}</strong>
                  </div>
                {/if}
              </div>

              <!-- Categoría 1: Temas Formales (todos compatibles Claro / Oscuro) -->
              <div class={`pt-2 border-t ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
                <div class="flex items-center justify-between mb-1">
                  <span class={`text-[11px] font-semibold ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                    Temas formales
                  </span>
                  <span class={`text-[10px] font-medium px-1.5 py-0.5 rounded bg-emerald-500/10 border border-emerald-500/25 tabular-nums ${appSession.isDarkMode ? 'text-emerald-400' : 'text-emerald-700'}`}>
                    {FORMAL_THEMES.length} · Claro / Oscuro
                  </span>
                </div>
                <p class="text-[10px] mb-1.5 text-slate-400">
                  Mismo diseño corporativo limpio; cambia el color de acento.
                </p>
                <div class="grid grid-cols-2 gap-1.5">
                  {#each FORMAL_THEMES as theme (theme.id)}
                    <button
                      type="button"
                      onclick={() => appSession.setAccentTheme(theme.id)}
                      class={`flex items-center justify-between gap-1.5 px-2 py-1.5 rounded-md border text-[11px] font-medium transition-colors text-left cursor-pointer ${
                        appSession.activeThemeId === theme.id
                          ? (appSession.isDarkMode ? 'bg-slate-800 text-white font-semibold' : 'bg-slate-50 text-slate-900 font-semibold')
                          : (appSession.isDarkMode ? 'border-slate-800 bg-slate-900/40 text-slate-300 hover:bg-slate-800/70' : 'border-slate-200 bg-white text-slate-700 hover:bg-slate-50')
                      }`}
                      style={appSession.activeThemeId === theme.id ? `border-color: ${theme.accentColor}; background-color: ${theme.accentColor}1c;` : ''}
                      title={`${theme.subtitle} · Compatible con Claro y Oscuro`}
                    >
                      <div class="flex items-center gap-1.5 min-w-0">
                        <span class="w-2.5 h-2.5 rounded-full shrink-0 border border-white/25" style={theme.swatchStyle}></span>
                        <span class="truncate">{theme.label}</span>
                      </div>
                      {#if appSession.activeThemeId === theme.id}
                        <svg class="w-3 h-3 shrink-0" style={`color: ${theme.accentColor};`} fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5" d="M5 13l4 4L19 7"/></svg>
                      {/if}
                    </button>
                  {/each}
                </div>
              </div>

              <!-- Categoría 2: Temas Especiales / Divertidos -->
              <div class={`pt-2 border-t ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
                <div class="flex items-center justify-between mb-1">
                  <span class={`text-[11px] font-semibold ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                    Temas especiales
                  </span>
                  <span class="text-[10px] text-slate-400 tabular-nums">{SPECIAL_THEMES.length} estilos</span>
                </div>
                <div class="space-y-1">
                  {#each SPECIAL_THEMES as theme (theme.id)}
                    <button
                      type="button"
                      onclick={() => appSession.setAccentTheme(theme.id)}
                      class={`w-full flex items-center justify-between gap-1.5 px-2.5 py-1.5 rounded-md border text-[11px] font-medium transition-colors text-left cursor-pointer ${
                        appSession.activeThemeId === theme.id
                          ? (appSession.isDarkMode ? 'text-white font-semibold' : 'text-slate-900 font-semibold')
                          : (appSession.isDarkMode ? 'border-slate-800 bg-slate-900/50 text-slate-300 hover:bg-slate-800/80' : 'border-slate-200 bg-white text-slate-700 hover:bg-slate-50')
                      }`}
                      style={appSession.activeThemeId === theme.id ? `border-color: ${theme.accentColor}; background-color: ${theme.accentColor}20;` : ''}
                    >
                      <div class="flex items-center gap-2 min-w-0">
                        <span
                          class={`w-3 h-3 shrink-0 border border-white/30 ${theme.id === 'win98' ? '' : 'rounded-full'}`}
                          style={theme.swatchStyle}
                        ></span>
                        <div class="truncate">
                          <div class="leading-tight truncate">{theme.label}</div>
                          <div class={`text-[10px] font-normal truncate ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>{theme.subtitle}</div>
                        </div>
                      </div>
                      <div class="flex items-center gap-1 shrink-0">
                        {#if theme.modeLock === null}
                          <span class={`text-[9px] font-semibold px-1.5 py-0.5 rounded bg-emerald-500/12 border border-emerald-500/25 ${appSession.isDarkMode ? 'text-emerald-400' : 'text-emerald-700'}`}>
                            Claro / Oscuro
                          </span>
                        {:else if theme.modeLock === 'light'}
                          <span class={`text-[9px] font-semibold px-1.5 py-0.5 rounded bg-amber-500/12 border border-amber-500/25 ${appSession.isDarkMode ? 'text-amber-300' : 'text-amber-700'}`}>
                            Solo claro
                          </span>
                        {:else}
                          <span class={`text-[9px] font-semibold px-1.5 py-0.5 rounded bg-purple-500/12 border border-purple-500/25 ${appSession.isDarkMode ? 'text-purple-300' : 'text-purple-700'}`}>
                            Solo oscuro
                          </span>
                        {/if}
                        {#if appSession.activeThemeId === theme.id}
                          <svg class="w-3.5 h-3.5 shrink-0" style={`color: ${theme.accentColor};`} fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5" d="M5 13l4 4L19 7"/></svg>
                        {/if}
                      </div>
                    </button>
                  {/each}
                </div>
                <p class="text-[10px] mt-2 leading-snug text-slate-400">
                  {#if appSession.activeThemeMeta.modeLock !== null}
                    Tema clásico con iluminación fija ({appSession.activeThemeMeta.modeLock === 'light' ? 'solo claro' : 'solo oscuro'}). Si eliges Claro, Oscuro o Sistema arriba, volverás al tema Estándar.
                  {:else}
                    Compatible con Claro, Oscuro y Sistema. Tus alertas, SLA y colores configurados en Admin no cambian.
                  {/if}
                </p>
              </div>
            </div>
          {/if}
        </div>

        <!-- CAMPANA DE ALERTAS Y NOTIFICACIONES POR NIVEL -->
        {#if appSession.canAccessNotificationCenter}
        <div class="relative" bind:this={alertsBellRef}>
          <button
            type="button"
            onclick={() => { appSession.closeMobileSidebar(); appSession.isAlertsBellOpen = !appSession.isAlertsBellOpen; if (appSession.isAlertsBellOpen) void alertsStore.loadMctAlerts({ suppressToasts: true }); }}
            class={`relative flex items-center gap-1.5 px-2.5 sm:px-3 py-2 sm:py-1.5 rounded-full text-xs font-medium border transition-colors cursor-pointer whitespace-nowrap ${
              appSession.isDarkMode
                ? alertsStore.totalBellAlertsCount > 0
                  ? 'border-slate-700/80 bg-white/[0.08] text-slate-100 hover:bg-white/[0.12]'
                  : 'border-transparent bg-white/[0.06] text-slate-200 hover:bg-white/[0.12]'
                : alertsStore.totalBellAlertsCount > 0
                  ? 'border-slate-300 bg-slate-100 text-slate-800 hover:bg-slate-200/80'
                  : 'border-transparent bg-slate-100 text-slate-700 hover:bg-slate-200/80'
            }`}
            title={appSession.canViewOrders || appSession.canMoveOutOfEnse ? 'Notificaciones y alertas pendientes' : 'Notificaciones de reapertura de Checklists'}
            aria-label="Centro de notificaciones"
          >
            <svg class={`w-3.5 h-3.5 ${alertsStore.totalBellAlertsCount > 0 ? (appSession.isDarkMode ? 'text-slate-200' : 'text-slate-700') : ''}`} fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15 17h5l-1.405-1.405A2.032 2.032 0 0118 14.158V11a6.002 6.002 0 00-4-5.659V5a2 2 0 10-4 0v.341C7.67 6.165 6 8.388 6 11v3.159c0 .538-.214 1.055-.595 1.436L4 17h5m6 0v1a3 3 0 11-6 0v-1m6 0H9"/>
            </svg>
            <span class="hidden sm:inline text-xs font-medium">
              {appSession.canViewOrders || appSession.canMoveOutOfEnse || appSession.canViewImport ? 'Alertas' : 'Notificaciones'}
            </span>
            {#if alertsStore.totalBellAlertsCount > 0}
              <span class={`px-1.5 py-0.5 rounded-full text-[10px] font-semibold tabular-nums leading-none ${
                alertsStore.pendingOutsideEnseCount > 0 || alertsStore.unseenOutsideDecisionsCount > 0 || alertsStore.pendingChecklistReopenCount > 0 || alertsStore.unseenChecklistReopenDecisionsCount > 0
                  ? 'bg-amber-400/90 text-slate-950'
                  : appSession.isDarkMode
                    ? 'bg-slate-600 text-white'
                    : 'bg-slate-700 text-white'
              }`}>
                {alertsStore.totalBellAlertsCount}
              </span>
            {:else if appSession.canViewOrders && (alertsStore.mctAlerts?.critical_sla_count ?? 0) > 0}
              <span class="w-1.5 h-1.5 rounded-full bg-amber-400/80" title="Resumen SLA disponible"></span>
            {/if}
          </button>

          {#if appSession.isAlertsBellOpen}
            <div class={`fixed sm:absolute right-2 sm:right-0 top-14 sm:top-auto sm:mt-2 w-[calc(100vw-1rem)] sm:w-[436px] rounded-xl border shadow-2xl z-50 overflow-hidden ${
              appSession.isDarkMode ? 'bg-[#0e1526] border-slate-800/90 text-slate-100 shadow-black/60' : 'bg-white border-slate-200 text-slate-800 shadow-slate-900/12'
            }`}>
              <!-- Cabecera Popover -->
              <div class={`px-4 py-3.5 border-b flex items-center justify-between gap-3 ${
                appSession.isDarkMode ? 'bg-[#0b1120] border-slate-800/80' : 'bg-slate-50/80 border-slate-200/80'
              }`}>
                <div class="min-w-0">
                  <div class="text-[13px] font-semibold tracking-tight">
                    Notificaciones
                  </div>
                  {#if appSession.canViewOrders}
                    <div class="text-[11px] text-slate-400 mt-0.5 tabular-nums">
                      Preventivas desde {catalogsStore.slaSettings.reprogram_alert_time || '14:30'} · cada {catalogsStore.slaSettings.reprogram_reminder_minutes || 40} min
                    </div>
                  {:else}
                    <div class="text-[11px] text-slate-400 mt-0.5">
                      Avisos y autorizaciones según tu nivel
                    </div>
                  {/if}
                </div>
                <div class="flex items-center gap-1.5 shrink-0">
                  <button
                    type="button"
                    onclick={alertsStore.toggleAlertsSoundMute}
                    class={`flex items-center gap-1.5 px-2.5 py-1 rounded-lg border text-[11px] font-medium transition-colors cursor-pointer ${
                      appSession.isDarkMode
                        ? 'border-slate-700/80 bg-white/[0.04] hover:bg-white/[0.08] text-slate-300'
                        : 'border-slate-200 bg-white hover:bg-slate-100 text-slate-600'
                    }`}
                    title={alertsStore.isAlertsSoundMuted ? 'Activar sonido del timbre' : 'Silenciar timbre temporalmente'}
                  >
                    <span class={`w-1.5 h-1.5 rounded-full ${
                      alertsStore.isAlertsSoundMuted || !catalogsStore.slaSettings.reprogram_sound_enabled
                        ? 'bg-slate-500'
                        : 'bg-emerald-400'
                    }`}></span>
                    <span>{alertsStore.isAlertsSoundMuted || !catalogsStore.slaSettings.reprogram_sound_enabled ? 'Silenciado' : 'Sonido'}</span>
                  </button>
                  <button
                    type="button"
                    onclick={() => void alertsStore.loadMctAlerts()}
                    class={`p-1.5 rounded-lg border transition-colors cursor-pointer ${
                      appSession.isDarkMode
                        ? 'border-slate-700/80 bg-white/[0.04] hover:bg-white/[0.08] text-slate-400 hover:text-slate-100'
                        : 'border-slate-200 bg-white hover:bg-slate-100 text-slate-500 hover:text-slate-900'
                    }`}
                    title="Actualizar"
                  >
                    <svg class={`w-3.5 h-3.5 ${alertsStore.mctAlertsLoading ? 'animate-spin' : ''}`} fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15"/>
                    </svg>
                  </button>
                </div>
              </div>

              <!-- Resumen general de SLA (1 sola línea discreta) -->
              {#if appSession.canViewOrders && alertsStore.mctAlerts}
                <div class={`px-4 py-2 border-b text-[11px] flex items-center justify-between gap-2 tabular-nums ${
                  appSession.isDarkMode ? 'bg-white/[0.02] border-slate-800/70 text-slate-400' : 'bg-slate-50/50 border-slate-200/70 text-slate-600'
                }`}>
                  <span>
                    SLA crítico: <strong class={`font-semibold font-mono ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>{alertsStore.mctAlerts.critical_sla_count}</strong> abiertas &ge; {alertsStore.mctAlerts.critical_sla_min_days} días
                  </span>
                  {#if alertsStore.mctAlerts.critical_sla_count > 0}
                    <button
                      type="button"
                      onclick={ordersStore.filterCriticalSlaInMesa}
                      class={`text-[11px] font-medium hover:underline cursor-pointer ${appSession.isDarkMode ? 'text-slate-300 hover:text-white' : 'text-slate-600 hover:text-slate-900'}`}
                    >
                      Ver críticas &rarr;
                    </button>
                  {/if}
                </div>
              {/if}

              <!-- Contenido de notificaciones limpio y espaciado -->
              <div class={`max-h-[70vh] sm:max-h-[420px] overflow-y-auto ${appSession.isDarkMode ? 'divide-y divide-slate-800/50' : 'divide-y divide-slate-100'}`}>
                {#if appSession.canMoveOutOfEnse && alertsStore.pendingOutsideEnseItems.length > 0}
                  <div class={`px-4 pt-3 pb-1.5 border-l-2 border-l-amber-400 flex items-center justify-between gap-2 ${
                    appSession.isDarkMode ? 'bg-amber-500/[0.06]' : 'bg-amber-50/75'
                  }`}>
                    <span class={`flex items-center gap-1.5 text-[11px] font-semibold ${appSession.isDarkMode ? 'text-amber-300/95' : 'text-amber-800'}`}>
                      <span class="w-1.5 h-1.5 rounded-full bg-amber-400"></span>
                      <span>Solicitudes · Fuera de Área ({alertsStore.pendingOutsideEnseCount})</span>
                    </span>
                    <button
                      type="button"
                      onclick={() => importStore.openOutsideEnseRequestsModule('PENDING')}
                      class={`text-[11px] font-medium hover:underline cursor-pointer ${appSession.isDarkMode ? 'text-amber-200/90 hover:text-amber-100' : 'text-amber-800 hover:text-amber-950'}`}
                    >
                      Abrir cola
                    </button>
                  </div>
                  {#each alertsStore.pendingOutsideEnseItems.slice(0, 8) as req (req.id)}
                    <div class={`px-4 py-3 border-l-2 border-l-amber-400/75 flex items-center justify-between gap-3 transition-colors ${
                      appSession.isDarkMode ? 'bg-amber-500/[0.035] hover:bg-amber-500/[0.075]' : 'bg-amber-50/50 hover:bg-amber-100/60'
                    }`}>
                      <button
                        type="button"
                        onclick={() => importStore.openOutsideEnseRequestsModule('PENDING')}
                        class="min-w-0 text-left flex-1 cursor-pointer space-y-0.5"
                      >
                        <div class="flex items-center gap-2 text-[12.5px] font-medium">
                          <span class="font-mono text-[11px] text-slate-400 tabular-nums shrink-0">#{req.customer_code}</span>
                          <span class={`truncate ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>{req.customer_name || 'Sin nombre'}</span>
                        </div>
                        <div class="text-[11px] text-slate-400 truncate">
                          Solicitó {req.requested_by_name} · {req.base_name || 'Sin base'}
                        </div>
                        <div class={`text-[11px] truncate ${appSession.isDarkMode ? 'text-slate-300/80' : 'text-slate-600'}`}>
                          {req.request_reason}
                        </div>
                      </button>
                      <button
                        type="button"
                        onclick={() => importStore.openOutsideEnseRequestsModule('PENDING')}
                        class={`flex-shrink-0 px-2.5 py-1 rounded-lg border text-[11px] font-medium transition-colors cursor-pointer ${
                          appSession.isDarkMode
                            ? 'border-amber-400/30 bg-amber-400/12 hover:bg-amber-400/20 text-amber-200'
                            : 'border-amber-300 bg-amber-100/80 hover:bg-amber-200/80 text-amber-900'
                        }`}
                      >
                        Revisar
                      </button>
                    </div>
                  {/each}
                {/if}

                {#if alertsStore.myOutsideEnseDecisions.length > 0}
                  <div class={`px-4 pt-3 pb-1.5 flex items-center justify-between gap-2 ${
                    appSession.isDarkMode ? 'bg-white/[0.015]' : 'bg-slate-50/40'
                  }`}>
                    <span class="text-[11px] font-semibold text-slate-400">
                      Tus solicitudes Fuera de Área ({alertsStore.unseenOutsideDecisionsCount})
                    </span>
                    <button
                      type="button"
                      onclick={() => void importStore.handleAcknowledgeOutsideDecisions()}
                      class={`text-[11px] font-medium hover:underline cursor-pointer ${appSession.isDarkMode ? 'text-slate-300 hover:text-white' : 'text-slate-600 hover:text-slate-900'}`}
                    >
                      Marcar vistas
                    </button>
                  </div>
                  {#each alertsStore.myOutsideEnseDecisions.slice(0, 8) as dec (dec.id)}
                    <div class={`px-4 py-3 flex items-center justify-between gap-3 transition-colors ${
                      appSession.isDarkMode ? 'hover:bg-white/[0.03]' : 'hover:bg-slate-50'
                    }`}>
                      <button
                        type="button"
                        onclick={() => void importStore.openOutsideRequestOrderDetail(dec)}
                        class="min-w-0 text-left flex-1 cursor-pointer space-y-0.5"
                      >
                        <div class="flex items-center gap-2 text-[12.5px] font-medium">
                          <span class={`inline-flex items-center gap-1 text-[11px] font-semibold shrink-0 ${
                            dec.status === 'REJECTED' ? 'text-rose-400' : 'text-emerald-400'
                          }`}>
                            <span class={`w-1.5 h-1.5 rounded-full ${dec.status === 'REJECTED' ? 'bg-rose-400' : 'bg-emerald-400'}`}></span>
                            {dec.status === 'REJECTED' ? 'Rechazada' : 'Aprobada'}
                          </span>
                          <span class="font-mono text-[11px] text-slate-400 tabular-nums shrink-0">#{dec.customer_code}</span>
                          <span class={`truncate ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>{dec.customer_name || 'Sin nombre'}</span>
                        </div>
                        <div class="text-[11px] text-slate-400 truncate">
                          Revisó {dec.reviewed_by_name || 'Supervisión'} · {dec.status === 'REJECTED' ? 'Permanece en tu cuadro' : 'Movida a Fuera de Área'}
                        </div>
                        {#if dec.review_note}
                          <div class={`text-[11px] truncate ${appSession.isDarkMode ? 'text-slate-400/80' : 'text-slate-500'}`}>
                            {dec.review_note}
                          </div>
                        {/if}
                      </button>
                      <button
                        type="button"
                        onclick={() => void importStore.handleAcknowledgeOutsideDecisions([dec.id])}
                        class={`flex-shrink-0 px-2.5 py-1 rounded-lg text-[11px] font-medium transition-colors cursor-pointer ${
                          appSession.isDarkMode
                            ? 'bg-white/[0.06] hover:bg-white/[0.11] text-slate-300'
                            : 'bg-slate-100 hover:bg-slate-200 text-slate-700'
                        }`}
                        title="Marcar notificación como vista"
                      >
                        Entendido
                      </button>
                    </div>
                  {/each}
                {/if}

                {#if appSession.canApproveChecklistReopen && alertsStore.pendingChecklistReopenItems.length > 0}
                  <div class={`px-4 pt-3 pb-1.5 border-l-2 border-l-amber-400 flex items-center justify-between gap-2 ${
                    appSession.isDarkMode ? 'bg-amber-500/[0.06]' : 'bg-amber-50/75'
                  }`}>
                    <span class={`flex items-center gap-1.5 text-[11px] font-semibold ${appSession.isDarkMode ? 'text-amber-300/95' : 'text-amber-800'}`}>
                      <span class="w-1.5 h-1.5 rounded-full bg-amber-400"></span>
                      <span>Solicitudes · Reapertura Checklist ({alertsStore.pendingChecklistReopenCount})</span>
                    </span>
                    <button
                      type="button"
                      onclick={alertsStore.openPendingChecklistReopensQueue}
                      class={`text-[11px] font-medium hover:underline cursor-pointer ${appSession.isDarkMode ? 'text-amber-200/90 hover:text-amber-100' : 'text-amber-800 hover:text-amber-950'}`}
                    >
                      Ver cola
                    </button>
                  </div>
                  {#each alertsStore.pendingChecklistReopenItems.slice(0, 8) as chkReq (chkReq.id)}
                    <div class={`px-4 py-3 border-l-2 border-l-amber-400/75 flex items-center justify-between gap-3 transition-colors ${
                      appSession.isDarkMode ? 'bg-amber-500/[0.035] hover:bg-amber-500/[0.075]' : 'bg-amber-50/50 hover:bg-amber-100/60'
                    }`}>
                      <button
                        type="button"
                        onclick={() => alertsStore.openChecklistReopenItem(chkReq)}
                        class="min-w-0 text-left flex-1 cursor-pointer space-y-0.5"
                      >
                        <div class="flex items-center gap-2 text-[12.5px] font-medium">
                          <span class={`truncate ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>{chkReq.technician_name}</span>
                          <span class={`text-[10.5px] font-medium shrink-0 ${appSession.isDarkMode ? 'text-amber-300/80' : 'text-amber-700'}`}>· Por autorizar</span>
                        </div>
                        <div class="text-[11px] text-slate-400 truncate">
                          {chkReq.reopen_requested_by_name || 'Supervisor'} · {chkReq.template_name} · {chkReq.base_name || 'Sin base'}
                        </div>
                        {#if chkReq.reopen_request_reason}
                          <div class={`text-[11px] truncate ${appSession.isDarkMode ? 'text-slate-300/80' : 'text-slate-600'}`}>
                            {chkReq.reopen_request_reason}
                          </div>
                        {/if}
                      </button>
                      <button
                        type="button"
                        onclick={() => alertsStore.openChecklistReopenItem(chkReq)}
                        class={`flex-shrink-0 px-2.5 py-1 rounded-lg border text-[11px] font-medium transition-colors cursor-pointer ${
                          appSession.isDarkMode
                            ? 'border-amber-400/30 bg-amber-400/12 hover:bg-amber-400/20 text-amber-200'
                            : 'border-amber-300 bg-amber-100/80 hover:bg-amber-200/80 text-amber-900'
                        }`}
                      >
                        Revisar
                      </button>
                    </div>
                  {/each}
                {/if}

                {#if alertsStore.myChecklistReopenDecisions.length > 0}
                  <div class={`px-4 pt-3 pb-1.5 flex items-center justify-between gap-2 ${
                    appSession.isDarkMode ? 'bg-white/[0.015]' : 'bg-slate-50/40'
                  }`}>
                    <span class="text-[11px] font-semibold text-slate-400">
                      Respuestas a tus reaperturas ({alertsStore.unseenChecklistReopenDecisionsCount})
                    </span>
                    <button
                      type="button"
                      onclick={() => void alertsStore.acknowledgeChecklistDecisions()}
                      class={`text-[11px] font-medium hover:underline cursor-pointer ${appSession.isDarkMode ? 'text-slate-300 hover:text-white' : 'text-slate-600 hover:text-slate-900'}`}
                    >
                      Marcar vistas
                    </button>
                  </div>
                  {#each alertsStore.myChecklistReopenDecisions.slice(0, 8) as chkDec (chkDec.id)}
                    <div class={`px-4 py-3 flex items-center justify-between gap-3 transition-colors ${
                      appSession.isDarkMode ? 'hover:bg-white/[0.03]' : 'hover:bg-slate-50'
                    }`}>
                      <button
                        type="button"
                        onclick={() => alertsStore.openChecklistReopenItem(chkDec)}
                        class="min-w-0 text-left flex-1 cursor-pointer space-y-0.5"
                      >
                        <div class="flex items-center gap-2 text-[12.5px] font-medium">
                          <span class={`inline-flex items-center gap-1 text-[11px] font-semibold shrink-0 ${
                            chkDec.reopen_request_status === 'RECHAZADA' ? 'text-rose-400' : 'text-emerald-400'
                          }`}>
                            <span class={`w-1.5 h-1.5 rounded-full ${chkDec.reopen_request_status === 'RECHAZADA' ? 'bg-rose-400' : 'bg-emerald-400'}`}></span>
                            {chkDec.reopen_request_status === 'RECHAZADA' ? 'Rechazada' : 'Aprobada'}
                          </span>
                          <span class={`truncate ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>{chkDec.technician_name}</span>
                        </div>
                        <div class="text-[11px] text-slate-400 truncate">
                          Revisó {chkDec.reopen_reviewed_by_name || 'Jefatura/Gerencia'} · {chkDec.template_name}
                        </div>
                        {#if chkDec.reopen_review_note}
                          <div class={`text-[11px] truncate ${appSession.isDarkMode ? 'text-slate-400/80' : 'text-slate-500'}`}>
                            {chkDec.reopen_review_note}
                          </div>
                        {/if}
                      </button>
                      <button
                        type="button"
                        onclick={() => void alertsStore.acknowledgeChecklistDecisions([chkDec.id])}
                        class={`flex-shrink-0 px-2.5 py-1 rounded-lg text-[11px] font-medium transition-colors cursor-pointer ${
                          appSession.isDarkMode
                            ? 'bg-white/[0.06] hover:bg-white/[0.11] text-slate-300'
                            : 'bg-slate-100 hover:bg-slate-200 text-slate-700'
                        }`}
                        title="Marcar notificación como vista"
                      >
                        Entendido
                      </button>
                    </div>
                  {/each}
                {/if}

                {#if alertsStore.alertDueTodayItems.length === 0 && alertsStore.alertTomorrowItems.length === 0 && alertsStore.pendingOutsideEnseItems.length === 0 && alertsStore.myOutsideEnseDecisions.length === 0 && alertsStore.pendingChecklistReopenItems.length === 0 && alertsStore.myChecklistReopenDecisions.length === 0}
                  <div class="p-6 text-center space-y-2">
                    <div class="text-xs font-medium text-emerald-400">Todo al día</div>
                    {#if !alertsStore.isPreventiveTimeWindowActive && (alertsStore.mctAlerts?.preventive_tomorrow?.length ?? 0) > 0}
                      <div class="text-[11px] text-slate-400 leading-relaxed">
                        Tienes <strong class={`font-mono ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>{alertsStore.mctAlerts?.preventive_tomorrow.length}</strong> reprogramada(s) para mañana ({formatDate(alertsStore.mctAlerts?.tomorrow_date)}). Se recordarán desde las <strong class={`font-mono ${appSession.isDarkMode ? 'text-slate-200' : 'text-slate-800'}`}>{catalogsStore.slaSettings.reprogram_alert_time || '14:30'}</strong>.
                      </div>
                      {#if appSession.canViewOrders}
                        <button
                          type="button"
                          onclick={ordersStore.filterReprogrammedInMesa}
                          class={`mt-1 px-3 py-1 rounded-lg text-[11px] font-medium transition-colors cursor-pointer ${
                            appSession.isDarkMode
                              ? 'bg-white/[0.07] hover:bg-white/[0.12] text-slate-200'
                              : 'bg-slate-100 hover:bg-slate-200 text-slate-700'
                          }`}
                        >
                          Ver reprogramadas en Mesa
                        </button>
                      {/if}
                    {:else}
                      <div class="text-[11px] text-slate-400">
                        No hay alertas ni solicitudes pendientes para tu nivel.
                      </div>
                    {/if}
                  </div>
                {:else if alertsStore.alertDueTodayItems.length > 0 || alertsStore.alertTomorrowItems.length > 0}
                  {#if alertsStore.alertDueTodayItems.length > 0}
                    <div class={`px-4 pt-3 pb-1.5 flex items-center justify-between ${
                      appSession.isDarkMode ? 'bg-white/[0.015]' : 'bg-slate-50/40'
                    }`}>
                      <span class="text-[11px] font-semibold text-slate-400">
                        Hoy y atrasadas reprogramadas ({alertsStore.alertDueTodayItems.length})
                      </span>
                    </div>
                    {#each alertsStore.alertDueTodayItems as item (item.id)}
                      <button
                        type="button"
                        onclick={() => void alertsStore.openAlertOrderDetail(item)}
                        class={`w-full text-left px-4 py-3 transition-colors flex items-center justify-between gap-3 cursor-pointer ${
                          appSession.isDarkMode ? 'hover:bg-white/[0.03]' : 'hover:bg-slate-50'
                        }`}
                      >
                        <div class="min-w-0 space-y-0.5">
                          <div class="flex items-center gap-2 text-[12.5px] font-medium">
                            <span class="font-mono text-[11px] tabular-nums text-slate-400 shrink-0">#{item.customer_code}</span>
                            <span class={`truncate ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>{item.customer_name || 'Sin nombre'}</span>
                          </div>
                          <div class="text-[11px] text-slate-400 truncate tabular-nums">
                            {item.base_name} · {item.colonia || 'Sin colonia'} · Cita {formatDate(item.scheduled_date)}
                          </div>
                          {#if item.last_reschedule_note}
                            <div class={`text-[11px] truncate ${appSession.isDarkMode ? 'text-slate-400/80' : 'text-slate-500'}`}>
                              {item.last_reschedule_note}
                            </div>
                          {/if}
                        </div>
                        {#if item.scheduled_technician_id}
                          <span class="flex-shrink-0 text-[11px] font-medium text-slate-400">
                            Confirmar
                          </span>
                        {:else}
                          <span class="flex-shrink-0 inline-flex items-center gap-1.5 text-[11px] font-medium text-rose-400/90">
                            <span class="w-1.5 h-1.5 rounded-full bg-rose-400"></span>
                            <span>Sin técnico</span>
                          </span>
                        {/if}
                      </button>
                    {/each}
                  {/if}

                  {#if alertsStore.alertTomorrowItems.length > 0}
                    <div class={`px-4 pt-3 pb-1.5 flex items-center justify-between ${
                      appSession.isDarkMode ? 'bg-white/[0.015]' : 'bg-slate-50/40'
                    }`}>
                      <span class="text-[11px] font-semibold text-slate-400">
                        Preventivas para mañana ({alertsStore.alertTomorrowItems.length})
                      </span>
                      <span class="text-[11px] font-mono tabular-nums text-slate-400">{formatDate(alertsStore.mctAlerts?.tomorrow_date)}</span>
                    </div>
                    {#each alertsStore.alertTomorrowItems as item (item.id)}
                      <button
                        type="button"
                        onclick={() => void alertsStore.openAlertOrderDetail(item)}
                        class={`w-full text-left px-4 py-3 transition-colors flex items-center justify-between gap-3 cursor-pointer ${
                          appSession.isDarkMode ? 'hover:bg-white/[0.03]' : 'hover:bg-slate-50'
                        }`}
                      >
                        <div class="min-w-0 space-y-0.5">
                          <div class="flex items-center gap-2 text-[12.5px] font-medium">
                            <span class="font-mono text-[11px] tabular-nums text-slate-400 shrink-0">#{item.customer_code}</span>
                            <span class={`truncate ${appSession.isDarkMode ? 'text-slate-100' : 'text-slate-900'}`}>{item.customer_name || 'Sin nombre'}</span>
                          </div>
                          <div class="text-[11px] text-slate-400 truncate">
                            {item.base_name} · {item.colonia || 'Sin colonia'} · {item.order_type}
                          </div>
                          {#if item.last_reschedule_note}
                            <div class={`text-[11px] truncate ${appSession.isDarkMode ? 'text-slate-400/80' : 'text-slate-500'}`}>
                              {item.last_reschedule_note}
                            </div>
                          {/if}
                        </div>
                        <span class={`flex-shrink-0 text-[11px] font-medium ${
                          item.scheduled_technician_id ? 'text-slate-400' : 'text-amber-400/90'
                        }`}>
                          {item.scheduled_technician_name ? item.scheduled_technician_name.split(' ')[0] : 'Por asignar'}
                        </span>
                      </button>
                    {/each}
                  {/if}
                {/if}
              </div>

              <!-- Footer Popover -->
              <div class={`px-4 py-2.5 border-t flex items-center justify-between gap-2 text-[11px] ${
                appSession.isDarkMode ? 'bg-[#0b1120] border-slate-800/80' : 'bg-slate-50/80 border-slate-200/80'
              }`}>
                {#if appSession.canViewOrders}
                  <button
                    type="button"
                    onclick={ordersStore.filterReprogrammedInMesa}
                    class={`font-medium hover:underline cursor-pointer ${appSession.isDarkMode ? 'text-slate-300 hover:text-white' : 'text-slate-600 hover:text-slate-900'}`}
                  >
                    Filtrar reprogramadas en Mesa &rarr;
                  </button>
                {:else}
                  <span class="text-slate-400">Actualización automática</span>
                {/if}
                {#if alertsStore.activeReprogrammedAlertsCount > 0}
                  <button
                    type="button"
                    onclick={alertsStore.dismissAlertsTemporarily}
                    class={`px-2.5 py-1 rounded-lg font-medium border transition-colors cursor-pointer ${
                      appSession.isDarkMode
                        ? 'border-slate-700/80 bg-white/[0.04] hover:bg-white/[0.08] text-slate-300'
                        : 'border-slate-200 bg-white hover:bg-slate-100 text-slate-600'
                    }`}
                    title="Oculta temporalmente el aviso; volverá a recordar automáticamente"
                  >
                    {alertsStore.snoozeRemainingMinutes > 0 ? `Recordar en ${alertsStore.snoozeRemainingMinutes}m` : `Posponer ${catalogsStore.slaSettings.reprogram_reminder_minutes || 40}m`}
                  </button>
                {/if}
              </div>
            </div>
          {/if}
        </div>
        {/if}

        <!-- AVATAR DE PERFIL (CAMBIAR CLAVE / CERRAR SESIÓN) -->
        <div class="relative" bind:this={accountMenuRef}>
          <button
            type="button"
            data-user-avatar="true"
            onclick={() => {
              appSession.closeMobileSidebar();
              appSession.isAccountMenuOpen = !appSession.isAccountMenuOpen;
              if (appSession.isAccountMenuOpen) {
                appSession.isThemeMenuOpen = false;
                appSession.isAlertsBellOpen = false;
              }
            }}
            aria-expanded={appSession.isAccountMenuOpen}
            aria-haspopup="true"
            aria-label={`Cuenta de ${appSession.currentUser?.full_name || 'Usuario'}`}
            title={`${appSession.currentUser?.full_name || ''} · ${appSession.currentUser?.job_title || appSession.currentUser?.role_name || ''}`}
            class="w-8 h-8 rounded-full text-white font-bold text-xs flex items-center justify-center cursor-pointer ring-2 ring-transparent hover:ring-[#0080FF]/60 transition-shadow flex-shrink-0"
            style={`background-color: ${sanitizeHexColor(appSession.currentUser?.role_color_hex, '#0080FF')};`}
          >
            {(appSession.currentUser?.full_name || 'U')
              .split(' ')
              .slice(0, 2)
              .map(p => p[0] || '')
              .join('')
              .toUpperCase()}
          </button>

          {#if appSession.isAccountMenuOpen}
            <div data-account-dropdown="true" class={`fixed sm:absolute right-2 sm:right-0 top-14 sm:top-auto sm:mt-1.5 w-[calc(100vw-1rem)] sm:w-72 rounded-lg border shadow-lg z-50 overflow-hidden ${
              appSession.isDarkMode
                ? 'bg-[#0d1424] border-slate-700 text-slate-100 shadow-black/50'
                : 'bg-white border-slate-300 text-slate-800 shadow-slate-900/10'
            }`}>
              <div class={`p-3.5 flex items-center gap-3 border-b ${
                appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-slate-50 border-slate-200'
              }`}>
                <div
                  data-avatar-badge="true"
                  class="w-10 h-10 rounded-full text-white flex items-center justify-center font-bold text-sm flex-shrink-0"
                  style={`background-color: ${sanitizeHexColor(appSession.currentUser?.role_color_hex, '#0080FF')};`}
                >
                  {(appSession.currentUser?.full_name || 'U')
                    .split(' ')
                    .slice(0, 2)
                    .map(p => p[0] || '')
                    .join('')
                    .toUpperCase()}
                </div>
                <div class="min-w-0 flex-1">
                  <div class={`font-semibold text-xs truncate ${appSession.isDarkMode ? 'text-white' : 'text-slate-900'}`}>
                    {appSession.currentUser?.full_name}
                  </div>
                  <div class={`text-[11px] font-mono truncate ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                    @{appSession.currentUser?.username}{appSession.currentUser?.email ? ` · ${appSession.currentUser.email}` : ''}
                  </div>
                  <div class="mt-1 flex items-center gap-1.5 flex-wrap">
                    <span
                      data-role-pill="true"
                      class="px-1.5 py-0.5 rounded text-[10px] font-semibold"
                      style={`background-color: ${sanitizeHexColor(appSession.currentUser?.role_color_hex, '#0080FF')}22; color: ${appSession.isDarkMode ? '#e2e8f0' : '#0f172a'};`}
                    >
                      {appSession.currentUser?.job_title || appSession.currentUser?.role_name} · {appSession.currentUser?.department}
                    </span>
                  </div>
                </div>
              </div>

              <div class="p-1.5 space-y-0.5 text-xs">
                <button
                  type="button"
                  onclick={() => { appSession.isAccountMenuOpen = false; appSession.openChangePasswordModal(); }}
                  class={`w-full flex items-center gap-2.5 px-3 py-2 rounded-md font-medium transition-colors cursor-pointer text-left ${
                    appSession.isDarkMode ? 'text-slate-200 hover:bg-slate-800' : 'text-slate-700 hover:bg-slate-100'
                  }`}
                >
                  <svg class="w-4 h-4 text-[#0080FF] flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                    <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15 7a2 2 0 012 2m4 0a6 6 0 01-7.743 5.743L11 17H9v2H7v2H4a1 1 0 01-1-1v-2.586a1 1 0 01.293-.707l5.964-5.964A6 6 0 1121 9z" />
                  </svg>
                  <span>Cambiar contraseña</span>
                </button>

                <button
                  type="button"
                  onclick={appSession.openLogoutModal}
                  class={`w-full flex items-center gap-2.5 px-3 py-2 rounded-md font-semibold transition-colors cursor-pointer text-left ${
                    appSession.isDarkMode ? 'text-rose-300 hover:bg-rose-950/60' : 'text-rose-700 hover:bg-rose-50'
                  }`}
                >
                  <svg class="w-4 h-4 text-rose-500 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                    <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M17 16l4-4m0 0l-4-4m4 4H7m6 4v1a3 3 0 01-3 3H6a3 3 0 01-3-3V7a3 3 0 013-3h4a3 3 0 013 3v1" />
                  </svg>
                  <span>Cerrar sesión</span>
                </button>
              </div>
            </div>
          {/if}
        </div>
      </div>
    </header>
