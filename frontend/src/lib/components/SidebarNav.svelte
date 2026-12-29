<script lang="ts">
  import SmartFilterDropdown from '../SmartFilterDropdown.svelte';
  import { DEFAULT_ORDEXA_FALLBACK_ICON } from '../brandingUtils';
  import { alertsStore } from '../state/alertsStore.svelte';
  import { appSession } from '../state/appSession.svelte';
  import { catalogsStore } from '../state/catalogsStore.svelte';
  import { dashboardStore } from '../state/dashboardStore.svelte';
  import { importStore } from '../state/importStore.svelte';
  import { ordersStore } from '../state/ordersStore.svelte';

  let isCompactSidebar = $derived(appSession.isSidebarCollapsed && !appSession.isMobileSidebarOpen);

  function handleCornerLogoError(e: Event) {
    const img = e.currentTarget as HTMLImageElement;
    if (!img.src.includes(DEFAULT_ORDEXA_FALLBACK_ICON)) {
      img.src = DEFAULT_ORDEXA_FALLBACK_ICON;
    }
  }
</script>

  {#if appSession.isMobileSidebarOpen}
    <button
      type="button"
      aria-label="Cerrar menú lateral"
      onclick={appSession.closeMobileSidebar}
      class="fixed inset-0 z-40 bg-black/60 backdrop-blur-xs lg:hidden cursor-pointer"
    ></button>
  {/if}

  <!-- BARRA LATERAL (SIDEBAR) MODERNA, COLAPSABLE MANUALMENTE Y DRAWER MÓVIL -->
  <aside 
    class={`border-r flex flex-col justify-between flex-shrink-0 select-none fixed inset-y-0 left-0 z-50 w-72 max-w-[85vw] transition-transform duration-200 ease-out lg:static lg:z-40 lg:max-w-none lg:translate-x-0 lg:transition-[width] ${
      appSession.isMobileSidebarOpen ? 'translate-x-0 shadow-2xl' : '-translate-x-full'
    } ${
      isCompactSidebar ? 'lg:w-[68px]' : 'lg:w-64'
    } ${appSession.isDarkMode ? 'bg-[#060a14] border-slate-800' : 'bg-white border-slate-200'}`}
  >
    <!-- BOTÓN PERMANENTE PARA CONTRAER / EXPANDIR BARRA LATERAL (SOLO ESCRITORIO) -->
    <button 
      type="button"
      data-sidebar-collapse="true"
      onclick={appSession.toggleSidebar}
      class={`hidden lg:flex absolute -right-3 top-4 z-50 w-6 h-6 rounded-full bg-[#0080FF] hover:bg-[#0070E0] text-white items-center justify-center border transition-colors cursor-pointer group ${
        appSession.isDarkMode ? 'border-[#060a14]' : 'border-white'
      }`}
      title={appSession.isSidebarCollapsed ? "Expandir barra lateral" : "Contraer barra lateral (Modo Enfoque)"}
      aria-label={appSession.isSidebarCollapsed ? "Expandir barra lateral" : "Contraer barra lateral"}
    >
      <svg class={`w-3 h-3 transition-transform duration-200 ${appSession.isSidebarCollapsed ? 'rotate-180' : ''}`} fill="none" stroke="currentColor" viewBox="0 0 24 24">
        <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5" d="M15 19l-7-7 7-7"></path>
      </svg>
    </button>

    <div class="flex-1 flex flex-col min-h-0 relative">
      <!-- LOGO ORDEXA (ENLACE A PÁGINA PRINCIPAL: DASHBOARD OPERATIVO) -->
      <div class={`h-16 flex-shrink-0 border-b flex items-center gap-2 transition-colors ${
        isCompactSidebar ? 'justify-center px-2' : 'justify-between lg:justify-start px-4'
      } ${appSession.isDarkMode ? 'border-slate-800' : 'border-slate-200'}`}>
        <button
          type="button"
          onclick={() => {
            if (appSession.canViewDashboard) {
              appSession.activeView = 'dashboard';
              dashboardStore.loadAllDashboardData();
            } else {
              const fallback = appSession.getFirstAllowedView();
              appSession.activeView = fallback;
              if (fallback === 'orders' && (ordersStore.orders.length === 0 || appSession.ordersStale) && !ordersStore.ordersLoading) {
                ordersStore.loadOrders();
              }
            }
            appSession.closeMobileSidebar();
          }}
          class={`flex items-center gap-3 overflow-visible text-left rounded-md transition-colors cursor-pointer group ${
            isCompactSidebar
              ? appSession.isDarkMode ? 'p-1.5 hover:bg-slate-800/60' : 'p-1.5 hover:bg-slate-100'
              : 'pr-3 py-1 -ml-1 pl-1 hover:opacity-90'
          }`}
          title={appSession.canViewDashboard ? "Ir a la página principal (Dashboard Estadístico)" : "Ir al módulo principal disponible"}
          aria-label={appSession.canViewDashboard ? "Ir a la página principal (Dashboard Estadístico)" : "Ir al módulo principal disponible"}
        >
          <div class={`relative flex-shrink-0 ${appSession.activeThemeId === 'christmas' ? 'mt-1' : ''}`}>
            <img
              data-testid="sidebar-brand-logo"
              src={appSession.cornerLogoUrl}
              alt={appSession.brandAppName}
              onerror={handleCornerLogoError}
              class="w-8 h-8 object-contain rounded-md select-none"
            />
            {#if appSession.activeThemeId === 'christmas'}
              <!-- Gorrito navideño centrado sobre la fila superior del isotipo -->
              <svg class="absolute -top-2.5 left-1.5 w-[26px] h-[20px] pointer-events-none -rotate-6" viewBox="0 0 36 28" fill="none">
                <path d="M5 19 C9 6, 22 3, 29 10 C25 13, 23 16, 24 19 Z" fill="#C81E2B" stroke="#991B1B" stroke-width="1"/>
                <circle cx="30.5" cy="10.5" r="3.4" fill="#FFFFFF" stroke="#CBD5E1" stroke-width="0.8"/>
                <rect x="3" y="18" width="22" height="5.5" rx="2.75" fill="#FFFFFF" stroke="#CBD5E1" stroke-width="0.8"/>
              </svg>
            {:else if appSession.activeThemeId === 'dragon-ball'}
              <!-- Esfera de 4 estrellas sobre el isotipo -->
              <svg class="absolute -top-1.5 -right-1.5 w-4 h-4 pointer-events-none" viewBox="0 0 24 24" fill="none">
                <circle cx="12" cy="12" r="10.5" fill="#F97316" stroke="#C2410C" stroke-width="1.2"/>
                <circle cx="9" cy="8.5" r="2.2" fill="#FDBA74" opacity="0.7"/>
                <circle cx="9" cy="10" r="1.4" fill="#DC2626"/><circle cx="14.5" cy="9.5" r="1.4" fill="#DC2626"/>
                <circle cx="10.5" cy="15" r="1.4" fill="#DC2626"/><circle cx="15.5" cy="14.5" r="1.4" fill="#DC2626"/>
              </svg>
            {:else if appSession.activeThemeId === 'ladybug'}
              <!-- Prodigio Ladybug en esquina del logo -->
              <svg class="absolute -top-1.5 -right-1.5 w-4 h-4 pointer-events-none" viewBox="0 0 24 24" fill="none">
                <circle cx="12" cy="12" r="10" fill="#DC2626" stroke="#18181B" stroke-width="1.5"/>
                <circle cx="8.5" cy="8.5" r="1.8" fill="#18181B"/><circle cx="15.5" cy="9" r="1.8" fill="#18181B"/>
                <circle cx="12" cy="12.5" r="1.6" fill="#18181B"/><circle cx="8.5" cy="16" r="1.8" fill="#18181B"/>
                <circle cx="15.5" cy="15.5" r="1.8" fill="#18181B"/>
              </svg>
            {:else if appSession.activeThemeId === 'multicables'}
              <!-- Antena y acento coaxial MultiCables -->
              <svg class="absolute -top-1.5 -right-1.5 w-4 h-4 pointer-events-none" viewBox="0 0 24 24" fill="none">
                <circle cx="12" cy="12" r="10" fill="#1C457E" stroke="#29A9E1" stroke-width="1.6"/>
                <path d="M7 15 C9 9, 15 9, 17 15" stroke="#E91F27" stroke-width="2.2" stroke-linecap="round"/>
                <circle cx="12" cy="9" r="2" fill="#FFFFFF"/>
              </svg>
            {:else if appSession.activeThemeId === 'gears-eday'}
              <!-- Emblema Crimson Omen E-Day -->
              <svg class="absolute -top-1.5 -right-1.5 w-4 h-4 pointer-events-none" viewBox="0 0 24 24" fill="none">
                <circle cx="12" cy="12" r="9.5" fill="#140B0C" stroke="#DC141C" stroke-width="2" stroke-dasharray="3.2 1.8"/>
                <circle cx="12" cy="12" r="5" fill="#990B0F" />
                <circle cx="10.2" cy="11.2" r="1.2" fill="#FF3B30" />
                <circle cx="13.8" cy="11.2" r="1.2" fill="#FF3B30" />
              </svg>
            {:else if appSession.activeThemeId === 'smart-olt'}
              <!-- Indicador LED óptico SmartOLT -->
              <span
                class="absolute -bottom-0.5 -right-0.5 w-2.5 h-2.5 rounded-full border-2 pointer-events-none"
                style={`background-color: ${appSession.isDarkMode ? '#45b942' : '#1fb325'}; border-color: ${appSession.isDarkMode ? '#06162f' : '#ffffff'};`}
              ></span>
            {/if}
          </div>
          {#if !isCompactSidebar}
            <div class="overflow-hidden">
              <div class="font-bold text-base tracking-tight flex items-center">
                {#if appSession.activeThemeId === 'cnb-automate'}
                  <span class={appSession.isDarkMode ? 'text-white' : 'text-[#101828]'}>CNB&nbsp;</span>
                  <span class="text-[#ef562f]">Automate</span>
                {:else if appSession.activeThemeId === 'smart-olt'}
                  <span class={appSession.isDarkMode ? 'text-white' : 'text-[#2c3e50]'}>ORD</span>
                  <span class={appSession.isDarkMode ? 'text-[#8cc8ff]' : 'text-[#0064C8]'}>EXA</span>
                  <span
                    class="ml-1.5 text-[9px] font-bold uppercase tracking-wide px-1.5 py-0.5 rounded-[3px] text-white"
                    style={`background-color: ${appSession.isDarkMode ? '#45b942' : '#1fb325'};`}
                  >OLT</span>
                {:else if appSession.activeThemeId === 'multicables'}
                  <span class={appSession.isDarkMode ? 'text-[#29A9E1]' : 'text-[#1C457E]'}>Multi</span>
                  <span class="text-[#E91F27]">Cables</span>
                {:else if appSession.activeThemeId === 'gta-vi'}
                  <span class="text-[#FFF1DC] tracking-wide">ORDEXA</span>
                  <span
                    class="ml-1 font-black tracking-tighter bg-clip-text text-transparent"
                    style="background-image: linear-gradient(180deg, #4C5FCA 0%, #CC46A0 48%, #FF885F 82%, #FFA948 100%);"
                  >VI</span>
                {:else if appSession.activeThemeId === 'gears-eday'}
                  <span class="text-[#F5F2F0] tracking-wide">ORDEXA</span>
                  <span class="ml-1.5 font-black tracking-wider text-[#FF2424]">E-DAY</span>
                {:else if appSession.activeThemeId === 'christmas'}
                  <span class={appSession.isDarkMode ? 'text-white' : 'text-[#031024]'}>ORD</span>
                  <span class="text-[#C81E2B]">EXA</span>
                  <svg class="w-3.5 h-3.5 ml-1 text-[#C81E2B] shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M12 2v20M2 12h20M4.93 4.93l14.14 14.14M19.07 4.93L4.93 19.07"/></svg>
                {:else if appSession.activeThemeId === 'dragon-ball'}
                  <span class={appSession.isDarkMode ? 'text-white' : 'text-[#031024]'}>ORD</span>
                  <span class="text-[#EA580C]">EXA</span>
                  <span class="ml-1 text-[10px] font-black text-[#EA580C]">DB</span>
                {:else if appSession.activeThemeId === 'ladybug'}
                  <span class={appSession.isDarkMode ? 'text-white' : 'text-[#031024]'}>ORD</span>
                  <span class="text-[#DC2626]">EXA</span>
                {:else}
                  <span class={appSession.isDarkMode ? 'text-white' : 'text-[#031024]'}>ORD</span>
                  <span class="text-[#0080FF]">EXA</span>
                {/if}
              </div>
              <div class={`text-[11px] font-medium truncate ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-500'}`}>
                {appSession.activeThemeId === 'smart-olt'
                  ? (appSession.isDarkMode ? 'SmartOLT · Navy Óptico' : 'SmartOLT · Flatly Claro')
                  : appSession.activeThemeId === 'cnb-automate'
                  ? 'CablenetTools'
                  : appSession.activeThemeId === 'multicables'
                    ? 'by cablenet'
                    : appSession.activeThemeId === 'gta-vi'
                      ? 'Leonida · Vice City'
                      : appSession.activeThemeId === 'gears-eday'
                        ? 'Emergence Begins'
                        : appSession.activeThemeId === 'christmas'
                          ? (appSession.isDarkMode ? 'Nochebuena · Rojo y Nieve' : 'Rojo y Blanco Nieve')
                          : appSession.activeThemeId === 'dragon-ball'
                            ? 'Kame House · Esferas'
                            : appSession.activeThemeId === 'ladybug'
                              ? 'París · Miraculous'
                              : appSession.brandSubtitle}
              </div>
            </div>
          {/if}
        </button>

        <button
          type="button"
          onclick={appSession.closeMobileSidebar}
          aria-label="Cerrar menú lateral"
          class={`lg:hidden p-2 sm:p-1.5 rounded-lg border transition-colors cursor-pointer flex-shrink-0 ${
            appSession.isDarkMode
              ? 'border-slate-800 text-slate-300 hover:bg-slate-800'
              : 'border-slate-200 text-slate-600 hover:bg-slate-100'
          }`}
        >
          <svg class="w-4 h-4" fill="none" stroke="currentColor" viewBox="0 0 24 24">
            <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6 18L18 6M6 6l12 12" />
          </svg>
        </button>
      </div>

      <!-- SELECTOR DE BASE OPERATIVA RÁPIDA (VISIBLE SOLO EXPANDIDO) -->
      {#if !isCompactSidebar}
        <div class={`px-4 py-4 border-b ${appSession.isDarkMode ? 'border-slate-800/80' : 'border-slate-200'}`}>
          <div class="flex items-center justify-between mb-2.5">
            <span class={`text-[11px] font-semibold block ${appSession.isDarkMode ? 'text-slate-400' : 'text-slate-600'}`}>
              Base de operación
            </span>
            {#if !catalogsStore.isBaseFilterPartial}
              <span class={`text-[10px] px-2.5 py-1 rounded-full font-medium tabular-nums flex items-center gap-1.5 leading-none ${
                appSession.isDarkMode ? 'bg-emerald-500/12 text-emerald-400' : 'bg-emerald-50 text-emerald-700'
              }`}>
                <span class="w-1.5 h-1.5 rounded-full bg-emerald-400"></span>
                Todas ({catalogsStore.bases.length})
              </span>
            {:else}
              <span class={`text-[10px] px-2.5 py-1 rounded-full font-semibold tabular-nums flex items-center gap-1.5 leading-none ${
                appSession.isDarkMode ? 'bg-amber-500/14 text-amber-300' : 'bg-amber-50 text-amber-800'
              }`}>
                <span class="w-1.5 h-1.5 rounded-full bg-amber-400"></span>
                Parcial ({appSession.baseFilterMode === 'include' ? appSession.selectedBases.size : catalogsStore.bases.length - appSession.selectedBases.size}/{catalogsStore.bases.length})
              </span>
            {/if}
          </div>

          <div class="w-full relative z-40">
            <SmartFilterDropdown
              label="Bases"
              items={catalogsStore.baseOptions}
              bind:selected={appSession.selectedBases}
              bind:mode={appSession.baseFilterMode}
              isDarkMode={appSession.isDarkMode}
              align="left"
              placeholder="Buscar base o código..."
              isFullWidth={true}
              onchange={appSession.handleBaseFilterChange}
            />
          </div>

          <!-- IDENTIFICACIÓN VISUAL EN BARRA LATERAL (SIN CAJA RECARGADA) -->
          {#if !catalogsStore.isBaseFilterPartial}
            <div class={`mt-3 text-[11px] flex items-center gap-1.5 font-medium ${appSession.isDarkMode ? 'text-emerald-400/90' : 'text-emerald-700'}`}>
              <svg class="w-3.5 h-3.5 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 13l4 4L19 7"/></svg>
              <span>Todas las bases activas</span>
            </div>
          {:else}
            <div class="mt-3 pl-3 border-l-2 border-amber-400/80 py-0.5 text-[11px] leading-snug space-y-1">
              <div class={`font-semibold ${appSession.isDarkMode ? 'text-amber-300' : 'text-amber-800'}`}>
                Filtro activo · {catalogsStore.unselectedBasesCount === 1 ? 'falta 1 base' : `faltan ${catalogsStore.unselectedBasesCount} bases`}
              </div>
              <button
                type="button"
                onclick={appSession.clearBaseFilter}
                class={`text-[10px] hover:underline font-medium cursor-pointer block ${appSession.isDarkMode ? 'text-amber-300/90 hover:text-amber-100' : 'text-amber-700 hover:text-amber-950'}`}
              >
                Restablecer todas las bases
              </button>
            </div>
          {/if}
        </div>
      {:else if catalogsStore.isBaseFilterPartial}
        <!-- Indicador de filtro parcial cuando la barra lateral está colapsada -->
        <div class="p-2.5 flex justify-center border-b border-amber-500/30 bg-amber-500/10" title={`Filtro de bases activo: ${appSession.baseFilterMode === 'include' ? appSession.selectedBases.size : catalogsStore.bases.length - appSession.selectedBases.size} de ${catalogsStore.bases.length} bases seleccionadas`}>
          <div class="w-2.5 h-2.5 rounded-full bg-amber-400"></div>
        </div>
      {/if}

      <!-- MENÚ DE NAVEGACIÓN PRINCIPAL (CON RESPIRO Y SIN CAJAS ANIDADAS) -->
      <nav class="flex-1 min-h-0 overflow-y-auto px-3 py-4 space-y-2.5 text-xs font-medium">
        <!-- 1. DASHBOARD ESTADÍSTICO -->
        {#if appSession.canViewDashboard}
          <button 
            type="button"
            onclick={() => { appSession.activeView = 'dashboard'; dashboardStore.loadAllDashboardData(); appSession.closeMobileSidebar(); }}
            title="Dashboard Estadístico"
            class={`w-full flex items-center ${isCompactSidebar ? 'justify-center px-2' : 'justify-start px-3.5'} gap-3 py-2.5 rounded-lg transition-colors cursor-pointer ${
              appSession.activeView === 'dashboard' 
                ? 'bg-[#0080FF] text-white font-semibold' 
                : appSession.isDarkMode 
                  ? 'text-slate-300 hover:bg-white/[0.06] hover:text-white' 
                  : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
            }`}
          >
            <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 19v-6a2 2 0 00-2-2H5a2 2 0 00-2 2v6a2 2 0 002 2h2a2 2 0 002-2zm0 0V9a2 2 0 012-2h2a2 2 0 012 2v10m-6 0a2 2 0 002 2h2a2 2 0 002-2m0 0V5a2 2 0 012-2h2a2 2 0 012 2v14a2 2 0 01-2 2h-2a2 2 0 01-2-2z"></path></svg>
            {#if !isCompactSidebar}
              <span class="truncate">Dashboard Estadístico</span>
            {/if}
          </button>
        {/if}

        <!-- 2. CENTRO DE CONTROL DE TRABAJO -->
        {#if appSession.canViewControlCenterGroup}
        <div class="space-y-1.5">
          <button
            type="button"
            onclick={() => {
              const firstCcView = appSession.canViewOrders
                ? 'orders'
                : appSession.canViewTechMonitor
                  ? 'technicians'
                  : appSession.canViewFieldVisibility
                    ? 'field_visibility'
                    : 'map';
              if (isCompactSidebar) {
                appSession.activeView = firstCcView;
                if (firstCcView === 'orders' && (ordersStore.orders.length === 0 || appSession.ordersStale) && !ordersStore.ordersLoading) ordersStore.loadOrders();
                if (firstCcView === 'technicians') catalogsStore.loadTechnicians();
                if (firstCcView === 'map') catalogsStore.loadSectors();
                appSession.closeMobileSidebar();
              } else if (appSession.activeView !== 'orders' && appSession.activeView !== 'technicians' && appSession.activeView !== 'field_visibility' && appSession.activeView !== 'map') {
                appSession.activeView = firstCcView;
                appSession.isControlCenterExpanded = true;
                if (firstCcView === 'orders' && (ordersStore.orders.length === 0 || appSession.ordersStale) && !ordersStore.ordersLoading) ordersStore.loadOrders();
                if (firstCcView === 'technicians') catalogsStore.loadTechnicians();
                if (firstCcView === 'map') catalogsStore.loadSectors();
              } else {
                appSession.isControlCenterExpanded = !appSession.isControlCenterExpanded;
              }
            }}
            title="Centro de Control de Trabajo"
            class={`w-full flex items-center ${isCompactSidebar ? 'justify-center px-2' : 'justify-between px-3.5'} py-2.5 rounded-lg transition-colors cursor-pointer ${
              isCompactSidebar && (appSession.activeView === 'orders' || appSession.activeView === 'technicians' || appSession.activeView === 'field_visibility' || appSession.activeView === 'map')
                ? 'bg-[#0080FF] text-white font-semibold'
                : (appSession.activeView === 'orders' || appSession.activeView === 'technicians' || appSession.activeView === 'field_visibility' || appSession.activeView === 'map')
                  ? appSession.isDarkMode
                    ? 'text-white font-semibold hover:bg-white/[0.06]'
                    : 'text-slate-900 font-semibold hover:bg-slate-100'
                  : appSession.isDarkMode
                    ? 'text-slate-300 hover:bg-white/[0.06] hover:text-white'
                    : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
            }`}
          >
            <div class="flex items-center gap-3 min-w-0">
              <svg class={`w-4 h-4 flex-shrink-0 ${(appSession.activeView === 'orders' || appSession.activeView === 'technicians' || appSession.activeView === 'field_visibility' || appSession.activeView === 'map') ? 'text-[#0080FF]' : ''}`} fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 5H7a2 2 0 00-2 2v12a2 2 0 002 2h10a2 2 0 002-2V7a2 2 0 00-2-2h-2M9 5a2 2 0 002 2h2a2 2 0 002-2M9 5a2 2 0 012-2h2a2 2 0 012 2m-3 7h3m-3 4h3m-6-4h.01M9 16h.01"></path></svg>
              {#if !isCompactSidebar}
                <span class="truncate text-left">Centro de Control de Trabajo</span>
              {/if}
            </div>
            {#if !isCompactSidebar}
              <svg class={`w-3.5 h-3.5 flex-shrink-0 opacity-70 transition-transform duration-150 ${appSession.isControlCenterExpanded ? 'rotate-180' : ''}`} fill="none" stroke="currentColor" viewBox="0 0 24 24">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.2" d="M19 9l-7 7-7-7"></path>
              </svg>
            {/if}
          </button>

          {#if !isCompactSidebar && appSession.isControlCenterExpanded}
            <div class={`ml-4 pl-3 border-l space-y-1.5 py-1 ${appSession.isDarkMode ? 'border-slate-800/80' : 'border-slate-200'}`}>
              {#if appSession.canViewOrders}
                <button
                  type="button"
                  onclick={() => { appSession.activeView = 'orders'; if ((ordersStore.orders.length === 0 || appSession.ordersStale) && !ordersStore.ordersLoading) ordersStore.loadOrders(); appSession.closeMobileSidebar(); }}
                  title="Órdenes de Trabajo (OT)"
                  class={`w-full flex items-center justify-between px-3 py-2 rounded-lg text-xs transition-colors cursor-pointer ${
                    appSession.activeView === 'orders'
                      ? 'bg-[#0080FF] text-white font-semibold'
                      : appSession.isDarkMode
                        ? 'text-slate-400 hover:bg-white/[0.06] hover:text-white'
                        : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
                  }`}
                >
                  <div class="flex items-center gap-2.5 min-w-0">
                    <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12h6m-6 4h6m2 5H7a2 2 0 01-2-2V5a2 2 0 012-2h5.586a1 1 0 01.707.293l5.414 5.414a1 1 0 01.293.707V19a2 2 0 01-2 2z"></path></svg>
                    <span class="truncate">Control de Órdenes</span>
                  </div>
                  {#if ordersStore.totalOrders > 0}
                    <span
                      data-sidebar-active-badge={appSession.activeView === 'orders' ? 'true' : undefined}
                      class={`text-[10px] px-2 py-0.5 rounded-full font-semibold tabular-nums leading-none ${appSession.activeView === 'orders' ? 'bg-white/20 text-white' : 'bg-[#0080FF]/15 text-[#0080FF]'}`}
                    >
                      {ordersStore.totalOrders}
                    </span>
                  {/if}
                </button>
              {/if}

              {#if appSession.canViewTechMonitor}
                <button
                  type="button"
                  onclick={() => { appSession.activeView = 'technicians'; catalogsStore.loadTechnicians(); appSession.closeMobileSidebar(); }}
                  title="Monitoreo Operativo de Técnicos"
                  class={`w-full flex items-center justify-between px-3 py-2 rounded-lg text-xs transition-colors cursor-pointer ${
                    appSession.activeView === 'technicians'
                      ? 'bg-[#0080FF] text-white font-semibold'
                      : appSession.isDarkMode
                        ? 'text-slate-400 hover:bg-white/[0.06] hover:text-white'
                        : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
                  }`}
                >
                  <div class="flex items-center gap-2.5 min-w-0">
                    <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6.5 10V8.5a5.5 5.5 0 0111 0V10" />
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 3v3" />
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4.5 10h15" />
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M8.5 10v1.25a3.5 3.5 0 007 0V10" />
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5.5 20.5a6.5 6.5 0 0113 0" />
                    </svg>
                    <span class="truncate">Monitoreo Técnicos</span>
                  </div>
                  {#if catalogsStore.technicians.length > 0}
                    <span
                      data-sidebar-active-badge={appSession.activeView === 'technicians' ? 'true' : undefined}
                      class={`text-[10px] px-2 py-0.5 rounded-full font-semibold tabular-nums leading-none ${appSession.activeView === 'technicians' ? 'bg-white/20 text-white' : 'bg-emerald-500/15 text-emerald-400'}`}
                    >
                      {catalogsStore.technicians.length}
                    </span>
                  {/if}
                </button>
              {/if}

              {#if appSession.canViewFieldVisibility}
                <button
                  type="button"
                  data-testid="sidebar-field-visibility"
                  onclick={() => { appSession.activeView = 'field_visibility'; appSession.closeMobileSidebar(); }}
                  title="Visibilidad en Campo (OT asignadas a técnicos y empresas)"
                  class={`w-full flex items-center justify-between px-3 py-2 rounded-lg text-xs transition-colors cursor-pointer ${
                    appSession.activeView === 'field_visibility'
                      ? 'bg-[#0080FF] text-white font-semibold'
                      : appSession.isDarkMode
                        ? 'text-slate-400 hover:bg-white/[0.06] hover:text-white'
                        : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
                  }`}
                >
                  <div class="flex items-center gap-2.5 min-w-0">
                    <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15 12a3 3 0 11-6 0 3 3 0 016 0z" />
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M2.458 12C3.732 7.943 7.523 5 12 5c4.478 0 8.268 2.943 9.542 7-1.274 4.057-5.064 7-9.542 7-4.477 0-8.268-2.943-9.542-7z" />
                    </svg>
                    <span class="truncate">Visibilidad en Campo</span>
                  </div>
                  {#if ordersStore.countProgramadas > 0}
                    <span
                      data-sidebar-active-badge={appSession.activeView === 'field_visibility' ? 'true' : undefined}
                      class={`text-[10px] px-2 py-0.5 rounded-full font-semibold tabular-nums leading-none ${appSession.activeView === 'field_visibility' ? 'bg-white/20 text-white' : 'bg-sky-500/15 text-sky-400'}`}
                    >
                      {ordersStore.countProgramadas}
                    </span>
                  {/if}
                </button>
              {/if}

              {#if appSession.canViewCoverageMap}
                <button
                  type="button"
                  onclick={() => { appSession.activeView = 'map'; catalogsStore.loadSectors(); appSession.closeMobileSidebar(); }}
                  title="Mapa Interactivo de Cobertura y Sectorización"
                  class={`w-full flex items-center justify-between px-2.5 py-2 lg:py-1.5 rounded-lg text-[11px] transition-colors cursor-pointer ${
                    appSession.activeView === 'map'
                      ? 'bg-[#0080FF] text-white font-semibold'
                      : appSession.isDarkMode
                        ? 'text-slate-400 hover:bg-white/[0.06] hover:text-white'
                        : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
                  }`}
                >
                  <div class="flex items-center gap-2.5 min-w-0">
                    <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                      <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 20l-5.447-2.724A1 1 0 013 16.382V5.618a1 1 0 011.447-.894L9 7m0 13l6-3m-6 3V7m6 10l4.553 2.276A1 1 0 0021 18.382V7.618a1 1 0 00-.553-.894L15 4m0 13V4m0 0L9 7"/>
                    </svg>
                    <span class="truncate">Mapa Cobertura</span>
                  </div>
                  {#if catalogsStore.sectors.length > 0}
                    <span
                      data-sidebar-active-badge={appSession.activeView === 'map' ? 'true' : undefined}
                      class={`text-[10px] px-2 py-0.5 rounded-full font-semibold tabular-nums leading-none ${appSession.activeView === 'map' ? 'bg-white/20 text-white' : 'bg-sky-500/15 text-sky-400'}`}
                    >
                      {catalogsStore.sectors.length}
                    </span>
                  {/if}
                </button>
              {/if}
            </div>
          {:else if isCompactSidebar && (appSession.activeView === 'orders' || appSession.activeView === 'technicians' || appSession.activeView === 'field_visibility' || appSession.activeView === 'map')}
            {#if appSession.canViewOrders}
              <button
                type="button"
                onclick={() => { appSession.activeView = 'orders'; if ((ordersStore.orders.length === 0 || appSession.ordersStale) && !ordersStore.ordersLoading) ordersStore.loadOrders(); appSession.closeMobileSidebar(); }}
                title="Control de Órdenes"
                class={`w-full flex items-center justify-center px-2 py-2.5 rounded-lg transition-colors cursor-pointer ${
                  appSession.activeView === 'orders'
                    ? 'bg-[#0080FF] text-white font-semibold'
                    : appSession.isDarkMode ? 'text-slate-300 hover:bg-white/[0.06] hover:text-white' : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
                }`}
              >
                <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12h6m-6 4h6m2 5H7a2 2 0 01-2-2V5a2 2 0 012-2h5.586a1 1 0 01.707.293l5.414 5.414a1 1 0 01.293.707V19a2 2 0 01-2 2z"></path></svg>
              </button>
            {/if}
            {#if appSession.canViewTechMonitor}
              <button
                type="button"
                onclick={() => { appSession.activeView = 'technicians'; catalogsStore.loadTechnicians(); appSession.closeMobileSidebar(); }}
                title="Monitoreo Operativo de Técnicos"
                class={`w-full flex items-center justify-center px-2 py-2.5 rounded-lg transition-colors cursor-pointer ${
                  appSession.activeView === 'technicians'
                    ? 'bg-[#0080FF] text-white font-semibold'
                    : appSession.isDarkMode ? 'text-slate-300 hover:bg-white/[0.06] hover:text-white' : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
                }`}
              >
                <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M6.5 10V8.5a5.5 5.5 0 0111 0V10" />
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 3v3" />
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4.5 10h15" />
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M8.5 10v1.25a3.5 3.5 0 007 0V10" />
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5.5 20.5a6.5 6.5 0 0113 0" />
                </svg>
              </button>
            {/if}
            {#if appSession.canViewFieldVisibility}
              <button
                type="button"
                onclick={() => { appSession.activeView = 'field_visibility'; appSession.closeMobileSidebar(); }}
                title="Visibilidad en Campo"
                class={`w-full flex items-center justify-center px-2 py-2.5 rounded-lg transition-colors cursor-pointer ${
                  appSession.activeView === 'field_visibility'
                    ? 'bg-[#0080FF] text-white font-semibold'
                    : appSession.isDarkMode ? 'text-slate-300 hover:bg-white/[0.06] hover:text-white' : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
                }`}
              >
                <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15 12a3 3 0 11-6 0 3 3 0 016 0z" />
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M2.458 12C3.732 7.943 7.523 5 12 5c4.478 0 8.268 2.943 9.542 7-1.274 4.057-5.064 7-9.542 7-4.477 0-8.268-2.943-9.542-7z" />
                </svg>
              </button>
            {/if}
            {#if appSession.canViewCoverageMap}
              <button
                type="button"
                onclick={() => { appSession.activeView = 'map'; catalogsStore.loadSectors(); appSession.closeMobileSidebar(); }}
                title="Mapa de Cobertura y Sectorización"
                class={`w-full flex items-center justify-center px-2 py-2.5 rounded-lg transition-colors cursor-pointer ${
                  appSession.activeView === 'map'
                    ? 'bg-[#0080FF] text-white font-semibold'
                    : appSession.isDarkMode ? 'text-slate-300 hover:bg-white/[0.06] hover:text-white' : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
                }`}
              >
                <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 20l-5.447-2.724A1 1 0 013 16.382V5.618a1 1 0 011.447-.894L9 7m0 13l6-3m-6 3V7m6 10l4.553 2.276A1 1 0 0021 18.382V7.618a1 1 0 00-.553-.894L15 4m0 13V4m0 0L9 7"/>
                </svg>
              </button>
            {/if}
          {/if}
        </div>
        {/if}

        <!-- 2B. CHECKLISTS E INSPECCIONES DE TÉCNICOS -->
        {#if appSession.canViewChecklists}
          <div class="space-y-1.5">
            <button
              type="button"
              onclick={() => {
                if (isCompactSidebar) {
                  appSession.activeView = 'checklists';
                  appSession.checklistSubtab = appSession.getFirstAllowedChecklistSubtab();
                  catalogsStore.loadTechnicians();
                  appSession.closeMobileSidebar();
                } else if (appSession.activeView !== 'checklists') {
                  appSession.activeView = 'checklists';
                  appSession.checklistSubtab = appSession.getFirstAllowedChecklistSubtab();
                  appSession.isChecklistsExpanded = true;
                  catalogsStore.loadTechnicians();
                } else {
                  appSession.isChecklistsExpanded = !appSession.isChecklistsExpanded;
                }
              }}
              title="Inspecciones y Checklists de Técnicos"
              class={`w-full flex items-center ${isCompactSidebar ? 'justify-center px-2 relative' : 'justify-between px-3.5'} py-2.5 rounded-lg transition-colors cursor-pointer ${
                isCompactSidebar && appSession.activeView === 'checklists'
                  ? 'bg-[#0080FF] text-white font-semibold'
                  : appSession.activeView === 'checklists'
                    ? appSession.isDarkMode
                      ? 'text-white font-semibold hover:bg-white/[0.06]'
                      : 'text-slate-900 font-semibold hover:bg-slate-100'
                    : appSession.isDarkMode
                      ? 'text-slate-300 hover:bg-white/[0.06] hover:text-white'
                      : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
              }`}
            >
              <div class="flex items-center gap-3 min-w-0">
                <svg class={`w-4 h-4 flex-shrink-0 ${appSession.activeView === 'checklists' ? 'text-[#0080FF]' : ''}`} fill="none" stroke="currentColor" viewBox="0 0 24 24">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 5H7a2 2 0 00-2 2v12a2 2 0 002 2h10a2 2 0 002-2V7a2 2 0 00-2-2h-2M9 5a2 2 0 002 2h2a2 2 0 002-2M9 5a2 2 0 012-2h2a2 2 0 012 2m-6 9l2 2 4-4" />
                </svg>
                {#if !isCompactSidebar}
                  <span class="truncate text-left">Inspecciones y Checklists</span>
                {/if}
              </div>
              {#if !isCompactSidebar}
                <div class="flex items-center gap-1.5 flex-shrink-0">
                  {#if alertsStore.checklistsNavBadgeCount > 0 && !appSession.isChecklistsExpanded}
                    <span
                      class={`text-[10px] px-1.5 py-0.5 rounded-full font-semibold tabular-nums leading-none ${
                        appSession.canApproveChecklistReopen
                          ? 'bg-amber-400/90 text-slate-950'
                          : 'bg-sky-500 text-white'
                      }`}
                      title={appSession.canApproveChecklistReopen ? 'Solicitudes de reapertura pendientes' : 'Resoluciones de reapertura sin leer'}
                    >
                      {alertsStore.checklistsNavBadgeCount}
                    </span>
                  {/if}
                  <svg class={`w-3.5 h-3.5 opacity-70 transition-transform duration-150 ${appSession.isChecklistsExpanded ? 'rotate-180' : ''}`} fill="none" stroke="currentColor" viewBox="0 0 24 24">
                    <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.2" d="M19 9l-7 7-7-7"></path>
                  </svg>
                </div>
              {:else if alertsStore.checklistsNavBadgeCount > 0}
                <span
                  class={`absolute top-1 right-1 text-[9px] px-1 py-0 rounded-full font-semibold tabular-nums leading-none ${
                    appSession.canApproveChecklistReopen
                      ? 'bg-amber-400/90 text-slate-950'
                      : 'bg-sky-500 text-white'
                  }`}
                >
                  {alertsStore.checklistsNavBadgeCount}
                </span>
              {/if}
            </button>

            {#if !isCompactSidebar && appSession.isChecklistsExpanded}
              <div class={`ml-4 pl-3 border-l space-y-1.5 py-1 ${appSession.isDarkMode ? 'border-slate-800/80' : 'border-slate-200'}`}>
                {#if appSession.canApplyChecklists}
                  <button
                    type="button"
                    onclick={() => { appSession.activeView = 'checklists'; appSession.checklistSubtab = 'apply'; catalogsStore.loadTechnicians(); appSession.closeMobileSidebar(); }}
                    class={`w-full flex items-center gap-2.5 px-3 py-2 rounded-lg text-xs transition-colors cursor-pointer ${
                      appSession.activeView === 'checklists' && appSession.checklistSubtab === 'apply'
                        ? 'bg-[#0080FF] text-white font-semibold'
                        : appSession.isDarkMode
                          ? 'text-slate-400 hover:bg-white/[0.06] hover:text-white'
                          : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
                    }`}
                  >
                    <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M11 5H6a2 2 0 00-2 2v11a2 2 0 002 2h11a2 2 0 002-2v-5m-1.414-9.414a2 2 0 112.828 2.828L11.828 15H9v-2.828l8.586-8.586z"/></svg>
                    <span class="truncate">Aplicar en Campo</span>
                  </button>
                {/if}

                <button
                  type="button"
                  onclick={() => { appSession.activeView = 'checklists'; appSession.checklistSubtab = 'history'; catalogsStore.loadTechnicians(); appSession.closeMobileSidebar(); }}
                  class={`w-full flex items-center justify-between gap-2 px-3 py-2 rounded-lg text-xs transition-colors cursor-pointer ${
                    appSession.activeView === 'checklists' && appSession.checklistSubtab === 'history'
                      ? 'bg-[#0080FF] text-white font-semibold'
                      : appSession.isDarkMode
                        ? 'text-slate-400 hover:bg-white/[0.06] hover:text-white'
                        : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
                  }`}
                >
                  <div class="flex items-center gap-2.5 min-w-0">
                    <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 17v-2m3 2v-4m3 4v-6m2 10H7a2 2 0 01-2-2V5a2 2 0 012-2h5.586a1 1 0 01.707.293l5.414 5.414a1 1 0 01.293.707V19a2 2 0 01-2 2z"/></svg>
                    <span class="truncate">Historial y Ranking</span>
                  </div>
                  {#if alertsStore.checklistsNavBadgeCount > 0}
                    <span
                      data-sidebar-active-badge={appSession.activeView === 'checklists' && appSession.checklistSubtab === 'history' ? 'true' : undefined}
                      class={`text-[10px] px-1.5 py-0.5 rounded-full font-semibold tabular-nums leading-none flex-shrink-0 ${
                        appSession.activeView === 'checklists' && appSession.checklistSubtab === 'history'
                          ? 'bg-white/20 text-white'
                          : appSession.canApproveChecklistReopen
                            ? 'bg-amber-400/90 text-slate-950'
                            : 'bg-sky-500 text-white'
                      }`}
                    >
                      {alertsStore.checklistsNavBadgeCount}
                    </span>
                  {/if}
                </button>

                {#if appSession.canManageChecklistTemplates}
                  <button
                    type="button"
                    onclick={() => { appSession.activeView = 'checklists'; appSession.checklistSubtab = 'config'; appSession.closeMobileSidebar(); }}
                    class={`w-full flex items-center gap-2.5 px-3 py-2 rounded-lg text-xs transition-colors cursor-pointer ${
                      appSession.activeView === 'checklists' && appSession.checklistSubtab === 'config'
                        ? 'bg-[#0080FF] text-white font-semibold'
                        : appSession.isDarkMode
                          ? 'text-slate-400 hover:bg-white/[0.06] hover:text-white'
                          : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
                    }`}
                  >
                    <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 6V4m0 2a2 2 0 100 4m0-4a2 2 0 110 4m-6 8a2 2 0 100-4m0 4a2 2 0 110-4m0 4v2m0-6V4m6 6v10m6-2a2 2 0 100-4m0 4a2 2 0 110-4m0 4v2m0-6V4"/></svg>
                    <span class="truncate">Plantillas y Puntajes</span>
                  </button>
                {/if}
              </div>
            {/if}
          </div>
        {/if}

        <!-- 3. INGESTIÓN Y SOLICITUDES -->
        {#if appSession.canViewImport || appSession.canMoveOutOfEnse}
          <button 
            type="button"
            onclick={() => {
              appSession.activeView = 'import';
              if (!appSession.canViewImport) {
                importStore.activeImportSubtab = 'outside_requests';
              }
              if (appSession.canViewImport) {
                importStore.loadLastSweep();
                importStore.loadSystemSweeps();
              }
              void importStore.loadOutsideEnseRequests();
              appSession.closeMobileSidebar();
            }}
            title="Ingestión de Órdenes y Solicitudes Fuera de Área"
            class={`w-full flex items-center ${isCompactSidebar ? 'justify-center px-2 relative' : 'justify-between px-3.5'} gap-2.5 py-2.5 rounded-lg transition-colors cursor-pointer ${
              appSession.activeView === 'import' 
                ? 'bg-[#0080FF] text-white font-semibold' 
                : appSession.isDarkMode 
                  ? 'text-slate-300 hover:bg-white/[0.06] hover:text-white' 
                  : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
            }`}
          >
            <div class="flex items-center gap-3 min-w-0">
              <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M4 16v1a3 3 0 003 3h10a3 3 0 003-3v-1m-4-8l-4-4m0 0L8 8m4-4v12"></path></svg>
              {#if !isCompactSidebar}
                <span class="truncate">Ingestión y Solicitudes</span>
              {/if}
            </div>
            {#if alertsStore.importNavBadgeCount > 0}
              <span
                data-sidebar-active-badge={appSession.activeView === 'import' ? 'true' : undefined}
                class={`text-[10px] px-2 py-0.5 rounded-full font-semibold tabular-nums leading-none flex-shrink-0 ${
                  isCompactSidebar ? 'absolute top-1 right-1 px-1 py-0 text-[9px]' : ''
                } ${
                  appSession.activeView === 'import'
                    ? 'bg-white/20 text-white'
                    : appSession.canMoveOutOfEnse
                      ? 'bg-amber-500 text-slate-950 animate-pulse'
                      : 'bg-rose-500 text-white animate-pulse'
                }`}
                title={appSession.canMoveOutOfEnse ? 'Solicitudes Fuera de Área pendientes por revisar' : 'Resoluciones de solicitudes sin leer'}
              >
                {alertsStore.importNavBadgeCount}
              </span>
            {/if}
          </button>
        {/if}

        <!-- 4. NIVELES Y USUARIOS -->
        {#if appSession.currentUser?.can_view_security_module}
          <button
            type="button"
            onclick={() => { appSession.activeView = 'access_control'; appSession.closeMobileSidebar(); }}
            title="Niveles de Acceso Modulares y Usuarios"
            class={`w-full flex items-center ${isCompactSidebar ? 'justify-center px-2' : 'justify-start px-3.5'} gap-3 py-2.5 rounded-lg transition-colors cursor-pointer ${
              appSession.activeView === 'access_control'
                ? 'bg-[#0080FF] text-white font-semibold'
                : appSession.isDarkMode
                  ? 'text-slate-300 hover:bg-white/[0.06] hover:text-white'
                  : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
            }`}
          >
            <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 15v2m-6 4h12a2 2 0 002-2v-6a2 2 0 00-2-2H6a2 2 0 00-2 2v6a2 2 0 002 2zm10-10V7a4 4 0 00-8 0v4h8z" />
            </svg>
            {#if !isCompactSidebar}
              <span class="truncate">Niveles y Usuarios</span>
            {/if}
          </button>
        {/if}

        <!-- 5. LOGS DE ACTIVIDAD -->
        {#if appSession.canViewActivityLogs}
          <button
            type="button"
            onclick={() => { appSession.activeView = 'logs'; appSession.closeMobileSidebar(); }}
            title="Logs de Actividad del Sistema (SmartOLT)"
            class={`w-full flex items-center ${isCompactSidebar ? 'justify-center px-2' : 'justify-start px-3.5'} gap-3 py-2.5 rounded-lg transition-colors cursor-pointer ${
              appSession.activeView === 'logs'
                ? 'bg-[#0080FF] text-white font-semibold'
                : appSession.isDarkMode
                  ? 'text-slate-300 hover:bg-white/[0.06] hover:text-white'
                  : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
            }`}
          >
            <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24">
              <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12h6m-6 4h6m2 5H7a2 2 0 01-2-2V5a2 2 0 012-2h5.586a1 1 0 01.707.293l5.414 5.414a1 1 0 01.293.707V19a2 2 0 01-2 2z" />
            </svg>
            {#if !isCompactSidebar}
              <span class="truncate">Logs de Actividad</span>
            {/if}
          </button>
        {/if}

        <!-- 6. CONFIGURACIONES ADMIN -->
        {#if appSession.canViewAnyAdminCatalogs}
          <div class="space-y-1.5">
            <button 
              type="button"
              onclick={() => {
                if (isCompactSidebar) {
                  const targetScope =
                    appSession.adminScope === 'governance' && appSession.canViewGovernance
                      ? 'governance'
                      : appSession.canViewCatalogsMasters
                        ? 'masters'
                        : 'governance';
                  appSession.adminScope = targetScope;
                  appSession.activeView = 'catalogs';
                  appSession.adminCatalogSubtab = targetScope === 'governance' ? appSession.adminGovSubtab : appSession.adminMasterSubtab;
                  catalogsStore.loadStatuses();
                  appSession.closeMobileSidebar();
                } else if (appSession.activeView !== 'catalogs') {
                  const targetScope =
                    appSession.adminScope === 'governance' && appSession.canViewGovernance
                      ? 'governance'
                      : appSession.canViewCatalogsMasters
                        ? 'masters'
                        : 'governance';
                  appSession.adminScope = targetScope;
                  appSession.activeView = 'catalogs';
                  appSession.isAdminExpanded = true;
                  appSession.adminCatalogSubtab = targetScope === 'governance' ? appSession.adminGovSubtab : appSession.adminMasterSubtab;
                  catalogsStore.loadStatuses();
                } else {
                  appSession.isAdminExpanded = !appSession.isAdminExpanded;
                }
              }}
              title="Configuraciones Admin"
              class={`w-full flex items-center ${isCompactSidebar ? 'justify-center px-2 relative' : 'justify-between px-3.5'} py-2.5 rounded-lg transition-colors cursor-pointer ${
                isCompactSidebar && appSession.activeView === 'catalogs' && appSession.adminScope === 'masters'
                  ? 'bg-[#0080FF] text-white font-semibold'
                  : appSession.activeView === 'catalogs'
                    ? appSession.isDarkMode
                      ? 'text-white font-semibold hover:bg-white/[0.06]'
                      : 'text-slate-900 font-semibold hover:bg-slate-100'
                    : appSession.isDarkMode 
                      ? 'text-slate-300 hover:bg-white/[0.06] hover:text-white' 
                      : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
              }`}
            >
              <div class="flex items-center gap-3 min-w-0">
                <svg class={`w-4 h-4 flex-shrink-0 ${appSession.activeView === 'catalogs' ? 'text-[#0080FF]' : ''}`} fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M10.325 4.317c.426-1.756 2.924-1.756 3.35 0a1.724 1.724 0 002.573 1.066c1.543-.94 3.31.826 2.37 2.37a1.724 1.724 0 001.065 2.572c1.756.426 1.756 2.924 0 3.35a1.724 1.724 0 00-1.066 2.573c.94 1.543-.826 3.31-2.37 2.37a1.724 1.724 0 00-2.572 1.065c-.426 1.756-2.924 1.756-3.35 0a1.724 1.724 0 00-2.573-1.066c-1.543.94-3.31-.826-2.37-2.37a1.724 1.724 0 00-1.065-2.572c-1.756-.426-1.756-2.924 0-3.35a1.724 1.724 0 001.066-2.573c-.94-1.543.826-3.31 2.37-2.37.996.608 2.296.07 2.572-1.065z"></path><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M15 12a3 3 0 11-6 0 3 3 0 016 0z"></path></svg>
                {#if !isCompactSidebar}
                  <span class="truncate text-left">Configuraciones Admin</span>
                {/if}
              </div>
              {#if !isCompactSidebar}
                <svg class={`w-3.5 h-3.5 flex-shrink-0 opacity-70 transition-transform duration-150 ${appSession.isAdminExpanded ? 'rotate-180' : ''}`} fill="none" stroke="currentColor" viewBox="0 0 24 24">
                  <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2.2" d="M19 9l-7 7-7-7"></path>
                </svg>
              {/if}
            </button>

            {#if !isCompactSidebar && appSession.isAdminExpanded}
              <div class={`ml-4 pl-3 border-l space-y-1.5 py-1 ${appSession.isDarkMode ? 'border-slate-800/80' : 'border-slate-200'}`}>
                {#if appSession.canViewCatalogsMasters}
                  <button
                    type="button"
                    onclick={() => { appSession.activeView = 'catalogs'; appSession.adminScope = 'masters'; appSession.adminCatalogSubtab = appSession.adminMasterSubtab; catalogsStore.loadStatuses(); appSession.closeMobileSidebar(); }}
                    title="Catálogos Maestros Operativos"
                    class={`w-full flex items-center justify-between px-3 py-2 rounded-lg text-xs transition-colors cursor-pointer ${
                      appSession.activeView === 'catalogs' && appSession.adminScope === 'masters'
                        ? 'bg-[#0080FF] text-white font-semibold'
                        : appSession.isDarkMode
                          ? 'text-slate-400 hover:bg-white/[0.06] hover:text-white'
                          : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
                    }`}
                  >
                    <div class="flex items-center gap-2.5 min-w-0">
                      <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M19 11H5m14 0a2 2 0 012 2v6a2 2 0 01-2 2H5a2 2 0 01-2-2v-6a2 2 0 012-2m14 0V9a2 2 0 00-2-2M5 11V9a2 2 0 012-2m0 0V5a2 2 0 012-2h6a2 2 0 012 2v2M7 7h10"/></svg>
                      <span class="truncate">Catálogos Maestros</span>
                    </div>
                    <span
                      data-sidebar-active-badge={appSession.activeView === 'catalogs' && appSession.adminScope === 'masters' ? 'true' : undefined}
                      class={`text-[10px] px-2 py-0.5 rounded-full font-semibold tabular-nums leading-none ${
                        appSession.activeView === 'catalogs' && appSession.adminScope === 'masters' ? 'bg-white/20 text-white' : 'bg-sky-500/15 text-sky-400'
                      }`}
                    >
                      {catalogsStore.technicians.length}
                    </span>
                  </button>
                {/if}

                {#if appSession.canViewGovernance}
                  <button
                    type="button"
                    onclick={() => { appSession.activeView = 'catalogs'; appSession.adminScope = 'governance'; appSession.adminCatalogSubtab = appSession.adminGovSubtab; catalogsStore.loadSystems(); catalogsStore.loadStatuses(); appSession.closeMobileSidebar(); }}
                    title="Gobernanza e Integraciones Multisistema"
                    class={`w-full flex items-center justify-between px-3 py-2 rounded-lg text-xs transition-colors cursor-pointer ${
                      appSession.activeView === 'catalogs' && appSession.adminScope === 'governance'
                        ? 'bg-[#0080FF] text-white font-semibold'
                        : appSession.isDarkMode
                          ? 'text-slate-400 hover:bg-white/[0.06] hover:text-white'
                          : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
                    }`}
                  >
                    <div class="flex items-center gap-2.5 min-w-0">
                      <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12l2 2 4-4m5.618-4.016A11.955 11.955 0 0112 2.944a11.955 11.955 0 01-8.618 3.04A12.02 12.02 0 003 9c0 5.591 3.824 10.29 9 11.622 5.176-1.332 9-6.03 9-11.622 0-1.042-.133-2.052-.382-3.016z"/></svg>
                      <span class="truncate">Gobernanza & Integ.</span>
                    </div>
                    {#if (catalogsStore.unlinkedJirehBasesCount + catalogsStore.unlinkedJirehTechCount + catalogsStore.unlinkedColoniasCount + catalogsStore.unlinkedStatusMappingsCount) > 0}
                      <span
                        data-sidebar-active-badge={appSession.activeView === 'catalogs' && appSession.adminScope === 'governance' ? 'true' : undefined}
                        class={`text-[10px] px-2 py-0.5 rounded-full font-semibold tabular-nums leading-none ${
                          appSession.activeView === 'catalogs' && appSession.adminScope === 'governance' ? 'bg-white/20 text-white' : 'bg-amber-500/15 text-amber-400'
                        }`}
                      >
                        {catalogsStore.unlinkedJirehBasesCount + catalogsStore.unlinkedJirehTechCount + catalogsStore.unlinkedColoniasCount + catalogsStore.unlinkedStatusMappingsCount}
                      </span>
                    {:else}
                      <span
                        data-sidebar-active-badge={appSession.activeView === 'catalogs' && appSession.adminScope === 'governance' ? 'true' : undefined}
                        class={`text-[10px] px-2 py-0.5 rounded-full font-semibold leading-none ${
                          appSession.activeView === 'catalogs' && appSession.adminScope === 'governance' ? 'bg-white/20 text-white' : 'bg-emerald-500/15 text-emerald-400'
                        }`}
                      >
                        OK
                      </span>
                    {/if}
                  </button>
                {/if}
              </div>
            {:else if isCompactSidebar && appSession.activeView === 'catalogs' && appSession.canViewGovernance}
              <button
                type="button"
                onclick={() => { appSession.activeView = 'catalogs'; appSession.adminScope = 'governance'; appSession.adminCatalogSubtab = appSession.adminGovSubtab; catalogsStore.loadSystems(); catalogsStore.loadStatuses(); appSession.closeMobileSidebar(); }}
                title="Configuraciones Admin · Gobernanza e Integraciones"
                class={`w-full flex items-center justify-center px-2 py-2.5 rounded-lg transition-colors cursor-pointer ${
                  appSession.activeView === 'catalogs' && appSession.adminScope === 'governance'
                    ? 'bg-[#0080FF] text-white font-semibold'
                    : appSession.isDarkMode
                      ? 'text-slate-300 hover:bg-white/[0.06] hover:text-white'
                      : 'text-slate-600 hover:bg-slate-100 hover:text-slate-900'
                }`}
              >
                <svg class="w-4 h-4 flex-shrink-0" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M9 12l2 2 4-4m5.618-4.016A11.955 11.955 0 0112 2.944a11.955 11.955 0 01-8.618 3.04A12.02 12.02 0 003 9c0 5.591 3.824 10.29 9 11.622 5.176-1.332 9-6.03 9-11.622 0-1.042-.133-2.052-.382-3.016z"/></svg>
              </button>
            {/if}
          </div>
        {/if}
      </nav>
    </div>

    <!-- DETALLE VISUAL LATERAL NAVIDEÑO (SOLO EN TEMA NAVIDAD Y SIDEBAR EXPANDIDO) -->
    {#if !isCompactSidebar && appSession.activeThemeId === 'christmas'}
      <div
        class={`flex-shrink-0 px-2 pt-1.5 border-t pointer-events-none select-none overflow-hidden ${
          appSession.isDarkMode
            ? 'border-slate-800/80 bg-gradient-to-b from-[#0b1326] to-[#111a2e]'
            : 'border-sky-100 bg-gradient-to-b from-[#eef6ff] to-white'
        }`}
        aria-hidden="true"
      >
        <svg class="w-full h-14 block" viewBox="0 0 240 60" fill="none" xmlns="http://www.w3.org/2000/svg">
          <!-- Copitos sutiles de fondo -->
          <circle cx="22" cy="14" r="1.8" fill="#FFFFFF" />
          <circle cx="78" cy="10" r="1.5" fill="#FFFFFF" />
          <circle cx="158" cy="12" r="2" fill="#FFFFFF" />
          <circle cx="220" cy="16" r="1.5" fill="#FFFFFF" />

          <!-- Santa Claus lateral -->
          <g transform="translate(18, 12)">
            <!-- Cuerpo rojo -->
            <path d="M8 38 C8 27, 36 27, 36 38 Z" fill="#C81E2B" />
            <rect x="9" y="34" width="26" height="3.5" fill="#1E293B" />
            <rect x="19" y="33.5" width="6" height="4.5" rx="0.8" fill="#FBBF24" />
            <!-- Cabeza y barba -->
            <circle cx="22" cy="20" r="7.5" fill="#FDE2C8" />
            <path d="M13 21 C13 31, 31 31, 31 21 C28 24, 16 24, 13 21 Z" fill="#FFFFFF" />
            <circle cx="19.5" cy="19" r="1" fill="#1E293B" />
            <circle cx="24.5" cy="19" r="1" fill="#1E293B" />
            <circle cx="22" cy="21" r="1.5" fill="#FB7185" />
            <!-- Gorrito Santa -->
            <path d="M14 15 C16 6, 26 5, 31 11 L28 15 Z" fill="#C81E2B" />
            <rect x="13" y="13.5" width="17" height="3.5" rx="1.75" fill="#FFFFFF" />
            <circle cx="32" cy="11.5" r="2.5" fill="#FFFFFF" />
          </g>

          <!-- Pinito de Navidad nevado -->
          <g transform="translate(96, 6)">
            <rect x="20" y="39" width="6" height="7" fill="#78350F" />
            <polygon points="23,22 6,41 40,41" fill="#166534" />
            <polygon points="23,13 9,30 37,30" fill="#15803D" />
            <polygon points="23,5 13,19 33,19" fill="#16A34A" />
            <!-- Nieve en las ramas -->
            <path d="M13 19 Q18 16 23 18 Q28 16 33 19 L30 16 L23 14 L16 16 Z" fill="#FFFFFF" opacity="0.92" />
            <path d="M10 30 Q16 27 23 29 Q30 27 36 30 L33 27 L23 25 L13 27 Z" fill="#FFFFFF" opacity="0.88" />
            <!-- Esferas rojas y blancas -->
            <circle cx="19" cy="24" r="1.7" fill="#DC2626" />
            <circle cx="28" cy="26" r="1.7" fill="#FFFFFF" />
            <circle cx="16" cy="36" r="1.8" fill="#FFFFFF" />
            <circle cx="26" cy="35" r="1.8" fill="#DC2626" />
            <circle cx="31" cy="38" r="1.5" fill="#FBBF24" />
            <!-- Estrella -->
            <polygon points="23,0 24.4,3.4 28,3.6 25.2,5.8 26.1,9.3 23,7.3 19.9,9.3 20.8,5.8 18,3.6 21.6,3.4" fill="#FBBF24" />
          </g>

          <!-- Muñequito de nieve -->
          <g transform="translate(172, 11)">
            <!-- Cuerpo -->
            <circle cx="22" cy="34" r="9.5" fill="#FFFFFF" stroke="#CBD5E1" stroke-width="0.9" />
            <circle cx="22" cy="20" r="6.8" fill="#FFFFFF" stroke="#CBD5E1" stroke-width="0.9" />
            <!-- Bufanda roja -->
            <rect x="16" y="25" width="12" height="3.2" rx="1.5" fill="#C81E2B" />
            <path d="M24 27 L27.5 34 L24.5 34.8 L21.8 28 Z" fill="#C81E2B" />
            <!-- Botones y cara -->
            <circle cx="22" cy="32.5" r="1.1" fill="#1E293B" />
            <circle cx="22" cy="36.5" r="1.1" fill="#1E293B" />
            <circle cx="19.8" cy="18.8" r="1" fill="#1E293B" />
            <circle cx="24.2" cy="18.8" r="1" fill="#1E293B" />
            <!-- Nariz zanahoria -->
            <polygon points="22,20.2 28.5,21.4 22,22.2" fill="#F97316" />
            <!-- Sombrero -->
            <rect x="14.5" y="13.5" width="15" height="2" rx="1" fill="#1E293B" />
            <rect x="17" y="7" width="10" height="6.8" rx="1" fill="#1E293B" />
            <rect x="17" y="11.5" width="10" height="2" fill="#C81E2B" />
          </g>

          <!-- Lomas de nieve inferiores -->
          <path d="M0 51 Q55 45 120 50 T240 48 L240 60 L0 60 Z" fill={appSession.isDarkMode ? '#1e2c46' : '#FFFFFF'} />
          <path d="M0 51 Q55 45 120 50 T240 48" fill="none" stroke={appSession.isDarkMode ? '#dbeafe' : '#e2e8f0'} stroke-width="1.2" />
        </svg>
      </div>
    {/if}
  </aside>
