export interface HealthResponse {
  status: 'healthy' | 'degraded';
  service: string;
  version: string;
  database: {
    connected: boolean;
    message: string;
  };
}

export interface Base {
  id: string;
  code: string;
  name: string;
  is_active: boolean;
  sectors_count?: number;
  orders_count?: number;
  technicians_count?: number;
  mappings_count?: number;
  created_at: string;
}

export interface CreateBaseRequest {
  code: string;
  name: string;
}

export interface UpdateBaseRequest {
  code: string;
  name: string;
  is_active?: boolean;
}

export interface JirehBaseMappingView {
  jireh_branch_name: string;
  orders_count: number;
  mapping_id?: string | null;
  base_id?: string | null;
  base_name?: string | null;
  base_code?: string | null;
  source_systems?: string | null;
  source_system?: string | null;
}

export interface SaveJirehBaseMappingRequest {
  source_system?: string;
  jireh_branch_name: string;
  base_id: string;
}

export interface MctTrackingStatus {
  id: string;
  code: string;
  name: string;
  color_hex: string;
  is_final: boolean;
  sort_order: number;
  target_tab?: 'ABIERTA' | 'EN_EJECUCION' | 'EJECUTADA' | 'ANULADA';
  orders_count?: number;
  created_at: string;
}

export interface CreateMctStatusPayload {
  code?: string;
  name: string;
  color_hex?: string;
  is_final?: boolean;
  sort_order?: number;
  target_tab?: 'ABIERTA' | 'EN_EJECUCION' | 'EJECUTADA' | 'ANULADA';
}

export interface UpdateMctStatusPayload {
  name: string;
  color_hex: string;
  is_final: boolean;
  sort_order: number;
  target_tab?: 'ABIERTA' | 'EN_EJECUCION' | 'EJECUTADA' | 'ANULADA';
}

export interface JantrarOrderStatus {
  id: string;
  code: string;
  name: string;
  color_hex: string;
  target_tab: 'ABIERTA' | 'EJECUTADA' | 'ANULADA';
  description?: string | null;
  is_system: boolean;
  sort_order: number;
  created_at: string;
  updated_at: string;
  mapped_external_statuses_count?: number;
  orders_count?: number;
}

export interface CreateJantrarOrderStatusRequest {
  code?: string;
  name: string;
  color_hex?: string;
  target_tab: 'ABIERTA' | 'EJECUTADA' | 'ANULADA';
  description?: string;
  sort_order?: number;
}

export interface UpdateJantrarOrderStatusRequest {
  name: string;
  color_hex?: string;
  target_tab?: 'ABIERTA' | 'EJECUTADA' | 'ANULADA';
  description?: string;
  sort_order?: number;
}

export interface ExternalStatusMappingView {
  id?: string | null;
  source_system: string;
  external_status_name: string;
  orders_count: number;
  operational_category?: 'ABIERTA' | 'EJECUTADA' | 'ANULADA' | null;
  jantrar_status_id?: string | null;
  jantrar_status_name?: string | null;
  jantrar_status_code?: string | null;
  jantrar_status_color?: string | null;
  target_tab?: 'ABIERTA' | 'EJECUTADA' | 'ANULADA' | null;
}

export interface SaveExternalStatusMappingRequest {
  source_system: string;
  external_status_name: string;
  jantrar_status_id?: string | null;
  operational_category?: 'ABIERTA' | 'EJECUTADA' | 'ANULADA' | string | null;
}

export interface OrderTypeConfig {
  id: string;
  name: string;
  is_ense_applicable: boolean;
  operation_category?: string | null;
  unified_type_name?: string | null;
  description: string | null;
  created_at: string;
  updated_at: string;
  source_systems?: string | null;
  orders_count?: number;
}

export interface OperationSubcategory {
  id: string;
  code: string;
  name: string;
  color: string;
  description?: string | null;
  created_at?: string;
  updated_at?: string;
  linked_types_count?: number;
}

export interface OrderCategorySummary {
  category: string;
  total: number;
  programadas: number;
  pendientes: number;
  finalizadas: number;
  anuladas: number;
}

export interface TopNeighborhoodRepair {
  colonia: string;
  base_name: string;
  base_code: string;
  total: number;
  pendientes: number;
  programadas: number;
  finalizadas: number;
}

export interface TopOldestOrder {
  id: string;
  customer_code: string;
  sequential: string | null;
  customer_name: string | null;
  order_type: string;
  operation_category: string | null;
  colonia: string | null;
  sector: string | null;
  base_name: string;
  origin_registered_at: string | null;
  scheduled_date: string | null;
  scheduled_technician_name: string | null;
  mct_status_code: string | null;
  mct_status_name: string | null;
  antiquity_days: number;
}

export interface TopSubcategoryType {
  order_type: string;
  operation_category: string;
  total: number;
  pendientes: number;
  programadas: number;
  finalizadas: number;
  anuladas: number;
}

export interface DashboardDrilldownOrder {
  id: string;
  internal_number: number;
  customer_code: string;
  sequential: string | null;
  customer_name: string | null;
  order_type: string;
  operation_category: string | null;
  colonia: string | null;
  sector: string | null;
  base_name: string;
  origin_registered_at: string | null;
  created_at: string;
  scheduled_date: string | null;
  scheduled_technician_id: string | null;
  scheduled_technician_name: string | null;
  jireh_official_tech: string | null;
  source_system: string | null;
  mct_status_code: string | null;
  mct_status_name: string | null;
  jireh_official_status: string | null;
  operational_category: 'ABIERTA' | 'EJECUTADA' | 'ANULADA' | string | null;
  priority_level: number;
  version: number;
  antiquity_days: number;
}

export interface DashboardSettings {
  id: string;
  default_top_limit: number;
  created_at: string;
  updated_at: string;
}

export interface UpdateDashboardSettingsRequest {
  default_top_limit: number;
}

export interface DashboardStatusItem {
  id: string;
  code: string;
  name: string;
  color_hex: string;
  target_tab: string;
  sort_order: number;
  count: number;
  percentage: number;
}

export interface DashboardGeneralStats {
  total_ense: number;
  statuses: DashboardStatusItem[];
  unmapped_count: number;
}

export interface DashboardCategoryItem {
  id: string | null;
  code: string;
  name: string;
  color: string;
  description?: string | null;
  total: number;
  pendientes: number;
  programadas: number;
  finalizadas: number;
  anuladas: number;
  percentage: number;
  top_types: TopSubcategoryType[];
}

export interface DashboardCategoriesStats {
  total_ense: number;
  categories: DashboardCategoryItem[];
  unclassified_category: DashboardCategoryItem | null;
}

export interface ZoneMetricItem {
  zone_name: string;
  base_name: string;
  base_code: string;
  linked_sector_name?: string | null;
  total: number;
  pendientes: number;
  programadas: number;
  finalizadas: number;
  anuladas: number;
  instalaciones: number;
  reparaciones: number;
  retiros: number;
  adiciones: number;
  garantias: number;
  traslados: number;
  otras: number;
}

export interface BaseZonesBreakdown {
  base_id: string;
  base_name: string;
  base_code: string;
  total: number;
  pendientes: number;
  programadas: number;
  finalizadas: number;
  anuladas: number;
  distinct_zones_count: number;
  total_instalaciones: number;
  total_reparaciones: number;
  total_retiros: number;
  total_otros: number;
  top_installations: ZoneMetricItem[];
  top_repairs: ZoneMetricItem[];
  top_all_zones: ZoneMetricItem[];
}

export interface DashboardZonesStatsResponse {
  total_ense: number;
  zone_mode: 'colonia' | 'sector' | string;
  status_scope: 'ALL' | 'OPEN' | 'EXECUTED' | string;
  limit: number;
  bases: BaseZonesBreakdown[];
}

export interface TechnicianDayCell {
  date: string;
  day: number;
  executed_count: number;
  counted_executed_count?: number;
  route_total_count: number;
  counted_route_count?: number;
  exempt_count?: number;
  unassigned_route_count: number;
  rescheduled_count: number;
  active_or_other_count: number;
  effectiveness_pct: number;
  day_role_code?: string | null;
  day_role_name?: string | null;
  contract_limit?: number | null;
  effective_target?: number | null;
  can_justify_shortage: boolean;
  shortage_justified: boolean;
  shortage_justification_note?: string | null;
  quota_compliance_pct?: number | null;
}

export interface ContractorProductivitySummary {
  contractor_id: string | null;
  contractor_name: string;
  active_technicians_count: number;
  total_executed: number;
  total_counted_executed: number;
  total_route: number;
  total_counted_route: number;
  total_exempt_warranties: number;
  total_rejected_warranties: number;
  effectiveness_pct: number;
}

export interface TechnicianMonthlyRow {
  technician_id: string;
  code: string;
  full_name: string;
  contractor_id?: string | null;
  contractor_name: string;
  base_name: string;
  is_active?: boolean;
  allow_mixed_categories: boolean;
  total_executed: number;
  total_counted_executed: number;
  total_route: number;
  total_counted_route: number;
  total_exempt_warranties: number;
  total_rejected_warranties: number;
  total_unassigned_route: number;
  total_rescheduled: number;
  total_active_or_other: number;
  effectiveness_pct: number;
  active_days_count: number;
  avg_executed_per_active_day: number;
  total_contract_target: number;
  total_effective_target: number;
  quota_compliance_pct?: number | null;
  under_quota_days_count: number;
  justified_shortage_days_count: number;
  daily_breakdown: TechnicianDayCell[];
}

export interface DailyAggregateBar {
  date: string;
  day: number;
  executed_count: number;
  route_total_count: number;
  unassigned_route_count: number;
  rescheduled_count: number;
}

export interface DashboardTechniciansProductivityResponse {
  month: string;
  date_from: string;
  date_to: string;
  days_in_month: string[];
  total_executed: number;
  total_counted_executed: number;
  total_route: number;
  total_counted_route: number;
  total_exempt_warranties: number;
  total_unassigned_route: number;
  total_rescheduled: number;
  global_effectiveness_pct: number;
  active_technicians_count: number;
  daily_totals: DailyAggregateBar[];
  contractor_totals: ContractorProductivitySummary[];
  technicians: TechnicianMonthlyRow[];
}

export interface TechnicianDayOrderDetail {
  work_order_id: string;
  route_history_id: string | null;
  customer_code: string;
  sequential: string | null;
  customer_name: string | null;
  order_type: string;
  operation_category: string | null;
  colonia: string | null;
  sector: string | null;
  base_name: string;
  route_date: string;
  day_status: 'EJECUTADA' | 'NO_CONCRETADA_RUTA' | 'REPROGRAMADA' | 'ANULADA' | 'ASIGNADA_ABIERTA' | string;
  mct_label: string | null;
  mct_color: string | null;
  notes: string | null;
  jireh_official_status: string | null;
  jireh_completed_at: string | null;
  scheduled_date: string | null;
  can_discard_from_route: boolean;
  counts_toward_quota?: boolean;
  quota_exempt_reason?: string | null;
}

export interface DashboardQueryParams {
  bases?: string[];
  baseMode?: 'include' | 'exclude';
  base?: string;
  limit?: number;
  category?: string;
  date_from?: string;
  date_to?: string;
  month?: string;
}

export interface RecurrenceCategoryOption {
  code: string;
  name: string;
  color: string;
  count: number;
}

export interface RecurrenceTransitionSummary {
  from_category: string;
  from_label: string;
  from_color: string;
  to_category: string;
  to_label: string;
  to_color: string;
  total_cases: number;
  early_cases: number;
  avg_days: number;
  min_days: number;
  max_days: number;
  is_addition_to_repair: boolean;
}

export type WarrantyAuditStatus =
  | 'SIN_REVISAR'
  | 'CONFIRMADA'
  | 'NO_APLICA'
  | 'GARANTIA_OCULTA'
  | 'DESCARTADA_SOSPECHA';

export interface WarrantyAuditUpdateResult {
  id: string;
  warranty_audit_status: WarrantyAuditStatus | string;
  warranty_audit_notes: string | null;
  warranty_audited_at: string | null;
  counts_toward_quota: boolean;
  quota_exempt_reason: string | null;
  version: number;
}

export interface WarrantyPolicySettings {
  id: string;
  default_warranty_days: number;
  use_execution_date_anchor: boolean;
  created_at: string;
  updated_at: string;
}

export interface WarrantySchemeRule {
  id: string;
  from_category_code: string;
  to_category_code: string;
  from_category_label: string;
  from_category_color: string;
  to_category_label: string;
  to_category_color: string;
  custom_max_days: number | null;
  effective_max_days: number;
  require_executed_previous: boolean;
  priority_order: number;
  is_active: boolean;
  notes: string | null;
  created_at: string;
  updated_at: string;
}

export interface WarrantyRulesConfigResponse {
  policy: WarrantyPolicySettings;
  rules: WarrantySchemeRule[];
}

export interface UpdateWarrantyPolicyRequest {
  default_warranty_days: number;
  use_execution_date_anchor: boolean;
}

export interface SaveWarrantySchemeRuleRequest {
  from_category_code: string;
  to_category_code: string;
  custom_max_days: number | null;
  require_executed_previous: boolean;
  priority_order: number;
  is_active: boolean;
  notes?: string | null;
}

export interface WarrantyPolicySummary {
  default_warranty_days: number;
  use_execution_date_anchor: boolean;
  active_rules_count: number;
  effective_lookback_days: number;
}

export interface WarrantyAuditSummary {
  catalog_warranties_total: number;
  catalog_confirmed_count: number;
  catalog_pending_count: number;
  rejected_no_aplica_count: number;
  hidden_warranties_count: number;
  hidden_suspects_count: number;
  hidden_dismissed_count: number;
  net_real_warranties: number;
  net_confirmed_warranties: number;
}

export interface WarrantyAuditOrderItem {
  id: string;
  version: number;
  customer_code: string;
  customer_name: string | null;
  sequential: string | null;
  order_type: string;
  category_code: string;
  category_label: string;
  category_color: string;
  order_date: string;
  completed_at: string | null;
  resolved_tab: string;
  status_label: string;
  base_name: string;
  tech_name: string | null;
  contractor_name: string | null;
  is_catalog_warranty: boolean;
  is_hidden_warranty_suspect: boolean;
  suspect_reason: string | null;
  matched_rule_label: string | null;
  in_selected_period: boolean;
  period_relation: 'IN_PERIOD' | 'PREV_REFERENCE' | 'POST_CONTINUATION' | string;
  previous_order_id: string | null;
  previous_category_label: string | null;
  days_since_previous: number | null;
  warranty_audit_status: WarrantyAuditStatus | string;
  warranty_audit_notes: string | null;
  warranty_audited_at: string | null;
  counts_toward_quota: boolean;
  notes_summary: string | null;
}

export interface WarrantyAuditCustomerCase {
  customer_code: string;
  customer_name: string;
  base_name: string;
  total_case_orders: number;
  auditable_orders_count: number;
  pending_count: number;
  confirmed_count: number;
  hidden_confirmed_count: number;
  rejected_count: number;
  overall_status: 'PENDIENTE' | 'GARANTIA' | 'NO_APLICA' | 'MIXTO' | string;
  primary_rule_summary: string | null;
  latest_notes_preview: string | null;
  min_gap_days: number | null;
  latest_order_date: string;
  oldest_order_date: string;
  orders: RecurrenceOrderBrief[];
}

export interface WarrantyActorImpact {
  actor_id: string | null;
  actor_name: string;
  secondary_label: string | null;
  total_active_orders: number;
  regular_orders: number;
  rejected_warranties_added: number;
  computable_orders: number;
  confirmed_warranties: number;
  pending_catalog_warranties: number;
  hidden_warranties_deducted: number;
  net_real_warranties: number;
  hidden_suspects_pending: number;
}

export interface WarrantyAuditDashboardPayload {
  policy: WarrantyPolicySummary;
  summary: WarrantyAuditSummary;
  items: WarrantyAuditOrderItem[];
  customer_cases: WarrantyAuditCustomerCase[];
  contractor_impacts: WarrantyActorImpact[];
  tech_impacts: WarrantyActorImpact[];
}

export interface RecurrenceOrderBrief {
  id: string;
  sequential: string | null;
  order_type: string;
  category_code: string;
  category_label: string;
  category_color: string;
  order_date: string;
  origin_registered_at: string | null;
  completed_at: string | null;
  resolved_tab: string;
  status_label: string;
  source_system: string | null;
  base_name: string;
  sector_name: string | null;
  colonia: string | null;
  tech_name: string | null;
  contractor_name: string | null;
  notes_summary: string | null;
  days_since_previous: number | null;
  previous_order_id: string | null;
  previous_category_label: string | null;
  anchor_mode: 'POST_CIERRE' | 'DESDE_REGISTRO' | string | null;
  matched_rule_label: string | null;
  matched_rule_max_days: number | null;
  is_early_post_addition: boolean;
  in_selected_period: boolean;
  period_relation: 'IN_PERIOD' | 'PREV_REFERENCE' | 'POST_CONTINUATION' | string;
  counts_toward_quota: boolean;
  warranty_audit_status: WarrantyAuditStatus | string;
  warranty_audit_notes: string | null;
  is_catalog_warranty: boolean;
  is_hidden_warranty_suspect: boolean;
  version: number;
}

export interface RecurrenceTransitionPair {
  customer_code: string;
  customer_name: string;
  base_name: string;
  days_between: number;
  anchor_mode: 'POST_CIERRE' | 'DESDE_REGISTRO' | string;
  is_early: boolean;
  is_early_post_addition: boolean;
  same_technician: boolean;
  from_order: RecurrenceOrderBrief;
  to_order: RecurrenceOrderBrief;
}

export interface RecurrenceCustomerGroup {
  customer_code: string;
  customer_name: string;
  base_name: string;
  total_orders: number;
  matching_transitions_count: number;
  min_gap_days: number;
  latest_order_date: string;
  oldest_order_date: string;
  categories_sequence: string[];
  has_early_recurrence: boolean;
  has_early_post_addition: boolean;
  orders: RecurrenceOrderBrief[];
}

export interface DashboardCustomerRecurrenceResponse {
  include_canceled: boolean;
  early_addition_only: boolean;
  early_addition_days: number;
  total_multi_customers: number;
  total_multi_orders: number;
  total_transitions: number;
  early_transitions_count: number;
  early_addition_cases_count: number;
  category_options: RecurrenceCategoryOption[];
  transitions_summary: RecurrenceTransitionSummary[];
  transitions: RecurrenceTransitionPair[];
  customers: RecurrenceCustomerGroup[];
  warranty_audit: WarrantyAuditDashboardPayload;
}

export interface ContractorCategoryLimit {
  id: string;
  contractor_id: string;
  category_code: string;
  category_name?: string | null;
  daily_max_orders: number;
}

export interface ContractorCategoryLimitInput {
  category_code: string;
  daily_max_orders: number;
}

export interface ContractorQuotaGroup {
  id: string;
  contractor_id: string;
  code: string;
  name: string;
  daily_max_orders: number;
  category_codes: string[];
  is_catch_all: boolean;
  sort_order: number;
}

export interface ContractorQuotaGroupInput {
  code?: string;
  name: string;
  daily_max_orders: number;
  category_codes: string[];
  is_catch_all: boolean;
  sort_order?: number;
}

export interface TechnicianCategoryCount {
  category_code: string;
  category_name: string;
  count: number;
  daily_max_orders?: number | null;
}

export interface PriorOpenOrderHint {
  id: string;
  customer_code: string;
  sequential: string | null;
  customer_name: string | null;
  order_type: string;
  scheduled_date: string | null;
}

export interface TechnicianDailyAvailability {
  technician_id: string;
  full_name: string;
  code: string | null;
  base_id: string | null;
  base_name: string;
  contractor_id: string | null;
  contractor_name: string | null;
  allow_mixed_categories: boolean;
  allow_mct_exceptions: boolean;
  warranty_category_codes?: string[];
  default_category_code?: string | null;
  work_date: string;
  assigned_category_code?: string | null;
  assigned_category_name?: string | null;
  role_source: 'AUTO_FIRST_ORDER' | 'MCT_MANUAL' | 'FREE' | string;
  contract_daily_limit?: number | null;
  current_assigned_count: number;
  exempt_assigned_count?: number;
  current_executed_count: number;
  can_change_role_manually: boolean;
  category_limits: ContractorCategoryLimit[];
  quota_groups?: ContractorQuotaGroup[];
  category_counts: TechnicianCategoryCount[];
  prior_open_orders_count?: number;
  oldest_prior_open_date?: string | null;
  prior_open_sample?: PriorOpenOrderHint[];
}

export type TechnicianCrewRole = 'LIDER' | 'AUXILIAR';

export interface Technician {
  id: string;
  code: string | null;
  full_name: string;
  base_id: string | null;
  base_name: string | null;
  contractor_id: string | null;
  contractor_name: string | null;
  phone: string | null;
  is_active: boolean;
  crew_role?: TechnicianCrewRole;
  default_category_code?: string | null;
  status_note?: string | null;
  status_changed_at?: string | null;
  status_changed_by_name?: string | null;
  active_orders_count: number;
  scheduled_active_orders_count?: number;
  completed_orders_count: number;
  total_orders_count: number;
  created_at: string;
  updated_at: string;
}

export interface TechnicianOpsKpis {
  total_orders: number;
  open_orders: number;
  completed_orders: number;
  canceled_orders: number;
  completion_rate: number;
  active_technicians_count: number;
  total_technicians_count: number;
}

export interface ContractorOpsSummary {
  contractor_id: string | null;
  contractor_name: string;
  technicians_count: number;
  active_technicians_count: number;
  total_orders: number;
  open_orders: number;
  completed_orders: number;
  canceled_orders: number;
  completion_rate: number;
}

export interface TechnicianOpsCard {
  id: string;
  code: string | null;
  full_name: string;
  phone: string | null;
  is_active: boolean;
  base_id: string | null;
  base_name: string;
  base_code: string | null;
  contractor_id: string | null;
  contractor_name: string | null;
  mapped_system_names: string[];
  total_orders: number;
  open_orders: number;
  completed_orders: number;
  canceled_orders: number;
  completion_rate: number;
}

export interface TechnicianOpsRealtimeResponse {
  kpis: TechnicianOpsKpis;
  contractors: ContractorOpsSummary[];
  technicians: TechnicianOpsCard[];
}

export interface TechnicianOpsFilterParams {
  date_from?: string;
  date_to?: string;
  month?: string;
  contractor_id?: string;
  contractors?: string[];
  contractorMode?: 'include' | 'exclude';
  base_id?: string;
  bases?: string[];
  baseMode?: 'include' | 'exclude';
  filter_bases?: string[];
  filterBaseMode?: 'include' | 'exclude';
  technician_id?: string;
  technicians?: string[];
  technicianMode?: 'include' | 'exclude';
  search?: string;
  only_with_orders?: boolean;
  only_mapped?: boolean;
  date_field?: 'operational' | 'scheduled' | 'completed' | 'registered';
  carryover_open?: boolean;
}

export interface TechnicianOrdersQueryParams {
  date_from?: string;
  date_to?: string;
  month?: string;
  bases?: string[];
  baseMode?: 'include' | 'exclude';
  status_filter?: 'all' | 'open' | 'completed' | 'canceled';
  search?: string;
  date_field?: 'operational' | 'scheduled' | 'completed' | 'registered';
  carryover_open?: boolean;
  limit?: number;
  offset?: number;
}

export interface WorkOrder {
  id: string;
  internal_number: number;
  customer_code: string;
  sequential: string | null;
  customer_name: string | null;
  phone_primary: string | null;
  phone_secondary: string | null;
  identification: string | null;
  equipment_details: string | null;
  nap: string | null;
  poste: string | null;
  order_reason: string | null;
  origin_notes: string | null;
  base_id?: string | null;
  base_name: string | null;
  base_code: string | null;
  sector: string | null;
  colonia: string | null;
  sectorization?: string | null;
  address_detail: string | null;
  order_type: string;
  plan_name: string | null;
  origin_registered_at: string | null;
  origin_visit_date: string | null;
  jireh_completed_at: string | null;
  jireh_official_status: string | null;
  jireh_official_tech: string | null;
  scheduled_date: string | null;
  scheduled_technician_id: string | null;
  scheduled_technician_name: string | null;
  scheduled_technician_code: string | null;
  jireh_mapped_technician_id?: string | null;
  jireh_mapped_technician_name?: string | null;
  jireh_mapped_contractor_name?: string | null;
  mct_status_id: string | null;
  mct_status_name: string | null;
  mct_status_code: string | null;
  mct_status_color: string | null;
  priority_level: number;
  days_elapsed?: number | null;
  is_excluded_from_ense?: boolean;
  exclusion_reason?: string | null;
  excluded_at?: string | null;
  source_system?: string | null;
  counts_toward_quota?: boolean;
  quota_exempt_reason?: string | null;
  pending_outside_ense_request_id?: string | null;
  pending_outside_ense_reason?: string | null;
  pending_outside_ense_by_name?: string | null;
  pending_outside_ense_at?: string | null;
  version?: number;
  is_admin_origin_tech?: boolean;
  tech_completion_status?: 'MATCH' | 'MISMATCH' | 'UNLINKED' | 'ADMIN_ORIGIN' | 'NO_ORIGIN_TECH' | null;
  operational_category?: 'ABIERTA' | 'EJECUTADA' | 'ANULADA' | null;
  jantrar_status_name?: string | null;
  jantrar_status_color?: string | null;
  warranty_audit_status?: WarrantyAuditStatus | string;
  warranty_audit_notes?: string | null;
  warranty_audited_at?: string | null;
  created_at: string;
  updated_at: string;
}

export type OrderTab = 'pendientes' | 'programadas' | 'finalizadas' | 'anuladas' | 'todas' | 'fuera_ense';

export interface PaginatedOrders {
  total: number;
  page: number;
  limit: number;
  orders: WorkOrder[];
  count_pendientes: number;
  count_programadas: number;
  count_finalizadas: number;
  count_anuladas: number;
  count_todas?: number;
  count_fuera_ense?: number;
  count_tech_mismatch?: number;
  count_scheduled_tech_mismatch?: number;
  unlinked_bases_count?: number;
  unlinked_orders_count?: number;
  unlinked_base_names?: string[];
  unlinked_statuses_count?: number;
  unlinked_status_names?: string[];
  excluded_scope_count?: number;
  excluded_snapshot_hash?: string;
}

export interface BatchDeleteOrdersResponse {
  success: boolean;
  deleted_count: number;
}

export interface ImportSummary {
  file_name: string;
  total_rows: number;
  imported_new: number;
  updated: number;
  skipped_non_ense: number;
  errors: string[];
}

export interface BatchScheduleRequest {
  order_ids: string[];
  scheduled_date: string;
  scheduled_technician_id: string;
  notes: string;
  allow_exception?: boolean;
  exception_reason?: string;
  counts_toward_quota?: boolean;
  quota_exempt_reason?: string;
  priority_level?: number;
  expected_versions?: Record<string, number>;
}

export interface BatchScheduleResponse {
  updated_count: number;
  technician_name: string;
  scheduled_date: string;
}

export interface BatchUnassignRequest {
  order_ids: string[];
  notes?: string;
  was_in_route?: boolean;
  mct_status_id?: string | null;
  expected_versions?: Record<string, number>;
}

export interface BatchUnassignResponse {
  updated_count: number;
}

export interface WorkOrderLog {
  id: string;
  work_order_id: string;
  user_id: string | null;
  user_name?: string | null;
  user_username?: string | null;
  user_role_name?: string | null;
  action_type: string;
  title: string;
  notes: string | null;
  created_at: string;
}

export interface OrderLogsSummary {
  work_order_id: string;
  total_events: number;
  last_event_at: string | null;
  last_action_type: string | null;
  last_action_label: string | null;
}

export type SystemLogModule =
  | 'ORDENES'
  | 'IMPORTACION'
  | 'FUERA_ENSE'
  | 'MAPA'
  | 'TECNICOS'
  | 'CATALOGOS'
  | 'GOBERNANZA'
  | 'SEGURIDAD'
  | 'SESION';

export interface SystemActivityLogItem {
  id: string;
  user_id: string | null;
  actor_username: string | null;
  actor_full_name: string | null;
  actor_role_name: string | null;
  module: SystemLogModule | string;
  action_type: string;
  title: string;
  details: string | null;
  work_order_id: string | null;
  customer_code: string | null;
  order_sequential: string | null;
  base_id: string | null;
  base_name: string | null;
  source_system: string | null;
  target_label: string | null;
  created_at: string;
}

export interface SystemLogModuleCount {
  module: string;
  count: number;
}

export interface SystemLogActorOption {
  id: string;
  username: string;
  full_name: string;
  role_name: string | null;
  events_count: number;
}

export interface SystemLogsPageResponse {
  logs: SystemActivityLogItem[];
  total: number;
  page: number;
  limit: number;
  today_count: number;
  module_counts: SystemLogModuleCount[];
  actors: SystemLogActorOption[];
}

export interface AddLogRequest {
  title?: string;
  notes?: string;
  mct_status_code?: string;
  scheduled_date?: string;
  scheduled_technician_id?: string;
  clear_technician?: boolean;
  clear_date?: boolean;
  was_in_route?: boolean;
  allow_exception?: boolean;
  exception_reason?: string;
  counts_toward_quota?: boolean;
  quota_exempt_reason?: string;
  expected_version?: number;
}

export interface Company {
  id: string;
  name: string;
  is_active: boolean;
  technicians_count: number;
  allow_mixed_categories: boolean;
  allow_mct_exceptions: boolean;
  default_daily_limit?: number | null;
  warranty_category_codes?: string[];
  category_limits: ContractorCategoryLimit[];
  quota_groups?: ContractorQuotaGroup[];
  created_at: string;
}

export interface JirehTechnicianMappingView {
  jireh_tech_name: string;
  orders_count: number;
  mapping_id?: string | null;
  technician_id?: string | null;
  technician_name?: string | null;
  contractor_name?: string | null;
  base_id?: string | null;
  base_name?: string | null;
  base_code?: string | null;
  origin_base_ids?: string | null;
  origin_base_names?: string | null;
  source_systems?: string | null;
}

export interface TechnicianDependencyOrder {
  id: string;
  customer_code?: string | null;
  sequential?: string | null;
  customer_name?: string | null;
  source_system: string;
  base_name?: string | null;
  tab_bucket: string;
  resolved_tab: string;
  is_excluded_from_ense: boolean;
  jireh_official_status?: string | null;
  jireh_official_tech?: string | null;
  scheduled_date?: string | null;
  scheduled_technician_id?: string | null;
  scheduled_technician_name?: string | null;
  resolved_jireh_tech_id?: string | null;
  link_type: 'PROGRAMADO' | 'HOMOLOGADO_JIREH' | 'AMBOS' | string;
}

export interface TechnicianRouteDependency {
  id: string;
  work_order_id: string;
  customer_code?: string | null;
  sequential?: string | null;
  customer_name?: string | null;
  source_system?: string | null;
  tab_bucket: string;
  route_date: string;
  outcome: string;
  mct_label_snapshot?: string | null;
  is_valid: boolean;
  masked_scope: boolean;
}

export interface TechnicianDailyDependency {
  id: string;
  work_date: string;
  assigned_category_code?: string | null;
  role_source: string;
  adjusted_quota?: number | null;
  shortage_justified: boolean;
  shortage_justification_note?: string | null;
}

export interface TechnicianChecklistDependency {
  id: string;
  template_name_snapshot: string;
  inspection_date: string;
  result_status: string;
  score_pct: number;
  role_in_checklist: 'TITULAR' | 'AUXILIAR' | string;
}

export interface TechnicianJirehMappingDependency {
  id: string;
  jireh_tech_name: string;
  linked_orders_count: number;
}

export interface TechnicianDependenciesReport {
  technician_id: string;
  full_name: string;
  code?: string | null;
  is_active: boolean;
  crew_role: string;
  base_name?: string | null;
  can_delete: boolean;
  blocking_reasons: string[];
  scheduled_orders_count: number;
  jireh_linked_orders_count: number;
  route_history_count: number;
  daily_assignments_count: number;
  cleanable_free_daily_count: number;
  checklists_count: number;
  jireh_mappings_count: number;
  hidden_scope_orders_count: number;
  orders: TechnicianDependencyOrder[];
  route_history: TechnicianRouteDependency[];
  daily_assignments: TechnicianDailyDependency[];
  checklists: TechnicianChecklistDependency[];
  jireh_mappings: TechnicianJirehMappingDependency[];
}

export interface GovernanceDeleteTechnicianResponse {
  success: boolean;
  technician_id: string;
  full_name: string;
  unlinked_scheduled_orders: number;
  cleared_jireh_links: number;
  archived_route_events: number;
  archived_daily_assignments: number;
  removed_jireh_mappings: number;
  message: string;
}

export interface SyncTechJirehLinksResponse {
  cleared_orders_count: number;
  message: string;
}

export interface Sector {
  id: string;
  name: string;
  code?: string | null;
  base_id: string;
  base_name?: string | null;
  base_code?: string | null;
  description?: string | null;
  is_active: boolean;
  color_hex: string;
  fill_opacity: number;
  polygon_geojson?: any | null;
  colonias_count: number;
  orders_count: number;
  created_at: string;
  updated_at: string;
}

export interface CreateSectorRequest {
  name: string;
  code?: string;
  base_id: string;
  description?: string;
  color_hex?: string;
  fill_opacity?: number;
  polygon_geojson?: any | null;
  auto_assign_pins?: boolean;
}

export interface UpdateSectorRequest {
  name: string;
  code?: string;
  base_id: string;
  description?: string;
  is_active?: boolean;
  color_hex?: string;
  fill_opacity?: number;
  polygon_geojson?: any | null;
  auto_assign_pins?: boolean;
}

export interface JirehColoniaMappingView {
  colonia_name: string;
  orders_count: number;
  mapping_id?: string | null;
  sector_id?: string | null;
  sector_name?: string | null;
  sector_code?: string | null;
  base_id?: string | null;
  base_name?: string | null;
  base_code?: string | null;
  source_systems?: string | null;
}

export interface SaveJirehColoniaMappingRequest {
  colonia_name: string;
  sector_id: string;
}

export interface BatchSaveJirehColoniaMappingRequest {
  colonia_names: string[];
  sector_id: string;
}

export interface SlaThresholdSettings {
  id: string;
  green_max_days: number;
  yellow_max_days: number;
  red_min_days: number;
  enabled_tabs: string[];
  reprogram_alert_enabled: boolean;
  reprogram_alert_time: string;
  reprogram_reminder_minutes: number;
  reprogram_sound_enabled: boolean;
  created_at: string;
  updated_at: string;
}

export interface UpdateSlaSettingsRequest {
  green_max_days: number;
  yellow_max_days: number;
  red_min_days: number;
  enabled_tabs: string[];
  reprogram_alert_enabled?: boolean;
  reprogram_alert_time?: string;
  reprogram_reminder_minutes?: number;
  reprogram_sound_enabled?: boolean;
}

export interface PriorityConfig {
  level: number;
  code: string;
  name: string;
  color_hex: string;
  sort_order: number;
  created_at: string;
  updated_at: string;
}

export interface UpdatePriorityConfigRequest {
  name: string;
  color_hex?: string;
}

export interface MctReprogrammedAlertItem {
  id: string;
  customer_code: string;
  sequential: string | null;
  customer_name: string | null;
  colonia: string | null;
  base_name: string;
  order_type: string;
  scheduled_date: string | null;
  scheduled_technician_id: string | null;
  scheduled_technician_name: string | null;
  mct_status_code: string | null;
  mct_status_name: string | null;
  mct_status_color: string | null;
  priority_level: number;
  last_reschedule_note: string | null;
  alert_kind: 'DUE_OR_OVERDUE' | 'PREVENTIVE_TOMORROW';
}

export type OutsideEnseRequestStatus = 'PENDING' | 'APPROVED' | 'REJECTED' | 'CANCELLED';

export interface OutsideEnseRequestItem {
  id: string;
  batch_id: string;
  work_order_id: string;
  customer_code: string;
  sequential: string | null;
  customer_name: string | null;
  base_id: string | null;
  base_name: string | null;
  sector: string | null;
  colonia: string | null;
  order_type: string;
  resolved_tab: string;
  source_system: string | null;
  jireh_official_status: string | null;
  scheduled_technician_name: string | null;
  scheduled_date: string | null;
  is_excluded_from_ense: boolean;
  work_order_version: number;
  requested_by_user_id: string;
  requested_by_name: string;
  requested_by_username: string;
  requested_by_role_name: string | null;
  request_reason: string;
  status: OutsideEnseRequestStatus;
  reviewed_by_user_id: string | null;
  reviewed_by_name: string | null;
  review_note: string | null;
  reviewed_at: string | null;
  requester_seen_at: string | null;
  created_at: string;
  updated_at: string;
}

export interface OutsideEnseRequestsListResponse {
  requests: OutsideEnseRequestItem[];
  count_pending: number;
  count_approved: number;
  count_rejected: number;
  count_cancelled: number;
  count_all: number;
  unseen_decisions_count: number;
  can_review: boolean;
}

export interface CreateOutsideEnseRequestResponse {
  success: boolean;
  batch_id: string;
  created_count: number;
  skipped_existing_pending_count: number;
  skipped_already_excluded_count: number;
}

export interface ChecklistReopenAlertItem {
  id: string;
  inspection_date: string;
  technician_name: string;
  template_name: string;
  base_id?: string | null;
  base_name?: string | null;
  workflow_status: string;
  reopen_request_status: string;
  reopen_requested_by_name?: string | null;
  reopen_requested_at?: string | null;
  reopen_request_reason?: string | null;
  reopen_reviewed_by_name?: string | null;
  reopen_reviewed_at?: string | null;
  reopen_review_note?: string | null;
  version: number;
}

export interface MctAlertsResponse {
  reference_date: string;
  tomorrow_date: string;
  due_or_overdue_today: MctReprogrammedAlertItem[];
  preventive_tomorrow: MctReprogrammedAlertItem[];
  critical_sla_count: number;
  critical_sla_min_days: number;
  pending_outside_ense_count?: number;
  pending_outside_ense_requests?: OutsideEnseRequestItem[];
  unseen_outside_ense_decisions_count?: number;
  my_outside_ense_decisions?: OutsideEnseRequestItem[];
  pending_checklist_reopen_count?: number;
  pending_checklist_reopen_requests?: ChecklistReopenAlertItem[];
  unseen_checklist_reopen_decisions_count?: number;
  my_checklist_reopen_decisions?: ChecklistReopenAlertItem[];
}

export interface FieldDiff {
  field_key: string;
  field_label: string;
  old_value: string | null;
  new_value: string | null;
}

export interface ParsedJirehOrderRaw {
  customer_code: string;
  sucursal: string;
  customer_name: string;
  sector?: string | null;
  barrio?: string | null;
  direccion?: string | null;
  order_type: string;
  plan_name?: string | null;
  fecha_registro?: string | null;
  fecha_visita?: string | null;
  fecha_fin?: string | null;
  sequential?: string | null;
  estado?: string | null;
  tecnico?: string | null;
  identification?: string | null;
  phone_primary?: string | null;
  phone_secondary?: string | null;
  equipment_details?: string | null;
  nap?: string | null;
  poste?: string | null;
  order_reason?: string | null;
  origin_notes?: string | null;
  source_system?: string | null;
}

export interface ImportPreviewNewOrder {
  preview_id?: string;
  customer_code: string;
  sequential: string;
  customer_name: string;
  order_type: string;
  sucursal: string;
  estado?: string | null;
  tecnico?: string | null;
  sector?: string | null;
  barrio?: string | null;
  plan_name?: string | null;
  fecha_registro?: string | null;
  fecha_fin?: string | null;
  origin_notes?: string | null;
  order_reason?: string | null;
  requires_fecha_fin: boolean;
  source_system?: string;
  existing_order_version?: number | null;
  raw_order: ParsedJirehOrderRaw;
}

export interface ImportPreviewUpdatedOrder {
  preview_id?: string;
  customer_code: string;
  sequential: string;
  customer_name: string;
  order_type: string;
  sucursal: string;
  changes: FieldDiff[];
  requires_fecha_fin: boolean;
  source_system?: string;
  existing_order_version?: number | null;
  raw_order: ParsedJirehOrderRaw;
}

export interface SkippedOrderTypeSummary {
  type_id?: string;
  name: string;
  count: number;
}

export interface ImportPreviewResponse {
  file_name: string;
  system_code: string;
  system_name: string;
  total_rows: number;
  skipped_non_ense: number;
  unchanged_count: number;
  new_orders: ImportPreviewNewOrder[];
  updated_orders: ImportPreviewUpdatedOrder[];
  non_ense_orders?: ImportPreviewNewOrder[];
  skipped_types?: SkippedOrderTypeSummary[];
}

export interface CommitImportRequest {
  file_name: string;
  orders: ParsedJirehOrderRaw[];
}

export interface BatchExcludePreviewOrdersRequest {
  orders: ParsedJirehOrderRaw[];
  reason: string;
  expected_versions?: Record<string, number>;
}

export interface LastSweepInfo {
  id: string;
  file_name: string;
  source_system: string;
  total_records: number;
  new_records: number;
  updated_records: number;
  created_at: string;
}

export type ActiveView = 
  | 'dashboard'
  | 'orders'
  | 'field_visibility'
  | 'import'
  | 'technicians'
  | 'map'
  | 'checklists'
  | 'logs'
  | 'resources'
  | 'reports'
  | 'catalogs'
  | 'access_control'
  | 'admin';

export interface MapSectorView {
  id: string;
  name: string;
  code?: string | null;
  base_id: string;
  base_name: string;
  base_code: string;
  description?: string | null;
  is_active: boolean;
  color_hex: string;
  fill_opacity: number;
  polygon_geojson?: any | null;
  colonias_count: number;
  pinned_colonias_count: number;
  linked_colonias: string[];
  total_orders: number;
  open_orders: number;
  executed_orders: number;
  canceled_orders: number;
  installations_count: number;
  repairs_count: number;
  retiros_count: number;
  otros_count: number;
}

export interface MapColoniaPinView {
  id: string;
  colonia_name: string;
  base_id?: string | null;
  base_name?: string | null;
  latitude: number;
  longitude: number;
  source: string;
  sector_id?: string | null;
  sector_name?: string | null;
  sector_color?: string | null;
  total_orders: number;
  open_orders: number;
  installations_count: number;
  repairs_count: number;
}

export interface UnlocatedColoniaItem {
  colonia_name: string;
  base_name?: string | null;
  total_orders: number;
  open_orders: number;
  installations_count: number;
  repairs_count: number;
  sector_id?: string | null;
  sector_name?: string | null;
}

export interface MapOverviewResponse {
  sectors: MapSectorView[];
  colonia_pins: MapColoniaPinView[];
  unlocated_colonias: UnlocatedColoniaItem[];
}

export interface SaveColoniaPinRequest {
  colonia_name: string;
  latitude: number;
  longitude: number;
  base_id?: string | null;
  source?: string;
  auto_assign_sector?: boolean;
}

export interface SaveColoniaPinResponse {
  pin: MapColoniaPinView;
  auto_matched_sector_id?: string | null;
  auto_matched_sector_name?: string | null;
}

export interface GeocodeColoniaRequest {
  colonia_name: string;
  base_name?: string;
  base_id?: string | null;
}

export interface GeocodeColoniaResponse {
  found: boolean;
  latitude?: number | null;
  longitude?: number | null;
  display_name?: string | null;
  source: string;
  cached: boolean;
}

export interface ImportKmlSectorsResponse {
  created_count: number;
  updated_count: number;
  skipped_count: number;
  auto_assigned_pins_count?: number;
  warnings: string[];
  sectors: Sector[];
}

export interface DocsKmlFileInfo {
  filename: string;
  size_bytes: number;
}

export interface LocatePointSectorCandidate {
  id: string;
  name: string;
  code?: string | null;
  base_id: string;
  base_name: string;
  color_hex: string;
  inside_polygon: boolean;
  distance_km?: number | null;
}

export interface LocatePointColoniaCandidate {
  colonia_name: string;
  latitude: number;
  longitude: number;
  sector_id?: string | null;
  sector_name?: string | null;
  sector_color?: string | null;
  distance_km: number;
  open_orders: number;
  total_orders: number;
}

export interface LocatePointOrderView {
  id: string;
  customer_code: string;
  sequential: string;
  customer_name: string;
  colonia?: string | null;
  address_detail?: string | null;
  nap?: string | null;
  poste?: string | null;
  order_type: string;
  operation_category?: string | null;
  jireh_official_status: string;
  mct_status_name?: string | null;
  mct_status_color?: string | null;
  base_name: string;
  sector_id?: string | null;
  sector_name?: string | null;
  scheduled_technician_name?: string | null;
  origin_registered_at?: string | null;
  colonia_distance_km?: number | null;
}

export interface LocateMapPointResponse {
  latitude: number;
  longitude: number;
  matched_sector?: LocatePointSectorCandidate | null;
  nearest_sectors: LocatePointSectorCandidate[];
  nearest_colonias: LocatePointColoniaCandidate[];
  nearby_orders: LocatePointOrderView[];
}

export interface RecalculateMapSectorsResponse {
  pins_checked: number;
  matched_count: number;
  unmatched_count: number;
}

export interface DashboardKpis {
  total: number;
  finalizadas: number;
  programadas: number;
  pendientes: number;
  anuladas: number;
}

export interface AvailableMonth {
  month_str: string;
  count: number;
}

export interface ExternalSystem {
  id: string;
  code: string;
  name: string;
  description: string | null;
  is_default: boolean;
  is_active: boolean;
  mapped_columns_count?: number;
  orders_count?: number;
  detected_headers?: string[];
  created_at: string;
  updated_at: string;
}

export interface CreateExternalSystemRequest {
  code: string;
  name: string;
  description?: string;
}

export interface UpdateExternalSystemRequest {
  name: string;
  description?: string;
  is_active?: boolean;
}

export interface SystemColumnMapping {
  id: string;
  system_id: string;
  source_column_name: string;
  target_field_key: string;
  is_required: boolean;
  created_at: string;
  updated_at: string;
}

export interface SaveColumnMappingItem {
  source_column_name: string;
  target_field_key: string;
  is_required?: boolean;
}

export interface SaveSystemColumnMappingsRequest {
  mappings: SaveColumnMappingItem[];
  detected_headers?: string[];
}

export interface TargetFieldDefinition {
  key: string;
  label: string;
  description: string;
  category: string;
  is_required: boolean;
  example_hint: string;
}

export interface SuggestedMapping {
  target_field_key: string;
  matched_source_column: string;
  confidence: number;
}

export interface DetectHeadersResponse {
  file_name: string;
  detected_header_row: number;
  total_columns: number;
  headers: string[];
  suggested_mappings: SuggestedMapping[];
}

export interface SystemSweepSummary {
  system_id: string;
  system_code: string;
  system_name: string;
  is_active: boolean;
  orders_count: number;
  batch_id?: string | null;
  file_name?: string | null;
  total_records?: number | null;
  new_records?: number | null;
  updated_records?: number | null;
  last_sweep_at?: string | null;
}

export interface BaseSummary {
  id: string;
  code: string;
  name: string;
}

export interface RolePermissions {
  can_view_orders?: boolean;
  can_manage_orders?: boolean;
  can_view_dashboard: boolean;
  can_export_dashboard_excel?: boolean;
  can_view_dashboard_general?: boolean;
  can_view_dashboard_order_types?: boolean;
  can_view_dashboard_zones?: boolean;
  can_view_dashboard_technicians?: boolean;
  can_view_dashboard_recurrence?: boolean;
  can_view_dashboard_warranties?: boolean;
  can_manage_dashboard_warranties?: boolean;
  can_view_import: boolean;
  can_view_technicians_monitor: boolean;
  can_view_field_visibility?: boolean;
  can_export_field_visibility?: boolean;
  can_view_coverage_map: boolean;
  can_edit_coverage_map: boolean;
  can_move_out_of_ense: boolean;
  can_delete_orders?: boolean;
  can_view_catalogs_masters: boolean;
  can_view_catalog_technicians?: boolean;
  can_manage_catalog_technicians?: boolean;
  can_export_catalog_technicians?: boolean;
  can_view_catalog_companies?: boolean;
  can_manage_catalog_companies?: boolean;
  can_view_catalog_order_types?: boolean;
  can_manage_catalog_order_types?: boolean;
  can_view_catalog_mct_statuses?: boolean;
  can_manage_catalog_mct_statuses?: boolean;
  can_view_checklists?: boolean;
  can_apply_checklists?: boolean;
  can_manage_checklist_templates?: boolean;
  can_approve_checklist_reopen?: boolean;
  can_export_checklists?: boolean;
  can_view_governance: boolean;
  can_manage_governance?: boolean;
  can_view_activity_logs: boolean;
}

export interface SystemSummary {
  id: string;
  code: string;
  name: string;
}

export interface AccessLevel {
  id: string;
  code: string;
  name: string;
  description: string | null;
  department: string;
  company_scope: string;
  hierarchy_rank: number;
  color_hex: string;
  can_view_security_module: boolean;
  can_manage_roles: boolean;
  can_manage_users: boolean;
  can_assign_bases: boolean;
  is_system: boolean;
  is_active: boolean;
  permissions: Record<string, any>;
  users_count: number;
  created_at: string;
  updated_at: string;
}

export interface CreateAccessLevelRequest {
  code?: string;
  name: string;
  description?: string | null;
  department?: string;
  company_scope?: string;
  hierarchy_rank: number;
  color_hex?: string;
  can_view_security_module?: boolean;
  can_manage_roles?: boolean;
  can_manage_users?: boolean;
  can_assign_bases?: boolean;
  is_active?: boolean;
  permissions?: Record<string, any>;
}

export interface UpdateAccessLevelRequest {
  code?: string;
  name?: string;
  description?: string | null;
  department?: string;
  company_scope?: string;
  hierarchy_rank?: number;
  color_hex?: string;
  can_view_security_module?: boolean;
  can_manage_roles?: boolean;
  can_manage_users?: boolean;
  can_assign_bases?: boolean;
  is_active?: boolean;
  permissions?: Record<string, any>;
}

export interface UserAccountView {
  id: string;
  username: string;
  full_name: string;
  email: string | null;
  phone: string | null;
  job_title: string | null;
  department: string;
  role_id: string;
  role_code: string;
  role_name: string;
  role_color_hex: string;
  hierarchy_rank: number;
  all_bases: boolean;
  assigned_bases: BaseSummary[];
  all_systems: boolean;
  assigned_systems: SystemSummary[];
  is_active: boolean;
  must_change_password: boolean;
  active_sessions_count: number;
  last_login_at: string | null;
  created_at: string;
  updated_at: string;
}

export interface CreateUserRequest {
  username: string;
  full_name: string;
  email?: string | null;
  phone?: string | null;
  job_title?: string | null;
  department?: string | null;
  password: string;
  role_id: string;
  all_bases: boolean;
  base_ids: string[];
  all_systems?: boolean;
  system_ids?: string[];
  is_active?: boolean;
  must_change_password?: boolean;
}

export interface UpdateUserRequest {
  username?: string;
  full_name?: string;
  email?: string | null;
  phone?: string | null;
  job_title?: string | null;
  department?: string | null;
  new_password?: string;
  role_id?: string;
  all_bases?: boolean;
  base_ids?: string[];
  all_systems?: boolean;
  system_ids?: string[];
  is_active?: boolean;
  must_change_password?: boolean;
}

export interface BootstrapStatusResponse {
  needs_setup: boolean;
  bootstrap_role_name: string;
}

export interface BootstrapGerenteRequest {
  username: string;
  full_name: string;
  email?: string | null;
  phone?: string | null;
  password: string;
}

export interface LoginRequest {
  username: string;
  password: string;
  remember_session?: boolean;
}

export interface ChangePasswordRequest {
  current_password: string;
  new_password: string;
}

export interface UpdateUserPreferencesRequest {
  theme_id?: string;
  theme_mode?: 'light' | 'dark' | 'system';
  orders_tab_order?: string[];
  dashboard_tab_order?: string[];
}

export interface AuthUserProfile {
  id: string;
  username: string;
  full_name: string;
  email: string | null;
  phone: string | null;
  job_title: string | null;
  department: string;
  role_id: string;
  role_code: string;
  role_name: string;
  role_color_hex: string;
  hierarchy_rank: number;
  can_view_security_module: boolean;
  can_manage_roles: boolean;
  can_manage_users: boolean;
  can_assign_bases: boolean;
  all_bases: boolean;
  allowed_bases: BaseSummary[];
  all_systems: boolean;
  allowed_systems: SystemSummary[];
  must_change_password: boolean;
  theme_id: string;
  theme_mode: 'light' | 'dark' | 'system' | string;
  orders_tab_order?: string[];
  dashboard_tab_order?: string[];
  permissions: RolePermissions & Record<string, any>;
}

export interface LoginResponse {
  expires_at: string;
  user: AuthUserProfile;
}

export interface ChangePasswordResponse {
  ok: boolean;
  expires_at?: string;
  user?: AuthUserProfile;
}

export interface BrandLogoSummary {
  id: string;
  name: string;
  mime_type: string;
  width_px: number;
  height_px: number;
  file_size_bytes: number;
  sha256_hex: string;
  is_active: boolean;
  preview_url: string;
  created_at: string;
  updated_at: string;
}

export interface ActiveBrandingResponse {
  app_name: string;
  brand_name: string;
  subtitle: string;
  has_custom_logo: boolean;
  version_tag: string;
  active_logo_id: string | null;
  active_logo_name: string | null;
  corner_url: string;
  tab_icon_url: string;
  pwa_192_url: string;
  pwa_512_url: string;
  pwa_maskable_512_url: string;
  manifest_url: string;
}

export interface BrandLogosGalleryResponse {
  required_format: string;
  required_width_px: number;
  required_height_px: number;
  max_size_bytes: number;
  max_saved_logos: number;
  active_branding: ActiveBrandingResponse;
  logos: BrandLogoSummary[];
}

export interface OrderVersionsLookupResponse {
  versions: Record<string, number>;
}

export interface OperationalResetResponse {
  success: boolean;
  deleted_outside_requests: number;
  deleted_route_history: number;
  deleted_external_refs: number;
  deleted_work_orders: number;
  deleted_import_batches: number;
  deleted_daily_assignments: number;
  message: string;
}

export interface BackupEntityCounts {
  bases: number;
  external_systems: number;
  system_column_mappings: number;
  jireh_base_mappings: number;
  contractors: number;
  contractor_category_limits: number;
  contractor_quota_groups: number;
  technicians: number;
  jireh_technician_mappings: number;
  sectors: number;
  jireh_colonia_sectors: number;
  colonia_locations: number;
  geocode_cache: number;
  operation_subcategories: number;
  order_type_configs: number;
  mct_tracking_statuses: number;
  jantrar_order_statuses: number;
  external_status_mappings: number;
  origin_admin_queue_patterns: number;
  priority_configs: number;
  warranty_scheme_rules: number;
  brand_logos: number;
  checklist_audit_types?: number;
  checklist_templates?: number;
  checklist_categories?: number;
  checklist_items?: number;
  roles: number;
  users: number;
  user_bases: number;
  user_systems: number;
  import_batches: number;
  work_orders: number;
  external_order_references: number;
  work_order_logs: number;
  outside_ense_requests: number;
  technician_route_history: number;
  technician_daily_assignments: number;
  checklist_inspections?: number;
  checklist_inspection_answers?: number;
  checklist_inspection_assistants?: number;
  checklist_attachments?: number;
  checklist_inspection_logs?: number;
}

export interface BackupManifest {
  format: string;
  format_version: number;
  app_version: string;
  schema_migrations_max: number;
  exported_at: string;
  exported_by_username: string;
  includes_config_catalogs: boolean;
  includes_users_roles: boolean;
  includes_work_orders: boolean;
  includes_checklists?: boolean;
  payload_sha256: string;
  assets_sha256: Record<string, string>;
  counts: BackupEntityCounts;
}

export interface BackupTargetCounts {
  work_orders: number;
  bases: number;
  technicians: number;
  sectors: number;
  users: number;
  checklist_templates?: number;
  checklist_inspections?: number;
  existing_aux_orders_count?: number;
  existing_aux_checklists_count?: number;
}

export interface BackupInspectResponse {
  manifest: BackupManifest;
  current_schema_migrations_max: number;
  compatible: boolean;
  compatibility_note: string;
  target_current_counts: BackupTargetCounts;
  can_replace_catalogs_cleanly: boolean;
}

export interface BackupRestoreResponse {
  success: boolean;
  message: string;
  restored_config: boolean;
  restored_users: boolean;
  restored_orders: boolean;
  restored_checklists?: boolean;
  replaced_existing_orders: boolean;
  replaced_existing_checklists?: boolean;
  counts: BackupEntityCounts;
}

export interface FieldVisibilityFilterParams {
  base?: string;
  bases?: string[];
  baseMode?: 'include' | 'exclude';
  orderTypes?: string[];
  orderTypeMode?: 'include' | 'exclude';
  technicians?: string[];
  technicianMode?: 'include' | 'exclude';
  companies?: string[];
  companyMode?: 'include' | 'exclude';
  sectors?: string[];
  sectorMode?: 'include' | 'exclude';
  mctStatuses?: string[];
  mctStatusMode?: 'include' | 'exclude';
  sourceSystems?: string[];
  sourceSystemMode?: 'include' | 'exclude';
  scheduledDate?: string;
  schedFrom?: string;
  schedTo?: string;
  search?: string;
  tzOffsetMinutes?: number;
}

export interface FieldVisibilityOrderRow {
  id: string;
  customer_code: string;
  sequential: string | null;
  customer_name: string | null;
  order_type: string;
  plan_name: string | null;
  operation_category: string | null;
  unified_type_name: string | null;
  order_reason: string | null;
  origin_notes: string | null;
  base_id: string | null;
  base_code: string | null;
  base_name: string | null;
  colonia: string | null;
  sector_name: string | null;
  address_detail: string | null;
  source_system: string | null;
  jireh_official_status: string | null;
  jantrar_status_name: string | null;
  jantrar_status_color: string | null;
  order_date: string;
  scheduled_date: string | null;
  scheduled_technician_id: string;
  scheduled_technician_name: string;
  scheduled_technician_code: string | null;
  contractor_id: string | null;
  contractor_name: string;
  mct_status_code: string | null;
  mct_status_name: string | null;
  mct_status_color: string | null;
  priority_level: number;
  days_elapsed: number;
}

export interface FieldVisibilityCompanySummary {
  contractor_id: string | null;
  contractor_name: string;
  technicians_count: number;
  orders_count: number;
}

export interface FieldVisibilityTechSummary {
  technician_id: string;
  technician_name: string;
  technician_code: string | null;
  contractor_id: string | null;
  contractor_name: string;
  base_name: string | null;
  orders_count: number;
}

export interface FieldVisibilityTypeSummary {
  order_type: string;
  unified_type_name: string | null;
  orders_count: number;
}

export interface FieldVisibilityResponse {
  generated_at: string;
  total_orders: number;
  total_technicians: number;
  total_companies: number;
  orders: FieldVisibilityOrderRow[];
  companies_summary: FieldVisibilityCompanySummary[];
  technicians_summary: FieldVisibilityTechSummary[];
  order_types_summary: FieldVisibilityTypeSummary[];
}

export type ChecklistAnswerState = 'pass' | 'minor' | 'obs' | 'fail' | 'na' | 'absent';
export type ChecklistAssistantAttendance = 'PRESENTE' | 'AUSENTE';

export type ChecklistResultStatus =
  | 'APROBADO'
  | 'APROBADO_OBS'
  | 'BAJO_META'
  | 'REPROBADO_CRITICO'
  | 'AUSENTE';

export type ChecklistWorkflowStatus = 'EN_CURSO' | 'FINALIZADA' | 'REABIERTA';
export type ChecklistReopenRequestStatus = 'PENDIENTE' | 'APROBADA' | 'RECHAZADA';

export interface ChecklistItemView {
  id: string;
  template_id: string;
  category_id: string;
  label: string;
  points: number;
  expected_quantity: number;
  is_critical: boolean;
  require_photo: boolean;
  is_active: boolean;
  sort_order: number;
  created_at: string;
  updated_at: string;
}

export interface ChecklistCategoryView {
  id: string;
  template_id: string;
  name: string;
  sort_order: number;
  total_points: number;
  items: ChecklistItemView[];
}

export interface ChecklistAuditType {
  id: string;
  code: string;
  name: string;
  color: string;
  description: string | null;
  is_active: boolean;
  sort_order: number;
  templates_count: number;
  created_at: string;
  updated_at: string;
}

export interface CreateChecklistAuditTypeRequest {
  name: string;
  code?: string | null;
  color?: string | null;
  description?: string | null;
  is_active?: boolean;
  sort_order?: number;
}

export interface UpdateChecklistAuditTypeRequest {
  name: string;
  code?: string | null;
  color?: string | null;
  description?: string | null;
  is_active?: boolean;
  sort_order?: number;
}

export interface ChecklistTemplateView {
  id: string;
  code: string;
  name: string;
  audit_type_id: string | null;
  audit_type_name: string | null;
  audit_type_color: string | null;
  category_tag: string;
  description: string | null;
  pass_score_pct: number;
  max_photos: number;
  allow_na: boolean;
  track_quantities: boolean;
  allow_assistants: boolean;
  allow_absent_zero: boolean;
  is_active: boolean;
  sort_order: number;
  total_points: number;
  active_items_count: number;
  critical_items_count: number;
  inspections_count: number;
  categories: ChecklistCategoryView[];
  created_at: string;
  updated_at: string;
}

export interface CreateChecklistTemplateRequest {
  name: string;
  audit_type_id?: string | null;
  category_tag?: string;
  description?: string | null;
  pass_score_pct?: number;
  max_photos?: number;
  allow_na?: boolean;
  track_quantities?: boolean;
  allow_assistants?: boolean;
  allow_absent_zero?: boolean;
  is_active?: boolean;
  sort_order?: number;
  starter_category_name?: string | null;
}

export interface UpdateChecklistTemplateRequest {
  name: string;
  audit_type_id?: string | null;
  category_tag?: string;
  description?: string | null;
  pass_score_pct?: number;
  max_photos?: number;
  allow_na?: boolean;
  track_quantities?: boolean;
  allow_assistants?: boolean;
  allow_absent_zero?: boolean;
  is_active?: boolean;
  sort_order?: number;
}

export interface ChecklistAnswerInput {
  item_id: string;
  state: ChecklistAnswerState;
  note?: string | null;
  actual_quantity?: number | null;
}

export interface ChecklistInspectionAssistantInput {
  technician_id: string;
  attendance_status?: ChecklistAssistantAttendance;
  absence_note?: string | null;
}

export interface StartChecklistInspectionRequest {
  template_id: string;
  technician_id: string;
  base_id?: string | null;
  inspection_date?: string;
  vehicle_plate?: string;
  assistant_ids?: string[];
  assistants?: ChecklistInspectionAssistantInput[];
  is_absent?: boolean;
}

export interface CheckExistingInspectionResponse {
  exists: boolean;
  existing_id: string | null;
  workflow_status: ChecklistWorkflowStatus | null;
  reopen_request_status: ChecklistReopenRequestStatus | null;
  inspector_name: string | null;
}

export interface ChecklistPhotoMetaInput {
  caption?: string | null;
  item_id?: string | null;
  original_size_bytes?: number | null;
}

export interface ChecklistInspectionSummary {
  id: string;
  template_id: string | null;
  template_name: string;
  template_category_tag: string;
  audit_type_id?: string | null;
  audit_type_color?: string | null;
  track_quantities: boolean;
  allow_assistants: boolean;
  allow_absent_zero: boolean;
  is_absent: boolean;
  pass_score_snapshot: number;
  technician_id: string;
  technician_name: string;
  technician_crew_role?: TechnicianCrewRole;
  assistants_count: number;
  absent_assistants_count: number;
  assistants_summary?: string | null;
  base_id: string | null;
  base_name: string | null;
  contractor_id: string | null;
  contractor_name: string | null;
  inspector_user_id: string | null;
  inspector_name: string;
  vehicle_plate: string | null;
  inspection_date: string;
  earned_points: number;
  max_points: number;
  score_pct: number;
  result_status: ChecklistResultStatus;
  workflow_status: ChecklistWorkflowStatus;
  started_at: string;
  concluded_at: string | null;
  concluded_by_name: string | null;
  reopen_request_status: ChecklistReopenRequestStatus | null;
  reopen_requested_by_name: string | null;
  reopen_requested_at: string | null;
  reopen_request_reason: string | null;
  reopen_reviewed_by_name: string | null;
  reopen_reviewed_at: string | null;
  reopen_review_note: string | null;
  critical_failed_count: number;
  minor_count: number;
  obs_count: number;
  fail_count: number;
  pass_count: number;
  na_count: number;
  attachments_count: number;
  general_notes: string | null;
  version: number;
  created_at: string;
}

export interface ChecklistInspectionsKpis {
  total_inspections: number;
  distinct_technicians: number;
  avg_score_pct: number;
  approved_count: number;
  approved_obs_count: number;
  below_goal_count: number;
  critical_fail_count: number;
  absent_count: number;
  total_attachments: number;
  in_progress_count: number;
  pending_reopen_count: number;
}

export interface ChecklistTechnicianRankingRow {
  technician_id: string;
  technician_name: string;
  base_name: string | null;
  contractor_name: string | null;
  inspections_count: number;
  avg_score_pct: number;
  approved_count: number;
  critical_fail_count: number;
  below_goal_count: number;
  absent_count: number;
  last_inspection_date: string;
}

export interface ChecklistInspectionsListResponse {
  items: ChecklistInspectionSummary[];
  total_count: number;
  page: number;
  page_size: number;
  total_pages: number;
  kpis: ChecklistInspectionsKpis;
  ranking: ChecklistTechnicianRankingRow[];
}

export interface ChecklistInspectionAnswerView {
  id: string;
  category_name: string;
  item_id: string | null;
  item_label: string;
  points_possible: number;
  points_earned: number;
  expected_quantity: number | null;
  actual_quantity: number | null;
  quantity_diff: number | null;
  is_critical: boolean;
  require_photo: boolean;
  state: ChecklistAnswerState;
  note: string | null;
  sort_order: number;
}

export interface ChecklistCategoryScoreView {
  category_name: string;
  earned_points: number;
  max_points: number;
  score_pct: number;
}

export interface ChecklistInspectionLogView {
  id: string;
  inspection_id: string;
  action_type: string;
  title: string;
  details: string | null;
  actor_user_id: string | null;
  actor_name: string;
  created_at: string;
}

export interface ChecklistAttachmentMeta {
  id: string;
  item_id: string | null;
  caption: string | null;
  mime_type: string;
  width_px: number;
  height_px: number;
  file_size_bytes: number;
  original_size_bytes: number | null;
  preview_url: string;
  created_at: string;
}

export interface ChecklistInspectionAssistantView {
  id: string;
  technician_id: string | null;
  technician_name: string;
  crew_role: TechnicianCrewRole | string;
  attendance_status: ChecklistAssistantAttendance | string;
  absence_note: string | null;
}

export interface ChecklistInspectionDetail {
  inspection: ChecklistInspectionSummary;
  answers: ChecklistInspectionAnswerView[];
  attachments: ChecklistAttachmentMeta[];
  assistants: ChecklistInspectionAssistantView[];
  category_scores: ChecklistCategoryScoreView[];
  logs: ChecklistInspectionLogView[];
}

export interface ChecklistInspectionsFilterParams {
  page?: number;
  page_size?: number;
  search?: string;
  bases?: string[];
  base_mode?: 'include' | 'exclude';
  technician_id?: string;
  contractor_id?: string;
  audit_type_id?: string;
  template_id?: string;
  result_status?: string;
  workflow_status?: string;
  date_from?: string;
  date_to?: string;
}



