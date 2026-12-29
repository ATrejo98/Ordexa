import {
  AUTH_SYNC_STORAGE_KEY,
  abortPendingApiRequests,
  changeOwnPassword,
  clearLegacyStoredAuthTokens,
  fetchActiveBranding,
  fetchCurrentUser,
  hasClientSessionHint,
  logoutUser,
  touchSessionActivity,
  updateMyThemePreferences,
} from '../api';
import {
  DEFAULT_DASHBOARD_TAB_ORDER,
  DEFAULT_ORDERS_TAB_ORDER,
  normalizeTabOrder,
  reorderTabArray,
  type DashboardTabKey,
  type OrderTab,
} from '../tabOrderUtils';
import {
  ALL_THEME_OPTIONS,
  FORMAL_THEMES,
  getLogoutThemeConfig,
  isValidAccentTheme,
  suppressTransitionOnThemeSwitch,
  type AccentThemeId,
  type ThemeMode,
} from '../themeConfig';
import { DEFAULT_ORDEXA_FALLBACK_ICON } from '../brandingUtils';
import {
  resolveCanExportCatalogTechnicians,
  resolveEffectiveOrdersAndWarrantyAccess,
} from '../uiHelpers';
import type {
  ActiveBrandingResponse,
  ActiveView,
  AuthUserProfile,
  HealthResponse,
  LoginResponse,
  RolePermissions,
} from '../types';
import { emitDomainEvent, type ConflictReviewScope, type ConflictReviewState } from './domainEvents';

export const VALID_VIEWS: ActiveView[] = [
  'orders',
  'technicians',
  'field_visibility',
  'map',
  'checklists',
  'dashboard',
  'import',
  'catalogs',
  'logs',
  'access_control',
];

export type ChecklistSubtab = 'apply' | 'history' | 'config';

export const STORAGE_KEY_BASES = 'jantrar_sidebar_bases_v1';
export const SNOOZE_STORAGE_KEY = 'jantrar-reprogram-snooze-until';
export const SOUND_MUTE_STORAGE_KEY = 'jantrar-alerts-muted';

export type AdminCatalogSubtab =
  | 'systems'
  | 'bases'
  | 'sectors'
  | 'technicians'
  | 'companies'
  | 'jireh_mappings'
  | 'order_types'
  | 'sla'
  | 'warranty_rules'
  | 'mct_statuses'
  | 'branch_mappings'
  | 'tech_mappings'
  | 'colonia_mappings'
  | 'status_mappings'
  | 'branding'
  | 'maintenance';

export type AdminMasterSubtab = 'technicians' | 'companies' | 'order_types' | 'mct_statuses';
export type AdminGovSubtab =
  | 'systems'
  | 'branch_mappings'
  | 'tech_mappings'
  | 'colonia_mappings'
  | 'status_mappings'
  | 'sla'
  | 'warranty_rules'
  | 'branding'
  | 'maintenance';

export interface AppNotification {
  id: string;
  type: 'error' | 'success' | 'warning' | 'info';
  title?: string;
  message: string;
}

export interface ConflictHandlerAdapter {
  inferScope: () => ConflictReviewScope | null;
  refreshAfterConflict: (
    scope: ConflictReviewScope | null,
    isPreconditionMissing: boolean
  ) => Promise<void>;
}

export function parseHashView(): ActiveView | null {
  if (typeof window === 'undefined') return null;
  const raw = window.location.hash.replace('#', '').trim().toLowerCase();
  if (VALID_VIEWS.includes(raw as ActiveView)) {
    return raw as ActiveView;
  }
  return null;
}

export function getInitialActiveView(): ActiveView {
  if (typeof window !== 'undefined') {
    const fromHash = parseHashView();
    if (fromHash) return fromHash;
    const saved = localStorage.getItem('jantrar-active-view') as ActiveView | null;
    if (saved && VALID_VIEWS.includes(saved)) {
      return saved;
    }
  }
  return 'orders';
}

function getInitialThemeMode(): ThemeMode {
  if (hasClientSessionHint() && typeof localStorage !== 'undefined') {
    const saved = localStorage.getItem('jantrar-theme');
    if (saved === 'light' || saved === 'dark' || saved === 'system') return saved;
  }
  return 'light';
}

function getInitialAccentTheme(): AccentThemeId {
  if (hasClientSessionHint() && typeof localStorage !== 'undefined') {
    const saved = localStorage.getItem('jantrar-accent-theme');
    if (isValidAccentTheme(saved)) return saved;
  }
  return 'jantrar-blue';
}

function getInitialCatalogSubtab(): AdminCatalogSubtab {
  if (typeof window !== 'undefined') {
    const saved = localStorage.getItem('jantrar-catalog-subtab');
    const valid = [
      'systems',
      'bases',
      'sectors',
      'technicians',
      'companies',
      'jireh_mappings',
      'order_types',
      'sla',
      'warranty_rules',
      'mct_statuses',
      'branch_mappings',
      'tech_mappings',
      'colonia_mappings',
      'status_mappings',
      'branding',
      'maintenance',
    ];
    if (saved && valid.includes(saved)) {
      return saved as AdminCatalogSubtab;
    }
  }
  return 'technicians';
}

export class AppSessionStore {
  // === NAVIGATION & VIEW SCOPE ===
  activeView = $state<ActiveView>(getInitialActiveView());
  isSidebarCollapsed = $state<boolean>(false);
  isMobileSidebarOpen = $state<boolean>(false);
  isControlCenterExpanded = $state<boolean>(false);
  isChecklistsExpanded = $state<boolean>(false);
  isAdminExpanded = $state<boolean>(false);
  checklistSubtab = $state<ChecklistSubtab>('apply');
  dashboardStale = $state<boolean>(false);
  ordersStale = $state<boolean>(false);

  adminScope = $state<'masters' | 'governance'>('masters');
  adminMasterSubtab = $state<AdminMasterSubtab>('technicians');
  adminGovSubtab = $state<AdminGovSubtab>('systems');
  adminCatalogSubtab = $state<AdminCatalogSubtab>(getInitialCatalogSubtab());

  // === AUTHENTICATION & SESSION ===
  authChecked = $state<boolean>(false);
  authNeedsSetup = $state<boolean>(false);
  bootstrapRoleName = $state<string>('Gerente de ENSE');
  currentUser = $state<AuthUserProfile | null>(null);
  sessionGeneration = $state<number>(0);
  sessionNotice = $state<string | null>(null);
  health = $state<HealthResponse | null>(null);
  healthLoading = $state<boolean>(true);
  errorMsg = $state<string | null>(null);
  private lastUserInteractionAt = 0;
  private lastServerTouchAt = Date.now();
  private activityTouchInFlight: Promise<void> | null = null;

  isChangePasswordModalOpen = $state<boolean>(false);
  cpCurrentPassword = $state<string>('');
  cpNewPassword = $state<string>('');
  cpConfirmPassword = $state<string>('');
  cpSubmitting = $state<boolean>(false);
  cpError = $state<string | null>(null);

  isLogoutModalOpen = $state<boolean>(false);
  isLoggingOut = $state<boolean>(false);
  private logoutInFlight: Promise<void> | null = null;

  // === GLOBAL BASE FILTER ===
  selectedBases = $state<Set<string>>(new Set());
  baseFilterMode = $state<'include' | 'exclude'>('include');
  isBaseDropdownOpen = $state<boolean>(false);

  // === THEME & TAB ORDERING ===
  themeMode = $state<ThemeMode>(getInitialThemeMode());
  systemPrefersDark = $state<boolean>(
    typeof window !== 'undefined' && typeof window.matchMedia === 'function'
      ? window.matchMedia('(prefers-color-scheme: dark)').matches
      : true
  );
  activeThemeId = $state<AccentThemeId>(getInitialAccentTheme());
  activeThemeMeta = $derived(
    ALL_THEME_OPTIONS.find((t) => t.id === this.activeThemeId) ?? FORMAL_THEMES[0]
  );
  isCustomFormalAccent = $derived(
    this.activeThemeId !== 'jantrar-blue' &&
      FORMAL_THEMES.some((t) => t.id === this.activeThemeId)
  );
  isThemedShell = $derived(
    this.activeThemeId !== 'jantrar-blue' &&
      !this.isCustomFormalAccent &&
      this.activeThemeId !== 'win98'
  );

  // === BRANDING ===
  activeBranding = $state<ActiveBrandingResponse | null>(null);
  brandingVersionTag = $derived(this.activeBranding?.version_tag || 'ordexa-default-v1');
  brandAppName = $derived(this.activeBranding?.app_name || 'ORDEXA');
  brandOwnerName = $derived(this.activeBranding?.brand_name || 'JANTRAR');
  brandSubtitle = $derived(this.activeBranding?.subtitle || 'by JANTRAR');
  hasCustomBrandLogo = $derived(Boolean(this.activeBranding?.has_custom_logo));
  cornerLogoUrl = $derived(
    this.hasCustomBrandLogo && this.activeBranding?.corner_url
      ? this.activeBranding.corner_url
      : `${DEFAULT_ORDEXA_FALLBACK_ICON}?v=${encodeURIComponent(this.brandingVersionTag)}`
  );
  tabIconUrl = $derived(
    this.hasCustomBrandLogo && this.activeBranding?.tab_icon_url
      ? this.activeBranding.tab_icon_url
      : `${DEFAULT_ORDEXA_FALLBACK_ICON}?v=${encodeURIComponent(this.brandingVersionTag)}`
  );
  pwa192Url = $derived(
    this.hasCustomBrandLogo && this.activeBranding?.pwa_192_url
      ? this.activeBranding.pwa_192_url
      : `${DEFAULT_ORDEXA_FALLBACK_ICON}?v=${encodeURIComponent(this.brandingVersionTag)}`
  );
  manifestUrl = $derived(
    this.activeBranding?.manifest_url ||
      `/manifest.webmanifest?v=${encodeURIComponent(this.brandingVersionTag)}`
  );
  isDarkMode = $derived(
    this.activeThemeMeta.modeLock === 'light'
      ? false
      : this.activeThemeMeta.modeLock === 'dark'
        ? true
        : this.themeMode === 'system'
          ? this.systemPrefersDark
          : this.themeMode === 'dark'
  );
  logoutThemeCfg = $derived(
    getLogoutThemeConfig(this.activeThemeId, this.activeThemeMeta, this.isDarkMode)
  );

  isThemeMenuOpen = $state<boolean>(false);
  isAccountMenuOpen = $state<boolean>(false);
  isAlertsBellOpen = $state<boolean>(false);
  pendingOpenChecklistInspectionId = $state<string | null>(null);
  pendingChecklistWorkflowFilter = $state<string | null>(null);

  ordersTabOrder = $state<OrderTab[]>([...DEFAULT_ORDERS_TAB_ORDER]);
  dashboardTabOrder = $state<DashboardTabKey[]>([...DEFAULT_DASHBOARD_TAB_ORDER]);
  draggingTabBar = $state<'orders' | 'dashboard' | null>(null);
  draggingTabKey = $state<string | null>(null);
  tabDropTarget = $state<{
    bar: 'orders' | 'dashboard';
    key: string;
    side: 'before' | 'after';
  } | null>(null);
  suppressTabClickUntil = 0;

  // === NOTIFICATIONS & DESTRUCTIVE CONFIRMATION MODAL ===
  notifications = $state<AppNotification[]>([]);
  private notificationTimers = new Set<ReturnType<typeof setTimeout>>();

  deleteModalOpen = $state<boolean>(false);
  deleteModalTitle = $state<string>('');
  deleteModalMessage = $state<string>('');
  deleteActionLabel = $state<string>('Eliminar definitivamente');
  deleteCountdownLabel = $state<string>('Eliminar');
  deleteBusyLabel = $state<string>('Eliminando...');
  deleteCountdown = $state<number>(5);
  private deleteTimer: ReturnType<typeof setInterval> | null = null;
  pendingDeleteAction = $state<(() => Promise<void>) | null>(null);
  isExecutingDelete = $state<boolean>(false);

  // === CONCURRENCY CONFLICT BANNER ===
  activeConflictReview = $state<ConflictReviewState | null>(null);
  private conflictAdapter: ConflictHandlerAdapter | null = null;
  private resetHooks = new Set<(clearStorage: boolean) => void>();
  private versionLookups = new Set<(orderId: string) => number | undefined>();
  private bootSystemHealthHook: (() => Promise<void>) | null = null;

  // === PERMISSIONS ===
  hasModulePerm(key: keyof RolePermissions, fallback = false): boolean {
    if (!this.currentUser) return false;
    const val = this.currentUser.permissions?.[key];
    if (typeof val === 'boolean') return val;
    return fallback;
  }

  private ordersWarrantyAccess = $derived.by(() => {
    if (!this.currentUser) {
      return {
        canViewOrders: false,
        canManageOrders: false,
        canViewDashWarranties: false,
        canManageDashWarranties: false,
        canAuditWarranties: false,
      };
    }
    return resolveEffectiveOrdersAndWarrantyAccess(
      this.currentUser.permissions,
      this.currentUser.hierarchy_rank ?? 0
    );
  });

  canViewOrders = $derived(this.ordersWarrantyAccess.canViewOrders);
  canManageOrders = $derived(this.ordersWarrantyAccess.canManageOrders);
  canViewDashboardBase = $derived(
    this.hasModulePerm('can_view_dashboard', (this.currentUser?.hierarchy_rank ?? 0) >= 50)
  );
  canViewDashGeneral = $derived(
    this.canViewDashboardBase &&
      this.hasModulePerm('can_view_dashboard_general', this.canViewDashboardBase)
  );
  canViewDashOrderTypes = $derived(
    this.canViewDashboardBase &&
      this.hasModulePerm('can_view_dashboard_order_types', this.canViewDashboardBase)
  );
  canViewDashZones = $derived(
    this.canViewDashboardBase &&
      this.hasModulePerm('can_view_dashboard_zones', this.canViewDashboardBase)
  );
  canViewDashTechs = $derived(
    this.canViewDashboardBase &&
      this.hasModulePerm('can_view_dashboard_technicians', this.canViewDashboardBase)
  );
  canViewDashRecurrence = $derived(
    this.canViewDashboardBase &&
      this.hasModulePerm('can_view_dashboard_recurrence', this.canViewDashboardBase)
  );
  canViewDashWarranties = $derived(this.ordersWarrantyAccess.canViewDashWarranties);
  canManageDashWarranties = $derived(this.ordersWarrantyAccess.canManageDashWarranties);
  canAuditWarranties = $derived(this.ordersWarrantyAccess.canAuditWarranties);
  canViewDashboard = $derived(
    this.canViewDashboardBase &&
      (this.canViewDashGeneral ||
        this.canViewDashOrderTypes ||
        this.canViewDashZones ||
        this.canViewDashTechs ||
        this.canViewDashRecurrence ||
        this.canViewDashWarranties)
  );
  canExportDashboardExcel = $derived(
    this.canViewDashboard &&
      this.hasModulePerm(
        'can_export_dashboard_excel',
        (this.currentUser?.hierarchy_rank ?? 0) >= 50
      )
  );
  canViewImport = $derived(this.hasModulePerm('can_view_import', true));
  canViewTechMonitor = $derived(this.hasModulePerm('can_view_technicians_monitor', true));
  canViewFieldVisibility = $derived(
    this.hasModulePerm(
      'can_view_field_visibility',
      (this.currentUser?.hierarchy_rank ?? 0) >= 50
    )
  );
  canExportFieldVisibility = $derived(
    this.canViewFieldVisibility &&
      this.hasModulePerm(
        'can_export_field_visibility',
        (this.currentUser?.hierarchy_rank ?? 0) >= 50
      )
  );
  canViewCoverageMap = $derived(this.hasModulePerm('can_view_coverage_map', true));
  canEditCoverageMap = $derived(
    this.hasModulePerm('can_edit_coverage_map', (this.currentUser?.hierarchy_rank ?? 0) >= 50)
  );
  canViewControlCenterGroup = $derived(
    this.canViewOrders ||
      this.canViewTechMonitor ||
      this.canViewFieldVisibility ||
      this.canViewCoverageMap
  );
  canMoveOutOfEnse = $derived(
    this.hasModulePerm('can_move_out_of_ense', (this.currentUser?.hierarchy_rank ?? 0) >= 50)
  );
  canDeleteOrders = $derived(
    (this.currentUser?.hierarchy_rank ?? 0) >= 100 &&
      this.hasModulePerm('can_delete_orders', true)
  );
  private hasCatalogTabPerm(
    viewKey: keyof RolePermissions,
    manageKey: keyof RolePermissions,
    mode: 'view' | 'manage'
  ): boolean {
    if (!this.canViewCatalogsMastersBase) return false;
    const raw = this.currentUser?.permissions as Record<string, unknown> | undefined;
    const rawView = typeof raw?.[viewKey] === 'boolean' ? Boolean(raw[viewKey]) : undefined;
    const rawManage = typeof raw?.[manageKey] === 'boolean' ? Boolean(raw[manageKey]) : undefined;
    const manage =
      rawView === false
        ? false
        : rawManage !== undefined
          ? rawManage
          : rawView === true
            ? false
            : this.canViewCatalogsMastersBase;
    if (mode === 'manage') return manage;
    if (manage) return true;
    if (rawView !== undefined) return rawView;
    return this.canViewCatalogsMastersBase;
  }

  canViewCatalogsMastersBase = $derived(
    this.hasModulePerm('can_view_catalogs_masters', (this.currentUser?.hierarchy_rank ?? 0) >= 80)
  );
  canViewCatTechs = $derived(
    this.hasCatalogTabPerm('can_view_catalog_technicians', 'can_manage_catalog_technicians', 'view')
  );
  canManageCatTechs = $derived(
    this.hasCatalogTabPerm('can_view_catalog_technicians', 'can_manage_catalog_technicians', 'manage')
  );
  canExportCatTechs = $derived(
    this.canViewCatTechs &&
      resolveCanExportCatalogTechnicians(
        this.currentUser?.permissions,
        this.currentUser?.hierarchy_rank ?? 0
      )
  );
  canViewCatCompanies = $derived(
    this.hasCatalogTabPerm('can_view_catalog_companies', 'can_manage_catalog_companies', 'view')
  );
  canManageCatCompanies = $derived(
    this.hasCatalogTabPerm('can_view_catalog_companies', 'can_manage_catalog_companies', 'manage')
  );
  canViewCatOrderTypes = $derived(
    this.hasCatalogTabPerm('can_view_catalog_order_types', 'can_manage_catalog_order_types', 'view')
  );
  canManageCatOrderTypes = $derived(
    this.hasCatalogTabPerm('can_view_catalog_order_types', 'can_manage_catalog_order_types', 'manage')
  );
  canViewCatStatuses = $derived(
    this.hasCatalogTabPerm('can_view_catalog_mct_statuses', 'can_manage_catalog_mct_statuses', 'view')
  );
  canManageCatStatuses = $derived(
    this.hasCatalogTabPerm('can_view_catalog_mct_statuses', 'can_manage_catalog_mct_statuses', 'manage')
  );
  canViewCatalogsMasters = $derived(
    this.canViewCatalogsMastersBase &&
      (this.canViewCatTechs ||
        this.canViewCatCompanies ||
        this.canViewCatOrderTypes ||
        this.canViewCatStatuses)
  );
  canManageGovernance = $derived(
    (this.currentUser?.hierarchy_rank ?? 0) >= 100 &&
      Boolean(this.currentUser?.all_bases) &&
      Boolean(this.currentUser?.all_systems) &&
      this.hasModulePerm('can_manage_governance', false) &&
      this.hasModulePerm('can_view_governance', true)
  );
  canViewGovernance = $derived(
    this.canManageGovernance ||
      this.hasModulePerm('can_view_governance', (this.currentUser?.hierarchy_rank ?? 0) >= 100)
  );
  canEditGovernanceColonias = $derived(this.canManageGovernance || this.canEditCoverageMap);
  canViewChecklists = $derived.by(() => {
    if (!this.currentUser) return false;
    const raw = this.currentUser.permissions as Record<string, unknown> | undefined;
    const rawMaster = raw?.can_view_checklists;
    if (rawMaster === false) return false;
    if (rawMaster === true) return true;
    if (
      raw?.can_apply_checklists === true ||
      raw?.can_manage_checklist_templates === true ||
      raw?.can_approve_checklist_reopen === true ||
      raw?.can_export_checklists === true
    ) {
      return true;
    }
    return (this.currentUser.hierarchy_rank ?? 0) >= 50;
  });
  canApplyChecklists = $derived(
    this.canViewChecklists &&
      this.hasModulePerm('can_apply_checklists', (this.currentUser?.hierarchy_rank ?? 0) >= 50)
  );
  canManageChecklistTemplates = $derived(
    this.canViewChecklists &&
      this.hasModulePerm(
        'can_manage_checklist_templates',
        (this.currentUser?.hierarchy_rank ?? 0) >= 80
      )
  );
  canApproveChecklistReopen = $derived(
    this.canViewChecklists &&
      this.hasModulePerm(
        'can_approve_checklist_reopen',
        (this.currentUser?.hierarchy_rank ?? 0) >= 80
      )
  );
  canExportChecklists = $derived(
    this.canViewChecklists &&
      this.hasModulePerm('can_export_checklists', (this.currentUser?.hierarchy_rank ?? 0) >= 50)
  );
  canAccessNotificationCenter = $derived(
    this.canViewOrders ||
      this.canMoveOutOfEnse ||
      this.canViewImport ||
      this.canViewChecklists
  );
  canViewAnyAdminCatalogs = $derived(this.canViewCatalogsMasters || this.canViewGovernance);
  canViewActivityLogs = $derived(
    this.hasModulePerm('can_view_activity_logs', (this.currentUser?.hierarchy_rank ?? 0) >= 80)
  );
  hasAnyAllowedView = $derived(
    this.canViewOrders ||
      this.canViewTechMonitor ||
      this.canViewFieldVisibility ||
      this.canViewCoverageMap ||
      this.canViewChecklists ||
      this.canViewDashboard ||
      this.canViewImport ||
      this.canMoveOutOfEnse ||
      this.canViewAnyAdminCatalogs ||
      this.canViewActivityLogs ||
      Boolean(this.currentUser?.can_view_security_module)
  );

  ensureCanManageOrders(actionLabel = 'modificar o programar órdenes de trabajo'): boolean {
    if (this.canManageOrders) return true;
    this.showNotification(
      `Modo solo vista: tu nivel permite consultar órdenes, pero no tiene permiso para ${actionLabel}.`,
      'warning',
      'Solo Vista (Control de Órdenes)'
    );
    return false;
  }

  ensureCanManageGovernance(
    actionLabel = 'modificar configuraciones globales de Gobernanza'
  ): boolean {
    if (this.canManageGovernance) return true;
    this.showNotification(
      `Modo solo lectura: tu cuenta puede consultar Gobernanza, pero no tiene permiso para ${actionLabel}.`,
      'warning',
      'Solo Lectura (Gobernanza)'
    );
    return false;
  }

  ensureCanManageCatalog(
    subtab: AdminMasterSubtab,
    actionLabel = 'crear o modificar registros en este catálogo'
  ): boolean {
    const allowed =
      subtab === 'technicians'
        ? this.canManageCatTechs
        : subtab === 'companies'
          ? this.canManageCatCompanies
          : subtab === 'order_types'
            ? this.canManageCatOrderTypes
            : this.canManageCatStatuses;
    if (allowed) return true;
    this.showNotification(
      `Modo solo vista: tu nivel permite consultar esta pestaña, pero no tiene permiso para ${actionLabel}.`,
      'warning',
      'Solo Vista (Catálogo)'
    );
    return false;
  }

  isDashboardTabAllowed(tab: DashboardTabKey): boolean {
    if (tab === 'general') return this.canViewDashGeneral;
    if (tab === 'order_types') return this.canViewDashOrderTypes;
    if (tab === 'zones') return this.canViewDashZones;
    if (tab === 'technicians') return this.canViewDashTechs;
    if (tab === 'recurrence') return this.canViewDashRecurrence;
    if (tab === 'warranties') return this.canViewDashWarranties;
    return false;
  }

  getFirstAllowedDashboardTab(): DashboardTabKey {
    if (this.canViewDashGeneral) return 'general';
    if (this.canViewDashOrderTypes) return 'order_types';
    if (this.canViewDashZones) return 'zones';
    if (this.canViewDashTechs) return 'technicians';
    if (this.canViewDashRecurrence) return 'recurrence';
    if (this.canViewDashWarranties) return 'warranties';
    return 'general';
  }

  isMasterSubtabAllowed(subtab: AdminMasterSubtab): boolean {
    if (subtab === 'technicians') return this.canViewCatTechs;
    if (subtab === 'companies') return this.canViewCatCompanies;
    if (subtab === 'order_types') return this.canViewCatOrderTypes;
    if (subtab === 'mct_statuses') return this.canViewCatStatuses;
    return false;
  }

  getFirstAllowedMasterSubtab(): AdminMasterSubtab {
    if (this.canViewCatTechs) return 'technicians';
    if (this.canViewCatCompanies) return 'companies';
    if (this.canViewCatOrderTypes) return 'order_types';
    if (this.canViewCatStatuses) return 'mct_statuses';
    return 'technicians';
  }

  isViewAllowed(view: ActiveView): boolean {
    if (!this.currentUser) return true;
    if (view === 'orders') return this.canViewOrders;
    if (view === 'access_control') return Boolean(this.currentUser.can_view_security_module);
    if (view === 'logs') return this.canViewActivityLogs;
    if (view === 'dashboard') return this.canViewDashboard;
    if (view === 'import') return this.canViewImport || this.canMoveOutOfEnse;
    if (view === 'technicians') return this.canViewTechMonitor;
    if (view === 'field_visibility') return this.canViewFieldVisibility;
    if (view === 'map') return this.canViewCoverageMap;
    if (view === 'checklists') return this.canViewChecklists;
    if (view === 'catalogs') return this.canViewAnyAdminCatalogs;
    return true;
  }

  getFirstAllowedView(): ActiveView {
    if (this.canViewOrders) return 'orders';
    if (this.canViewTechMonitor) return 'technicians';
    if (this.canViewFieldVisibility) return 'field_visibility';
    if (this.canViewCoverageMap) return 'map';
    if (this.canViewChecklists) return 'checklists';
    if (this.canViewDashboard) return 'dashboard';
    if (this.canViewImport || this.canMoveOutOfEnse) return 'import';
    if (this.canViewAnyAdminCatalogs) return 'catalogs';
    if (this.canViewActivityLogs) return 'logs';
    if (this.currentUser?.can_view_security_module) return 'access_control';
    return 'orders';
  }

  isChecklistSubtabAllowed(sub: ChecklistSubtab): boolean {
    if (!this.canViewChecklists) return false;
    if (sub === 'apply') return this.canApplyChecklists;
    if (sub === 'config') return this.canManageChecklistTemplates;
    return true;
  }

  getFirstAllowedChecklistSubtab(): ChecklistSubtab {
    if (this.canApplyChecklists) return 'apply';
    if (this.canViewChecklists) return 'history';
    if (this.canManageChecklistTemplates) return 'config';
    return 'history';
  }

  toggleSidebar = (): void => {
    this.isSidebarCollapsed = !this.isSidebarCollapsed;
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('jantrar-sidebar-collapsed', this.isSidebarCollapsed ? 'true' : 'false');
    }
  };

  openMobileSidebar = (): void => {
    this.isMobileSidebarOpen = true;
  };

  closeMobileSidebar = (): void => {
    this.isMobileSidebarOpen = false;
  };

  toggleMobileSidebar = (): void => {
    this.isMobileSidebarOpen = !this.isMobileSidebarOpen;
  };

  goToBranchMappings = (): void => {
    if (!this.canViewGovernance) return;
    this.isMobileSidebarOpen = false;
    this.activeView = 'catalogs';
    this.adminScope = 'governance';
    this.adminGovSubtab = 'branch_mappings';
    this.adminCatalogSubtab = 'branch_mappings';
    emitDomainEvent('nav:goToBranchMappings');
  };

  goToStatusMappings = (): void => {
    if (!this.canViewGovernance) return;
    this.isMobileSidebarOpen = false;
    this.activeView = 'catalogs';
    this.adminScope = 'governance';
    this.adminGovSubtab = 'status_mappings';
    this.adminCatalogSubtab = 'status_mappings';
    emitDomainEvent('nav:goToStatusMappings');
  };

  // === NOTIFICATIONS & DESTRUCTIVE MODAL ===
  showNotification = (
    message: string,
    type: 'error' | 'success' | 'warning' | 'info' = 'info',
    title?: string,
    durationMs: number = 5000
  ): void => {
    const id = Math.random().toString(36).substring(2, 9);
    this.notifications = [...this.notifications, { id, type, message, title }];
    const timer = setTimeout(() => {
      this.notificationTimers.delete(timer);
      this.dismissNotification(id);
    }, durationMs);
    this.notificationTimers.add(timer);
  };

  dismissNotification = (id: string): void => {
    this.notifications = this.notifications.filter((n) => n.id !== id);
  };

  requestDeleteConfirmation = (
    title: string,
    message: string,
    onConfirm: () => Promise<void>,
    options?: { countdownLabel?: string; actionLabel?: string; busyLabel?: string }
  ): void => {
    this.deleteModalTitle = title;
    this.deleteModalMessage = message;
    this.deleteCountdownLabel = options?.countdownLabel || 'Eliminar';
    this.deleteActionLabel = options?.actionLabel || 'Eliminar definitivamente';
    this.deleteBusyLabel = options?.busyLabel || 'Eliminando...';
    this.deleteCountdown = 5;
    this.pendingDeleteAction = onConfirm;
    this.clearConflictReview('delete');
    this.deleteModalOpen = true;
    if (this.deleteTimer) clearInterval(this.deleteTimer);
    this.deleteTimer = setInterval(() => {
      if (this.deleteCountdown > 1) {
        this.deleteCountdown--;
      } else {
        this.deleteCountdown = 0;
        if (this.deleteTimer) {
          clearInterval(this.deleteTimer);
          this.deleteTimer = null;
        }
      }
    }, 1000);
  };

  closeDeleteModal = (): void => {
    if (this.deleteTimer) {
      clearInterval(this.deleteTimer);
      this.deleteTimer = null;
    }
    this.clearConflictReview('delete');
    this.deleteModalOpen = false;
    this.pendingDeleteAction = null;
    this.isExecutingDelete = false;
  };

  executeDeleteAction = async (): Promise<void> => {
    if (this.deleteCountdown > 0 || !this.pendingDeleteAction || this.isExecutingDelete) return;
    if (this.isScopeConflictBlocked('delete')) return;
    this.isExecutingDelete = true;
    this.clearConflictReview('delete');
    try {
      await this.pendingDeleteAction();
      if (this.activeConflictReview?.scope === 'delete') {
        this.isExecutingDelete = false;
        return;
      }
      this.closeDeleteModal();
    } catch (err: any) {
      this.showNotification(`Error: ${err.message}`, 'error', 'Error al eliminar');
      this.isExecutingDelete = false;
    }
  };

  // === CONFLICTS ===
  setConflictHandler(adapter: ConflictHandlerAdapter | null): void {
    this.conflictAdapter = adapter;
  }

  registerOrderVersionLookup(fn: (orderId: string) => number | undefined): () => void {
    this.versionLookups.add(fn);
    return () => {
      this.versionLookups.delete(fn);
    };
  }

  findOrderVersion = (orderId: string): number | undefined => {
    for (const lookup of this.versionLookups) {
      const v = lookup(orderId);
      if (typeof v === 'number' && Number.isFinite(v) && v > 0) {
        return v;
      }
    }
    return undefined;
  };

  buildExpectedVersionsMap = (orderIds: string[]): Record<string, number> | undefined => {
    const map: Record<string, number> = {};
    for (const id of orderIds) {
      const version = this.findOrderVersion(id);
      if (typeof version === 'number' && Number.isFinite(version) && version > 0) {
        map[id] = version;
      }
    }
    return Object.keys(map).length > 0 ? map : undefined;
  };

  clearConflictReview = (scope?: ConflictReviewScope): void => {
    if (!scope || this.activeConflictReview?.scope === scope) {
      this.activeConflictReview = null;
    }
  };

  isScopeConflictBlocked = (scope: ConflictReviewScope): boolean => {
    if (!this.activeConflictReview || this.activeConflictReview.scope !== scope) return false;
    return (
      this.activeConflictReview.loadingDiff ||
      this.activeConflictReview.deletedRemotely ||
      !this.activeConflictReview.acknowledged
    );
  };

  handleOrderMutationError = (
    err: any,
    fallbackTitle: string,
    explicitScope?: ConflictReviewScope
  ): boolean => {
    if (err?.isAborted) return false;
    const is428 = err?.status === 428;
    const isConflict =
      err?.status === 409 ||
      is428 ||
      (typeof err?.message === 'string' &&
        (err.message.includes('Conflicto de') ||
          err.message.includes('expected_version') ||
          err.message.includes('expected_snapshot_hash')));
    if (isConflict) {
      const targetScope = explicitScope ?? this.conflictAdapter?.inferScope() ?? null;
      const conflictMsg =
        err?.message ||
        'Otro usuario modificó este registro mientras lo editabas. Se recargó el estado actual conservando tus notas en pantalla.';
      if (targetScope) {
        this.activeConflictReview = {
          scope: targetScope,
          message: conflictMsg,
          changes: [],
          loadingDiff: true,
          deletedRemotely: false,
          acknowledged: false,
        };
      }
      this.showNotification(
        conflictMsg,
        'warning',
        is428 ? 'Datos Desactualizados (428)' : 'Conflicto de Concurrencia (409)',
        9000
      );
      if (this.conflictAdapter) {
        void this.conflictAdapter.refreshAfterConflict(targetScope, is428);
      } else if (targetScope && this.activeConflictReview?.scope === targetScope) {
        this.activeConflictReview = {
          ...this.activeConflictReview,
          loadingDiff: false,
          changes: ['Los datos fueron actualizados para reflejar la versión vigente.'],
        };
      }
      return true;
    }
    if (err?.status === 403) {
      this.showNotification(
        err?.message || 'No cuentas con permisos para ejecutar esta acción.',
        'error',
        'Acceso Denegado (403)'
      );
      return false;
    }
    if (err?.status === 429) {
      this.showNotification(
        err?.message ||
          'Demasiadas solicitudes consecutivas. Espera unos segundos e intenta de nuevo.',
        'warning',
        'Límite de Solicitudes (429)'
      );
      return false;
    }
    this.showNotification(
      err?.message || 'Ocurrió un error al guardar los cambios.',
      'error',
      fallbackTitle
    );
    return false;
  };

  // === GLOBAL BASE FILTER ===
  saveBaseFilterToStorage(): void {
    try {
      const payload = {
        bases: Array.from(this.selectedBases),
        mode: this.baseFilterMode,
      };
      localStorage.setItem(STORAGE_KEY_BASES, JSON.stringify(payload));
    } catch (e) {
      console.error('Error guardando filtro de bases en localStorage', e);
    }
  }

  loadBaseFilterFromStorage(): void {
    try {
      const raw = localStorage.getItem(STORAGE_KEY_BASES);
      if (raw) {
        const parsed = JSON.parse(raw);
        if (Array.isArray(parsed.bases)) {
          if (this.currentUser && !this.currentUser.all_bases) {
            const allowedSet = new Set(
              this.currentUser.allowed_bases.flatMap((b) => [
                b.code.toUpperCase(),
                b.name.toUpperCase(),
              ])
            );
            this.selectedBases = new Set(
              parsed.bases.filter((val: string) => allowedSet.has(String(val).toUpperCase()))
            );
          } else {
            this.selectedBases = new Set(parsed.bases);
          }
        }
        if (parsed.mode === 'include' || parsed.mode === 'exclude') {
          this.baseFilterMode = parsed.mode;
        }
      }
    } catch (e) {
      console.error('Error cargando filtro de bases desde localStorage', e);
    }
  }

  handleBaseFilterChange = (): void => {
    this.saveBaseFilterToStorage();
    emitDomainEvent('baseScope:changed', { activeView: this.activeView });
  };

  clearBaseFilter = (): void => {
    this.selectedBases = new Set();
    this.baseFilterMode = 'include';
    this.handleBaseFilterChange();
  };

  // === THEMES & TAB PREFERENCES ===
  applyUserThemePreferences(user: AuthUserProfile | null): void {
    suppressTransitionOnThemeSwitch();
    if (!user) {
      this.themeMode = 'light';
      this.activeThemeId = 'jantrar-blue';
      this.ordersTabOrder = [...DEFAULT_ORDERS_TAB_ORDER];
      this.dashboardTabOrder = [...DEFAULT_DASHBOARD_TAB_ORDER];
      if (typeof localStorage !== 'undefined') {
        localStorage.removeItem('jantrar-theme');
        localStorage.removeItem('jantrar-accent-theme');
      }
      return;
    }
    const nextTheme = isValidAccentTheme(user.theme_id) ? user.theme_id : 'jantrar-blue';
    const rawMode = (user.theme_mode || '').toLowerCase();
    const nextMode: ThemeMode =
      rawMode === 'dark' || rawMode === 'system' || rawMode === 'light' ? rawMode : 'light';
    this.themeMode = nextMode;
    this.activeThemeId = nextTheme;
    const cachedOrdersRaw =
      typeof localStorage !== 'undefined'
        ? localStorage.getItem(`jantrar-orders-tab-order-${user.id}`)
        : null;
    const cachedDashRaw =
      typeof localStorage !== 'undefined'
        ? localStorage.getItem(`jantrar-dashboard-tab-order-${user.id}`)
        : null;
    let parsedOrdersCache: string[] | null = null;
    let parsedDashCache: string[] | null = null;
    try {
      if (cachedOrdersRaw) parsedOrdersCache = JSON.parse(cachedOrdersRaw);
    } catch (err) {
      console.debug('Ignorando cache inválido de pestañas de órdenes:', err);
    }
    try {
      if (cachedDashRaw) parsedDashCache = JSON.parse(cachedDashRaw);
    } catch (err) {
      console.debug('Ignorando cache inválido de pestañas de dashboard:', err);
    }

    this.ordersTabOrder = normalizeTabOrder(
      user.orders_tab_order?.length ? user.orders_tab_order : parsedOrdersCache,
      DEFAULT_ORDERS_TAB_ORDER
    );
    this.dashboardTabOrder = normalizeTabOrder(
      user.dashboard_tab_order?.length ? user.dashboard_tab_order : parsedDashCache,
      DEFAULT_DASHBOARD_TAB_ORDER
    );
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('jantrar-theme', nextMode);
      localStorage.setItem('jantrar-accent-theme', nextTheme);
      localStorage.setItem(`jantrar-orders-tab-order-${user.id}`, JSON.stringify(this.ordersTabOrder));
      localStorage.setItem(
        `jantrar-dashboard-tab-order-${user.id}`,
        JSON.stringify(this.dashboardTabOrder)
      );
    }
  }

  async persistTabOrderPreferences(
    bar: 'orders' | 'dashboard',
    nextOrder: string[]
  ): Promise<void> {
    if (!this.currentUser) return;
    const userId = this.currentUser.id;
    if (typeof localStorage !== 'undefined') {
      const storageKey =
        bar === 'orders'
          ? `jantrar-orders-tab-order-${userId}`
          : `jantrar-dashboard-tab-order-${userId}`;
      localStorage.setItem(storageKey, JSON.stringify(nextOrder));
    }
    this.currentUser = {
      ...this.currentUser,
      ...(bar === 'orders' ? { orders_tab_order: nextOrder } : { dashboard_tab_order: nextOrder }),
    };
    try {
      const updated = await updateMyThemePreferences(
        bar === 'orders' ? { orders_tab_order: nextOrder } : { dashboard_tab_order: nextOrder }
      );
      if (this.currentUser?.id === updated.id) {
        this.currentUser = {
          ...this.currentUser,
          orders_tab_order: updated.orders_tab_order ?? nextOrder,
          dashboard_tab_order:
            updated.dashboard_tab_order ?? this.currentUser.dashboard_tab_order,
        };
      }
    } catch (err) {
      console.warn('No se pudo guardar el orden de pestañas del usuario:', err);
    }
  }

  async persistUserThemePreferences(nextThemeId: AccentThemeId, nextMode: ThemeMode): Promise<void> {
    if (typeof localStorage !== 'undefined' && this.currentUser) {
      localStorage.setItem('jantrar-theme', nextMode);
      localStorage.setItem('jantrar-accent-theme', nextThemeId);
    }
    if (!this.currentUser) return;
    this.currentUser = {
      ...this.currentUser,
      theme_id: nextThemeId,
      theme_mode: nextMode,
    };
    try {
      const updated = await updateMyThemePreferences({
        theme_id: nextThemeId,
        theme_mode: nextMode,
      });
      if (this.currentUser?.id === updated.id) {
        this.currentUser = updated;
      }
    } catch (err) {
      console.warn('No se pudieron guardar las preferencias de tema del usuario:', err);
    }
  }

  setThemeMode = (mode: ThemeMode): void => {
    suppressTransitionOnThemeSwitch();
    const nextTheme: AccentThemeId =
      this.activeThemeMeta.modeLock !== null ? 'jantrar-blue' : this.activeThemeId;
    this.themeMode = mode;
    this.activeThemeId = nextTheme;
    void this.persistUserThemePreferences(nextTheme, mode);
  };

  setAccentTheme = (themeId: AccentThemeId): void => {
    suppressTransitionOnThemeSwitch();
    this.activeThemeId = themeId;
    void this.persistUserThemePreferences(themeId, this.themeMode);
  };

  handleTabDragStart = (bar: 'orders' | 'dashboard', key: string, e: DragEvent): void => {
    this.draggingTabBar = bar;
    this.draggingTabKey = key;
    this.tabDropTarget = null;
    if (e.dataTransfer) {
      e.dataTransfer.effectAllowed = 'move';
      e.dataTransfer.setData('text/plain', key);
    }
  };

  handleTabDragOver = (bar: 'orders' | 'dashboard', key: string, e: DragEvent): void => {
    if (this.draggingTabBar !== bar || !this.draggingTabKey) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = 'move';
    if (this.draggingTabKey === key) {
      this.tabDropTarget = null;
      return;
    }
    const targetEl = e.currentTarget as HTMLElement | null;
    if (!targetEl) return;
    const rect = targetEl.getBoundingClientRect();
    const side: 'before' | 'after' = e.clientX < rect.left + rect.width / 2 ? 'before' : 'after';
    if (
      !this.tabDropTarget ||
      this.tabDropTarget.bar !== bar ||
      this.tabDropTarget.key !== key ||
      this.tabDropTarget.side !== side
    ) {
      this.tabDropTarget = { bar, key, side };
    }
  };

  handleTabContainerDragOver = (bar: 'orders' | 'dashboard', e: DragEvent): void => {
    if (this.draggingTabBar !== bar || !this.draggingTabKey) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = 'move';
  };

  commitTabReorder = (
    bar: 'orders' | 'dashboard',
    fallbackTargetKey?: string,
    e?: DragEvent
  ): void => {
    if (this.draggingTabBar !== bar || !this.draggingTabKey) {
      this.draggingTabBar = null;
      this.draggingTabKey = null;
      this.tabDropTarget = null;
      return;
    }
    if (e) {
      e.preventDefault();
      e.stopPropagation();
    }

    const dragged = this.draggingTabKey;
    const targetKey = this.tabDropTarget?.bar === bar ? this.tabDropTarget.key : fallbackTargetKey;
    const side: 'before' | 'after' =
      this.tabDropTarget?.bar === bar ? this.tabDropTarget.side : 'after';

    this.draggingTabBar = null;
    this.draggingTabKey = null;
    this.tabDropTarget = null;
    this.suppressTabClickUntil = Date.now() + 180;

    if (!targetKey || targetKey === dragged) return;

    if (bar === 'orders') {
      const next = reorderTabArray(
        this.ordersTabOrder,
        dragged as OrderTab,
        targetKey as OrderTab,
        side
      );
      if (next) {
        this.ordersTabOrder = next;
        void this.persistTabOrderPreferences('orders', next);
      }
    } else {
      const next = reorderTabArray(
        this.dashboardTabOrder,
        dragged as DashboardTabKey,
        targetKey as DashboardTabKey,
        side
      );
      if (next) {
        this.dashboardTabOrder = next;
        void this.persistTabOrderPreferences('dashboard', next);
      }
    }
  };

  handleTabDragEnd = (): void => {
    if (this.draggingTabKey) {
      this.suppressTabClickUntil = Date.now() + 140;
    }
    this.draggingTabBar = null;
    this.draggingTabKey = null;
    this.tabDropTarget = null;
  };

  handleTabKeyReorder = (
    bar: 'orders' | 'dashboard',
    key: string,
    e: KeyboardEvent
  ): void => {
    if (!e.altKey || (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight')) return;
    e.preventDefault();
    const step = e.key === 'ArrowLeft' ? -1 : 1;
    if (bar === 'orders') {
      const idx = this.ordersTabOrder.indexOf(key as OrderTab);
      const nextIdx = idx + step;
      if (idx === -1 || nextIdx < 0 || nextIdx >= this.ordersTabOrder.length) return;
      const next = [...this.ordersTabOrder];
      [next[idx], next[nextIdx]] = [next[nextIdx], next[idx]];
      this.ordersTabOrder = next;
      void this.persistTabOrderPreferences('orders', next);
    } else {
      const idx = this.dashboardTabOrder.indexOf(key as DashboardTabKey);
      const nextIdx = idx + step;
      if (idx === -1 || nextIdx < 0 || nextIdx >= this.dashboardTabOrder.length) return;
      const next = [...this.dashboardTabOrder];
      [next[idx], next[nextIdx]] = [next[nextIdx], next[idx]];
      this.dashboardTabOrder = next;
      void this.persistTabOrderPreferences('dashboard', next);
    }
  }

  // === SESSION LIFECYCLE HOOKS ===
  registerSessionResetHook(fn: (clearStorage: boolean) => void): () => void {
    this.resetHooks.add(fn);
    return () => {
      this.resetHooks.delete(fn);
    };
  }

  setBootSystemHealthHook(fn: () => Promise<void>): void {
    this.bootSystemHealthHook = fn;
  }

  cleanupTimers(): void {
    if (this.deleteTimer) {
      clearInterval(this.deleteTimer);
      this.deleteTimer = null;
    }
    for (const t of this.notificationTimers) {
      clearTimeout(t);
    }
    this.notificationTimers.clear();
  }

  clearAllSensitiveSessionState(clearStorage: boolean): void {
    this.sessionGeneration += 1;
    this.cleanupTimers();
    abortPendingApiRequests(clearStorage ? 'session-ended' : 'session-switched');

    this.selectedBases = new Set();
    this.baseFilterMode = 'include';
    this.isBaseDropdownOpen = false;
    this.isMobileSidebarOpen = false;
    this.isAlertsBellOpen = false;
    this.pendingOpenChecklistInspectionId = null;
    this.pendingChecklistWorkflowFilter = null;
    this.isAccountMenuOpen = false;
    this.isThemeMenuOpen = false;
    this.notifications = [];
    this.activeConflictReview = null;
    this.deleteModalOpen = false;
    this.pendingDeleteAction = null;
    this.isExecutingDelete = false;
    this.ordersStale = false;
    this.dashboardStale = false;

    for (const hook of this.resetHooks) {
      hook(clearStorage);
    }

    if (clearStorage) {
      this.activeView = 'orders';
      if (typeof localStorage !== 'undefined') {
        try {
          localStorage.removeItem(STORAGE_KEY_BASES);
          localStorage.removeItem(SNOOZE_STORAGE_KEY);
          localStorage.removeItem(SOUND_MUTE_STORAGE_KEY);
          for (const k of Object.keys(localStorage)) {
            if (k !== AUTH_SYNC_STORAGE_KEY && (k.startsWith('jantrar-') || k.startsWith('jantrar_'))) {
              localStorage.removeItem(k);
            }
          }
        } catch {
          // ignore storage cleanup errors
        }
      }
      if (typeof window !== 'undefined' && window.location.hash) {
        window.history.replaceState(null, '', window.location.pathname + window.location.search);
      }
    }
  }

  handleAuthenticated = async (resp: LoginResponse): Promise<void> => {
    this.clearAllSensitiveSessionState(false);
    clearLegacyStoredAuthTokens();
    this.sessionNotice = null;
    this.resetActivityTracking();
    this.currentUser = resp.user;
    this.applyUserThemePreferences(resp.user);
    this.cpCurrentPassword = '';
    this.cpNewPassword = '';
    this.cpConfirmPassword = '';
    this.cpError = null;
    this.authNeedsSetup = false;
    if (!this.isViewAllowed(this.activeView)) {
      this.activeView = 'orders';
    }
    if (!resp.user.must_change_password && this.bootSystemHealthHook) {
      await this.bootSystemHealthHook();
    }
  };

  openLogoutModal = (): void => {
    this.isAccountMenuOpen = false;
    this.isThemeMenuOpen = false;
    this.isAlertsBellOpen = false;
    this.isLogoutModalOpen = true;
  };

  closeLogoutModal = (): void => {
    if (this.isLoggingOut) return;
    this.isLogoutModalOpen = false;
  };

  confirmLogout = async (): Promise<void> => {
    if (this.isLoggingOut) return;
    this.isLoggingOut = true;
    try {
      await Promise.all([
        this.handleLogout(),
        new Promise<void>((resolve) => setTimeout(resolve, 420)),
      ]);
      this.isLogoutModalOpen = false;
    } finally {
      this.isLoggingOut = false;
    }
  };

  handleLogout = async (): Promise<void> => {
    if (this.logoutInFlight) return this.logoutInFlight;
    this.logoutInFlight = (async () => {
      try {
        await logoutUser();
      } finally {
        this.sessionNotice = null;
        this.resetActivityTracking();
        this.currentUser = null;
        this.applyUserThemePreferences(null);
        this.clearAllSensitiveSessionState(true);
      }
    })();
    try {
      await this.logoutInFlight;
    } finally {
      this.logoutInFlight = null;
    }
  };

  resetActivityTracking = (): void => {
    this.lastUserInteractionAt = 0;
    this.lastServerTouchAt = Date.now();
  };

  markUserInteraction = (): void => {
    if (!this.currentUser) return;
    const now = Date.now();
    if (now - this.lastUserInteractionAt >= 5_000) {
      this.lastUserInteractionAt = now;
    }
  };

  markServerActivityTouched = (): void => {
    this.lastServerTouchAt = Date.now();
  };

  syncSessionActivityIfActive = async (): Promise<void> => {
    if (!this.currentUser || this.activityTouchInFlight) return;
    const now = Date.now();
    if (
      this.lastUserInteractionAt <= this.lastServerTouchAt ||
      now - this.lastServerTouchAt < 4 * 60_000
    ) {
      return;
    }
    const run = (async () => {
      try {
        await touchSessionActivity();
      } catch {
        // 401 es manejado por el interceptor global de sesión
      } finally {
        this.activityTouchInFlight = null;
      }
    })();
    this.activityTouchInFlight = run;
    await run;
  };

  refreshCurrentProfile = async (): Promise<void> => {
    try {
      this.currentUser = await fetchCurrentUser();
      this.applyUserThemePreferences(this.currentUser);
      if (!this.isViewAllowed(this.activeView)) {
        this.activeView = 'orders';
      }
    } catch {
      // Manejado por el interceptor 401
    }
  };

  openChangePasswordModal = (): void => {
    this.cpCurrentPassword = '';
    this.cpNewPassword = '';
    this.cpConfirmPassword = '';
    this.cpError = null;
    this.isChangePasswordModalOpen = true;
  }

  handleSubmitChangePassword = async (e: SubmitEvent): Promise<void> => {
    e.preventDefault();
    this.cpError = null;
    if (!this.cpCurrentPassword || !this.cpNewPassword) {
      this.cpError = 'Completa tu contraseña actual y la nueva contraseña.';
      return;
    }
    if (this.cpNewPassword.trim().length === 0) {
      this.cpError = 'La nueva contraseña no puede consistir únicamente en espacios.';
      return;
    }
    if ([...this.cpNewPassword].length < 8) {
      this.cpError =
        'La nueva contraseña debe tener al menos 8 caracteres (puedes usar una frase segura con espacios o símbolos).';
      return;
    }
    if (this.cpNewPassword !== this.cpConfirmPassword) {
      this.cpError = 'La confirmación de la nueva contraseña no coincide.';
      return;
    }
    const wasForced = Boolean(this.currentUser?.must_change_password);
    this.cpSubmitting = true;
    try {
      const res = await changeOwnPassword({
        current_password: this.cpCurrentPassword,
        new_password: this.cpNewPassword,
      });
      this.cpCurrentPassword = '';
      this.cpNewPassword = '';
      this.cpConfirmPassword = '';
      this.isChangePasswordModalOpen = false;
      if (res && res.user) {
        this.currentUser = res.user;
        this.applyUserThemePreferences(res.user);
      } else {
        await this.refreshCurrentProfile();
      }
      this.showNotification(
        'Tu contraseña se actualizó y tu sesión fue renovada cerrando otras sesiones abiertas.',
        'success',
        'Contraseña Actualizada'
      );
      if (wasForced && this.currentUser && !this.currentUser.must_change_password) {
        if (!this.isViewAllowed(this.activeView)) {
          this.activeView = 'orders';
        }
        if (this.bootSystemHealthHook) {
          await this.bootSystemHealthHook();
        }
      }
    } catch (err: any) {
      this.cpError = err?.message || 'No se pudo cambiar la contraseña.';
    } finally {
      this.cpSubmitting = false;
    }
  };

  applyActiveBranding = (branding: ActiveBrandingResponse | null): void => {
    this.activeBranding = branding;
  };

  loadActiveBranding = async (): Promise<void> => {
    try {
      const branding = await fetchActiveBranding();
      this.activeBranding = branding;
    } catch {
      // Keep built-in ORDEXA identity if branding endpoint is temporarily unavailable
    }
  };
}

export const appSession = new AppSessionStore();
