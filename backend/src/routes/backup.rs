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
use std::sync::Arc;
use uuid::Uuid;

use crate::auth::{require_governance_admin, AuthenticatedUser};
use crate::models::{
    BackupEntityCounts, BackupInspectResponse, BackupRestoreResponse, BackupTargetCounts,
    ExportStateBackupRequest,
};
use crate::routes::settings::{verify_gerente_password_or_log, GerenteAuthCheckOpts};
use crate::services::state_backup::{
    build_backup_zip_blocking, compute_counts, parse_and_verify_backup_zip_blocking, BackupBase,
    BackupBrandLogoRow, BackupColoniaLocation, BackupContractor, BackupContractorCategoryLimit,
    BackupContractorQuotaGroup, BackupDashboardSettings, BackupExternalOrderReference,
    BackupExternalStatusMapping, BackupExternalSystem, BackupGeocodeCache, BackupImportBatch,
    BackupJantrarOrderStatus, BackupJirehBaseMapping, BackupJirehColoniaSector,
    BackupJirehTechnicianMapping, BackupMctStatus, BackupOperationSubcategory,
    BackupOrderTypeConfig, BackupOriginAdminQueuePattern, BackupOutsideEnseRequest,
    BackupPriorityConfig, BackupRole, BackupSector, BackupSlaSettings,
    BackupStatePayload, BackupSystemColumnMapping,
    BackupTechnician, BackupTechnicianDailyAssignment, BackupTechnicianRouteHistory, BackupUser,
    BackupUserBase, BackupUserSystem, BackupWarrantyPolicySettings, BackupWarrantySchemeRule,
    BackupWorkOrder, BackupWorkOrderLog, ParsedStateBackup, BACKUP_FORMAT_ID,
    BACKUP_FORMAT_VERSION, BACKUP_UPLOAD_BODY_LIMIT,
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
    roles: HashMap<Uuid, Uuid>,
    users: HashMap<Uuid, Uuid>,
    users_by_name: HashMap<String, Uuid>,
    valid_batches: HashSet<Uuid>,
    valid_orders: HashSet<Uuid>,
}

impl IdRemap {
    fn map_opt(map: &HashMap<Uuid, Uuid>, id: Option<Uuid>) -> Option<Uuid> {
        id.and_then(|old| map.get(&old).copied())
    }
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
    replace_existing_orders: bool,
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
    let mut replace_existing_orders = false;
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
                "replace_existing_orders" => {
                    replace_existing_orders = parse_bool_field(&text, false)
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
        replace_existing_orders,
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

    Ok(BackupTargetCounts {
        work_orders,
        bases,
        technicians,
        sectors,
        users,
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
        "SELECT id, code, full_name, base_id, contractor_id, phone, is_active, crew_role, created_at, updated_at, default_category_code FROM technicians ORDER BY full_name ASC, id ASC",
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

pub async fn export_state_backup(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<ExportStateBackupRequest>,
) -> Result<Response, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "Solo la Gerencia con control global de Gobernanza puede generar respaldos de estado.",
    )?;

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
    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("export_state_backup commit ro", e))?;

    let counts = compute_counts(&state);
    let zip_bytes = build_backup_zip_blocking(
        schema_max,
        auth_user.username.clone(),
        payload.include_users,
        payload.include_orders,
        state,
        brand_rows,
    )
    .await?;

    let details = format!(
        "Respaldo generado ({:.2} MB). Config/catálogos: {} bases, {} sistemas, {} técnicos, {} sectores, {} logos. Usuarios: {}. Órdenes: {}.",
        zip_bytes.len() as f64 / (1024.0 * 1024.0),
        counts.bases,
        counts.external_systems,
        counts.technicians,
        counts.sectors,
        counts.brand_logos,
        if payload.include_users { counts.users } else { 0 },
        if payload.include_orders { counts.work_orders } else { 0 }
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

    let (compatible, compatibility_note) = if parsed.manifest.format != BACKUP_FORMAT_ID
        || parsed.manifest.format_version != BACKUP_FORMAT_VERSION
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
    } else if target_counts.work_orders > 0 {
        (
            true,
            format!(
                "Paquete verificado (SHA-256 correcto, esquema v{}). Este servidor tiene actualmente {} órdenes registradas.",
                parsed.manifest.schema_migrations_max, target_counts.work_orders
            ),
        )
    } else {
        (
            true,
            format!(
                "Paquete verificado (SHA-256 correcto, esquema v{}). Este servidor no tiene órdenes cargadas: listo para migración limpia.",
                parsed.manifest.schema_migrations_max
            ),
        )
    };

    Ok(Json(BackupInspectResponse {
        manifest: parsed.manifest,
        current_schema_migrations_max: current_schema_max,
        compatible,
        compatibility_note,
        can_replace_catalogs_cleanly: target_counts.work_orders == 0,
        target_current_counts: target_counts,
    }))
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
        if let Some((id, _)) = db_bases
            .iter()
            .find(|(id, code)| *id == b.id || code.trim().eq_ignore_ascii_case(b.code.trim()))
        {
            remap.bases.insert(b.id, *id);
        }
    }

    let db_systems: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, code FROM external_systems")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("remap load systems", e))?;
    for s in &state.external_systems {
        if let Some((id, _)) = db_systems
            .iter()
            .find(|(id, code)| *id == s.id || code.trim().eq_ignore_ascii_case(s.code.trim()))
        {
            remap.systems.insert(s.id, *id);
        }
    }

    let db_contractors: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, name FROM contractors")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("remap load contractors", e))?;
    for c in &state.contractors {
        if let Some((id, _)) = db_contractors
            .iter()
            .find(|(id, name)| *id == c.id || name.trim().eq_ignore_ascii_case(c.name.trim()))
        {
            remap.contractors.insert(c.id, *id);
        }
    }

    let db_techs: Vec<(Uuid, Option<String>, String)> =
        sqlx::query_as("SELECT id, code, full_name FROM technicians")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("remap load technicians", e))?;
    for t in &state.technicians {
        if let Some((id, _, _)) = db_techs.iter().find(|(id, code, full_name)| {
            *id == t.id
                || (t.code.is_some()
                    && code
                        .as_deref()
                        .map(|c| c.trim().eq_ignore_ascii_case(t.code.as_deref().unwrap().trim()))
                        .unwrap_or(false))
                || full_name.trim().eq_ignore_ascii_case(t.full_name.trim())
        }) {
            remap.technicians.insert(t.id, *id);
        }
    }

    let db_sectors: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, name FROM sectors")
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("remap load sectors", e))?;
    for s in &state.sectors {
        if let Some((id, _)) = db_sectors
            .iter()
            .find(|(id, name)| *id == s.id || name.trim().eq_ignore_ascii_case(s.name.trim()))
        {
            remap.sectors.insert(s.id, *id);
        }
    }

    let db_mct: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, code FROM mct_tracking_statuses")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("remap load mct", e))?;
    for m in &state.mct_tracking_statuses {
        if let Some((id, _)) = db_mct
            .iter()
            .find(|(id, code)| *id == m.id || code.trim().eq_ignore_ascii_case(m.code.trim()))
        {
            remap.mct_statuses.insert(m.id, *id);
        }
    }

    let db_jos: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, code FROM jantrar_order_statuses")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("remap load jantrar statuses", e))?;
    for j in &state.jantrar_order_statuses {
        if let Some((id, _)) = db_jos
            .iter()
            .find(|(id, code)| *id == j.id || code.trim().eq_ignore_ascii_case(j.code.trim()))
        {
            remap.jantrar_statuses.insert(j.id, *id);
        }
    }

    Ok(())
}

async fn seed_user_remap_from_target_db(
    tx: &mut Transaction<'_, Postgres>,
    remap: &mut IdRemap,
    state: &BackupStatePayload,
) -> Result<(), (StatusCode, String)> {
    let db_users: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, username FROM users")
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("remap load users", e))?;
    for (id, uname) in &db_users {
        remap.users_by_name.insert(uname.trim().to_uppercase(), *id);
    }
    for u in &state.users {
        if let Some((id, _)) = db_users.iter().find(|(id, uname)| {
            *id == u.id || uname.trim().eq_ignore_ascii_case(u.username.trim())
        }) {
            remap.users.insert(u.id, *id);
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
        // Modo seguro conservando órdenes existentes: upsert por clave natural + IdRemap
        for b in &parsed.state.bases {
            let target_id: Uuid = sqlx::query_scalar(
                r#"
                INSERT INTO bases (id, code, name, is_active, created_at)
                VALUES ($1, $2, $3, $4, $5)
                ON CONFLICT (code) DO UPDATE
                SET name = EXCLUDED.name,
                    is_active = EXCLUDED.is_active
                RETURNING id
                "#,
            )
            .bind(b.id)
            .bind(&b.code)
            .bind(&b.name)
            .bind(b.is_active)
            .bind(b.created_at)
            .fetch_one(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore upsert base", e))?;
            remap.bases.insert(b.id, target_id);
        }

        for s in &parsed.state.external_systems {
            let target_id: Uuid = sqlx::query_scalar(
                r#"
                INSERT INTO external_systems (id, code, name, description, is_default, is_active, created_at, updated_at, detected_headers)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
                ON CONFLICT (code) DO UPDATE
                SET name = EXCLUDED.name,
                    description = EXCLUDED.description,
                    is_default = EXCLUDED.is_default,
                    is_active = EXCLUDED.is_active,
                    detected_headers = EXCLUDED.detected_headers,
                    updated_at = EXCLUDED.updated_at
                RETURNING id
                "#,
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
            .map_err(|e| crate::errors::db_err("restore upsert external_system", e))?;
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
    is_clean_replace: bool,
    remap: &mut IdRemap,
) -> Result<(), (StatusCode, String)> {
    // 1. Upsert roles por código y mapear IDs
    let mut kept_role_ids: HashSet<Uuid> = HashSet::new();
    for r in &parsed.state.roles {
        let target_id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO roles (
                id, code, name, description, created_at, department, company_scope,
                hierarchy_rank, color_hex, can_view_security_module, can_manage_roles,
                can_manage_users, can_assign_bases, is_system, is_active, permissions, updated_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17)
            ON CONFLICT (code) DO UPDATE
            SET name = EXCLUDED.name,
                description = EXCLUDED.description,
                department = EXCLUDED.department,
                company_scope = EXCLUDED.company_scope,
                hierarchy_rank = EXCLUDED.hierarchy_rank,
                color_hex = EXCLUDED.color_hex,
                can_view_security_module = EXCLUDED.can_view_security_module,
                can_manage_roles = EXCLUDED.can_manage_roles,
                can_manage_users = EXCLUDED.can_manage_users,
                can_assign_bases = EXCLUDED.can_assign_bases,
                is_system = EXCLUDED.is_system,
                is_active = EXCLUDED.is_active,
                permissions = EXCLUDED.permissions,
                updated_at = EXCLUDED.updated_at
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
        .bind(&r.permissions)
        .bind(r.updated_at)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore upsert role", e))?;
        remap.roles.insert(r.id, target_id);
        kept_role_ids.insert(target_id);
    }

    // 2. Evitar colisiones de email único con usuarios temporales que no vienen en el respaldo
    let backup_usernames: HashSet<String> = parsed
        .state
        .users
        .iter()
        .map(|u| u.username.trim().to_uppercase())
        .collect();
    let backup_emails: HashSet<String> = parsed
        .state
        .users
        .iter()
        .filter_map(|u| u.email.as_deref())
        .map(|e| e.trim().to_lowercase())
        .collect();

    let existing_users: Vec<(Uuid, String, Option<String>)> =
        sqlx::query_as("SELECT id, username, email FROM users")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore list existing users", e))?;

    for (eid, uname, email_opt) in &existing_users {
        let upper = uname.trim().to_uppercase();
        if !backup_usernames.contains(&upper)
            && let Some(em) = email_opt
            && backup_emails.contains(&em.trim().to_lowercase())
        {
            sqlx::query("UPDATE users SET email = NULL WHERE id = $1")
                .bind(eid)
                .execute(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore clear colliding email", e))?;
        }
    }

    // 3. Upsert usuarios por username (conservando ID existente si coincide con auth_user u otro existente)
    let mut kept_user_ids: HashSet<Uuid> = HashSet::new();
    kept_user_ids.insert(auth_user.user_id);

    for u in &parsed.state.users {
        let role_id = *remap.roles.get(&u.role_id).ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                format!("Usuario '{}' referencia un rol faltante en el respaldo.", u.username),
            )
        })?;
        let mapped_base = IdRemap::map_opt(&remap.bases, u.base_id);

        let existing_id = existing_users
            .iter()
            .find(|(_, uname, _)| uname.trim().eq_ignore_ascii_case(u.username.trim()))
            .map(|(id, _, _)| *id);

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
        remap
            .users_by_name
            .insert(u.username.trim().to_uppercase(), target_id);
        kept_user_ids.insert(target_id);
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

    // Reconstruir user_bases y user_systems para los usuarios del respaldo
    sqlx::query("DELETE FROM user_bases")
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore clear user_bases", e))?;
    for ub in &parsed.state.user_bases {
        if let (Some(&uid), Some(&bid)) = (remap.users.get(&ub.user_id), remap.bases.get(&ub.base_id))
        {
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
    }

    sqlx::query("DELETE FROM user_systems")
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore clear user_systems", e))?;
    for us in &parsed.state.user_systems {
        if let (Some(&uid), Some(&sid)) =
            (remap.users.get(&us.user_id), remap.systems.get(&us.system_id))
        {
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

    if is_clean_replace {
        // Eliminar usuarios temporales del servidor destino que no pertenecen al respaldo (conservando auth_user actual)
        for (eid, _, _) in &existing_users {
            if !kept_user_ids.contains(eid) {
                sqlx::query("DELETE FROM users WHERE id = $1")
                    .bind(eid)
                    .execute(&mut **tx)
                    .await
                    .map_err(|e| crate::errors::db_err("restore cleanup unbacked user", e))?;
            }
        }
        // Limpiar roles residuales sin usuarios ni pertenecientes al respaldo
        sqlx::query(
            "DELETE FROM roles r WHERE r.id <> ALL($1) AND NOT EXISTS (SELECT 1 FROM users u WHERE u.role_id = r.id)",
        )
        .bind(kept_role_ids.into_iter().collect::<Vec<_>>())
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore cleanup unbacked roles", e))?;
    }

    // Revocar todas las demás sesiones excepto la sesión activa del Gerente que ejecuta la restauración
    sqlx::query("DELETE FROM user_sessions WHERE id <> $1")
        .bind(auth_user.session_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("restore revoke stale sessions", e))?;

    Ok(())
}

async fn restore_remaining_catalogs_tx(
    tx: &mut Transaction<'_, Postgres>,
    parsed: &ParsedStateBackup,
    is_clean_replace: bool,
    remap: &mut IdRemap,
) -> Result<(), (StatusCode, String)> {
    // 1. Mapeos de sistema y sucursal (tablas hijas no referenciadas por work_orders)
    if !is_clean_replace {
        sqlx::query("DELETE FROM system_column_mappings")
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("clear system_column_mappings", e))?;
        sqlx::query("DELETE FROM jireh_base_mappings")
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("clear jireh_base_mappings", e))?;
    }

    for chunk in parsed.state.system_column_mappings.chunks(250) {
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO system_column_mappings (id, system_id, source_column_name, target_field_key, is_required, created_at, updated_at) ",
        );
        qb.push_values(chunk, |mut b, m| {
            let sid = remap.systems.get(&m.system_id).copied().unwrap_or(m.system_id);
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
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO jireh_base_mappings (id, jireh_branch_name, base_id, created_at, updated_at, source_system) ",
        );
        qb.push_values(chunk, |mut b, m| {
            let bid = IdRemap::map_opt(&remap.bases, m.base_id);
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
            sqlx::query_scalar(
                r#"
                INSERT INTO contractors (id, name, is_active, created_at, allow_mixed_categories, allow_mct_exceptions, default_daily_limit, warranty_category_codes)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                ON CONFLICT (name) DO UPDATE
                SET is_active = EXCLUDED.is_active,
                    allow_mixed_categories = EXCLUDED.allow_mixed_categories,
                    allow_mct_exceptions = EXCLUDED.allow_mct_exceptions,
                    default_daily_limit = EXCLUDED.default_daily_limit,
                    warranty_category_codes = EXCLUDED.warranty_category_codes
                RETURNING id
                "#,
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
            .map_err(|e| crate::errors::db_err("restore upsert contractor", e))?
        };
        remap.contractors.insert(c.id, target_id);
    }

    if !is_clean_replace {
        sqlx::query("DELETE FROM contractor_category_limits")
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("clear contractor_category_limits", e))?;
        sqlx::query("DELETE FROM contractor_quota_groups")
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("clear contractor_quota_groups", e))?;
    }

    for l in &parsed.state.contractor_category_limits {
        let cid = remap
            .contractors
            .get(&l.contractor_id)
            .copied()
            .unwrap_or(l.contractor_id);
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
        let cid = remap
            .contractors
            .get(&g.contractor_id)
            .copied()
            .unwrap_or(g.contractor_id);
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
    for t in &parsed.state.technicians {
        let bid: Option<Uuid> = match t.base_id {
            Some(old_bid) => Some(remap.bases.get(&old_bid).copied().ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    format!("Técnico '{}' referencia una base inexistente.", t.full_name),
                )
            })?),
            None => None,
        };
        let cid = IdRemap::map_opt(&remap.contractors, t.contractor_id);
        let target_id: Uuid = if is_clean_replace {
            sqlx::query_scalar(
                "INSERT INTO technicians (id, code, full_name, base_id, contractor_id, phone, is_active, crew_role, created_at, updated_at, default_category_code) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING id",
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
            .fetch_one(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("restore insert technician", e))?
        } else {
            let existing: Option<Uuid> = if let Some(ref code) = t.code {
                sqlx::query_scalar("SELECT id FROM technicians WHERE id = $1 OR UPPER(TRIM(code)) = UPPER(TRIM($2)) LIMIT 1")
                    .bind(t.id)
                    .bind(code)
                    .fetch_optional(&mut **tx)
                    .await
                    .map_err(|e| crate::errors::db_err("restore find tech by code", e))?
            } else {
                sqlx::query_scalar("SELECT id FROM technicians WHERE id = $1 OR (UPPER(TRIM(full_name)) = UPPER(TRIM($2)) AND base_id IS NOT DISTINCT FROM $3) LIMIT 1")
                    .bind(t.id)
                    .bind(&t.full_name)
                    .bind(bid)
                    .fetch_optional(&mut **tx)
                    .await
                    .map_err(|e| crate::errors::db_err("restore find tech by name", e))?
            };
            if let Some(eid) = existing {
                sqlx::query(
                    "UPDATE technicians SET full_name = $1, base_id = $2, contractor_id = $3, phone = $4, is_active = $5, crew_role = $6, updated_at = $7, default_category_code = $8 WHERE id = $9",
                )
                .bind(&t.full_name)
                .bind(bid)
                .bind(cid)
                .bind(&t.phone)
                .bind(t.is_active)
                .bind(&t.crew_role)
                .bind(t.updated_at)
                .bind(&t.default_category_code)
                .bind(eid)
                .execute(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore update technician", e))?;
                eid
            } else {
                sqlx::query_scalar(
                    "INSERT INTO technicians (id, code, full_name, base_id, contractor_id, phone, is_active, crew_role, created_at, updated_at, default_category_code) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING id",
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
                .fetch_one(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("restore insert technician sync", e))?
            }
        };
        remap.technicians.insert(t.id, target_id);
    }

    if !is_clean_replace {
        sqlx::query("DELETE FROM jireh_technician_mappings")
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("clear jireh_technician_mappings", e))?;
    }
    for chunk in parsed.state.jireh_technician_mappings.chunks(250) {
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO jireh_technician_mappings (id, jireh_tech_name, technician_id, created_at, updated_at) ",
        );
        qb.push_values(chunk, |mut b, m| {
            let tid = remap
                .technicians
                .get(&m.technician_id)
                .copied()
                .unwrap_or(m.technician_id);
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
            sqlx::query_scalar(
                r#"
                INSERT INTO sectors (id, name, code, description, is_active, created_at, updated_at, base_id, color_hex, fill_opacity, polygon_geojson)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
                ON CONFLICT (name) DO UPDATE
                SET code = EXCLUDED.code,
                    description = EXCLUDED.description,
                    is_active = EXCLUDED.is_active,
                    base_id = EXCLUDED.base_id,
                    color_hex = EXCLUDED.color_hex,
                    fill_opacity = EXCLUDED.fill_opacity,
                    polygon_geojson = EXCLUDED.polygon_geojson,
                    updated_at = EXCLUDED.updated_at
                RETURNING id
                "#,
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
            .map_err(|e| crate::errors::db_err("restore upsert sector", e))?
        };
        remap.sectors.insert(s.id, target_id);
    }

    if !is_clean_replace {
        for stmt in [
            "DELETE FROM jireh_colonia_sectors",
            "DELETE FROM colonia_locations",
            "DELETE FROM geocode_cache",
        ] {
            sqlx::query(stmt)
                .execute(&mut **tx)
                .await
                .map_err(|e| crate::errors::db_err("clear sector subtables", e))?;
        }
    }

    for chunk in parsed.state.jireh_colonia_sectors.chunks(400) {
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO jireh_colonia_sectors (id, colonia_name, sector_id, created_at, updated_at) ",
        );
        qb.push_values(chunk, |mut b, jcs| {
            let sid = remap.sectors.get(&jcs.sector_id).copied().unwrap_or(jcs.sector_id);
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
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO colonia_locations (id, colonia_name, base_id, latitude, longitude, source, created_at, updated_at) ",
        );
        qb.push_values(chunk, |mut b, cl| {
            let bid = IdRemap::map_opt(&remap.bases, cl.base_id);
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
            sqlx::query_scalar(
                r#"
                INSERT INTO mct_tracking_statuses (id, code, name, color_hex, is_final, sort_order, created_at, target_tab)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                ON CONFLICT (code) DO UPDATE
                SET name = EXCLUDED.name,
                    color_hex = EXCLUDED.color_hex,
                    is_final = EXCLUDED.is_final,
                    sort_order = EXCLUDED.sort_order,
                    target_tab = EXCLUDED.target_tab
                RETURNING id
                "#,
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
            .map_err(|e| crate::errors::db_err("restore upsert mct status", e))?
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
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO external_status_mappings (id, source_system, external_status_name, mct_status_id, created_at, updated_at, operational_category, jantrar_status_id) ",
        );
        qb.push_values(chunk, |mut b, esm| {
            let mct_id = IdRemap::map_opt(&remap.mct_statuses, esm.mct_status_id);
            let jos_id = IdRemap::map_opt(&remap.jantrar_statuses, esm.jantrar_status_id);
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

    Ok(())
}

async fn restore_work_orders_tx(
    tx: &mut Transaction<'_, Postgres>,
    auth_user: &AuthenticatedUser,
    parsed: &ParsedStateBackup,
    remap: &mut IdRemap,
) -> Result<(), (StatusCode, String)> {
    // 1. Lotes de importación
    for chunk in parsed.state.import_batches.chunks(250) {
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO import_batches (id, user_id, file_name, source_system, total_records, new_records, updated_records, error_count, status, details, created_at) ",
        );
        qb.push_values(chunk, |mut b, ib| {
            let uid = ib.user_id.and_then(|u| remap.users.get(&u).copied());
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

    // 2. Órdenes de trabajo (150 por lote -> 7,500 params máx, muy por debajo del tope PG 65,535)
    for chunk in parsed.state.work_orders.chunks(150) {
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO work_orders (id, internal_number, customer_code, sequential, customer_name, phone_primary, phone_secondary, base_id, sector, colonia, address_detail, order_type, order_reason, origin_registered_at, jireh_official_status, jireh_official_tech, jireh_completed_at, scheduled_date, scheduled_technician_id, mct_status_id, priority_level, last_import_batch_id, created_at, updated_at, plan_name, origin_visit_date, identification, equipment_details, nap, poste, origin_notes, sectorization, jireh_sucursal, is_excluded_from_ense, exclusion_reason, excluded_at, source_system, counts_toward_quota, quota_exempt_reason, resolved_tab, resolved_category, resolved_sector_id, resolved_jireh_tech_id, order_date, search_text, version, warranty_audit_status, warranty_audit_notes, warranty_audited_at, warranty_audited_by) ",
        );
        qb.push_values(chunk, |mut b, wo| {
            let bid = IdRemap::map_opt(&remap.bases, wo.base_id);
            let sched_tech = IdRemap::map_opt(&remap.technicians, wo.scheduled_technician_id);
            let mct_st = IdRemap::map_opt(&remap.mct_statuses, wo.mct_status_id);
            let batch_id = wo
                .last_import_batch_id
                .filter(|id| remap.valid_batches.contains(id));
            let res_sector = IdRemap::map_opt(&remap.sectors, wo.resolved_sector_id);
            let res_tech = IdRemap::map_opt(&remap.technicians, wo.resolved_jireh_tech_id);
            let audited_by = wo
                .warranty_audited_by
                .and_then(|u| remap.users.get(&u).copied());

            b.push_bind(wo.id)
                .push_bind(wo.internal_number)
                .push_bind(&wo.customer_code)
                .push_bind(&wo.sequential)
                .push_bind(&wo.customer_name)
                .push_bind(&wo.phone_primary)
                .push_bind(&wo.phone_secondary)
                .push_bind(bid)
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
                .push_bind(sched_tech)
                .push_bind(mct_st)
                .push_bind(wo.priority_level)
                .push_bind(batch_id)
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
                .push_bind(res_sector)
                .push_bind(res_tech)
                .push_bind(wo.order_date)
                .push_bind(&wo.search_text)
                .push_bind(wo.version)
                .push_bind(&wo.warranty_audit_status)
                .push_bind(&wo.warranty_audit_notes)
                .push_bind(wo.warranty_audited_at)
                .push_bind(audited_by);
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

    // 3. Referencias externas
    for chunk in parsed.state.external_order_references.chunks(300) {
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO external_order_references (id, work_order_id, source_system, external_customer_code, external_sequential, raw_payload, first_seen_at, last_seen_at) ",
        );
        let slice: Vec<&BackupExternalOrderReference> = chunk
            .iter()
            .filter(|r| remap.valid_orders.contains(&r.work_order_id))
            .collect();
        if slice.is_empty() {
            continue;
        }
        qb.push_values(slice, |mut b, r| {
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

    // 4. Bitácoras de órdenes (el trigger trg_mirror_work_order_log las espeja automáticamente a system_activity_logs)
    for chunk in parsed.state.work_order_logs.chunks(250) {
        let slice: Vec<&BackupWorkOrderLog> = chunk
            .iter()
            .filter(|l| remap.valid_orders.contains(&l.work_order_id))
            .collect();
        if slice.is_empty() {
            continue;
        }
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO work_order_logs (id, work_order_id, user_id, action_type, title, notes, previous_state, new_state, created_at) ",
        );
        qb.push_values(slice, |mut b, l| {
            let uid = l.user_id.and_then(|u| remap.users.get(&u).copied());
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

    // 5. Solicitudes Fuera de Área
    for chunk in parsed.state.outside_ense_requests.chunks(200) {
        let slice: Vec<&BackupOutsideEnseRequest> = chunk
            .iter()
            .filter(|r| remap.valid_orders.contains(&r.work_order_id))
            .collect();
        if slice.is_empty() {
            continue;
        }
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO outside_ense_requests (id, batch_id, work_order_id, requested_by_user_id, request_reason, status, reviewed_by_user_id, review_note, reviewed_at, requester_seen_at, created_at, updated_at) ",
        );
        qb.push_values(slice, |mut b, r| {
            let req_user = remap
                .users
                .get(&r.requested_by_user_id)
                .copied()
                .or_else(|| {
                    r.requested_by_username
                        .as_deref()
                        .and_then(|un| remap.users_by_name.get(&un.trim().to_uppercase()).copied())
                })
                .unwrap_or(auth_user.user_id);
            let rev_user = r
                .reviewed_by_user_id
                .and_then(|u| remap.users.get(&u).copied());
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

    // 6. Historial diario de rutas por técnico
    for chunk in parsed.state.technician_route_history.chunks(250) {
        let slice: Vec<(&BackupTechnicianRouteHistory, Uuid)> = chunk
            .iter()
            .filter_map(|trh| {
                if !remap.valid_orders.contains(&trh.work_order_id) {
                    return None;
                }
                remap
                    .technicians
                    .get(&trh.technician_id)
                    .copied()
                    .map(|tid| (trh, tid))
            })
            .collect();
        if slice.is_empty() {
            continue;
        }
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO technician_route_history (id, work_order_id, technician_id, route_date, outcome, mct_status_id, mct_label_snapshot, notes, is_valid, created_at, updated_at, counts_toward_quota, quota_exempt_reason) ",
        );
        qb.push_values(slice, |mut b, (trh, tid)| {
            let mct = IdRemap::map_opt(&remap.mct_statuses, trh.mct_status_id);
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

    // 7. Asignaciones / cupos diarios de técnicos
    for chunk in parsed.state.technician_daily_assignments.chunks(250) {
        let slice: Vec<(&BackupTechnicianDailyAssignment, Uuid)> = chunk
            .iter()
            .filter_map(|tda| {
                remap
                    .technicians
                    .get(&tda.technician_id)
                    .copied()
                    .map(|tid| (tda, tid))
            })
            .collect();
        if slice.is_empty() {
            continue;
        }
        let mut qb: QueryBuilder<'_, Postgres> = QueryBuilder::new(
            "INSERT INTO technician_daily_assignments (id, technician_id, work_date, assigned_category_code, role_source, adjusted_quota, shortage_justified, shortage_justification_note, justified_at, created_at, updated_at) ",
        );
        qb.push_values(slice, |mut b, (tda, tid)| {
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

pub async fn restore_state_backup(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    multipart: Multipart,
) -> Result<Json<BackupRestoreResponse>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "Solo la Gerencia con control global de Gobernanza puede restaurar respaldos de estado.",
    )?;

    let pool = crate::db::require_pool(&pool)?;
    let form = read_backup_multipart(multipart).await?;

    if !form.restore_config && !form.restore_users && !form.restore_orders {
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

    if form.restore_orders && existing_orders_count > 0 && !form.replace_existing_orders {
        return Err((
            StatusCode::CONFLICT,
            format!(
                "Este servidor ya tiene {} órdenes registradas. Activa 'Reemplazar órdenes existentes' para sustituirlas limpiamente durante la restauración.",
                existing_orders_count
            ),
        ));
    }

    let is_clean_replace = existing_orders_count == 0 || form.replace_existing_orders;
    if is_clean_replace {
        clear_operational_tables_tx(&mut tx).await?;
    }

    let mut remap = IdRemap::default();

    let saved_user_refs = if form.restore_config {
        restore_core_bases_and_systems_tx(
            &mut tx,
            &parsed,
            is_clean_replace,
            form.restore_users,
            &mut remap,
        )
        .await?
    } else {
        seed_remap_from_target_db(&mut tx, &mut remap, &parsed.state).await?;
        None
    };

    if form.restore_users {
        restore_users_and_roles_tx(&mut tx, &auth_user, &parsed, is_clean_replace, &mut remap)
            .await?;
    } else {
        seed_user_remap_from_target_db(&mut tx, &mut remap, &parsed.state).await?;
        if let Some(ref saved) = saved_user_refs {
            rebind_saved_target_user_refs(&mut tx, saved).await?;
        }
    }

    if form.restore_config {
        restore_remaining_catalogs_tx(&mut tx, &parsed, is_clean_replace, &mut remap).await?;
    }

    if form.restore_orders {
        restore_work_orders_tx(&mut tx, &auth_user, &parsed, &mut remap).await?;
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
    };

    let audit_details = format!(
        "Respaldo restaurado (origen: {}, fecha: {}). Bloques -> config/catálogos: {} ({} bases, {} sistemas, {} técnicos, {} sectores, {} logos), usuarios/roles: {} ({} usuarios), órdenes: {} ({} OTs, reemplazo={}).",
        parsed.manifest.exported_by_username,
        parsed.manifest.exported_at.format("%Y-%m-%d %H:%M UTC"),
        form.restore_config,
        counts.bases,
        counts.external_systems,
        counts.technicians,
        counts.sectors,
        counts.brand_logos,
        form.restore_users,
        counts.users,
        form.restore_orders,
        counts.work_orders,
        is_clean_replace,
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
            "Respaldo restaurado correctamente ({} bases, {} sectores, {} técnicos, {} usuarios, {} órdenes).",
            counts.bases, counts.sectors, counts.technicians, counts.users, counts.work_orders
        ),
        restored_config: form.restore_config,
        restored_users: form.restore_users,
        restored_orders: form.restore_orders,
        replaced_existing_orders: is_clean_replace && existing_orders_count > 0,
        counts,
    }))
}
