use axum::http::StatusCode;
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read, Write};
use uuid::Uuid;

use crate::models::{BackupEntityCounts, BackupManifest};
use crate::services::png_validator::{
    validate_png_dimensions, BRAND_LOGO_PWA_192_DIM, BRAND_LOGO_REQUIRED_DIM,
};

pub const BACKUP_FORMAT_ID: &str = "ORDEXA_STATE_BACKUP";
pub const BACKUP_FORMAT_VERSION: u32 = 1;
pub const BACKUP_UPLOAD_BODY_LIMIT: usize = 100 * 1024 * 1024; // 100 MiB ZIP comprimido
pub const MAX_BACKUP_MANIFEST_BYTES: u64 = 1024 * 1024; // 1 MiB
pub const MAX_BACKUP_JSON_BYTES: u64 = 256 * 1024 * 1024; // 256 MiB JSON descomprimido
pub const MAX_BACKUP_ASSET_BYTES: u64 = 3 * 1024 * 1024; // 3 MiB por imagen PNG
pub const MAX_BACKUP_ZIP_ENTRIES: usize = 128;

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupBase {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupExternalSystem {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    pub is_default: bool,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub detected_headers: Option<serde_json::Value>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupSystemColumnMapping {
    pub id: Uuid,
    pub system_id: Uuid,
    pub source_column_name: String,
    pub target_field_key: String,
    pub is_required: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupJirehBaseMapping {
    pub id: Uuid,
    pub jireh_branch_name: String,
    pub base_id: Option<Uuid>,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
    pub source_system: String,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupContractor {
    pub id: Uuid,
    pub name: String,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub allow_mixed_categories: bool,
    pub allow_mct_exceptions: bool,
    pub default_daily_limit: Option<i32>,
    pub warranty_category_codes: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupContractorCategoryLimit {
    pub id: Uuid,
    pub contractor_id: Uuid,
    pub category_code: String,
    pub daily_max_orders: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupContractorQuotaGroup {
    pub id: Uuid,
    pub contractor_id: Uuid,
    pub code: String,
    pub name: String,
    pub daily_max_orders: i32,
    pub category_codes: Vec<String>,
    pub is_catch_all: bool,
    pub sort_order: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

fn default_crew_role() -> String {
    "LIDER".to_string()
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupTechnician {
    pub id: Uuid,
    pub code: Option<String>,
    pub full_name: String,
    pub base_id: Option<Uuid>,
    pub contractor_id: Option<Uuid>,
    pub phone: Option<String>,
    pub is_active: bool,
    #[serde(default = "default_crew_role")]
    pub crew_role: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub default_category_code: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupJirehTechnicianMapping {
    pub id: Uuid,
    pub jireh_tech_name: String,
    pub technician_id: Uuid,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupSector {
    pub id: Uuid,
    pub name: String,
    pub code: Option<String>,
    pub description: Option<String>,
    pub is_active: bool,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
    pub base_id: Uuid,
    pub color_hex: String,
    pub fill_opacity: f64,
    pub polygon_geojson: Option<serde_json::Value>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupJirehColoniaSector {
    pub id: Uuid,
    pub colonia_name: String,
    pub sector_id: Uuid,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupColoniaLocation {
    pub id: Uuid,
    pub colonia_name: String,
    pub base_id: Option<Uuid>,
    pub latitude: f64,
    pub longitude: f64,
    pub source: String,
    pub created_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupGeocodeCache {
    pub cache_key: String,
    pub colonia_normalized: String,
    pub city_normalized: String,
    pub query_text: String,
    pub provider: String,
    pub found: bool,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub display_name: Option<String>,
    pub hit_count: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupOperationSubcategory {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub color: String,
    pub description: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupOrderTypeConfig {
    pub id: Uuid,
    pub name: String,
    pub is_ense_applicable: bool,
    pub description: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub operation_category: Option<String>,
    #[serde(default)]
    pub unified_type_name: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupMctStatus {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub color_hex: String,
    pub is_final: bool,
    pub sort_order: i32,
    pub created_at: DateTime<Utc>,
    pub target_tab: String,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupJantrarOrderStatus {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub color_hex: String,
    pub target_tab: String,
    pub description: Option<String>,
    pub is_system: bool,
    pub sort_order: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupExternalStatusMapping {
    pub id: Uuid,
    pub source_system: String,
    pub external_status_name: String,
    pub mct_status_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub operational_category: Option<String>,
    pub jantrar_status_id: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupOriginAdminQueuePattern {
    pub id: Uuid,
    pub pattern: String,
    pub match_mode: String,
    pub description: Option<String>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupSlaSettings {
    pub id: Uuid,
    pub green_max_days: i32,
    pub yellow_max_days: i32,
    pub red_min_days: i32,
    pub enabled_tabs: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub reprogram_alert_enabled: bool,
    pub reprogram_alert_time: String,
    pub reprogram_reminder_minutes: i32,
    pub reprogram_sound_enabled: bool,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupDashboardSettings {
    pub id: Uuid,
    pub default_top_limit: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupPriorityConfig {
    pub level: i16,
    pub code: String,
    pub name: String,
    pub color_hex: String,
    pub sort_order: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupWarrantyPolicySettings {
    pub id: Uuid,
    pub default_warranty_days: i32,
    pub use_execution_date_anchor: bool,
    pub updated_by_user_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupWarrantySchemeRule {
    pub id: Uuid,
    pub from_category_code: String,
    pub to_category_code: String,
    pub custom_max_days: Option<i32>,
    pub require_executed_previous: bool,
    pub priority_order: i32,
    pub is_active: bool,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct BackupBrandLogoMeta {
    pub id: Uuid,
    pub name: String,
    pub mime_type: String,
    pub width_px: i32,
    pub height_px: i32,
    pub file_size_bytes: i32,
    pub sha256_hex: String,
    pub is_active: bool,
    pub uploaded_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub image_asset_path: String,
    pub icon_192_asset_path: Option<String>,
    pub icon_maskable_512_asset_path: Option<String>,
}

#[derive(Debug, sqlx::FromRow, Clone)]
pub struct BackupBrandLogoRow {
    pub id: Uuid,
    pub name: String,
    pub mime_type: String,
    pub width_px: i32,
    pub height_px: i32,
    pub file_size_bytes: i32,
    pub image_data: Vec<u8>,
    pub icon_192_data: Option<Vec<u8>>,
    pub icon_maskable_512_data: Option<Vec<u8>>,
    pub sha256_hex: String,
    pub is_active: bool,
    pub uploaded_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupRole {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    pub created_at: DateTime<Utc>,
    pub department: String,
    pub company_scope: String,
    pub hierarchy_rank: i32,
    pub color_hex: String,
    pub can_view_security_module: bool,
    pub can_manage_roles: bool,
    pub can_manage_users: bool,
    pub can_assign_bases: bool,
    pub is_system: bool,
    pub is_active: bool,
    pub permissions: serde_json::Value,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupUser {
    pub id: Uuid,
    pub username: String,
    pub full_name: String,
    pub email: Option<String>,
    pub password_hash: String,
    pub role_id: Uuid,
    pub base_id: Option<Uuid>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub job_title: Option<String>,
    pub department: Option<String>,
    pub phone: Option<String>,
    pub all_bases: bool,
    pub must_change_password: bool,
    pub last_login_at: Option<DateTime<Utc>>,
    pub created_by: Option<Uuid>,
    pub all_systems: bool,
    pub theme_id: String,
    pub theme_mode: String,
    pub ui_preferences: serde_json::Value,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupUserBase {
    pub user_id: Uuid,
    pub base_id: Uuid,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupUserSystem {
    pub user_id: Uuid,
    pub system_id: Uuid,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupImportBatch {
    pub id: Uuid,
    pub user_id: Option<Uuid>,
    pub file_name: String,
    pub source_system: String,
    pub total_records: i32,
    pub new_records: i32,
    pub updated_records: i32,
    pub error_count: i32,
    pub status: String,
    pub details: Option<serde_json::Value>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupWorkOrder {
    pub id: Uuid,
    pub internal_number: i64,
    pub customer_code: String,
    pub sequential: String,
    pub customer_name: Option<String>,
    pub phone_primary: Option<String>,
    pub phone_secondary: Option<String>,
    pub base_id: Option<Uuid>,
    pub sector: Option<String>,
    pub colonia: Option<String>,
    pub address_detail: Option<String>,
    pub order_type: String,
    pub order_reason: Option<String>,
    pub origin_registered_at: Option<DateTime<Utc>>,
    pub jireh_official_status: Option<String>,
    pub jireh_official_tech: Option<String>,
    pub jireh_completed_at: Option<DateTime<Utc>>,
    pub scheduled_date: Option<NaiveDate>,
    pub scheduled_technician_id: Option<Uuid>,
    pub mct_status_id: Option<Uuid>,
    pub priority_level: i32,
    pub last_import_batch_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub plan_name: Option<String>,
    pub origin_visit_date: Option<NaiveDate>,
    pub identification: Option<String>,
    pub equipment_details: Option<String>,
    pub nap: Option<String>,
    pub poste: Option<String>,
    pub origin_notes: Option<String>,
    pub sectorization: Option<String>,
    pub jireh_sucursal: Option<String>,
    pub is_excluded_from_ense: bool,
    pub exclusion_reason: Option<String>,
    pub excluded_at: Option<DateTime<Utc>>,
    pub source_system: String,
    pub counts_toward_quota: bool,
    pub quota_exempt_reason: Option<String>,
    pub resolved_tab: String,
    pub resolved_category: Option<String>,
    pub resolved_sector_id: Option<Uuid>,
    pub resolved_jireh_tech_id: Option<Uuid>,
    pub order_date: Option<NaiveDate>,
    pub search_text: Option<String>,
    pub version: i32,
    pub warranty_audit_status: String,
    pub warranty_audit_notes: Option<String>,
    pub warranty_audited_at: Option<DateTime<Utc>>,
    pub warranty_audited_by: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupExternalOrderReference {
    pub id: Uuid,
    pub work_order_id: Uuid,
    pub source_system: String,
    pub external_customer_code: String,
    pub external_sequential: String,
    pub raw_payload: Option<serde_json::Value>,
    pub first_seen_at: DateTime<Utc>,
    pub last_seen_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupWorkOrderLog {
    pub id: Uuid,
    pub work_order_id: Uuid,
    pub user_id: Option<Uuid>,
    pub action_type: String,
    pub title: String,
    pub notes: Option<String>,
    pub previous_state: Option<serde_json::Value>,
    pub new_state: Option<serde_json::Value>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupOutsideEnseRequest {
    pub id: Uuid,
    pub batch_id: Uuid,
    pub work_order_id: Uuid,
    pub requested_by_user_id: Uuid,
    #[serde(default)]
    pub requested_by_username: Option<String>,
    pub request_reason: String,
    pub status: String,
    pub reviewed_by_user_id: Option<Uuid>,
    pub review_note: Option<String>,
    pub reviewed_at: Option<DateTime<Utc>>,
    pub requester_seen_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupTechnicianRouteHistory {
    pub id: Uuid,
    pub work_order_id: Uuid,
    pub technician_id: Uuid,
    pub route_date: NaiveDate,
    pub outcome: String,
    pub mct_status_id: Option<Uuid>,
    pub mct_label_snapshot: Option<String>,
    pub notes: Option<String>,
    pub is_valid: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub counts_toward_quota: bool,
    pub quota_exempt_reason: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BackupTechnicianDailyAssignment {
    pub id: Uuid,
    pub technician_id: Uuid,
    pub work_date: NaiveDate,
    pub assigned_category_code: Option<String>,
    pub role_source: String,
    pub adjusted_quota: Option<i32>,
    pub shortage_justified: bool,
    pub shortage_justification_note: Option<String>,
    pub justified_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, Default, Clone)]
pub struct BackupStatePayload {
    pub bases: Vec<BackupBase>,
    pub external_systems: Vec<BackupExternalSystem>,
    pub system_column_mappings: Vec<BackupSystemColumnMapping>,
    pub jireh_base_mappings: Vec<BackupJirehBaseMapping>,
    pub contractors: Vec<BackupContractor>,
    pub contractor_category_limits: Vec<BackupContractorCategoryLimit>,
    pub contractor_quota_groups: Vec<BackupContractorQuotaGroup>,
    pub technicians: Vec<BackupTechnician>,
    pub jireh_technician_mappings: Vec<BackupJirehTechnicianMapping>,
    pub sectors: Vec<BackupSector>,
    pub jireh_colonia_sectors: Vec<BackupJirehColoniaSector>,
    pub colonia_locations: Vec<BackupColoniaLocation>,
    pub geocode_cache: Vec<BackupGeocodeCache>,
    pub operation_subcategories: Vec<BackupOperationSubcategory>,
    pub order_type_configs: Vec<BackupOrderTypeConfig>,
    pub mct_tracking_statuses: Vec<BackupMctStatus>,
    pub jantrar_order_statuses: Vec<BackupJantrarOrderStatus>,
    pub external_status_mappings: Vec<BackupExternalStatusMapping>,
    pub origin_admin_queue_patterns: Vec<BackupOriginAdminQueuePattern>,
    pub sla_threshold_settings: Vec<BackupSlaSettings>,
    pub dashboard_settings: Vec<BackupDashboardSettings>,
    pub priority_configs: Vec<BackupPriorityConfig>,
    pub warranty_policy_settings: Vec<BackupWarrantyPolicySettings>,
    pub warranty_scheme_rules: Vec<BackupWarrantySchemeRule>,
    pub brand_logos: Vec<BackupBrandLogoMeta>,
    #[serde(default)]
    pub roles: Vec<BackupRole>,
    #[serde(default)]
    pub users: Vec<BackupUser>,
    #[serde(default)]
    pub user_bases: Vec<BackupUserBase>,
    #[serde(default)]
    pub user_systems: Vec<BackupUserSystem>,
    #[serde(default)]
    pub import_batches: Vec<BackupImportBatch>,
    #[serde(default)]
    pub work_orders: Vec<BackupWorkOrder>,
    #[serde(default)]
    pub external_order_references: Vec<BackupExternalOrderReference>,
    #[serde(default)]
    pub work_order_logs: Vec<BackupWorkOrderLog>,
    #[serde(default)]
    pub outside_ense_requests: Vec<BackupOutsideEnseRequest>,
    #[serde(default)]
    pub technician_route_history: Vec<BackupTechnicianRouteHistory>,
    #[serde(default)]
    pub technician_daily_assignments: Vec<BackupTechnicianDailyAssignment>,
}

#[derive(Debug, Clone)]
pub struct ParsedStateBackup {
    pub manifest: BackupManifest,
    pub state: BackupStatePayload,
    pub assets: HashMap<String, Vec<u8>>,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn compute_counts(state: &BackupStatePayload) -> BackupEntityCounts {
    BackupEntityCounts {
        bases: state.bases.len(),
        external_systems: state.external_systems.len(),
        system_column_mappings: state.system_column_mappings.len(),
        jireh_base_mappings: state.jireh_base_mappings.len(),
        contractors: state.contractors.len(),
        contractor_category_limits: state.contractor_category_limits.len(),
        contractor_quota_groups: state.contractor_quota_groups.len(),
        technicians: state.technicians.len(),
        jireh_technician_mappings: state.jireh_technician_mappings.len(),
        sectors: state.sectors.len(),
        jireh_colonia_sectors: state.jireh_colonia_sectors.len(),
        colonia_locations: state.colonia_locations.len(),
        geocode_cache: state.geocode_cache.len(),
        operation_subcategories: state.operation_subcategories.len(),
        order_type_configs: state.order_type_configs.len(),
        mct_tracking_statuses: state.mct_tracking_statuses.len(),
        jantrar_order_statuses: state.jantrar_order_statuses.len(),
        external_status_mappings: state.external_status_mappings.len(),
        origin_admin_queue_patterns: state.origin_admin_queue_patterns.len(),
        priority_configs: state.priority_configs.len(),
        warranty_scheme_rules: state.warranty_scheme_rules.len(),
        brand_logos: state.brand_logos.len(),
        roles: state.roles.len(),
        users: state.users.len(),
        user_bases: state.user_bases.len(),
        user_systems: state.user_systems.len(),
        import_batches: state.import_batches.len(),
        work_orders: state.work_orders.len(),
        external_order_references: state.external_order_references.len(),
        work_order_logs: state.work_order_logs.len(),
        outside_ense_requests: state.outside_ense_requests.len(),
        technician_route_history: state.technician_route_history.len(),
        technician_daily_assignments: state.technician_daily_assignments.len(),
    }
}

fn validate_safe_zip_entry_name(name: &str) -> Result<(), (StatusCode, String)> {
    if name.is_empty()
        || name.starts_with('/')
        || name.starts_with('\\')
        || name.contains("..")
        || name.contains('\\')
        || name.contains('\0')
        || name.contains(':')
    {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("Entrada ZIP insegura o inválida en respaldo: '{}'", name),
        ));
    }
    Ok(())
}

pub fn build_backup_zip_sync(
    schema_migrations_max: i64,
    exported_by_username: String,
    includes_users_roles: bool,
    includes_work_orders: bool,
    mut state: BackupStatePayload,
    brand_rows: Vec<BackupBrandLogoRow>,
) -> Result<Vec<u8>, (StatusCode, String)> {
    let mut assets_sha256: BTreeMap<String, String> = BTreeMap::new();
    let mut asset_entries: Vec<(String, Vec<u8>)> = Vec::new();
    state.brand_logos.clear();

    for row in brand_rows {
        let p512 = format!("assets/brand/{}_512.png", row.id);
        assets_sha256.insert(p512.clone(), sha256_hex(&row.image_data));
        asset_entries.push((p512.clone(), row.image_data));

        let p192 = row.icon_192_data.map(|bytes| {
            let p = format!("assets/brand/{}_192.png", row.id);
            assets_sha256.insert(p.clone(), sha256_hex(&bytes));
            asset_entries.push((p.clone(), bytes));
            p
        });

        let pmask = row.icon_maskable_512_data.map(|bytes| {
            let p = format!("assets/brand/{}_maskable.png", row.id);
            assets_sha256.insert(p.clone(), sha256_hex(&bytes));
            asset_entries.push((p.clone(), bytes));
            p
        });

        state.brand_logos.push(BackupBrandLogoMeta {
            id: row.id,
            name: row.name,
            mime_type: row.mime_type,
            width_px: row.width_px,
            height_px: row.height_px,
            file_size_bytes: row.file_size_bytes,
            sha256_hex: row.sha256_hex,
            is_active: row.is_active,
            uploaded_by: row.uploaded_by,
            created_at: row.created_at,
            updated_at: row.updated_at,
            image_asset_path: p512,
            icon_192_asset_path: p192,
            icon_maskable_512_asset_path: pmask,
        });
    }

    let state_json = serde_json::to_vec(&state).map_err(|e| {
        crate::errors::internal_err("build_backup_zip serialize state", e)
    })?;
    let payload_sha256 = sha256_hex(&state_json);
    let counts = compute_counts(&state);

    let manifest = BackupManifest {
        format: BACKUP_FORMAT_ID.to_string(),
        format_version: BACKUP_FORMAT_VERSION,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        schema_migrations_max,
        exported_at: Utc::now(),
        exported_by_username,
        includes_config_catalogs: true,
        includes_users_roles,
        includes_work_orders,
        payload_sha256,
        assets_sha256,
        counts,
    };

    let manifest_json = serde_json::to_vec_pretty(&manifest).map_err(|e| {
        crate::errors::internal_err("build_backup_zip serialize manifest", e)
    })?;

    let mut out = Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut out);
        let json_opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let png_opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);

        zw.start_file("manifest.json", json_opts)
            .map_err(|e| crate::errors::internal_err("backup zip manifest start", e))?;
        zw.write_all(&manifest_json)
            .map_err(|e| crate::errors::internal_err("backup zip manifest write", e))?;

        zw.start_file("state.json", json_opts)
            .map_err(|e| crate::errors::internal_err("backup zip state start", e))?;
        zw.write_all(&state_json)
            .map_err(|e| crate::errors::internal_err("backup zip state write", e))?;

        for (path, bytes) in asset_entries {
            zw.start_file(&path, png_opts)
                .map_err(|e| crate::errors::internal_err("backup zip asset start", e))?;
            zw.write_all(&bytes)
                .map_err(|e| crate::errors::internal_err("backup zip asset write", e))?;
        }

        zw.finish()
            .map_err(|e| crate::errors::internal_err("backup zip finish", e))?;
    }

    Ok(out.into_inner())
}

fn read_bounded_zip_entry<R: Read>(
    reader: R,
    declared_size: u64,
    max_bytes: u64,
    entry_label: &str,
) -> Result<Vec<u8>, (StatusCode, String)> {
    if declared_size > max_bytes {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "La entrada '{}' del respaldo supera el límite permitido ({} MB).",
                entry_label,
                max_bytes / (1024 * 1024)
            ),
        ));
    }

    let mut buf = Vec::new();
    reader
        .take(max_bytes + 1)
        .read_to_end(&mut buf)
        .map_err(|e| {
            (
                StatusCode::BAD_REQUEST,
                format!("No se pudo leer '{}' dentro del respaldo ZIP: {}", entry_label, e),
            )
        })?;
    if (buf.len() as u64) > max_bytes {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "La entrada '{}' descomprimida excede el límite seguro permitido.",
                entry_label
            ),
        ));
    }
    Ok(buf)
}

pub fn parse_and_verify_backup_zip_sync(
    bytes: &[u8],
) -> Result<ParsedStateBackup, (StatusCode, String)> {
    if bytes.len() < 4 || &bytes[0..4] != b"PK\x03\x04" {
        return Err((
            StatusCode::BAD_REQUEST,
            "Archivo inválido: se requiere un paquete de respaldo .zip de ORDEXA.".to_string(),
        ));
    }
    if bytes.len() > BACKUP_UPLOAD_BODY_LIMIT {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            "El archivo de respaldo supera el límite máximo permitido (100 MB).".to_string(),
        ));
    }

    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            format!("El archivo no es un ZIP válido o está dañado: {}", e),
        )
    })?;

    if archive.len() > MAX_BACKUP_ZIP_ENTRIES {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "El respaldo contiene demasiadas entradas ({} > {}).",
                archive.len(),
                MAX_BACKUP_ZIP_ENTRIES
            ),
        ));
    }

    let mut manifest_bytes: Option<Vec<u8>> = None;
    let mut state_bytes: Option<Vec<u8>> = None;
    let mut assets: HashMap<String, Vec<u8>> = HashMap::new();

    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|e| {
            (
                StatusCode::BAD_REQUEST,
                format!("Error abriendo entrada #{} del respaldo ZIP: {}", i, e),
            )
        })?;
        let name = entry
            .name()
            .map_err(|e| {
                (
                    StatusCode::BAD_REQUEST,
                    format!("Nombre de entrada ZIP inválido en el respaldo: {}", e),
                )
            })?
            .to_string();
        validate_safe_zip_entry_name(&name)?;
        if entry.is_dir() {
            continue;
        }
        let declared = entry.size();
        if name == "manifest.json" {
            manifest_bytes = Some(read_bounded_zip_entry(
                entry,
                declared,
                MAX_BACKUP_MANIFEST_BYTES,
                "manifest.json",
            )?);
        } else if name == "state.json" {
            state_bytes = Some(read_bounded_zip_entry(
                entry,
                declared,
                MAX_BACKUP_JSON_BYTES,
                "state.json",
            )?);
        } else if name.starts_with("assets/brand/") && name.ends_with(".png") {
            let png = read_bounded_zip_entry(entry, declared, MAX_BACKUP_ASSET_BYTES, &name)?;
            assets.insert(name, png);
        } else {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("El paquete de respaldo contiene una entrada no reconocida: '{}'", name),
            ));
        }
    }

    let manifest_raw = manifest_bytes.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            "Falta 'manifest.json' dentro del paquete de respaldo.".to_string(),
        )
    })?;
    let state_raw = state_bytes.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            "Falta 'state.json' dentro del paquete de respaldo.".to_string(),
        )
    })?;

    let manifest: BackupManifest = serde_json::from_slice(&manifest_raw).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            format!("El manifiesto del respaldo tiene formato inválido: {}", e),
        )
    })?;

    if manifest.format != BACKUP_FORMAT_ID {
        return Err((
            StatusCode::BAD_REQUEST,
            "El archivo no corresponde a un respaldo oficial de estado ORDEXA.".to_string(),
        ));
    }
    if manifest.format_version != BACKUP_FORMAT_VERSION {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "Versión de formato de respaldo no soportada (v{}).",
                manifest.format_version
            ),
        ));
    }

    let actual_state_sha = sha256_hex(&state_raw);
    if !actual_state_sha.eq_ignore_ascii_case(&manifest.payload_sha256) {
        return Err((
            StatusCode::BAD_REQUEST,
            "Integridad comprometida: la firma SHA-256 de state.json no coincide con el manifiesto."
                .to_string(),
        ));
    }

    let state: BackupStatePayload = serde_json::from_slice(&state_raw).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            format!("Error leyendo la estructura de datos del respaldo: {}", e),
        )
    })?;

    // Validar integridad SHA-256 y estructura PNG real de cada logo incluido
    let mut active_logos = 0usize;
    for logo in &state.brand_logos {
        if logo.is_active {
            active_logos += 1;
        }
        let main_bytes = assets.get(&logo.image_asset_path).ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                format!("Falta imagen PNG de logo '{}'", logo.image_asset_path),
            )
        })?;
        let expected_asset_sha = manifest
            .assets_sha256
            .get(&logo.image_asset_path)
            .ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    format!("Falta checksum en manifiesto para '{}'", logo.image_asset_path),
                )
            })?;
        let actual_main_sha = sha256_hex(main_bytes);
        if !actual_main_sha.eq_ignore_ascii_case(expected_asset_sha)
            || !actual_main_sha.eq_ignore_ascii_case(&logo.sha256_hex)
        {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("Checksum PNG inválido en logo '{}'.", logo.name),
            ));
        }
        validate_png_dimensions(
            main_bytes,
            BRAND_LOGO_REQUIRED_DIM,
            BRAND_LOGO_REQUIRED_DIM,
            &format!("logo '{}' (512x512)", logo.name),
        )?;

        if let Some(ref p192) = logo.icon_192_asset_path {
            let b192 = assets.get(p192).ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    format!("Falta variante 192x192 '{}' en respaldo.", p192),
                )
            })?;
            let exp192 = manifest.assets_sha256.get(p192).ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    format!("Falta checksum 192x192 '{}' en manifiesto.", p192),
                )
            })?;
            if !sha256_hex(b192).eq_ignore_ascii_case(exp192) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!("Checksum inválido en variante 192x192 de '{}'.", logo.name),
                ));
            }
            validate_png_dimensions(
                b192,
                BRAND_LOGO_PWA_192_DIM,
                BRAND_LOGO_PWA_192_DIM,
                &format!("logo '{}' (192x192)", logo.name),
            )?;
        }

        if let Some(ref pmask) = logo.icon_maskable_512_asset_path {
            let bmask = assets.get(pmask).ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    format!("Falta variante maskable '{}' en respaldo.", pmask),
                )
            })?;
            let expmask = manifest.assets_sha256.get(pmask).ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    format!("Falta checksum maskable '{}' en manifiesto.", pmask),
                )
            })?;
            if !sha256_hex(bmask).eq_ignore_ascii_case(expmask) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!("Checksum inválido en variante maskable de '{}'.", logo.name),
                ));
            }
            validate_png_dimensions(
                bmask,
                BRAND_LOGO_REQUIRED_DIM,
                BRAND_LOGO_REQUIRED_DIM,
                &format!("logo '{}' (maskable 512x512)", logo.name),
            )?;
        }
    }
    if active_logos > 1 {
        return Err((
            StatusCode::BAD_REQUEST,
            "El respaldo contiene múltiples logos activos simultáneamente.".to_string(),
        ));
    }

    Ok(ParsedStateBackup {
        manifest,
        state,
        assets,
    })
}

pub async fn build_backup_zip_blocking(
    schema_migrations_max: i64,
    exported_by_username: String,
    includes_users_roles: bool,
    includes_work_orders: bool,
    state: BackupStatePayload,
    brand_rows: Vec<BackupBrandLogoRow>,
) -> Result<Vec<u8>, (StatusCode, String)> {
    tokio::task::spawn_blocking(move || {
        build_backup_zip_sync(
            schema_migrations_max,
            exported_by_username,
            includes_users_roles,
            includes_work_orders,
            state,
            brand_rows,
        )
    })
    .await
    .map_err(|e| crate::errors::internal_err("build_backup_zip_blocking join", e))?
}

pub async fn parse_and_verify_backup_zip_blocking(
    bytes: Vec<u8>,
) -> Result<ParsedStateBackup, (StatusCode, String)> {
    tokio::task::spawn_blocking(move || parse_and_verify_backup_zip_sync(&bytes))
        .await
        .map_err(|e| crate::errors::internal_err("parse_and_verify_backup_zip_blocking join", e))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_and_verify_roundtrip_with_logo_asset_and_tamper_detection() {
        let builtin_512 = include_bytes!("../../assets/ordexa-icon-512.png").to_vec();
        let builtin_192 = include_bytes!("../../assets/ordexa-icon-192.png").to_vec();
        let logo_id = Uuid::new_v4();
        let now = Utc::now();

        let state = BackupStatePayload {
            bases: vec![BackupBase {
                id: Uuid::new_v4(),
                code: "SPS".to_string(),
                name: "San Pedro Sula".to_string(),
                is_active: true,
                created_at: now,
            }],
            ..Default::default()
        };

        let brand_rows = vec![BackupBrandLogoRow {
            id: logo_id,
            name: "Logo Piloto".to_string(),
            mime_type: "image/png".to_string(),
            width_px: 512,
            height_px: 512,
            file_size_bytes: builtin_512.len() as i32,
            image_data: builtin_512.clone(),
            icon_192_data: Some(builtin_192),
            icon_maskable_512_data: None,
            sha256_hex: sha256_hex(&builtin_512),
            is_active: true,
            uploaded_by: None,
            created_at: now,
            updated_at: now,
        }];

        let zip_bytes = build_backup_zip_sync(
            56,
            "JTREJO".to_string(),
            false,
            false,
            state,
            brand_rows,
        )
        .expect("generar zip de respaldo");

        let parsed = parse_and_verify_backup_zip_sync(&zip_bytes)
            .expect("validar respaldo intacto");
        assert_eq!(parsed.manifest.format, BACKUP_FORMAT_ID);
        assert_eq!(parsed.manifest.schema_migrations_max, 56);
        assert_eq!(parsed.state.bases.len(), 1);
        assert_eq!(parsed.state.brand_logos.len(), 1);
        assert!(parsed.assets.contains_key(&parsed.state.brand_logos[0].image_asset_path));

        // Corromper un byte de state.json dentro del ZIP -> debe fallar por SHA-256
        let mut tampered = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut tampered);
            let opts = zip::write::SimpleFileOptions::default();
            let manifest_raw = serde_json::to_vec(&parsed.manifest).unwrap();
            zw.start_file("manifest.json", opts).unwrap();
            zw.write_all(&manifest_raw).unwrap();
            zw.start_file("state.json", opts).unwrap();
            zw.write_all(b"{}").unwrap();
            zw.finish().unwrap();
        }
        let err = parse_and_verify_backup_zip_sync(&tampered.into_inner()).unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
        assert!(err.1.contains("SHA-256"));
    }

    #[test]
    fn rejects_invalid_zip_and_path_traversal_entries() {
        assert_eq!(
            parse_and_verify_backup_zip_sync(b"not a zip").unwrap_err().0,
            StatusCode::BAD_REQUEST
        );

        let mut traversal = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut traversal);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("../evil.txt", opts).unwrap();
            zw.write_all(b"x").unwrap();
            zw.finish().unwrap();
        }
        let err = parse_and_verify_backup_zip_sync(&traversal.into_inner()).unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
        assert!(err.1.contains("insegura"));
    }
}
