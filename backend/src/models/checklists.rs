use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct ChecklistItemView {
    pub id: Uuid,
    pub template_id: Uuid,
    pub category_id: Uuid,
    pub label: String,
    pub points: i32,
    pub expected_quantity: i32,
    pub is_critical: bool,
    pub require_photo: bool,
    pub is_active: bool,
    pub sort_order: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ChecklistCategoryView {
    pub id: Uuid,
    pub template_id: Uuid,
    pub name: String,
    pub sort_order: i32,
    pub total_points: i64,
    pub items: Vec<ChecklistItemView>,
}

#[derive(Debug, Serialize, Deserialize, Clone, sqlx::FromRow)]
pub struct ChecklistAuditType {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub color: String,
    pub description: Option<String>,
    pub is_active: bool,
    pub sort_order: i32,
    pub templates_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct ChecklistAuditTypesQuery {
    pub include_inactive: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct CreateChecklistAuditTypeRequest {
    pub name: String,
    pub code: Option<String>,
    pub color: Option<String>,
    pub description: Option<String>,
    pub sort_order: Option<i32>,
    pub is_active: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateChecklistAuditTypeRequest {
    pub name: String,
    pub code: Option<String>,
    pub color: Option<String>,
    pub description: Option<String>,
    pub sort_order: Option<i32>,
    pub is_active: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ChecklistTemplateView {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub audit_type_id: Option<Uuid>,
    pub audit_type_name: Option<String>,
    pub audit_type_color: Option<String>,
    pub category_tag: String,
    pub description: Option<String>,
    pub pass_score_pct: i32,
    pub max_photos: i32,
    pub allow_na: bool,
    pub track_quantities: bool,
    pub allow_assistants: bool,
    pub allow_absent_zero: bool,
    pub is_active: bool,
    pub sort_order: i32,
    pub total_points: i64,
    pub active_items_count: i64,
    pub critical_items_count: i64,
    pub inspections_count: i64,
    pub categories: Vec<ChecklistCategoryView>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct ChecklistTemplatesQuery {
    pub include_inactive: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct CreateChecklistTemplateRequest {
    pub name: String,
    pub audit_type_id: Option<Uuid>,
    pub category_tag: Option<String>,
    pub description: Option<String>,
    pub pass_score_pct: Option<i32>,
    pub max_photos: Option<i32>,
    pub allow_na: Option<bool>,
    pub track_quantities: Option<bool>,
    pub allow_assistants: Option<bool>,
    pub allow_absent_zero: Option<bool>,
    pub is_active: Option<bool>,
    pub sort_order: Option<i32>,
    pub starter_category_name: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateChecklistTemplateRequest {
    pub name: String,
    pub audit_type_id: Option<Uuid>,
    pub category_tag: Option<String>,
    pub description: Option<String>,
    pub pass_score_pct: Option<i32>,
    pub max_photos: Option<i32>,
    pub allow_na: Option<bool>,
    pub track_quantities: Option<bool>,
    pub allow_assistants: Option<bool>,
    pub allow_absent_zero: Option<bool>,
    pub is_active: Option<bool>,
    pub sort_order: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct CreateChecklistCategoryRequest {
    pub name: String,
    pub sort_order: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateChecklistCategoryRequest {
    pub name: String,
    pub sort_order: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct CreateChecklistItemRequest {
    pub label: String,
    pub points: Option<i32>,
    pub expected_quantity: Option<i32>,
    pub is_critical: Option<bool>,
    pub require_photo: Option<bool>,
    pub is_active: Option<bool>,
    pub sort_order: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateChecklistItemRequest {
    pub label: String,
    pub points: Option<i32>,
    pub expected_quantity: Option<i32>,
    pub is_critical: Option<bool>,
    pub require_photo: Option<bool>,
    pub is_active: Option<bool>,
    pub sort_order: Option<i32>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ChecklistAnswerInput {
    pub item_id: Uuid,
    pub state: String,
    pub note: Option<String>,
    pub actual_quantity: Option<i32>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ChecklistInspectionAssistantInput {
    pub technician_id: Uuid,
    pub attendance_status: Option<String>,
    pub absence_note: Option<String>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ChecklistPhotoMetaInput {
    pub caption: Option<String>,
    pub item_id: Option<Uuid>,
    pub original_size_bytes: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct CreateChecklistInspectionPayload {
    pub template_id: Uuid,
    pub technician_id: Uuid,
    pub base_id: Option<Uuid>,
    pub inspection_date: Option<String>,
    pub vehicle_plate: Option<String>,
    pub general_notes: Option<String>,
    #[serde(default)]
    pub assistant_ids: Vec<Uuid>,
    #[serde(default)]
    pub assistants: Option<Vec<ChecklistInspectionAssistantInput>>,
    #[serde(default)]
    pub is_absent: Option<bool>,
    pub answers: Vec<ChecklistAnswerInput>,
    #[serde(default)]
    pub photo_meta: Vec<ChecklistPhotoMetaInput>,
}

#[derive(Debug, Deserialize)]
pub struct StartChecklistInspectionRequest {
    pub template_id: Uuid,
    pub technician_id: Uuid,
    pub base_id: Option<Uuid>,
    pub inspection_date: Option<String>,
    pub vehicle_plate: Option<String>,
    #[serde(default)]
    pub assistant_ids: Vec<Uuid>,
    #[serde(default)]
    pub assistants: Option<Vec<ChecklistInspectionAssistantInput>>,
    #[serde(default)]
    pub is_absent: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct CheckExistingInspectionQuery {
    pub template_id: Uuid,
    pub technician_id: Uuid,
    pub inspection_date: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct CheckExistingInspectionResponse {
    pub exists: bool,
    pub existing_id: Option<Uuid>,
    pub workflow_status: Option<String>,
    pub reopen_request_status: Option<String>,
    pub inspector_name: Option<String>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ChecklistAttachmentItemUpdate {
    pub attachment_id: Uuid,
    pub item_id: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
pub struct SaveChecklistInspectionPayload {
    pub vehicle_plate: Option<String>,
    pub general_notes: Option<String>,
    #[serde(default)]
    pub assistant_ids: Option<Vec<Uuid>>,
    #[serde(default)]
    pub assistants: Option<Vec<ChecklistInspectionAssistantInput>>,
    #[serde(default)]
    pub is_absent: Option<bool>,
    pub answers: Vec<ChecklistAnswerInput>,
    #[serde(default)]
    pub photo_meta: Vec<ChecklistPhotoMetaInput>,
    #[serde(default)]
    pub removed_attachment_ids: Vec<Uuid>,
    #[serde(default)]
    pub attachment_item_updates: Vec<ChecklistAttachmentItemUpdate>,
    #[serde(default)]
    pub conclude: bool,
    #[serde(default)]
    pub expected_version: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct RequestReopenInspectionPayload {
    pub reason: String,
    #[serde(default)]
    pub expected_version: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct ReviewReopenInspectionPayload {
    pub decision: String,
    pub note: Option<String>,
    #[serde(default)]
    pub expected_version: Option<i32>,
}

#[derive(Debug, Deserialize, Default)]
pub struct DeleteChecklistInspectionQuery {
    pub expected_version: Option<i32>,
}

#[derive(Debug, Deserialize, Default)]
pub struct ChecklistInspectionsQuery {
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub search: Option<String>,
    pub bases: Option<String>,
    pub base_mode: Option<String>,
    pub technician_id: Option<Uuid>,
    pub contractor_id: Option<Uuid>,
    pub audit_type_id: Option<Uuid>,
    pub template_id: Option<Uuid>,
    pub result_status: Option<String>,
    pub workflow_status: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
}

#[derive(Debug, Serialize, sqlx::FromRow, Clone)]
pub struct ChecklistInspectionSummary {
    pub id: Uuid,
    pub template_id: Option<Uuid>,
    pub template_name: String,
    pub template_category_tag: String,
    pub audit_type_id: Option<Uuid>,
    pub audit_type_color: Option<String>,
    pub track_quantities: bool,
    pub allow_assistants: bool,
    pub allow_absent_zero: bool,
    pub is_absent: bool,
    pub pass_score_snapshot: i32,
    pub technician_id: Uuid,
    pub technician_name: String,
    pub technician_crew_role: String,
    pub assistants_count: i64,
    pub absent_assistants_count: i64,
    pub assistants_summary: Option<String>,
    pub base_id: Option<Uuid>,
    pub base_name: Option<String>,
    pub contractor_id: Option<Uuid>,
    pub contractor_name: Option<String>,
    pub inspector_user_id: Option<Uuid>,
    pub inspector_name: String,
    pub vehicle_plate: Option<String>,
    pub inspection_date: NaiveDate,
    pub earned_points: i32,
    pub max_points: i32,
    pub score_pct: f64,
    pub result_status: String,
    pub workflow_status: String,
    pub started_at: DateTime<Utc>,
    pub concluded_at: Option<DateTime<Utc>>,
    pub concluded_by_name: Option<String>,
    pub reopen_request_status: Option<String>,
    pub reopen_requested_by_name: Option<String>,
    pub reopen_requested_at: Option<DateTime<Utc>>,
    pub reopen_request_reason: Option<String>,
    pub reopen_reviewed_by_name: Option<String>,
    pub reopen_reviewed_at: Option<DateTime<Utc>>,
    pub reopen_review_note: Option<String>,
    pub critical_failed_count: i32,
    pub minor_count: i32,
    pub obs_count: i32,
    pub fail_count: i32,
    pub pass_count: i32,
    pub na_count: i32,
    pub attachments_count: i64,
    pub general_notes: Option<String>,
    pub version: i32,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Clone)]
pub struct ChecklistInspectionsKpis {
    pub total_inspections: i64,
    pub distinct_technicians: i64,
    pub avg_score_pct: f64,
    pub approved_count: i64,
    pub approved_obs_count: i64,
    pub below_goal_count: i64,
    pub critical_fail_count: i64,
    pub absent_count: i64,
    pub total_attachments: i64,
    pub in_progress_count: i64,
    pub pending_reopen_count: i64,
}

#[derive(Debug, Serialize, sqlx::FromRow, Clone)]
pub struct ChecklistTechnicianRankingRow {
    pub technician_id: Uuid,
    pub technician_name: String,
    pub base_name: Option<String>,
    pub contractor_name: Option<String>,
    pub inspections_count: i64,
    pub avg_score_pct: f64,
    pub approved_count: i64,
    pub critical_fail_count: i64,
    pub below_goal_count: i64,
    pub absent_count: i64,
    pub last_inspection_date: NaiveDate,
}

#[derive(Debug, Serialize, Clone)]
pub struct ChecklistInspectionsListResponse {
    pub items: Vec<ChecklistInspectionSummary>,
    pub total_count: i64,
    pub page: i64,
    pub page_size: i64,
    pub total_pages: i64,
    pub kpis: ChecklistInspectionsKpis,
    pub ranking: Vec<ChecklistTechnicianRankingRow>,
}

#[derive(Debug, Serialize, sqlx::FromRow, Clone)]
pub struct ChecklistInspectionAnswerView {
    pub id: Uuid,
    pub category_name: String,
    pub item_id: Option<Uuid>,
    pub item_label: String,
    pub points_possible: i32,
    pub points_earned: f64,
    pub expected_quantity: Option<i32>,
    pub actual_quantity: Option<i32>,
    pub quantity_diff: Option<i32>,
    pub is_critical: bool,
    pub require_photo: bool,
    pub state: String,
    pub note: Option<String>,
    pub sort_order: i32,
}

#[derive(Debug, Serialize, Clone)]
pub struct ChecklistCategoryScoreView {
    pub category_name: String,
    pub earned_points: i32,
    pub max_points: i32,
    pub score_pct: f64,
}

#[derive(Debug, Serialize, sqlx::FromRow, Clone)]
pub struct ChecklistInspectionLogView {
    pub id: Uuid,
    pub inspection_id: Uuid,
    pub action_type: String,
    pub title: String,
    pub details: Option<String>,
    pub actor_user_id: Option<Uuid>,
    pub actor_name: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Clone)]
pub struct ChecklistAttachmentMeta {
    pub id: Uuid,
    pub item_id: Option<Uuid>,
    pub caption: Option<String>,
    pub mime_type: String,
    pub width_px: i32,
    pub height_px: i32,
    pub file_size_bytes: i32,
    pub original_size_bytes: Option<i32>,
    pub preview_url: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, sqlx::FromRow, Clone)]
pub struct ChecklistInspectionAssistantView {
    pub id: Uuid,
    pub technician_id: Option<Uuid>,
    pub technician_name: String,
    pub crew_role: String,
    pub attendance_status: String,
    pub absence_note: Option<String>,
}

#[derive(Debug, Serialize, Clone)]
pub struct ChecklistInspectionDetail {
    pub inspection: ChecklistInspectionSummary,
    pub answers: Vec<ChecklistInspectionAnswerView>,
    pub attachments: Vec<ChecklistAttachmentMeta>,
    pub assistants: Vec<ChecklistInspectionAssistantView>,
    pub category_scores: Vec<ChecklistCategoryScoreView>,
    pub logs: Vec<ChecklistInspectionLogView>,
}
