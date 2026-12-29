use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

fn default_crew_role() -> String {
    "LIDER".to_string()
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct Technician {
    pub id: Uuid,
    pub code: Option<String>,
    pub full_name: String,
    pub base_id: Option<Uuid>,
    pub base_name: Option<String>,
    pub contractor_id: Option<Uuid>,
    pub contractor_name: Option<String>,
    pub phone: Option<String>,
    pub is_active: bool,
    #[serde(default = "default_crew_role")]
    #[sqlx(default)]
    pub crew_role: String,
    #[sqlx(default)]
    pub default_category_code: Option<String>,
    #[sqlx(default)]
    pub status_note: Option<String>,
    #[sqlx(default)]
    pub status_changed_at: Option<DateTime<Utc>>,
    #[sqlx(default)]
    pub status_changed_by_name: Option<String>,
    #[sqlx(default)]
    pub active_orders_count: i64,
    #[serde(default)]
    #[sqlx(default)]
    pub scheduled_active_orders_count: i64,
    #[sqlx(default)]
    pub completed_orders_count: i64,
    #[sqlx(default)]
    pub total_orders_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct CreateTechnicianRequest {
    pub code: Option<String>,
    pub full_name: String,
    pub base_id: Option<Uuid>,
    pub contractor_id: Option<Uuid>,
    pub phone: Option<String>,
    pub crew_role: Option<String>,
    pub default_category_code: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateTechnicianRequest {
    pub code: Option<String>,
    pub full_name: String,
    pub contractor_id: Option<Uuid>,
    pub base_id: Option<Uuid>,
    #[serde(default)]
    pub clear_base: Option<bool>,
    pub phone: Option<String>,
    pub crew_role: Option<String>,
    pub default_category_code: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SetTechnicianActiveStatusRequest {
    pub is_active: bool,
    pub observation: String,
}

#[derive(Debug, Deserialize, Default)]
pub struct ExportTechniciansQueryParams {
    pub search: Option<String>,
    pub crew_role: Option<String>,
    pub status: Option<String>,
    pub bases: Option<String>,
    pub base_mode: Option<String>,
    pub companies: Option<String>,
    pub company_mode: Option<String>,
    pub tz_offset_minutes: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ContractorCategoryLimit {
    pub id: Uuid,
    pub contractor_id: Uuid,
    pub category_code: String,
    #[sqlx(default)]
    pub category_name: Option<String>,
    pub daily_max_orders: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContractorCategoryLimitInput {
    pub category_code: String,
    pub daily_max_orders: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ContractorQuotaGroup {
    pub id: Uuid,
    pub contractor_id: Uuid,
    pub code: String,
    pub name: String,
    pub daily_max_orders: i32,
    pub category_codes: Vec<String>,
    pub is_catch_all: bool,
    pub sort_order: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContractorQuotaGroupInput {
    pub code: Option<String>,
    pub name: String,
    pub daily_max_orders: i32,
    pub category_codes: Vec<String>,
    pub is_catch_all: bool,
    pub sort_order: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct TechnicianDailyAvailabilityQuery {
    pub date: Option<NaiveDate>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TechnicianCategoryCount {
    pub category_code: String,
    pub category_name: String,
    pub count: i64,
    pub daily_max_orders: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriorOpenOrderHint {
    pub id: Uuid,
    pub customer_code: String,
    pub sequential: Option<String>,
    pub customer_name: Option<String>,
    pub order_type: String,
    pub scheduled_date: Option<NaiveDate>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TechnicianDailyAvailability {
    pub technician_id: Uuid,
    pub full_name: String,
    pub code: Option<String>,
    pub base_id: Option<Uuid>,
    pub base_name: String,
    pub contractor_id: Option<Uuid>,
    pub contractor_name: Option<String>,
    pub allow_mixed_categories: bool,
    pub allow_mct_exceptions: bool,
    pub default_category_code: Option<String>,
    pub warranty_category_codes: Vec<String>,
    pub quota_groups: Vec<ContractorQuotaGroup>,
    pub work_date: NaiveDate,
    pub assigned_category_code: Option<String>,
    pub assigned_category_name: Option<String>,
    pub role_source: String,
    pub contract_daily_limit: Option<i32>,
    pub current_assigned_count: i64,
    pub exempt_assigned_count: i64,
    pub current_executed_count: i64,
    pub can_change_role_manually: bool,
    pub category_limits: Vec<ContractorCategoryLimit>,
    pub category_counts: Vec<TechnicianCategoryCount>,
    pub prior_open_orders_count: i64,
    pub oldest_prior_open_date: Option<NaiveDate>,
    pub prior_open_sample: Vec<PriorOpenOrderHint>,
}

#[derive(Debug, Deserialize)]
pub struct SetTechnicianDailyRoleRequest {
    pub work_date: NaiveDate,
    pub category_code: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TechnicianOpsKpis {
    pub total_orders: i64,
    pub open_orders: i64,
    pub completed_orders: i64,
    pub canceled_orders: i64,
    pub completion_rate: f64,
    pub active_technicians_count: i64,
    pub total_technicians_count: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ContractorOpsSummary {
    pub contractor_id: Option<Uuid>,
    pub contractor_name: String,
    pub technicians_count: i64,
    pub active_technicians_count: i64,
    pub total_orders: i64,
    pub open_orders: i64,
    pub completed_orders: i64,
    pub canceled_orders: i64,
    pub completion_rate: f64,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct TechnicianOpsCardRow {
    pub id: Uuid,
    pub code: Option<String>,
    pub full_name: String,
    pub phone: Option<String>,
    pub is_active: bool,
    pub base_id: Option<Uuid>,
    pub base_name: String,
    pub base_code: Option<String>,
    pub contractor_id: Option<Uuid>,
    pub contractor_name: Option<String>,
    pub mapped_system_names: Option<String>,
    pub total_orders: i64,
    pub open_orders: i64,
    pub completed_orders: i64,
    pub canceled_orders: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TechnicianOpsCard {
    pub id: Uuid,
    pub code: Option<String>,
    pub full_name: String,
    pub phone: Option<String>,
    pub is_active: bool,
    pub base_id: Option<Uuid>,
    pub base_name: String,
    pub base_code: Option<String>,
    pub contractor_id: Option<Uuid>,
    pub contractor_name: Option<String>,
    pub mapped_system_names: Vec<String>,
    pub total_orders: i64,
    pub open_orders: i64,
    pub completed_orders: i64,
    pub canceled_orders: i64,
    pub completion_rate: f64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TechnicianOpsRealtimeResponse {
    pub kpis: TechnicianOpsKpis,
    pub contractors: Vec<ContractorOpsSummary>,
    pub technicians: Vec<TechnicianOpsCard>,
}

#[derive(Debug, Deserialize, Clone, Default)]
pub struct TechnicianOpsFilterParams {
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub month: Option<String>,
    pub contractor_id: Option<Uuid>,
    pub contractors: Option<String>,
    pub contractor_mode: Option<String>,
    pub base_id: Option<Uuid>,
    pub bases: Option<String>,
    pub base_mode: Option<String>,
    pub filter_bases: Option<String>,
    pub filter_base_mode: Option<String>,
    pub technician_id: Option<Uuid>,
    pub technicians: Option<String>,
    pub technician_mode: Option<String>,
    pub search: Option<String>,
    pub only_with_orders: Option<bool>,
    pub only_mapped: Option<bool>,
    pub date_field: Option<String>,
    pub carryover_open: Option<bool>,
}

#[derive(Debug, Deserialize, Clone, Default)]
pub struct TechnicianOrdersQueryParams {
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub month: Option<String>,
    pub bases: Option<String>,
    pub base_mode: Option<String>,
    pub status_filter: Option<String>,
    pub search: Option<String>,
    pub date_field: Option<String>,
    pub carryover_open: Option<bool>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}


#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Company {
    pub id: Uuid,
    pub name: String,
    pub is_active: bool,
    pub technicians_count: i64,
    pub allow_mixed_categories: bool,
    pub allow_mct_exceptions: bool,
    pub default_daily_limit: Option<i32>,
    #[serde(default)]
    pub warranty_category_codes: Vec<String>,
    #[serde(default)]
    pub category_limits: Vec<ContractorCategoryLimit>,
    #[serde(default)]
    pub quota_groups: Vec<ContractorQuotaGroup>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct CreateCompanyRequest {
    pub name: String,
    pub allow_mixed_categories: Option<bool>,
    pub allow_mct_exceptions: Option<bool>,
    pub default_daily_limit: Option<i32>,
    pub warranty_category_codes: Option<Vec<String>>,
    pub category_limits: Option<Vec<ContractorCategoryLimitInput>>,
    pub quota_groups: Option<Vec<ContractorQuotaGroupInput>>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateCompanyRulesRequest {
    pub name: Option<String>,
    pub allow_mixed_categories: bool,
    pub allow_mct_exceptions: bool,
    pub default_daily_limit: Option<i32>,
    pub warranty_category_codes: Option<Vec<String>>,
    pub category_limits: Vec<ContractorCategoryLimitInput>,
    pub quota_groups: Option<Vec<ContractorQuotaGroupInput>>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct JirehTechnicianMapping {
    pub id: Uuid,
    pub jireh_tech_name: String,
    pub technician_id: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct JirehTechnicianMappingView {
    pub jireh_tech_name: String,
    pub orders_count: i64,
    pub mapping_id: Option<Uuid>,
    pub technician_id: Option<Uuid>,
    pub technician_name: Option<String>,
    pub contractor_name: Option<String>,
    #[sqlx(default)]
    pub base_id: Option<Uuid>,
    #[sqlx(default)]
    pub base_name: Option<String>,
    #[sqlx(default)]
    pub base_code: Option<String>,
    #[sqlx(default)]
    pub origin_base_ids: Option<String>,
    #[sqlx(default)]
    pub origin_base_names: Option<String>,
    #[sqlx(default)]
    pub source_systems: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SaveJirehTechnicianMappingRequest {
    pub jireh_tech_name: String,
    pub technician_id: Uuid,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct TechnicianDependencyOrder {
    pub id: Uuid,
    pub customer_code: Option<String>,
    pub sequential: Option<String>,
    pub customer_name: Option<String>,
    pub source_system: String,
    pub base_name: Option<String>,
    pub tab_bucket: String,
    pub resolved_tab: String,
    pub is_excluded_from_ense: bool,
    pub jireh_official_status: Option<String>,
    pub jireh_official_tech: Option<String>,
    pub scheduled_date: Option<NaiveDate>,
    pub scheduled_technician_id: Option<Uuid>,
    pub scheduled_technician_name: Option<String>,
    pub resolved_jireh_tech_id: Option<Uuid>,
    pub link_type: String,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct TechnicianRouteDependency {
    pub id: Uuid,
    pub work_order_id: Uuid,
    pub customer_code: Option<String>,
    pub sequential: Option<String>,
    pub customer_name: Option<String>,
    pub source_system: Option<String>,
    pub tab_bucket: String,
    pub route_date: NaiveDate,
    pub outcome: String,
    pub mct_label_snapshot: Option<String>,
    pub is_valid: bool,
    pub masked_scope: bool,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct TechnicianDailyDependency {
    pub id: Uuid,
    pub work_date: NaiveDate,
    pub assigned_category_code: Option<String>,
    pub role_source: String,
    pub adjusted_quota: Option<i32>,
    pub shortage_justified: bool,
    pub shortage_justification_note: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct TechnicianChecklistDependency {
    pub id: Uuid,
    pub template_name_snapshot: String,
    pub inspection_date: NaiveDate,
    pub result_status: String,
    pub score_pct: f64,
    pub role_in_checklist: String,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct TechnicianJirehMappingDependency {
    pub id: Uuid,
    pub jireh_tech_name: String,
    pub linked_orders_count: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TechnicianDependenciesReport {
    pub technician_id: Uuid,
    pub full_name: String,
    pub code: Option<String>,
    pub is_active: bool,
    pub crew_role: String,
    pub base_name: Option<String>,
    pub can_delete: bool,
    pub blocking_reasons: Vec<String>,
    pub scheduled_orders_count: i64,
    pub jireh_linked_orders_count: i64,
    pub route_history_count: i64,
    pub daily_assignments_count: i64,
    pub cleanable_free_daily_count: i64,
    pub checklists_count: i64,
    pub jireh_mappings_count: i64,
    pub hidden_scope_orders_count: i64,
    pub orders: Vec<TechnicianDependencyOrder>,
    pub route_history: Vec<TechnicianRouteDependency>,
    pub daily_assignments: Vec<TechnicianDailyDependency>,
    pub checklists: Vec<TechnicianChecklistDependency>,
    pub jireh_mappings: Vec<TechnicianJirehMappingDependency>,
}

#[derive(Debug, Deserialize)]
pub struct GovernanceDeleteTechnicianRequest {
    pub reason: String,
    pub confirm_password: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct GovernanceDeleteTechnicianResponse {
    pub success: bool,
    pub technician_id: Uuid,
    pub full_name: String,
    pub unlinked_scheduled_orders: i64,
    pub cleared_jireh_links: i64,
    pub archived_route_events: i64,
    pub archived_daily_assignments: i64,
    pub removed_jireh_mappings: i64,
    pub message: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SyncTechJirehLinksResponse {
    pub cleared_orders_count: i64,
    pub message: String,
}

