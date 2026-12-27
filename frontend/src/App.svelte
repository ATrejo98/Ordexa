<script lang="ts">
  import { onMount } from 'svelte';
  import LoginScreen from './lib/LoginScreen.svelte';
  import LazyView from './lib/LazyView.svelte';
  import ChangePasswordModal from './lib/components/ChangePasswordModal.svelte';
  import ConfirmDeleteModal from './lib/components/ConfirmDeleteModal.svelte';
  import LogoutModal from './lib/components/LogoutModal.svelte';
  import NotificationToastStack from './lib/components/NotificationToastStack.svelte';
  import SidebarNav from './lib/components/SidebarNav.svelte';
  import TopHeaderBar from './lib/components/TopHeaderBar.svelte';
  import { DEFAULT_ORDEXA_FALLBACK_ICON, buildHeadBrandingHrefs } from './lib/brandingUtils';
  import { CHRISTMAS_SNOWFLAKES } from './lib/themeConfig';
  import {
    AUTH_SYNC_STORAGE_KEY,
    abortPendingApiRequests,
    fetchCurrentUser,
    hasClientSessionHint,
  } from './lib/api';
  import type { WorkOrder } from './lib/types';
  import { appSession } from './lib/state/appSession.svelte';
  import { alertsStore } from './lib/state/alertsStore.svelte';
  import { catalogsStore } from './lib/state/catalogsStore.svelte';
  import { dashboardStore } from './lib/state/dashboardStore.svelte';
  import { importStore } from './lib/state/importStore.svelte';
  import { ordersStore } from './lib/state/ordersStore.svelte';
  import { appCoordinator } from './lib/state/appCoordinator.svelte';
  import { emitDomainEvent, subscribeCrossTabDomainEvents } from './lib/state/domainEvents';
  import { clearChecklistDraftFromStorage } from './lib/checklistScoring';

  appCoordinator.init();

  const loadOrdersControlView = () => import('./lib/views/OrdersControlView.svelte');
  const loadFieldVisibilityView = () => import('./lib/views/FieldVisibilityView.svelte');
  const loadDashboardAnalyticsView = () => import('./lib/views/DashboardAnalyticsView.svelte');
  const loadChecklistsView = () => import('./lib/views/ChecklistsView.svelte');
  const loadImportWorkflowView = () => import('./lib/views/ImportWorkflowView.svelte');
  const loadCatalogsAdminView = () => import('./lib/views/CatalogsAdminView.svelte');
  const loadTechnicianTrackingView = () => import('./lib/TechnicianTrackingView.svelte');
  const loadCoverageMapView = () => import('./lib/CoverageMapView.svelte');
  const loadAccessControlView = () => import('./lib/AccessControlView.svelte');
  const loadLogsView = () => import('./lib/LogsView.svelte');

  const loadOrderDetailModal = () => import('./lib/views/OrderDetailModal.svelte');
  const loadOrderActionModals = () => import('./lib/views/OrderActionModals.svelte');
  const loadDashboardModals = () => import('./lib/views/DashboardModals.svelte');
  const loadOutsideReviewModal = () => import('./lib/views/OutsideReviewModal.svelte');

  let themeMenuRef: HTMLDivElement | undefined = $state();
  let accountMenuRef: HTMLDivElement | undefined = $state();
  let alertsBellRef = $state<HTMLDivElement | null>(null);

  let hasOpenOrderActionModal = $derived(
    Boolean(
      ordersStore.pendingAssignment ||
        ordersStore.rescheduleOrder ||
        ordersStore.isBatchScheduleModalOpen ||
        ordersStore.isBatchUnassignModalOpen ||
        ordersStore.isExcludeModalOpen
    )
  );

  let hasOpenDashboardModal = $derived(
    Boolean(
      dashboardStore.isDrilldownModalOpen ||
        dashboardStore.selectedRecurrenceCustomer ||
        dashboardStore.selectedWarrantyCase ||
        dashboardStore.warrantyNoteModal ||
        dashboardStore.techDayModalData
    )
  );

  let lastAutoExpandedView: string | null = null;
  $effect(() => {
    if (!appSession.currentUser) {
      lastAutoExpandedView = null;
      return;
    }
    const view = appSession.activeView;
    if (view !== lastAutoExpandedView) {
      lastAutoExpandedView = view;
      const inControlCenter =
        view === 'orders' ||
        view === 'technicians' ||
        view === 'field_visibility' ||
        view === 'map';
      appSession.isControlCenterExpanded = inControlCenter;
      appSession.isChecklistsExpanded = view === 'checklists';
      appSession.isAdminExpanded = view === 'catalogs';
    }
  });

  $effect(() => {
    const view = appSession.activeView;
    if (!appSession.currentUser) return;

    if (!appSession.isViewAllowed(view)) {
      const fallbackView = appSession.getFirstAllowedView();
      if (fallbackView !== view) {
        appSession.activeView = fallbackView;
        if (typeof window !== 'undefined') {
          window.history.replaceState(null, '', `#${fallbackView}`);
        }
      }
      return;
    }

    if (
      view === 'dashboard' &&
      appSession.canViewDashboard &&
      !appSession.isDashboardTabAllowed(dashboardStore.activeDashboardTab)
    ) {
      dashboardStore.activeDashboardTab = appSession.getFirstAllowedDashboardTab();
    }

    if (
      view === 'checklists' &&
      appSession.canViewChecklists &&
      !appSession.isChecklistSubtabAllowed(appSession.checklistSubtab)
    ) {
      appSession.checklistSubtab = appSession.getFirstAllowedChecklistSubtab();
    }

    if (view === 'catalogs') {
      if (appSession.adminScope === 'masters' && !appSession.canViewCatalogsMasters && appSession.canViewGovernance) {
        appSession.adminScope = 'governance';
        appSession.adminCatalogSubtab = appSession.adminGovSubtab;
      } else if (appSession.adminScope === 'governance' && !appSession.canViewGovernance && appSession.canViewCatalogsMasters) {
        appSession.adminScope = 'masters';
        const allowedSub = appSession.getFirstAllowedMasterSubtab();
        appSession.adminMasterSubtab = allowedSub;
        appSession.adminCatalogSubtab = allowedSub;
      } else if (
        appSession.adminScope === 'masters' &&
        appSession.canViewCatalogsMasters &&
        !appSession.isMasterSubtabAllowed(appSession.adminMasterSubtab)
      ) {
        const allowedSub = appSession.getFirstAllowedMasterSubtab();
        appSession.adminMasterSubtab = allowedSub;
        appSession.adminCatalogSubtab = allowedSub;
      }
    }
  });

  $effect(() => {
    if (appSession.isAdminExpanded && appSession.currentUser && appSession.canViewGovernance) {
      void catalogsStore.ensureGovernanceLoaded();
    }
  });

  $effect(() => {
    const tab = appSession.adminCatalogSubtab;
    if (tab === 'systems') { appSession.adminScope = 'governance'; appSession.adminGovSubtab = 'systems'; }
    else if (tab === 'branch_mappings' || tab === 'bases') { appSession.adminScope = 'governance'; appSession.adminGovSubtab = 'branch_mappings'; }
    else if (tab === 'jireh_mappings' || tab === 'tech_mappings') { appSession.adminScope = 'governance'; appSession.adminGovSubtab = 'tech_mappings'; }
    else if (tab === 'colonia_mappings' || tab === 'sectors') { appSession.adminScope = 'governance'; appSession.adminGovSubtab = 'colonia_mappings'; }
    else if (tab === 'status_mappings') { appSession.adminScope = 'governance'; appSession.adminGovSubtab = 'status_mappings'; }
    else if (tab === 'sla') { appSession.adminScope = 'governance'; appSession.adminGovSubtab = 'sla'; }
    else if (tab === 'warranty_rules') { appSession.adminScope = 'governance'; appSession.adminGovSubtab = 'warranty_rules'; }
    else if (tab === 'branding') { appSession.adminScope = 'governance'; appSession.adminGovSubtab = 'branding'; }
    else if (tab === 'technicians') { appSession.adminScope = 'masters'; appSession.adminMasterSubtab = 'technicians'; }
    else if (tab === 'companies') { appSession.adminScope = 'masters'; appSession.adminMasterSubtab = 'companies'; }
    else if (tab === 'order_types') { appSession.adminScope = 'masters'; appSession.adminMasterSubtab = 'order_types'; }
    else if (tab === 'mct_statuses') { appSession.adminScope = 'masters'; appSession.adminMasterSubtab = 'mct_statuses'; }
  });

  $effect(() => {
    if (appSession.currentUser && typeof window !== 'undefined') {
      localStorage.setItem('jantrar-active-view', appSession.activeView);
      const targetHash = `#${appSession.activeView}`;
      if (window.location.hash !== targetHash) {
        window.history.replaceState(null, '', targetHash);
      }
    }
  });

  $effect(() => {
    if (appSession.currentUser && typeof window !== 'undefined') {
      localStorage.setItem('jantrar-catalog-subtab', appSession.adminCatalogSubtab);
    }
  });

  $effect(() => {
    if (appSession.currentUser && typeof window !== 'undefined') {
      localStorage.setItem('jantrar-orders-tab', ordersStore.selectedTab);
    }
  });

  $effect(() => {
    if (typeof document !== 'undefined') {
      const root = document.documentElement;
      root.classList.toggle('dark', appSession.isDarkMode);
      root.setAttribute('data-color-mode', appSession.isDarkMode ? 'dark' : 'light');
      root.setAttribute('data-theme', appSession.activeThemeId);
      root.setAttribute('data-formal-theme', appSession.isCustomFormalAccent ? 'true' : 'false');
      root.setAttribute('data-themed-shell', appSession.isThemedShell ? 'true' : 'false');
      root.style.colorScheme = appSession.isDarkMode ? 'dark' : 'light';
      document.title = appSession.activeThemeMeta.tabTitle;
    }
  });

  $effect(() => {
    if (typeof document !== 'undefined') {
      const hrefs = buildHeadBrandingHrefs(appSession.brandingVersionTag, appSession.hasCustomBrandLogo);
      const iconHref = appSession.tabIconUrl || hrefs.tabIconHref;
      const appleHref = appSession.pwa192Url || hrefs.appleTouchHref;
      const manifestHref = appSession.manifestUrl || hrefs.manifestHref;

      const existingIcon = document.querySelector<HTMLLinkElement>('link[rel="icon"]');
      if (!existingIcon || existingIcon.getAttribute('href') !== iconHref) {
        document.querySelectorAll('link[rel="icon"], link[rel="shortcut icon"]').forEach((el) => el.remove());
        for (const rel of ['icon', 'shortcut icon']) {
          const link = document.createElement('link');
          link.rel = rel;
          link.type = 'image/png';
          link.href = iconHref;
          document.head.appendChild(link);
        }
      }
      const appleEl = document.querySelector<HTMLLinkElement>('link[rel="apple-touch-icon"]');
      if (appleEl && appleEl.getAttribute('href') !== appleHref) {
        appleEl.setAttribute('href', appleHref);
      }
      const manifestEl = document.querySelector<HTMLLinkElement>('link[rel="manifest"]');
      if (manifestEl && manifestEl.getAttribute('href') !== manifestHref) {
        manifestEl.setAttribute('href', manifestHref);
      }
    }
  });

  onMount(() => {
    const mediaQuery =
      typeof window.matchMedia === 'function'
        ? window.matchMedia('(prefers-color-scheme: dark)')
        : null;
    const handleSystemThemeChange = (e: MediaQueryListEvent) => {
      appSession.systemPrefersDark = e.matches;
    };
    if (mediaQuery) {
      appSession.systemPrefersDark = mediaQuery.matches;
      mediaQuery.addEventListener('change', handleSystemThemeChange);
    }

    const savedSidebar = localStorage.getItem('jantrar-sidebar-collapsed');
    if (savedSidebar !== null) appSession.isSidebarCollapsed = savedSidebar === 'true';

    const handleGlobalClick = (e: MouseEvent) => {
      if (
        ordersStore.isScopeMenuOpen &&
        ordersStore.scopeDropdownRef &&
        !ordersStore.scopeDropdownRef.contains(e.target as Node)
      ) {
        ordersStore.isScopeMenuOpen = false;
      }
      if (appSession.isAlertsBellOpen && alertsBellRef && !alertsBellRef.contains(e.target as Node)) {
        appSession.isAlertsBellOpen = false;
      }
      if (appSession.isThemeMenuOpen && themeMenuRef && !themeMenuRef.contains(e.target as Node)) {
        appSession.isThemeMenuOpen = false;
      }
      if (
        appSession.isAccountMenuOpen &&
        accountMenuRef &&
        !accountMenuRef.contains(e.target as Node)
      ) {
        appSession.isAccountMenuOpen = false;
      }
    };

    const handleGlobalKeydown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        if (appSession.isMobileSidebarOpen) appSession.isMobileSidebarOpen = false;
        if (ordersStore.isScopeMenuOpen) ordersStore.isScopeMenuOpen = false;
        if (appSession.isAlertsBellOpen) appSession.isAlertsBellOpen = false;
        if (appSession.isThemeMenuOpen) appSession.isThemeMenuOpen = false;
        if (appSession.isAccountMenuOpen) appSession.isAccountMenuOpen = false;
        if (appSession.isLogoutModalOpen && !appSession.isLoggingOut) {
          appSession.isLogoutModalOpen = false;
        }
      }
    };

    const handleWindowResize = () => {
      if (window.innerWidth >= 1024 && appSession.isMobileSidebarOpen) {
        appSession.closeMobileSidebar();
      }
    };

    const handleUserActivity = () => {
      appSession.markUserInteraction();
    };

    document.addEventListener('click', handleGlobalClick);
    document.addEventListener('keydown', handleGlobalKeydown);
    window.addEventListener('resize', handleWindowResize, { passive: true });
    window.addEventListener('pointerdown', handleUserActivity, { passive: true });
    window.addEventListener('keydown', handleUserActivity, { passive: true });
    window.addEventListener('wheel', handleUserActivity, { passive: true });
    window.addEventListener('touchstart', handleUserActivity, { passive: true });
    document.addEventListener('input', handleUserActivity, { passive: true });
    window.addEventListener('hashchange', appCoordinator.handleHashChange);

    void appCoordinator.initAuthAndBoot();

    let lastVisibilityCheckAt = Date.now();
    const handleVisibilityChange = () => {
      if (document.visibilityState === 'visible' && appSession.currentUser) {
        const now = Date.now();
        if (now - lastVisibilityCheckAt >= 60_000) {
          lastVisibilityCheckAt = now;
          void fetchCurrentUser({ isBackgroundPoll: true }).catch(() => {});
        }
      }
    };

    const handlePageShow = (ev: PageTransitionEvent) => {
      if (ev.persisted || !hasClientSessionHint()) {
        if (!hasClientSessionHint()) {
          if (appSession.currentUser) {
            appSession.currentUser = null;
            appSession.applyUserThemePreferences(null);
            appSession.clearAllSensitiveSessionState(true);
          }
        } else {
          void appSession.refreshCurrentProfile();
        }
      }
    };

    const handleStorageSync = (ev: StorageEvent) => {
      if (ev.key === AUTH_SYNC_STORAGE_KEY) {
        if (!ev.newValue || ev.newValue.startsWith('logout:')) {
          if (appSession.currentUser) {
            abortPendingApiRequests('tab-logout');
            appSession.currentUser = null;
            appSession.applyUserThemePreferences(null);
            appSession.clearAllSensitiveSessionState(true);
          }
        } else if (ev.newValue.startsWith('login:') && ev.newValue !== ev.oldValue) {
          appSession.clearAllSensitiveSessionState(false);
          void appCoordinator.initAuthAndBoot();
        }
      }
    };

    document.addEventListener('visibilitychange', handleVisibilityChange);
    window.addEventListener('pageshow', handlePageShow);
    window.addEventListener('storage', handleStorageSync);

    const unsubscribeCrossTabDomain = subscribeCrossTabDomainEvents((msg) => {
      if (!appSession.currentUser) return;
      if (msg.userId && msg.userId !== appSession.currentUser.id && msg.event !== 'backup:restored') {
        return;
      }
      if (msg.event === 'backup:restored') {
        clearChecklistDraftFromStorage(typeof sessionStorage !== 'undefined' ? sessionStorage : null);
        appSession.clearConflictReview();
        ordersStore.reset();
        importStore.reset();
        dashboardStore.reset();
        alertsStore.reset(false);
        const restoredPayload =
          msg.payload && typeof msg.payload === 'object'
            ? msg.payload
            : { restoreConfig: true, restoreUsers: true, restoreOrders: true, restoreChecklists: true };
        emitDomainEvent('backup:restored', restoredPayload as any);
        void appSession.refreshCurrentProfile().then(() => {
          if (!appSession.currentUser) return;
          void appSession.loadActiveBranding();
          void catalogsStore.loadBases();
          void catalogsStore.loadTechnicians();
          emitDomainEvent('accessControl:reload');
          emitDomainEvent('fieldVisibility:reload');
          emitDomainEvent('checklists:reload');
          emitDomainEvent('orders:reload');
          emitDomainEvent('dashboard:reload');
          emitDomainEvent('mctAlerts:reload');
        });
        return;
      }
      emitDomainEvent(msg.event as any);
    });

    const alertTimer = window.setInterval(() => {
      alertsStore.alertClockTick = Date.now();
      if (appSession.currentUser && appSession.health?.database?.connected) {
        void alertsStore.loadMctAlerts({ isBackgroundPoll: true });
      }
      if (appSession.currentUser) {
        void appSession.syncSessionActivityIfActive();
      }
    }, 60_000);

    return () => {
      window.clearInterval(alertTimer);
      unsubscribeCrossTabDomain();
      document.removeEventListener('visibilitychange', handleVisibilityChange);
      window.removeEventListener('pageshow', handlePageShow);
      window.removeEventListener('storage', handleStorageSync);
      if (mediaQuery) mediaQuery.removeEventListener('change', handleSystemThemeChange);
      window.removeEventListener('hashchange', appCoordinator.handleHashChange);
      document.removeEventListener('click', handleGlobalClick);
      document.removeEventListener('keydown', handleGlobalKeydown);
      window.removeEventListener('resize', handleWindowResize);
      window.removeEventListener('pointerdown', handleUserActivity);
      window.removeEventListener('keydown', handleUserActivity);
      window.removeEventListener('wheel', handleUserActivity);
      window.removeEventListener('touchstart', handleUserActivity);
      document.removeEventListener('input', handleUserActivity);
    };
  });
</script>

{#if !appSession.authChecked}
  <div class={`flex min-h-screen w-full items-center justify-center p-4 ${appSession.isDarkMode ? 'bg-[#060a14] text-slate-200' : 'bg-[#f0f4f9] text-slate-700'}`}>
    <div class="flex flex-col items-center gap-3">
      <img
        src={appSession.cornerLogoUrl}
        alt={appSession.brandAppName}
        onerror={(e) => {
          const img = e.currentTarget as HTMLImageElement;
          if (!img.src.includes(DEFAULT_ORDEXA_FALLBACK_ICON)) {
            img.src = DEFAULT_ORDEXA_FALLBACK_ICON;
          }
        }}
        class="w-10 h-10 object-contain rounded-lg animate-pulse"
      />
      <span class="text-xs font-medium opacity-75">Verificando sesión...</span>
    </div>
  </div>
{:else if !appSession.currentUser}
  <LoginScreen
    isDarkMode={appSession.isDarkMode}
    needsSetup={appSession.authNeedsSetup}
    bootstrapRoleName={appSession.bootstrapRoleName}
    cornerLogoUrl={appSession.cornerLogoUrl}
    sessionNotice={appSession.sessionNotice}
    onAuthenticated={(resp) => appSession.handleAuthenticated(resp)}
  />
{:else if appSession.currentUser.must_change_password}
  <div class={`flex min-h-screen w-full items-center justify-center p-4 ${appSession.isDarkMode ? 'bg-[#060a14] text-slate-100' : 'bg-[#f0f4f9] text-slate-900'}`}>
    <div class={`w-full max-w-md rounded-2xl border shadow-2xl overflow-hidden ${appSession.isDarkMode ? 'bg-[#0c1324] border-slate-700' : 'bg-white border-slate-200'}`}>
      <div class={`px-4 sm:px-6 py-4 border-b flex items-center justify-between gap-2 ${appSession.isDarkMode ? 'border-slate-800 bg-[#091020]' : 'border-slate-200 bg-slate-50'}`}>
        <div class="flex items-center gap-2.5 min-w-0">
          <span class="w-2.5 h-2.5 rounded-full bg-amber-400 shrink-0"></span>
          <h2 class="text-sm font-bold truncate">Cambio Obligatorio de Contraseña</h2>
        </div>
        <span class="text-[11px] font-mono opacity-75 shrink-0">@{appSession.currentUser.username}</span>
      </div>

      <form onsubmit={appSession.handleSubmitChangePassword} class="p-4 sm:p-6 space-y-4 text-xs">
        <div class={`px-3.5 py-2.5 rounded-lg border text-[11px] leading-relaxed ${appSession.isDarkMode ? 'bg-amber-500/10 border-amber-500/30 text-amber-200' : 'bg-amber-50 border-amber-200 text-amber-900'}`}>
          Tu cuenta utiliza una contraseña temporal o requiere actualización obligatoria. Define una nueva contraseña personal de al menos <strong>8 caracteres</strong> antes de acceder al sistema.
        </div>

        {#if appSession.cpError}
          <div class="px-3 py-2 rounded-lg bg-rose-500/15 border border-rose-500/40 text-rose-400 font-medium">
            {appSession.cpError}
          </div>
        {/if}

        <div>
          <label class="block text-[11px] font-semibold mb-1" for="forced-cp-cur">Contraseña Temporal Actual *</label>
          <input
            id="forced-cp-cur"
            type="password"
            bind:value={appSession.cpCurrentPassword}
            autocomplete="current-password"
            required
            class={`w-full px-3 py-2 rounded-lg border outline-none ${
              appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'
            }`}
          />
        </div>

        <div>
          <label class="block text-[11px] font-semibold mb-1" for="forced-cp-new">Nueva Contraseña (mín. 8) *</label>
          <input
            id="forced-cp-new"
            type="password"
            bind:value={appSession.cpNewPassword}
            autocomplete="new-password"
            placeholder="Mínimo 8 caracteres (puedes usar símbolos o frases)"
            required
            class={`w-full px-3 py-2 rounded-lg border outline-none ${
              appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'
            }`}
          />
        </div>

        <div>
          <label class="block text-[11px] font-semibold mb-1" for="forced-cp-conf">Confirmar Nueva Contraseña *</label>
          <input
            id="forced-cp-conf"
            type="password"
            bind:value={appSession.cpConfirmPassword}
            autocomplete="new-password"
            required
            class={`w-full px-3 py-2 rounded-lg border outline-none ${
              appSession.isDarkMode ? 'bg-[#060a14] border-slate-700 text-white' : 'bg-slate-50 border-slate-300'
            }`}
          />
        </div>

        <div class="flex flex-col-reverse sm:flex-row sm:items-center sm:justify-between gap-2.5 sm:gap-3 pt-2">
          <button
            type="button"
            onclick={() => appSession.handleLogout()}
            class={`w-full sm:w-auto px-3.5 py-2 rounded-lg font-semibold border cursor-pointer ${
              appSession.isDarkMode ? 'border-slate-700 text-slate-300 hover:bg-slate-800' : 'border-slate-300 text-slate-700 hover:bg-slate-100'
            }`}
          >
            Cerrar sesión
          </button>
          <button
            type="submit"
            disabled={appSession.cpSubmitting}
            class="w-full sm:w-auto px-4 py-2 rounded-lg bg-[#0080FF] hover:bg-[#0070E0] disabled:opacity-60 text-white font-bold cursor-pointer"
          >
            {appSession.cpSubmitting ? 'Actualizando...' : 'Establecer Nueva Contraseña'}
          </button>
        </div>
      </form>
    </div>
  </div>
{:else}
<div class={`flex w-full min-h-[100dvh] lg:h-screen overflow-x-hidden lg:overflow-hidden font-sans transition-colors duration-200 ${
  appSession.activeView === 'map' ? 'h-[100dvh] overflow-hidden' : ''
} ${appSession.isDarkMode ? 'bg-[#0a0f1d] text-slate-100' : 'bg-[#f0f4f9] text-slate-800'}`}>
  <SidebarNav />

  <!-- CONTENEDOR PRINCIPAL -->
  <main class={`relative flex-1 flex flex-col min-w-0 min-h-[100dvh] lg:min-h-0 lg:h-full ${
    appSession.activeView === 'map' ? 'h-[100dvh] overflow-hidden' : 'lg:overflow-hidden'
  } transition-colors duration-200 ${appSession.isDarkMode ? 'bg-[#0a0f1d]' : 'bg-[#f0f4f9]'}`}>
    {#if appSession.activeThemeId === 'christmas'}
      <!-- Copos vectoriales de nieve suaves sobre el fondo invernal -->
      <div class="jantrar-snow-layer" aria-hidden="true">
        {#each CHRISTMAS_SNOWFLAKES as flake, idx (idx)}
          <svg
            class="jantrar-snowflake"
            style={`left:${flake.left}; width:${flake.size}px; height:${flake.size}px; animation-duration:${flake.duration}; animation-delay:${flake.delay}; opacity:${flake.opacity};`}
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
          >
            <path d="M12 2v20M2 12h20M4.93 4.93l14.14 14.14M19.07 4.93L4.93 19.07" />
          </svg>
        {/each}
      </div>
    {:else if appSession.activeThemeId === 'gears-eday'}
      <!-- Grietas de Emergencia carmesí sutiles sobre las esquinas del lienzo (estático, 0% CPU) -->
      <div class="jantrar-snow-layer opacity-40" aria-hidden="true">
        <svg class="w-full h-full" viewBox="0 0 1400 900" preserveAspectRatio="xMidYMid slice" fill="none">
          <!-- Fissuras esquina superior derecha -->
          <path d="M1380 20 L1305 78 L1270 68 L1215 118 L1165 112" stroke="#DC141C" stroke-width="1.4" stroke-opacity="0.45" />
          <path d="M1305 78 L1315 142 L1278 190" stroke="#990B0F" stroke-width="1.2" stroke-opacity="0.4" />
          <path d="M1365 115 L1295 148 L1240 212" stroke="#FF2424" stroke-width="0.9" stroke-opacity="0.35" />
          <!-- Fissuras esquina inferior izquierda -->
          <path d="M12 885 L85 820 L125 832 L185 776 L245 785" stroke="#DC141C" stroke-width="1.4" stroke-opacity="0.45" />
          <path d="M85 820 L74 755 L118 708" stroke="#990B0F" stroke-width="1.1" stroke-opacity="0.38" />
          <path d="M35 795 L108 758" stroke="#FF2424" stroke-width="0.9" stroke-opacity="0.32" />
        </svg>
      </div>
    {/if}
    
    <TopHeaderBar bind:themeMenuRef bind:accountMenuRef bind:alertsBellRef />

    <!-- ÁREA DE CONTENIDO -->
    <div class={`flex-1 w-full min-w-0 min-h-0 ${
      appSession.activeView === 'map'
        ? 'overflow-hidden p-2 sm:p-3 flex flex-col'
        : appSession.activeView === 'orders' || appSession.activeView === 'field_visibility'
          ? 'p-2.5 sm:p-3 lg:overflow-hidden flex flex-col'
          : 'p-3 sm:p-4 lg:p-5 lg:overflow-auto'
    }`}>
      
      {#if appSession.errorMsg}
        <div class={`mb-3 flex-shrink-0 rounded-lg p-3 flex items-start gap-3 border ${appSession.isDarkMode ? 'bg-rose-950/40 border-rose-600/40 text-rose-200' : 'bg-rose-50 border-rose-300 text-rose-900'}`}>
          <svg class="w-5 h-5 text-rose-500 flex-shrink-0 mt-0.5" fill="none" stroke="currentColor" viewBox="0 0 24 24"><path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 8v4m0 4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z"></path></svg>
          <div class="text-xs">
            <strong class="font-semibold block text-sm mb-0.5">Error de conexión</strong>
            <p>{appSession.errorMsg}</p>
          </div>
        </div>
      {/if}


      {#if appSession.currentUser && !appSession.hasAnyAllowedView}
        <div class="flex-1 flex items-center justify-center p-6">
          <div class={`max-w-md w-full rounded-2xl border p-6 text-center space-y-2.5 ${
            appSession.isDarkMode ? 'bg-[#0d1424] border-slate-800 text-slate-200' : 'bg-white border-slate-200 text-slate-800 shadow-xs'
          }`}>
            <div class="w-11 h-11 rounded-full bg-amber-500/15 text-amber-400 flex items-center justify-center mx-auto">
              <svg class="w-5 h-5" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                <path stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M12 15v2m-6 4h12a2 2 0 002-2v-6a2 2 0 00-2-2H6a2 2 0 00-2 2v6a2 2 0 002 2zm10-10V7a4 4 0 00-8 0v4h8z"/>
              </svg>
            </div>
            <h3 class="text-sm font-bold">Sin módulos operativos asignados</h3>
            <p class="text-xs text-slate-400 leading-relaxed">
              Tu nivel de acceso actual no tiene vistas habilitadas. Solicita a Gerencia habilitar al menos un módulo en Seguridad → Niveles de Acceso.
            </p>
          </div>
        </div>
      {/if}

      {#if appSession.activeView === 'orders' && appSession.canViewOrders}
        <LazyView
          chunkKey="orders-control"
          loader={loadOrdersControlView}
          label="Centro de Control de Trabajo"
          isDarkMode={appSession.isDarkMode}
          sessionGeneration={appSession.sessionGeneration}
          componentProps={{}}
        />
      {/if}

      {#if appSession.activeView === 'field_visibility' && appSession.canViewFieldVisibility}
        <LazyView
          chunkKey="field-visibility"
          loader={loadFieldVisibilityView}
          label="Visibilidad en Campo"
          isDarkMode={appSession.isDarkMode}
          sessionGeneration={appSession.sessionGeneration}
          componentProps={{}}
        />
      {/if}

      {#if appSession.activeView === 'checklists' && appSession.canViewChecklists}
        <LazyView
          chunkKey="checklists-view"
          loader={loadChecklistsView}
          label="Inspecciones y Checklists"
          isDarkMode={appSession.isDarkMode}
          sessionGeneration={appSession.sessionGeneration}
          componentProps={{}}
        />
      {/if}

      {#if appSession.activeView === 'import' && (appSession.canViewImport || appSession.canMoveOutOfEnse)}
        <LazyView
          chunkKey="import-workflow"
          loader={loadImportWorkflowView}
          label="Ingestión y Solicitudes"
          isDarkMode={appSession.isDarkMode}
          sessionGeneration={appSession.sessionGeneration}
          componentProps={{
            pendingOutsideEnseCount: alertsStore.pendingOutsideEnseCount,
            unseenOutsideDecisionsCount: alertsStore.unseenOutsideDecisionsCount,
          }}
        />
      {/if}

      {#if appSession.activeView === 'dashboard' && appSession.canViewDashboard}
        <LazyView
          chunkKey="dashboard-analytics"
          loader={loadDashboardAnalyticsView}
          label="Dashboard Estadístico"
          isDarkMode={appSession.isDarkMode}
          sessionGeneration={appSession.sessionGeneration}
          componentProps={{}}
        />
      {/if}

      <!-- VISTA: MAPA INTERACTIVO DE COBERTURA Y SECTORIZACIÓN -->
      {#if appSession.activeView === 'map' && appSession.canViewCoverageMap}
        <LazyView
          chunkKey="coverage-map"
          loader={loadCoverageMapView}
          label="Mapa de Cobertura"
          isDarkMode={appSession.isDarkMode}
          sessionGeneration={appSession.sessionGeneration}
          componentProps={{
            isDarkMode: appSession.isDarkMode,
            canEditMap: appSession.canEditCoverageMap,
            bases: catalogsStore.bases,
            selectedBases: appSession.selectedBases,
            baseFilterMode: appSession.baseFilterMode,
            orderTypes: catalogsStore.orderTypes,
            subcategories: catalogsStore.subcategories,
            onOpenSectorDrilldown: (sectorName: string, baseName?: string, category?: string, statusScope?: 'ALL' | 'OPEN' | 'EXECUTED') => {
              dashboardStore.openDrilldownForZone(sectorName, baseName || 'SAN PEDRO SULA', category, statusScope || 'ALL', 'sector', true);
            },
            onOpenColoniaDrilldown: (coloniaName: string, baseName?: string, category?: string, statusScope?: 'ALL' | 'OPEN' | 'EXECUTED') => {
              dashboardStore.openDrilldownForZone(coloniaName, baseName || 'SAN PEDRO SULA', category, statusScope || 'ALL', 'colonia', true);
            },
            onOpenOrder: (orderId: string, customerCode: string, sequential?: string | null) => {
              void dashboardStore.openOrderFromRecurrence(orderId, customerCode, sequential);
            },
            onSectorsChanged: () => {
              catalogsStore.loadSectors();
              if (appSession.canViewGovernance) {
                catalogsStore.loadJirehColonias();
              }
              if (appSession.canViewOrders) ordersStore.loadOrders();
              dashboardStore.loadDashboardZonesStats();
            },
            onNotify: (msg: string, type?: 'success' | 'error' | 'info' | 'warning', title?: string) => appSession.showNotification(msg, type, title),
          }}
        />
      {/if}

      <!-- VISTA: LOGS GLOBALES DE ACTIVIDAD DEL SISTEMA (SMARTOLT) -->
      {#if appSession.activeView === 'logs' && appSession.canViewActivityLogs && appSession.currentUser}
        <LazyView
          chunkKey="logs-view"
          loader={loadLogsView}
          label="Logs de Actividad"
          isDarkMode={appSession.isDarkMode}
          sessionGeneration={appSession.sessionGeneration}
          componentProps={{
            isDarkMode: appSession.isDarkMode,
            currentUser: appSession.currentUser,
            bases: catalogsStore.bases,
            notify: (msg: string, type?: 'success' | 'error' | 'info' | 'warning', title?: string) => appSession.showNotification(msg, type, title),
            onOpenOrderHistory: ordersStore.openOrderHistoryFromSystemLog,
          }}
        />
      {/if}

      <!-- VISTA: NIVELES DE ACCESO MODULARES Y USUARIOS (SOLO NIVELES AUTORIZADOS) -->
      {#if appSession.activeView === 'access_control' && appSession.currentUser?.can_view_security_module}
        <LazyView
          chunkKey="access-control"
          loader={loadAccessControlView}
          label="Niveles y Usuarios"
          isDarkMode={appSession.isDarkMode}
          sessionGeneration={appSession.sessionGeneration}
          componentProps={{
            isDarkMode: appSession.isDarkMode,
            currentUser: appSession.currentUser,
            bases: catalogsStore.bases,
            notify: (msg: string, type?: 'success' | 'error' | 'info' | 'warning', title?: string) => appSession.showNotification(msg, type, title),
            onRequestConfirm: appSession.requestDeleteConfirmation,
            onProfileRefresh: appSession.refreshCurrentProfile,
          }}
        />
      {/if}


    <!-- VISTA: MONITOREO DE TÉCNICOS EN TIEMPO REAL -->
    {#if appSession.activeView === 'technicians' && appSession.canViewTechMonitor}
      <LazyView
        chunkKey="technician-tracking"
        loader={loadTechnicianTrackingView}
        label="Monitoreo de Técnicos"
        isDarkMode={appSession.isDarkMode}
        sessionGeneration={appSession.sessionGeneration}
        componentProps={{
          isDarkMode: appSession.isDarkMode,
          bases: catalogsStore.bases,
          selectedBases: appSession.selectedBases,
          baseFilterMode: appSession.baseFilterMode,
          contractors: catalogsStore.companies,
          techniciansList: catalogsStore.technicians,
          dailyAvailability: catalogsStore.mctDailyAvailability,
          dailyAvailabilityDate: catalogsStore.mctAvailabilityDate,
          dailyAvailabilityLoading: catalogsStore.mctAvailabilityLoading,
          subcategories: catalogsStore.subcategories,
          updatingDailyRoleTechId: catalogsStore.updatingDailyRoleTechId,
          onChangeDailyDate: (d: string) => { catalogsStore.mctAvailabilityDate = d; catalogsStore.loadMctDailyAvailability(d, 'strip'); },
          onSetDailyRole: (techId: string, d: string, cat: string | null) => catalogsStore.handleSetTechnicianDailyRole(techId, d, cat),
          onOpenOrderDetail: (order: WorkOrder) => ordersStore.openOrderDetail(order),
        }}
      />
    {/if}


      {#if appSession.activeView === 'catalogs' && appSession.canViewAnyAdminCatalogs}
        <LazyView
          chunkKey="catalogs-admin"
          loader={loadCatalogsAdminView}
          label="Catálogos y Administración"
          isDarkMode={appSession.isDarkMode}
          sessionGeneration={appSession.sessionGeneration}
          componentProps={{}}
        />
      {/if}

    </div>
  </main>
</div>
{/if}

{#if ordersStore.detailedOrder}
  <LazyView
    chunkKey="order-detail-modal"
    loader={loadOrderDetailModal}
    label="ficha de orden"
    isDarkMode={appSession.isDarkMode}
    sessionGeneration={appSession.sessionGeneration}
    componentProps={{}}
  />
{/if}

{#if hasOpenOrderActionModal}
  <LazyView
    chunkKey="order-action-modals"
    loader={loadOrderActionModals}
    label="gestión de orden"
    isDarkMode={appSession.isDarkMode}
    sessionGeneration={appSession.sessionGeneration}
    componentProps={{}}
  />
{/if}

{#if hasOpenDashboardModal}
  <LazyView
    chunkKey="dashboard-modals"
    loader={loadDashboardModals}
    label="detalles del dashboard"
    isDarkMode={appSession.isDarkMode}
    sessionGeneration={appSession.sessionGeneration}
    componentProps={{}}
  />
{/if}

{#if importStore.isReviewOutsideModalOpen}
  <LazyView
    chunkKey="outside-review-modal"
    loader={loadOutsideReviewModal}
    label="revisión Fuera de Área"
    isDarkMode={appSession.isDarkMode}
    sessionGeneration={appSession.sessionGeneration}
    componentProps={{}}
  />
{/if}

<ChangePasswordModal />
<LogoutModal />
<ConfirmDeleteModal />
<NotificationToastStack />
