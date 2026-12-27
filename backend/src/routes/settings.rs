use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
    Extension,
};
use sqlx::PgPool;
use std::sync::Arc;
use crate::auth::{require_any_perm, require_governance_admin, AuthenticatedUser};
use crate::models::{
    DashboardSettings, OperationalResetRequest, OperationalResetResponse, PriorityConfig,
    SaveWarrantySchemeRuleRequest, SlaThresholdSettings, UpdateDashboardSettingsRequest,
    UpdatePriorityConfigRequest, UpdateSlaSettingsRequest, UpdateWarrantyPolicyRequest,
    WarrantyPolicySettings, WarrantyRulesConfigResponse, WarrantySchemeRule,
};

fn normalize_hhmm(raw: Option<&str>, default: &str) -> Result<String, (StatusCode, String)> {
    let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(default.to_string());
    };
    let parts: Vec<&str> = val.split(':').collect();
    if parts.len() != 2 {
        return Err((
            StatusCode::BAD_REQUEST,
            "La hora preventiva debe tener formato HH:MM (ej. 14:30)".to_string(),
        ));
    }
    let h: u32 = parts[0].parse().map_err(|_| {
        (StatusCode::BAD_REQUEST, "Hora inválida en alerta preventiva".to_string())
    })?;
    let m: u32 = parts[1].parse().map_err(|_| {
        (StatusCode::BAD_REQUEST, "Minutos inválidos en alerta preventiva".to_string())
    })?;
    if h > 23 || m > 59 {
        return Err((
            StatusCode::BAD_REQUEST,
            "La hora preventiva debe estar entre 00:00 y 23:59".to_string(),
        ));
    }
    Ok(format!("{:02}:{:02}", h, m))
}

pub async fn get_sla_settings(
    State(pool): State<Option<Arc<PgPool>>>,
) -> Result<Json<SlaThresholdSettings>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    let settings = sqlx::query_as::<_, SlaThresholdSettings>(
        r#"
        SELECT id, green_max_days, yellow_max_days, red_min_days, enabled_tabs,
               reprogram_alert_enabled, reprogram_alert_time, reprogram_reminder_minutes, reprogram_sound_enabled,
               created_at, updated_at
        FROM sla_threshold_settings
        ORDER BY created_at ASC
        LIMIT 1
        "#,
    )
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_sla_settings", e))?;

    if let Some(s) = settings {
        Ok(Json(s))
    } else {
        let inserted = sqlx::query_as::<_, SlaThresholdSettings>(
            r#"
            INSERT INTO sla_threshold_settings (
                green_max_days, yellow_max_days, red_min_days, enabled_tabs,
                reprogram_alert_enabled, reprogram_alert_time, reprogram_reminder_minutes, reprogram_sound_enabled
            )
            VALUES (1, 3, 4, ARRAY['pendientes', 'programadas'], TRUE, '14:30', 40, TRUE)
            RETURNING id, green_max_days, yellow_max_days, red_min_days, enabled_tabs,
                      reprogram_alert_enabled, reprogram_alert_time, reprogram_reminder_minutes, reprogram_sound_enabled,
                      created_at, updated_at
            "#,
        )
        .fetch_one(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("get_sla_settings insert default", e))?;

        Ok(Json(inserted))
    }
}

pub async fn update_sla_settings(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<UpdateSlaSettingsRequest>,
) -> Result<Json<SlaThresholdSettings>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para modificar parámetros SLA en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    if payload.green_max_days < 0 {
        return Err((StatusCode::BAD_REQUEST, "El valor máximo para verde debe ser mayor o igual a 0".to_string()));
    }
    if payload.yellow_max_days <= payload.green_max_days {
        return Err((StatusCode::BAD_REQUEST, "El valor máximo para amarillo debe ser estrictamente mayor al verde".to_string()));
    }
    if payload.red_min_days <= payload.yellow_max_days {
        return Err((StatusCode::BAD_REQUEST, "El umbral rojo debe ser mayor al límite de atención amarillo".to_string()));
    }

    let alert_enabled = payload.reprogram_alert_enabled.unwrap_or(true);
    let alert_time = normalize_hhmm(payload.reprogram_alert_time.as_deref(), "14:30")?;
    let reminder_minutes = payload.reprogram_reminder_minutes.unwrap_or(40).clamp(5, 240);
    let sound_enabled = payload.reprogram_sound_enabled.unwrap_or(true);

    let existing = sqlx::query_scalar::<_, uuid::Uuid>(
        "SELECT id FROM sla_threshold_settings ORDER BY created_at ASC LIMIT 1",
    )
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("update_sla_settings lookup", e))?;

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("update_sla_settings begin tx", e))?;

    let updated = match existing {
        Some(id) => {
            sqlx::query_as::<_, SlaThresholdSettings>(
                r#"
                UPDATE sla_threshold_settings
                SET green_max_days = $1,
                    yellow_max_days = $2,
                    red_min_days = $3,
                    enabled_tabs = $4,
                    reprogram_alert_enabled = $5,
                    reprogram_alert_time = $6,
                    reprogram_reminder_minutes = $7,
                    reprogram_sound_enabled = $8,
                    updated_at = CURRENT_TIMESTAMP
                WHERE id = $9
                RETURNING id, green_max_days, yellow_max_days, red_min_days, enabled_tabs,
                          reprogram_alert_enabled, reprogram_alert_time, reprogram_reminder_minutes, reprogram_sound_enabled,
                          created_at, updated_at
                "#,
            )
            .bind(payload.green_max_days)
            .bind(payload.yellow_max_days)
            .bind(payload.red_min_days)
            .bind(&payload.enabled_tabs)
            .bind(alert_enabled)
            .bind(&alert_time)
            .bind(reminder_minutes)
            .bind(sound_enabled)
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("update_sla_settings update", e))?
        }
        None => {
            sqlx::query_as::<_, SlaThresholdSettings>(
                r#"
                INSERT INTO sla_threshold_settings (
                    green_max_days, yellow_max_days, red_min_days, enabled_tabs,
                    reprogram_alert_enabled, reprogram_alert_time, reprogram_reminder_minutes, reprogram_sound_enabled
                )
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                RETURNING id, green_max_days, yellow_max_days, red_min_days, enabled_tabs,
                          reprogram_alert_enabled, reprogram_alert_time, reprogram_reminder_minutes, reprogram_sound_enabled,
                          created_at, updated_at
                "#,
            )
            .bind(payload.green_max_days)
            .bind(payload.yellow_max_days)
            .bind(payload.red_min_days)
            .bind(&payload.enabled_tabs)
            .bind(alert_enabled)
            .bind(&alert_time)
            .bind(reminder_minutes)
            .bind(sound_enabled)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("update_sla_settings insert", e))?
        }
    };

    let details = format!(
        "Verde <= {}d · Amarillo <= {}d · Rojo >= {}d · Alertas reprogramación: {}",
        updated.green_max_days,
        updated.yellow_max_days,
        updated.red_min_days,
        if updated.reprogram_alert_enabled { "ON" } else { "OFF" }
    );
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "SLA_ACTUALIZADO",
            title: "Políticas SLA y Alertas Actualizadas",
            details: Some(&details),
            after_data: serde_json::to_value(&updated).ok(),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("update_sla_settings commit", e))?;

    Ok(Json(updated))
}

pub async fn list_priorities(
    State(pool): State<Option<Arc<PgPool>>>,
) -> Result<Json<Vec<PriorityConfig>>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    let rows = sqlx::query_as::<_, PriorityConfig>(
        r#"
        SELECT level, code, name, color_hex, sort_order, created_at, updated_at
        FROM priority_configs
        ORDER BY level ASC
        "#,
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("list_priorities", e))?;

    Ok(Json(rows))
}

pub async fn update_priority(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(level): Path<i16>,
    Json(payload): Json<UpdatePriorityConfigRequest>,
) -> Result<Json<PriorityConfig>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para modificar prioridades en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    if !(1..=4).contains(&level) {
        return Err((
            StatusCode::BAD_REQUEST,
            "El nivel de prioridad debe estar entre 1 y 4".to_string(),
        ));
    }

    let name = payload.name.trim();
    if name.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "El nombre de la prioridad es obligatorio".to_string(),
        ));
    }

    let color = payload
        .color_hex
        .as_deref()
        .map(str::trim)
        .filter(|c| c.starts_with('#') && (c.len() == 4 || c.len() == 7))
        .unwrap_or("#64748B");

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("update_priority begin tx", e))?;

    let updated = sqlx::query_as::<_, PriorityConfig>(
        r#"
        UPDATE priority_configs
        SET name = $1,
            color_hex = $2,
            updated_at = CURRENT_TIMESTAMP
        WHERE level = $3
        RETURNING level, code, name, color_hex, sort_order, created_at, updated_at
        "#,
    )
    .bind(name)
    .bind(color)
    .bind(level)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("update_priority", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Nivel de prioridad no encontrado".to_string()))?;

    let title = format!("Prioridad Nivel {} Editada: {}", updated.level, updated.name);
    let details = format!("Color: {}", updated.color_hex);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "PRIORIDAD_ACTUALIZADA",
            title: &title,
            details: Some(&details),
            target_label: Some(&updated.name),
            after_data: serde_json::to_value(&updated).ok(),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("update_priority commit", e))?;

    Ok(Json(updated))
}

pub async fn get_dashboard_settings(
    State(pool): State<Option<Arc<PgPool>>>,
) -> Result<Json<DashboardSettings>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    let settings = sqlx::query_as::<_, DashboardSettings>(
        r#"
        SELECT id, default_top_limit, created_at, updated_at
        FROM dashboard_settings
        ORDER BY created_at ASC
        LIMIT 1
        "#,
    )
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_dashboard_settings", e))?;

    if let Some(s) = settings {
        Ok(Json(s))
    } else {
        let inserted = sqlx::query_as::<_, DashboardSettings>(
            r#"
            INSERT INTO dashboard_settings (default_top_limit)
            VALUES (10)
            RETURNING id, default_top_limit, created_at, updated_at
            "#,
        )
        .fetch_one(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("get_dashboard_settings insert default", e))?;

        Ok(Json(inserted))
    }
}

pub async fn update_dashboard_settings(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<UpdateDashboardSettingsRequest>,
) -> Result<Json<DashboardSettings>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "Solo un perfil autorizado en Gobernanza puede modificar la configuración global del Dashboard.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let current = sqlx::query_as::<_, DashboardSettings>(
        r#"
        SELECT id, default_top_limit, created_at, updated_at
        FROM dashboard_settings
        ORDER BY created_at ASC
        LIMIT 1
        "#,
    )
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("update_dashboard_settings lookup", e))?;

    let limit = payload.default_top_limit.clamp(5, 50);

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("update_dashboard_settings begin tx", e))?;

    let updated = match current {
        Some(c) => {
            sqlx::query_as::<_, DashboardSettings>(
                r#"
                UPDATE dashboard_settings
                SET default_top_limit = $1,
                    updated_at = CURRENT_TIMESTAMP
                WHERE id = $2
                RETURNING id, default_top_limit, created_at, updated_at
                "#,
            )
            .bind(limit)
            .bind(c.id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("update_dashboard_settings update", e))?
        }
        None => {
            sqlx::query_as::<_, DashboardSettings>(
                r#"
                INSERT INTO dashboard_settings (default_top_limit)
                VALUES ($1)
                RETURNING id, default_top_limit, created_at, updated_at
                "#,
            )
            .bind(limit)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("update_dashboard_settings insert", e))?
        }
    };

    let details = format!("Top por defecto: {}", updated.default_top_limit);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "DASHBOARD_CONFIG_ACTUALIZADO",
            title: "Límite Top Dashboard Actualizado",
            details: Some(&details),
            after_data: serde_json::to_value(&updated).ok(),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("update_dashboard_settings commit", e))?;

    Ok(Json(updated))
}

#[derive(sqlx::FromRow)]
struct RawWarrantySchemeRuleRow {
    id: uuid::Uuid,
    from_category_code: String,
    to_category_code: String,
    custom_max_days: Option<i32>,
    require_executed_previous: bool,
    priority_order: i32,
    is_active: bool,
    notes: Option<String>,
    created_at: chrono::DateTime<chrono::Utc>,
    updated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(sqlx::FromRow)]
struct SubcatMetaRow {
    code: String,
    name: String,
    color: String,
}

fn fallback_cat_label_color(code: &str) -> (String, String) {
    match code.trim().to_uppercase().as_str() {
        "REPARACION" => ("Reparación".to_string(), "#F59E0B".to_string()),
        "INSTALACION" => ("Instalación".to_string(), "#10B981".to_string()),
        "TRASLADO" => ("Traslado".to_string(), "#EC4899".to_string()),
        "ADICION" => ("Adición".to_string(), "#0080FF".to_string()),
        "GARANTIA_DE_SERVICIOS" => ("Garantía de Servicios".to_string(), "#EF4444".to_string()),
        "DESCONEXION_POR_RETIRO" => ("Desconexión por Retiro".to_string(), "#F43F5E".to_string()),
        "SIN_CATEGORIA" => ("Sin Subclasificar".to_string(), "#64748B".to_string()),
        other => (other.replace('_', " "), "#64748B".to_string()),
    }
}

async fn assemble_warranty_rules_config(
    conn: &mut sqlx::PgConnection,
    policy: WarrantyPolicySettings,
) -> Result<WarrantyRulesConfigResponse, (StatusCode, String)> {
    let raw_rules = sqlx::query_as::<_, RawWarrantySchemeRuleRow>(
        r#"
        SELECT id, from_category_code, to_category_code, custom_max_days,
               require_executed_previous, priority_order, is_active, notes,
               created_at, updated_at
        FROM warranty_scheme_rules
        ORDER BY priority_order ASC, from_category_code ASC, to_category_code ASC
        "#,
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|e| crate::errors::db_err("load_warranty_rules_config rules", e))?;

    let cat_rows = sqlx::query_as::<_, SubcatMetaRow>(
        "SELECT code, name, color FROM operation_subcategories",
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap_or_default();

    let mut cat_map: std::collections::HashMap<String, (String, String)> =
        std::collections::HashMap::new();
    for c in cat_rows {
        cat_map.insert(c.code.trim().to_uppercase(), (c.name, c.color));
    }

    let rules = raw_rules
        .into_iter()
        .map(|r| {
            let fc = r.from_category_code.trim().to_uppercase();
            let tc = r.to_category_code.trim().to_uppercase();
            let (fl, fcol) = cat_map
                .get(&fc)
                .cloned()
                .unwrap_or_else(|| fallback_cat_label_color(&fc));
            let (tl, tcol) = cat_map
                .get(&tc)
                .cloned()
                .unwrap_or_else(|| fallback_cat_label_color(&tc));
            let eff = r.custom_max_days.unwrap_or(policy.default_warranty_days).max(0);
            WarrantySchemeRule {
                id: r.id,
                from_category_code: fc,
                to_category_code: tc,
                from_category_label: fl,
                from_category_color: fcol,
                to_category_label: tl,
                to_category_color: tcol,
                custom_max_days: r.custom_max_days,
                effective_max_days: eff,
                require_executed_previous: r.require_executed_previous,
                priority_order: r.priority_order,
                is_active: r.is_active,
                notes: r.notes,
                created_at: r.created_at,
                updated_at: r.updated_at,
            }
        })
        .collect();

    Ok(WarrantyRulesConfigResponse { policy, rules })
}

pub(crate) async fn load_warranty_rules_config_readonly(
    conn: &mut sqlx::PgConnection,
) -> Result<WarrantyRulesConfigResponse, (StatusCode, String)> {
    let policy_opt = sqlx::query_as::<_, WarrantyPolicySettings>(
        r#"
        SELECT id, default_warranty_days, use_execution_date_anchor, created_at, updated_at
        FROM warranty_policy_settings
        ORDER BY created_at ASC
        LIMIT 1
        "#,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| crate::errors::db_err("load_warranty_rules_config_readonly policy", e))?;

    let policy = policy_opt.unwrap_or_else(|| WarrantyPolicySettings {
        id: uuid::Uuid::nil(),
        default_warranty_days: 30,
        use_execution_date_anchor: true,
        created_at: chrono::Utc::now(),
        updated_at: chrono::Utc::now(),
    });
    assemble_warranty_rules_config(conn, policy).await
}

pub(crate) async fn load_warranty_rules_config(
    pool: &PgPool,
) -> Result<WarrantyRulesConfigResponse, (StatusCode, String)> {
    let mut conn = pool
        .acquire()
        .await
        .map_err(|e| crate::errors::db_err("load_warranty_rules_config acquire", e))?;
    let policy_opt = sqlx::query_as::<_, WarrantyPolicySettings>(
        r#"
        SELECT id, default_warranty_days, use_execution_date_anchor, created_at, updated_at
        FROM warranty_policy_settings
        ORDER BY created_at ASC
        LIMIT 1
        "#,
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| crate::errors::db_err("load_warranty_rules_config policy", e))?;

    let policy = match policy_opt {
        Some(p) => p,
        None => sqlx::query_as::<_, WarrantyPolicySettings>(
            r#"
            INSERT INTO warranty_policy_settings (default_warranty_days, use_execution_date_anchor)
            VALUES (30, TRUE)
            RETURNING id, default_warranty_days, use_execution_date_anchor, created_at, updated_at
            "#,
        )
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| crate::errors::db_err("load_warranty_rules_config insert policy", e))?,
    };

    assemble_warranty_rules_config(&mut conn, policy).await
}

pub async fn get_warranty_rules_config(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<WarrantyRulesConfigResponse>, (StatusCode, String)> {
    require_any_perm(
        &auth_user,
        &[
            "can_view_governance",
            "can_manage_governance",
            "can_view_dashboard_warranties",
            "can_view_dashboard_recurrence",
        ],
        "No tienes permiso para consultar las reglas de garantía.",
    )?;
    let pool = crate::db::require_pool(&pool)?;
    Ok(Json(load_warranty_rules_config(pool.as_ref()).await?))
}

pub async fn update_warranty_policy(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<UpdateWarrantyPolicyRequest>,
) -> Result<Json<WarrantyRulesConfigResponse>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "Solo Gerencia puede modificar el período y criterio global de garantías.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let days = payload.default_warranty_days.clamp(1, 365);
    let existing = sqlx::query_scalar::<_, uuid::Uuid>(
        "SELECT id FROM warranty_policy_settings ORDER BY created_at ASC LIMIT 1",
    )
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("update_warranty_policy lookup", e))?;

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("update_warranty_policy begin tx", e))?;

    match existing {
        Some(id) => {
            sqlx::query(
                r#"
                UPDATE warranty_policy_settings
                SET default_warranty_days = $1,
                    use_execution_date_anchor = $2,
                    updated_by_user_id = $3,
                    updated_at = CURRENT_TIMESTAMP
                WHERE id = $4
                "#,
            )
            .bind(days)
            .bind(payload.use_execution_date_anchor)
            .bind(auth_user.user_id)
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("update_warranty_policy update", e))?;
        }
        None => {
            sqlx::query(
                r#"
                INSERT INTO warranty_policy_settings (default_warranty_days, use_execution_date_anchor, updated_by_user_id)
                VALUES ($1, $2, $3)
                "#,
            )
            .bind(days)
            .bind(payload.use_execution_date_anchor)
            .bind(auth_user.user_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("update_warranty_policy insert", e))?;
        }
    }

    let details = format!(
        "Período global: {} días · Anclaje: {}",
        days,
        if payload.use_execution_date_anchor {
            "Fecha ejecución OT previa"
        } else {
            "Fecha registro OT previa"
        }
    );
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "GARANTIA_POLITICA_ACTUALIZADA",
            title: "Política Global de Garantías Actualizada",
            details: Some(&details),
            after_data: Some(serde_json::json!({
                "default_warranty_days": days,
                "use_execution_date_anchor": payload.use_execution_date_anchor,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("update_warranty_policy commit", e))?;

    Ok(Json(load_warranty_rules_config(pool.as_ref()).await?))
}

struct NormalizedSchemePayload {
    from_code: String,
    to_code: String,
    custom_days: Option<i32>,
    req_exec: bool,
    prio: i32,
    active: bool,
    notes: Option<String>,
}

fn normalize_scheme_payload(
    payload: &SaveWarrantySchemeRuleRequest,
) -> Result<NormalizedSchemePayload, (StatusCode, String)> {
    let from_code = payload.from_category_code.trim().to_uppercase();
    let to_code = payload.to_category_code.trim().to_uppercase();
    if from_code.is_empty() || to_code.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Debes seleccionar la categoría JANTRAR previa y posterior.".to_string(),
        ));
    }
    let custom_days = payload.custom_max_days.map(|d| d.clamp(0, 365));
    let req_exec = payload.require_executed_previous.unwrap_or(true);
    let prio = payload.priority_order.unwrap_or(50).clamp(1, 9999);
    let active = payload.is_active.unwrap_or(true);
    let notes = payload
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    Ok(NormalizedSchemePayload {
        from_code,
        to_code,
        custom_days,
        req_exec,
        prio,
        active,
        notes,
    })
}

async fn ensure_unique_warranty_scheme_flow(
    pool: &PgPool,
    from_code: &str,
    to_code: &str,
    exclude_id: Option<uuid::Uuid>,
) -> Result<(), (StatusCode, String)> {
    let existing = sqlx::query_as::<_, (i32, Option<String>, Option<String>)>(
        r#"
        SELECT r.priority_order, sc_from.name, sc_to.name
        FROM warranty_scheme_rules r
        LEFT JOIN operation_subcategories sc_from ON UPPER(sc_from.code) = UPPER(r.from_category_code)
        LEFT JOIN operation_subcategories sc_to ON UPPER(sc_to.code) = UPPER(r.to_category_code)
        WHERE UPPER(r.from_category_code) = UPPER($1)
          AND UPPER(r.to_category_code) = UPPER($2)
          AND ($3::uuid IS NULL OR r.id <> $3)
        LIMIT 1
        "#,
    )
    .bind(from_code)
    .bind(to_code)
    .bind(exclude_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| crate::errors::db_err("ensure_unique_warranty_scheme_flow", e))?;

    if let Some((prio, from_name, to_name)) = existing {
        let from_label = from_name.unwrap_or_else(|| from_code.to_string());
        let to_label = to_name.unwrap_or_else(|| to_code.to_string());
        return Err((
            StatusCode::CONFLICT,
            format!(
                "Ya existe un esquema para el flujo \"{} → {}\" (Prioridad #{}). No se realizó ningún cambio.",
                from_label, to_label, prio
            ),
        ));
    }

    Ok(())
}

fn map_warranty_scheme_write_error(e: sqlx::Error) -> (StatusCode, String) {
    crate::errors::db_err_with_conflict(
        "save_warranty_scheme_rule",
        "Ya existe otro esquema con esa misma combinación previa → posterior. No se realizó ningún cambio.",
        e,
    )
}

pub async fn create_warranty_scheme_rule(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<SaveWarrantySchemeRuleRequest>,
) -> Result<Json<WarrantyRulesConfigResponse>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "Solo Gerencia puede crear esquemas de garantía.",
    )?;
    let pool = crate::db::require_pool(&pool)?;
    let norm = normalize_scheme_payload(&payload)?;

    ensure_unique_warranty_scheme_flow(pool.as_ref(), &norm.from_code, &norm.to_code, None).await?;

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("create_warranty_scheme_rule begin tx", e))?;

    sqlx::query(
        r#"
        INSERT INTO warranty_scheme_rules (
            from_category_code, to_category_code, custom_max_days,
            require_executed_previous, priority_order, is_active, notes
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        "#,
    )
    .bind(&norm.from_code)
    .bind(&norm.to_code)
    .bind(norm.custom_days)
    .bind(norm.req_exec)
    .bind(norm.prio)
    .bind(norm.active)
    .bind(&norm.notes)
    .execute(&mut *tx)
    .await
    .map_err(map_warranty_scheme_write_error)?;

    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "GARANTIA_REGLA_GUARDADA",
            title: "Esquema de Garantía Configurado",
            details: Some(&format!("{} -> {} (prio {})", norm.from_code, norm.to_code, norm.prio)),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("create_warranty_scheme_rule commit", e))?;

    Ok(Json(load_warranty_rules_config(pool.as_ref()).await?))
}

pub async fn update_warranty_scheme_rule(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<uuid::Uuid>,
    Json(payload): Json<SaveWarrantySchemeRuleRequest>,
) -> Result<Json<WarrantyRulesConfigResponse>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "Solo Gerencia puede editar esquemas de garantía.",
    )?;
    let pool = crate::db::require_pool(&pool)?;
    let norm = normalize_scheme_payload(&payload)?;

    ensure_unique_warranty_scheme_flow(pool.as_ref(), &norm.from_code, &norm.to_code, Some(id)).await?;

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("update_warranty_scheme_rule begin tx", e))?;

    let res = sqlx::query(
        r#"
        UPDATE warranty_scheme_rules
        SET from_category_code = $1,
            to_category_code = $2,
            custom_max_days = $3,
            require_executed_previous = $4,
            priority_order = $5,
            is_active = $6,
            notes = $7,
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $8
        "#,
    )
    .bind(&norm.from_code)
    .bind(&norm.to_code)
    .bind(norm.custom_days)
    .bind(norm.req_exec)
    .bind(norm.prio)
    .bind(norm.active)
    .bind(&norm.notes)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(map_warranty_scheme_write_error)?;

    if res.rows_affected() == 0 {
        return Err((StatusCode::NOT_FOUND, "Regla de garantía no encontrada".to_string()));
    }

    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "GARANTIA_REGLA_ACTUALIZADA",
            title: "Esquema de Garantía Actualizado",
            details: Some(&format!("{} -> {} (prio {})", norm.from_code, norm.to_code, norm.prio)),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("update_warranty_scheme_rule commit", e))?;

    Ok(Json(load_warranty_rules_config(pool.as_ref()).await?))
}

pub async fn delete_warranty_scheme_rule(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<uuid::Uuid>,
) -> Result<Json<WarrantyRulesConfigResponse>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "Solo Gerencia puede eliminar esquemas de garantía.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("delete_warranty_scheme_rule begin tx", e))?;

    let res = sqlx::query("DELETE FROM warranty_scheme_rules WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_warranty_scheme_rule", e))?;

    if res.rows_affected() == 0 {
        return Err((StatusCode::NOT_FOUND, "Regla de garantía no encontrada".to_string()));
    }

    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "GARANTIA_REGLA_ELIMINADA",
            title: "Esquema de Garantía Eliminado",
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("delete_warranty_scheme_rule commit", e))?;

    Ok(Json(load_warranty_rules_config(pool.as_ref()).await?))
}

/// Reinicia a cero únicamente los datos operativos del sistema (órdenes, lotes de importación,
/// solicitudes Fuera de Área, referencias externas, asignaciones diarias e historial de rutas),
/// conservando íntegramente usuarios, roles, bases, contratistas, técnicos, sectores, catálogos,
/// mapeos, reglas, logos y las bitácoras globales de auditoría.
pub(crate) struct GerenteAuthCheckOpts<'a> {
    pub empty_error_msg: &'a str,
    pub reject_action_type: &'a str,
    pub reject_title: &'a str,
    pub reject_details: &'a str,
    pub incorrect_error_msg: &'a str,
}

pub(crate) async fn verify_gerente_password_or_log(
    pool: &PgPool,
    auth_user: &AuthenticatedUser,
    confirm_password: &str,
    opts: GerenteAuthCheckOpts<'_>,
) -> Result<(), (StatusCode, String)> {
    if confirm_password.is_empty() {
        return Err((StatusCode::BAD_REQUEST, opts.empty_error_msg.to_string()));
    }

    let user_row = sqlx::query_as::<_, (String, bool)>(
        "SELECT password_hash, is_active FROM users WHERE id = $1",
    )
    .bind(auth_user.user_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| crate::errors::db_err("verify_gerente_password user lookup", e))?;

    let Some((password_hash, is_active)) = user_row else {
        return Err((
            StatusCode::FORBIDDEN,
            "La cuenta actual no está disponible para autorizar esta operación.".to_string(),
        ));
    };

    if !is_active {
        return Err((
            StatusCode::FORBIDDEN,
            "Tu cuenta está desactivada y no puede autorizar esta operación.".to_string(),
        ));
    }

    let pw_ok = crate::auth::verify_password_blocking(
        confirm_password.to_string(),
        password_hash,
    )
    .await?;

    if !pw_ok {
        crate::audit::log_user_event(
            pool,
            Some(auth_user.user_id),
            Some(auth_user.username.as_str()),
            Some(auth_user.full_name.as_str()),
            Some(auth_user.role_name.as_str()),
            crate::audit::ActivityEvent {
                module: "GOBERNANZA",
                action_type: opts.reject_action_type,
                title: opts.reject_title,
                details: Some(opts.reject_details),
                outcome: Some("FAILURE"),
                ..Default::default()
            },
        )
        .await;

        return Err((StatusCode::FORBIDDEN, opts.incorrect_error_msg.to_string()));
    }

    Ok(())
}

pub async fn execute_operational_reset(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<OperationalResetRequest>,
) -> Result<Json<OperationalResetResponse>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "Solo la Gerencia con control global de Gobernanza puede ejecutar el reinicio operativo del sistema.",
    )?;

    if payload.confirm_password.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Debes ingresar tu contraseña actual para confirmar el reinicio operativo.".to_string(),
        ));
    }

    let pool = crate::db::require_pool(&pool)?;

    verify_gerente_password_or_log(
        pool.as_ref(),
        &auth_user,
        &payload.confirm_password,
        GerenteAuthCheckOpts {
            empty_error_msg: "Debes ingresar tu contraseña actual para confirmar el reinicio operativo.",
            reject_action_type: "REINICIO_OPERATIVO_RECHAZADO",
            reject_title: "Contraseña inválida al intentar Reinicio Operativo",
            reject_details: "El usuario intentó dejar los datos operativos en cero, pero la contraseña ingresada no coincidió.",
            incorrect_error_msg: "La contraseña ingresada es incorrecta. El reinicio operativo fue cancelado.",
        },
    )
    .await?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("operational_reset begin tx", e))?;

    sqlx::query("SELECT pg_advisory_xact_lock(940202601)")
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("operational_reset lock", e))?;

    let deleted_outside_requests = sqlx::query("DELETE FROM outside_ense_requests")
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("operational_reset delete outside_ense_requests", e))?
        .rows_affected();

    let deleted_route_history = sqlx::query("DELETE FROM technician_route_history")
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("operational_reset delete technician_route_history", e))?
        .rows_affected();

    let deleted_external_refs = sqlx::query("DELETE FROM external_order_references")
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("operational_reset delete external_order_references", e))?
        .rows_affected();

    let deleted_work_orders = sqlx::query("DELETE FROM work_orders")
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("operational_reset delete work_orders", e))?
        .rows_affected();

    let deleted_import_batches = sqlx::query("DELETE FROM import_batches")
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("operational_reset delete import_batches", e))?
        .rows_affected();

    let deleted_daily_assignments = sqlx::query("DELETE FROM technician_daily_assignments")
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("operational_reset delete technician_daily_assignments", e))?
        .rows_affected();

    let title = format!(
        "Reinicio Operativo del Sistema ({} OTs, {} lotes)",
        deleted_work_orders, deleted_import_batches
    );
    let summary_details = format!(
        "Ejecutado por Gerencia. Eliminados: {} órdenes, {} lotes de importación, {} solicitudes Fuera de Área, {} asignaciones diarias, {} registros de ruta y {} referencias externas. Catálogos, usuarios, roles, logos y auditoría conservados.",
        deleted_work_orders,
        deleted_import_batches,
        deleted_outside_requests,
        deleted_daily_assignments,
        deleted_route_history,
        deleted_external_refs
    );

    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "REINICIO_OPERATIVO_SISTEMA",
            title: &title,
            details: Some(&summary_details),
            after_data: Some(serde_json::json!({
                "deleted_outside_requests": deleted_outside_requests,
                "deleted_route_history": deleted_route_history,
                "deleted_external_refs": deleted_external_refs,
                "deleted_work_orders": deleted_work_orders,
                "deleted_import_batches": deleted_import_batches,
                "deleted_daily_assignments": deleted_daily_assignments,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("operational_reset commit", e))?;

    Ok(Json(OperationalResetResponse {
        success: true,
        deleted_outside_requests,
        deleted_route_history,
        deleted_external_refs,
        deleted_work_orders,
        deleted_import_batches,
        deleted_daily_assignments,
        message: format!(
            "Sistema reiniciado a cero correctamente ({} OTs y {} lotes eliminados; configuración y catálogos intactos).",
            deleted_work_orders, deleted_import_batches
        ),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::normalized_permissions;
    use uuid::Uuid;

    #[tokio::test]
    async fn update_dashboard_settings_requires_governance_not_view_dashboard() {
        // Reproduce AUD-SEC-03: usuario rango 50 con can_view_dashboard = true pero sin can_view_governance
        let supervisor = AuthenticatedUser {
            session_id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            username: "SUPTEST".to_string(),
            full_name: "Supervisor Test".to_string(),
            role_id: Uuid::new_v4(),
            role_code: "SUPERVISOR_MCT".to_string(),
            role_name: "Supervisor".to_string(),
            department: "ENSE".to_string(),
            hierarchy_rank: 50,
            can_view_security_module: false,
            can_manage_roles: false,
            can_manage_users: false,
            can_assign_bases: false,
            all_bases: true,
            allowed_base_ids: Vec::new(),
            all_systems: true,
            allowed_system_ids: Vec::new(),
            allowed_system_codes: Vec::new(),
            must_change_password: false,
            permissions: normalized_permissions(50, &serde_json::json!({ "can_view_dashboard": true })),
            resolved_flags: None,
        };
        let res = update_dashboard_settings(
            State(None),
            Extension(supervisor),
            Json(UpdateDashboardSettingsRequest {
                default_top_limit: 20,
            }),
        )
        .await;
        assert!(
            matches!(res, Err((StatusCode::FORBIDDEN, _))),
            "Un usuario con solo can_view_dashboard debe recibir 403 Forbidden, obtuvo: {:?}",
            res.err()
        );
    }

    #[tokio::test]
    async fn governance_write_denies_view_only_and_partial_scope_users() {
        let view_only_global = AuthenticatedUser {
            session_id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            username: "VIEWGOV".to_string(),
            full_name: "Consulta Gobernanza".to_string(),
            role_id: Uuid::new_v4(),
            role_code: "AUDIT_VIEW".to_string(),
            role_name: "Auditor Consulta".to_string(),
            department: "AUDITORIA".to_string(),
            hierarchy_rank: 100,
            can_view_security_module: false,
            can_manage_roles: false,
            can_manage_users: false,
            can_assign_bases: false,
            all_bases: true,
            allowed_base_ids: Vec::new(),
            all_systems: true,
            allowed_system_ids: Vec::new(),
            allowed_system_codes: Vec::new(),
            must_change_password: false,
            permissions: normalized_permissions(
                100,
                &serde_json::json!({
                    "can_view_governance": true,
                    "can_manage_governance": false
                }),
            ),
            resolved_flags: None,
        };
        let read_res = get_warranty_rules_config(State(None), Extension(view_only_global.clone())).await;
        assert!(
            matches!(read_res, Err((StatusCode::SERVICE_UNAVAILABLE, _))),
            "can_view_governance debe superar RBAC de lectura en Gobernanza (esperado 503 sin pool), obtuvo: {:?}",
            read_res
        );

        let write_denied = update_warranty_policy(
            State(None),
            Extension(view_only_global),
            Json(UpdateWarrantyPolicyRequest {
                default_warranty_days: 30,
                use_execution_date_anchor: true,
            }),
        )
        .await;
        assert!(
            matches!(write_denied, Err((StatusCode::FORBIDDEN, _))),
            "Solo lectura can_view_governance sin can_manage_governance debe recibir 403 al modificar Gobernanza, obtuvo: {:?}",
            write_denied
        );

        let partial_scope_admin = AuthenticatedUser {
            session_id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            username: "PARTIALGOV".to_string(),
            full_name: "Parcial".to_string(),
            role_id: Uuid::new_v4(),
            role_code: "GERENCIA_ENSE".to_string(),
            role_name: "Gerencia Parcial".to_string(),
            department: "ENSE".to_string(),
            hierarchy_rank: 100,
            can_view_security_module: false,
            can_manage_roles: false,
            can_manage_users: false,
            can_assign_bases: false,
            all_bases: false,
            allowed_base_ids: vec![Uuid::new_v4()],
            all_systems: true,
            allowed_system_ids: Vec::new(),
            allowed_system_codes: Vec::new(),
            must_change_password: false,
            permissions: normalized_permissions(
                100,
                &serde_json::json!({
                    "can_view_governance": true,
                    "can_manage_governance": true
                }),
            ),
            resolved_flags: None,
        };
        let partial_denied = update_dashboard_settings(
            State(None),
            Extension(partial_scope_admin),
            Json(UpdateDashboardSettingsRequest {
                default_top_limit: 25,
            }),
        )
        .await;
        assert!(
            matches!(partial_denied, Err((StatusCode::FORBIDDEN, _))),
            "Sin all_bases=true && all_systems=true debe recibir 403 aunque tenga can_manage_governance, obtuvo: {:?}",
            partial_denied
        );
    }

    #[tokio::test]
    async fn operational_reset_enforces_governance_admin_and_nonempty_password() {
        let non_gov_user = AuthenticatedUser {
            session_id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            username: "SUPRESET".to_string(),
            full_name: "Supervisor Reset".to_string(),
            role_id: Uuid::new_v4(),
            role_code: "SUPERVISOR_MCT".to_string(),
            role_name: "Supervisor".to_string(),
            department: "ENSE".to_string(),
            hierarchy_rank: 50,
            can_view_security_module: false,
            can_manage_roles: false,
            can_manage_users: false,
            can_assign_bases: false,
            all_bases: true,
            allowed_base_ids: Vec::new(),
            all_systems: true,
            allowed_system_ids: Vec::new(),
            allowed_system_codes: Vec::new(),
            must_change_password: false,
            permissions: normalized_permissions(50, &serde_json::json!({})),
            resolved_flags: None,
        };
        let denied = execute_operational_reset(
            State(None),
            Extension(non_gov_user),
            Json(OperationalResetRequest {
                confirm_password: "cualquiera".to_string(),
            }),
        )
        .await;
        assert!(
            matches!(denied, Err((StatusCode::FORBIDDEN, _))),
            "Supervisor no gerencial debe recibir 403 en reinicio operativo: {:?}",
            denied
        );

        let ger_admin = AuthenticatedUser {
            session_id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            username: "GERRESET".to_string(),
            full_name: "Gerente Reset".to_string(),
            role_id: Uuid::new_v4(),
            role_code: "GERENCIA_ENSE".to_string(),
            role_name: "Gerente".to_string(),
            department: "OPERACIONES".to_string(),
            hierarchy_rank: 100,
            can_view_security_module: true,
            can_manage_roles: true,
            can_manage_users: true,
            can_assign_bases: true,
            all_bases: true,
            allowed_base_ids: Vec::new(),
            all_systems: true,
            allowed_system_ids: Vec::new(),
            allowed_system_codes: Vec::new(),
            must_change_password: false,
            permissions: normalized_permissions(
                100,
                &serde_json::json!({
                    "can_view_governance": true,
                    "can_manage_governance": true
                }),
            ),
            resolved_flags: None,
        };
        let empty_pw = execute_operational_reset(
            State(None),
            Extension(ger_admin),
            Json(OperationalResetRequest {
                confirm_password: String::new(),
            }),
        )
        .await;
        assert!(
            matches!(empty_pw, Err((StatusCode::BAD_REQUEST, _))),
            "Gerente sin contraseña ingresada debe recibir 400: {:?}",
            empty_pw
        );
    }
}
