use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct SystemActivityLogItem {
    pub id: Uuid,
    pub user_id: Option<Uuid>,
    pub actor_username: Option<String>,
    pub actor_full_name: Option<String>,
    pub actor_role_name: Option<String>,
    pub module: String,
    pub action_type: String,
    pub title: String,
    pub details: Option<String>,
    pub work_order_id: Option<Uuid>,
    pub customer_code: Option<String>,
    pub order_sequential: Option<String>,
    pub base_id: Option<Uuid>,
    pub base_name: Option<String>,
    pub source_system: Option<String>,
    pub target_label: Option<String>,
    pub outcome: String,
    pub correlation_id: Option<String>,
    pub before_data: Option<serde_json::Value>,
    pub after_data: Option<serde_json::Value>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct SystemLogModuleCount {
    pub module: String,
    pub count: i64,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct SystemLogActorOption {
    pub id: Uuid,
    pub username: String,
    pub full_name: String,
    pub role_name: Option<String>,
    pub events_count: i64,
}

#[derive(Debug, Deserialize)]
pub struct SystemLogsQueryParams {
    pub module: Option<String>,
    pub user_id: Option<String>,
    pub user_ids: Option<String>,
    pub user_mode: Option<String>,
    pub action_type: Option<String>,
    pub base_id: Option<Uuid>,
    pub bases: Option<String>,
    pub base_mode: Option<String>,
    pub date_from: Option<NaiveDate>,
    pub date_to: Option<NaiveDate>,
    pub search: Option<String>,
    pub page: Option<i64>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct SystemLogsPageResponse {
    pub logs: Vec<SystemActivityLogItem>,
    pub total: i64,
    pub page: i64,
    pub limit: i64,
    pub today_count: i64,
    pub module_counts: Vec<SystemLogModuleCount>,
    pub actors: Vec<SystemLogActorOption>,
}


#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct SlaThresholdSettings {
    pub id: Uuid,
    pub green_max_days: i32,
    pub yellow_max_days: i32,
    pub red_min_days: i32,
    pub enabled_tabs: Vec<String>,
    pub reprogram_alert_enabled: bool,
    pub reprogram_alert_time: String,
    pub reprogram_reminder_minutes: i32,
    pub reprogram_sound_enabled: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateSlaSettingsRequest {
    pub green_max_days: i32,
    pub yellow_max_days: i32,
    pub red_min_days: i32,
    pub enabled_tabs: Vec<String>,
    #[serde(default)]
    pub reprogram_alert_enabled: Option<bool>,
    #[serde(default)]
    pub reprogram_alert_time: Option<String>,
    #[serde(default)]
    pub reprogram_reminder_minutes: Option<i32>,
    #[serde(default)]
    pub reprogram_sound_enabled: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct PriorityConfig {
    pub level: i16,
    pub code: String,
    pub name: String,
    pub color_hex: String,
    pub sort_order: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct UpdatePriorityConfigRequest {
    pub name: String,
    pub color_hex: Option<String>,
}


#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct DashboardSettings {
    pub id: Uuid,
    pub default_top_limit: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateDashboardSettingsRequest {
    pub default_top_limit: i32,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BrandLogoSummary {
    pub id: Uuid,
    pub name: String,
    pub mime_type: String,
    pub width_px: i32,
    pub height_px: i32,
    pub file_size_bytes: i32,
    pub sha256_hex: String,
    pub is_active: bool,
    pub preview_url: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ActiveBrandingResponse {
    pub app_name: String,
    pub brand_name: String,
    pub subtitle: String,
    pub has_custom_logo: bool,
    pub version_tag: String,
    pub active_logo_id: Option<Uuid>,
    pub active_logo_name: Option<String>,
    pub corner_url: String,
    pub tab_icon_url: String,
    pub pwa_192_url: String,
    pub pwa_512_url: String,
    pub pwa_maskable_512_url: String,
    pub manifest_url: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct BrandLogosGalleryResponse {
    pub required_format: String,
    pub required_width_px: i32,
    pub required_height_px: i32,
    pub max_size_bytes: i32,
    pub max_saved_logos: i64,
    pub active_branding: ActiveBrandingResponse,
    pub logos: Vec<BrandLogoSummary>,
}

#[derive(Debug, Deserialize)]
pub struct OperationalResetRequest {
    pub confirm_password: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct OperationalResetResponse {
    pub success: bool,
    pub deleted_outside_requests: u64,
    pub deleted_route_history: u64,
    pub deleted_external_refs: u64,
    pub deleted_work_orders: u64,
    pub deleted_import_batches: u64,
    pub deleted_daily_assignments: u64,
    pub message: String,
}

#[derive(Debug, Deserialize)]
pub struct ExportStateBackupRequest {
    #[serde(default)]
    pub include_users: bool,
    #[serde(default)]
    pub include_orders: bool,
    #[serde(default)]
    pub include_checklists: bool,
    pub confirm_password: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct BackupEntityCounts {
    #[serde(default)]
    pub bases: usize,
    #[serde(default)]
    pub external_systems: usize,
    #[serde(default)]
    pub system_column_mappings: usize,
    #[serde(default)]
    pub jireh_base_mappings: usize,
    #[serde(default)]
    pub contractors: usize,
    #[serde(default)]
    pub contractor_category_limits: usize,
    #[serde(default)]
    pub contractor_quota_groups: usize,
    #[serde(default)]
    pub technicians: usize,
    #[serde(default)]
    pub jireh_technician_mappings: usize,
    #[serde(default)]
    pub sectors: usize,
    #[serde(default)]
    pub jireh_colonia_sectors: usize,
    #[serde(default)]
    pub colonia_locations: usize,
    #[serde(default)]
    pub geocode_cache: usize,
    #[serde(default)]
    pub operation_subcategories: usize,
    #[serde(default)]
    pub order_type_configs: usize,
    #[serde(default)]
    pub mct_tracking_statuses: usize,
    #[serde(default)]
    pub jantrar_order_statuses: usize,
    #[serde(default)]
    pub external_status_mappings: usize,
    #[serde(default)]
    pub origin_admin_queue_patterns: usize,
    #[serde(default)]
    pub priority_configs: usize,
    #[serde(default)]
    pub warranty_scheme_rules: usize,
    #[serde(default)]
    pub brand_logos: usize,
    #[serde(default)]
    pub checklist_audit_types: usize,
    #[serde(default)]
    pub checklist_templates: usize,
    #[serde(default)]
    pub checklist_categories: usize,
    #[serde(default)]
    pub checklist_items: usize,
    #[serde(default)]
    pub checklist_inspections: usize,
    #[serde(default)]
    pub checklist_inspection_answers: usize,
    #[serde(default)]
    pub checklist_inspection_assistants: usize,
    #[serde(default)]
    pub checklist_attachments: usize,
    #[serde(default)]
    pub checklist_inspection_logs: usize,
    #[serde(default)]
    pub roles: usize,
    #[serde(default)]
    pub users: usize,
    #[serde(default)]
    pub user_bases: usize,
    #[serde(default)]
    pub user_systems: usize,
    #[serde(default)]
    pub import_batches: usize,
    #[serde(default)]
    pub work_orders: usize,
    #[serde(default)]
    pub external_order_references: usize,
    #[serde(default)]
    pub work_order_logs: usize,
    #[serde(default)]
    pub outside_ense_requests: usize,
    #[serde(default)]
    pub technician_route_history: usize,
    #[serde(default)]
    pub technician_daily_assignments: usize,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct BackupManifest {
    pub format: String,
    pub format_version: u32,
    pub app_version: String,
    pub schema_migrations_max: i64,
    pub exported_at: DateTime<Utc>,
    pub exported_by_username: String,
    pub includes_config_catalogs: bool,
    pub includes_users_roles: bool,
    pub includes_work_orders: bool,
    #[serde(default)]
    pub includes_checklists: bool,
    pub payload_sha256: String,
    #[serde(default)]
    pub assets_sha256: std::collections::BTreeMap<String, String>,
    pub counts: BackupEntityCounts,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct BackupTargetCounts {
    pub work_orders: i64,
    pub bases: i64,
    pub technicians: i64,
    pub sectors: i64,
    pub users: i64,
    #[serde(default)]
    pub checklist_templates: i64,
    #[serde(default)]
    pub checklist_inspections: i64,
    #[serde(default)]
    pub existing_aux_orders_count: i64,
    #[serde(default)]
    pub existing_aux_checklists_count: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct BackupInspectResponse {
    pub manifest: BackupManifest,
    pub current_schema_migrations_max: i64,
    pub compatible: bool,
    pub compatibility_note: String,
    pub target_current_counts: BackupTargetCounts,
    pub can_replace_catalogs_cleanly: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BackupRestoreResponse {
    pub success: bool,
    pub message: String,
    pub restored_config: bool,
    pub restored_users: bool,
    pub restored_orders: bool,
    #[serde(default)]
    pub restored_checklists: bool,
    pub replaced_existing_orders: bool,
    #[serde(default)]
    pub replaced_existing_checklists: bool,
    pub counts: BackupEntityCounts,
}


