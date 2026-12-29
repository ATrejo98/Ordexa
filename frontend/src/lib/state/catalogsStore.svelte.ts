import {
  activateBrandLogo,
  batchDeleteOrderTypes,
  batchSaveJirehColoniaMappings,
  createBase,
  createCompany,
  createJantrarStatus,
  createSector,
  createStatus,
  createSubcategory,
  createSystem,
  createTechnician,
  createWarrantySchemeRule,
  deactivateBrandLogos,
  deleteBase,
  deleteBrandLogo,
  deleteCompany,
  deleteJantrarStatus,
  deleteJirehBaseMapping,
  deleteJirehColoniaMapping,
  deleteJirehTechnicianMapping,
  deleteOrderType,
  deleteSector,
  deleteStatus,
  deleteStatusMapping,
  deleteSubcategory,
  deleteSystem,
  deleteTechnician,
  deleteWarrantySchemeRule,
  detectExcelHeaders,
  exportTechniciansCatalogExcelFile,
  fetchBases,
  fetchBrandLogos,
  fetchCompanies,
  fetchDashboardSettings,
  fetchJantrarStatuses,
  fetchJirehBaseMappings,
  fetchJirehColoniaMappings,
  fetchJirehTechnicianMappings,
  fetchOrderCategoriesSummary,
  fetchOrderTypes,
  fetchPriorities,
  fetchSectors,
  fetchSlaSettings,
  fetchStatusMappings,
  fetchStatuses,
  fetchSubcategories,
  fetchSystemMappings,
  fetchSystems,
  fetchTargetFields,
  fetchTechnicianDependencies,
  fetchTechnicians,
  fetchTechniciansDailyAvailability,
  fetchWarrantyRulesConfig,
  governanceDeleteTechnician,
  purgeUnusedOrderTypes,
  purgeUnusedStatusMappings,
  syncTechnicianJirehLinks,
  saveJirehBaseMapping,
  saveJirehColoniaMapping,
  saveJirehTechnicianMapping,
  saveStatusMapping,
  saveSystemMappings,
  setTechnicianActiveStatus,
  setTechnicianDailyRole,
  unlinkJirehBaseMapping,
  unlinkTechnicianBase,
  updateBase,
  updateCompanyRules,
  updateDashboardSettings,
  updateJantrarStatus,
  updateOrderType,
  updateOrderTypeCategory,
  updateOrderTypeUnifiedType,
  updatePriorityConfig,
  updateSector,
  updateSlaSettings,
  updateStatus,
  updateSubcategory,
  updateSystem,
  updateTechnician,
  updateWarrantyPolicy,
  updateWarrantySchemeRule,
  uploadBrandLogo,
  isIgnorableSessionOrAbortError,
  logStoreLoadError,
} from '../api';
import { formatIsoDate as formatDate } from '../dateFormat';
import { matchesSmartFilter } from '../filterUtils';
import type { FilterOption } from '../SmartFilterDropdown.svelte';
import {
  buildTechnicianFilterOptions,
  getCategoryColorBySubcategories,
  getCategoryLabelBySubcategories,
  resolvePriorityMeta,
} from '../uiHelpers';
import type {
  Base,
  BrandLogoSummary,
  BrandLogosGalleryResponse,
  Company,
  ContractorCategoryLimitInput,
  ContractorQuotaGroup,
  ContractorQuotaGroupInput,
  ExternalStatusMappingView,
  ExternalSystem,
  JantrarOrderStatus,
  JirehBaseMappingView,
  JirehColoniaMappingView,
  JirehTechnicianMappingView,
  MctTrackingStatus,
  OperationSubcategory,
  OrderCategorySummary,
  OrderTypeConfig,
  PriorityConfig,
  SaveColumnMappingItem,
  Sector,
  SlaThresholdSettings,
  SystemColumnMapping,
  TargetFieldDefinition,
  Technician,
  TechnicianDailyAvailability,
  TechnicianDependenciesReport,
  WarrantyRulesConfigResponse,
  WarrantySchemeRule,
  WorkOrder,
} from '../types';
import { appSession } from './appSession.svelte';
import { emitDomainEvent, onDomainEvent } from './domainEvents';

export interface EditableQuotaGroup {
  code: string;
  name: string;
  daily_max_orders: string;
  category_codes: string[];
  is_catch_all: boolean;
}

const DEFAULT_SLA_SETTINGS: SlaThresholdSettings = {
  id: '',
  green_max_days: 1,
  yellow_max_days: 3,
  red_min_days: 4,
  enabled_tabs: ['pendientes', 'programadas'],
  reprogram_alert_enabled: true,
  reprogram_alert_time: '14:30',
  reprogram_reminder_minutes: 40,
  reprogram_sound_enabled: true,
  created_at: '',
  updated_at: '',
};

const DEFAULT_PRIORITIES: PriorityConfig[] = [
  { level: 1, code: 'URGENTE', name: 'Urgente', color_hex: '#EF4444', sort_order: 10, created_at: '', updated_at: '' },
  { level: 2, code: 'ALTA', name: 'Alta', color_hex: '#F59E0B', sort_order: 20, created_at: '', updated_at: '' },
  { level: 3, code: 'NORMAL', name: 'Normal', color_hex: '#64748B', sort_order: 30, created_at: '', updated_at: '' },
  { level: 4, code: 'BAJA', name: 'Baja', color_hex: '#0EA5E9', sort_order: 40, created_at: '', updated_at: '' },
];

export class CatalogsStore {
  // === SHARED OPERATIONAL CATALOGS ===
  bases = $state<Base[]>([]);
  sectors = $state<Sector[]>([]);
  allTechnicians = $state<Technician[]>([]);
  technicians = $derived(this.allTechnicians.filter((t) => t.is_active && t.crew_role !== 'AUXILIAR'));
  activeTechniciansCount = $derived(this.allTechnicians.filter((t) => t.is_active).length);
  inactiveTechniciansCount = $derived(this.allTechnicians.filter((t) => !t.is_active).length);
  leadersCount = $derived(this.allTechnicians.filter((t) => t.crew_role !== 'AUXILIAR').length);
  auxiliariesCount = $derived(this.allTechnicians.filter((t) => t.crew_role === 'AUXILIAR').length);
  companies = $state<Company[]>([]);
  statuses = $state<MctTrackingStatus[]>([]);
  jantrarStatuses = $state<JantrarOrderStatus[]>([]);
  statusMappings = $state<ExternalStatusMappingView[]>([]);
  orderTypes = $state<OrderTypeConfig[]>([]);
  subcategories = $state<OperationSubcategory[]>([]);
  categoriesSummary = $state<OrderCategorySummary[]>([]);
  categoriesSummaryLoading = $state<boolean>(false);
  slaSettings = $state<SlaThresholdSettings>({ ...DEFAULT_SLA_SETTINGS });
  priorityConfigs = $state<PriorityConfig[]>([...DEFAULT_PRIORITIES]);
  systems = $state<ExternalSystem[]>([]);
  targetFields = $state<TargetFieldDefinition[]>([]);
  jirehBaseMappings = $state<JirehBaseMappingView[]>([]);
  jirehMappings = $state<JirehTechnicianMappingView[]>([]);
  jirehColonias = $state<JirehColoniaMappingView[]>([]);
  warrantyRulesConfig = $state<WarrantyRulesConfigResponse | null>(null);
  dashboardTopLimit = $state<number>(10);

  // === DAILY AVAILABILITY ===
  mctAvailabilityDate = $state<string>(new Date().toISOString().split('T')[0]);
  mctDailyAvailability = $state<TechnicianDailyAvailability[]>([]);
  mctAvailabilityLoading = $state<boolean>(false);
  updatingDailyRoleTechId = $state<string | null>(null);
  assignModalAvailability = $state<TechnicianDailyAvailability[]>([]);
  batchModalAvailability = $state<TechnicianDailyAvailability[]>([]);
  drawerModalAvailability = $state<TechnicianDailyAvailability[]>([]);

  // === BASES & BRANCH MAPPINGS UI ===
  jirehBaseMappingsLoading = $state<boolean>(false);
  newBaseCode = $state<string>('');
  newBaseName = $state<string>('');
  isCreatingBase = $state<boolean>(false);
  editingBase = $state<Base | null>(null);
  editBaseCode = $state<string>('');
  editBaseName = $state<string>('');
  isEditingBaseModalOpen = $state<boolean>(false);
  isUpdatingBase = $state<boolean>(false);
  baseSearchQuery = $state<string>('');
  baseViewMode = $state<'grid' | 'table'>('grid');
  isBaseFormCollapsed = $state<boolean>(false);

  branchMappingSearch = $state<string>('');
  branchMappingSystemFilter = $state<Set<string>>(new Set());
  branchMappingSystemMode = $state<'include' | 'exclude'>('include');
  branchMappingStatusFilter = $state<Set<string>>(new Set());
  branchMappingStatusMode = $state<'include' | 'exclude'>('include');

  isMapBaseModalOpen = $state<boolean>(false);
  pendingMapJirehBranch = $state<string>('');
  pendingMapBaseId = $state<string>('');
  pendingMapOrdersCount = $state<number>(0);
  pendingMapSourceSystem = $state<string>('JIREH');
  isMappingBaseExecuting = $state<boolean>(false);

  // === SECTORS & COLONIAS UI ===
  sectorsLoading = $state<boolean>(false);
  newSectorName = $state<string>('');
  newSectorBaseId = $state<string>('');
  newSectorCode = $state<string>('');
  newSectorDescription = $state<string>('');
  isSavingSector = $state<boolean>(false);
  editingSector = $state<Sector | null>(null);
  editSectorName = $state<string>('');
  editSectorBaseId = $state<string>('');
  editSectorCode = $state<string>('');
  editSectorDescription = $state<string>('');
  isEditingSectorModalOpen = $state<boolean>(false);
  isUpdatingSector = $state<boolean>(false);
  sectorSearchQuery = $state<string>('');
  sectorBaseFilter = $state<Set<string>>(new Set());
  sectorBaseFilterMode = $state<'include' | 'exclude'>('include');
  sectorViewMode = $state<'grid' | 'table'>('grid');
  isSectorFormCollapsed = $state<boolean>(false);

  jirehColoniasLoading = $state<boolean>(false);
  coloniaSearchQuery = $state<string>('');
  coloniaFilterMode = $state<'all' | 'unlinked' | 'linked'>('all');
  coloniaSystemFilter = $state<Set<string>>(new Set());
  coloniaSystemMode = $state<'include' | 'exclude'>('include');
  selectedSectorForColonia = $state<Record<string, string>>({});
  selectedColoniaNames = $state<Set<string>>(new Set());
  batchColoniaSectorId = $state<string>('');
  isBatchLinkingColonias = $state<boolean>(false);

  // === SYSTEMS & MAPPINGS UI ===
  systemsLoading = $state<boolean>(false);
  targetFieldsLoading = $state<boolean>(false);
  selectedSystemForMapping = $state<ExternalSystem | null>(null);
  activeSystemMappings = $state<SystemColumnMapping[]>([]);
  mappingsLoading = $state<boolean>(false);
  detectedHeadersForSystem = $state<string[]>([]);
  sampleDataRows = $state<Record<string, any>[]>([]);
  detectedFileName = $state<string>('');
  isDetectingHeaders = $state<boolean>(false);
  detectHeadersError = $state<string | null>(null);
  isSavingMappings = $state<boolean>(false);
  mappingFilterCategory = $state<string>('TODAS');
  mappingSearchQuery = $state<string>('');
  editableMappings = $state<
    Record<
      string,
      { source_column: string; is_required: boolean; default_value: string; transformation_rule: string }
    >
  >({});

  isSystemModalOpen = $state<boolean>(false);
  systemModalMode = $state<'create' | 'edit'>('create');
  editingSystemId = $state<string>('');
  systemFormCode = $state<string>('');
  systemFormName = $state<string>('');
  systemFormDescription = $state<string>('');
  isSavingSystem = $state<boolean>(false);
  systemModalError = $state<string | null>(null);

  // === STATUSES & STATUS MAPPINGS UI ===
  statusSearch = $state<string>('');
  newStatusName = $state<string>('');
  newStatusCode = $state<string>('');
  newStatusColor = $state<string>('#0080FF');
  newStatusIsFinal = $state<boolean>(false);
  newStatusSortOrder = $state<number | null>(null);
  newStatusTargetTab = $state<'ABIERTA' | 'EN_EJECUCION' | 'EJECUTADA' | 'ANULADA'>('ABIERTA');
  isSavingStatus = $state<boolean>(false);
  statusesLoading = $state<boolean>(false);

  editingStatus = $state<MctTrackingStatus | null>(null);
  editStatusName = $state<string>('');
  editStatusColor = $state<string>('#0080FF');
  editStatusIsFinal = $state<boolean>(false);
  editStatusSortOrder = $state<number>(0);
  editStatusTargetTab = $state<'ABIERTA' | 'EN_EJECUCION' | 'EJECUTADA' | 'ANULADA'>('ABIERTA');
  isUpdatingStatus = $state<boolean>(false);

  deletingStatus = $state<MctTrackingStatus | null>(null);
  isDeletingStatus = $state<boolean>(false);

  jantrarStatusesLoading = $state<boolean>(false);
  newJantrarStatusName = $state<string>('');
  newJantrarStatusColor = $state<string>('#3B82F6');
  newJantrarStatusTab = $state<'ABIERTA' | 'EJECUTADA' | 'ANULADA'>('ABIERTA');
  newJantrarStatusDesc = $state<string>('');
  isCreatingJantrarStatus = $state<boolean>(false);
  editingJantrarStatusId = $state<string | null>(null);
  editJantrarStatusName = $state<string>('');
  editJantrarStatusColor = $state<string>('#3B82F6');
  editJantrarStatusTab = $state<'ABIERTA' | 'EJECUTADA' | 'ANULADA'>('ABIERTA');
  isUpdatingJantrarStatus = $state<boolean>(false);

  statusMappingsLoading = $state<boolean>(false);
  statusMappingSearch = $state<string>('');
  statusMappingSystemFilter = $state<Set<string>>(new Set());
  statusMappingSystemMode = $state<'include' | 'exclude'>('include');
  statusMappingFilter = $state<Set<string>>(new Set());
  statusMappingStatusMode = $state<'include' | 'exclude'>('include');
  isPurgingStatusMappings = $state<boolean>(false);

  // === TECHNICIANS & COMPANIES UI ===
  newCompanyName = $state<string>('');
  isSavingCompany = $state<boolean>(false);
  editingCompany = $state<Company | null>(null);
  editCompanyName = $state<string>('');
  editCompanyAllowMixed = $state<boolean>(true);
  editCompanyAllowExceptions = $state<boolean>(true);
  editCompanyDefaultLimit = $state<string>('');
  editCompanyWarrantyCategories = $state<string[]>([]);
  editCompanyQuotaGroups = $state<EditableQuotaGroup[]>([]);
  editCompanyLimitsMap = $state<Record<string, string>>({});
  isSavingCompanyRules = $state<boolean>(false);

  newTechName = $state<string>('');
  newTechCode = $state<string>('');
  newTechCompanyId = $state<string>('');
  newTechBaseId = $state<string>('');
  newTechCrewRole = $state<'LIDER' | 'AUXILIAR'>('LIDER');
  newTechDefaultCategory = $state<string>('');
  isSavingTech = $state<boolean>(false);

  editingTechnician = $state<Technician | null>(null);
  editTechName = $state<string>('');
  editTechDni = $state<string>('');
  editTechCompanyId = $state<string>('');
  editTechBaseId = $state<string>('');
  editTechCrewRole = $state<'LIDER' | 'AUXILIAR'>('LIDER');
  editTechDefaultCategory = $state<string>('');
  isUpdatingTech = $state<boolean>(false);

  techCatalogSearch = $state<string>('');
  techCatalogRoleFilter = $state<'ALL' | 'LIDER' | 'AUXILIAR'>('ALL');
  techCatalogStatusFilter = $state<'ALL' | 'ACTIVE' | 'INACTIVE'>('ALL');
  techCatalogBaseFilter = $state<Set<string>>(new Set());
  techCatalogBaseMode = $state<'include' | 'exclude'>('include');
  techCatalogCompanyFilter = $state<Set<string>>(new Set());
  techCatalogCompanyMode = $state<'include' | 'exclude'>('include');
  techViewMode = $state<'list' | 'cards'>('list');
  isExportingTechExcel = $state<boolean>(false);

  statusTargetTechnician = $state<Technician | null>(null);
  statusTargetActive = $state<boolean>(false);
  statusObservation = $state<string>('');
  isUpdatingTechStatus = $state<boolean>(false);

  techDependenciesModalOpen = $state<boolean>(false);
  techDependenciesTarget = $state<Technician | null>(null);
  techDependenciesReport = $state<TechnicianDependenciesReport | null>(null);
  techDependenciesLoading = $state<boolean>(false);
  techDependenciesError = $state<string | null>(null);
  techDependenciesBlockMessage = $state<string | null>(null);
  techDependenciesTab = $state<'ordenes' | 'rutas' | 'checklists' | 'homologaciones'>('ordenes');
  unlinkingJirehMappingId = $state<string | null>(null);
  isSyncingStaleJirehLinks = $state<boolean>(false);
  govPurgeExpanded = $state<boolean>(false);
  govPurgeReason = $state<string>('');
  govPurgePassword = $state<string>('');
  isExecutingGovPurge = $state<boolean>(false);
  private techDependenciesSeq = 0;

  jirehMappingsLoading = $state<boolean>(false);
  jirehTechSearch = $state<string>('');
  selectedTechForMapping = $state<Record<string, string>>({});
  techMappingBaseFilter = $state<Set<string>>(new Set());
  techMappingBaseMode = $state<'include' | 'exclude'>('include');
  techMappingSystemFilter = $state<Set<string>>(new Set());
  techMappingSystemMode = $state<'include' | 'exclude'>('include');
  techMappingStatusFilter = $state<Set<string>>(new Set());
  techMappingStatusMode = $state<'include' | 'exclude'>('include');

  // === ORDER TYPES, SUBCATEGORIES, SLA, PRIORITIES & WARRANTY RULES ===
  updatingCategoryTypeId = $state<string | null>(null);
  updatingUnifiedTypeId = $state<string | null>(null);
  unifiedTypeDrafts = $state<Record<string, string>>({});
  orderTypeSearch = $state<string>('');
  updatingTypeId = $state<string | null>(null);
  orderTypeSystemFilter = $state<Set<string>>(new Set());
  orderTypeSystemMode = $state<'include' | 'exclude'>('include');
  orderTypeCategoryFilter = $state<Set<string>>(new Set());
  orderTypeCategoryMode = $state<'include' | 'exclude'>('include');
  orderTypeEnseFilter = $state<Set<string>>(new Set());
  orderTypeEnseMode = $state<'include' | 'exclude'>('include');
  selectedOrderTypeIds = $state<Set<string>>(new Set());
  isDeletingOrderTypes = $state<boolean>(false);

  subcategoriesLoading = $state<boolean>(false);
  isCreatingSubcat = $state<boolean>(false);
  isSubcatFormCollapsed = $state<boolean>(true);
  newSubcatCode = $state<string>('');
  newSubcatName = $state<string>('');
  newSubcatColor = $state<string>('#0080FF');
  newSubcatDescription = $state<string>('');

  editingSubcategory = $state<OperationSubcategory | null>(null);
  editSubcatCode = $state<string>('');
  editSubcatName = $state<string>('');
  editSubcatColor = $state<string>('#0080FF');
  editSubcatDescription = $state<string>('');
  isUpdatingSubcat = $state<boolean>(false);

  isSavingSlaSettings = $state<boolean>(false);
  savingPriorityLevel = $state<number | null>(null);

  warrantyRulesLoading = $state<boolean>(false);
  savingWarrantyPolicy = $state<boolean>(false);
  savingWarrantyRule = $state<boolean>(false);
  policyDefaultDays = $state<number>(30);
  policyAnchorExecution = $state<boolean>(true);
  editingWarrantyRuleId = $state<string | null>(null);
  ruleFromCategory = $state<string>('REPARACION');
  ruleToCategory = $state<string>('REPARACION');
  ruleUseGlobalDays = $state<boolean>(true);
  ruleCustomDays = $state<number>(2);
  ruleRequireExecuted = $state<boolean>(true);
  rulePriorityOrder = $state<number>(50);
  ruleIsActive = $state<boolean>(true);
  ruleNotes = $state<string>('');

  // === BRANDING GALLERY UI ===
  brandLogosGallery = $state<BrandLogosGalleryResponse | null>(null);
  brandLogosLoading = $state<boolean>(false);
  isUploadingBrandLogo = $state<boolean>(false);
  brandLogoActionId = $state<string | null>(null);
  private brandLogosLoadedGen = -1;
  private brandLogosInFlight: Promise<void> | null = null;

  // === DERIVED VIEWS & OPTIONS ===
  unlinkedJirehBasesCount = $derived(
    this.jirehBaseMappings.filter((b) => !b.base_id && (b.orders_count || 0) > 0).length
  );
  filteredBranchMappings = $derived(
    this.jirehBaseMappings.filter((b) => {
      if (this.branchMappingSearch.trim()) {
        const q = this.branchMappingSearch.trim().toLowerCase();
        const matchName = b.jireh_branch_name.toLowerCase().includes(q);
        const matchBase =
          (b.base_name || '').toLowerCase().includes(q) ||
          (b.base_code || '').toLowerCase().includes(q);
        if (!matchName && !matchBase) return false;
      }
      const sysTags = (b.source_systems || 'JIREH')
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean);
      if (!matchesSmartFilter(this.branchMappingSystemFilter, this.branchMappingSystemMode, sysTags)) {
        return false;
      }
      const linkState = b.base_id ? 'LINKED' : 'UNLINKED';
      if (!matchesSmartFilter(this.branchMappingStatusFilter, this.branchMappingStatusMode, linkState)) {
        return false;
      }
      return true;
    })
  );

  targetBaseForMapping = $derived(this.bases.find((b) => b.id === this.pendingMapBaseId));

  filteredBases = $derived(
    this.bases.filter((b) => {
      if (!this.baseSearchQuery.trim()) return true;
      const q = this.baseSearchQuery.toLowerCase();
      return b.name.toLowerCase().includes(q) || b.code.toLowerCase().includes(q);
    })
  );

  filteredSectors = $derived(
    this.sectors.filter((s) => {
      if (!matchesSmartFilter(this.sectorBaseFilter, this.sectorBaseFilterMode, s.base_id, false)) {
        return false;
      }
      if (!this.sectorSearchQuery.trim()) return true;
      const q = this.sectorSearchQuery.toLowerCase();
      return (
        s.name.toLowerCase().includes(q) ||
        Boolean(s.code && s.code.toLowerCase().includes(q)) ||
        Boolean(s.base_name && s.base_name.toLowerCase().includes(q)) ||
        Boolean(s.description && s.description.toLowerCase().includes(q))
      );
    })
  );

  unlinkedStatusMappingsCount = $derived(
    this.statusMappings.filter(
      (m) => !m.jantrar_status_id && !m.operational_category && (m.orders_count || 0) > 0
    ).length
  );
  linkedStatusMappingsCount = $derived(
    this.statusMappings.filter((m) => Boolean(m.jantrar_status_id || m.operational_category)).length
  );
  filteredStatusMappings = $derived(
    this.statusMappings.filter((m) => {
      if (this.statusMappingSearch) {
        const q = this.statusMappingSearch.toLowerCase();
        const matchName = m.external_status_name.toLowerCase().includes(q);
        const matchSys = m.source_system.toLowerCase().includes(q);
        const matchCat = (m.jantrar_status_name || m.operational_category || '').toLowerCase().includes(q);
        if (!matchName && !matchSys && !matchCat) return false;
      }
      if (!matchesSmartFilter(this.statusMappingSystemFilter, this.statusMappingSystemMode, m.source_system)) {
        return false;
      }
      const isLinked = Boolean(m.jantrar_status_id || m.operational_category);
      if (
        !matchesSmartFilter(
          this.statusMappingFilter,
          this.statusMappingStatusMode,
          isLinked ? 'LINKED' : 'UNLINKED'
        )
      ) {
        return false;
      }
      return true;
    })
  );

  unlinkedColoniasCount = $derived(this.jirehColonias.filter((c) => !c.mapping_id).length);
  linkedColoniasCount = $derived(this.jirehColonias.filter((c) => Boolean(c.mapping_id)).length);
  filteredJirehColonias = $derived(
    this.jirehColonias.filter((c) => {
      const q = this.coloniaSearchQuery.toLowerCase();
      const matchesSearch =
        !q ||
        c.colonia_name.toLowerCase().includes(q) ||
        Boolean(c.sector_name && c.sector_name.toLowerCase().includes(q)) ||
        Boolean(c.base_name && c.base_name.toLowerCase().includes(q));
      if (!matchesSearch) return false;
      if (this.coloniaFilterMode === 'unlinked' && c.mapping_id) return false;
      if (this.coloniaFilterMode === 'linked' && !c.mapping_id) return false;
      const sysTags = (c.source_systems || 'JIREH')
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean);
      if (!matchesSmartFilter(this.coloniaSystemFilter, this.coloniaSystemMode, sysTags)) return false;
      return true;
    })
  );

  mappedTargetFieldsCount = $derived(
    Object.values(this.editableMappings).filter(
      (v) => Boolean(v.source_column && v.source_column.trim().length > 0)
    ).length
  );
  totalTargetFieldsCount = $derived(this.targetFields.length);
  unmappedRequiredCount = $derived(
    this.targetFields.filter(
      (tf) =>
        tf.is_required &&
        (!this.editableMappings[tf.key]?.source_column ||
          this.editableMappings[tf.key].source_column.trim().length === 0)
    ).length
  );
  filteredTargetFields = $derived(
    this.targetFields.filter((tf) => {
      const q = this.mappingSearchQuery.toLowerCase().trim();
      const matchesSearch =
        !q ||
        tf.label.toLowerCase().includes(q) ||
        tf.key.toLowerCase().includes(q) ||
        tf.description.toLowerCase().includes(q) ||
        (this.editableMappings[tf.key]?.source_column || '').toLowerCase().includes(q);
      if (!matchesSearch) return false;
      if (this.mappingFilterCategory !== 'TODAS' && tf.category !== this.mappingFilterCategory) {
        return false;
      }
      return true;
    })
  );
  targetCategories = $derived([
    'TODAS',
    ...Array.from(new Set(this.targetFields.map((tf) => tf.category))),
  ]);

  unlinkedJirehTechCount = $derived(this.jirehMappings.filter((m) => !m.mapping_id).length);
  linkedCatalogTechIds = $derived(
    new Set(
      this.jirehMappings
        .filter((m) => m.mapping_id && m.technician_id)
        .map((m) => m.technician_id as string)
    )
  );
  availableTechniciansForMapping = $derived(
    this.technicians.filter((t) => !this.linkedCatalogTechIds.has(t.id))
  );
  filteredTechniciansForAdmin = $derived(
    this.allTechnicians.filter((t) => {
      if (this.techCatalogStatusFilter === 'ACTIVE' && !t.is_active) {
        return false;
      }
      if (this.techCatalogStatusFilter === 'INACTIVE' && t.is_active) {
        return false;
      }
      const role = t.crew_role === 'AUXILIAR' ? 'AUXILIAR' : 'LIDER';
      if (this.techCatalogRoleFilter !== 'ALL' && role !== this.techCatalogRoleFilter) {
        return false;
      }
      const q = this.techCatalogSearch.trim().toLowerCase();
      if (q) {
        const matchName = t.full_name.toLowerCase().includes(q);
        const matchCode = (t.code || '').toLowerCase().includes(q);
        const matchComp = (t.contractor_name || '').toLowerCase().includes(q);
        const matchBase = (t.base_name || 'Sin Base Asignada').toLowerCase().includes(q);
        if (!matchName && !matchCode && !matchComp && !matchBase) return false;
      }
      if (!matchesSmartFilter(this.techCatalogBaseFilter, this.techCatalogBaseMode, t.base_id || 'SIN_BASE', false)) {
        return false;
      }
      if (!matchesSmartFilter(this.techCatalogCompanyFilter, this.techCatalogCompanyMode, t.contractor_id || 'SIN_EMPRESA', false)) {
        return false;
      }
      return true;
    })
  );
  filteredJirehMappings = $derived(
    this.jirehMappings.filter((m) => {
      const q = this.jirehTechSearch.trim().toLowerCase();
      const matchesSearch =
        !q ||
        m.jireh_tech_name.toLowerCase().includes(q) ||
        Boolean(m.technician_name && m.technician_name.toLowerCase().includes(q)) ||
        Boolean(m.contractor_name && m.contractor_name.toLowerCase().includes(q)) ||
        Boolean(m.base_name && m.base_name.toLowerCase().includes(q)) ||
        Boolean(m.base_code && m.base_code.toLowerCase().includes(q)) ||
        Boolean(m.origin_base_names && m.origin_base_names.toLowerCase().includes(q));
      if (!matchesSearch) return false;
      const baseCandidates = m.technician_id
        ? [m.base_id || 'SIN_BASE']
        : (() => {
            const originIds = (m.origin_base_ids || '')
              .split(',')
              .map((s) => s.trim())
              .filter(Boolean);
            return originIds.length > 0 ? originIds : ['SIN_BASE'];
          })();
      if (!matchesSmartFilter(this.techMappingBaseFilter, this.techMappingBaseMode, baseCandidates, false)) {
        return false;
      }
      const sysTags = (m.source_systems || 'JIREH')
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean);
      if (!matchesSmartFilter(this.techMappingSystemFilter, this.techMappingSystemMode, sysTags)) {
        return false;
      }
      const linkState = m.technician_id ? 'LINKED' : 'UNLINKED';
      if (!matchesSmartFilter(this.techMappingStatusFilter, this.techMappingStatusMode, linkState)) {
        return false;
      }
      return true;
    })
  );

  availableOrderTypeSystems = $derived<string[]>(
    Array.from(
      new Set(
        this.orderTypes
          .flatMap((ot) => (ot.source_systems ? ot.source_systems.split(',') : ['JIREH']))
          .map((s) => s.trim().toUpperCase())
          .filter(Boolean)
      )
    ).sort()
  );
  unifiedTypeSuggestions = $derived<string[]>(
    Array.from(
      new Set(
        this.orderTypes
          .map((ot) => (ot.unified_type_name || '').trim())
          .filter(Boolean)
      )
    ).sort((a, b) => a.localeCompare(b, 'es', { sensitivity: 'base' }))
  );
  filteredOrderTypesForAdmin = $derived(
    this.orderTypes.filter((ot) => {
      if (this.orderTypeSearch.trim()) {
        const q = this.orderTypeSearch.toLowerCase();
        const matchName = ot.name.toLowerCase().includes(q);
        const matchCat = (ot.operation_category || '').toLowerCase().includes(q);
        const matchUnified = (ot.unified_type_name || '').toLowerCase().includes(q);
        const matchSys = (ot.source_systems || '').toLowerCase().includes(q);
        if (!matchName && !matchCat && !matchUnified && !matchSys) return false;
      }
      const sysTags = (ot.source_systems || 'JIREH')
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean);
      if (!matchesSmartFilter(this.orderTypeSystemFilter, this.orderTypeSystemMode, sysTags)) {
        return false;
      }
      const catTag = ot.operation_category ? ot.operation_category : 'SIN_CATEGORIA';
      if (!matchesSmartFilter(this.orderTypeCategoryFilter, this.orderTypeCategoryMode, catTag)) {
        return false;
      }
      const enseTag = ot.is_ense_applicable ? 'SOLO_ENSE' : 'FUERA_ENSE';
      if (!matchesSmartFilter(this.orderTypeEnseFilter, this.orderTypeEnseMode, enseTag)) {
        return false;
      }
      return true;
    })
  );
  unusedOrderTypes = $derived(this.orderTypes.filter((ot) => (ot.orders_count || 0) === 0));
  unusedOrderTypesCount = $derived(this.unusedOrderTypes.length);
  eligibleOrderTypesInFilter = $derived(
    this.filteredOrderTypesForAdmin.filter((ot) => (ot.orders_count || 0) === 0)
  );
  isAllEligibleOrderTypesSelected = $derived(
    this.eligibleOrderTypesInFilter.length > 0 &&
      this.eligibleOrderTypesInFilter.every((ot) => this.selectedOrderTypeIds.has(ot.id))
  );

  // === COMMON FILTER OPTIONS ===
  baseOptions = $derived<FilterOption[]>(
    this.bases.map((b) => ({
      id: b.code,
      label: b.name,
      sublabel: b.code,
    }))
  );
  isBaseFilterPartial = $derived(
    this.bases.length > 0 &&
      appSession.selectedBases.size > 0 &&
      !(appSession.selectedBases.size === this.bases.length && appSession.baseFilterMode === 'include')
  );
  unselectedBasesCount = $derived(
    appSession.baseFilterMode === 'include'
      ? Math.max(0, this.bases.length - appSession.selectedBases.size)
      : appSession.selectedBases.size
  );

  orderTypeOptions = $derived<FilterOption[]>(
    this.orderTypes
      .filter((ot) => ot.is_ense_applicable)
      .map((ot) => ({ id: ot.name, label: ot.name }))
  );
  technicianOptions = $derived<FilterOption[]>(
    buildTechnicianFilterOptions(this.technicians, 'systems')
  );

  scheduledTechnicianOptions = $derived<FilterOption[]>(
    buildTechnicianFilterOptions(this.technicians, 'ordexa')
  );
  companyOptions = $derived<FilterOption[]>(
    this.companies.map((c) => ({ id: c.id, label: c.name }))
  );
  sectorOptions = $derived<FilterOption[]>([
    { id: 'UNLINKED', label: 'Sin Sectorizar', sublabel: 'Pendiente' },
    ...this.sectors.map((s) => ({
      id: s.name,
      label: s.name,
      sublabel: s.code || undefined,
    })),
  ]);
  mctStatusOptions = $derived<FilterOption[]>(
    this.statuses.map((s) => ({ id: s.code, label: s.name, color: s.color_hex }))
  );
  systemFilterOptions = $derived<FilterOption[]>(
    this.systems.map((sys) => ({
      id: sys.code,
      label: sys.name,
      sublabel: sys.code !== sys.name ? sys.code : undefined,
    }))
  );
  orderTypeSystemOptions = $derived<FilterOption[]>(
    this.availableOrderTypeSystems.map((sys) => ({ id: sys, label: sys }))
  );
  baseIdFilterOptions = $derived<FilterOption[]>(
    this.bases.map((b) => ({ id: b.id, label: b.name, sublabel: b.code }))
  );
  techBaseFilterOptions = $derived<FilterOption[]>([
    { id: 'SIN_BASE', label: 'Sin Base Asignada', sublabel: 'Desvinculado', color: '#F59E0B' },
    ...this.bases.map((b) => ({ id: b.id, label: b.name, sublabel: b.code })),
  ]);
  subcategoryFilterOptions = $derived<FilterOption[]>(
    this.subcategories.map((sub) => ({ id: sub.code, label: sub.name, color: sub.color }))
  );
  orderTypeCategoryOptions = $derived<FilterOption[]>([
    { id: 'SIN_CATEGORIA', label: 'Sin Subclasificar', sublabel: 'Pendiente' },
    ...this.subcategories.map((sub) => ({ id: sub.code, label: sub.name, color: sub.color })),
  ]);
  antiquityOptions = $derived<FilterOption[]>([
    { id: 'criticas', label: `Críticas (≥ ${this.slaSettings.red_min_days}d)`, color: '#ef4444' },
    {
      id: 'atencion',
      label: `Atención (${this.slaSettings.green_max_days + 1} a ${this.slaSettings.yellow_max_days}d)`,
      color: '#f59e0b',
    },
    { id: 'al_dia', label: `Al día (0 a ${this.slaSettings.green_max_days}d)`, color: '#10b981' },
    { id: 'reprogramadas', label: 'OT Reprogramada', color: '#a855f7' },
  ]);
  priorityOptions = $derived<FilterOption[]>(
    this.priorityConfigs.map((p) => ({
      id: String(p.level),
      label: `${p.level}. ${p.name}`,
      color: p.color_hex,
    }))
  );

  private governanceLoadedGen = -1;
  private governanceInFlight: Promise<void> | null = null;
  private dashboardSettingsLoadedGen = -1;
  private dashboardSettingsInFlight: Promise<void> | null = null;
  private warrantyRulesLoadedGen = -1;
  private warrantyRulesInFlight: Promise<void> | null = null;

  constructor() {
    appSession.registerSessionResetHook(() => this.reset());
    onDomainEvent('nav:goToBranchMappings', () => {
      void this.loadBases();
      void this.loadJirehBaseMappings();
    });
    onDomainEvent('nav:goToStatusMappings', () => {
      void this.loadStatusMappings();
    });
    onDomainEvent('catalogs:techniciansReload', () => void this.loadTechnicians());
    onDomainEvent('catalogs:statusesReload', () => void this.loadStatuses());
    onDomainEvent('catalogs:sectorsReload', () => void this.loadSectors());
    onDomainEvent('catalogs:coloniasReload', () => void this.loadJirehColonias());
    onDomainEvent('catalogs:warrantyRulesReload', () => void this.loadWarrantyRulesConfig());
  }

  reset(): void {
    this.governanceLoadedGen = -1;
    this.governanceInFlight = null;
    this.dashboardSettingsLoadedGen = -1;
    this.dashboardSettingsInFlight = null;
    this.warrantyRulesLoadedGen = -1;
    this.warrantyRulesInFlight = null;
    this.brandLogosLoadedGen = -1;
    this.brandLogosInFlight = null;
    this.brandLogosGallery = null;
    this.brandLogosLoading = false;
    this.isUploadingBrandLogo = false;
    this.brandLogoActionId = null;
    this.bases = [];
    this.jirehBaseMappings = [];
    this.jirehMappings = [];
    this.jirehColonias = [];
    this.statuses = [];
    this.jantrarStatuses = [];
    this.statusMappings = [];
    this.orderTypes = [];
    this.categoriesSummary = [];
    this.companies = [];
    this.sectors = [];
    this.allTechnicians = [];
    this.systems = [];
    this.targetFields = [];
    this.selectedSystemForMapping = null;
    this.activeSystemMappings = [];
    this.mctDailyAvailability = [];
    this.assignModalAvailability = [];
    this.batchModalAvailability = [];
    this.drawerModalAvailability = [];
    this.warrantyRulesConfig = null;
    this.editingCompany = null;
    this.editingTechnician = null;
    this.editingSector = null;
    this.editingBase = null;
    this.isEditingBaseModalOpen = false;
    this.isEditingSectorModalOpen = false;
    this.editingStatus = null;
    this.deletingStatus = null;
    this.editingSubcategory = null;
    this.isSystemModalOpen = false;
    this.isMapBaseModalOpen = false;
    this.techViewMode = 'list';
    this.statusTargetTechnician = null;
    this.statusObservation = '';
    this.isUpdatingTechStatus = false;
    this.isExportingTechExcel = false;
    this.techDependenciesSeq += 1;
    this.techDependenciesModalOpen = false;
    this.techDependenciesTarget = null;
    this.techDependenciesReport = null;
    this.techDependenciesLoading = false;
    this.techDependenciesError = null;
    this.techDependenciesBlockMessage = null;
    this.techDependenciesTab = 'ordenes';
    this.unlinkingJirehMappingId = null;
    this.isSyncingStaleJirehLinks = false;
    this.govPurgeExpanded = false;
    this.govPurgeReason = '';
    this.govPurgePassword = '';
    this.isExecutingGovPurge = false;
    this.resetTechCatalogFilters();
    this.resetTechMappingFilters();
  }

  resetTechCatalogFilters = (): void => {
    this.techCatalogSearch = '';
    this.techCatalogRoleFilter = 'ALL';
    this.techCatalogStatusFilter = 'ALL';
    this.techCatalogBaseFilter = new Set();
    this.techCatalogBaseMode = 'include';
    this.techCatalogCompanyFilter = new Set();
    this.techCatalogCompanyMode = 'include';
  };

  resetTechMappingFilters = (): void => {
    this.jirehTechSearch = '';
    this.techMappingBaseFilter = new Set();
    this.techMappingBaseMode = 'include';
    this.techMappingSystemFilter = new Set();
    this.techMappingSystemMode = 'include';
    this.techMappingStatusFilter = new Set();
    this.techMappingStatusMode = 'include';
  };

  goToTechniciansForBase = (baseId: string): void => {
    if (!appSession.canViewCatTechs) return;
    appSession.activeView = 'catalogs';
    appSession.adminScope = 'masters';
    appSession.adminMasterSubtab = 'technicians';
    appSession.adminCatalogSubtab = 'technicians';
    this.resetTechCatalogFilters();
    this.techCatalogBaseFilter = new Set([baseId]);
    this.techCatalogBaseMode = 'include';
  };

  getCategoryLabel(cat?: string | null): string {
    return getCategoryLabelBySubcategories(cat, this.subcategories);
  }

  getCategoryColor(cat?: string | null): string {
    return getCategoryColorBySubcategories(cat, this.subcategories);
  }

  getPriorityMeta(level: number | undefined | null): PriorityConfig {
    return resolvePriorityMeta(level, this.priorityConfigs);
  }

  getOrderOperationCategoryCode(order: WorkOrder): string {
    const ot = this.orderTypes.find(
      (t) => t.name.trim().toUpperCase() === order.order_type.trim().toUpperCase()
    );
    const cat = ot?.operation_category?.trim().toUpperCase();
    return cat || 'SIN_CATEGORIA';
  }

  getSubcategoryDisplayName(code: string | null | undefined): string {
    if (!code || code === 'SIN_CATEGORIA') return 'Sin Clasificar';
    const sub = this.subcategories.find(
      (s) => s.code.trim().toUpperCase() === code.trim().toUpperCase()
    );
    return sub ? sub.name : code;
  }

  resolveQuotaGroupForCat(
    catCode: string,
    groups: ContractorQuotaGroup[]
  ): ContractorQuotaGroup | null {
    if (!groups || groups.length === 0) return null;
    const norm = catCode.trim().toUpperCase();
    if (!norm || norm === 'SIN_CATEGORIA') return null;
    const exact = groups.find((g) =>
      g.category_codes.some((c) => c.trim().toUpperCase() === norm)
    );
    if (exact) return exact;
    const catchAll = groups.find((g) => g.is_catch_all);
    return catchAll || null;
  }

  // === LOADERS & ACTIONS ===
  loadSystems = async (): Promise<void> => {
    if (this.systems.length === 0) this.systemsLoading = true;
    try {
      this.systems = await fetchSystems();
    } catch (e: any) {
      logStoreLoadError('Error al cargar sistemas externos:', e);
    } finally {
      this.systemsLoading = false;
    }
  };

  loadTargetFields = async (): Promise<void> => {
    this.targetFieldsLoading = true;
    try {
      this.targetFields = await fetchTargetFields();
    } catch (e: any) {
      logStoreLoadError('Error al cargar campos canónicos destino:', e);
    } finally {
      this.targetFieldsLoading = false;
    }
  };

  openCreateSystemModal = (): void => {
    if (!appSession.ensureCanManageGovernance('registrar sistemas externos')) return;
    this.systemModalMode = 'create';
    this.editingSystemId = '';
    this.systemFormCode = '';
    this.systemFormName = '';
    this.systemFormDescription = '';
    this.systemModalError = null;
    this.isSystemModalOpen = true;
  };

  openEditSystemModal = (sys: ExternalSystem): void => {
    if (!appSession.ensureCanManageGovernance('editar sistemas externos')) return;
    this.systemModalMode = 'edit';
    this.editingSystemId = sys.id;
    this.systemFormCode = sys.code;
    this.systemFormName = sys.name;
    this.systemFormDescription = sys.description || '';
    this.systemModalError = null;
    this.isSystemModalOpen = true;
  };

  handleSaveSystem = async (): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('guardar sistemas externos')) return;
    if (!this.systemFormCode.trim() || !this.systemFormName.trim()) {
      this.systemModalError = 'El Código y el Nombre de la Gestión / Sistema son OBLIGATORIOS.';
      return;
    }
    this.isSavingSystem = true;
    this.systemModalError = null;
    try {
      if (this.systemModalMode === 'create') {
        await createSystem({
          code: this.systemFormCode.trim().toUpperCase(),
          name: this.systemFormName.trim(),
          description: this.systemFormDescription.trim() || undefined,
        });
        appSession.showNotification(
          `Sistema "${this.systemFormName.trim()}" registrado correctamente.`,
          'success',
          'Sistema Creado'
        );
      } else {
        await updateSystem(this.editingSystemId, {
          name: this.systemFormName.trim(),
          description: this.systemFormDescription.trim() || undefined,
        });
        appSession.showNotification(
          `Sistema "${this.systemFormName.trim()}" actualizado correctamente.`,
          'success',
          'Sistema Actualizado'
        );
      }
      this.isSystemModalOpen = false;
      await this.loadSystems();
    } catch (e: any) {
      this.systemModalError = e.message || 'Error guardando sistema';
    } finally {
      this.isSavingSystem = false;
    }
  };

  handleDeleteSystem = (sys: ExternalSystem): void => {
    if (!appSession.ensureCanManageGovernance('eliminar sistemas externos')) return;
    appSession.requestDeleteConfirmation(
      '¿Eliminar Sistema de Origen?',
      `¿Deseas eliminar el sistema "${sys.name}" (${sys.code}) y todas sus reglas de mapeo de columnas? Si tiene órdenes asociadas en la base de datos, la eliminación será rechazada.`,
      async () => {
        try {
          await deleteSystem(sys.id);
          if (this.selectedSystemForMapping?.id === sys.id) {
            this.selectedSystemForMapping = null;
          }
          await this.loadSystems();
          appSession.showNotification(
            `Sistema "${sys.name}" eliminado correctamente.`,
            'success',
            'Sistema Eliminado'
          );
        } catch (e: any) {
          appSession.showNotification(e.message || 'Error al eliminar sistema', 'error', 'Error');
        }
      }
    );
  };

  openSystemMapping = async (sys: ExternalSystem): Promise<void> => {
    this.mappingsLoading = true;
    this.sampleDataRows = [];
    this.detectedFileName = '';
    this.detectHeadersError = null;
    this.mappingSearchQuery = '';
    this.mappingFilterCategory = 'TODAS';

    const initialHeaders: string[] = [];
    if (sys.detected_headers && Array.isArray(sys.detected_headers)) {
      for (const h of sys.detected_headers) {
        if (h && typeof h === 'string' && !initialHeaders.includes(h)) {
          initialHeaders.push(h);
        }
      }
    }

    try {
      if (this.targetFields.length === 0) {
        await this.loadTargetFields();
      }
      const map: Record<
        string,
        { source_column: string; is_required: boolean; default_value: string; transformation_rule: string }
      > = {};
      for (const tf of this.targetFields) {
        map[tf.key] = {
          source_column: '',
          is_required: tf.is_required,
          default_value: '',
          transformation_rule: '',
        };
      }

      const mappings = await fetchSystemMappings(sys.id);
      this.activeSystemMappings = mappings;
      for (const m of mappings) {
        if (m.source_column_name && !initialHeaders.includes(m.source_column_name)) {
          initialHeaders.push(m.source_column_name);
        }
        if (!map[m.target_field_key]) {
          map[m.target_field_key] = {
            source_column: m.source_column_name,
            is_required: m.is_required,
            default_value: '',
            transformation_rule: '',
          };
        } else {
          map[m.target_field_key].source_column = m.source_column_name;
          map[m.target_field_key].is_required = m.is_required;
        }
      }

      this.detectedHeadersForSystem = initialHeaders;
      this.editableMappings = { ...map };
      this.selectedSystemForMapping = sys;
    } catch (e: any) {
      console.error('Error al abrir mapeo de sistema:', e);
      appSession.showNotification(e.message || 'Error al cargar mapeos', 'error', 'Error');
    } finally {
      this.mappingsLoading = false;
    }
  };

  handleDetectHeadersFile = async (e: Event): Promise<void> => {
    const target = e.target as HTMLInputElement;
    if (!appSession.ensureCanManageGovernance('detectar encabezados de sistemas externos')) {
      target.value = '';
      return;
    }
    if (!target.files || target.files.length === 0) return;
    const file = target.files[0];
    this.detectedFileName = file.name;
    this.isDetectingHeaders = true;
    this.detectHeadersError = null;
    try {
      const res = await detectExcelHeaders(file);
      this.detectedHeadersForSystem = res.headers;
      if (res.suggested_mappings && res.suggested_mappings.length > 0) {
        const nextMap = { ...this.editableMappings };
        let autoMappedCount = 0;
        for (const sug of res.suggested_mappings) {
          if (!nextMap[sug.target_field_key]?.source_column) {
            if (!nextMap[sug.target_field_key]) {
              nextMap[sug.target_field_key] = {
                source_column: sug.matched_source_column,
                is_required: false,
                default_value: '',
                transformation_rule: '',
              };
            } else {
              nextMap[sug.target_field_key].source_column = sug.matched_source_column;
            }
            autoMappedCount++;
          }
        }
        this.editableMappings = nextMap;
        appSession.showNotification(
          `Se detectaron ${res.headers.length} columnas en el Excel. Se vincularon automáticamente ${autoMappedCount} campos coincidentes.`,
          'success',
          'Detección Exitosa'
        );
      } else {
        appSession.showNotification(
          `Se detectaron ${res.headers.length} columnas en el archivo.`,
          'info',
          'Columnas Detectadas'
        );
      }
    } catch (err: any) {
      const msg = err.message || 'Error al analizar el archivo Excel/CSV';
      this.detectHeadersError = msg;
      appSession.showNotification(msg, 'error', 'Error de Archivo');
    } finally {
      this.isDetectingHeaders = false;
      target.value = '';
    }
  };

  handleSaveSystemMappings = async (): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('guardar mapeos de columnas')) return;
    if (!this.selectedSystemForMapping) return;
    this.isSavingMappings = true;
    try {
      const items: SaveColumnMappingItem[] = [];
      for (const [target_field_key, val] of Object.entries(this.editableMappings)) {
        if (val.source_column && val.source_column.trim()) {
          items.push({
            target_field_key,
            source_column_name: val.source_column.trim(),
            is_required: val.is_required,
          });
        }
      }
      await saveSystemMappings(this.selectedSystemForMapping.id, {
        mappings: items,
        detected_headers: this.detectedHeadersForSystem,
      });
      await this.loadSystems();
      this.activeSystemMappings = await fetchSystemMappings(this.selectedSystemForMapping.id);
      const updatedSys = this.systems.find((s) => s.id === this.selectedSystemForMapping?.id);
      if (updatedSys) {
        this.selectedSystemForMapping = updatedSys;
      }
      appSession.showNotification(
        `Mapeo de ${items.length} columnas guardado exitosamente para "${this.selectedSystemForMapping.name}".`,
        'success',
        'Mapeo Guardado'
      );
    } catch (e: any) {
      appSession.showNotification(e.message || 'Error al guardar el mapeo de columnas', 'error', 'Error');
    } finally {
      this.isSavingMappings = false;
    }
  };

  loadBases = async (): Promise<void> => {
    try {
      this.bases = await fetchBases();
      if (this.bases.length > 0 && !this.newSectorBaseId) {
        this.newSectorBaseId = this.bases[0].id;
      }
    } catch (e: any) {
      logStoreLoadError('Error al cargar bases:', e);
    }
  };

  loadJirehBaseMappings = async (): Promise<void> => {
    this.jirehBaseMappingsLoading = true;
    try {
      this.jirehBaseMappings = await fetchJirehBaseMappings();
    } catch (e: any) {
      logStoreLoadError('Error al cargar vinculaciones de bases JIREH:', e);
    } finally {
      this.jirehBaseMappingsLoading = false;
    }
  };

  handleCreateBase = async (): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('crear bases operativas')) return;
    if (!this.newBaseCode.trim() || !this.newBaseName.trim()) {
      appSession.showNotification(
        'El Código (ej. SPS) y el Nombre de la Base son OBLIGATORIOS.',
        'warning',
        'Validación'
      );
      return;
    }
    this.isCreatingBase = true;
    try {
      const created = await createBase({
        code: this.newBaseCode.trim().toUpperCase(),
        name: this.newBaseName.trim().toUpperCase(),
      });
      appSession.showNotification(
        `Base "${created.name}" creada exitosamente.`,
        'success',
        'Base Registrada'
      );
      this.newBaseCode = '';
      this.newBaseName = '';
      await this.loadBases();
      await this.loadJirehBaseMappings();
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al crear Base');
    } finally {
      this.isCreatingBase = false;
    }
  };

  openEditBase = (base: Base): void => {
    if (!appSession.ensureCanManageGovernance('editar bases operativas')) return;
    this.editingBase = base;
    this.editBaseCode = base.code;
    this.editBaseName = base.name;
    this.isEditingBaseModalOpen = true;
  };

  handleUpdateBase = async (): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('editar bases operativas')) return;
    if (!this.editingBase) return;
    if (!this.editBaseCode.trim() || !this.editBaseName.trim()) {
      appSession.showNotification('Código y Nombre de la Base son obligatorios.', 'warning', 'Validación');
      return;
    }
    this.isUpdatingBase = true;
    try {
      await updateBase(this.editingBase.id, {
        code: this.editBaseCode.trim().toUpperCase(),
        name: this.editBaseName.trim().toUpperCase(),
      });
      appSession.showNotification('Base operativa actualizada correctamente.', 'success', 'Base Actualizada');
      this.isEditingBaseModalOpen = false;
      this.editingBase = null;
      await this.loadBases();
      await this.loadJirehBaseMappings();
      await this.loadSectors();
      emitDomainEvent('orders:reload');
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al actualizar Base');
    } finally {
      this.isUpdatingBase = false;
    }
  };

  handleDeleteBase = (b: Base): void => {
    if (!appSession.ensureCanManageGovernance('eliminar bases operativas')) return;
    const activeDeps: string[] = [];
    if ((b.technicians_count || 0) > 0) activeDeps.push(`${b.technicians_count} técnico(s) de campo asignado(s)`);
    if ((b.orders_count || 0) > 0) activeDeps.push(`${b.orders_count} orden(es) de trabajo`);
    if ((b.sectors_count || 0) > 0) activeDeps.push(`${b.sectors_count} sector(es) territorial(es)`);
    if ((b.mappings_count || 0) > 0) activeDeps.push(`${b.mappings_count} sucursal(es) externa(s) homologada(s)`);

    if (activeDeps.length > 0) {
      appSession.showNotification(
        `No se puede eliminar la Base "${b.name}" (${b.code}) porque tiene dependencias activas: ${activeDeps.join(', ')}. Debes desvincularlas o reasignarlas en sus respectivos catálogos antes de eliminarla.`,
        'warning',
        'Base con Vinculaciones Activas'
      );
      return;
    }

    appSession.requestDeleteConfirmation(
      '¿Eliminar Base Operativa?',
      `¿Confirmas la eliminación definitiva de la Base "${b.name}" (${b.code})? Esta base no cuenta con técnicos, sectores, órdenes ni sucursales vinculadas.`,
      async () => {
        await deleteBase(b.id);
        appSession.showNotification(`Base "${b.name}" eliminada correctamente.`, 'info', 'Base Eliminada');
        await this.loadBases();
        await this.loadJirehBaseMappings();
        await this.loadSectors();
        emitDomainEvent('orders:reload');
      }
    );
  };

  requestMapBaseConfirmation = (
    jirehBranchName: string,
    baseId: string,
    ordersCount: number,
    sourceSystem: string = 'JIREH'
  ): void => {
    if (!appSession.ensureCanManageGovernance('homologar sucursales externas')) return;
    if (!baseId) return;
    this.pendingMapJirehBranch = jirehBranchName;
    this.pendingMapBaseId = baseId;
    this.pendingMapOrdersCount = ordersCount;
    this.pendingMapSourceSystem = sourceSystem;
    this.isMapBaseModalOpen = true;
  };

  closeMapBaseModal = (): void => {
    this.isMapBaseModalOpen = false;
    this.pendingMapJirehBranch = '';
    this.pendingMapBaseId = '';
    this.pendingMapOrdersCount = 0;
    this.pendingMapSourceSystem = 'JIREH';
    this.isMappingBaseExecuting = false;
  };

  handleMapJirehBase = async (
    jirehBranchName: string,
    baseId: string,
    sourceSystem: string = 'JIREH'
  ): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('vincular sucursales externas')) return;
    if (!baseId) return;
    try {
      const res = await saveJirehBaseMapping({
        source_system: sourceSystem,
        jireh_branch_name: jirehBranchName,
        base_id: baseId,
      });
      appSession.showNotification(
        `Sucursal "${jirehBranchName}" (${sourceSystem}) vinculada a Base "${res.base_name}". Se actualizaron ${res.orders_count ?? this.pendingMapOrdersCount} órdenes históricas.`,
        'success',
        'Base Vinculada'
      );
      await this.loadJirehBaseMappings();
      await this.loadBases();
      emitDomainEvent('orders:reload');
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al vincular Base');
      throw e;
    }
  };

  executeMapBaseAction = async (): Promise<void> => {
    if (!this.pendingMapBaseId || !this.pendingMapJirehBranch || this.isMappingBaseExecuting) return;
    this.isMappingBaseExecuting = true;
    try {
      await this.handleMapJirehBase(
        this.pendingMapJirehBranch,
        this.pendingMapBaseId,
        this.pendingMapSourceSystem
      );
      this.closeMapBaseModal();
    } catch {
      this.isMappingBaseExecuting = false;
    }
  };

  handleUnmapJirehBase = async (mappingId: string, jirehBranchName: string): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('desvincular sucursales externas')) return;
    appSession.requestDeleteConfirmation(
      '¿Desvincular Sucursal de Origen?',
      `¿Deseas retirar la vinculación de la sucursal "${jirehBranchName}"? Las órdenes quedarán sin base asignada y se bloquearán en Mesa de Control hasta que sea homologada nuevamente.`,
      async () => {
        try {
          await unlinkJirehBaseMapping(mappingId);
          appSession.showNotification(
            `Vinculación de sucursal "${jirehBranchName}" retirada.`,
            'info',
            'Desvinculado'
          );
          await this.loadJirehBaseMappings();
          await this.loadBases();
          emitDomainEvent('orders:reload');
        } catch (e: any) {
          appSession.showNotification(e.message, 'error', 'Error al Desvincular');
        }
      }
    );
  };

  handleDeleteDetectedBranch = async (
    mappingId: string,
    branchName: string,
    sourceSystem: string
  ): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('eliminar sucursales detectadas')) return;
    appSession.requestDeleteConfirmation(
      '¿Eliminar Sucursal Detectada?',
      `¿Confirmas la eliminación permanente de la sucursal detectada "${branchName}" (${sourceSystem})? Desaparecerá del catálogo de homologación. Si en el futuro subes un archivo con esta sucursal, el sistema la detectará nuevamente y exigirá su vinculación.`,
      async () => {
        try {
          await deleteJirehBaseMapping(mappingId);
          appSession.showNotification(
            `Sucursal detectada "${branchName}" eliminada correctamente.`,
            'success',
            'Eliminación Exitosa'
          );
          await this.loadJirehBaseMappings();
          await this.loadBases();
          emitDomainEvent('orders:reload');
        } catch (e: any) {
          appSession.showNotification(e.message, 'error', 'Error al Eliminar Sucursal');
        }
      }
    );
  };

  loadSectors = async (): Promise<void> => {
    this.sectorsLoading = true;
    try {
      this.sectors = await fetchSectors();
    } catch (e: any) {
      logStoreLoadError('Error al cargar sectores:', e);
    } finally {
      this.sectorsLoading = false;
    }
  };

  handleCreateSector = async (): Promise<void> => {
    if (!this.newSectorName.trim()) {
      appSession.showNotification('El nombre de la sectorización es OBLIGATORIO.', 'warning', 'Validación');
      return;
    }
    if (!this.newSectorBaseId) {
      appSession.showNotification(
        'Debes seleccionar la Base obligatoria a la que pertenece este sector.',
        'warning',
        'Base Requerida'
      );
      return;
    }
    this.isSavingSector = true;
    try {
      const created = await createSector({
        name: this.newSectorName.trim().toUpperCase(),
        base_id: this.newSectorBaseId,
        code: this.newSectorCode.trim().toUpperCase() || undefined,
        description: this.newSectorDescription.trim() || undefined,
      });
      appSession.showNotification(
        `Sectorización "${created.name}" creada exitosamente bajo la base seleccionada.`,
        'success',
        'Sector Creado'
      );
      this.newSectorName = '';
      this.newSectorCode = '';
      this.newSectorDescription = '';
      await this.loadSectors();
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al crear sector');
    } finally {
      this.isSavingSector = false;
    }
  };

  openEditSector = (sec: Sector): void => {
    this.editingSector = sec;
    this.editSectorName = sec.name;
    this.editSectorBaseId = sec.base_id;
    this.editSectorCode = sec.code || '';
    this.editSectorDescription = sec.description || '';
    this.isEditingSectorModalOpen = true;
  };

  handleUpdateSector = async (): Promise<void> => {
    if (!this.editingSector) return;
    if (!this.editSectorName.trim()) {
      appSession.showNotification('El nombre del sector no puede estar vacío.', 'warning', 'Validación');
      return;
    }
    if (!this.editSectorBaseId) {
      appSession.showNotification('La Base del sector es obligatoria.', 'warning', 'Base Requerida');
      return;
    }
    this.isUpdatingSector = true;
    try {
      await updateSector(this.editingSector.id, {
        name: this.editSectorName.trim().toUpperCase(),
        base_id: this.editSectorBaseId,
        code: this.editSectorCode.trim().toUpperCase() || undefined,
        description: this.editSectorDescription.trim() || undefined,
      });
      appSession.showNotification('Sector actualizado exitosamente.', 'success', 'Sector Actualizado');
      this.isEditingSectorModalOpen = false;
      this.editingSector = null;
      await this.loadSectors();
      await this.loadJirehColonias();
      emitDomainEvent('orders:reload');
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al actualizar sector');
    } finally {
      this.isUpdatingSector = false;
    }
  };

  handleDeleteSector = (sec: Sector): void => {
    appSession.requestDeleteConfirmation(
      '¿Eliminar Sectorización?',
      `¿Confirmas la eliminación del sector "${sec.name}"? Las colonias y órdenes vinculadas perderán este sector y volverán a estar sin sectorizar.`,
      async () => {
        await deleteSector(sec.id);
        appSession.showNotification(`Sector "${sec.name}" eliminado correctamente.`, 'info', 'Sector Eliminado');
        await this.loadSectors();
        await this.loadJirehColonias();
        emitDomainEvent('orders:reload');
      }
    );
  };

  loadJirehColonias = async (): Promise<void> => {
    this.jirehColoniasLoading = true;
    try {
      this.jirehColonias = await fetchJirehColoniaMappings();
    } catch (e: any) {
      logStoreLoadError('Error al cargar colonias de JIREH:', e);
    } finally {
      this.jirehColoniasLoading = false;
    }
  };

  handleMapColonia = async (coloniaName: string, sectorId: string): Promise<void> => {
    if (!appSession.canEditGovernanceColonias) {
      appSession.ensureCanManageGovernance('modificar homologaciones de colonias');
      return;
    }
    if (!sectorId) return;
    try {
      const res = await saveJirehColoniaMapping({ colonia_name: coloniaName, sector_id: sectorId });
      appSession.showNotification(
        `Colonia "${coloniaName}" vinculada a "${res.sector_name}". Todas las órdenes asociadas fueron actualizadas.`,
        'success',
        'Vinculación Exitosa'
      );
      await this.loadJirehColonias();
      await this.loadSectors();
      emitDomainEvent('orders:reload');
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al vincular colonia');
    }
  };

  handleUnmapColonia = (mappingId: string, coloniaName: string): void => {
    if (!appSession.canEditGovernanceColonias) {
      appSession.ensureCanManageGovernance('desvincular colonias');
      return;
    }
    appSession.requestDeleteConfirmation(
      '¿Desvincular Colonia?',
      `¿Deseas desvincular la colonia "${coloniaName}" de su sector actual? Sus órdenes quedarán sin sectorizar.`,
      async () => {
        await deleteJirehColoniaMapping(mappingId);
        appSession.showNotification(
          `Colonia "${coloniaName}" desvinculada del sector.`,
          'info',
          'Desvinculación Exitosa'
        );
        await this.loadJirehColonias();
        await this.loadSectors();
        emitDomainEvent('orders:reload');
      }
    );
  };

  toggleSelectColonia = (colName: string): void => {
    const next = new Set(this.selectedColoniaNames);
    if (next.has(colName)) next.delete(colName);
    else next.add(colName);
    this.selectedColoniaNames = next;
  };

  toggleSelectAllColonias = (): void => {
    if (
      this.selectedColoniaNames.size === this.filteredJirehColonias.length &&
      this.filteredJirehColonias.length > 0
    ) {
      this.selectedColoniaNames = new Set();
    } else {
      this.selectedColoniaNames = new Set(this.filteredJirehColonias.map((c) => c.colonia_name));
    }
  };

  handleBatchLinkColonias = async (): Promise<void> => {
    if (!appSession.canEditGovernanceColonias) {
      appSession.ensureCanManageGovernance('vincular colonias en lote');
      return;
    }
    if (this.selectedColoniaNames.size === 0 || !this.batchColoniaSectorId) {
      appSession.showNotification('Selecciona al menos una colonia y un sector destino.', 'warning', 'Validación');
      return;
    }
    this.isBatchLinkingColonias = true;
    try {
      const updated = await batchSaveJirehColoniaMappings({
        colonia_names: Array.from(this.selectedColoniaNames),
        sector_id: this.batchColoniaSectorId,
      });
      const sec = this.sectors.find((s) => s.id === this.batchColoniaSectorId);
      appSession.showNotification(
        `Se vincularon ${updated} colonias exitosamente al sector "${sec?.name || 'Sector'}".`,
        'success',
        'Vinculación en Lote'
      );
      this.selectedColoniaNames = new Set();
      this.batchColoniaSectorId = '';
      await this.loadJirehColonias();
      await this.loadSectors();
      emitDomainEvent('orders:reload');
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error en vinculación masiva');
    } finally {
      this.isBatchLinkingColonias = false;
    }
  };

  loadJirehMappings = async (): Promise<void> => {
    this.jirehMappingsLoading = true;
    try {
      this.jirehMappings = await fetchJirehTechnicianMappings();
    } catch (e) {
      logStoreLoadError('Error al cargar vinculaciones JIREH:', e);
    } finally {
      this.jirehMappingsLoading = false;
    }
  };

  handleMapJirehTechnician = async (jirehTechName: string, technicianId: string): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('homologar técnicos externos')) return;
    if (!technicianId) return;
    try {
      await saveJirehTechnicianMapping({ jireh_tech_name: jirehTechName, technician_id: technicianId });
      for (const [k, v] of Object.entries(this.selectedTechForMapping)) {
        if (k === jirehTechName || v === technicianId) {
          delete this.selectedTechForMapping[k];
        }
      }
      const tech = this.technicians.find((t) => t.id === technicianId);
      appSession.showNotification(
        `Técnico de origen "${jirehTechName}" vinculado a "${tech?.full_name || 'técnico'}"`,
        'success',
        'Vinculación Exitosa'
      );
      await this.loadJirehMappings();
      await this.loadTechnicians();
      emitDomainEvent('orders:reload');
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al vincular técnico de origen');
    }
  };

  handleUnmapJirehTechnician = async (mappingId: string, jirehTechName: string): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('desvincular técnicos externos')) return;
    appSession.requestDeleteConfirmation(
      '¿Desvincular Técnico de Origen?',
      `¿Estás seguro de desvincular a "${jirehTechName}" del catálogo interno?`,
      async () => {
        await deleteJirehTechnicianMapping(mappingId);
        appSession.showNotification(
          `Vinculación de "${jirehTechName}" eliminada correctamente`,
          'info',
          'Desvinculación Completa'
        );
        await this.loadJirehMappings();
        await this.loadTechnicians();
        emitDomainEvent('orders:reload');
      }
    );
  };

  loadCompanies = async (): Promise<void> => {
    try {
      this.companies = await fetchCompanies();
      if (this.companies.length > 0 && !this.newTechCompanyId) {
        this.newTechCompanyId = this.companies[0].id;
      }
    } catch (e: any) {
      logStoreLoadError('Error al cargar empresas:', e);
    }
  };

  handleCreateCompany = async (): Promise<void> => {
    if (!appSession.ensureCanManageCatalog('companies', 'registrar nuevas empresas')) return;
    if (!this.newCompanyName.trim()) return;
    this.isSavingCompany = true;
    try {
      await createCompany({ name: this.newCompanyName.trim() });
      const created = this.newCompanyName.trim();
      this.newCompanyName = '';
      await this.loadCompanies();
      appSession.showNotification(
        `Empresa "${created}" registrada exitosamente.`,
        'success',
        'Empresa Registrada'
      );
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al registrar empresa');
    } finally {
      this.isSavingCompany = false;
    }
  };

  handleDeleteCompany = (comp: Company): void => {
    if (!appSession.ensureCanManageCatalog('companies', 'eliminar empresas')) return;
    appSession.requestDeleteConfirmation(
      '¿Eliminar Empresa / Proveedor?',
      `¿Confirmas la eliminación de la empresa "${comp.name}"? Los técnicos asociados quedarán sin proveedor asignado.`,
      async () => {
        await deleteCompany(comp.id);
        await this.loadCompanies();
        await this.loadTechnicians();
        appSession.showNotification(
          `Empresa "${comp.name}" eliminada del catálogo.`,
          'success',
          'Empresa Eliminada'
        );
      }
    );
  };

  openEditCompanyModal = (comp: Company): void => {
    if (!appSession.ensureCanManageCatalog('companies', 'editar reglas de empresas')) return;
    this.editingCompany = comp;
    this.editCompanyName = comp.name;
    this.editCompanyAllowMixed = comp.allow_mixed_categories;
    this.editCompanyAllowExceptions = comp.allow_mct_exceptions;
    this.editCompanyDefaultLimit = comp.default_daily_limit ? String(comp.default_daily_limit) : '';
    this.editCompanyWarrantyCategories = (comp.warranty_category_codes || [])
      .map((c) => c.trim().toUpperCase())
      .filter(Boolean);
    this.editCompanyQuotaGroups = (comp.quota_groups || []).map((g) => ({
      code: g.code,
      name: g.name,
      daily_max_orders: String(g.daily_max_orders),
      category_codes: (g.category_codes || []).map((c) => c.trim().toUpperCase()).filter(Boolean),
      is_catch_all: Boolean(g.is_catch_all),
    }));
    const map: Record<string, string> = {};
    for (const sub of this.subcategories) {
      map[sub.code.toUpperCase()] = '';
    }
    for (const lim of comp.category_limits || []) {
      map[lim.category_code.toUpperCase()] = String(lim.daily_max_orders);
    }
    this.editCompanyLimitsMap = map;
  };

  addEditableQuotaGroup = (): void => {
    this.editCompanyQuotaGroups = [
      ...this.editCompanyQuotaGroups,
      {
        code: '',
        name: '',
        daily_max_orders: '7',
        category_codes: [],
        is_catch_all: false,
      },
    ];
  };

  removeEditableQuotaGroup = (idx: number): void => {
    this.editCompanyQuotaGroups = this.editCompanyQuotaGroups.filter((_, i) => i !== idx);
  };

  toggleQuotaGroupCategory = (groupIdx: number, catCode: string): void => {
    const norm = catCode.trim().toUpperCase();
    this.editCompanyQuotaGroups = this.editCompanyQuotaGroups.map((g, i) => {
      if (i === groupIdx) {
        const exists = g.category_codes.includes(norm);
        return {
          ...g,
          category_codes: exists
            ? g.category_codes.filter((c) => c !== norm)
            : [...g.category_codes, norm],
        };
      }
      return {
        ...g,
        category_codes: g.category_codes.filter((c) => c !== norm),
      };
    });
  };

  toggleQuotaGroupCatchAll = (groupIdx: number): void => {
    this.editCompanyQuotaGroups = this.editCompanyQuotaGroups.map((g, i) => ({
      ...g,
      is_catch_all: i === groupIdx ? !g.is_catch_all : false,
    }));
  };

  toggleCompanyWarrantyCategory = (catCode: string): void => {
    const norm = catCode.trim().toUpperCase();
    if (this.editCompanyWarrantyCategories.includes(norm)) {
      this.editCompanyWarrantyCategories = this.editCompanyWarrantyCategories.filter((c) => c !== norm);
    } else {
      this.editCompanyWarrantyCategories = [...this.editCompanyWarrantyCategories, norm];
    }
  };

  closeEditCompanyModal = (): void => {
    this.editingCompany = null;
    this.isSavingCompanyRules = false;
  };

  handleSaveCompanyRules = async (): Promise<void> => {
    if (!this.editingCompany) return;
    if (!this.editCompanyName.trim()) {
      appSession.showNotification('El nombre de la empresa es obligatorio.', 'warning', 'Nombre Requerido');
      return;
    }

    const limitsInput: ContractorCategoryLimitInput[] = [];
    for (const [catCode, rawVal] of Object.entries(this.editCompanyLimitsMap)) {
      const parsed = parseInt(String(rawVal || '').trim(), 10);
      if (!isNaN(parsed) && parsed > 0) {
        limitsInput.push({ category_code: catCode, daily_max_orders: parsed });
      }
    }

    const quotaGroupsInput: ContractorQuotaGroupInput[] = [];
    for (let i = 0; i < this.editCompanyQuotaGroups.length; i++) {
      const g = this.editCompanyQuotaGroups[i];
      const gName = g.name.trim();
      const gMax = parseInt(String(g.daily_max_orders || '').trim(), 10);
      if (!gName) {
        appSession.showNotification(
          `El Grupo #${i + 1} requiere un nombre descriptivo.`,
          'warning',
          'Grupo Incompleto'
        );
        return;
      }
      if (isNaN(gMax) || gMax <= 0) {
        appSession.showNotification(
          `El grupo "${gName}" debe tener un tope diario mayor a 0.`,
          'warning',
          'Tope Inválido'
        );
        return;
      }
      quotaGroupsInput.push({
        code: g.code.trim() || undefined,
        name: gName,
        daily_max_orders: gMax,
        category_codes: Array.from(
          new Set(g.category_codes.map((c) => c.trim().toUpperCase()).filter(Boolean))
        ),
        is_catch_all: Boolean(g.is_catch_all),
        sort_order: (i + 1) * 10,
      });
    }

    const defLim = parseInt(String(this.editCompanyDefaultLimit || '').trim(), 10);
    this.isSavingCompanyRules = true;
    try {
      await updateCompanyRules(this.editingCompany.id, {
        name: this.editCompanyName.trim(),
        allow_mixed_categories: this.editCompanyAllowMixed,
        allow_mct_exceptions: this.editCompanyAllowExceptions,
        default_daily_limit: !isNaN(defLim) && defLim > 0 ? defLim : null,
        warranty_category_codes: this.editCompanyWarrantyCategories,
        category_limits: limitsInput,
        quota_groups: quotaGroupsInput,
      });
      await this.loadCompanies();
      await this.loadMctDailyAvailability(this.mctAvailabilityDate, 'strip');
      emitDomainEvent('catalogs:companyRulesSaved');
      appSession.showNotification(
        `Reglas operativas de "${this.editCompanyName.trim()}" actualizadas.`,
        'success',
        'Contrato Actualizado'
      );
      this.closeEditCompanyModal();
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al guardar reglas');
    } finally {
      this.isSavingCompanyRules = false;
    }
  };

  loadTechnicians = async (): Promise<void> => {
    try {
      const list = await fetchTechnicians({
        includeAssistants: true,
        includeInactive: appSession.canViewCatTechs,
      });
      list.sort(
        (a, b) =>
          Number(b.is_active) - Number(a.is_active) ||
          a.full_name.localeCompare(b.full_name, 'es', { sensitivity: 'base' })
      );
      this.allTechnicians = list;
    } catch (e: any) {
      logStoreLoadError('Error al cargar técnicos:', e);
    }
  };

  handleCreateTechnician = async (): Promise<void> => {
    if (!appSession.ensureCanManageCatalog('technicians', 'registrar técnicos')) return;
    if (!this.newTechName.trim()) {
      appSession.showNotification('El nombre completo del técnico es OBLIGATORIO.', 'warning', 'Validación');
      return;
    }
    if (!this.newTechCode.trim()) {
      appSession.showNotification(
        'El DNI (Identidad) del técnico es OBLIGATORIO para evitar duplicidad.',
        'warning',
        'Validación'
      );
      return;
    }
    if (!this.newTechCompanyId) {
      appSession.showNotification(
        'Debes seleccionar una Empresa / Proveedor obligatoriamente.',
        'warning',
        'Validación'
      );
      return;
    }
    const selectedBaseId = this.newTechBaseId ? this.newTechBaseId : null;
    if (!selectedBaseId && !appSession.currentUser?.all_bases) {
      appSession.showNotification(
        'Debes seleccionar una Base Operativa dentro de tu alcance.',
        'warning',
        'Validación'
      );
      return;
    }
    this.isSavingTech = true;
    try {
      await createTechnician({
        full_name: this.newTechName.trim().toUpperCase(),
        code: this.newTechCode.trim().toUpperCase(),
        base_id: selectedBaseId,
        contractor_id: this.newTechCompanyId,
        crew_role: this.newTechCrewRole,
        default_category_code: this.newTechCrewRole === 'LIDER' ? (this.newTechDefaultCategory || null) : null,
      });
      const createdTech = this.newTechName.trim().toUpperCase();
      this.newTechName = '';
      this.newTechCode = '';
      this.newTechBaseId = '';
      this.newTechCrewRole = 'LIDER';
      this.newTechDefaultCategory = '';
      await this.loadTechnicians();
      await this.loadBases();
      await this.loadJirehMappings();
      appSession.showNotification(
        `Técnico "${createdTech}" registrado exitosamente.`,
        'success',
        'Técnico Agregado'
      );
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al registrar técnico');
    } finally {
      this.isSavingTech = false;
    }
  };

  openEditTechnician = (tech: Technician): void => {
    if (!appSession.ensureCanManageCatalog('technicians', 'editar técnicos')) return;
    this.editingTechnician = tech;
    this.editTechName = tech.full_name;
    this.editTechDni = tech.code || '';
    this.editTechCompanyId = tech.contractor_id || this.companies[0]?.id || '';
    this.editTechBaseId = tech.base_id || '';
    this.editTechCrewRole = tech.crew_role === 'AUXILIAR' ? 'AUXILIAR' : 'LIDER';
    this.editTechDefaultCategory = tech.default_category_code || '';
  };

  closeEditTechnician = (): void => {
    this.editingTechnician = null;
    this.editTechDefaultCategory = '';
    this.isUpdatingTech = false;
  };

  handleUpdateTechnician = async (): Promise<void> => {
    if (!this.editingTechnician) return;
    if (!this.editTechName.trim()) {
      appSession.showNotification('El nombre completo del técnico es OBLIGATORIO.', 'warning', 'Validación');
      return;
    }
    if (!this.editTechDni.trim()) {
      appSession.showNotification(
        'El DNI (Identidad) del técnico es OBLIGATORIO para evitar duplicidad.',
        'warning',
        'Validación'
      );
      return;
    }
    if (!this.editTechCompanyId) {
      appSession.showNotification(
        'Debes seleccionar una Empresa / Proveedor obligatoriamente.',
        'warning',
        'Validación'
      );
      return;
    }
    if (!this.editTechBaseId && !appSession.currentUser?.all_bases) {
      appSession.showNotification(
        'Debes asignar una Base Operativa obligatoriamente.',
        'warning',
        'Validación'
      );
      return;
    }

    this.isUpdatingTech = true;
    try {
      await updateTechnician(this.editingTechnician.id, {
        full_name: this.editTechName.trim().toUpperCase(),
        code: this.editTechDni.trim().toUpperCase(),
        contractor_id: this.editTechCompanyId,
        base_id: this.editTechBaseId || null,
        clear_base: !this.editTechBaseId,
        crew_role: this.editTechCrewRole,
        default_category_code: this.editTechCrewRole === 'LIDER' ? (this.editTechDefaultCategory || '') : '',
      });
      const updatedName = this.editTechName.trim().toUpperCase();
      appSession.showNotification(
        `Técnico "${updatedName}" actualizado exitosamente.`,
        'success',
        'Técnico Actualizado'
      );
      this.closeEditTechnician();
      await this.loadTechnicians();
      await this.loadBases();
      await this.loadJirehMappings();
      emitDomainEvent('orders:reload');
      await this.loadMctDailyAvailability(this.mctAvailabilityDate, 'strip');
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al actualizar técnico');
    } finally {
      this.isUpdatingTech = false;
    }
  };

  handleUnlinkTechnicianBase = (tech: Technician): void => {
    if (!appSession.ensureCanManageCatalog('technicians', 'desvincular técnicos de su base')) return;
    if (!tech.base_id) return;
    if (!appSession.currentUser?.all_bases) {
      appSession.showNotification(
        'Solo los administradores con acceso a todas las bases pueden desvincular un técnico de su base.',
        'warning',
        'Permiso Requerido'
      );
      return;
    }
    appSession.requestDeleteConfirmation(
      '¿Desvincular Técnico de Base?',
      `¿Confirmas desvincular al técnico "${tech.full_name}" de la base "${tech.base_name || 'actual'}"? El técnico permanecerá en el catálogo sin base asignada hasta que decidas reasignarlo o eliminarlo.`,
      async () => {
        await unlinkTechnicianBase(tech.id);
        await this.loadTechnicians();
        await this.loadBases();
        await this.loadJirehMappings();
        emitDomainEvent('orders:reload');
        await this.loadMctDailyAvailability(this.mctAvailabilityDate, 'strip');
        appSession.showNotification(
          `Técnico "${tech.full_name}" desvinculado de su base operativa.`,
          'info',
          'Base Desvinculada'
        );
      }
    );
  };

  openToggleTechnicianStatus = (tech: Technician): void => {
    if (!appSession.ensureCanManageCatalog('technicians', 'activar o desactivar técnicos')) return;
    this.statusTargetTechnician = tech;
    this.statusTargetActive = !tech.is_active;
    this.statusObservation = '';
  };

  closeToggleTechnicianStatus = (): void => {
    this.statusTargetTechnician = null;
    this.statusObservation = '';
    this.isUpdatingTechStatus = false;
  };

  handleConfirmTechnicianStatusChange = async (): Promise<void> => {
    const tech = this.statusTargetTechnician;
    if (!tech) return;
    const obs = this.statusObservation.trim();
    if (obs.length < 5) {
      appSession.showNotification(
        'La observación es OBLIGATORIA (mínimo 5 caracteres) para confirmar el cambio de estado.',
        'warning',
        'Validación'
      );
      return;
    }

    this.isUpdatingTechStatus = true;
    try {
      await setTechnicianActiveStatus(tech.id, this.statusTargetActive, obs);
      const nextActive = this.statusTargetActive;
      this.closeToggleTechnicianStatus();
      await this.loadTechnicians();
      await this.loadBases();
      await this.loadJirehMappings();
      emitDomainEvent('orders:reload');
      await this.loadMctDailyAvailability(this.mctAvailabilityDate, 'strip');
      appSession.showNotification(
        nextActive
          ? `Técnico "${tech.full_name}" reactivado y habilitado para selectores de ORDEXA.`
          : `Técnico "${tech.full_name}" desactivado. Sus órdenes y estadísticas históricas permanecen intactas.`,
        nextActive ? 'success' : 'info',
        nextActive ? 'Técnico Activado' : 'Técnico Desactivado'
      );
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al cambiar estado');
    } finally {
      this.isUpdatingTechStatus = false;
    }
  };

  handleExportTechniciansExcel = async (): Promise<void> => {
    if (!appSession.canExportCatTechs || this.isExportingTechExcel) return;
    this.isExportingTechExcel = true;
    try {
      const { blob, filename } = await exportTechniciansCatalogExcelFile({
        search: this.techCatalogSearch.trim() || undefined,
        crewRole: this.techCatalogRoleFilter,
        status: this.techCatalogStatusFilter,
        bases: Array.from(this.techCatalogBaseFilter),
        baseMode: this.techCatalogBaseFilter.size > 0 ? this.techCatalogBaseMode : undefined,
        companies: Array.from(this.techCatalogCompanyFilter),
        companyMode: this.techCatalogCompanyFilter.size > 0 ? this.techCatalogCompanyMode : undefined,
      });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = filename;
      document.body.appendChild(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      appSession.showNotification(
        `Archivo Excel "${filename}" generado correctamente.`,
        'success',
        'Excel Descargado'
      );
    } catch (e: any) {
      appSession.showNotification(
        e?.message || 'No se pudo exportar el catálogo de técnicos a Excel.',
        'error',
        'Error al exportar'
      );
    } finally {
      this.isExportingTechExcel = false;
    }
  };

  openTechnicianDependencies = async (
    tech: Technician,
    blockMessage: string | null = null
  ): Promise<void> => {
    if (!appSession.canViewCatTechs) return;
    const reqSeq = ++this.techDependenciesSeq;
    const reqGen = appSession.sessionGeneration;
    this.techDependenciesTarget = tech;
    this.techDependenciesModalOpen = true;
    this.techDependenciesReport = null;
    this.techDependenciesError = null;
    this.techDependenciesBlockMessage = blockMessage;
    this.techDependenciesLoading = true;
    this.techDependenciesTab = 'ordenes';
    this.isSyncingStaleJirehLinks = false;
    this.govPurgeExpanded = false;
    this.govPurgeReason = '';
    this.govPurgePassword = '';
    this.isExecutingGovPurge = false;
    try {
      const report = await fetchTechnicianDependencies(tech.id);
      if (reqSeq !== this.techDependenciesSeq || reqGen !== appSession.sessionGeneration) return;
      this.techDependenciesReport = report;
      if (blockMessage) {
        if (report.route_history_count > 0 || report.daily_assignments_count > 0) {
          this.techDependenciesTab = 'rutas';
        } else if (report.checklists_count > 0) {
          this.techDependenciesTab = 'checklists';
        } else if (report.orders.length > 0) {
          this.techDependenciesTab = 'ordenes';
        } else if (report.jireh_mappings.length > 0) {
          this.techDependenciesTab = 'homologaciones';
        }
      } else if (report.orders.length > 0) {
        this.techDependenciesTab = 'ordenes';
      } else if (report.route_history_count > 0 || report.daily_assignments_count > 0) {
        this.techDependenciesTab = 'rutas';
      } else if (report.checklists_count > 0) {
        this.techDependenciesTab = 'checklists';
      } else if (report.jireh_mappings.length > 0) {
        this.techDependenciesTab = 'homologaciones';
      }
    } catch (e: any) {
      if (reqSeq !== this.techDependenciesSeq || reqGen !== appSession.sessionGeneration) return;
      if (!isIgnorableSessionOrAbortError(e)) {
        this.techDependenciesError = e?.message || 'No se pudieron consultar los vínculos del técnico.';
      }
    } finally {
      if (reqSeq === this.techDependenciesSeq && reqGen === appSession.sessionGeneration) {
        this.techDependenciesLoading = false;
      }
    }
  };

  closeTechnicianDependencies = (): void => {
    this.techDependenciesSeq += 1;
    this.techDependenciesModalOpen = false;
    this.techDependenciesTarget = null;
    this.techDependenciesReport = null;
    this.techDependenciesLoading = false;
    this.techDependenciesError = null;
    this.techDependenciesBlockMessage = null;
    this.unlinkingJirehMappingId = null;
    this.isSyncingStaleJirehLinks = false;
    this.govPurgeExpanded = false;
    this.govPurgeReason = '';
    this.govPurgePassword = '';
    this.isExecutingGovPurge = false;
  };

  handleSyncStaleJirehLinks = async (): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('limpiar vínculos JIREH residuales')) return;
    const targetTech = this.techDependenciesTarget;
    if (!targetTech || this.isSyncingStaleJirehLinks) return;
    this.isSyncingStaleJirehLinks = true;
    try {
      const res = await syncTechnicianJirehLinks(targetTech.id);
      await this.loadJirehMappings();
      await this.loadTechnicians();
      emitDomainEvent('orders:reload');
      appSession.showNotification(res.message, 'info', 'Vínculos Sincronizados');
      await this.openTechnicianDependencies(targetTech, this.techDependenciesBlockMessage);
    } catch (e: any) {
      appSession.showNotification(e?.message || 'Error al sincronizar vínculos JIREH', 'error', 'Error');
    } finally {
      this.isSyncingStaleJirehLinks = false;
    }
  };

  handleGovernanceDeleteTechnician = async (): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('eliminar definitivamente técnicos con historial')) return;
    const targetTech = this.techDependenciesTarget;
    if (!targetTech || this.isExecutingGovPurge) return;
    const cleanReason = this.govPurgeReason.trim();
    if (cleanReason.length < 5) {
      appSession.showNotification(
        'Ingresa un motivo de al menos 5 caracteres para la auditoría.',
        'warning',
        'Motivo Requerido'
      );
      return;
    }
    if (!this.govPurgePassword) {
      appSession.showNotification(
        'Ingresa tu contraseña de Gobernanza para confirmar.',
        'warning',
        'Contraseña Requerida'
      );
      return;
    }
    this.isExecutingGovPurge = true;
    try {
      const res = await governanceDeleteTechnician(targetTech.id, {
        reason: cleanReason,
        confirm_password: this.govPurgePassword,
      });
      this.closeTechnicianDependencies();
      await this.loadTechnicians();
      await this.loadBases();
      await this.loadJirehMappings();
      await this.loadMctDailyAvailability(this.mctAvailabilityDate, 'strip');
      emitDomainEvent('orders:reload');
      appSession.showNotification(res.message, 'success', 'Técnico Eliminado (Gobernanza)');
    } catch (e: any) {
      appSession.showNotification(
        e?.message || 'No se pudo completar la eliminación por Gobernanza.',
        'error',
        'Error al Eliminar'
      );
    } finally {
      this.isExecutingGovPurge = false;
    }
  };

  openOrderFromTechDependency = (order: {
    id: string;
    customer_code?: string | null;
    sequential?: string | null;
  }): void => {
    this.closeTechnicianDependencies();
    emitDomainEvent('order:openById', {
      orderId: order.id,
      customerCode: order.customer_code || undefined,
      sequential: order.sequential || undefined,
    });
  };

  switchToDeactivateFromDependencies = (): void => {
    const tech = this.techDependenciesTarget;
    if (!tech) return;
    this.closeTechnicianDependencies();
    this.openToggleTechnicianStatus(tech);
  };

  unlinkJirehMappingFromDependencies = async (
    mappingId: string,
    jirehName: string
  ): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('desvincular homologaciones externas')) return;
    const targetTech = this.techDependenciesTarget;
    if (!targetTech || this.unlinkingJirehMappingId) return;
    this.unlinkingJirehMappingId = mappingId;
    try {
      await deleteJirehTechnicianMapping(mappingId);
      await this.loadJirehMappings();
      await this.loadTechnicians();
      emitDomainEvent('orders:reload');
      appSession.showNotification(
        `Homologación externa "${jirehName}" desvinculada de ${targetTech.full_name}.`,
        'info',
        'Homologación Eliminada'
      );
      await this.openTechnicianDependencies(targetTech, this.techDependenciesBlockMessage);
    } catch (e: any) {
      appSession.showNotification(e?.message || 'Error al desvincular homologación', 'error', 'Error');
    } finally {
      this.unlinkingJirehMappingId = null;
    }
  };

  handleDeleteTechnician = (tech: Technician): void => {
    if (!appSession.ensureCanManageCatalog('technicians', 'eliminar técnicos')) return;
    appSession.requestDeleteConfirmation(
      '¿Eliminar Técnico de Campo?',
      `¿Confirmas la eliminación del técnico "${tech.full_name}" (DNI: ${tech.code || 'SIN DNI'})? Se desvinculará de las órdenes donde figure asignado.`,
      async () => {
        try {
          await deleteTechnician(tech.id);
          this.closeTechnicianDependencies();
          await this.loadTechnicians();
          await this.loadBases();
          await this.loadJirehMappings();
          emitDomainEvent('orders:reload');
          appSession.showNotification(
            `Técnico "${tech.full_name}" eliminado del catálogo.`,
            'success',
            'Técnico Eliminado'
          );
        } catch (err: any) {
          const msg = err?.message || 'No se puede eliminar este técnico porque registra historial vinculado.';
          if (err?.status === 409 || msg.includes('No se puede eliminar')) {
            void this.openTechnicianDependencies(tech, msg);
            return;
          }
          throw err;
        }
      }
    );
  };

  loadMctDailyAvailability = async (
    dateStr: string,
    target: 'strip' | 'assign' | 'batch' | 'drawer'
  ): Promise<void> => {
    if (!dateStr) return;
    if (target === 'strip') this.mctAvailabilityLoading = true;
    try {
      const list = await fetchTechniciansDailyAvailability(dateStr);
      if (target === 'strip') this.mctDailyAvailability = list;
      else if (target === 'assign') this.assignModalAvailability = list;
      else if (target === 'batch') this.batchModalAvailability = list;
      else this.drawerModalAvailability = list;
    } catch (e: any) {
      console.warn('Error cargando disponibilidad diaria:', e);
    } finally {
      if (target === 'strip') this.mctAvailabilityLoading = false;
    }
  };

  handleSetTechnicianDailyRole = async (
    techId: string,
    workDate: string,
    categoryCode: string | null
  ): Promise<void> => {
    this.updatingDailyRoleTechId = techId;
    try {
      const updated = await setTechnicianDailyRole(techId, workDate, categoryCode);
      this.mctDailyAvailability = this.mctDailyAvailability.map((a) =>
        a.technician_id === techId ? updated : a
      );
      this.assignModalAvailability = this.assignModalAvailability.map((a) =>
        a.technician_id === techId ? updated : a
      );
      this.batchModalAvailability = this.batchModalAvailability.map((a) =>
        a.technician_id === techId ? updated : a
      );
      this.drawerModalAvailability = this.drawerModalAvailability.map((a) =>
        a.technician_id === techId ? updated : a
      );
      appSession.showNotification(
        updated.assigned_category_name
          ? `Turno del ${formatDate(workDate)} fijado en ${updated.assigned_category_name} para ${updated.full_name}.`
          : `Turno del ${formatDate(workDate)} liberado para ${updated.full_name}.`,
        'success',
        'Turno Actualizado'
      );
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'No se pudo cambiar el turno');
    } finally {
      this.updatingDailyRoleTechId = null;
    }
  };

  // === STATUSES & MAPPINGS ===
  loadStatuses = async (): Promise<void> => {
    this.statusesLoading = true;
    try {
      this.statuses = await fetchStatuses();
    } catch (e: any) {
      logStoreLoadError('Error al cargar situaciones MCT:', e);
    } finally {
      this.statusesLoading = false;
    }
  };

  handleCreateStatus = async (): Promise<void> => {
    if (!appSession.ensureCanManageCatalog('mct_statuses', 'crear situaciones MCT')) return;
    if (!this.newStatusName.trim()) {
      appSession.showNotification('Ingresa un nombre para la situación MCT.', 'warning', 'Nombre Requerido');
      return;
    }
    this.isSavingStatus = true;
    try {
      const created = await createStatus({
        name: this.newStatusName.trim(),
        code: this.newStatusCode.trim() || undefined,
        color_hex: this.newStatusColor,
        is_final: this.newStatusIsFinal,
        sort_order: this.newStatusSortOrder ?? undefined,
        target_tab: this.newStatusTargetTab,
      });
      this.statuses = [...this.statuses, created].sort((a, b) => a.sort_order - b.sort_order);
      this.newStatusName = '';
      this.newStatusCode = '';
      this.newStatusColor = '#0080FF';
      this.newStatusIsFinal = false;
      this.newStatusSortOrder = null;
      this.newStatusTargetTab = 'ABIERTA';
      appSession.showNotification(
        `Situación "${created.name}" creada exitosamente.`,
        'success',
        'Situación MCT Creada'
      );
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al crear situación');
    } finally {
      this.isSavingStatus = false;
    }
  };

  openEditStatusModal = (s: MctTrackingStatus): void => {
    if (!appSession.ensureCanManageCatalog('mct_statuses', 'editar situaciones MCT')) return;
    this.editingStatus = s;
    this.editStatusName = s.name;
    this.editStatusColor = s.color_hex;
    this.editStatusIsFinal = s.is_final;
    this.editStatusSortOrder = s.sort_order;
    this.editStatusTargetTab = (s.target_tab as any) || 'ABIERTA';
  };

  closeEditStatusModal = (): void => {
    this.editingStatus = null;
  };

  handleUpdateStatus = async (): Promise<void> => {
    if (!this.editingStatus) return;
    if (!this.editStatusName.trim()) {
      appSession.showNotification('El nombre de la situación no puede estar vacío.', 'warning', 'Nombre Requerido');
      return;
    }
    this.isUpdatingStatus = true;
    try {
      const updated = await updateStatus(this.editingStatus.id, {
        name: this.editStatusName.trim(),
        color_hex: this.editStatusColor,
        is_final: this.editStatusIsFinal,
        sort_order: this.editStatusSortOrder,
        target_tab: this.editStatusTargetTab,
      });
      this.statuses = this.statuses
        .map((s) => (s.id === updated.id ? updated : s))
        .sort((a, b) => a.sort_order - b.sort_order);
      this.closeEditStatusModal();
      appSession.showNotification(
        `Situación "${updated.name}" actualizada correctamente.`,
        'success',
        'Situación MCT Actualizada'
      );
      emitDomainEvent('orders:reload');
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al actualizar situación');
    } finally {
      this.isUpdatingStatus = false;
    }
  };

  openDeleteStatusModal = async (s: MctTrackingStatus): Promise<void> => {
    if (!appSession.ensureCanManageCatalog('mct_statuses', 'eliminar situaciones MCT')) return;
    this.deletingStatus = s;
    try {
      const freshStatuses = await fetchStatuses();
      this.statuses = freshStatuses;
      const found = freshStatuses.find((item) => item.id === s.id);
      if (found) {
        this.deletingStatus = found;
      }
    } catch (e) {
      console.error('Error al actualizar conteo de órdenes para eliminar:', e);
    }
  };

  closeDeleteStatusModal = (): void => {
    this.deletingStatus = null;
  };

  handleConfirmDeleteStatus = async (): Promise<void> => {
    if (!this.deletingStatus) return;
    this.isDeletingStatus = true;
    try {
      await deleteStatus(this.deletingStatus.id);
      const name = this.deletingStatus.name;
      this.statuses = this.statuses.filter((s) => s.id !== this.deletingStatus!.id);
      this.closeDeleteStatusModal();
      appSession.showNotification(
        `La situación "${name}" fue eliminada del catálogo.`,
        'success',
        'Situación Eliminada'
      );
      emitDomainEvent('orders:reload');
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'No se puede eliminar');
    } finally {
      this.isDeletingStatus = false;
    }
  };

  loadJantrarStatuses = async (): Promise<void> => {
    this.jantrarStatusesLoading = true;
    try {
      this.jantrarStatuses = await fetchJantrarStatuses();
    } catch (e: any) {
      logStoreLoadError('Error al cargar estados JANTRAR:', e);
    } finally {
      this.jantrarStatusesLoading = false;
    }
  };

  handleCreateJantrarStatus = async (): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('crear estados operativos JANTRAR')) return;
    if (!this.newJantrarStatusName.trim()) {
      appSession.showNotification('Ingresa un nombre para el estado JANTRAR.', 'error', 'Campo Requerido');
      return;
    }
    this.isCreatingJantrarStatus = true;
    try {
      await createJantrarStatus({
        name: this.newJantrarStatusName.trim(),
        color_hex: this.newJantrarStatusColor,
        target_tab: this.newJantrarStatusTab,
        description: this.newJantrarStatusDesc.trim() || undefined,
      });
      appSession.showNotification(
        `Estado JANTRAR "${this.newJantrarStatusName.trim()}" creado exitosamente.`,
        'success',
        'Estado Creado'
      );
      this.newJantrarStatusName = '';
      this.newJantrarStatusDesc = '';
      this.newJantrarStatusColor = '#3B82F6';
      this.newJantrarStatusTab = 'ABIERTA';
      await this.loadJantrarStatuses();
      await this.loadStatusMappings();
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al crear estado JANTRAR');
    } finally {
      this.isCreatingJantrarStatus = false;
    }
  };

  handleDeleteJantrarStatus = async (st: JantrarOrderStatus): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('eliminar estados operativos JANTRAR')) return;
    if (st.is_system) {
      appSession.showNotification(
        'Los estados base del sistema no pueden eliminarse.',
        'error',
        'Acción No Permitida'
      );
      return;
    }
    if ((st.orders_count || 0) > 0) {
      appSession.showNotification(
        `No se puede eliminar el estado "${st.name}" porque tiene ${st.orders_count} órdenes asociadas.`,
        'error',
        'Estado en Uso'
      );
      return;
    }
    appSession.requestDeleteConfirmation(
      '¿Eliminar Estado JANTRAR?',
      `¿Deseas eliminar el estado "${st.name}"? Los estados externos que lo usaban quedarán desvinculados.`,
      async () => {
        try {
          await deleteJantrarStatus(st.id);
          appSession.showNotification(`Estado "${st.name}" eliminado correctamente.`, 'info', 'Estado Eliminado');
          await this.loadJantrarStatuses();
          await this.loadStatusMappings();
          emitDomainEvent('orders:reload');
        } catch (e: any) {
          appSession.showNotification(e.message, 'error', 'Error al eliminar estado JANTRAR');
        }
      }
    );
  };

  startEditJantrarStatus = (st: JantrarOrderStatus): void => {
    if (!appSession.ensureCanManageGovernance('editar estados operativos JANTRAR')) return;
    this.editingJantrarStatusId = st.id;
    this.editJantrarStatusName = st.name;
    this.editJantrarStatusColor = st.color_hex;
    this.editJantrarStatusTab = st.target_tab;
  };

  cancelEditJantrarStatus = (): void => {
    this.editingJantrarStatusId = null;
    this.editJantrarStatusName = '';
    this.editJantrarStatusColor = '#3B82F6';
    this.editJantrarStatusTab = 'ABIERTA';
  };

  handleSaveEditJantrarStatus = async (id: string): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('editar estados operativos JANTRAR')) return;
    if (!this.editJantrarStatusName.trim()) {
      appSession.showNotification('El nombre del estado no puede estar vacío.', 'error', 'Campo Requerido');
      return;
    }
    this.isUpdatingJantrarStatus = true;
    try {
      await updateJantrarStatus(id, {
        name: this.editJantrarStatusName.trim(),
        color_hex: this.editJantrarStatusColor,
        target_tab: this.editJantrarStatusTab,
      });
      appSession.showNotification(
        `Estado JANTRAR actualizado a "${this.editJantrarStatusName.trim()}".`,
        'success',
        'Estado Actualizado'
      );
      this.editingJantrarStatusId = null;
      await this.loadJantrarStatuses();
      await this.loadStatusMappings();
      emitDomainEvent('orders:reload');
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al actualizar estado');
    } finally {
      this.isUpdatingJantrarStatus = false;
    }
  };

  loadStatusMappings = async (): Promise<void> => {
    this.statusMappingsLoading = true;
    try {
      const [mappingsRes] = await Promise.all([fetchStatusMappings(), this.loadJantrarStatuses()]);
      this.statusMappings = mappingsRes;
    } catch (e: any) {
      logStoreLoadError('Error al cargar homologación de estados:', e);
    } finally {
      this.statusMappingsLoading = false;
    }
  };

  handleMapExternalStatus = async (
    sourceSystem: string,
    externalStatusName: string,
    jantrarStatusId: string
  ): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('homologar estados externos')) return;
    if (!jantrarStatusId) return;
    try {
      await saveStatusMapping({
        source_system: sourceSystem,
        external_status_name: externalStatusName,
        jantrar_status_id: jantrarStatusId,
      });
      const targetStatus = this.jantrarStatuses.find((s) => s.id === jantrarStatusId);
      appSession.showNotification(
        `Estado "${externalStatusName}" (${sourceSystem}) vinculado al estado JANTRAR "${targetStatus?.name || 'Estado'}".`,
        'success',
        'Estado Vinculado'
      );
      await this.loadStatusMappings();
      emitDomainEvent('orders:reload');
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al vincular estado');
    }
  };

  handleUnmapExternalStatus = async (
    mappingId: string,
    externalStatusName: string,
    sourceSystem: string
  ): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('desvincular estados externos')) return;
    appSession.requestDeleteConfirmation(
      '¿Desvincular Estado de Origen?',
      `¿Deseas desvincular el estado "${externalStatusName}" (${sourceSystem})? Las órdenes asociadas quedarán sin clasificar y la Mesa de Control se protegerá hasta que vuelvan a ser homologadas.`,
      async () => {
        try {
          await deleteStatusMapping(mappingId);
          appSession.showNotification(
            `Estado "${externalStatusName}" desvinculado correctamente.`,
            'info',
            'Desvinculación Exitosa'
          );
          await this.loadStatusMappings();
          emitDomainEvent('orders:reload');
        } catch (e: any) {
          appSession.showNotification(e.message, 'error', 'Error al desvincular estado');
        }
      }
    );
  };

  handlePurgeUnusedStatusMappings = async (): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('depurar estados obsoletos')) return;
    appSession.requestDeleteConfirmation(
      '¿Depurar Estados Sin Órdenes?',
      'Se eliminarán de la tabla de homologación únicamente los estados detectados que tengan 0 órdenes asociadas en la base de datos.',
      async () => {
        this.isPurgingStatusMappings = true;
        try {
          await purgeUnusedStatusMappings();
          appSession.showNotification(
            `Se depuraron estados obsoletos con 0 órdenes.`,
            'success',
            'Depuración Completa'
          );
          await this.loadStatusMappings();
        } catch (e: any) {
          appSession.showNotification(e.message, 'error', 'Error al depurar estados');
        } finally {
          this.isPurgingStatusMappings = false;
        }
      }
    );
  };

  // === ORDER TYPES & SUBCATEGORIES ===
  loadOrderTypes = async (): Promise<void> => {
    try {
      this.orderTypes = await fetchOrderTypes();
    } catch (e: any) {
      logStoreLoadError('Error al cargar tipos de orden:', e);
    }
  };

  loadSubcategories = async (): Promise<void> => {
    this.subcategoriesLoading = true;
    try {
      this.subcategories = await fetchSubcategories();
    } catch (e: any) {
      logStoreLoadError('Error al cargar subclasificaciones:', e);
    } finally {
      this.subcategoriesLoading = false;
    }
  };

  loadCategoriesSummary = async (dateParams?: {
    date_from?: string;
    date_to?: string;
    month?: string;
  }): Promise<void> => {
    if (!appSession.health || !appSession.health.database.connected) return;
    this.categoriesSummaryLoading = true;
    try {
      const basesParam =
        appSession.selectedBases.size > 0 ? Array.from(appSession.selectedBases) : undefined;
      const baseModeParam =
        appSession.selectedBases.size > 0 ? appSession.baseFilterMode : undefined;
      this.categoriesSummary = await fetchOrderCategoriesSummary(
        basesParam,
        baseModeParam,
        dateParams?.date_from,
        dateParams?.date_to,
        dateParams?.month
      );
    } catch (e: any) {
      logStoreLoadError('Error al cargar resumen de categorías:', e);
    } finally {
      this.categoriesSummaryLoading = false;
    }
  };

  handleToggleOrderType = async (ot: OrderTypeConfig): Promise<void> => {
    if (!appSession.ensureCanManageCatalog('order_types', 'modificar tipos de orden')) return;
    this.updatingTypeId = ot.id;
    try {
      const updated = await updateOrderType(ot.id, !ot.is_ense_applicable);
      this.orderTypes = this.orderTypes.map((t) => (t.id === ot.id ? updated : t));
      appSession.showNotification(`Tipo de orden "${ot.name}" actualizado.`, 'success', 'Catálogo Actualizado');
      void this.loadCategoriesSummary();
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al actualizar tipo de orden');
    } finally {
      this.updatingTypeId = null;
    }
  };

  handleCategoryChange = async (ot: OrderTypeConfig, newCategory: string): Promise<void> => {
    if (!appSession.ensureCanManageCatalog('order_types', 'reclasificar tipos de orden')) return;
    this.updatingCategoryTypeId = ot.id;
    try {
      const categoryVal = newCategory === 'SIN_CATEGORIA' || !newCategory ? null : newCategory;
      const updated = await updateOrderTypeCategory(ot.id, categoryVal);
      this.orderTypes = this.orderTypes.map((t) =>
        t.id === ot.id
          ? { ...updated, source_systems: t.source_systems, orders_count: t.orders_count }
          : t
      );
      const label = this.getCategoryLabel(newCategory);
      appSession.showNotification(
        `Tipo de orden "${ot.name}" vinculado a subclasificación "${label}".`,
        'success',
        'Subclasificación Operativa'
      );
      await Promise.all([this.loadCategoriesSummary(), this.loadSubcategories()]);
      emitDomainEvent('dashboard:reload');
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al actualizar subclasificación');
    } finally {
      this.updatingCategoryTypeId = null;
    }
  };

  setUnifiedTypeDraft = (id: string, value: string): void => {
    this.unifiedTypeDrafts = { ...this.unifiedTypeDrafts, [id]: value };
  };

  handleSaveUnifiedType = async (ot: OrderTypeConfig, rawValue: string): Promise<void> => {
    if (!appSession.ensureCanManageCatalog('order_types', 'modificar agrupación de labores')) return;
    const cleanNext = rawValue.trim() || null;
    const currentVal = ot.unified_type_name?.trim() || null;
    if (cleanNext === currentVal) {
      if (ot.id in this.unifiedTypeDrafts) {
        const nextDrafts = { ...this.unifiedTypeDrafts };
        delete nextDrafts[ot.id];
        this.unifiedTypeDrafts = nextDrafts;
      }
      return;
    }
    this.updatingUnifiedTypeId = ot.id;
    try {
      const updated = await updateOrderTypeUnifiedType(ot.id, cleanNext);
      this.orderTypes = this.orderTypes.map((t) =>
        t.id === ot.id
          ? { ...updated, source_systems: t.source_systems, orders_count: t.orders_count }
          : t
      );
      const nextDrafts = { ...this.unifiedTypeDrafts };
      delete nextDrafts[ot.id];
      this.unifiedTypeDrafts = nextDrafts;
      appSession.showNotification(
        cleanNext
          ? `"${ot.name}" homologado bajo "${cleanNext}" en ORDEXA.`
          : `Se limpió la agrupación unificada para "${ot.name}".`,
        'success',
        'Tipo Unificado ORDEXA'
      );
      emitDomainEvent('dashboard:reload');
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al guardar tipo unificado');
    } finally {
      this.updatingUnifiedTypeId = null;
    }
  };

  toggleSelectAllOrderTypes = (): void => {
    if (this.isAllEligibleOrderTypesSelected) {
      const next = new Set(this.selectedOrderTypeIds);
      this.eligibleOrderTypesInFilter.forEach((ot) => next.delete(ot.id));
      this.selectedOrderTypeIds = next;
    } else {
      const next = new Set(this.selectedOrderTypeIds);
      this.eligibleOrderTypesInFilter.forEach((ot) => next.add(ot.id));
      this.selectedOrderTypeIds = next;
    }
  };

  toggleSelectOrderType = (id: string): void => {
    const next = new Set(this.selectedOrderTypeIds);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    this.selectedOrderTypeIds = next;
  };

  handleDeleteSingleOrderType = (ot: OrderTypeConfig): void => {
    if (!appSession.ensureCanManageCatalog('order_types', 'eliminar tipos de orden')) return;
    if ((ot.orders_count || 0) > 0) {
      appSession.showNotification(
        `No se puede eliminar la labor "${ot.name}" porque tiene ${ot.orders_count} orden(es) de trabajo asociadas.`,
        'warning',
        'Labor con Órdenes'
      );
      return;
    }
    appSession.requestDeleteConfirmation(
      '¿Eliminar Tipo de Orden / Labor?',
      `¿Deseas eliminar la labor "${ot.name}" del catálogo? Si se vuelven a importar archivos con este tipo, se volverá a autodetectar.`,
      async () => {
        try {
          await deleteOrderType(ot.id);
          const next = new Set(this.selectedOrderTypeIds);
          next.delete(ot.id);
          this.selectedOrderTypeIds = next;
          await this.loadOrderTypes();
          appSession.showNotification(`Labor "${ot.name}" eliminada correctamente.`, 'success', 'Labor Eliminada');
        } catch (e: any) {
          appSession.showNotification(e.message || 'Error eliminando labor', 'error', 'Error');
        }
      }
    );
  };

  handleBatchDeleteOrderTypes = (): void => {
    if (!appSession.ensureCanManageCatalog('order_types', 'eliminar tipos de orden en lote')) return;
    const ids = Array.from(this.selectedOrderTypeIds);
    if (ids.length === 0) return;
    appSession.requestDeleteConfirmation(
      '¿Eliminar Labores Seleccionadas?',
      `¿Confirmas la eliminación de ${ids.length} labor(es) seleccionada(s) del catálogo? Esta acción solo afectará labores con 0 órdenes asociadas.`,
      async () => {
        this.isDeletingOrderTypes = true;
        try {
          const res = await batchDeleteOrderTypes(ids);
          this.selectedOrderTypeIds = new Set();
          await this.loadOrderTypes();
          appSession.showNotification(
            `Se eliminaron ${res.deleted_count} labores correctamente.`,
            'success',
            'Labores Eliminadas'
          );
        } catch (e: any) {
          appSession.showNotification(e.message || 'Error al eliminar lote', 'error', 'Error');
        } finally {
          this.isDeletingOrderTypes = false;
        }
      }
    );
  };

  handlePurgeUnusedOrderTypes = (): void => {
    if (!appSession.ensureCanManageCatalog('order_types', 'limpiar tipos de orden sin uso')) return;
    if (this.unusedOrderTypesCount === 0) return;
    appSession.requestDeleteConfirmation(
      '¿Limpiar Todas las Labores sin Órdenes?',
      `¿Deseas eliminar todas las ${this.unusedOrderTypesCount} labores del catálogo que tienen 0 órdenes de trabajo? Esto dejará tu catálogo completamente en blanco para autodetectar desde nuevos archivos.`,
      async () => {
        this.isDeletingOrderTypes = true;
        try {
          const res = await purgeUnusedOrderTypes();
          this.selectedOrderTypeIds = new Set();
          await this.loadOrderTypes();
          appSession.showNotification(
            `Se limpiaron ${res.deleted_count} labores sin órdenes de trabajo.`,
            'success',
            'Catálogo Limpio'
          );
        } catch (e: any) {
          appSession.showNotification(e.message || 'Error purgando labores', 'error', 'Error');
        } finally {
          this.isDeletingOrderTypes = false;
        }
      }
    );
  };

  handleCreateSubcategory = async (): Promise<void> => {
    if (!appSession.ensureCanManageCatalog('order_types', 'crear subclasificaciones')) return;
    if (!this.newSubcatName.trim()) {
      appSession.showNotification(
        'El Nombre de la subclasificación es obligatorio.',
        'warning',
        'Formulario Incompleto'
      );
      return;
    }
    this.isCreatingSubcat = true;
    try {
      const created = await createSubcategory({
        code: this.newSubcatCode.trim() ? this.newSubcatCode.trim().toUpperCase() : undefined,
        name: this.newSubcatName.trim(),
        color: this.newSubcatColor || '#0080FF',
        description: this.newSubcatDescription.trim() || undefined,
      });
      appSession.showNotification(
        `Subclasificación "${created.name}" (${created.code}) creada exitosamente.`,
        'success',
        'Subclasificación Creada'
      );
      this.newSubcatCode = '';
      this.newSubcatName = '';
      this.newSubcatDescription = '';
      this.newSubcatColor = '#0080FF';
      this.isSubcatFormCollapsed = true;
      await Promise.all([this.loadSubcategories(), this.loadOrderTypes(), this.loadCategoriesSummary()]);
      emitDomainEvent('dashboard:reload');
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al crear subclasificación');
    } finally {
      this.isCreatingSubcat = false;
    }
  };

  openEditSubcategory = (subcat: OperationSubcategory): void => {
    if (!appSession.ensureCanManageCatalog('order_types', 'editar subclasificaciones')) return;
    this.editingSubcategory = subcat;
    this.editSubcatCode = subcat.code;
    this.editSubcatName = subcat.name;
    this.editSubcatColor = subcat.color || '#0080FF';
    this.editSubcatDescription = subcat.description || '';
  };

  closeEditSubcategoryModal = (): void => {
    this.editingSubcategory = null;
  };

  handleUpdateSubcategory = async (): Promise<void> => {
    if (!this.editingSubcategory) return;
    if (!this.editSubcatName.trim()) {
      appSession.showNotification('El nombre de la subclasificación no puede estar vacío.', 'warning', 'Nombre Requerido');
      return;
    }
    if (!this.editSubcatCode.trim()) {
      appSession.showNotification('El código de la subclasificación no puede estar vacío.', 'warning', 'Código Requerido');
      return;
    }
    this.isUpdatingSubcat = true;
    try {
      const updated = await updateSubcategory(this.editingSubcategory.id, {
        code: this.editSubcatCode.trim().toUpperCase(),
        name: this.editSubcatName.trim(),
        color: this.editSubcatColor || '#0080FF',
        description: this.editSubcatDescription.trim(),
      });
      this.closeEditSubcategoryModal();
      appSession.showNotification(
        `Subclasificación "${updated.name}" actualizada correctamente.`,
        'success',
        'Subclasificación Actualizada'
      );
      await Promise.all([this.loadSubcategories(), this.loadOrderTypes(), this.loadCategoriesSummary()]);
      emitDomainEvent('dashboard:reload');
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al actualizar subclasificación');
    } finally {
      this.isUpdatingSubcat = false;
    }
  };

  handleDeleteSubcategory = async (subcat: OperationSubcategory): Promise<void> => {
    if (!appSession.ensureCanManageCatalog('order_types', 'eliminar subclasificaciones')) return;
    appSession.requestDeleteConfirmation(
      '¿Eliminar Subclasificación?',
      `¿Deseas eliminar la subclasificación "${subcat.name}" (${subcat.code})? Los tipos de orden asignados pasarán a "(Sin Subclasificar)".`,
      async () => {
        try {
          await deleteSubcategory(subcat.id);
          appSession.showNotification(
            `Subclasificación "${subcat.name}" eliminada correctamente.`,
            'info',
            'Subclasificación Eliminada'
          );
          await Promise.all([
            this.loadSubcategories(),
            this.loadOrderTypes(),
            this.loadCategoriesSummary(),
          ]);
          emitDomainEvent('dashboard:reload');
        } catch (e: any) {
          appSession.showNotification(e.message, 'error', 'Error al eliminar subclasificación');
        }
      }
    );
  };

  // === SLA, PRIORITIES, DASHBOARD SETTINGS & WARRANTY RULES ===
  loadSlaSettings = async (): Promise<void> => {
    try {
      this.slaSettings = await fetchSlaSettings();
      emitDomainEvent('catalogs:slaChanged');
    } catch (e: any) {
      logStoreLoadError('Error al cargar configuración SLA:', e);
    }
  };

  handleUpdateSlaSettings = async (): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('modificar políticas SLA y alertas')) return;
    if (this.slaSettings.green_max_days < 0) {
      appSession.showNotification('El valor máximo para verde debe ser mayor o igual a 0 días.', 'warning', 'SLA Inválido');
      return;
    }
    if (this.slaSettings.yellow_max_days <= this.slaSettings.green_max_days) {
      appSession.showNotification(
        'El límite para atención (amarillo) debe ser mayor al límite verde.',
        'warning',
        'SLA Inválido'
      );
      return;
    }
    if (this.slaSettings.red_min_days <= this.slaSettings.yellow_max_days) {
      appSession.showNotification(
        'El umbral crítico (rojo) debe ser mayor al límite de atención amarillo.',
        'warning',
        'SLA Inválido'
      );
      return;
    }
    if (!this.slaSettings.enabled_tabs || this.slaSettings.enabled_tabs.length === 0) {
      appSession.showNotification('Debes seleccionar al menos una pestaña donde mostrar las alertas.', 'warning', 'SLA Inválido');
      return;
    }
    const remMins = Number(this.slaSettings.reprogram_reminder_minutes || 40);
    if (isNaN(remMins) || remMins < 5 || remMins > 240) {
      appSession.showNotification(
        'El intervalo de re-recordatorio debe estar entre 5 y 240 minutos.',
        'warning',
        'Alerta Inválida'
      );
      return;
    }
    this.isSavingSlaSettings = true;
    try {
      this.slaSettings = await updateSlaSettings({
        green_max_days: Number(this.slaSettings.green_max_days),
        yellow_max_days: Number(this.slaSettings.yellow_max_days),
        red_min_days: Number(this.slaSettings.red_min_days),
        enabled_tabs: this.slaSettings.enabled_tabs,
        reprogram_alert_enabled: this.slaSettings.reprogram_alert_enabled,
        reprogram_alert_time: this.slaSettings.reprogram_alert_time || '14:30',
        reprogram_reminder_minutes: remMins,
        reprogram_sound_enabled: this.slaSettings.reprogram_sound_enabled,
      });
      emitDomainEvent('orders:reload');
      emitDomainEvent('mctAlerts:reload');
      appSession.showNotification(
        'Políticas SLA y alertas preventivas actualizadas exitosamente.',
        'success',
        'Configuración Guardada'
      );
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al guardar SLA');
    } finally {
      this.isSavingSlaSettings = false;
    }
  };

  toggleSlaTab = (tabKey: string): void => {
    if (!appSession.canManageGovernance) return;
    if (this.slaSettings.enabled_tabs.includes(tabKey)) {
      this.slaSettings.enabled_tabs = this.slaSettings.enabled_tabs.filter((t) => t !== tabKey);
    } else {
      this.slaSettings.enabled_tabs = [...this.slaSettings.enabled_tabs, tabKey];
    }
  };

  loadPriorities = async (): Promise<void> => {
    try {
      const list = await fetchPriorities();
      if (list.length > 0) this.priorityConfigs = list;
    } catch (e: any) {
      logStoreLoadError('Error al cargar prioridades:', e);
    }
  };

  handleSavePriorityConfig = async (p: PriorityConfig): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('modificar niveles de prioridad')) return;
    if (!p.name.trim()) {
      appSession.showNotification('El nombre del nivel de prioridad es obligatorio.', 'warning', 'Campo Requerido');
      return;
    }
    this.savingPriorityLevel = p.level;
    try {
      const updated = await updatePriorityConfig(p.level, {
        name: p.name.trim(),
        color_hex: p.color_hex,
      });
      this.priorityConfigs = this.priorityConfigs.map((item) =>
        item.level === updated.level ? updated : item
      );
      appSession.showNotification(`Prioridad "${updated.name}" actualizada.`, 'success', 'Prioridad Guardada');
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al guardar prioridad');
    } finally {
      this.savingPriorityLevel = null;
    }
  };

  loadDashboardSettingsData = async (): Promise<void> => {
    const startGen = appSession.sessionGeneration;
    try {
      const settings = await fetchDashboardSettings();
      if (appSession.sessionGeneration !== startGen) return;
      this.dashboardTopLimit = settings.default_top_limit || 10;
      this.dashboardSettingsLoadedGen = startGen;
    } catch (e: any) {
      logStoreLoadError('Error al cargar dashboard_settings:', e);
    }
  };

  ensureDashboardSettingsLoaded = async (): Promise<void> => {
    const gen = appSession.sessionGeneration;
    if (this.dashboardSettingsLoadedGen === gen) return;
    if (this.dashboardSettingsInFlight) return this.dashboardSettingsInFlight;
    this.dashboardSettingsInFlight = this.loadDashboardSettingsData().finally(() => {
      this.dashboardSettingsInFlight = null;
    });
    return this.dashboardSettingsInFlight;
  };

  ensureWarrantyRulesLoaded = async (): Promise<void> => {
    if (
      !appSession.canViewGovernance &&
      !appSession.canViewDashWarranties &&
      !appSession.canViewDashRecurrence
    ) {
      return;
    }
    const gen = appSession.sessionGeneration;
    if (this.warrantyRulesLoadedGen === gen && this.warrantyRulesConfig !== null) return;
    if (this.warrantyRulesInFlight) return this.warrantyRulesInFlight;
    this.warrantyRulesInFlight = this.loadWarrantyRulesConfig().finally(() => {
      this.warrantyRulesInFlight = null;
    });
    return this.warrantyRulesInFlight;
  };

  ensureGovernanceLoaded = async (): Promise<void> => {
    if (!appSession.canViewGovernance) return;
    const gen = appSession.sessionGeneration;
    if (this.governanceLoadedGen === gen) return;
    if (this.governanceInFlight) return this.governanceInFlight;
    this.governanceInFlight = Promise.allSettled([
      this.loadTargetFields(),
      this.loadJirehBaseMappings(),
      this.loadJirehMappings(),
      this.loadStatusMappings(),
      this.loadJirehColonias(),
      this.ensureWarrantyRulesLoaded(),
      this.ensureDashboardSettingsLoaded(),
      this.ensureBrandLogosLoaded(),
    ])
      .then(() => {
        if (appSession.sessionGeneration === gen) {
          this.governanceLoadedGen = gen;
        }
      })
      .finally(() => {
        this.governanceInFlight = null;
      });
    return this.governanceInFlight;
  };

  handleUpdateDashboardTopLimit = async (newLimit: number): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('modificar el límite global de rankings del Dashboard')) return;
    this.dashboardTopLimit = newLimit;
    try {
      await updateDashboardSettings({ default_top_limit: newLimit });
      appSession.showNotification(`Límite de Tops configurado a Top ${newLimit}.`, 'success', 'Configuración Dashboard');
      emitDomainEvent('dashboard:reload');
    } catch (e: any) {
      appSession.showNotification(e.message, 'error', 'Error al guardar límite de tops');
    }
  };

  loadWarrantyRulesConfig = async (): Promise<void> => {
    if (!appSession.canViewGovernance && !appSession.canViewDashWarranties && !appSession.canViewDashRecurrence) {
      return;
    }
    const startGen = appSession.sessionGeneration;
    this.warrantyRulesLoading = true;
    try {
      const cfg = await fetchWarrantyRulesConfig();
      if (appSession.sessionGeneration !== startGen) return;
      this.warrantyRulesConfig = cfg;
      this.policyDefaultDays = cfg.policy.default_warranty_days;
      this.policyAnchorExecution = cfg.policy.use_execution_date_anchor;
      this.warrantyRulesLoadedGen = startGen;
    } catch (e: any) {
      logStoreLoadError('Error al cargar reglas de garantía:', e);
    } finally {
      this.warrantyRulesLoading = false;
    }
  };

  resetWarrantyRuleForm = (): void => {
    this.editingWarrantyRuleId = null;
    this.ruleFromCategory = 'REPARACION';
    this.ruleToCategory = 'REPARACION';
    this.ruleUseGlobalDays = true;
    this.ruleCustomDays = this.policyDefaultDays || 30;
    this.ruleRequireExecuted = true;
    this.rulePriorityOrder = Math.max(10, ((this.warrantyRulesConfig?.rules?.length || 0) + 1) * 10);
    this.ruleIsActive = true;
    this.ruleNotes = '';
  };

  handleEditWarrantyRule = (rule: WarrantySchemeRule): void => {
    if (!appSession.ensureCanManageGovernance('editar esquemas de garantía')) return;
    this.editingWarrantyRuleId = rule.id;
    this.ruleFromCategory = rule.from_category_code;
    this.ruleToCategory = rule.to_category_code;
    this.ruleUseGlobalDays = rule.custom_max_days === null;
    this.ruleCustomDays = rule.custom_max_days ?? this.policyDefaultDays;
    this.ruleRequireExecuted = rule.require_executed_previous;
    this.rulePriorityOrder = rule.priority_order;
    this.ruleIsActive = rule.is_active;
    this.ruleNotes = rule.notes || '';
  };

  handleSaveWarrantyPolicy = async (): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('modificar la política global de garantías')) return;
    const cleanDays = Math.max(1, Math.min(365, Math.round(Number(this.policyDefaultDays) || 30)));
    this.savingWarrantyPolicy = true;
    try {
      const cfg = await updateWarrantyPolicy({
        default_warranty_days: cleanDays,
        use_execution_date_anchor: this.policyAnchorExecution,
      });
      this.warrantyRulesConfig = cfg;
      this.policyDefaultDays = cfg.policy.default_warranty_days;
      this.policyAnchorExecution = cfg.policy.use_execution_date_anchor;
      appSession.showNotification(
        `Período base actualizado a ${cleanDays} días (${this.policyAnchorExecution ? 'desde ejecución de OT previa' : 'desde registro de OT previa'}).`,
        'success',
        'Política de Garantías Guardada'
      );
      emitDomainEvent('catalogs:warrantyRulesChanged');
    } catch (e: any) {
      appSession.showNotification(
        e?.message || 'Error al guardar política global de garantías',
        'error',
        'Error'
      );
    } finally {
      this.savingWarrantyPolicy = false;
    }
  };

  findDuplicateWarrantyRule(
    fromCode: string,
    toCode: string,
    excludeId: string | null = null
  ): WarrantySchemeRule | undefined {
    const cleanFrom = fromCode.trim().toUpperCase();
    const cleanTo = toCode.trim().toUpperCase();
    if (!cleanFrom || !cleanTo) return undefined;
    return this.warrantyRulesConfig?.rules?.find(
      (r) =>
        r.from_category_code.toUpperCase() === cleanFrom &&
        r.to_category_code.toUpperCase() === cleanTo &&
        r.id !== excludeId
    );
  }

  handleSaveWarrantyRule = async (e: SubmitEvent): Promise<void> => {
    e.preventDefault();
    if (!appSession.ensureCanManageGovernance('guardar esquemas de garantía')) return;
    if (!this.ruleFromCategory || !this.ruleToCategory) {
      appSession.showNotification(
        'Selecciona la categoría previa y posterior JANTRAR.',
        'warning',
        'Campos requeridos'
      );
      return;
    }
    const existingRule = this.findDuplicateWarrantyRule(
      this.ruleFromCategory,
      this.ruleToCategory,
      this.editingWarrantyRuleId
    );
    if (existingRule) {
      appSession.showNotification(
        `El esquema "${existingRule.from_category_label} → ${existingRule.to_category_label}" ya existe (Prioridad #${existingRule.priority_order}). No se realizó ningún cambio.`,
        'warning',
        'Esquema Ya Existe',
        6500
      );
      return;
    }
    this.savingWarrantyRule = true;
    try {
      const payload = {
        from_category_code: this.ruleFromCategory,
        to_category_code: this.ruleToCategory,
        custom_max_days: this.ruleUseGlobalDays
          ? null
          : Math.max(0, Math.min(365, Math.round(Number(this.ruleCustomDays) || 0))),
        require_executed_previous: this.ruleRequireExecuted,
        priority_order: Math.max(1, Math.min(9999, Math.round(Number(this.rulePriorityOrder) || 50))),
        is_active: this.ruleIsActive,
        notes: this.ruleNotes.trim() || null,
      };
      const cfg = this.editingWarrantyRuleId
        ? await updateWarrantySchemeRule(this.editingWarrantyRuleId, payload)
        : await createWarrantySchemeRule(payload);
      this.warrantyRulesConfig = cfg;
      this.resetWarrantyRuleForm();
      appSession.showNotification('Esquema de garantía guardado correctamente.', 'success', 'Regla Guardada');
      emitDomainEvent('catalogs:warrantyRulesChanged');
    } catch (err: any) {
      if (err?.status === 409) {
        appSession.showNotification(
          err?.message || 'Ya existe un esquema para ese flujo. No se realizó ningún cambio.',
          'warning',
          'Esquema Ya Existe',
          6500
        );
        void this.loadWarrantyRulesConfig();
      } else {
        appSession.showNotification(err?.message || 'No se pudo guardar el esquema de garantía', 'error', 'Error');
      }
    } finally {
      this.savingWarrantyRule = false;
    }
  };

  handleToggleWarrantyRuleActive = async (rule: WarrantySchemeRule): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('activar o desactivar esquemas de garantía')) return;
    try {
      const cfg = await updateWarrantySchemeRule(rule.id, {
        from_category_code: rule.from_category_code,
        to_category_code: rule.to_category_code,
        custom_max_days: rule.custom_max_days,
        require_executed_previous: rule.require_executed_previous,
        priority_order: rule.priority_order,
        is_active: !rule.is_active,
        notes: rule.notes,
      });
      this.warrantyRulesConfig = cfg;
      emitDomainEvent('catalogs:warrantyRulesChanged');
    } catch (err: any) {
      appSession.showNotification(err?.message || 'Error actualizando estado de la regla', 'error', 'Error');
    }
  };

  handleDeleteWarrantyRule = (rule: WarrantySchemeRule): void => {
    if (!appSession.ensureCanManageGovernance('eliminar esquemas de garantía')) return;
    appSession.requestDeleteConfirmation(
      '¿Eliminar esquema de garantía?',
      `Se eliminará la regla "${rule.from_category_label} → ${rule.to_category_label}". Puedes volver a crearla cuando lo necesites.`,
      async () => {
        try {
          const cfg = await deleteWarrantySchemeRule(rule.id);
          this.warrantyRulesConfig = cfg;
          if (this.editingWarrantyRuleId === rule.id) this.resetWarrantyRuleForm();
          appSession.showNotification('Esquema de garantía eliminado.', 'info', 'Regla Eliminada');
          emitDomainEvent('catalogs:warrantyRulesChanged');
        } catch (err: any) {
          appSession.showNotification(err?.message || 'No se pudo eliminar la regla', 'error', 'Error');
        }
      }
    );
  };

  loadBrandLogos = async (): Promise<void> => {
    if (!appSession.canViewGovernance && !appSession.canManageGovernance) return;
    const gen = appSession.sessionGeneration;
    this.brandLogosLoading = true;
    try {
      const gallery = await fetchBrandLogos();
      if (appSession.sessionGeneration !== gen) return;
      this.brandLogosGallery = gallery;
      this.brandLogosLoadedGen = gen;
      appSession.applyActiveBranding(gallery.active_branding);
    } catch (e: any) {
      logStoreLoadError('Error cargando galería de logos de marca:', e);
    } finally {
      this.brandLogosLoading = false;
    }
  };

  ensureBrandLogosLoaded = async (): Promise<void> => {
    if (!appSession.canViewGovernance && !appSession.canManageGovernance) return;
    const gen = appSession.sessionGeneration;
    if (this.brandLogosLoadedGen === gen && this.brandLogosGallery !== null) return;
    if (this.brandLogosInFlight) return this.brandLogosInFlight;
    this.brandLogosInFlight = this.loadBrandLogos().finally(() => {
      this.brandLogosInFlight = null;
    });
    return this.brandLogosInFlight;
  };

  handleUploadBrandLogo = async (payload: {
    name: string;
    activateNow: boolean;
    file: File;
    icon192Blob?: Blob | null;
    iconMaskable512Blob?: Blob | null;
  }): Promise<boolean> => {
    if (!appSession.ensureCanManageGovernance('subir un logo personalizado para ORDEXA')) {
      return false;
    }
    const gen = appSession.sessionGeneration;
    this.isUploadingBrandLogo = true;
    try {
      const gallery = await uploadBrandLogo(payload);
      if (appSession.sessionGeneration !== gen) return false;
      this.brandLogosGallery = gallery;
      this.brandLogosLoadedGen = gen;
      appSession.applyActiveBranding(gallery.active_branding);
      appSession.showNotification(
        payload.activateNow
          ? `El logo "${payload.name.trim()}" fue guardado y activado en esquina, pestaña y PWA.`
          : `El logo "${payload.name.trim()}" se guardó en la galería.`,
        'success',
        payload.activateNow ? 'Logo Activado' : 'Logo Guardado'
      );
      return true;
    } catch (err: any) {
      appSession.showNotification(err?.message || 'No se pudo subir el logo.', 'error', 'Error');
      return false;
    } finally {
      this.isUploadingBrandLogo = false;
    }
  };

  handleActivateBrandLogo = async (logo: BrandLogoSummary): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('activar un logo personalizado')) return;
    const gen = appSession.sessionGeneration;
    this.brandLogoActionId = logo.id;
    try {
      const gallery = await activateBrandLogo(logo.id);
      if (appSession.sessionGeneration !== gen) return;
      this.brandLogosGallery = gallery;
      this.brandLogosLoadedGen = gen;
      appSession.applyActiveBranding(gallery.active_branding);
      appSession.showNotification(
        `"${logo.name}" ahora es el logo activo en la esquina, pestaña del navegador y PWA.`,
        'success',
        'Logo Activo Actualizado'
      );
    } catch (err: any) {
      appSession.showNotification(err?.message || 'No se pudo activar el logo.', 'error', 'Error');
    } finally {
      this.brandLogoActionId = null;
    }
  };

  handleDeactivateBrandLogos = async (): Promise<void> => {
    if (!appSession.ensureCanManageGovernance('restaurar el logo predeterminado de ORDEXA')) return;
    const gen = appSession.sessionGeneration;
    this.brandLogoActionId = 'default';
    try {
      const gallery = await deactivateBrandLogos();
      if (appSession.sessionGeneration !== gen) return;
      this.brandLogosGallery = gallery;
      this.brandLogosLoadedGen = gen;
      appSession.applyActiveBranding(gallery.active_branding);
      appSession.showNotification(
        'Se restauró el icono oficial predeterminado de ORDEXA en esquina, pestaña y PWA.',
        'info',
        'Logo Predeterminado Restaurado'
      );
    } catch (err: any) {
      appSession.showNotification(
        err?.message || 'No se pudo restaurar el logo predeterminado.',
        'error',
        'Error'
      );
    } finally {
      this.brandLogoActionId = null;
    }
  };

  handleDeleteBrandLogo = (logo: BrandLogoSummary): void => {
    if (!appSession.ensureCanManageGovernance('eliminar un logo personalizado')) return;
    const gen = appSession.sessionGeneration;
    appSession.requestDeleteConfirmation(
      '¿Eliminar logo de marca?',
      `Se eliminará "${logo.name}" de la galería.${
        logo.is_active
          ? ' Como estaba activo, la aplicación regresará automáticamente al icono predeterminado de ORDEXA.'
          : ''
      }`,
      async () => {
        this.brandLogoActionId = logo.id;
        try {
          const gallery = await deleteBrandLogo(logo.id);
          if (appSession.sessionGeneration !== gen) return;
          this.brandLogosGallery = gallery;
          this.brandLogosLoadedGen = gen;
          appSession.applyActiveBranding(gallery.active_branding);
          appSession.showNotification(
            `Logo "${logo.name}" eliminado de la galería.`,
            'info',
            'Logo Eliminado'
          );
        } catch (err: any) {
          appSession.showNotification(
            err?.message || 'No se pudo eliminar el logo.',
            'error',
            'Error'
          );
        } finally {
          this.brandLogoActionId = null;
        }
      }
    );
  };
}

export const catalogsStore = new CatalogsStore();
