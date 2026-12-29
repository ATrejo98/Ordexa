use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct WorkOrder {
    pub id: Uuid,
    pub internal_number: i64,
    pub customer_code: String,
    #[sqlx(default)]
    pub sequential: Option<String>,
    #[sqlx(default)]
    pub customer_name: Option<String>,
    #[sqlx(default)]
    pub phone_primary: Option<String>,
    #[sqlx(default)]
    pub phone_secondary: Option<String>,
    #[sqlx(default)]
    pub identification: Option<String>,
    #[sqlx(default)]
    pub equipment_details: Option<String>,
    #[sqlx(default)]
    pub nap: Option<String>,
    #[sqlx(default)]
    pub poste: Option<String>,
    #[sqlx(default)]
    pub order_reason: Option<String>,
    #[sqlx(default)]
    pub origin_notes: Option<String>,
    pub base_id: Option<Uuid>,
    #[sqlx(default)]
    pub base_name: Option<String>,
    #[sqlx(default)]
    pub base_code: Option<String>,
    #[sqlx(default)]
    pub sector: Option<String>,
    #[sqlx(default)]
    pub colonia: Option<String>,
    #[sqlx(default)]
    pub sectorization: Option<String>,
    #[sqlx(default)]
    pub address_detail: Option<String>,
    pub order_type: String,
    #[sqlx(default)]
    pub plan_name: Option<String>,
    #[sqlx(default)]
    pub origin_registered_at: Option<DateTime<Utc>>,
    #[sqlx(default)]
    pub origin_visit_date: Option<NaiveDate>,
    #[sqlx(default)]
    pub jireh_completed_at: Option<DateTime<Utc>>,
    #[sqlx(default)]
    pub jireh_official_status: Option<String>,
    #[sqlx(default)]
    pub jireh_official_tech: Option<String>,
    #[sqlx(default)]
    pub scheduled_date: Option<NaiveDate>,
    #[sqlx(default)]
    pub scheduled_technician_id: Option<Uuid>,
    #[sqlx(default)]
    pub scheduled_technician_name: Option<String>,
    #[sqlx(default)]
    pub scheduled_technician_code: Option<String>,
    #[sqlx(default)]
    pub jireh_mapped_technician_id: Option<Uuid>,
    #[sqlx(default)]
    pub jireh_mapped_technician_name: Option<String>,
    #[sqlx(default)]
    pub jireh_mapped_contractor_name: Option<String>,
    #[sqlx(default)]
    pub mct_status_id: Option<Uuid>,
    #[sqlx(default)]
    pub mct_status_name: Option<String>,
    #[sqlx(default)]
    pub mct_status_code: Option<String>,
    #[sqlx(default)]
    pub mct_status_color: Option<String>,
    #[sqlx(default)]
    pub priority_level: i32,
    #[sqlx(default)]
    pub days_elapsed: Option<i32>,
    #[sqlx(default)]
    pub is_excluded_from_ense: bool,
    #[sqlx(default)]
    pub exclusion_reason: Option<String>,
    #[sqlx(default)]
    pub excluded_at: Option<DateTime<Utc>>,
    #[sqlx(default)]
    pub source_system: Option<String>,
    #[sqlx(default)]
    pub operational_category: Option<String>,
    #[sqlx(default)]
    pub jantrar_status_name: Option<String>,
    #[sqlx(default)]
    pub jantrar_status_color: Option<String>,
    #[sqlx(default)]
    pub counts_toward_quota: bool,
    #[sqlx(default)]
    pub quota_exempt_reason: Option<String>,
    #[sqlx(default)]
    pub warranty_audit_status: String,
    #[sqlx(default)]
    pub warranty_audit_notes: Option<String>,
    #[sqlx(default)]
    pub warranty_audited_at: Option<DateTime<Utc>>,
    #[sqlx(default)]
    pub pending_outside_ense_request_id: Option<Uuid>,
    #[sqlx(default)]
    pub pending_outside_ense_reason: Option<String>,
    #[sqlx(default)]
    pub pending_outside_ense_by_name: Option<String>,
    #[sqlx(default)]
    pub pending_outside_ense_at: Option<DateTime<Utc>>,
    #[sqlx(default)]
    pub version: i32,
    #[sqlx(default)]
    pub is_admin_origin_tech: bool,
    #[sqlx(default)]
    pub tech_completion_status: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}


#[derive(Debug, Deserialize)]
pub struct OrderQueryParams {
    pub base: Option<String>,
    pub bases: Option<String>,
    pub base_mode: Option<String>,
    pub status: Option<String>,
    pub mct_statuses: Option<String>,
    pub mct_status_mode: Option<String>,
    pub order_type: Option<String>,
    pub order_types: Option<String>,
    pub order_type_mode: Option<String>,
    pub company_id: Option<Uuid>,
    pub companies: Option<String>,
    pub company_mode: Option<String>,
    pub technician_id: Option<Uuid>,
    pub technicians: Option<String>,
    pub technician_mode: Option<String>,
    pub scheduled_date: Option<NaiveDate>,
    pub search: Option<String>,
    pub notes_search: Option<String>,
    pub has_notes: Option<String>,
    pub order_reason: Option<String>,
    pub plan_name: Option<String>,
    pub equipment_search: Option<String>,
    pub tab: Option<String>,
    pub antiquity: Option<String>,
    pub antiquities: Option<String>,
    pub antiquity_mode: Option<String>,
    pub sort_by: Option<String>,
    pub sector_id: Option<Uuid>,
    pub sector: Option<String>,
    pub sectors: Option<String>,
    pub sector_mode: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub month: Option<String>,
    pub source_system: Option<String>,
    pub source_systems: Option<String>,
    pub source_system_mode: Option<String>,
    pub priorities: Option<String>,
    pub priority_mode: Option<String>,
    pub tech_audit: Option<String>,
    pub tech_audits: Option<String>,
    pub tech_audit_mode: Option<String>,
    pub page: Option<i64>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct PaginatedOrders {
    pub total: i64,
    pub page: i64,
    pub limit: i64,
    pub orders: Vec<WorkOrder>,
    pub count_pendientes: i64,
    pub count_programadas: i64,
    pub count_finalizadas: i64,
    pub count_anuladas: i64,
    pub count_todas: i64,
    pub count_fuera_ense: i64,
    #[serde(default)]
    pub count_tech_mismatch: i64,
    #[serde(default)]
    pub count_scheduled_tech_mismatch: i64,
    #[serde(default)]
    pub unlinked_bases_count: i64,
    #[serde(default)]
    pub unlinked_orders_count: i64,
    #[serde(default)]
    pub unlinked_base_names: Vec<String>,
    #[serde(default)]
    pub unlinked_statuses_count: i64,
    #[serde(default)]
    pub unlinked_status_names: Vec<String>,
    #[serde(default)]
    pub excluded_scope_count: i64,
    #[serde(default)]
    pub excluded_snapshot_hash: String,
}

#[derive(Debug, Deserialize)]
pub struct ExcludeFromEnseRequest {
    pub order_ids: Vec<Uuid>,
    pub reason: String,
    pub exclude: bool,
    #[serde(default)]
    pub expected_versions: Option<HashMap<Uuid, i32>>,
}

#[derive(Debug, Deserialize)]
pub struct DeleteOrderQuery {
    #[serde(default)]
    pub expected_version: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct BatchDeleteOrdersRequest {
    pub order_ids: Vec<Uuid>,
    #[serde(default)]
    pub expected_versions: Option<HashMap<Uuid, i32>>,
}

#[derive(Debug, Deserialize)]
pub struct DeleteAllExcludedOrdersRequest {
    #[serde(default)]
    pub expected_count: Option<i64>,
    #[serde(default)]
    pub expected_snapshot_hash: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct BatchDeleteOrdersResponse {
    pub success: bool,
    pub deleted_count: u64,
}

#[derive(Debug, Deserialize)]
pub struct OrderVersionsLookupRequest {
    pub order_ids: Vec<Uuid>,
}

#[derive(Debug, Serialize)]
pub struct OrderVersionsLookupResponse {
    pub versions: HashMap<Uuid, i32>,
}

#[derive(Debug, Deserialize)]
pub struct BatchScheduleRequest {
    pub order_ids: Vec<Uuid>,
    pub scheduled_date: NaiveDate,
    pub scheduled_technician_id: Uuid,
    pub notes: String,
    pub allow_exception: Option<bool>,
    pub exception_reason: Option<String>,
    pub counts_toward_quota: Option<bool>,
    pub quota_exempt_reason: Option<String>,
    #[serde(default)]
    pub priority_level: Option<i32>,
    #[serde(default)]
    pub expected_versions: Option<HashMap<Uuid, i32>>,
}

#[derive(Debug, Serialize)]
pub struct BatchScheduleResponse {
    pub updated_count: usize,
    pub technician_name: String,
    pub scheduled_date: NaiveDate,
}

#[derive(Debug, Deserialize)]
pub struct BatchUnassignRequest {
    pub order_ids: Vec<Uuid>,
    pub notes: Option<String>,
    pub was_in_route: Option<bool>,
    pub mct_status_id: Option<Uuid>,
    #[serde(default)]
    pub expected_versions: Option<HashMap<Uuid, i32>>,
}

#[derive(Debug, Serialize)]
pub struct BatchUnassignResponse {
    pub updated_count: usize,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct WorkOrderLog {
    pub id: Uuid,
    pub work_order_id: Uuid,
    pub user_id: Option<Uuid>,
    #[sqlx(default)]
    pub user_name: Option<String>,
    #[sqlx(default)]
    pub user_username: Option<String>,
    #[sqlx(default)]
    pub user_role_name: Option<String>,
    pub action_type: String,
    pub title: String,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct OrderLogsSummaryResponse {
    pub work_order_id: Uuid,
    pub total_events: i64,
    pub last_event_at: Option<DateTime<Utc>>,
    pub last_action_type: Option<String>,
    pub last_action_label: Option<String>,
}


#[derive(Debug, Deserialize)]
pub struct AddLogRequest {
    pub title: Option<String>,
    pub notes: Option<String>,
    pub mct_status_code: Option<String>,
    pub scheduled_date: Option<NaiveDate>,
    pub scheduled_technician_id: Option<Uuid>,
    #[serde(default)]
    pub clear_technician: Option<bool>,
    #[serde(default)]
    pub clear_date: Option<bool>,
    pub was_in_route: Option<bool>,
    pub allow_exception: Option<bool>,
    pub exception_reason: Option<String>,
    pub counts_toward_quota: Option<bool>,
    pub quota_exempt_reason: Option<String>,
    #[serde(default)]
    pub priority_level: Option<i32>,
    #[serde(default)]
    pub expected_version: Option<i32>,
}


#[derive(Debug, Deserialize)]
pub struct UpdateOrderPriorityRequest {
    pub priority_level: i32,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub expected_version: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct BatchPriorityRequest {
    pub order_ids: Vec<Uuid>,
    pub priority_level: i32,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub expected_versions: Option<HashMap<Uuid, i32>>,
}

#[derive(Debug, Deserialize)]
pub struct MctAlertsQueryParams {
    pub bases: Option<String>,
    pub base_mode: Option<String>,
    pub reference_date: Option<NaiveDate>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct MctReprogrammedAlertItem {
    pub id: Uuid,
    pub customer_code: String,
    pub sequential: Option<String>,
    pub customer_name: Option<String>,
    pub colonia: Option<String>,
    pub base_name: String,
    pub order_type: String,
    pub scheduled_date: Option<NaiveDate>,
    pub scheduled_technician_id: Option<Uuid>,
    pub scheduled_technician_name: Option<String>,
    pub mct_status_code: Option<String>,
    pub mct_status_name: Option<String>,
    pub mct_status_color: Option<String>,
    pub priority_level: i32,
    pub last_reschedule_note: Option<String>,
    pub alert_kind: String,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct OutsideEnseRequestItem {
    pub id: Uuid,
    pub batch_id: Uuid,
    pub work_order_id: Uuid,
    pub customer_code: String,
    pub sequential: Option<String>,
    pub customer_name: Option<String>,
    pub base_id: Option<Uuid>,
    pub base_name: Option<String>,
    pub sector: Option<String>,
    pub colonia: Option<String>,
    pub order_type: String,
    pub resolved_tab: String,
    pub source_system: Option<String>,
    pub jireh_official_status: Option<String>,
    pub scheduled_technician_name: Option<String>,
    pub scheduled_date: Option<NaiveDate>,
    pub is_excluded_from_ense: bool,
    pub work_order_version: i32,
    pub requested_by_user_id: Uuid,
    pub requested_by_name: String,
    pub requested_by_username: String,
    pub requested_by_role_name: Option<String>,
    pub request_reason: String,
    pub status: String,
    pub reviewed_by_user_id: Option<Uuid>,
    pub reviewed_by_name: Option<String>,
    pub review_note: Option<String>,
    pub reviewed_at: Option<DateTime<Utc>>,
    pub requester_seen_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct OutsideEnseRequestsQueryParams {
    pub status: Option<String>,
    pub search: Option<String>,
    pub mine_only: Option<bool>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct OutsideEnseRequestsListResponse {
    pub requests: Vec<OutsideEnseRequestItem>,
    pub count_pending: i64,
    pub count_approved: i64,
    pub count_rejected: i64,
    pub count_cancelled: i64,
    pub count_all: i64,
    pub unseen_decisions_count: i64,
    pub can_review: bool,
}

#[derive(Debug, Deserialize)]
pub struct CreateOutsideEnseRequestPayload {
    pub order_ids: Vec<Uuid>,
    pub reason: String,
    #[serde(default)]
    pub expected_versions: Option<HashMap<Uuid, i32>>,
}

#[derive(Debug, Serialize)]
pub struct CreateOutsideEnseRequestResponse {
    pub success: bool,
    pub batch_id: Uuid,
    pub created_count: usize,
    pub skipped_existing_pending_count: usize,
    pub skipped_already_excluded_count: usize,
}

#[derive(Debug, Deserialize)]
pub struct ReviewOutsideEnseRequestPayload {
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub expected_order_version: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct BatchReviewOutsideEnseRequestsPayload {
    pub request_ids: Vec<Uuid>,
    pub decision: String,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub expected_order_versions: Option<HashMap<Uuid, i32>>,
}

#[derive(Debug, Deserialize)]
pub struct AcknowledgeOutsideEnseDecisionsPayload {
    #[serde(default)]
    pub request_ids: Vec<Uuid>,
}

#[derive(Debug, Serialize, sqlx::FromRow, Clone)]
pub struct ChecklistReopenAlertItem {
    pub id: Uuid,
    pub inspection_date: NaiveDate,
    pub technician_name: String,
    pub template_name: String,
    pub base_id: Option<Uuid>,
    pub base_name: Option<String>,
    pub workflow_status: String,
    pub reopen_request_status: String,
    pub reopen_requested_by_name: Option<String>,
    pub reopen_requested_at: Option<DateTime<Utc>>,
    pub reopen_request_reason: Option<String>,
    pub reopen_reviewed_by_name: Option<String>,
    pub reopen_reviewed_at: Option<DateTime<Utc>>,
    pub reopen_review_note: Option<String>,
    pub version: i32,
}

#[derive(Debug, Deserialize)]
pub struct AcknowledgeChecklistReopenDecisionsPayload {
    #[serde(default)]
    pub request_ids: Vec<Uuid>,
}

#[derive(Debug, Serialize)]
pub struct MctAlertsResponse {
    pub reference_date: NaiveDate,
    pub tomorrow_date: NaiveDate,
    pub due_or_overdue_today: Vec<MctReprogrammedAlertItem>,
    pub preventive_tomorrow: Vec<MctReprogrammedAlertItem>,
    pub critical_sla_count: i64,
    pub critical_sla_min_days: i32,
    pub pending_outside_ense_count: i64,
    pub pending_outside_ense_requests: Vec<OutsideEnseRequestItem>,
    pub unseen_outside_ense_decisions_count: i64,
    pub my_outside_ense_decisions: Vec<OutsideEnseRequestItem>,
    pub pending_checklist_reopen_count: i64,
    pub pending_checklist_reopen_requests: Vec<ChecklistReopenAlertItem>,
    pub unseen_checklist_reopen_decisions_count: i64,
    pub my_checklist_reopen_decisions: Vec<ChecklistReopenAlertItem>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateMctStatusRequest {
    pub mct_status_code: String,
    pub scheduled_date: Option<NaiveDate>,
    pub scheduled_technician_id: Option<Uuid>,
    pub clear_technician: Option<bool>,
    pub clear_date: Option<bool>,
    pub notes: Option<String>,
    pub was_in_route: Option<bool>,
    pub route_mct_status_id: Option<Uuid>,
    pub is_reschedule: Option<bool>,
    pub allow_exception: Option<bool>,
    pub exception_reason: Option<String>,
    pub counts_toward_quota: Option<bool>,
    pub quota_exempt_reason: Option<String>,
    #[serde(default)]
    pub expected_version: Option<i32>,
}


#[derive(Debug, Deserialize)]
pub struct OrderCategoriesQueryParams {
    pub base: Option<String>,
    pub bases: Option<String>,
    pub base_mode: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub month: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct OrderCategorySummary {
    pub category: String,
    pub total: i64,
    pub programadas: i64,
    pub pendientes: i64,
    pub finalizadas: i64,
    pub anuladas: i64,
}

#[derive(Debug, Deserialize, Default)]
pub struct FieldVisibilityQueryParams {
    pub base: Option<String>,
    pub bases: Option<String>,
    pub base_mode: Option<String>,
    pub order_types: Option<String>,
    pub order_type_mode: Option<String>,
    pub technicians: Option<String>,
    pub technician_mode: Option<String>,
    pub companies: Option<String>,
    pub company_mode: Option<String>,
    pub sectors: Option<String>,
    pub sector_mode: Option<String>,
    pub mct_statuses: Option<String>,
    pub mct_status_mode: Option<String>,
    pub source_systems: Option<String>,
    pub source_system_mode: Option<String>,
    pub scheduled_date: Option<NaiveDate>,
    pub sched_from: Option<String>,
    pub sched_to: Option<String>,
    pub search: Option<String>,
    pub tz_offset_minutes: Option<i32>,
}

#[derive(Debug, Serialize, sqlx::FromRow, Clone)]
pub struct FieldVisibilityOrderRow {
    pub id: Uuid,
    pub customer_code: String,
    pub sequential: Option<String>,
    pub customer_name: Option<String>,
    pub order_type: String,
    pub plan_name: Option<String>,
    pub operation_category: Option<String>,
    pub unified_type_name: Option<String>,
    pub order_reason: Option<String>,
    pub origin_notes: Option<String>,
    pub base_id: Option<Uuid>,
    pub base_code: Option<String>,
    pub base_name: Option<String>,
    pub colonia: Option<String>,
    pub sector_name: Option<String>,
    pub address_detail: Option<String>,
    pub source_system: Option<String>,
    pub jireh_official_status: Option<String>,
    pub jantrar_status_name: Option<String>,
    pub jantrar_status_color: Option<String>,
    pub order_date: NaiveDate,
    pub scheduled_date: Option<NaiveDate>,
    pub scheduled_technician_id: Uuid,
    pub scheduled_technician_name: String,
    pub scheduled_technician_code: Option<String>,
    pub contractor_id: Option<Uuid>,
    pub contractor_name: String,
    pub mct_status_code: Option<String>,
    pub mct_status_name: Option<String>,
    pub mct_status_color: Option<String>,
    pub priority_level: i32,
    pub days_elapsed: i32,
}

#[derive(Debug, Serialize, Clone)]
pub struct FieldVisibilityCompanySummary {
    pub contractor_id: Option<Uuid>,
    pub contractor_name: String,
    pub technicians_count: i64,
    pub orders_count: i64,
}

#[derive(Debug, Serialize, Clone)]
pub struct FieldVisibilityTechSummary {
    pub technician_id: Uuid,
    pub technician_name: String,
    pub technician_code: Option<String>,
    pub contractor_id: Option<Uuid>,
    pub contractor_name: String,
    pub base_name: Option<String>,
    pub orders_count: i64,
}

#[derive(Debug, Serialize, Clone)]
pub struct FieldVisibilityTypeSummary {
    pub order_type: String,
    pub unified_type_name: Option<String>,
    pub orders_count: i64,
}

#[derive(Debug, Serialize, Clone)]
pub struct FieldVisibilityResponse {
    pub generated_at: DateTime<Utc>,
    pub total_orders: i64,
    pub total_technicians: i64,
    pub total_companies: i64,
    pub orders: Vec<FieldVisibilityOrderRow>,
    pub companies_summary: Vec<FieldVisibilityCompanySummary>,
    pub technicians_summary: Vec<FieldVisibilityTechSummary>,
    pub order_types_summary: Vec<FieldVisibilityTypeSummary>,
}


