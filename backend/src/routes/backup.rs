use axum::{
    body::Body,
    extract::{Multipart, State},
    http::{header, StatusCode},
    response::Response,
    Extension, Json,
};
use chrono::Utc;
use sqlx::{PgPool, Postgres, QueryBuilder, Transaction};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};
use tokio::sync::Semaphore;
use uuid::Uuid;

static BACKUP_EXPORT_SEMAPHORE: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(2));
static BACKUP_RESTORE_SEMAPHORE: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(1));

use crate::auth::{normalized_permissions, require_governance_admin, AuthenticatedUser};
use crate::models::{
    BackupEntityCounts, BackupInspectResponse, BackupRestoreResponse, BackupTargetCounts,
    ExportStateBackupRequest,
};
use crate::routes::settings::{verify_gerente_password_or_log, GerenteAuthCheckOpts};
use crate::services::state_backup::{
    build_backup_zip_blocking, compute_counts, is_supported_backup_format_version,
    parse_and_verify_backup_zip_blocking, BackupBase, BackupBrandLogoRow,
    BackupChecklistAttachmentRow, BackupChecklistAuditType, BackupChecklistCategory,
    BackupChecklistInspection, BackupChecklistInspectionAnswer,
    BackupChecklistInspectionAssistant, BackupChecklistInspectionLog, BackupChecklistItem,
    BackupChecklistTemplate, BackupColoniaLocation, BackupContractor,
    BackupContractorCategoryLimit, BackupContractorQuotaGroup, BackupDashboardSettings,
    BackupExternalOrderReference, BackupExternalStatusMapping, BackupExternalSystem,
    BackupGeocodeCache, BackupImportBatch, BackupJantrarOrderStatus, BackupJirehBaseMapping,
    BackupJirehColoniaSector, BackupJirehTechnicianMapping, BackupMctStatus,
    BackupOperationSubcategory, BackupOrderTypeConfig, BackupOriginAdminQueuePattern,
    BackupOutsideEnseRequest, BackupPriorityConfig, BackupRole, BackupSector, BackupSlaSettings,
    BackupStatePayload, BackupSystemColumnMapping, BackupTechnician,
    BackupTechnicianDailyAssignment, BackupTechnicianRouteHistory, BackupUser, BackupUserBase,
    BackupUserSystem, BackupWarrantyPolicySettings, BackupWarrantySchemeRule, BackupWorkOrder,
    BackupWorkOrderLog, BuildBackupZipInput, ParsedStateBackup, BACKUP_FORMAT_ID,
    BACKUP_FORMAT_VERSION, BACKUP_UPLOAD_BODY_LIMIT, LEGACY_BACKUP_FORMAT_VERSION,
};

#[derive(Default)]
struct IdRemap {
    bases: HashMap<Uuid, Uuid>,
    systems: HashMap<Uuid, Uuid>,
    contractors: HashMap<Uuid, Uuid>,
    technicians: HashMap<Uuid, Uuid>,
    sectors: HashMap<Uuid, Uuid>,
    mct_statuses: HashMap<Uuid, Uuid>,
    jantrar_statuses: HashMap<Uuid, Uuid>,
    checklist_audit_types: HashMap<Uuid, Uuid>,
    checklist_templates: HashMap<Uuid, Uuid>,
    checklist_categories: HashMap<Uuid, Uuid>,
    checklist_items: HashMap<Uuid, Uuid>,
    roles: HashMap<Uuid, Uuid>,
    users: HashMap<Uuid, Uuid>,
    users_by_name: HashMap<String, Uuid>,
    valid_batches: HashSet<Uuid>,
    valid_orders: HashSet<Uuid>,
    valid_checklist_inspections: HashSet<Uuid>,
}

struct SavedTargetUserRefs {
    base_code_by_user: Vec<(Uuid, String)>,
    user_base_codes: Vec<(Uuid, String)>,
    user_system_codes: Vec<(Uuid, String)>,
}

struct ParsedUploadRequest {
    zip_bytes: Vec<u8>,
    restore_config: bool,
    restore_users: bool,
    restore_orders: bool,
    restore_checklists: bool,
    replace_existing_orders: bool,
    replace_existing_checklists: bool,
    confirm_password: String,
}

fn parse_bool_field(raw: &str, default: bool) -> bool {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "si" | "on" => true,
        "0" | "false" | "no" | "off" => false,
        _ => default,
    }
}

async fn read_backup_multipart(mut multipart: Multipart) -> Result<ParsedUploadRequest, (StatusCode, String)> {
    let mut zip_bytes: Option<Vec<u8>> = None;
    let mut restore_config = true;
    let mut restore_users = false;
    let mut restore_orders = false;
    let mut restore_checklists = false;
    let mut replace_existing_orders = false;
    let mut replace_existing_checklists = false;
    let mut confirm_password = String::new();

    while let Some(field) = multipart.next_field().await.map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            format!("Error leyendo formulario del respaldo: {}", e),
        )
    })? {
        let name = field.name().unwrap_or_default().to_string();
        if name == "file" {
            let bytes = field.bytes().await.map_err(|e| {
                (
                    StatusCode::BAD_REQUEST,
                    format!("No se pudo leer el archivo de respaldo: {}", e),
                )
            })?;
            if bytes.len() > BACKUP_UPLOAD_BODY_LIMIT {
                return Err((
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "El archivo de respaldo excede el límite permitido (100 MB).".to_string(),
                ));
            }
            zip_bytes = Some(bytes.to_vec());
        } else if name == "confirm_password" {
            confirm_password = field.text().await.unwrap_or_default();
        } else {
            let text = field.text().await.unwrap_or_default();
            match name.as_str() {
                "restore_config" => restore_config = parse_bool_field(&text, true),
                "restore_users" => restore_users = parse_bool_field(&text, false),
                "restore_orders" => restore_orders = parse_bool_field(&text, false),
                "restore_checklists" => restore_checklists = parse_bool_field(&text, false),
                "replace_existing_orders" => {
                    replace_existing_orders = parse_bool_field(&text, false)
                }
                "replace_existing_checklists" => {
                    replace_existing_checklists = parse_bool_field(&text, false)
                }
                _ => {}
            }
        }
    }

    let zip_bytes = zip_bytes.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            "Debes adjuntar un archivo de respaldo .zip en el campo 'file'.".to_string(),
        )
    })?;

    Ok(ParsedUploadRequest {
        zip_bytes,
        restore_config,
        restore_users,
        restore_orders,
        restore_checklists,
        replace_existing_orders,
        replace_existing_checklists,
        confirm_password,
    })
}

async fn get_current_schema_migrations_max(pool: &PgPool) -> Result<i64, (StatusCode, String)> {
    sqlx::query_scalar::<_, i64>(
        "SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations WHERE success = TRUE",
    )
    .fetch_one(pool)
    .await
    .map_err(|e| crate::errors::db_err("get_current_schema_migrations_max", e))
}

async fn fetch_target_counts(
    conn: &mut sqlx::PgConnection,
) -> Result<BackupTargetCounts, (StatusCode, String)> {
    let work_orders = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM work_orders")
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| crate::errors::db_err("backup count work_orders", e))?;
    let existing_aux_orders_count = sqlx::query_scalar::<_, i64>(
        "SELECT (SELECT COUNT(*) FROM import_batches) + (SELECT COUNT(*) FROM technician_daily_assignments) + (SELECT COUNT(*) FROM technician_route_history) + (SELECT COUNT(*) FROM outside_ense_requests) + (SELECT COUNT(*) FROM external_order_references) + (SELECT COUNT(*) FROM work_order_logs)",
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| crate::errors::db_err("backup count aux_orders", e))?;
    let bases = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM bases")
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| crate::errors::db_err("backup count bases", e))?;
    let technicians = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM technicians")
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| crate::errors::db_err("backup count technicians", e))?;
    let sectors = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM sectors")
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| crate::errors::db_err("backup count sectors", e))?;
    let users = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM users")
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| crate::errors::db_err("backup count users", e))?;
    let checklist_templates =
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM checklist_templates")
            .fetch_one(&mut *conn)
            .await
            .map_err(|e| crate::errors::db_err("backup count checklist_templates", e))?;
    let checklist_inspections =
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM checklist_inspections")
            .fetch_one(&mut *conn)
            .await
            .map_err(|e| crate::errors::db_err("backup count checklist_inspections", e))?;
    let existing_aux_checklists_count = sqlx::query_scalar::<_, i64>(
        "SELECT (SELECT COUNT(*) FROM checklist_inspection_answers) + (SELECT COUNT(*) FROM checklist_inspection_assistants) + (SELECT COUNT(*) FROM checklist_attachments) + (SELECT COUNT(*) FROM checklist_inspection_logs)",
    )
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| crate::errors::db_err("backup count aux_checklists", e))?;

    Ok(BackupTargetCounts {
        work_orders,
        bases,
        technicians,
        sectors,
        users,
        checklist_templates,
        checklist_inspections,
        existing_aux_orders_count,
        existing_aux_checklists_count,
    })
}

async fn load_config_and_catalogs_tx(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<(BackupStatePayload, Vec<BackupBrandLogoRow>), (StatusCode, String)> {
    let bases = sqlx::query_as::<_, BackupBase>(
        "SELECT id, code, name, is_active, created_at FROM bases ORDER BY code ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export bases", e))?;

    let external_systems = sqlx::query_as::<_, BackupExternalSystem>(
        "SELECT id, code, name, description, is_default, is_active, created_at, updated_at, detected_headers FROM external_systems ORDER BY code ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export external_systems", e))?;

    let system_column_mappings = sqlx::query_as::<_, BackupSystemColumnMapping>(
        "SELECT id, system_id, source_column_name, target_field_key, is_required, created_at, updated_at FROM system_column_mappings ORDER BY system_id, target_field_key",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export system_column_mappings", e))?;

    let jireh_base_mappings = sqlx::query_as::<_, BackupJirehBaseMapping>(
        "SELECT id, jireh_branch_name, base_id, created_at, updated_at, source_system FROM jireh_base_mappings ORDER BY source_system, jireh_branch_name",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export jireh_base_mappings", e))?;

    let contractors = sqlx::query_as::<_, BackupContractor>(
        "SELECT id, name, is_active, created_at, allow_mixed_categories, allow_mct_exceptions, default_daily_limit, warranty_category_codes FROM contractors ORDER BY name ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export contractors", e))?;

    let contractor_category_limits = sqlx::query_as::<_, BackupContractorCategoryLimit>(
        "SELECT id, contractor_id, category_code, daily_max_orders, created_at, updated_at FROM contractor_category_limits ORDER BY contractor_id, category_code",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export contractor_category_limits", e))?;

    let contractor_quota_groups = sqlx::query_as::<_, BackupContractorQuotaGroup>(
        "SELECT id, contractor_id, code, name, daily_max_orders, category_codes, is_catch_all, sort_order, created_at, updated_at FROM contractor_quota_groups ORDER BY contractor_id, sort_order, code",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export contractor_quota_groups", e))?;

    let technicians = sqlx::query_as::<_, BackupTechnician>(
        "SELECT id, code, full_name, base_id, contractor_id, phone, is_active, crew_role, created_at, updated_at, default_category_code, status_note, status_changed_at, status_changed_by, status_changed_by_name FROM technicians ORDER BY full_name ASC, id ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export technicians", e))?;

    let jireh_technician_mappings = sqlx::query_as::<_, BackupJirehTechnicianMapping>(
        "SELECT id, jireh_tech_name, technician_id, created_at, updated_at FROM jireh_technician_mappings ORDER BY jireh_tech_name ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export jireh_technician_mappings", e))?;

    let sectors = sqlx::query_as::<_, BackupSector>(
        "SELECT id, name, code, description, is_active, created_at, updated_at, base_id, color_hex, fill_opacity, polygon_geojson FROM sectors ORDER BY name ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export sectors", e))?;

    let jireh_colonia_sectors = sqlx::query_as::<_, BackupJirehColoniaSector>(
        "SELECT id, colonia_name, sector_id, created_at, updated_at FROM jireh_colonia_sectors ORDER BY colonia_name ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export jireh_colonia_sectors", e))?;

    let colonia_locations = sqlx::query_as::<_, BackupColoniaLocation>(
        "SELECT id, colonia_name, base_id, latitude, longitude, source, created_at, updated_at FROM colonia_locations ORDER BY colonia_name ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export colonia_locations", e))?;

    let geocode_cache = sqlx::query_as::<_, BackupGeocodeCache>(
        "SELECT cache_key, colonia_normalized, city_normalized, query_text, provider, found, latitude, longitude, display_name, hit_count, created_at, updated_at, expires_at FROM geocode_cache ORDER BY cache_key ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export geocode_cache", e))?;

    let operation_subcategories = sqlx::query_as::<_, BackupOperationSubcategory>(
        "SELECT id, code, name, color, description, created_at, updated_at FROM operation_subcategories ORDER BY code ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export operation_subcategories", e))?;

    let order_type_configs = sqlx::query_as::<_, BackupOrderTypeConfig>(
        "SELECT id, name, is_ense_applicable, description, created_at, updated_at, operation_category, unified_type_name FROM order_type_configs ORDER BY name ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export order_type_configs", e))?;

    let mct_tracking_statuses = sqlx::query_as::<_, BackupMctStatus>(
        "SELECT id, code, name, color_hex, is_final, sort_order, created_at, target_tab FROM mct_tracking_statuses ORDER BY sort_order ASC, code ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export mct_tracking_statuses", e))?;

    let jantrar_order_statuses = sqlx::query_as::<_, BackupJantrarOrderStatus>(
        "SELECT id, code, name, color_hex, target_tab, description, is_system, sort_order, created_at, updated_at FROM jantrar_order_statuses ORDER BY sort_order ASC, code ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export jantrar_order_statuses", e))?;

    let external_status_mappings = sqlx::query_as::<_, BackupExternalStatusMapping>(
        "SELECT id, source_system, external_status_name, mct_status_id, created_at, updated_at, operational_category, jantrar_status_id FROM external_status_mappings ORDER BY source_system, external_status_name",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export external_status_mappings", e))?;

    let origin_admin_queue_patterns = sqlx::query_as::<_, BackupOriginAdminQueuePattern>(
        "SELECT id, pattern, match_mode, description, is_active, created_at FROM origin_admin_queue_patterns ORDER BY pattern ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export origin_admin_queue_patterns", e))?;

    let sla_threshold_settings = sqlx::query_as::<_, BackupSlaSettings>(
        "SELECT id, green_max_days, yellow_max_days, red_min_days, enabled_tabs, created_at, updated_at, reprogram_alert_enabled, reprogram_alert_time, reprogram_reminder_minutes, reprogram_sound_enabled FROM sla_threshold_settings ORDER BY created_at ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export sla_threshold_settings", e))?;

    let dashboard_settings = sqlx::query_as::<_, BackupDashboardSettings>(
        "SELECT id, default_top_limit, created_at, updated_at FROM dashboard_settings ORDER BY created_at ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export dashboard_settings", e))?;

    let priority_configs = sqlx::query_as::<_, BackupPriorityConfig>(
        "SELECT level, code, name, color_hex, sort_order, created_at, updated_at FROM priority_configs ORDER BY level ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export priority_configs", e))?;

    let warranty_policy_settings = sqlx::query_as::<_, BackupWarrantyPolicySettings>(
        "SELECT id, default_warranty_days, use_execution_date_anchor, updated_by_user_id, created_at, updated_at FROM warranty_policy_settings ORDER BY created_at ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export warranty_policy_settings", e))?;

    let warranty_scheme_rules = sqlx::query_as::<_, BackupWarrantySchemeRule>(
        "SELECT id, from_category_code, to_category_code, custom_max_days, require_executed_previous, priority_order, is_active, notes, created_at, updated_at FROM warranty_scheme_rules ORDER BY priority_order ASC, from_category_code ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export warranty_scheme_rules", e))?;

    let brand_rows = sqlx::query_as::<_, BackupBrandLogoRow>(
        "SELECT id, name, mime_type, width_px, height_px, file_size_bytes, image_data, icon_192_data, icon_maskable_512_data, sha256_hex, is_active, uploaded_by, created_at, updated_at FROM brand_logos ORDER BY created_at ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export brand_logos", e))?;

    let checklist_audit_types = sqlx::query_as::<_, BackupChecklistAuditType>(
        "SELECT id, code, name, color, description, is_active, sort_order, created_by, updated_by, created_at, updated_at FROM checklist_audit_types ORDER BY sort_order ASC, name ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export checklist_audit_types", e))?;

    let checklist_templates = sqlx::query_as::<_, BackupChecklistTemplate>(
        "SELECT id, code, name, category_tag, description, pass_score_pct, max_photos, allow_na, is_active, sort_order, created_by, updated_by, created_at, updated_at, audit_type_id, track_quantities, allow_assistants, allow_absent_zero FROM checklist_templates ORDER BY sort_order ASC, name ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export checklist_templates", e))?;

    let checklist_categories = sqlx::query_as::<_, BackupChecklistCategory>(
        "SELECT id, template_id, name, sort_order, created_at, updated_at FROM checklist_categories ORDER BY template_id ASC, sort_order ASC, name ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export checklist_categories", e))?;

    let checklist_items = sqlx::query_as::<_, BackupChecklistItem>(
        "SELECT id, template_id, category_id, label, points, is_critical, require_photo, is_active, sort_order, created_at, updated_at, expected_quantity FROM checklist_items ORDER BY template_id ASC, category_id ASC, sort_order ASC, label ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export checklist_items", e))?;

    let state = BackupStatePayload {
        bases,
        external_systems,
        system_column_mappings,
        jireh_base_mappings,
        contractors,
        contractor_category_limits,
        contractor_quota_groups,
        technicians,
        jireh_technician_mappings,
        sectors,
        jireh_colonia_sectors,
        colonia_locations,
        geocode_cache,
        operation_subcategories,
        order_type_configs,
        mct_tracking_statuses,
        jantrar_order_statuses,
        external_status_mappings,
        origin_admin_queue_patterns,
        sla_threshold_settings,
        dashboard_settings,
        priority_configs,
        warranty_policy_settings,
        warranty_scheme_rules,
        checklist_audit_types,
        checklist_templates,
        checklist_categories,
        checklist_items,
        ..Default::default()
    };

    Ok((state, brand_rows))
}

async fn load_users_and_roles_tx(
    tx: &mut Transaction<'_, Postgres>,
    state: &mut BackupStatePayload,
) -> Result<(), (StatusCode, String)> {
    state.roles = sqlx::query_as::<_, BackupRole>(
        "SELECT id, code, name, description, created_at, department, company_scope, hierarchy_rank, color_hex, can_view_security_module, can_manage_roles, can_manage_users, can_assign_bases, is_system, is_active, permissions, updated_at FROM roles ORDER BY hierarchy_rank DESC, code ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export roles", e))?;

    state.users = sqlx::query_as::<_, BackupUser>(
        "SELECT id, username, full_name, email, password_hash, role_id, base_id, is_active, created_at, updated_at, job_title, department, phone, all_bases, must_change_password, last_login_at, created_by, all_systems, theme_id, theme_mode, ui_preferences FROM users ORDER BY username ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export users", e))?;

    state.user_bases = sqlx::query_as::<_, BackupUserBase>(
        "SELECT user_id, base_id, created_at FROM user_bases ORDER BY user_id, base_id",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export user_bases", e))?;

    state.user_systems = sqlx::query_as::<_, BackupUserSystem>(
        "SELECT user_id, system_id, created_at FROM user_systems ORDER BY user_id, system_id",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export user_systems", e))?;

    Ok(())
}

async fn load_work_orders_tx(
    tx: &mut Transaction<'_, Postgres>,
    state: &mut BackupStatePayload,
) -> Result<(), (StatusCode, String)> {
    state.import_batches = sqlx::query_as::<_, BackupImportBatch>(
        "SELECT id, user_id, file_name, source_system, total_records, new_records, updated_records, error_count, status, details, created_at FROM import_batches ORDER BY created_at ASC, id ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export import_batches", e))?;

    state.work_orders = sqlx::query_as::<_, BackupWorkOrder>(
        "SELECT id, internal_number, customer_code, sequential, customer_name, phone_primary, phone_secondary, base_id, sector, colonia, address_detail, order_type, order_reason, origin_registered_at, jireh_official_status, jireh_official_tech, jireh_completed_at, scheduled_date, scheduled_technician_id, mct_status_id, priority_level, last_import_batch_id, created_at, updated_at, plan_name, origin_visit_date, identification, equipment_details, nap, poste, origin_notes, sectorization, jireh_sucursal, is_excluded_from_ense, exclusion_reason, excluded_at, source_system, counts_toward_quota, quota_exempt_reason, resolved_tab, resolved_category, resolved_sector_id, resolved_jireh_tech_id, order_date, search_text, version, warranty_audit_status, warranty_audit_notes, warranty_audited_at, warranty_audited_by FROM work_orders ORDER BY internal_number ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export work_orders", e))?;

    state.external_order_references = sqlx::query_as::<_, BackupExternalOrderReference>(
        "SELECT id, work_order_id, source_system, external_customer_code, external_sequential, raw_payload, first_seen_at, last_seen_at FROM external_order_references ORDER BY work_order_id, id",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export external_order_references", e))?;

    state.work_order_logs = sqlx::query_as::<_, BackupWorkOrderLog>(
        "SELECT id, work_order_id, user_id, action_type, title, notes, previous_state, new_state, created_at FROM work_order_logs ORDER BY created_at ASC, id ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export work_order_logs", e))?;

    state.outside_ense_requests = sqlx::query_as::<_, BackupOutsideEnseRequest>(
        r#"
        SELECT r.id, r.batch_id, r.work_order_id, r.requested_by_user_id,
               u.username AS requested_by_username,
               r.request_reason, r.status, r.reviewed_by_user_id, r.review_note,
               r.reviewed_at, r.requester_seen_at, r.created_at, r.updated_at
        FROM outside_ense_requests r
        LEFT JOIN users u ON u.id = r.requested_by_user_id
        ORDER BY r.created_at ASC, r.id ASC
        "#,
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export outside_ense_requests", e))?;

    state.technician_route_history = sqlx::query_as::<_, BackupTechnicianRouteHistory>(
        "SELECT id, work_order_id, technician_id, route_date, outcome, mct_status_id, mct_label_snapshot, notes, is_valid, created_at, updated_at, counts_toward_quota, quota_exempt_reason FROM technician_route_history ORDER BY route_date ASC, id ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export technician_route_history", e))?;

    state.technician_daily_assignments = sqlx::query_as::<_, BackupTechnicianDailyAssignment>(
        "SELECT id, technician_id, work_date, assigned_category_code, role_source, adjusted_quota, shortage_justified, shortage_justification_note, justified_at, created_at, updated_at FROM technician_daily_assignments ORDER BY work_date ASC, id ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export technician_daily_assignments", e))?;

    Ok(())
}

async fn load_checklists_tx(
    tx: &mut Transaction<'_, Postgres>,
    state: &mut BackupStatePayload,
) -> Result<Vec<BackupChecklistAttachmentRow>, (StatusCode, String)> {
    state.checklist_inspections = sqlx::query_as::<_, BackupChecklistInspection>(
        "SELECT id, template_id, template_name_snapshot, template_category_tag, pass_score_snapshot, technician_id, technician_name_snapshot, base_id, base_name_snapshot, contractor_id, contractor_name_snapshot, inspector_user_id, inspector_name_snapshot, inspection_date, earned_points, max_points, score_pct::DOUBLE PRECISION AS score_pct, result_status, critical_failed_count, minor_count, obs_count, fail_count, pass_count, na_count, general_notes, created_at, updated_at, workflow_status, started_at, concluded_at, concluded_by, concluded_by_name, reopen_request_status, reopen_requested_by, reopen_requested_by_name, reopen_requested_at, reopen_request_reason, reopen_reviewed_by, reopen_reviewed_by_name, reopen_reviewed_at, reopen_review_note, reopen_requester_seen_at, vehicle_plate, version, allow_absent_zero_snapshot, is_absent FROM checklist_inspections ORDER BY inspection_date ASC, created_at ASC, id ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export checklist_inspections", e))?;

    state.checklist_inspection_answers = sqlx::query_as::<_, BackupChecklistInspectionAnswer>(
        "SELECT id, inspection_id, category_name, item_id, item_label, points_possible, points_earned::DOUBLE PRECISION AS points_earned, is_critical, require_photo, state, note, sort_order, expected_quantity, actual_quantity, quantity_diff FROM checklist_inspection_answers ORDER BY inspection_id ASC, sort_order ASC, id ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export checklist_inspection_answers", e))?;

    state.checklist_inspection_assistants =
        sqlx::query_as::<_, BackupChecklistInspectionAssistant>(
            "SELECT id, inspection_id, technician_id, technician_name_snapshot, crew_role_snapshot, created_at, attendance_status, absence_note FROM checklist_inspection_assistants ORDER BY inspection_id ASC, created_at ASC, id ASC",
        )
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("export checklist_inspection_assistants", e))?;

    let attachment_rows = sqlx::query_as::<_, BackupChecklistAttachmentRow>(
        "SELECT id, inspection_id, item_id, caption, mime_type, width_px, height_px, file_size_bytes, original_size_bytes, sha256_hex, image_data, created_at FROM checklist_attachments ORDER BY inspection_id ASC, created_at ASC, id ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export checklist_attachments", e))?;

    state.checklist_inspection_logs = sqlx::query_as::<_, BackupChecklistInspectionLog>(
        "SELECT id, inspection_id, action_type, title, details, actor_user_id, actor_name, created_at FROM checklist_inspection_logs ORDER BY inspection_id ASC, created_at ASC, id ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("export checklist_inspection_logs", e))?;

    Ok(attachment_rows)
}

pub async fn export_state_backup(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<ExportStateBackupRequest>,
) -> Result<Response, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "Solo la Gerencia con control global de Gobernanza puede generar respaldos de estado.",
    )?;

    let _export_permit = BACKUP_EXPORT_SEMAPHORE.try_acquire().map_err(|_| {
        (
            StatusCode::TOO_MANY_REQUESTS,
            "Ya hay exportaciones de respaldo en curso. Espera unos segundos e intenta de nuevo."
                .to_string(),
        )
    })?;

    let pool = crate::db::require_pool(&pool)?;
    verify_gerente_password_or_log(
        pool.as_ref(),
        &auth_user,
        &payload.confirm_password,
        GerenteAuthCheckOpts {
            empty_error_msg: "Ingresa tu contraseña actual de Gerente para generar y descargar el respaldo.",
            reject_action_type: "RESPALDO_EXPORT_RECHAZADO",
            reject_title: "Contraseña inválida al intentar generar respaldo de estado",
            reject_details: "El usuario intentó exportar el respaldo portátil de ORDEXA con contraseña incorrecta.",
            incorrect_error_msg: "La contraseña ingresada es incorrecta. No se generó el respaldo.",
        },
    )
    .await?;

    let schema_max = get_current_schema_migrations_max(pool.as_ref()).await?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("export_state_backup begin tx", e))?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("export_state_backup set isolation", e))?;

    let (mut state, brand_rows) = load_config_and_catalogs_tx(&mut tx).await?;
    if payload.include_users {
        load_users_and_roles_tx(&mut tx, &mut state).await?;
    }
    if payload.include_orders {
        load_work_orders_tx(&mut tx, &mut state).await?;
    }
    let checklist_attachment_rows = if payload.include_checklists {
        load_checklists_tx(&mut tx, &mut state).await?
    } else {
        Vec::new()
    };
    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("export_state_backup commit ro", e))?;

    let mut counts = compute_counts(&state);
    if payload.include_checklists {
        counts.checklist_attachments = checklist_attachment_rows.len();
    }
    let zip_bytes = build_backup_zip_blocking(BuildBackupZipInput {
        schema_migrations_max: schema_max,
        exported_by_username: auth_user.username.clone(),
        includes_users_roles: payload.include_users,
        includes_work_orders: payload.include_orders,
        includes_checklists: payload.include_checklists,
        state,
        brand_rows,
        checklist_attachment_rows,
    })
    .await?;

    let details = format!(
        "Respaldo generado ({:.2} MB). Config/catálogos: {} bases, {} sistemas, {} técnicos, {} sectores, {} plantillas checklist, {} logos. Usuarios: {}. Órdenes: {}. Inspecciones checklist: {} ({} fotos).",
        zip_bytes.len() as f64 / (1024.0 * 1024.0),
        counts.bases,
        counts.external_systems,
        counts.technicians,
        counts.sectors,
        counts.checklist_templates,
        counts.brand_logos,
        if payload.include_users { counts.users } else { 0 },
        if payload.include_orders { counts.work_orders } else { 0 },
        if payload.include_checklists { counts.checklist_inspections } else { 0 },
        if payload.include_checklists { counts.checklist_attachments } else { 0 }
    );
    crate::audit::log_user_event(
        pool.as_ref(),
        Some(auth_user.user_id),
        Some(auth_user.username.as_str()),
        Some(auth_user.full_name.as_str()),
        Some(auth_user.role_name.as_str()),
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "RESPALDO_ESTADO_EXPORTADO",
            title: "Respaldo portátil de estado ORDEXA generado",
            details: Some(&details),
            after_data: serde_json::to_value(&counts).ok(),
            ..Default::default()
        },
    )
    .await;

    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let filename = format!("ordexa-backup-{}.ordexa.zip", stamp);
    let content_disp = format!("attachment; filename=\"{}\"", filename);

    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/zip")
        .header(header::CONTENT_DISPOSITION, content_disp)
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(zip_bytes))
        .unwrap_or_else(|_| Response::new(Body::empty())))
}

pub async fn inspect_state_backup(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    multipart: Multipart,
) -> Result<Json<BackupInspectResponse>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "Solo la Gerencia con control global de Gobernanza puede inspeccionar respaldos.",
    )?;

    let pool = crate::db::require_pool(&pool)?;
    let form = read_backup_multipart(multipart).await?;
    let parsed = parse_and_verify_backup_zip_blocking(form.zip_bytes).await?;

    let current_schema_max = get_current_schema_migrations_max(pool.as_ref()).await?;
    let mut conn = pool
        .acquire()
        .await
        .map_err(|e| crate::errors::db_err("inspect_state_backup acquire", e))?;
    let target_counts = fetch_target_counts(&mut conn).await?;

    let has_orders_or_aux =
        target_counts.work_orders > 0 || target_counts.existing_aux_orders_count > 0;
    let has_checklists_or_aux =
        target_counts.checklist_inspections > 0 || target_counts.existing_aux_checklists_count > 0;

    let (compatible, compatibility_note) = if parsed.manifest.format != BACKUP_FORMAT_ID
        || !is_supported_backup_format_version(parsed.manifest.format_version)
    {
        (
            false,
            "El archivo no corresponde a una versión compatible de respaldo ORDEXA.".to_string(),
        )
    } else if parsed.manifest.schema_migrations_max > current_schema_max {
        (
            false,
            format!(
                "El respaldo proviene de una versión más reciente del esquema (v{}) que este servidor (v{}). Actualiza este servidor antes de cargarlo.",
                parsed.manifest.schema_migrations_max, current_schema_max
            ),
        )
    } else if has_orders_or_aux || has_checklists_or_aux {
        let legacy_suffix = if parsed.manifest.format_version == LEGACY_BACKUP_FORMAT_VERSION {
            " Respaldo legado v1: conserva plantillas e inspecciones existentes."
        } else {
            ""
        };
        (
            true,
            format!(
                "Paquete verificado (SHA-256 correcto, formato v{}, esquema v{}). Este servidor tiene {} órdenes ({} registros auxiliares) y {} inspecciones checklist registradas.{}",
                parsed.manifest.format_version,
                parsed.manifest.schema_migrations_max,
                target_counts.work_orders,
                target_counts.existing_aux_orders_count,
                target_counts.checklist_inspections,
                legacy_suffix
            ),
        )
    } else {
        let legacy_suffix = if parsed.manifest.format_version == LEGACY_BACKUP_FORMAT_VERSION {
            " Respaldo legado v1 (sin bloque de checklists): las plantillas actuales se conservarán si aplica."
        } else {
            ""
        };
        (
            true,
            format!(
                "Paquete verificado (SHA-256 correcto, formato v{}, esquema v{}). Este servidor no tiene órdenes, registros auxiliares ni inspecciones cargadas: listo para migración limpia.{}",
                parsed.manifest.format_version,
                parsed.manifest.schema_migrations_max,
                legacy_suffix
            ),
        )
    };

    Ok(Json(BackupInspectResponse {
        manifest: parsed.manifest,
        current_schema_migrations_max: current_schema_max,
        compatible,
        compatibility_note,
        can_replace_catalogs_cleanly: !has_orders_or_aux && !has_checklists_or_aux,
        target_current_counts: target_counts,
    }))
}

fn norm_key(raw: &str) -> String {
    raw.trim().to_uppercase()
}

fn map_required_id(
    map: &HashMap<Uuid, Uuid>,
    old: Option<Uuid>,
    err_msg: &str,
) -> Result<Option<Uuid>, (StatusCode, String)> {
    match old {
        None => Ok(None),
        Some(id) => map
            .get(&id)
            .copied()
            .map(Some)
            .ok_or_else(|| (StatusCode::BAD_REQUEST, err_msg.to_string())),
    }
}

fn find_unique_by_code(
    rows: &[(Uuid, String)],
    code: &str,
    entity_label: &str,
) -> Result<Option<Uuid>, (StatusCode, String)> {
    let target = norm_key(code);
    let mut matched: Option<Uuid> = None;
    for (id, row_code) in rows {
        if norm_key(row_code) == target {
            if matched.is_some() {
                return Err((
                    StatusCode::CONFLICT,
                    format!(
                        "Coincidencia ambigua en destino para {} '{}': existen múltiples registros con ese código.",
                        entity_label, code
                    ),
                ));
            }
            matched = Some(*id);
        }
    }
    Ok(matched)
}

fn find_unique_technician(
    t: &BackupTechnician,
    mapped_base: Option<Uuid>,
    db_techs: &[(Uuid, Option<String>, String, Option<Uuid>)],
) -> Result<Option<Uuid>, (StatusCode, String)> {
    if let Some(code) = t.code.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        let target_code = norm_key(code);
        let mut matched: Option<Uuid> = None;
        for (id, db_code, _, _) in db_techs {
            if db_code
                .as_deref()
                .map(norm_key)
                .is_some_and(|c| c == target_code)
            {
                if matched.is_some() {
                    return Err((
                        StatusCode::CONFLICT,
                        format!(
                            "Coincidencia ambigua en destino para técnico con código '{}'.",
                            code
                        ),
                    ));
                }
                matched = Some(*id);
            }
        }
        return Ok(matched);
    }

    if t.base_id.is_some() && mapped_base.is_none() {
        return Ok(None);
    }

    let target_name = norm_key(&t.full_name);
    let mut matched: Option<Uuid> = None;
    for (id, db_code, db_name, db_base) in db_techs {
        let db_has_code = db_code.as_deref().is_some_and(|c| !c.trim().is_empty());
        if !db_has_code && norm_key(db_name) == target_name && *db_base == mapped_base {
            if matched.is_some() {
                return Err((
                    StatusCode::CONFLICT,
                    format!(
                        "Coincidencia ambigua en destino para técnico '{}' en la base asignada.",
                        t.full_name
                    ),
                ));
            }
            matched = Some(*id);
        }
    }
    Ok(matched)
}

fn check_id_collision_by_code(
    backup_id: Uuid,
    backup_code: &str,
    db_rows: &[(Uuid, String)],
    entity_label: &str,
) -> Result<(), (StatusCode, String)> {
    let target = norm_key(backup_code);
    for (db_id, db_code) in db_rows {
        if *db_id == backup_id && norm_key(db_code) != target {
            return Err((
                StatusCode::CONFLICT,
                format!(
                    "Conflicto de identidad en destino para {} '{}': el UUID {} pertenece a '{}' en el servidor destino.",
                    entity_label, backup_code, backup_id, db_code
                ),
            ));
        }
    }
    Ok(())
}

async fn seed_remap_from_target_db(
    tx: &mut Transaction<'_, Postgres>,
    remap: &mut IdRemap,
    state: &BackupStatePayload,
) -> Result<(), (StatusCode, String)> {
    let db_bases: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, code FROM bases")
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("remap load bases", e))?;
    for b in &state.bases {
        if let Some(id) = find_unique_by_code(&db_bases, &b.code, "base")? {
            remap.bases.insert(b.id, id);
        }
    }

    let db_systems: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, code FROM external_systems")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("remap load systems", e))?;
    for s in &state.external_systems {
        if let Some(id) = find_unique_by_code(&db_systems, &s.code, "sistema externo")? {
            remap.systems.insert(s.id, id);
        }
    }

    let db_contractors: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, name FROM contractors")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("remap load contractors", e))?;
    for c in &state.contractors {
        if let Some(id) = find_unique_by_code(&db_contractors, &c.name, "contratista")? {
            remap.contractors.insert(c.id, id);
        }
    }

    let db_techs: Vec<(Uuid, Option<String>, String, Option<Uuid>)> =
        sqlx::query_as("SELECT id, code, full_name, base_id FROM technicians")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("remap load technicians", e))?;
    for t in &state.technicians {
        let mapped_base = t.base_id.and_then(|bid| remap.bases.get(&bid).copied());
        if let Some(id) = find_unique_technician(t, mapped_base, &db_techs)? {
            remap.technicians.insert(t.id, id);
        }
    }

    let db_sectors: Vec<(Uuid, String, Uuid)> =
        sqlx::query_as("SELECT id, name, base_id FROM sectors")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("remap load sectors", e))?;
    for s in &state.sectors {
        let target_name = norm_key(&s.name);
        let mapped_base = remap.bases.get(&s.base_id).copied();
        let mut matched: Option<Uuid> = None;
        for (id, db_name, db_base) in &db_sectors {
            if norm_key(db_name) == target_name {
                if mapped_base.is_some() && Some(*db_base) != mapped_base {
                    return Err((
                        StatusCode::CONFLICT,
                        format!(
                            "El sector '{}' en el respaldo pertenece a una base distinta a la configurada en destino.",
                            s.name
                        ),
                    ));
                }
                if matched.is_some() {
                    return Err((
                        StatusCode::CONFLICT,
                        format!("Coincidencia ambigua en destino para sector '{}'.", s.name),
                    ));
                }
                matched = Some(*id);
            }
        }
        if let Some(id) = matched {
            remap.sectors.insert(s.id, id);
        }
    }

    let db_mct: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, code FROM mct_tracking_statuses")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("remap load mct", e))?;
    for m in &state.mct_tracking_statuses {
        if let Some(id) = find_unique_by_code(&db_mct, &m.code, "situación MCT")? {
            remap.mct_statuses.insert(m.id, id);
        }
    }

    let db_jos: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, code FROM jantrar_order_statuses")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("remap load jantrar statuses", e))?;
    for j in &state.jantrar_order_statuses {
        if let Some(id) = find_unique_by_code(&db_jos, &j.code, "estado JANTRAR")? {
            remap.jantrar_statuses.insert(j.id, id);
        }
    }

    let db_audit_types: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, code FROM checklist_audit_types")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("remap load checklist_audit_types", e))?;
    for at in &state.checklist_audit_types {
        if let Some(id) = find_unique_by_code(&db_audit_types, &at.code, "tipo de auditoría checklist")? {
            remap.checklist_audit_types.insert(at.id, id);
        }
    }

    let db_tpls: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, code FROM checklist_templates")
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("remap load checklist_templates", e))?;
    for tpl in &state.checklist_templates {
        if let Some(id) = find_unique_by_code(&db_tpls, &tpl.code, "plantilla checklist")? {
            remap.checklist_templates.insert(tpl.id, id);
        }
    }

    let db_cats: Vec<(Uuid, Uuid, String)> =
        sqlx::query_as("SELECT id, template_id, name FROM checklist_categories")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("remap load checklist_categories", e))?;
    for c in &state.checklist_categories {
        let Some(mapped_tpl) = remap.checklist_templates.get(&c.template_id).copied() else {
            continue;
        };
        let target_name = norm_key(&c.name);
        let mut matched: Option<Uuid> = None;
        for (id, tid, name) in &db_cats {
            if *tid == mapped_tpl && norm_key(name) == target_name {
                if matched.is_some() {
                    return Err((
                        StatusCode::CONFLICT,
                        format!(
                            "Coincidencia ambigua para categoría checklist '{}' en destino.",
                            c.name
                        ),
                    ));
                }
                matched = Some(*id);
            }
        }
        if let Some(id) = matched {
            remap.checklist_categories.insert(c.id, id);
        }
    }

    let db_items: Vec<(Uuid, Uuid, String)> =
        sqlx::query_as("SELECT id, category_id, label FROM checklist_items")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("remap load checklist_items", e))?;
    for it in &state.checklist_items {
        let Some(mapped_cat) = remap.checklist_categories.get(&it.category_id).copied() else {
            continue;
        };
        let target_label = norm_key(&it.label);
        let mut matched: Option<Uuid> = None;
        for (id, cid, label) in &db_items {
            if *cid == mapped_cat && norm_key(label) == target_label {
                if matched.is_some() {
                    return Err((
                        StatusCode::CONFLICT,
                        format!(
                            "Coincidencia ambigua para ítem checklist '{}' en destino.",
                            it.label
                        ),
                    ));
                }
                matched = Some(*id);
            }
        }
        if let Some(id) = matched {
            remap.checklist_items.insert(it.id, id);
        }
    }

    Ok(())
}

async fn seed_user_remap_from_target_db(
    tx: &mut Transaction<'_, Postgres>,
    remap: &mut IdRemap,
    parsed: &ParsedStateBackup,
) -> Result<(), (StatusCode, String)> {
    let db_users: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, username FROM users")
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("remap load users", e))?;
    let mut db_ids_set: HashSet<Uuid> = HashSet::with_capacity(db_users.len());
    for (id, uname) in &db_users {
        remap.users_by_name.insert(norm_key(uname), *id);
        db_ids_set.insert(*id);
    }

    if parsed.manifest.includes_users_roles {
        for u in &parsed.state.users {
            if let Some(&target_id) = remap.users_by_name.get(&norm_key(&u.username)) {
                remap.users.insert(u.id, target_id);
            }
        }
    } else {
        for id in db_ids_set {
            remap.users.insert(id, id);
        }
    }
    Ok(())
}

async fn clear_operational_tables_tx(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<(), (StatusCode, String)> {
    for stmt in [
        "DELETE FROM outside_ense_requests",
        "DELETE FROM technician_route_history",
        "DELETE FROM technician_daily_assignments",
        "DELETE FROM external_order_references",
        "DELETE FROM work_orders",
        "DELETE FROM import_batches",
    ] {
        sqlx::query(stmt)
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("backup clear operational", e))?;
    }
    Ok(())
}

async fn clear_checklists_tx(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<(), (StatusCode, String)> {
    // ON DELETE CASCADE desde checklist_inspections limpia answers, assistants, attachments y logs
    // de forma atómica y compatible con el trigger de inmutabilidad en checklist_inspection_logs.
    sqlx::query("DELETE FROM checklist_inspections")
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("backup clear checklist_inspections", e))?;
    Ok(())
}

async fn snapshot_target_user_base_system_codes(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<SavedTargetUserRefs, (StatusCode, String)> {
    let base_code_by_user: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT u.id, b.code FROM users u JOIN bases b ON b.id = u.base_id",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("snapshot users.base_id", e))?;

    let user_base_codes: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT ub.user_id, b.code FROM user_bases ub JOIN bases b ON b.id = ub.base_id",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("snapshot user_bases", e))?;

    let user_system_codes: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT us.user_id, s.code FROM user_systems us JOIN external_systems s ON s.id = us.system_id",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("snapshot user_systems", e))?;

    Ok(SavedTargetUserRefs {
        base_code_by_user,
        user_base_codes,
        user_system_codes,
    })
}

async fn rebind_saved_target_user_refs(
    tx: &mut Transaction<'_, Postgres>,
    saved: &SavedTargetUserRefs,
) -> Result<(), (StatusCode, String)> {
    let bases: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, code FROM bases")
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("rebind load bases", e))?;
    let base_by_code: HashMap<String, Uuid> = bases
        .into_iter()
        .map(|(id, c)| (c.trim().to_uppercase(), id))
        .collect();

    let systems: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, code FROM external_systems")
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("rebind load systems", e))?;
    let sys_by_code: HashMap<String, Uuid> = systems
        .into_iter()
        .map(|(id, c)| (c.trim().to_uppercase(), id))
        .collect();

    for (uid, bcode) in &saved.base_code_by_user {
        if let Some(&bid) = base_by_code.get(&bcode.trim().to_uppercase()) {
            sqlx::query("UPDATE users SET base_id = $1 WHERE id = $2")
                .bind(bid)
                .bind(uid)
                .execute(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("rebind user base_id", e))?;
        }
    }
    for (uid, bcode) in &saved.user_base_codes {
        if let Some(&bid) = base_by_code.get(&bcode.trim().to_uppercase()) {
            sqlx::query(
                "INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
            )
            .bind(uid)
            .bind(bid)
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("rebind user_bases", e))?;
        }
    }
    for (uid, scode) in &saved.user_system_codes {
        if let Some(&sid) = sys_by_code.get(&scode.trim().to_uppercase()) {
            sqlx::query(
                "INSERT INTO user_systems (user_id, system_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
            )
            .bind(uid)
            .bind(sid)
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("rebind user_systems", e))?;
        }
    }
    Ok(())
}

async fn restore_core_bases_and_systems_tx(
    tx: &mut Transaction<'_, Postgres>,
    parsed: &ParsedStateBackup,
    is_clean_replace: bool,
    restore_users: bool,
    remap: &mut IdRemap,
) -> Result<Option<SavedTargetUserRefs>, (StatusCode, String)> {
    let saved_refs = if is_clean_replace {
        let saved = if !restore_users {
            Some(snapshot_target_user_base_system_codes(tx).await?)
        } else {
            None
        };
        sqlx::query("UPDATE users SET base_id = NULL")
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("backup clear users.base_id", e))?;
        sqlx::query("DELETE FROM user_bases")
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("backup clear user_bases", e))?;
        sqlx::query("DELETE FROM user_systems")
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("backup clear user_systems", e))?;
        if restore_users {
            sqlx::query("UPDATE users SET created_by = NULL")
                .execute(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("backup clear users.created_by", e))?;
        }

        // Limpiar catálogos y mapeos dependientes en orden inverso de claves foráneas
        for stmt in [
            "DELETE FROM brand_logos",
            "DELETE FROM geocode_cache",
            "DELETE FROM warranty_scheme_rules",
            "DELETE FROM warranty_policy_settings",
            "DELETE FROM origin_admin_queue_patterns",
            "DELETE FROM priority_configs",
            "DELETE FROM dashboard_settings",
            "DELETE FROM sla_threshold_settings",
            "DELETE FROM external_status_mappings",
            "DELETE FROM jantrar_order_statuses",
            "DELETE FROM mct_tracking_statuses",
            "DELETE FROM order_type_configs",
            "DELETE FROM operation_subcategories",
            "DELETE FROM jireh_technician_mappings",
            "DELETE FROM technicians",
            "DELETE FROM contractor_quota_groups",
            "DELETE FROM contractor_category_limits",
            "DELETE FROM contractors",
            "DELETE FROM jireh_colonia_sectors",
            "DELETE FROM colonia_locations",
            "DELETE FROM sectors",
            "DELETE FROM jireh_base_mappings",
            "DELETE FROM system_column_mappings",
            "DELETE FROM external_systems",
            "DELETE FROM bases",
        ] {
            sqlx::query(stmt)
                .execute(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("backup clean catalog tables", e))?;
        }

        for b in &parsed.state.bases {
            sqlx::query(
                "INSERT INTO bases (id, code, name, is_active, created_at) VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(b.id)
            .bind(&b.code)
            .bind(&b.name)
            .bind(b.is_active)
            .bind(b.created_at)
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore insert base", e))?;
            remap.bases.insert(b.id, b.id);
        }

        for s in &parsed.state.external_systems {
            sqlx::query(
                "INSERT INTO external_systems (id, code, name, description, is_default, is_active, created_at, updated_at, detected_headers) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
            )
            .bind(s.id)
            .bind(&s.code)
            .bind(&s.name)
            .bind(&s.description)
            .bind(s.is_default)
            .bind(s.is_active)
            .bind(s.created_at)
            .bind(s.updated_at)
            .bind(&s.detected_headers)
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore insert external_system", e))?;
            remap.systems.insert(s.id, s.id);
        }
        saved
    } else {
    // Modo seguro conservando órdenes/usuarios existentes: upsert estricto por código + IdRemap
        let existing_db_bases: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, code FROM bases")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore check bases", e))?;
        for b in &parsed.state.bases {
            check_id_collision_by_code(b.id, &b.code, &existing_db_bases, "base")?;
            let existing_id = find_unique_by_code(&existing_db_bases, &b.code, "base")?;
            let target_id: Uuid = if let Some(eid) = existing_id {
                sqlx::query(
                    "UPDATE bases SET name = $1, is_active = $2 WHERE id = $3",
                )
                .bind(&b.name)
                .bind(b.is_active)
                .bind(eid)
                .execute(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore update base", e))?;
                eid
            } else {
                sqlx::query_scalar(
                    "INSERT INTO bases (id, code, name, is_active, created_at) VALUES ($1, $2, $3, $4, $5) RETURNING id",
                )
                .bind(b.id)
                .bind(&b.code)
                .bind(&b.name)
                .bind(b.is_active)
                .bind(b.created_at)
                .fetch_one(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore insert base upsert", e))?
            };
            remap.bases.insert(b.id, target_id);
        }

        let existing_db_systems: Vec<(Uuid, String)> =
            sqlx::query_as("SELECT id, code FROM external_systems")
                .fetch_all(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore check systems", e))?;
        for s in &parsed.state.external_systems {
            check_id_collision_by_code(s.id, &s.code, &existing_db_systems, "sistema externo")?;
            let existing_id = find_unique_by_code(&existing_db_systems, &s.code, "sistema externo")?;
            let target_id: Uuid = if let Some(eid) = existing_id {
                sqlx::query(
                    "UPDATE external_systems SET name = $1, description = $2, is_default = $3, is_active = $4, detected_headers = $5, updated_at = $6 WHERE id = $7",
                )
                .bind(&s.name)
                .bind(&s.description)
                .bind(s.is_default)
                .bind(s.is_active)
                .bind(&s.detected_headers)
                .bind(s.updated_at)
                .bind(eid)
                .execute(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore update external_system", e))?;
                eid
            } else {
                sqlx::query_scalar(
                    "INSERT INTO external_systems (id, code, name, description, is_default, is_active, created_at, updated_at, detected_headers) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id",
                )
                .bind(s.id)
                .bind(&s.code)
                .bind(&s.name)
                .bind(&s.description)
                .bind(s.is_default)
                .bind(s.is_active)
                .bind(s.created_at)
                .bind(s.updated_at)
                .bind(&s.detected_headers)
                .fetch_one(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore insert external_system upsert", e))?
            };
            remap.systems.insert(s.id, target_id);
        }
        None
    };

    Ok(saved_refs)
}

async fn restore_users_and_roles_tx(
    tx: &mut Transaction<'_, Postgres>,
    auth_user: &AuthenticatedUser,
    parsed: &ParsedStateBackup,
    is_full_clean_users_replace: bool,
    remap: &mut IdRemap,
) -> Result<(), (StatusCode, String)> {
    // 0. Validación previa de compatibilidad de bases, sistemas y roles antes de mutar usuarios
    let role_ids_in_backup: HashSet<Uuid> = parsed.state.roles.iter().map(|r| r.id).collect();
    let user_ids_in_backup: HashSet<Uuid> = parsed.state.users.iter().map(|u| u.id).collect();

    for u in &parsed.state.users {
        if !role_ids_in_backup.contains(&u.role_id) {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("Usuario '{}' referencia un rol faltante en el respaldo.", u.username),
            ));
        }
        if let Some(old_bid) = u.base_id
            && !remap.bases.contains_key(&old_bid)
        {
            return Err((
                StatusCode::BAD_REQUEST,
                format!(
                    "Usuario '{}' referencia una base asignada que no existe en destino. Activa 'Restaurar Configuración' o crea la base primero.",
                    u.username
                ),
            ));
        }
    }
    for ub in &parsed.state.user_bases {
        if !user_ids_in_backup.contains(&ub.user_id) {
            return Err((
                StatusCode::BAD_REQUEST,
                "El respaldo contiene una relación user_bases huérfana.".to_string(),
            ));
        }
        if !remap.bases.contains_key(&ub.base_id) {
            return Err((
                StatusCode::BAD_REQUEST,
                "Un usuario del respaldo tiene asignada una base en user_bases que no existe en el servidor destino. Activa 'Restaurar Configuración' o crea la base primero.".to_string(),
            ));
        }
    }
    for us in &parsed.state.user_systems {
        if !user_ids_in_backup.contains(&us.user_id) {
            return Err((
                StatusCode::BAD_REQUEST,
                "El respaldo contiene una relación user_systems huérfana.".to_string(),
            ));
        }
        if !remap.systems.contains_key(&us.system_id) {
            return Err((
                StatusCode::BAD_REQUEST,
                "Un usuario del respaldo tiene asignado un sistema externo en user_systems que no existe en el servidor destino. Activa 'Restaurar Configuración' o crea el sistema primero.".to_string(),
            ));
        }
    }

    let existing_users: Vec<(Uuid, String, Option<String>)> =
        sqlx::query_as("SELECT id, username, email FROM users")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore list existing users", e))?;

    let backup_usernames: HashSet<String> = parsed
        .state
        .users
        .iter()
        .map(|u| norm_key(&u.username))
        .collect();
    let backup_emails_by_user: Vec<(String, String)> = parsed
        .state
        .users
        .iter()
        .filter_map(|u| {
            u.email
                .as_deref()
                .map(|e| (norm_key(&u.username), e.trim().to_lowercase()))
        })
        .collect();

    if !is_full_clean_users_replace {
        for (eid, uname, email_opt) in &existing_users {
            let upper = norm_key(uname);
            if !backup_usernames.contains(&upper)
                && let Some(em) = email_opt
            {
                let em_low = em.trim().to_lowercase();
                if let Some((conflict_uname, _)) =
                    backup_emails_by_user.iter().find(|(_, be)| *be == em_low)
                {
                    let _ = eid;
                    return Err((
                        StatusCode::CONFLICT,
                        format!(
                            "Conflicto de correo electrónico: el usuario del respaldo '{}' comparte el correo '{}' con el usuario local existente '{}'.",
                            conflict_uname, em, uname
                        ),
                    ));
                }
            }
        }
    }

    let existing_db_roles: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, code FROM roles")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore list existing roles", e))?;

    // 1. Upsert roles por código normalizado sin escalamiento de permisos
    let mut kept_role_ids: HashSet<Uuid> = HashSet::new();
    for r in &parsed.state.roles {
        check_id_collision_by_code(r.id, &r.code, &existing_db_roles, "rol")?;
        let norm_perms = normalized_permissions(r.hierarchy_rank, &r.permissions);
        let existing_role_id = find_unique_by_code(&existing_db_roles, &r.code, "rol")?;
        let target_id: Uuid = if let Some(eid) = existing_role_id {
            sqlx::query(
                r#"
                UPDATE roles
                SET name = $1,
                    description = $2,
                    department = $3,
                    company_scope = $4,
                    hierarchy_rank = $5,
                    color_hex = $6,
                    can_view_security_module = $7,
                    can_manage_roles = $8,
                    can_manage_users = $9,
                    can_assign_bases = $10,
                    is_system = $11,
                    is_active = $12,
                    permissions = $13,
                    updated_at = $14
                WHERE id = $15
                "#,
            )
            .bind(&r.name)
            .bind(&r.description)
            .bind(&r.department)
            .bind(&r.company_scope)
            .bind(r.hierarchy_rank)
            .bind(&r.color_hex)
            .bind(r.can_view_security_module)
            .bind(r.can_manage_roles)
            .bind(r.can_manage_users)
            .bind(r.can_assign_bases)
            .bind(r.is_system)
            .bind(r.is_active)
            .bind(&norm_perms)
            .bind(r.updated_at)
            .bind(eid)
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore update role", e))?;
            eid
        } else {
            sqlx::query_scalar(
                r#"
                INSERT INTO roles (
                    id, code, name, description, created_at, department, company_scope,
                    hierarchy_rank, color_hex, can_view_security_module, can_manage_roles,
                    can_manage_users, can_assign_bases, is_system, is_active, permissions, updated_at
                )
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17)
                RETURNING id
                "#,
            )
            .bind(r.id)
            .bind(&r.code)
            .bind(&r.name)
            .bind(&r.description)
            .bind(r.created_at)
            .bind(&r.department)
            .bind(&r.company_scope)
            .bind(r.hierarchy_rank)
            .bind(&r.color_hex)
            .bind(r.can_view_security_module)
            .bind(r.can_manage_roles)
            .bind(r.can_manage_users)
            .bind(r.can_assign_bases)
            .bind(r.is_system)
            .bind(r.is_active)
            .bind(&norm_perms)
            .bind(r.updated_at)
            .fetch_one(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore insert role", e))?
        };
        remap.roles.insert(r.id, target_id);
        kept_role_ids.insert(target_id);
    }

    // 2. Solo en reemplazo total de servidor limpiar correos colisionantes de cuentas temporales que serán eliminadas
    if is_full_clean_users_replace {
        for (eid, uname, email_opt) in &existing_users {
            let upper = norm_key(uname);
            if !backup_usernames.contains(&upper)
                && let Some(em) = email_opt
            {
                let em_low = em.trim().to_lowercase();
                if backup_emails_by_user.iter().any(|(_, be)| *be == em_low) {
                    sqlx::query("UPDATE users SET email = NULL WHERE id = $1")
                        .bind(eid)
                        .execute(&mut **tx)
                        .await
                        .map_err(|e| crate::errors::db_err("restore clear colliding email", e))?;
                }
            }
        }
    }

    // 3. Upsert usuarios por username (conservando ID existente si coincide)
    let mut kept_user_ids: HashSet<Uuid> = HashSet::new();
    let mut restored_user_ids: Vec<Uuid> = Vec::with_capacity(parsed.state.users.len());
    kept_user_ids.insert(auth_user.user_id);

    for u in &parsed.state.users {
        let role_id = *remap.roles.get(&u.role_id).ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                format!("Usuario '{}' referencia un rol faltante en el respaldo.", u.username),
            )
        })?;
        let mapped_base = map_required_id(
            &remap.bases,
            u.base_id,
            &format!("Usuario '{}' referencia una base faltante.", u.username),
        )?;

        let existing_id = existing_users
            .iter()
            .find(|(_, uname, _)| uname.trim().eq_ignore_ascii_case(u.username.trim()))
            .map(|(id, _, _)| *id);

        if existing_id.is_none() {
            check_id_collision_by_code(u.id, &u.username, &existing_users.iter().map(|(id, un, _)| (*id, un.clone())).collect::<Vec<_>>(), "usuario")?;
        }

        let target_id = if let Some(eid) = existing_id {
            let active_val = if eid == auth_user.user_id { true } else { u.is_active };
            let must_change_val = if eid == auth_user.user_id {
                false
            } else {
                u.must_change_password
            };
            sqlx::query(
                r#"
                UPDATE users
                SET full_name = $1,
                    email = $2,
                    password_hash = $3,
                    role_id = $4,
                    base_id = $5,
                    is_active = $6,
                    updated_at = $7,
                    job_title = $8,
                    department = $9,
                    phone = $10,
                    all_bases = $11,
                    must_change_password = $12,
                    last_login_at = $13,
                    all_systems = $14,
                    theme_id = $15,
                    theme_mode = $16,
                    ui_preferences = $17
                WHERE id = $18
                "#,
            )
            .bind(&u.full_name)
            .bind(&u.email)
            .bind(&u.password_hash)
            .bind(role_id)
            .bind(mapped_base)
            .bind(active_val)
            .bind(u.updated_at)
            .bind(&u.job_title)
            .bind(&u.department)
            .bind(&u.phone)
            .bind(u.all_bases)
            .bind(must_change_val)
            .bind(u.last_login_at)
            .bind(u.all_systems)
            .bind(&u.theme_id)
            .bind(&u.theme_mode)
            .bind(&u.ui_preferences)
            .bind(eid)
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore update user", e))?;
            eid
        } else {
            sqlx::query(
                r#"
                INSERT INTO users (
                    id, username, full_name, email, password_hash, role_id, base_id,
                    is_active, created_at, updated_at, job_title, department, phone,
                    all_bases, must_change_password, last_login_at, created_by,
                    all_systems, theme_id, theme_mode, ui_preferences
                )
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, NULL, $17, $18, $19, $20)
                "#,
            )
            .bind(u.id)
            .bind(&u.username)
            .bind(&u.full_name)
            .bind(&u.email)
            .bind(&u.password_hash)
            .bind(role_id)
            .bind(mapped_base)
            .bind(u.is_active)
            .bind(u.created_at)
            .bind(u.updated_at)
            .bind(&u.job_title)
            .bind(&u.department)
            .bind(&u.phone)
            .bind(u.all_bases)
            .bind(u.must_change_password)
            .bind(u.last_login_at)
            .bind(u.all_systems)
            .bind(&u.theme_id)
            .bind(&u.theme_mode)
            .bind(&u.ui_preferences)
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore insert user", e))?;
            u.id
        };

        remap.users.insert(u.id, target_id);
        remap.users_by_name.insert(norm_key(&u.username), target_id);
        kept_user_ids.insert(target_id);
        restored_user_ids.push(target_id);
    }

    // Re-vincular created_by ahora que todos los usuarios están insertados
    for u in &parsed.state.users {
        if let Some(old_cb) = u.created_by
            && let (Some(&target_u), Some(&target_cb)) =
                (remap.users.get(&u.id), remap.users.get(&old_cb))
        {
            sqlx::query("UPDATE users SET created_by = $1 WHERE id = $2")
                .bind(target_cb)
                .bind(target_u)
                .execute(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore user created_by", e))?;
        }
    }

    // Reconstruir user_bases y user_systems EXCLUSIVAMENTE para los user_id restaurados (preserva usuarios locales)
    if !restored_user_ids.is_empty() {
        sqlx::query("DELETE FROM user_bases WHERE user_id = ANY($1)")
            .bind(&restored_user_ids)
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore clear scoped user_bases", e))?;
        for ub in &parsed.state.user_bases {
            let uid = *remap.users.get(&ub.user_id).ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    "user_bases referencia usuario faltante tras restauración.".to_string(),
                )
            })?;
            let bid = *remap.bases.get(&ub.base_id).ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    "user_bases referencia base faltante tras restauración.".to_string(),
                )
            })?;
            sqlx::query(
                "INSERT INTO user_bases (user_id, base_id, created_at) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
            )
            .bind(uid)
            .bind(bid)
            .bind(ub.created_at)
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore insert user_bases", e))?;
        }

        sqlx::query("DELETE FROM user_systems WHERE user_id = ANY($1)")
            .bind(&restored_user_ids)
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore clear scoped user_systems", e))?;
        for us in &parsed.state.user_systems {
            let uid = *remap.users.get(&us.user_id).ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    "user_systems referencia usuario faltante tras restauración.".to_string(),
                )
            })?;
            let sid = *remap.systems.get(&us.system_id).ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    "user_systems referencia sistema faltante tras restauración.".to_string(),
                )
            })?;
            sqlx::query(
                "INSERT INTO user_systems (user_id, system_id, created_at) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
            )
            .bind(uid)
            .bind(sid)
            .bind(us.created_at)
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore insert user_systems", e))?;
        }
    }

    if is_full_clean_users_replace {
        // Solo en clonación total de servidor: eliminar cuentas temporales no respaldadas (conservando auth_user actual)
        for (eid, _, _) in &existing_users {
            if !kept_user_ids.contains(eid) {
                sqlx::query("DELETE FROM users WHERE id = $1")
                    .bind(eid)
                    .execute(&mut **tx)
                    .await
                    .map_err(|e| crate::errors::db_err("restore cleanup unbacked user", e))?;
            }
        }
        sqlx::query(
            "DELETE FROM roles r WHERE r.id <> ALL($1) AND NOT EXISTS (SELECT 1 FROM users u WHERE u.role_id = r.id)",
        )
        .bind(kept_role_ids.into_iter().collect::<Vec<_>>())
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore cleanup unbacked roles", e))?;

        sqlx::query("DELETE FROM user_sessions WHERE id <> $1")
            .bind(auth_user.session_id)
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore revoke stale sessions", e))?;
    } else if !restored_user_ids.is_empty() {
        // En restauraciones selectivas: revocar solo sesiones de las cuentas actualizadas para aplicar permisos al instante
        sqlx::query("DELETE FROM user_sessions WHERE id <> $1 AND user_id = ANY($2)")
            .bind(auth_user.session_id)
            .bind(&restored_user_ids)
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore revoke updated user sessions", e))?;
    }

    Ok(())
}

async fn restore_remaining_catalogs_tx(
    tx: &mut Transaction<'_, Postgres>,
    parsed: &ParsedStateBackup,
    is_clean_replace: bool,
    remap: &mut IdRemap,
) -> Result<(), (StatusCode, String)> {
    // 1. Mapeos de sistema y sucursal (tablas hijas no referenciadas por work_orders)
    let mut restored_sys_ids: Vec<Uuid> = Vec::with_capacity(remap.systems.len());
    for s in &parsed.state.external_systems {
        if let Some(&tid) = remap.systems.get(&s.id) {
            restored_sys_ids.push(tid);
        }
    }
    if !is_clean_replace {
        if !restored_sys_ids.is_empty() {
            sqlx::query("DELETE FROM system_column_mappings WHERE system_id = ANY($1)")
                .bind(&restored_sys_ids)
                .execute(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("clear system_column_mappings", e))?;
        }
        sqlx::query("DELETE FROM jireh_base_mappings")
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("clear jireh_base_mappings", e))?;
    }

    for chunk in parsed.state.system_column_mappings.chunks(250) {
        let mut resolved_chunk: Vec<(&BackupSystemColumnMapping, Uuid)> =
            Vec::with_capacity(chunk.len());
        for m in chunk {
            let sid = *remap.systems.get(&m.system_id).ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Mapeo de columna '{}' referencia un sistema externo faltante.",
                        m.target_field_key
                    ),
                )
            })?;
            resolved_chunk.push((m, sid));
        }
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO system_column_mappings (id, system_id, source_column_name, target_field_key, is_required, created_at, updated_at) ",
        );
        qb.push_values(resolved_chunk, |mut b, (m, sid)| {
            b.push_bind(m.id)
                .push_bind(sid)
                .push_bind(&m.source_column_name)
                .push_bind(&m.target_field_key)
                .push_bind(m.is_required)
                .push_bind(m.created_at)
                .push_bind(m.updated_at);
        });
        qb.push(" ON CONFLICT (system_id, target_field_key) DO UPDATE SET source_column_name = EXCLUDED.source_column_name, is_required = EXCLUDED.is_required, updated_at = EXCLUDED.updated_at");
        qb.build()
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore system_column_mappings", e))?;
    }

    for chunk in parsed.state.jireh_base_mappings.chunks(250) {
        let mut resolved_chunk: Vec<(&BackupJirehBaseMapping, Option<Uuid>)> =
            Vec::with_capacity(chunk.len());
        for m in chunk {
            let bid = map_required_id(
                &remap.bases,
                m.base_id,
                &format!(
                    "Homologación de sucursal '{}' referencia una base faltante en el respaldo.",
                    m.jireh_branch_name
                ),
            )?;
            resolved_chunk.push((m, bid));
        }
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO jireh_base_mappings (id, jireh_branch_name, base_id, created_at, updated_at, source_system) ",
        );
        qb.push_values(resolved_chunk, |mut b, (m, bid)| {
            b.push_bind(m.id)
                .push_bind(&m.jireh_branch_name)
                .push_bind(bid)
                .push_bind(m.created_at)
                .push_bind(m.updated_at)
                .push_bind(&m.source_system);
        });
        qb.push(" ON CONFLICT (source_system, jireh_branch_name) DO UPDATE SET base_id = EXCLUDED.base_id, updated_at = EXCLUDED.updated_at");
        qb.build()
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore jireh_base_mappings", e))?;
    }

    // 2. Contratistas, límites y bolsas
    let existing_db_contractors: Vec<(Uuid, String)> = if is_clean_replace {
        Vec::new()
    } else {
        sqlx::query_as("SELECT id, name FROM contractors")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore list contractors", e))?
    };
    let mut restored_contractor_ids: Vec<Uuid> = Vec::with_capacity(parsed.state.contractors.len());
    for c in &parsed.state.contractors {
        let target_id: Uuid = if is_clean_replace {
            sqlx::query_scalar(
                "INSERT INTO contractors (id, name, is_active, created_at, allow_mixed_categories, allow_mct_exceptions, default_daily_limit, warranty_category_codes) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
            )
            .bind(c.id)
            .bind(&c.name)
            .bind(c.is_active)
            .bind(c.created_at)
            .bind(c.allow_mixed_categories)
            .bind(c.allow_mct_exceptions)
            .bind(c.default_daily_limit)
            .bind(&c.warranty_category_codes)
            .fetch_one(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore insert contractor", e))?
        } else {
            check_id_collision_by_code(c.id, &c.name, &existing_db_contractors, "contratista")?;
            if let Some(eid) = find_unique_by_code(&existing_db_contractors, &c.name, "contratista")? {
                sqlx::query(
                    "UPDATE contractors SET is_active = $1, allow_mixed_categories = $2, allow_mct_exceptions = $3, default_daily_limit = $4, warranty_category_codes = $5 WHERE id = $6",
                )
                .bind(c.is_active)
                .bind(c.allow_mixed_categories)
                .bind(c.allow_mct_exceptions)
                .bind(c.default_daily_limit)
                .bind(&c.warranty_category_codes)
                .bind(eid)
                .execute(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore update contractor", e))?;
                eid
            } else {
                sqlx::query_scalar(
                    "INSERT INTO contractors (id, name, is_active, created_at, allow_mixed_categories, allow_mct_exceptions, default_daily_limit, warranty_category_codes) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
                )
                .bind(c.id)
                .bind(&c.name)
                .bind(c.is_active)
                .bind(c.created_at)
                .bind(c.allow_mixed_categories)
                .bind(c.allow_mct_exceptions)
                .bind(c.default_daily_limit)
                .bind(&c.warranty_category_codes)
                .fetch_one(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore insert contractor upsert", e))?
            }
        };
        remap.contractors.insert(c.id, target_id);
        restored_contractor_ids.push(target_id);
    }

    if !is_clean_replace && !restored_contractor_ids.is_empty() {
        sqlx::query("DELETE FROM contractor_category_limits WHERE contractor_id = ANY($1)")
            .bind(&restored_contractor_ids)
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("clear contractor_category_limits", e))?;
        sqlx::query("DELETE FROM contractor_quota_groups WHERE contractor_id = ANY($1)")
            .bind(&restored_contractor_ids)
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("clear contractor_quota_groups", e))?;
    }

    for l in &parsed.state.contractor_category_limits {
        let cid = *remap.contractors.get(&l.contractor_id).ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                format!(
                    "Límite diario de categoría '{}' referencia un contratista faltante.",
                    l.category_code
                ),
            )
        })?;
        sqlx::query(
            "INSERT INTO contractor_category_limits (id, contractor_id, category_code, daily_max_orders, created_at, updated_at) VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(l.id)
        .bind(cid)
        .bind(&l.category_code)
        .bind(l.daily_max_orders)
        .bind(l.created_at)
        .bind(l.updated_at)
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore contractor_category_limits", e))?;
    }

    for g in &parsed.state.contractor_quota_groups {
        let cid = *remap.contractors.get(&g.contractor_id).ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                format!(
                    "Grupo de cuota '{}' referencia un contratista faltante.",
                    g.code
                ),
            )
        })?;
        sqlx::query(
            "INSERT INTO contractor_quota_groups (id, contractor_id, code, name, daily_max_orders, category_codes, is_catch_all, sort_order, created_at, updated_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(g.id)
        .bind(cid)
        .bind(&g.code)
        .bind(&g.name)
        .bind(g.daily_max_orders)
        .bind(&g.category_codes)
        .bind(g.is_catch_all)
        .bind(g.sort_order)
        .bind(g.created_at)
        .bind(g.updated_at)
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore contractor_quota_groups", e))?;
    }

    // 3. Técnicos y homologaciones
    let target_user_ids: std::collections::HashSet<Uuid> =
        sqlx::query_scalar::<_, Uuid>("SELECT id FROM users")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore list users for technicians", e))?
            .into_iter()
            .collect();
    let existing_db_techs: Vec<(Uuid, Option<String>, String, Option<Uuid>)> = if is_clean_replace {
        Vec::new()
    } else {
        sqlx::query_as("SELECT id, code, full_name, base_id FROM technicians")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore list technicians", e))?
    };
    let mut restored_tech_ids: Vec<Uuid> = Vec::with_capacity(parsed.state.technicians.len());
    for t in &parsed.state.technicians {
        let bid = map_required_id(
            &remap.bases,
            t.base_id,
            &format!("Técnico '{}' referencia una base inexistente.", t.full_name),
        )?;
        let cid = map_required_id(
            &remap.contractors,
            t.contractor_id,
            &format!("Técnico '{}' referencia un contratista inexistente.", t.full_name),
        )?;
        let mapped_status_changed_by = t.status_changed_by.and_then(|uid| {
            remap
                .users
                .get(&uid)
                .copied()
                .filter(|mapped| target_user_ids.contains(mapped))
                .or_else(|| target_user_ids.contains(&uid).then_some(uid))
        });
        let target_id: Uuid = if is_clean_replace {
            sqlx::query_scalar(
                "INSERT INTO technicians (id, code, full_name, base_id, contractor_id, phone, is_active, crew_role, created_at, updated_at, default_category_code, status_note, status_changed_at, status_changed_by, status_changed_by_name) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15) RETURNING id",
            )
            .bind(t.id)
            .bind(&t.code)
            .bind(&t.full_name)
            .bind(bid)
            .bind(cid)
            .bind(&t.phone)
            .bind(t.is_active)
            .bind(&t.crew_role)
            .bind(t.created_at)
            .bind(t.updated_at)
            .bind(&t.default_category_code)
            .bind(&t.status_note)
            .bind(t.status_changed_at)
            .bind(mapped_status_changed_by)
            .bind(&t.status_changed_by_name)
            .fetch_one(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore insert technician", e))?
        } else {
            let existing = find_unique_technician(t, bid, &existing_db_techs)?;
            if let Some(eid) = existing {
                sqlx::query(
                    "UPDATE technicians SET full_name = $1, base_id = $2, contractor_id = $3, phone = $4, is_active = $5, crew_role = $6, updated_at = $7, default_category_code = $8, status_note = $9, status_changed_at = $10, status_changed_by = $11, status_changed_by_name = $12 WHERE id = $13",
                )
                .bind(&t.full_name)
                .bind(bid)
                .bind(cid)
                .bind(&t.phone)
                .bind(t.is_active)
                .bind(&t.crew_role)
                .bind(t.updated_at)
                .bind(&t.default_category_code)
                .bind(&t.status_note)
                .bind(t.status_changed_at)
                .bind(mapped_status_changed_by)
                .bind(&t.status_changed_by_name)
                .bind(eid)
                .execute(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore update technician", e))?;
                eid
            } else {
                if let Some((_, existing_code, existing_name, _)) =
                    existing_db_techs.iter().find(|(id, _, _, _)| *id == t.id)
                {
                    return Err((
                        StatusCode::CONFLICT,
                        format!(
                            "Conflicto de identidad para técnico '{}': el UUID {} ya pertenece a '{}' ({:?}) en destino.",
                            t.full_name, t.id, existing_name, existing_code
                        ),
                    ));
                }
                sqlx::query_scalar(
                    "INSERT INTO technicians (id, code, full_name, base_id, contractor_id, phone, is_active, crew_role, created_at, updated_at, default_category_code, status_note, status_changed_at, status_changed_by, status_changed_by_name) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15) RETURNING id",
                )
                .bind(t.id)
                .bind(&t.code)
                .bind(&t.full_name)
                .bind(bid)
                .bind(cid)
                .bind(&t.phone)
                .bind(t.is_active)
                .bind(&t.crew_role)
                .bind(t.created_at)
                .bind(t.updated_at)
                .bind(&t.default_category_code)
                .bind(&t.status_note)
                .bind(t.status_changed_at)
                .bind(mapped_status_changed_by)
                .bind(&t.status_changed_by_name)
                .fetch_one(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore insert technician sync", e))?
            }
        };
        remap.technicians.insert(t.id, target_id);
        restored_tech_ids.push(target_id);
    }

    if !is_clean_replace && !restored_tech_ids.is_empty() {
        sqlx::query("DELETE FROM jireh_technician_mappings WHERE technician_id = ANY($1)")
            .bind(&restored_tech_ids)
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("clear jireh_technician_mappings", e))?;
    }
    for chunk in parsed.state.jireh_technician_mappings.chunks(250) {
        let mut resolved_chunk: Vec<(&BackupJirehTechnicianMapping, Uuid)> =
            Vec::with_capacity(chunk.len());
        for m in chunk {
            let tid = *remap.technicians.get(&m.technician_id).ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Homologación técnica '{}' referencia un técnico faltante en el respaldo.",
                        m.jireh_tech_name
                    ),
                )
            })?;
            resolved_chunk.push((m, tid));
        }
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO jireh_technician_mappings (id, jireh_tech_name, technician_id, created_at, updated_at) ",
        );
        qb.push_values(resolved_chunk, |mut b, (m, tid)| {
            b.push_bind(m.id)
                .push_bind(&m.jireh_tech_name)
                .push_bind(tid)
                .push_bind(m.created_at)
                .push_bind(m.updated_at);
        });
        qb.push(" ON CONFLICT (jireh_tech_name) DO UPDATE SET technician_id = EXCLUDED.technician_id, updated_at = EXCLUDED.updated_at");
        qb.build()
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore jireh_technician_mappings", e))?;
    }

    // 4. Sectores, polígonos, colonias, pines y caché de geocodificación
    let existing_db_sectors: Vec<(Uuid, String)> = if is_clean_replace {
        Vec::new()
    } else {
        sqlx::query_as("SELECT id, name FROM sectors")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore list sectors", e))?
    };
    let mut restored_sector_ids: Vec<Uuid> = Vec::with_capacity(parsed.state.sectors.len());
    for s in &parsed.state.sectors {
        let bid = remap.bases.get(&s.base_id).copied().ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                format!("Sector '{}' referencia una base inexistente.", s.name),
            )
        })?;
        let target_id: Uuid = if is_clean_replace {
            sqlx::query_scalar(
                "INSERT INTO sectors (id, name, code, description, is_active, created_at, updated_at, base_id, color_hex, fill_opacity, polygon_geojson) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING id",
            )
            .bind(s.id)
            .bind(&s.name)
            .bind(&s.code)
            .bind(&s.description)
            .bind(s.is_active)
            .bind(s.created_at)
            .bind(s.updated_at)
            .bind(bid)
            .bind(&s.color_hex)
            .bind(s.fill_opacity)
            .bind(&s.polygon_geojson)
            .fetch_one(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore insert sector", e))?
        } else {
            check_id_collision_by_code(s.id, &s.name, &existing_db_sectors, "sector")?;
            if let Some(eid) = find_unique_by_code(&existing_db_sectors, &s.name, "sector")? {
                sqlx::query(
                    "UPDATE sectors SET code = $1, description = $2, is_active = $3, base_id = $4, color_hex = $5, fill_opacity = $6, polygon_geojson = $7, updated_at = $8 WHERE id = $9",
                )
                .bind(&s.code)
                .bind(&s.description)
                .bind(s.is_active)
                .bind(bid)
                .bind(&s.color_hex)
                .bind(s.fill_opacity)
                .bind(&s.polygon_geojson)
                .bind(s.updated_at)
                .bind(eid)
                .execute(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore update sector", e))?;
                eid
            } else {
                sqlx::query_scalar(
                    "INSERT INTO sectors (id, name, code, description, is_active, created_at, updated_at, base_id, color_hex, fill_opacity, polygon_geojson) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING id",
                )
                .bind(s.id)
                .bind(&s.name)
                .bind(&s.code)
                .bind(&s.description)
                .bind(s.is_active)
                .bind(s.created_at)
                .bind(s.updated_at)
                .bind(bid)
                .bind(&s.color_hex)
                .bind(s.fill_opacity)
                .bind(&s.polygon_geojson)
                .fetch_one(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore insert sector upsert", e))?
            }
        };
        remap.sectors.insert(s.id, target_id);
        restored_sector_ids.push(target_id);
    }

    if !is_clean_replace {
        if !restored_sector_ids.is_empty() {
            sqlx::query("DELETE FROM jireh_colonia_sectors WHERE sector_id = ANY($1)")
                .bind(&restored_sector_ids)
                .execute(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("clear jireh_colonia_sectors", e))?;
        }
        for stmt in ["DELETE FROM colonia_locations", "DELETE FROM geocode_cache"] {
            sqlx::query(stmt)
                .execute(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("clear sector subtables", e))?;
        }
    }

    for chunk in parsed.state.jireh_colonia_sectors.chunks(400) {
        let mut resolved_chunk: Vec<(&BackupJirehColoniaSector, Uuid)> =
            Vec::with_capacity(chunk.len());
        for jcs in chunk {
            let sid = *remap.sectors.get(&jcs.sector_id).ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Mapeo colonia '{}' referencia un sector faltante en el respaldo.",
                        jcs.colonia_name
                    ),
                )
            })?;
            resolved_chunk.push((jcs, sid));
        }
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO jireh_colonia_sectors (id, colonia_name, sector_id, created_at, updated_at) ",
        );
        qb.push_values(resolved_chunk, |mut b, (jcs, sid)| {
            b.push_bind(jcs.id)
                .push_bind(&jcs.colonia_name)
                .push_bind(sid)
                .push_bind(jcs.created_at)
                .push_bind(jcs.updated_at);
        });
        qb.push(" ON CONFLICT (colonia_name) DO UPDATE SET sector_id = EXCLUDED.sector_id, updated_at = EXCLUDED.updated_at");
        qb.build()
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore jireh_colonia_sectors", e))?;
    }

    for chunk in parsed.state.colonia_locations.chunks(400) {
        let mut resolved_chunk: Vec<(&BackupColoniaLocation, Option<Uuid>)> =
            Vec::with_capacity(chunk.len());
        for cl in chunk {
            let bid = map_required_id(
                &remap.bases,
                cl.base_id,
                &format!(
                    "Ubicación de colonia '{}' referencia una base faltante.",
                    cl.colonia_name
                ),
            )?;
            resolved_chunk.push((cl, bid));
        }
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO colonia_locations (id, colonia_name, base_id, latitude, longitude, source, created_at, updated_at) ",
        );
        qb.push_values(resolved_chunk, |mut b, (cl, bid)| {
            b.push_bind(cl.id)
                .push_bind(&cl.colonia_name)
                .push_bind(bid)
                .push_bind(cl.latitude)
                .push_bind(cl.longitude)
                .push_bind(&cl.source)
                .push_bind(cl.created_at)
                .push_bind(cl.updated_at);
        });
        qb.push(" ON CONFLICT (colonia_name) DO UPDATE SET base_id = EXCLUDED.base_id, latitude = EXCLUDED.latitude, longitude = EXCLUDED.longitude, source = EXCLUDED.source, updated_at = EXCLUDED.updated_at");
        qb.build()
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore colonia_locations", e))?;
    }

    for chunk in parsed.state.geocode_cache.chunks(300) {
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO geocode_cache (cache_key, colonia_normalized, city_normalized, query_text, provider, found, latitude, longitude, display_name, hit_count, created_at, updated_at, expires_at) ",
        );
        qb.push_values(chunk, |mut b, gc| {
            b.push_bind(&gc.cache_key)
                .push_bind(&gc.colonia_normalized)
                .push_bind(&gc.city_normalized)
                .push_bind(&gc.query_text)
                .push_bind(&gc.provider)
                .push_bind(gc.found)
                .push_bind(gc.latitude)
                .push_bind(gc.longitude)
                .push_bind(&gc.display_name)
                .push_bind(gc.hit_count)
                .push_bind(gc.created_at)
                .push_bind(gc.updated_at)
                .push_bind(gc.expires_at);
        });
        qb.build()
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore geocode_cache", e))?;
    }

    // 5. Subcategorías, tipos de orden, estados MCT/JANTRAR y homologaciones
    if !is_clean_replace {
        for stmt in [
            "DELETE FROM external_status_mappings",
            "DELETE FROM jantrar_order_statuses",
            "DELETE FROM order_type_configs",
            "DELETE FROM operation_subcategories",
        ] {
            sqlx::query(stmt)
                .execute(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("clear order/status subtables", e))?;
        }
    }

    for sub in &parsed.state.operation_subcategories {
        sqlx::query(
            "INSERT INTO operation_subcategories (id, code, name, color, description, created_at, updated_at) VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(sub.id)
        .bind(&sub.code)
        .bind(&sub.name)
        .bind(&sub.color)
        .bind(&sub.description)
        .bind(sub.created_at)
        .bind(sub.updated_at)
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore operation_subcategories", e))?;
    }

    for chunk in parsed.state.order_type_configs.chunks(250) {
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO order_type_configs (id, name, is_ense_applicable, description, created_at, updated_at, operation_category, unified_type_name) ",
        );
        qb.push_values(chunk, |mut b, ot| {
            b.push_bind(ot.id)
                .push_bind(&ot.name)
                .push_bind(ot.is_ense_applicable)
                .push_bind(&ot.description)
                .push_bind(ot.created_at)
                .push_bind(ot.updated_at)
                .push_bind(&ot.operation_category)
                .push_bind(&ot.unified_type_name);
        });
        qb.build()
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore order_type_configs", e))?;
    }

    let existing_db_mct: Vec<(Uuid, String)> = if is_clean_replace {
        Vec::new()
    } else {
        sqlx::query_as("SELECT id, code FROM mct_tracking_statuses")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore list mct_tracking_statuses", e))?
    };
    for m in &parsed.state.mct_tracking_statuses {
        let target_id: Uuid = if is_clean_replace {
            sqlx::query_scalar(
                "INSERT INTO mct_tracking_statuses (id, code, name, color_hex, is_final, sort_order, created_at, target_tab) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
            )
            .bind(m.id)
            .bind(&m.code)
            .bind(&m.name)
            .bind(&m.color_hex)
            .bind(m.is_final)
            .bind(m.sort_order)
            .bind(m.created_at)
            .bind(&m.target_tab)
            .fetch_one(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore insert mct status", e))?
        } else {
            check_id_collision_by_code(m.id, &m.code, &existing_db_mct, "situación MCT")?;
            if let Some(eid) = find_unique_by_code(&existing_db_mct, &m.code, "situación MCT")? {
                sqlx::query(
                    "UPDATE mct_tracking_statuses SET name = $1, color_hex = $2, is_final = $3, sort_order = $4, target_tab = $5 WHERE id = $6",
                )
                .bind(&m.name)
                .bind(&m.color_hex)
                .bind(m.is_final)
                .bind(m.sort_order)
                .bind(&m.target_tab)
                .bind(eid)
                .execute(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore update mct status", e))?;
                eid
            } else {
                sqlx::query_scalar(
                    "INSERT INTO mct_tracking_statuses (id, code, name, color_hex, is_final, sort_order, created_at, target_tab) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
                )
                .bind(m.id)
                .bind(&m.code)
                .bind(&m.name)
                .bind(&m.color_hex)
                .bind(m.is_final)
                .bind(m.sort_order)
                .bind(m.created_at)
                .bind(&m.target_tab)
                .fetch_one(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore insert mct status upsert", e))?
            }
        };
        remap.mct_statuses.insert(m.id, target_id);
    }

    for j in &parsed.state.jantrar_order_statuses {
        let target_id: Uuid = sqlx::query_scalar(
            "INSERT INTO jantrar_order_statuses (id, code, name, color_hex, target_tab, description, is_system, sort_order, created_at, updated_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
        )
        .bind(j.id)
        .bind(&j.code)
        .bind(&j.name)
        .bind(&j.color_hex)
        .bind(&j.target_tab)
        .bind(&j.description)
        .bind(j.is_system)
        .bind(j.sort_order)
        .bind(j.created_at)
        .bind(j.updated_at)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore insert jantrar status", e))?;
        remap.jantrar_statuses.insert(j.id, target_id);
    }

    for chunk in parsed.state.external_status_mappings.chunks(250) {
        let mut resolved_chunk: Vec<(&BackupExternalStatusMapping, Option<Uuid>, Option<Uuid>)> =
            Vec::with_capacity(chunk.len());
        for esm in chunk {
            let mct_id = map_required_id(
                &remap.mct_statuses,
                esm.mct_status_id,
                &format!(
                    "Homologación de estado '{}' referencia una situación MCT faltante.",
                    esm.external_status_name
                ),
            )?;
            let jos_id = map_required_id(
                &remap.jantrar_statuses,
                esm.jantrar_status_id,
                &format!(
                    "Homologación de estado '{}' referencia un estado JANTRAR faltante.",
                    esm.external_status_name
                ),
            )?;
            resolved_chunk.push((esm, mct_id, jos_id));
        }
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO external_status_mappings (id, source_system, external_status_name, mct_status_id, created_at, updated_at, operational_category, jantrar_status_id) ",
        );
        qb.push_values(resolved_chunk, |mut b, (esm, mct_id, jos_id)| {
            b.push_bind(esm.id)
                .push_bind(&esm.source_system)
                .push_bind(&esm.external_status_name)
                .push_bind(mct_id)
                .push_bind(esm.created_at)
                .push_bind(esm.updated_at)
                .push_bind(&esm.operational_category)
                .push_bind(jos_id);
        });
        qb.build()
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore external_status_mappings", e))?;
    }

    // 6. Gobernanza, SLA, Dashboard, Prioridades, Garantías y Logos
    if !is_clean_replace {
        for stmt in [
            "DELETE FROM origin_admin_queue_patterns",
            "DELETE FROM sla_threshold_settings",
            "DELETE FROM dashboard_settings",
            "DELETE FROM priority_configs",
            "DELETE FROM warranty_policy_settings",
            "DELETE FROM warranty_scheme_rules",
            "DELETE FROM brand_logos",
        ] {
            sqlx::query(stmt)
                .execute(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("clear governance settings", e))?;
        }
    }

    for pat in &parsed.state.origin_admin_queue_patterns {
        sqlx::query(
            "INSERT INTO origin_admin_queue_patterns (id, pattern, match_mode, description, is_active, created_at) VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(pat.id)
        .bind(&pat.pattern)
        .bind(&pat.match_mode)
        .bind(&pat.description)
        .bind(pat.is_active)
        .bind(pat.created_at)
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore origin_admin_queue_patterns", e))?;
    }

    for sla in &parsed.state.sla_threshold_settings {
        sqlx::query(
            "INSERT INTO sla_threshold_settings (id, green_max_days, yellow_max_days, red_min_days, enabled_tabs, created_at, updated_at, reprogram_alert_enabled, reprogram_alert_time, reprogram_reminder_minutes, reprogram_sound_enabled) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
        )
        .bind(sla.id)
        .bind(sla.green_max_days)
        .bind(sla.yellow_max_days)
        .bind(sla.red_min_days)
        .bind(&sla.enabled_tabs)
        .bind(sla.created_at)
        .bind(sla.updated_at)
        .bind(sla.reprogram_alert_enabled)
        .bind(&sla.reprogram_alert_time)
        .bind(sla.reprogram_reminder_minutes)
        .bind(sla.reprogram_sound_enabled)
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore sla_threshold_settings", e))?;
    }

    for ds in &parsed.state.dashboard_settings {
        sqlx::query(
            "INSERT INTO dashboard_settings (id, default_top_limit, created_at, updated_at) VALUES ($1, $2, $3, $4)",
        )
        .bind(ds.id)
        .bind(ds.default_top_limit)
        .bind(ds.created_at)
        .bind(ds.updated_at)
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore dashboard_settings", e))?;
    }

    for prio in &parsed.state.priority_configs {
        sqlx::query(
            "INSERT INTO priority_configs (level, code, name, color_hex, sort_order, created_at, updated_at) VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(prio.level)
        .bind(&prio.code)
        .bind(&prio.name)
        .bind(&prio.color_hex)
        .bind(prio.sort_order)
        .bind(prio.created_at)
        .bind(prio.updated_at)
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore priority_configs", e))?;
    }

    for wp in &parsed.state.warranty_policy_settings {
        let updated_by = wp.updated_by_user_id.and_then(|u| remap.users.get(&u).copied());
        sqlx::query(
            "INSERT INTO warranty_policy_settings (id, default_warranty_days, use_execution_date_anchor, updated_by_user_id, created_at, updated_at) VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(wp.id)
        .bind(wp.default_warranty_days)
        .bind(wp.use_execution_date_anchor)
        .bind(updated_by)
        .bind(wp.created_at)
        .bind(wp.updated_at)
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore warranty_policy_settings", e))?;
    }

    for wr in &parsed.state.warranty_scheme_rules {
        sqlx::query(
            "INSERT INTO warranty_scheme_rules (id, from_category_code, to_category_code, custom_max_days, require_executed_previous, priority_order, is_active, notes, created_at, updated_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(wr.id)
        .bind(&wr.from_category_code)
        .bind(&wr.to_category_code)
        .bind(wr.custom_max_days)
        .bind(wr.require_executed_previous)
        .bind(wr.priority_order)
        .bind(wr.is_active)
        .bind(&wr.notes)
        .bind(wr.created_at)
        .bind(wr.updated_at)
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore warranty_scheme_rules", e))?;
    }

    for logo in &parsed.state.brand_logos {
        let image_bytes = parsed.assets.get(&logo.image_asset_path).ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                format!("Falta binario de logo '{}'", logo.image_asset_path),
            )
        })?;
        let icon_192 = logo
            .icon_192_asset_path
            .as_ref()
            .and_then(|p| parsed.assets.get(p).cloned());
        let icon_mask = logo
            .icon_maskable_512_asset_path
            .as_ref()
            .and_then(|p| parsed.assets.get(p).cloned());
        let uploaded_by = logo.uploaded_by.and_then(|u| remap.users.get(&u).copied());

        sqlx::query(
            r#"
            INSERT INTO brand_logos (
                id, name, mime_type, width_px, height_px, file_size_bytes,
                image_data, icon_192_data, icon_maskable_512_data,
                sha256_hex, is_active, uploaded_by, created_at, updated_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)
            "#,
        )
        .bind(logo.id)
        .bind(&logo.name)
        .bind(&logo.mime_type)
        .bind(logo.width_px)
        .bind(logo.height_px)
        .bind(logo.file_size_bytes)
        .bind(image_bytes)
        .bind(icon_192)
        .bind(icon_mask)
        .bind(&logo.sha256_hex)
        .bind(logo.is_active)
        .bind(uploaded_by)
        .bind(logo.created_at)
        .bind(logo.updated_at)
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore insert brand_logo", e))?;
    }

    // 7. Tipos de auditoría y plantillas de Checklists (solo en formato v2+)
    if parsed.manifest.format_version >= BACKUP_FORMAT_VERSION {
        if is_clean_replace {
            for stmt in [
                "DELETE FROM checklist_items",
                "DELETE FROM checklist_categories",
                "DELETE FROM checklist_templates",
                "DELETE FROM checklist_audit_types",
            ] {
                sqlx::query(stmt)
                    .execute(&mut **tx)
                    .await
                    .map_err(|e| crate::errors::db_err("backup clean checklist config", e))?;
            }
        }

        let existing_audit_types: Vec<(Uuid, String, String)> = if is_clean_replace {
            Vec::new()
        } else {
            sqlx::query_as("SELECT id, code, name FROM checklist_audit_types")
                .fetch_all(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore list checklist_audit_types", e))?
        };
        for at in &parsed.state.checklist_audit_types {
            let created_by = at.created_by.and_then(|u| remap.users.get(&u).copied());
            let updated_by = at.updated_by.and_then(|u| remap.users.get(&u).copied());
            let target_id: Uuid = if is_clean_replace {
                sqlx::query_scalar(
                    "INSERT INTO checklist_audit_types (id, code, name, color, description, is_active, sort_order, created_by, updated_by, created_at, updated_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING id",
                )
                .bind(at.id)
                .bind(&at.code)
                .bind(&at.name)
                .bind(&at.color)
                .bind(&at.description)
                .bind(at.is_active)
                .bind(at.sort_order)
                .bind(created_by)
                .bind(updated_by)
                .bind(at.created_at)
                .bind(at.updated_at)
                .fetch_one(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore insert checklist_audit_type", e))?
            } else {
                let code_rows: Vec<(Uuid, String)> = existing_audit_types
                    .iter()
                    .map(|(id, c, _)| (*id, c.clone()))
                    .collect();
                check_id_collision_by_code(at.id, &at.code, &code_rows, "tipo de auditoría")?;
                let existing = find_unique_by_code(&code_rows, &at.code, "tipo de auditoría")?;
                let target_name = norm_key(&at.name);
                if existing_audit_types.iter().any(|(id, _, n)| {
                    Some(*id) != existing && norm_key(n) == target_name
                }) {
                    return Err((
                        StatusCode::CONFLICT,
                        format!(
                            "Conflicto en tipo de auditoría '{}': el nombre '{}' ya está asignado a otro código en destino.",
                            at.code, at.name
                        ),
                    ));
                }

                if let Some(eid) = existing {
                    sqlx::query(
                        "UPDATE checklist_audit_types SET name = $1, color = $2, description = $3, is_active = $4, sort_order = $5, updated_by = $6, updated_at = $7 WHERE id = $8",
                    )
                    .bind(&at.name)
                    .bind(&at.color)
                    .bind(&at.description)
                    .bind(at.is_active)
                    .bind(at.sort_order)
                    .bind(updated_by)
                    .bind(at.updated_at)
                    .bind(eid)
                    .execute(&mut **tx)
                    .await
                    .map_err(|e| crate::errors::db_err("restore update checklist_audit_type", e))?;
                    eid
                } else {
                    sqlx::query_scalar(
                        "INSERT INTO checklist_audit_types (id, code, name, color, description, is_active, sort_order, created_by, updated_by, created_at, updated_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING id",
                    )
                    .bind(at.id)
                    .bind(&at.code)
                    .bind(&at.name)
                    .bind(&at.color)
                    .bind(&at.description)
                    .bind(at.is_active)
                    .bind(at.sort_order)
                    .bind(created_by)
                    .bind(updated_by)
                    .bind(at.created_at)
                    .bind(at.updated_at)
                    .fetch_one(&mut **tx)
                    .await
                    .map_err(|e| crate::errors::db_err("restore insert checklist_audit_type upsert", e))?
                }
            };
            remap.checklist_audit_types.insert(at.id, target_id);
        }

        let existing_db_tpls: Vec<(Uuid, String)> = if is_clean_replace {
            Vec::new()
        } else {
            sqlx::query_as("SELECT id, code FROM checklist_templates")
                .fetch_all(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore list checklist_templates", e))?
        };
        for tpl in &parsed.state.checklist_templates {
            let audit_type_id = map_required_id(
                &remap.checklist_audit_types,
                tpl.audit_type_id,
                &format!(
                    "Plantilla checklist '{}' referencia un tipo de auditoría faltante.",
                    tpl.code
                ),
            )?;
            let created_by = tpl.created_by.and_then(|u| remap.users.get(&u).copied());
            let updated_by = tpl.updated_by.and_then(|u| remap.users.get(&u).copied());
            let target_id: Uuid = if is_clean_replace {
                sqlx::query_scalar(
                    "INSERT INTO checklist_templates (id, code, name, category_tag, description, pass_score_pct, max_photos, allow_na, is_active, sort_order, created_by, updated_by, created_at, updated_at, audit_type_id, track_quantities, allow_assistants, allow_absent_zero) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18) RETURNING id",
                )
                .bind(tpl.id)
                .bind(&tpl.code)
                .bind(&tpl.name)
                .bind(&tpl.category_tag)
                .bind(&tpl.description)
                .bind(tpl.pass_score_pct)
                .bind(tpl.max_photos)
                .bind(tpl.allow_na)
                .bind(tpl.is_active)
                .bind(tpl.sort_order)
                .bind(created_by)
                .bind(updated_by)
                .bind(tpl.created_at)
                .bind(tpl.updated_at)
                .bind(audit_type_id)
                .bind(tpl.track_quantities)
                .bind(tpl.allow_assistants)
                .bind(tpl.allow_absent_zero)
                .fetch_one(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore insert checklist_template", e))?
            } else {
                check_id_collision_by_code(tpl.id, &tpl.code, &existing_db_tpls, "plantilla checklist")?;
                let existing = find_unique_by_code(&existing_db_tpls, &tpl.code, "plantilla checklist")?;

                if let Some(eid) = existing {
                    sqlx::query(
                        "UPDATE checklist_templates SET name = $1, category_tag = $2, description = $3, pass_score_pct = $4, max_photos = $5, allow_na = $6, is_active = $7, sort_order = $8, updated_by = $9, updated_at = $10, audit_type_id = $11, track_quantities = $12, allow_assistants = $13, allow_absent_zero = $14 WHERE id = $15",
                    )
                    .bind(&tpl.name)
                    .bind(&tpl.category_tag)
                    .bind(&tpl.description)
                    .bind(tpl.pass_score_pct)
                    .bind(tpl.max_photos)
                    .bind(tpl.allow_na)
                    .bind(tpl.is_active)
                    .bind(tpl.sort_order)
                    .bind(updated_by)
                    .bind(tpl.updated_at)
                    .bind(audit_type_id)
                    .bind(tpl.track_quantities)
                    .bind(tpl.allow_assistants)
                    .bind(tpl.allow_absent_zero)
                    .bind(eid)
                    .execute(&mut **tx)
                    .await
                    .map_err(|e| crate::errors::db_err("restore update checklist_template", e))?;
                    eid
                } else {
                    sqlx::query_scalar(
                        "INSERT INTO checklist_templates (id, code, name, category_tag, description, pass_score_pct, max_photos, allow_na, is_active, sort_order, created_by, updated_by, created_at, updated_at, audit_type_id, track_quantities, allow_assistants, allow_absent_zero) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18) RETURNING id",
                    )
                    .bind(tpl.id)
                    .bind(&tpl.code)
                    .bind(&tpl.name)
                    .bind(&tpl.category_tag)
                    .bind(&tpl.description)
                    .bind(tpl.pass_score_pct)
                    .bind(tpl.max_photos)
                    .bind(tpl.allow_na)
                    .bind(tpl.is_active)
                    .bind(tpl.sort_order)
                    .bind(created_by)
                    .bind(updated_by)
                    .bind(tpl.created_at)
                    .bind(tpl.updated_at)
                    .bind(audit_type_id)
                    .bind(tpl.track_quantities)
                    .bind(tpl.allow_assistants)
                    .bind(tpl.allow_absent_zero)
                    .fetch_one(&mut **tx)
                    .await
                    .map_err(|e| crate::errors::db_err("restore insert checklist_template upsert", e))?
                }
            };
            remap.checklist_templates.insert(tpl.id, target_id);
        }

        let existing_db_cats: Vec<(Uuid, Uuid, String)> = if is_clean_replace {
            Vec::new()
        } else {
            sqlx::query_as("SELECT id, template_id, name FROM checklist_categories")
                .fetch_all(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore list checklist_categories", e))?
        };
        for cat in &parsed.state.checklist_categories {
            let tid = *remap.checklist_templates.get(&cat.template_id).ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    format!("Categoría checklist '{}' referencia una plantilla faltante.", cat.name),
                )
            })?;
            let target_id: Uuid = if is_clean_replace {
                sqlx::query_scalar(
                    "INSERT INTO checklist_categories (id, template_id, name, sort_order, created_at, updated_at) VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
                )
                .bind(cat.id)
                .bind(tid)
                .bind(&cat.name)
                .bind(cat.sort_order)
                .bind(cat.created_at)
                .bind(cat.updated_at)
                .fetch_one(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore insert checklist_category", e))?
            } else {
                let target_cat_name = norm_key(&cat.name);
                let mut existing: Option<Uuid> = None;
                for (id, db_tid, db_name) in &existing_db_cats {
                    if *db_tid == tid && norm_key(db_name) == target_cat_name {
                        if existing.is_some() {
                            return Err((
                                StatusCode::CONFLICT,
                                format!("Coincidencia ambigua en categoría checklist '{}'.", cat.name),
                            ));
                        }
                        existing = Some(*id);
                    }
                }
                if existing.is_none()
                    && existing_db_cats.iter().any(|(id, _, _)| *id == cat.id)
                {
                    return Err((
                        StatusCode::CONFLICT,
                        format!(
                            "Conflicto de identidad para categoría checklist '{}': UUID {} pertenece a otra plantilla/categoría.",
                            cat.name, cat.id
                        ),
                    ));
                }

                if let Some(eid) = existing {
                    sqlx::query(
                        "UPDATE checklist_categories SET name = $1, sort_order = $2, updated_at = $3 WHERE id = $4",
                    )
                    .bind(&cat.name)
                    .bind(cat.sort_order)
                    .bind(cat.updated_at)
                    .bind(eid)
                    .execute(&mut **tx)
                    .await
                    .map_err(|e| crate::errors::db_err("restore update checklist_category", e))?;
                    eid
                } else {
                    sqlx::query_scalar(
                        "INSERT INTO checklist_categories (id, template_id, name, sort_order, created_at, updated_at) VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
                    )
                    .bind(cat.id)
                    .bind(tid)
                    .bind(&cat.name)
                    .bind(cat.sort_order)
                    .bind(cat.created_at)
                    .bind(cat.updated_at)
                    .fetch_one(&mut **tx)
                    .await
                    .map_err(|e| crate::errors::db_err("restore insert checklist_category upsert", e))?
                }
            };
            remap.checklist_categories.insert(cat.id, target_id);
        }

        let existing_db_items: Vec<(Uuid, Uuid, String)> = if is_clean_replace {
            Vec::new()
        } else {
            sqlx::query_as("SELECT id, category_id, label FROM checklist_items")
                .fetch_all(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore list checklist_items", e))?
        };
        for it in &parsed.state.checklist_items {
            let tid = *remap.checklist_templates.get(&it.template_id).ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    format!("Ítem checklist '{}' referencia una plantilla faltante.", it.label),
                )
            })?;
            let cid = *remap.checklist_categories.get(&it.category_id).ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    format!("Ítem checklist '{}' referencia una categoría faltante.", it.label),
                )
            })?;
            let target_id: Uuid = if is_clean_replace {
                sqlx::query_scalar(
                    "INSERT INTO checklist_items (id, template_id, category_id, label, points, is_critical, require_photo, is_active, sort_order, created_at, updated_at, expected_quantity) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) RETURNING id",
                )
                .bind(it.id)
                .bind(tid)
                .bind(cid)
                .bind(&it.label)
                .bind(it.points)
                .bind(it.is_critical)
                .bind(it.require_photo)
                .bind(it.is_active)
                .bind(it.sort_order)
                .bind(it.created_at)
                .bind(it.updated_at)
                .bind(it.expected_quantity)
                .fetch_one(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore insert checklist_item", e))?
            } else {
                let target_label = norm_key(&it.label);
                let mut existing: Option<Uuid> = None;
                for (id, db_cid, db_label) in &existing_db_items {
                    if *db_cid == cid && norm_key(db_label) == target_label {
                        if existing.is_some() {
                            return Err((
                                StatusCode::CONFLICT,
                                format!("Coincidencia ambigua en ítem checklist '{}'.", it.label),
                            ));
                        }
                        existing = Some(*id);
                    }
                }
                if existing.is_none()
                    && existing_db_items.iter().any(|(id, _, _)| *id == it.id)
                {
                    return Err((
                        StatusCode::CONFLICT,
                        format!(
                            "Conflicto de identidad para ítem checklist '{}': UUID {} pertenece a otro ítem.",
                            it.label, it.id
                        ),
                    ));
                }

                if let Some(eid) = existing {
                    sqlx::query(
                        "UPDATE checklist_items SET label = $1, points = $2, is_critical = $3, require_photo = $4, is_active = $5, sort_order = $6, updated_at = $7, expected_quantity = $8 WHERE id = $9",
                    )
                    .bind(&it.label)
                    .bind(it.points)
                    .bind(it.is_critical)
                    .bind(it.require_photo)
                    .bind(it.is_active)
                    .bind(it.sort_order)
                    .bind(it.updated_at)
                    .bind(it.expected_quantity)
                    .bind(eid)
                    .execute(&mut **tx)
                    .await
                    .map_err(|e| crate::errors::db_err("restore update checklist_item", e))?;
                    eid
                } else {
                    sqlx::query_scalar(
                        "INSERT INTO checklist_items (id, template_id, category_id, label, points, is_critical, require_photo, is_active, sort_order, created_at, updated_at, expected_quantity) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) RETURNING id",
                    )
                    .bind(it.id)
                    .bind(tid)
                    .bind(cid)
                    .bind(&it.label)
                    .bind(it.points)
                    .bind(it.is_critical)
                    .bind(it.require_photo)
                    .bind(it.is_active)
                    .bind(it.sort_order)
                    .bind(it.created_at)
                    .bind(it.updated_at)
                    .bind(it.expected_quantity)
                    .fetch_one(&mut **tx)
                    .await
                    .map_err(|e| crate::errors::db_err("restore insert checklist_item upsert", e))?
                }
            };
            remap.checklist_items.insert(it.id, target_id);
        }
    }

    Ok(())
}

fn resolve_outside_ense_requester(
    r: &BackupOutsideEnseRequest,
    parsed: &ParsedStateBackup,
    remap: &IdRemap,
) -> Result<Uuid, (StatusCode, String)> {
    if parsed.manifest.includes_users_roles {
        if let Some(&uid) = remap.users.get(&r.requested_by_user_id) {
            return Ok(uid);
        }
    } else if let Some(uname) = r.requested_by_username.as_deref() {
        if let Some(&uid) = remap.users_by_name.get(&norm_key(uname)) {
            return Ok(uid);
        }
    } else if let Some(&uid) = remap.users.get(&r.requested_by_user_id) {
        return Ok(uid);
    }

    Err((
        StatusCode::BAD_REQUEST,
        format!(
            "La solicitud Fuera de Área '{}' referencia al usuario solicitante '{}' sin correspondencia en el respaldo ni en destino.",
            r.id,
            r.requested_by_username.as_deref().unwrap_or("desconocido")
        ),
    ))
}

async fn restore_work_orders_tx(
    tx: &mut Transaction<'_, Postgres>,
    parsed: &ParsedStateBackup,
    remap: &mut IdRemap,
) -> Result<(), (StatusCode, String)> {
    // 1. Lotes de importación (validando user_id estrictamente)
    for chunk in parsed.state.import_batches.chunks(250) {
        let mut resolved_chunk: Vec<(&BackupImportBatch, Option<Uuid>)> =
            Vec::with_capacity(chunk.len());
        for ib in chunk {
            let uid = map_required_id(
                &remap.users,
                ib.user_id,
                &format!(
                    "Lote de importación '{}' ({}) referencia un usuario que no existe en destino.",
                    ib.file_name, ib.id
                ),
            )?;
            resolved_chunk.push((ib, uid));
        }
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO import_batches (id, user_id, file_name, source_system, total_records, new_records, updated_records, error_count, status, details, created_at) ",
        );
        qb.push_values(resolved_chunk, |mut b, (ib, uid)| {
            b.push_bind(ib.id)
                .push_bind(uid)
                .push_bind(&ib.file_name)
                .push_bind(&ib.source_system)
                .push_bind(ib.total_records)
                .push_bind(ib.new_records)
                .push_bind(ib.updated_records)
                .push_bind(ib.error_count)
                .push_bind(&ib.status)
                .push_bind(&ib.details)
                .push_bind(ib.created_at);
            remap.valid_batches.insert(ib.id);
        });
        qb.build()
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore import_batches", e))?;
    }

    // 2. Órdenes de trabajo: toda FK legítima no nula DEBE resolver; jamás convertir a NULL
    struct ResolvedOrderRow<'a> {
        wo: &'a BackupWorkOrder,
        bid: Option<Uuid>,
        sched_tech: Option<Uuid>,
        mct_st: Option<Uuid>,
        batch_id: Option<Uuid>,
        res_sector: Option<Uuid>,
        res_tech: Option<Uuid>,
        audited_by: Option<Uuid>,
    }
    for chunk in parsed.state.work_orders.chunks(150) {
        let mut resolved_chunk: Vec<ResolvedOrderRow<'_>> = Vec::with_capacity(chunk.len());
        for wo in chunk {
            let bid = map_required_id(
                &remap.bases,
                wo.base_id,
                &format!(
                    "Orden #{} (cliente {}) referencia una base sin correspondencia en destino.",
                    wo.internal_number, wo.customer_code
                ),
            )?;
            let sched_tech = map_required_id(
                &remap.technicians,
                wo.scheduled_technician_id,
                &format!(
                    "Orden #{} (cliente {}) referencia un técnico asignado sin correspondencia en destino.",
                    wo.internal_number, wo.customer_code
                ),
            )?;
            let mct_st = map_required_id(
                &remap.mct_statuses,
                wo.mct_status_id,
                &format!(
                    "Orden #{} (cliente {}) referencia una situación MCT sin correspondencia en destino.",
                    wo.internal_number, wo.customer_code
                ),
            )?;
            let batch_id = match wo.last_import_batch_id {
                None => None,
                Some(id) if remap.valid_batches.contains(&id) => Some(id),
                Some(id) => {
                    return Err((
                        StatusCode::BAD_REQUEST,
                        format!(
                            "Orden #{} referencia el lote de importación {} ausente en el respaldo.",
                            wo.internal_number, id
                        ),
                    ));
                }
            };
            let res_sector = map_required_id(
                &remap.sectors,
                wo.resolved_sector_id,
                &format!(
                    "Orden #{} referencia un sector resuelto sin correspondencia en destino.",
                    wo.internal_number
                ),
            )?;
            let res_tech = map_required_id(
                &remap.technicians,
                wo.resolved_jireh_tech_id,
                &format!(
                    "Orden #{} referencia un técnico de origen homologado sin correspondencia en destino.",
                    wo.internal_number
                ),
            )?;
            let audited_by = map_required_id(
                &remap.users,
                wo.warranty_audited_by,
                &format!(
                    "Orden #{} referencia un usuario auditor de garantía sin correspondencia en destino.",
                    wo.internal_number
                ),
            )?;
            resolved_chunk.push(ResolvedOrderRow {
                wo,
                bid,
                sched_tech,
                mct_st,
                batch_id,
                res_sector,
                res_tech,
                audited_by,
            });
        }

        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO work_orders (id, internal_number, customer_code, sequential, customer_name, phone_primary, phone_secondary, base_id, sector, colonia, address_detail, order_type, order_reason, origin_registered_at, jireh_official_status, jireh_official_tech, jireh_completed_at, scheduled_date, scheduled_technician_id, mct_status_id, priority_level, last_import_batch_id, created_at, updated_at, plan_name, origin_visit_date, identification, equipment_details, nap, poste, origin_notes, sectorization, jireh_sucursal, is_excluded_from_ense, exclusion_reason, excluded_at, source_system, counts_toward_quota, quota_exempt_reason, resolved_tab, resolved_category, resolved_sector_id, resolved_jireh_tech_id, order_date, search_text, version, warranty_audit_status, warranty_audit_notes, warranty_audited_at, warranty_audited_by) ",
        );
        qb.push_values(resolved_chunk, |mut b, row| {
            let wo = row.wo;
            b.push_bind(wo.id)
                .push_bind(wo.internal_number)
                .push_bind(&wo.customer_code)
                .push_bind(&wo.sequential)
                .push_bind(&wo.customer_name)
                .push_bind(&wo.phone_primary)
                .push_bind(&wo.phone_secondary)
                .push_bind(row.bid)
                .push_bind(&wo.sector)
                .push_bind(&wo.colonia)
                .push_bind(&wo.address_detail)
                .push_bind(&wo.order_type)
                .push_bind(&wo.order_reason)
                .push_bind(wo.origin_registered_at)
                .push_bind(&wo.jireh_official_status)
                .push_bind(&wo.jireh_official_tech)
                .push_bind(wo.jireh_completed_at)
                .push_bind(wo.scheduled_date)
                .push_bind(row.sched_tech)
                .push_bind(row.mct_st)
                .push_bind(wo.priority_level)
                .push_bind(row.batch_id)
                .push_bind(wo.created_at)
                .push_bind(wo.updated_at)
                .push_bind(&wo.plan_name)
                .push_bind(wo.origin_visit_date)
                .push_bind(&wo.identification)
                .push_bind(&wo.equipment_details)
                .push_bind(&wo.nap)
                .push_bind(&wo.poste)
                .push_bind(&wo.origin_notes)
                .push_bind(&wo.sectorization)
                .push_bind(&wo.jireh_sucursal)
                .push_bind(wo.is_excluded_from_ense)
                .push_bind(&wo.exclusion_reason)
                .push_bind(wo.excluded_at)
                .push_bind(&wo.source_system)
                .push_bind(wo.counts_toward_quota)
                .push_bind(&wo.quota_exempt_reason)
                .push_bind(&wo.resolved_tab)
                .push_bind(&wo.resolved_category)
                .push_bind(row.res_sector)
                .push_bind(row.res_tech)
                .push_bind(wo.order_date)
                .push_bind(&wo.search_text)
                .push_bind(wo.version)
                .push_bind(&wo.warranty_audit_status)
                .push_bind(&wo.warranty_audit_notes)
                .push_bind(wo.warranty_audited_at)
                .push_bind(row.audited_by);
            remap.valid_orders.insert(wo.id);
        });
        qb.build()
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore work_orders", e))?;
    }

    // Sincronizar secuencia de internal_number tras inserción masiva (setval si posee UPDATE, o nextval si opera con USAGE mínimo)
    let (max_num, has_rows, can_setval): (i64, bool, bool) = sqlx::query_as(
        "SELECT GREATEST(COALESCE(MAX(internal_number), 0), 0), COUNT(*) > 0, has_sequence_privilege(pg_get_serial_sequence('work_orders', 'internal_number'), 'UPDATE') FROM work_orders",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("restore check work_orders seq priv", e))?;

    if can_setval {
        sqlx::query(
            "SELECT setval(pg_get_serial_sequence('work_orders', 'internal_number')::regclass, $1, $2)",
        )
        .bind(max_num.max(1))
        .bind(has_rows)
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore sync work_orders internal_number seq", e))?;
    } else if has_rows && max_num > 0 {
        let cur_val: i64 = sqlx::query_scalar(
            "SELECT nextval(pg_get_serial_sequence('work_orders', 'internal_number')::regclass)",
        )
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore nextval work_orders seq", e))?;
        if cur_val < max_num {
            let diff = (max_num - cur_val).min(2_000_000);
            sqlx::query(
                "SELECT nextval(pg_get_serial_sequence('work_orders', 'internal_number')::regclass) FROM generate_series(1, $1)",
            )
            .bind(diff)
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore advance work_orders seq", e))?;
        }
    }

    // 3. Referencias externas (sin descartar huérfanos silenciosamente)
    for chunk in parsed.state.external_order_references.chunks(300) {
        for r in chunk {
            if !remap.valid_orders.contains(&r.work_order_id) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Referencia externa '{}' apunta a la orden {} inexistente en el respaldo.",
                        r.id, r.work_order_id
                    ),
                ));
            }
        }
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO external_order_references (id, work_order_id, source_system, external_customer_code, external_sequential, raw_payload, first_seen_at, last_seen_at) ",
        );
        qb.push_values(chunk, |mut b, r| {
            b.push_bind(r.id)
                .push_bind(r.work_order_id)
                .push_bind(&r.source_system)
                .push_bind(&r.external_customer_code)
                .push_bind(&r.external_sequential)
                .push_bind(&r.raw_payload)
                .push_bind(r.first_seen_at)
                .push_bind(r.last_seen_at);
        });
        qb.build()
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore external_order_references", e))?;
    }

    // 4. Bitácoras de órdenes (sin nulificar user_id ni descartar registros)
    for chunk in parsed.state.work_order_logs.chunks(250) {
        let mut resolved_chunk: Vec<(&BackupWorkOrderLog, Option<Uuid>)> =
            Vec::with_capacity(chunk.len());
        for l in chunk {
            if !remap.valid_orders.contains(&l.work_order_id) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Bitácora '{}' apunta a la orden {} inexistente en el respaldo.",
                        l.id, l.work_order_id
                    ),
                ));
            }
            let uid = map_required_id(
                &remap.users,
                l.user_id,
                &format!(
                    "Bitácora '{}' referencia un usuario que no existe en destino.",
                    l.id
                ),
            )?;
            resolved_chunk.push((l, uid));
        }
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO work_order_logs (id, work_order_id, user_id, action_type, title, notes, previous_state, new_state, created_at) ",
        );
        qb.push_values(resolved_chunk, |mut b, (l, uid)| {
            b.push_bind(l.id)
                .push_bind(l.work_order_id)
                .push_bind(uid)
                .push_bind(&l.action_type)
                .push_bind(&l.title)
                .push_bind(&l.notes)
                .push_bind(&l.previous_state)
                .push_bind(&l.new_state)
                .push_bind(l.created_at);
        });
        qb.build()
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore work_order_logs", e))?;
    }

    // 5. Solicitudes Fuera de Área (sin suplantar solicitante ni nulificar revisor)
    for chunk in parsed.state.outside_ense_requests.chunks(200) {
        let mut resolved_chunk: Vec<(&BackupOutsideEnseRequest, Uuid, Option<Uuid>)> =
            Vec::with_capacity(chunk.len());
        for r in chunk {
            if !remap.valid_orders.contains(&r.work_order_id) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Solicitud Fuera de Área '{}' apunta a la orden {} inexistente en el respaldo.",
                        r.id, r.work_order_id
                    ),
                ));
            }
            let req_user = resolve_outside_ense_requester(r, parsed, remap)?;
            let rev_user = map_required_id(
                &remap.users,
                r.reviewed_by_user_id,
                &format!(
                    "Solicitud Fuera de Área '{}' referencia un usuario revisor inexistente en destino.",
                    r.id
                ),
            )?;
            resolved_chunk.push((r, req_user, rev_user));
        }
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO outside_ense_requests (id, batch_id, work_order_id, requested_by_user_id, request_reason, status, reviewed_by_user_id, review_note, reviewed_at, requester_seen_at, created_at, updated_at) ",
        );
        qb.push_values(resolved_chunk, |mut b, (r, req_user, rev_user)| {
            b.push_bind(r.id)
                .push_bind(r.batch_id)
                .push_bind(r.work_order_id)
                .push_bind(req_user)
                .push_bind(&r.request_reason)
                .push_bind(&r.status)
                .push_bind(rev_user)
                .push_bind(&r.review_note)
                .push_bind(r.reviewed_at)
                .push_bind(r.requester_seen_at)
                .push_bind(r.created_at)
                .push_bind(r.updated_at);
        });
        qb.build()
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore outside_ense_requests", e))?;
    }

    // 6. Historial diario de rutas por técnico (estricto: cero descartes silenciosos ni MCT NULL)
    for chunk in parsed.state.technician_route_history.chunks(250) {
        let mut resolved_chunk: Vec<(&BackupTechnicianRouteHistory, Uuid, Option<Uuid>)> =
            Vec::with_capacity(chunk.len());
        for trh in chunk {
            if !remap.valid_orders.contains(&trh.work_order_id) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Historial de ruta '{}' apunta a la orden {} inexistente en el respaldo.",
                        trh.id, trh.work_order_id
                    ),
                ));
            }
            let tid = *remap.technicians.get(&trh.technician_id).ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Historial de ruta ({}) referencia un técnico sin correspondencia en destino.",
                        trh.route_date
                    ),
                )
            })?;
            let mct = map_required_id(
                &remap.mct_statuses,
                trh.mct_status_id,
                &format!(
                    "Historial de ruta ({}) referencia una situación MCT sin correspondencia en destino.",
                    trh.route_date
                ),
            )?;
            resolved_chunk.push((trh, tid, mct));
        }
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO technician_route_history (id, work_order_id, technician_id, route_date, outcome, mct_status_id, mct_label_snapshot, notes, is_valid, created_at, updated_at, counts_toward_quota, quota_exempt_reason) ",
        );
        qb.push_values(resolved_chunk, |mut b, (trh, tid, mct)| {
            b.push_bind(trh.id)
                .push_bind(trh.work_order_id)
                .push_bind(tid)
                .push_bind(trh.route_date)
                .push_bind(&trh.outcome)
                .push_bind(mct)
                .push_bind(&trh.mct_label_snapshot)
                .push_bind(&trh.notes)
                .push_bind(trh.is_valid)
                .push_bind(trh.created_at)
                .push_bind(trh.updated_at)
                .push_bind(trh.counts_toward_quota)
                .push_bind(&trh.quota_exempt_reason);
        });
        qb.build()
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore technician_route_history", e))?;
    }

    // 7. Asignaciones / cupos diarios de técnicos (estricto: cero descartes silenciosos)
    for chunk in parsed.state.technician_daily_assignments.chunks(250) {
        let mut resolved_chunk: Vec<(&BackupTechnicianDailyAssignment, Uuid)> =
            Vec::with_capacity(chunk.len());
        for tda in chunk {
            let tid = *remap.technicians.get(&tda.technician_id).ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Asignación diaria del {} referencia un técnico sin correspondencia en destino.",
                        tda.work_date
                    ),
                )
            })?;
            resolved_chunk.push((tda, tid));
        }
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO technician_daily_assignments (id, technician_id, work_date, assigned_category_code, role_source, adjusted_quota, shortage_justified, shortage_justification_note, justified_at, created_at, updated_at) ",
        );
        qb.push_values(resolved_chunk, |mut b, (tda, tid)| {
            b.push_bind(tda.id)
                .push_bind(tid)
                .push_bind(tda.work_date)
                .push_bind(&tda.assigned_category_code)
                .push_bind(&tda.role_source)
                .push_bind(tda.adjusted_quota)
                .push_bind(tda.shortage_justified)
                .push_bind(&tda.shortage_justification_note)
                .push_bind(tda.justified_at)
                .push_bind(tda.created_at)
                .push_bind(tda.updated_at);
        });
        qb.build()
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore technician_daily_assignments", e))?;
    }

    Ok(())
}

async fn restore_checklists_tx(
    tx: &mut Transaction<'_, Postgres>,
    parsed: &ParsedStateBackup,
    remap: &mut IdRemap,
) -> Result<(), (StatusCode, String)> {
    // Asegurar correspondencia estricta de todas las FKs de checklists (cero nulificaciones)
    for insp in &parsed.state.checklist_inspections {
        let tid = *remap.technicians.get(&insp.technician_id).ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                format!(
                    "La inspección checklist del técnico '{}' referencia un técnico sin correspondencia en la base destino. Activa 'Restaurar catálogos y configuraciones' o sincroniza los técnicos primero.",
                    insp.technician_name_snapshot
                ),
            )
        })?;
        let tpl_id = map_required_id(
            &remap.checklist_templates,
            insp.template_id,
            &format!(
                "La inspección checklist '{}' referencia una plantilla sin correspondencia en destino.",
                insp.template_name_snapshot
            ),
        )?;
        let base_id = map_required_id(
            &remap.bases,
            insp.base_id,
            &format!(
                "La inspección checklist de '{}' referencia una base sin correspondencia en destino.",
                insp.technician_name_snapshot
            ),
        )?;
        let contractor_id = map_required_id(
            &remap.contractors,
            insp.contractor_id,
            &format!(
                "La inspección checklist de '{}' referencia un contratista sin correspondencia en destino.",
                insp.technician_name_snapshot
            ),
        )?;
        let inspector_user_id = map_required_id(
            &remap.users,
            insp.inspector_user_id,
            &format!(
                "La inspección checklist de '{}' referencia un inspector ({}) sin correspondencia en destino.",
                insp.technician_name_snapshot, insp.inspector_name_snapshot
            ),
        )?;
        let concluded_by = map_required_id(
            &remap.users,
            insp.concluded_by,
            &format!(
                "La inspección checklist de '{}' referencia un usuario de cierre sin correspondencia en destino.",
                insp.technician_name_snapshot
            ),
        )?;
        let reopen_requested_by = map_required_id(
            &remap.users,
            insp.reopen_requested_by,
            &format!(
                "La inspección checklist de '{}' referencia un solicitante de reapertura sin correspondencia en destino.",
                insp.technician_name_snapshot
            ),
        )?;
        let reopen_reviewed_by = map_required_id(
            &remap.users,
            insp.reopen_reviewed_by,
            &format!(
                "La inspección checklist de '{}' referencia un revisor de reapertura sin correspondencia en destino.",
                insp.technician_name_snapshot
            ),
        )?;

        sqlx::query(
            r#"
            INSERT INTO checklist_inspections (
                id, template_id, template_name_snapshot, template_category_tag, pass_score_snapshot,
                technician_id, technician_name_snapshot, base_id, base_name_snapshot,
                contractor_id, contractor_name_snapshot, inspector_user_id, inspector_name_snapshot,
                inspection_date, earned_points, max_points, score_pct, result_status,
                critical_failed_count, minor_count, obs_count, fail_count, pass_count, na_count,
                general_notes, created_at, updated_at, workflow_status, started_at,
                concluded_at, concluded_by, concluded_by_name,
                reopen_request_status, reopen_requested_by, reopen_requested_by_name, reopen_requested_at, reopen_request_reason,
                reopen_reviewed_by, reopen_reviewed_by_name, reopen_reviewed_at, reopen_review_note, reopen_requester_seen_at,
                vehicle_plate, version, allow_absent_zero_snapshot, is_absent
            )
            VALUES (
                $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13,
                $14, $15, $16, $17, $18, $19, $20, $21, $22, $23, $24,
                $25, $26, $27, $28, $29, $30, $31, $32, $33, $34, $35, $36, $37,
                $38, $39, $40, $41, $42, $43, $44, $45, $46
            )
            "#,
        )
        .bind(insp.id)
        .bind(tpl_id)
        .bind(&insp.template_name_snapshot)
        .bind(&insp.template_category_tag)
        .bind(insp.pass_score_snapshot)
        .bind(tid)
        .bind(&insp.technician_name_snapshot)
        .bind(base_id)
        .bind(&insp.base_name_snapshot)
        .bind(contractor_id)
        .bind(&insp.contractor_name_snapshot)
        .bind(inspector_user_id)
        .bind(&insp.inspector_name_snapshot)
        .bind(insp.inspection_date)
        .bind(insp.earned_points)
        .bind(insp.max_points)
        .bind(insp.score_pct)
        .bind(&insp.result_status)
        .bind(insp.critical_failed_count)
        .bind(insp.minor_count)
        .bind(insp.obs_count)
        .bind(insp.fail_count)
        .bind(insp.pass_count)
        .bind(insp.na_count)
        .bind(&insp.general_notes)
        .bind(insp.created_at)
        .bind(insp.updated_at)
        .bind(&insp.workflow_status)
        .bind(insp.started_at)
        .bind(insp.concluded_at)
        .bind(concluded_by)
        .bind(&insp.concluded_by_name)
        .bind(&insp.reopen_request_status)
        .bind(reopen_requested_by)
        .bind(&insp.reopen_requested_by_name)
        .bind(insp.reopen_requested_at)
        .bind(&insp.reopen_request_reason)
        .bind(reopen_reviewed_by)
        .bind(&insp.reopen_reviewed_by_name)
        .bind(insp.reopen_reviewed_at)
        .bind(&insp.reopen_review_note)
        .bind(insp.reopen_requester_seen_at)
        .bind(&insp.vehicle_plate)
        .bind(insp.version.max(1))
        .bind(insp.allow_absent_zero_snapshot)
        .bind(insp.is_absent || insp.result_status == "AUSENTE")
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore insert checklist_inspection", e))?;

        remap.valid_checklist_inspections.insert(insp.id);
    }

    for chunk in parsed.state.checklist_inspection_answers.chunks(250) {
        let mut resolved_chunk: Vec<(&BackupChecklistInspectionAnswer, Option<Uuid>)> =
            Vec::with_capacity(chunk.len());
        for a in chunk {
            if !remap.valid_checklist_inspections.contains(&a.inspection_id) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Respuesta checklist '{}' referencia una inspección inexistente en el respaldo.",
                        a.item_label
                    ),
                ));
            }
            let item_id = map_required_id(
                &remap.checklist_items,
                a.item_id,
                &format!(
                    "Respuesta checklist '{}' referencia un ítem de plantilla sin correspondencia en destino.",
                    a.item_label
                ),
            )?;
            resolved_chunk.push((a, item_id));
        }
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO checklist_inspection_answers (id, inspection_id, category_name, item_id, item_label, points_possible, points_earned, is_critical, require_photo, state, note, sort_order, expected_quantity, actual_quantity, quantity_diff) ",
        );
        qb.push_values(resolved_chunk, |mut b, (a, item_id)| {
            b.push_bind(a.id)
                .push_bind(a.inspection_id)
                .push_bind(&a.category_name)
                .push_bind(item_id)
                .push_bind(&a.item_label)
                .push_bind(a.points_possible)
                .push_bind(a.points_earned)
                .push_bind(a.is_critical)
                .push_bind(a.require_photo)
                .push_bind(&a.state)
                .push_bind(&a.note)
                .push_bind(a.sort_order)
                .push_bind(a.expected_quantity)
                .push_bind(a.actual_quantity)
                .push_bind(a.quantity_diff);
        });
        qb.build()
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore checklist_inspection_answers", e))?;
    }

    for asst in &parsed.state.checklist_inspection_assistants {
        if !remap.valid_checklist_inspections.contains(&asst.inspection_id) {
            return Err((
                StatusCode::BAD_REQUEST,
                format!(
                    "Auxiliar checklist '{}' referencia una inspección inexistente en el respaldo.",
                    asst.technician_name_snapshot
                ),
            ));
        }
        let tech_id = map_required_id(
            &remap.technicians,
            asst.technician_id,
            &format!(
                "Auxiliar checklist '{}' referencia un técnico sin correspondencia en destino.",
                asst.technician_name_snapshot
            ),
        )?;
        let normalized_att = if asst.attendance_status.trim().eq_ignore_ascii_case("AUSENTE") {
            "AUSENTE"
        } else {
            "PRESENTE"
        };
        sqlx::query(
            "INSERT INTO checklist_inspection_assistants (id, inspection_id, technician_id, technician_name_snapshot, crew_role_snapshot, created_at, attendance_status, absence_note) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) ON CONFLICT DO NOTHING",
        )
        .bind(asst.id)
        .bind(asst.inspection_id)
        .bind(tech_id)
        .bind(&asst.technician_name_snapshot)
        .bind(&asst.crew_role_snapshot)
        .bind(asst.created_at)
        .bind(normalized_att)
        .bind(&asst.absence_note)
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore checklist_inspection_assistants", e))?;
    }

    for att in &parsed.state.checklist_attachments {
        if !remap.valid_checklist_inspections.contains(&att.inspection_id) {
            return Err((
                StatusCode::BAD_REQUEST,
                format!(
                    "Evidencia fotográfica '{}' referencia una inspección inexistente en el respaldo.",
                    att.id
                ),
            ));
        }
        let image_bytes = parsed.assets.get(&att.image_asset_path).ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                format!("Falta binario de evidencia checklist '{}'.", att.image_asset_path),
            )
        })?;
        let item_id = map_required_id(
            &remap.checklist_items,
            att.item_id,
            &format!(
                "Evidencia fotográfica '{}' referencia un ítem de plantilla sin correspondencia en destino.",
                att.id
            ),
        )?;
        sqlx::query(
            r#"
            INSERT INTO checklist_attachments (
                id, inspection_id, item_id, caption, mime_type,
                width_px, height_px, file_size_bytes, original_size_bytes,
                sha256_hex, image_data, created_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
            "#,
        )
        .bind(att.id)
        .bind(att.inspection_id)
        .bind(item_id)
        .bind(&att.caption)
        .bind(&att.mime_type)
        .bind(att.width_px)
        .bind(att.height_px)
        .bind(att.file_size_bytes)
        .bind(att.original_size_bytes)
        .bind(&att.sha256_hex)
        .bind(image_bytes)
        .bind(att.created_at)
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore checklist_attachments", e))?;
    }

    for chunk in parsed.state.checklist_inspection_logs.chunks(250) {
        let mut resolved_chunk: Vec<(&BackupChecklistInspectionLog, Option<Uuid>)> =
            Vec::with_capacity(chunk.len());
        for l in chunk {
            if !remap.valid_checklist_inspections.contains(&l.inspection_id) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Bitácora checklist '{}' referencia una inspección inexistente en el respaldo.",
                        l.id
                    ),
                ));
            }
            let actor_uid = map_required_id(
                &remap.users,
                l.actor_user_id,
                &format!(
                    "Bitácora checklist '{}' referencia al usuario '{}' sin correspondencia en destino.",
                    l.id, l.actor_name
                ),
            )?;
            resolved_chunk.push((l, actor_uid));
        }
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO checklist_inspection_logs (id, inspection_id, action_type, title, details, actor_user_id, actor_name, created_at) ",
        );
        qb.push_values(resolved_chunk, |mut b, (l, actor_uid)| {
            b.push_bind(l.id)
                .push_bind(l.inspection_id)
                .push_bind(&l.action_type)
                .push_bind(&l.title)
                .push_bind(&l.details)
                .push_bind(actor_uid)
                .push_bind(&l.actor_name)
                .push_bind(l.created_at);
        });
        qb.build()
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore checklist_inspection_logs", e))?;
    }

    Ok(())
}

pub async fn restore_state_backup(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    multipart: Multipart,
) -> Result<Json<BackupRestoreResponse>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "Solo la Gerencia con control global de Gobernanza puede restaurar respaldos de estado.",
    )?;

    let _restore_permit = BACKUP_RESTORE_SEMAPHORE.try_acquire().map_err(|_| {
        (
            StatusCode::CONFLICT,
            "Ya existe una restauración en curso en este servidor. Espera a que termine antes de iniciar otra.".to_string(),
        )
    })?;

    let pool = crate::db::require_pool(&pool)?;
    let form = read_backup_multipart(multipart).await?;

    if !form.restore_config
        && !form.restore_users
        && !form.restore_orders
        && !form.restore_checklists
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "Selecciona al menos un bloque del respaldo para restaurar.".to_string(),
        ));
    }

    verify_gerente_password_or_log(
        pool.as_ref(),
        &auth_user,
        &form.confirm_password,
        GerenteAuthCheckOpts {
            empty_error_msg: "Debes ingresar tu contraseña actual de Gerente para autorizar la restauración.",
            reject_action_type: "RESPALDO_RESTAURACION_RECHAZADA",
            reject_title: "Contraseña inválida al intentar restaurar respaldo",
            reject_details: "El usuario intentó restaurar un respaldo de estado ORDEXA, pero la contraseña ingresada no coincidió.",
            incorrect_error_msg: "La contraseña ingresada es incorrecta. La restauración fue cancelada.",
        },
    )
    .await?;

    let parsed = parse_and_verify_backup_zip_blocking(form.zip_bytes).await?;

    let current_schema_max = get_current_schema_migrations_max(pool.as_ref()).await?;
    if parsed.manifest.schema_migrations_max > current_schema_max {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "El respaldo proviene de una versión más reciente (v{}) que este servidor (v{}). Actualiza este servidor primero.",
                parsed.manifest.schema_migrations_max, current_schema_max
            ),
        ));
    }
    if form.restore_users && !parsed.manifest.includes_users_roles {
        return Err((
            StatusCode::BAD_REQUEST,
            "El archivo seleccionado no incluye bloque de usuarios y roles.".to_string(),
        ));
    }
    if form.restore_orders && !parsed.manifest.includes_work_orders {
        return Err((
            StatusCode::BAD_REQUEST,
            "El archivo seleccionado no incluye bloque de órdenes de trabajo.".to_string(),
        ));
    }
    if form.restore_checklists && !parsed.manifest.includes_checklists {
        return Err((
            StatusCode::BAD_REQUEST,
            "El archivo seleccionado no incluye bloque de inspecciones de checklists.".to_string(),
        ));
    }

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("restore_state_backup begin tx", e))?;
    sqlx::query("SELECT pg_advisory_xact_lock(940202602)")
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("restore_state_backup lock", e))?;

    let existing_orders_count =
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM work_orders")
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("restore check existing orders", e))?;
    let existing_aux_orders_count = sqlx::query_scalar::<_, i64>(
        "SELECT (SELECT COUNT(*) FROM import_batches) + (SELECT COUNT(*) FROM technician_daily_assignments) + (SELECT COUNT(*) FROM technician_route_history) + (SELECT COUNT(*) FROM outside_ense_requests) + (SELECT COUNT(*) FROM external_order_references) + (SELECT COUNT(*) FROM work_order_logs)",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("restore check existing aux order tables", e))?;
    let existing_checklists_count =
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM checklist_inspections")
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("restore check existing checklists", e))?;
    let existing_aux_checklists_count = sqlx::query_scalar::<_, i64>(
        "SELECT (SELECT COUNT(*) FROM checklist_inspection_answers) + (SELECT COUNT(*) FROM checklist_inspection_assistants) + (SELECT COUNT(*) FROM checklist_attachments) + (SELECT COUNT(*) FROM checklist_inspection_logs)",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("restore check existing aux checklists", e))?;

    let has_existing_order_data = existing_orders_count > 0 || existing_aux_orders_count > 0;
    let has_existing_checklist_data =
        existing_checklists_count > 0 || existing_aux_checklists_count > 0;

    if form.restore_orders && has_existing_order_data && !form.replace_existing_orders {
        return Err((
            StatusCode::CONFLICT,
            format!(
                "Este servidor ya tiene {} órdenes y {} registros operativos auxiliares registrados. Activa 'Reemplazar órdenes existentes' para sustituirlos limpiamente durante la restauración.",
                existing_orders_count, existing_aux_orders_count
            ),
        ));
    }
    if form.restore_checklists
        && has_existing_checklist_data
        && !form.replace_existing_checklists
    {
        return Err((
            StatusCode::CONFLICT,
            format!(
                "Este servidor ya tiene {} inspecciones de checklist y {} registros auxiliares registrados. Activa 'Reemplazar checklists existentes' para sustituirlos limpiamente durante la restauración.",
                existing_checklists_count, existing_aux_checklists_count
            ),
        ));
    }

    // Crítico (Oleada 6 + Remediación Final):
    // - restore_orders=false JAMÁS limpia work_orders ni tablas operativas auxiliares.
    // - restore_checklists=false JAMÁS limpia inspecciones ni tablas auxiliares de checklist.
    let should_replace_orders =
        form.restore_orders && (!has_existing_order_data || form.replace_existing_orders);
    let should_replace_checklists =
        form.restore_checklists && (!has_existing_checklist_data || form.replace_existing_checklists);

    let has_surviving_orders = has_existing_order_data && !should_replace_orders;
    let has_surviving_checklists = has_existing_checklist_data && !should_replace_checklists;

    // Preservar bases/sistemas de usuarios locales no respaldados si !restore_users
    let surviving_users_need_unbacked_catalogs =
        if form.restore_config && !form.restore_users && !has_surviving_orders && !has_surviving_checklists {
            let backed_bases: HashSet<String> = parsed.state.bases.iter().map(|b| norm_key(&b.code)).collect();
            let backed_systems: HashSet<String> = parsed.state.external_systems.iter().map(|s| norm_key(&s.code)).collect();
            let refs = snapshot_target_user_base_system_codes(&mut tx).await?;
            refs.base_code_by_user.iter().any(|(_, c)| !backed_bases.contains(&norm_key(c)))
                || refs.user_base_codes.iter().any(|(_, c)| !backed_bases.contains(&norm_key(c)))
                || refs.user_system_codes.iter().any(|(_, c)| !backed_systems.contains(&norm_key(c)))
        } else {
            false
        };

    let is_clean_catalog_replace =
        !has_surviving_orders && !has_surviving_checklists && !surviving_users_need_unbacked_catalogs;
    let is_full_clean_users_replace = form.restore_config
        && form.restore_users
        && form.restore_orders
        && (form.restore_checklists || !parsed.manifest.includes_checklists)
        && is_clean_catalog_replace;

    if should_replace_orders {
        clear_operational_tables_tx(&mut tx).await?;
    }
    if should_replace_checklists {
        clear_checklists_tx(&mut tx).await?;
    }

    let mut remap = IdRemap::default();

    let saved_user_refs = if form.restore_config {
        restore_core_bases_and_systems_tx(
            &mut tx,
            &parsed,
            is_clean_catalog_replace,
            form.restore_users,
            &mut remap,
        )
        .await?
    } else {
        seed_remap_from_target_db(&mut tx, &mut remap, &parsed.state).await?;
        None
    };

    if form.restore_users {
        restore_users_and_roles_tx(
            &mut tx,
            &auth_user,
            &parsed,
            is_full_clean_users_replace,
            &mut remap,
        )
        .await?;
    } else {
        seed_user_remap_from_target_db(&mut tx, &mut remap, &parsed).await?;
        if let Some(ref saved) = saved_user_refs {
            rebind_saved_target_user_refs(&mut tx, saved).await?;
        }
    }

    if form.restore_config {
        restore_remaining_catalogs_tx(&mut tx, &parsed, is_clean_catalog_replace, &mut remap)
            .await?;
        if has_surviving_orders {
            crate::db::sync_resolved_tabs_all(&mut *tx).await?;
            crate::db::sync_resolved_categories_all(&mut *tx).await?;
            crate::db::sync_resolved_jireh_techs_all(&mut *tx).await?;
            crate::db::sync_resolved_sectors_all(&mut *tx).await?;
        }
    }

    if form.restore_orders {
        restore_work_orders_tx(&mut tx, &parsed, &mut remap).await?;
    }

    if form.restore_checklists {
        restore_checklists_tx(&mut tx, &parsed, &mut remap).await?;
    }

    let counts = BackupEntityCounts {
        bases: if form.restore_config { parsed.state.bases.len() } else { 0 },
        external_systems: if form.restore_config { parsed.state.external_systems.len() } else { 0 },
        system_column_mappings: if form.restore_config { parsed.state.system_column_mappings.len() } else { 0 },
        jireh_base_mappings: if form.restore_config { parsed.state.jireh_base_mappings.len() } else { 0 },
        contractors: if form.restore_config { parsed.state.contractors.len() } else { 0 },
        contractor_category_limits: if form.restore_config { parsed.state.contractor_category_limits.len() } else { 0 },
        contractor_quota_groups: if form.restore_config { parsed.state.contractor_quota_groups.len() } else { 0 },
        technicians: if form.restore_config { parsed.state.technicians.len() } else { 0 },
        jireh_technician_mappings: if form.restore_config { parsed.state.jireh_technician_mappings.len() } else { 0 },
        sectors: if form.restore_config { parsed.state.sectors.len() } else { 0 },
        jireh_colonia_sectors: if form.restore_config { parsed.state.jireh_colonia_sectors.len() } else { 0 },
        colonia_locations: if form.restore_config { parsed.state.colonia_locations.len() } else { 0 },
        geocode_cache: if form.restore_config { parsed.state.geocode_cache.len() } else { 0 },
        operation_subcategories: if form.restore_config { parsed.state.operation_subcategories.len() } else { 0 },
        order_type_configs: if form.restore_config { parsed.state.order_type_configs.len() } else { 0 },
        mct_tracking_statuses: if form.restore_config { parsed.state.mct_tracking_statuses.len() } else { 0 },
        jantrar_order_statuses: if form.restore_config { parsed.state.jantrar_order_statuses.len() } else { 0 },
        external_status_mappings: if form.restore_config { parsed.state.external_status_mappings.len() } else { 0 },
        origin_admin_queue_patterns: if form.restore_config { parsed.state.origin_admin_queue_patterns.len() } else { 0 },
        priority_configs: if form.restore_config { parsed.state.priority_configs.len() } else { 0 },
        warranty_scheme_rules: if form.restore_config { parsed.state.warranty_scheme_rules.len() } else { 0 },
        brand_logos: if form.restore_config { parsed.state.brand_logos.len() } else { 0 },
        checklist_audit_types: if form.restore_config && parsed.manifest.format_version >= BACKUP_FORMAT_VERSION {
            parsed.state.checklist_audit_types.len()
        } else {
            0
        },
        checklist_templates: if form.restore_config && parsed.manifest.format_version >= BACKUP_FORMAT_VERSION {
            parsed.state.checklist_templates.len()
        } else {
            0
        },
        checklist_categories: if form.restore_config && parsed.manifest.format_version >= BACKUP_FORMAT_VERSION {
            parsed.state.checklist_categories.len()
        } else {
            0
        },
        checklist_items: if form.restore_config && parsed.manifest.format_version >= BACKUP_FORMAT_VERSION {
            parsed.state.checklist_items.len()
        } else {
            0
        },
        roles: if form.restore_users { parsed.state.roles.len() } else { 0 },
        users: if form.restore_users { parsed.state.users.len() } else { 0 },
        user_bases: if form.restore_users { parsed.state.user_bases.len() } else { 0 },
        user_systems: if form.restore_users { parsed.state.user_systems.len() } else { 0 },
        import_batches: if form.restore_orders { parsed.state.import_batches.len() } else { 0 },
        work_orders: if form.restore_orders { parsed.state.work_orders.len() } else { 0 },
        external_order_references: if form.restore_orders { parsed.state.external_order_references.len() } else { 0 },
        work_order_logs: if form.restore_orders { parsed.state.work_order_logs.len() } else { 0 },
        outside_ense_requests: if form.restore_orders { parsed.state.outside_ense_requests.len() } else { 0 },
        technician_route_history: if form.restore_orders { parsed.state.technician_route_history.len() } else { 0 },
        technician_daily_assignments: if form.restore_orders { parsed.state.technician_daily_assignments.len() } else { 0 },
        checklist_inspections: if form.restore_checklists {
            parsed.state.checklist_inspections.len()
        } else {
            0
        },
        checklist_inspection_answers: if form.restore_checklists {
            parsed.state.checklist_inspection_answers.len()
        } else {
            0
        },
        checklist_inspection_assistants: if form.restore_checklists {
            parsed.state.checklist_inspection_assistants.len()
        } else {
            0
        },
        checklist_attachments: if form.restore_checklists {
            parsed.state.checklist_attachments.len()
        } else {
            0
        },
        checklist_inspection_logs: if form.restore_checklists {
            parsed.state.checklist_inspection_logs.len()
        } else {
            0
        },
    };

    let replaced_orders_flag = should_replace_orders && existing_orders_count > 0;
    let replaced_checklists_flag = should_replace_checklists && existing_checklists_count > 0;

    let audit_details = format!(
        "Respaldo restaurado (origen: {}, formato v{}, fecha: {}). Bloques -> config/catálogos: {} ({} bases, {} técnicos, {} plantillas checklist), usuarios/roles: {} ({} usuarios), órdenes: {} ({} OTs, reemplazo={}), checklists: {} ({} inspecciones, {} fotos, reemplazo={}).",
        parsed.manifest.exported_by_username,
        parsed.manifest.format_version,
        parsed.manifest.exported_at.format("%Y-%m-%d %H:%M UTC"),
        form.restore_config,
        counts.bases,
        counts.technicians,
        counts.checklist_templates,
        form.restore_users,
        counts.users,
        form.restore_orders,
        counts.work_orders,
        replaced_orders_flag,
        form.restore_checklists,
        counts.checklist_inspections,
        counts.checklist_attachments,
        replaced_checklists_flag,
    );

    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "RESPALDO_ESTADO_RESTAURADO",
            title: "Respaldo portátil de estado ORDEXA restaurado",
            details: Some(&audit_details),
            after_data: serde_json::to_value(&counts).ok(),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("restore_state_backup commit", e))?;

    Ok(Json(BackupRestoreResponse {
        success: true,
        message: format!(
            "Respaldo restaurado correctamente ({} bases, {} técnicos, {} usuarios, {} órdenes, {} checklists).",
            counts.bases,
            counts.technicians,
            counts.users,
            counts.work_orders,
            counts.checklist_inspections
        ),
        restored_config: form.restore_config,
        restored_users: form.restore_users,
        restored_orders: form.restore_orders,
        restored_checklists: form.restore_checklists,
        replaced_existing_orders: replaced_orders_flag,
        replaced_existing_checklists: replaced_checklists_flag,
        counts,
    }))
}
