use axum::{
    extract::{Path, State},
    http::StatusCode,
    Extension, Json,
};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

use crate::auth::{require_any_perm, require_perm, AuthenticatedUser};

use crate::models::{AddLogRequest, OrderLogsSummaryResponse, WorkOrderLog};
use super::dispatch::{
    cleanup_empty_auto_daily_role, remove_route_history, upsert_route_history,
    validate_and_apply_dispatch_rules, DispatchRuleParams, RouteHistoryEntry,
};
use super::scope::*;

fn safe_summary_action_label(action_type: &str) -> &'static str {
    match action_type.trim().to_uppercase().as_str() {
        "PROGRAMACION" | "ASIGNACION" | "DESASIGNACION" | "DESASIGNACION_MASIVA" => {
            "Programación de ruta"
        }
        "GESTION_MCT" => "Gestión operativa MCT",
        "CAMBIO_SITUACION" => "Cambio de situación MCT",
        "CAMBIO_PRIORIDAD" => "Actualización de prioridad",
        "AUDITORIA_GARANTIA" => "Auditoría de garantía",
        "SOLICITUD_FUERA_ENSE"
        | "TRASLADO_FUERA_ENSE"
        | "RECHAZO_FUERA_ENSE"
        | "CANCELACION_SOLICITUD_FUERA_ENSE" => "Gestión Fuera de Área",
        "IMPORTACION" | "CREACION" | "ACTUALIZACION_ORIGEN" => "Sincronización de origen",
        _ => "Actualización operativa",
    }
}

pub async fn get_order_logs_summary(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(order_id): Path<Uuid>,
) -> Result<Json<OrderLogsSummaryResponse>, (StatusCode, String)> {
    require_any_perm(
        &auth_user,
        &[
            "can_view_orders",
            "can_view_technicians_monitor",
            "can_view_field_visibility",
            "can_view_dashboard",
            "can_view_dashboard_recurrence",
            "can_view_dashboard_warranties",
            "can_view_coverage_map",
            "can_view_import",
            "can_move_out_of_ense",
            "can_view_activity_logs",
        ],
        "No tienes permiso para consultar el resumen operativo de la orden.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    ensure_orders_in_user_scope(pool.as_ref(), &auth_user, &[order_id]).await?;

    let stats_row: (i64, Option<chrono::DateTime<chrono::Utc>>, Option<String>) = sqlx::query_as(
        r#"
        SELECT
            (SELECT COUNT(*)::bigint FROM work_order_logs WHERE work_order_id = $1) AS total_events,
            last_ev.created_at,
            last_ev.action_type
        FROM (SELECT 1) AS dummy
        LEFT JOIN LATERAL (
            SELECT created_at, action_type
            FROM work_order_logs
            WHERE work_order_id = $1
            ORDER BY created_at DESC, id DESC
            LIMIT 1
        ) last_ev ON TRUE
        "#,
    )
    .bind(order_id)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_order_logs_summary", e))?;

    let last_label = stats_row
        .2
        .as_deref()
        .map(|a| safe_summary_action_label(a).to_string());

    Ok(Json(OrderLogsSummaryResponse {
        work_order_id: order_id,
        total_events: stats_row.0,
        last_event_at: stats_row.1,
        last_action_type: stats_row.2,
        last_action_label: last_label,
    }))
}

pub async fn list_order_logs(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(order_id): Path<Uuid>,
) -> Result<Json<Vec<WorkOrderLog>>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_orders",
        "No tienes permiso para consultar el historial completo de bitácoras de órdenes.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    ensure_orders_in_user_scope(pool.as_ref(), &auth_user, &[order_id]).await?;

    let logs = sqlx::query_as::<_, WorkOrderLog>(
        r#"
        SELECT
            l.id,
            l.work_order_id,
            l.user_id,
            u.full_name AS user_name,
            u.username AS user_username,
            r.name AS user_role_name,
            l.action_type,
            l.title,
            l.notes,
            l.created_at
        FROM work_order_logs l
        LEFT JOIN users u ON u.id = l.user_id
        LEFT JOIN roles r ON r.id = u.role_id
        WHERE l.work_order_id = $1
        ORDER BY l.created_at DESC
        "#,
    )
    .bind(order_id)
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("orders/logs operation", e))?;

    Ok(Json(logs))
}

pub async fn add_order_log(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(order_id): Path<Uuid>,
    Json(payload): Json<AddLogRequest>,
) -> Result<Json<WorkOrderLog>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_orders",
        "Tu nivel de acceso es de solo lectura y no permite registrar gestiones en órdenes.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let is_clearing_tech = payload.clear_technician == Some(true);
    let is_clearing_date = payload.clear_date == Some(true);
    if is_clearing_tech && payload.scheduled_technician_id.is_some() {
        return Err((
            StatusCode::BAD_REQUEST,
            "No puedes enviar clear_technician=true junto con un técnico asignado.".to_string(),
        ));
    }
    if is_clearing_date && payload.scheduled_date.is_some() {
        return Err((
            StatusCode::BAD_REQUEST,
            "No puedes enviar clear_date=true junto con una fecha programada.".to_string(),
        ));
    }

    ensure_orders_in_user_scope(pool.as_ref(), &auth_user, &[order_id]).await?;

    if let Some(tid) = payload.scheduled_technician_id {
        let tech_row = sqlx::query_as::<_, (Uuid, Option<Uuid>, bool, String, String)>(
            "SELECT id, base_id, is_active, full_name, crew_role FROM technicians WHERE id = $1",
        )
        .bind(tid)
        .fetch_optional(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("orders/logs operation", e))?
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Técnico seleccionado no encontrado.".to_string()))?;
        if !tech_row.2 {
            return Err((
                StatusCode::BAD_REQUEST,
                "El técnico seleccionado está inactivo y no puede ser asignado.".to_string(),
            ));
        }
        if !tech_row.4.trim().eq_ignore_ascii_case("LIDER") {
            return Err((
                StatusCode::BAD_REQUEST,
                format!(
                    "El técnico '{}' tiene rol AUXILIAR y no puede ser asignado como responsable de órdenes. Solo los técnicos LÍDER reciben órdenes.",
                    tech_row.3
                ),
            ));
        }
        if !auth_user.can_access_base(tech_row.1) {
            return Err((
                StatusCode::FORBIDDEN,
                "No puedes asignar órdenes a un técnico de una base fuera de tu alcance.".to_string(),
            ));
        }
        if tech_row.1.is_none() {
            return Err((
                StatusCode::BAD_REQUEST,
                format!(
                    "El técnico '{}' está desvinculado de toda base operativa. Asígnale una base en Catálogos antes de asignarle órdenes.",
                    tech_row.3
                ),
            ));
        }
    }

    // Consultar orden actual para validar si se está modificando/reprogramando la fecha
    let current_order = sqlx::query!(
        r#"
        SELECT scheduled_date, scheduled_technician_id, mct_status_id,
               COALESCE(origin_registered_at::date, created_at::date) as detected_date
        FROM work_orders WHERE id = $1
        "#,
        order_id
    )
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("orders/logs operation", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Orden de trabajo no encontrada".to_string()))?;

    if let Some(new_date) = payload.scheduled_date
        && let Some(det_date) = current_order.detected_date
            && new_date < det_date {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!(
                        "La fecha de programación ({}) no puede ser anterior a la fecha en que el sistema detectó la orden ({}).",
                        new_date, det_date
                    ),
                ));
            }

    let is_date_rescheduled = match (payload.scheduled_date, current_order.scheduled_date) {
        (Some(new_date), Some(old_date)) => new_date != old_date,
        (Some(_), None) => true,
        _ => false,
    };

    let raw_notes = payload.notes.as_deref().unwrap_or("").trim();
    if is_date_rescheduled && raw_notes.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "La nota de gestión es obligatoria al reprogramar o asignar la fecha de la orden.".to_string(),
        ));
    }

    let raw_notes_opt = if raw_notes.is_empty() { None } else { Some(raw_notes) };
    let trimmed_exception_reason = payload
        .exception_reason
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let actually_cleared_tech = is_clearing_tech && current_order.scheduled_technician_id.is_some();
    let actually_cleared_date = is_clearing_date && current_order.scheduled_date.is_some();

    let final_notes = if raw_notes.is_empty() {
        if is_date_rescheduled {
            "Fecha reprogramada".to_string()
        } else if actually_cleared_tech {
            if payload.was_in_route == Some(true) {
                "Técnico retirado de la orden (registrado como salida en ruta).".to_string()
            } else {
                "Técnico retirado de la orden desde Ficha y Gestión.".to_string()
            }
        } else if actually_cleared_date {
            "Fecha de programación eliminada.".to_string()
        } else {
            "Bitácora de gestión registrada".to_string()
        }
    } else {
        raw_notes.to_string()
    };

    let custom_title = payload
        .title
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    let final_title = custom_title.unwrap_or(if is_date_rescheduled {
        "Reprogramación de Fecha"
    } else if actually_cleared_tech {
        if payload.was_in_route == Some(true) {
            "Retiro de técnico (Sí anduvo en ruta)"
        } else {
            "Retiro de técnico asignado"
        }
    } else if payload.mct_status_code.is_some() {
        "Actualización de Situación MCT"
    } else if actually_cleared_date {
        "Retiro de fecha programada"
    } else {
        "Bitácora MCT"
    });

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("create_order_log begin tx", e))?;

    let prev_wo_row = sqlx::query!(
        "SELECT scheduled_technician_id, scheduled_date FROM work_orders WHERE id = $1 FOR UPDATE",
        order_id
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("orders/logs operation", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Orden no encontrada".to_string()))?;

    let mutates_order_state = payload.mct_status_code.is_some()
        || payload.scheduled_date.is_some()
        || payload.scheduled_technician_id.is_some()
        || is_clearing_tech
        || is_clearing_date
        || payload.priority_level.is_some();
    if mutates_order_state {
        let exp_ver = require_expected_version(payload.expected_version)?;
        assert_orders_optimistic_versions(&mut tx, &[(order_id, exp_ver)]).await?;
    } else if let Some(exp_ver) = payload.expected_version {
        assert_orders_optimistic_versions(&mut tx, &[(order_id, exp_ver)]).await?;
    }

    let prev_wo = Some(prev_wo_row);

    if let Some(ref status_code) = payload.mct_status_code {
        let status = sqlx::query!(
            "SELECT id, name FROM mct_tracking_statuses WHERE code = $1",
            status_code
        )
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("orders/logs operation", e))?
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Situación MCT no encontrada".to_string()))?;

        if status_code == "POR_PROGRAMAR" && payload.scheduled_technician_id.is_none() {
            sqlx::query(
                r#"
                UPDATE work_orders
                SET mct_status_id = $1,
                    scheduled_date = NULL,
                    scheduled_technician_id = NULL,
                    counts_toward_quota = CASE
                        WHEN warranty_audit_status IN ('CONFIRMADA', 'GARANTIA_OCULTA') THEN FALSE
                        ELSE TRUE
                    END,
                    quota_exempt_reason = CASE
                        WHEN warranty_audit_status = 'CONFIRMADA' THEN COALESCE(quota_exempt_reason, 'GARANTIA_PROVEEDOR')
                        WHEN warranty_audit_status = 'GARANTIA_OCULTA' THEN COALESCE(quota_exempt_reason, 'GARANTIA_OCULTA_REINCIDENCIA')
                        ELSE NULL
                    END,
                    updated_at = CURRENT_TIMESTAMP
                WHERE id = $2
                "#,
            )
            .bind(status.id)
            .bind(order_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("orders/logs operation", e))?;
        } else {
            sqlx::query(
                r#"
                UPDATE work_orders
                SET mct_status_id = $1,
                    scheduled_date = CASE WHEN $4 THEN NULL ELSE COALESCE($2, scheduled_date) END,
                    scheduled_technician_id = CASE WHEN $5 THEN NULL ELSE COALESCE($3, scheduled_technician_id) END,
                    counts_toward_quota = CASE
                        WHEN $5 THEN CASE
                            WHEN warranty_audit_status IN ('CONFIRMADA', 'GARANTIA_OCULTA') THEN FALSE
                            ELSE TRUE
                        END
                        ELSE counts_toward_quota
                    END,
                    quota_exempt_reason = CASE
                        WHEN $5 THEN CASE
                            WHEN warranty_audit_status = 'CONFIRMADA' THEN COALESCE(quota_exempt_reason, 'GARANTIA_PROVEEDOR')
                            WHEN warranty_audit_status = 'GARANTIA_OCULTA' THEN COALESCE(quota_exempt_reason, 'GARANTIA_OCULTA_REINCIDENCIA')
                            ELSE NULL
                        END
                        ELSE quota_exempt_reason
                    END,
                    updated_at = CURRENT_TIMESTAMP
                WHERE id = $6
                "#,
            )
            .bind(status.id)
            .bind(payload.scheduled_date)
            .bind(payload.scheduled_technician_id)
            .bind(is_clearing_date)
            .bind(is_clearing_tech)
            .bind(order_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("orders/logs operation", e))?;
        }
    } else if payload.scheduled_date.is_some()
        || payload.scheduled_technician_id.is_some()
        || is_clearing_tech
        || is_clearing_date
    {
        sqlx::query(
            r#"
            UPDATE work_orders
            SET scheduled_date = CASE WHEN $3 THEN NULL ELSE COALESCE($1, scheduled_date) END,
                scheduled_technician_id = CASE WHEN $4 THEN NULL ELSE COALESCE($2, scheduled_technician_id) END,
                counts_toward_quota = CASE
                    WHEN $4 THEN CASE
                        WHEN warranty_audit_status IN ('CONFIRMADA', 'GARANTIA_OCULTA') THEN FALSE
                        ELSE TRUE
                    END
                    ELSE counts_toward_quota
                END,
                quota_exempt_reason = CASE
                    WHEN $4 THEN CASE
                        WHEN warranty_audit_status = 'CONFIRMADA' THEN COALESCE(quota_exempt_reason, 'GARANTIA_PROVEEDOR')
                        WHEN warranty_audit_status = 'GARANTIA_OCULTA' THEN COALESCE(quota_exempt_reason, 'GARANTIA_OCULTA_REINCIDENCIA')
                        ELSE NULL
                    END
                    ELSE quota_exempt_reason
                END,
                updated_at = CURRENT_TIMESTAMP
            WHERE id = $5
            "#,
        )
        .bind(payload.scheduled_date)
        .bind(payload.scheduled_technician_id)
        .bind(is_clearing_date)
        .bind(is_clearing_tech)
        .bind(order_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("orders/logs operation", e))?;
    }

    if let Some(prio) = payload.priority_level.filter(|p| (1..=4).contains(p)) {
        sqlx::query!(
            "UPDATE work_orders SET priority_level = $1, updated_at = CURRENT_TIMESTAMP WHERE id = $2",
            prio,
            order_id
        )
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("orders/logs operation", e))?;
    }

    let post_wo = sqlx::query!(
        r#"
        SELECT wo.scheduled_technician_id, wo.scheduled_date, wo.mct_status_id, ms.name AS "mct_name?"
        FROM work_orders wo
        LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
        WHERE wo.id = $1
        "#,
        order_id
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("orders/logs operation", e))?;

    let notes_opt = if final_notes.trim().is_empty() {
        None
    } else {
        Some(final_notes.as_str())
    };

    let mut used_dispatch_exception = false;
    if let (Some(prev), Some(post)) = (prev_wo, post_wo) {
        if let (Some(pt), Some(pd)) = (prev.scheduled_technician_id, prev.scheduled_date)
            && (post.scheduled_technician_id != Some(pt) || post.scheduled_date != Some(pd)) {
                if payload.was_in_route.unwrap_or(is_date_rescheduled) {
                    let outcome = if is_date_rescheduled && post.scheduled_technician_id == Some(pt) {
                        "RESCHEDULED"
                    } else {
                        "UNASSIGNED_ROUTE"
                    };
                    upsert_route_history(
                        &mut tx,
                        order_id,
                        RouteHistoryEntry {
                            technician_id: pt,
                            route_date: pd,
                            outcome,
                            mct_status_id: post.mct_status_id,
                            mct_label_snapshot: post.mct_name.as_deref(),
                            notes: notes_opt,
                            counts_toward_quota: None,
                            quota_exempt_reason: None,
                        },
                    )
                    .await?;
                } else {
                    remove_route_history(&mut tx, order_id, pt, pd).await?;
                    cleanup_empty_auto_daily_role(&mut tx, pt, pd).await?;
                }
            }
        if let (Some(nt), Some(nd)) = (post.scheduled_technician_id, post.scheduled_date) {
            let mut dispatched_quota: Option<(bool, Option<String>)> = None;
            if Some(nt) != prev.scheduled_technician_id || Some(nd) != prev.scheduled_date {
                let validation = validate_and_apply_dispatch_rules(
                    &mut tx,
                    nt,
                    nd,
                    DispatchRuleParams {
                        order_ids: &[order_id],
                        allow_exception: payload.allow_exception.unwrap_or(false),
                        exception_reason: trimmed_exception_reason.or(raw_notes_opt),
                        counts_toward_quota_override: payload.counts_toward_quota,
                        quota_exempt_reason: payload.quota_exempt_reason.as_deref(),
                    },
                )
                .await?;
                used_dispatch_exception = validation.used_exception;
                dispatched_quota = validation.per_order_quota.get(&order_id).cloned();
            }
            let effective_counts = dispatched_quota.as_ref().map(|x| x.0).or(payload.counts_toward_quota);
            let effective_reason = if let Some((c, r)) = &dispatched_quota {
                if !*c { r.clone() } else { None }
            } else {
                payload.quota_exempt_reason.as_deref().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
            };
            if let Some(c) = effective_counts {
                sqlx::query(
                    r#"
                    UPDATE work_orders
                    SET counts_toward_quota = $1,
                        quota_exempt_reason = $2,
                        warranty_audit_status = CASE
                            WHEN warranty_audit_status = 'SIN_REVISAR'
                             AND UPPER(TRIM(COALESCE(resolved_category, ''))) = 'GARANTIA_DE_SERVICIOS'
                            THEN CASE WHEN $1 THEN 'NO_APLICA' ELSE 'CONFIRMADA' END
                            ELSE warranty_audit_status
                        END,
                        updated_at = CURRENT_TIMESTAMP
                    WHERE id = $3
                    "#,
                )
                .bind(c)
                .bind(effective_reason.as_deref())
                .bind(order_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| crate::errors::db_err("orders/logs operation", e))?;
            }
            upsert_route_history(
                &mut tx,
                order_id,
                RouteHistoryEntry {
                    technician_id: nt,
                    route_date: nd,
                    outcome: "ASSIGNED",
                    mct_status_id: post.mct_status_id,
                    mct_label_snapshot: post.mct_name.as_deref(),
                    notes: notes_opt,
                    counts_toward_quota: effective_counts,
                    quota_exempt_reason: effective_reason.as_deref(),
                },
            )
            .await?;
        }
    }

    let effective_title = custom_title.unwrap_or(if used_dispatch_exception {
        "Asignación por Excepción MCT"
    } else {
        final_title
    });
    let effective_notes = if used_dispatch_exception {
        let exc_reason = trimmed_exception_reason.or(raw_notes_opt).unwrap_or("");
        if raw_notes.is_empty() {
            if exc_reason.is_empty() {
                final_notes.clone()
            } else {
                format!("[EXCEPCIÓN MCT: {}]", exc_reason)
            }
        } else if !exc_reason.is_empty() && !raw_notes.contains("[EXCEPCIÓN MCT:") {
            format!("{} • [EXCEPCIÓN MCT: {}]", raw_notes, exc_reason)
        } else {
            final_notes.clone()
        }
    } else {
        final_notes.clone()
    };

    let mut log = sqlx::query_as::<_, WorkOrderLog>(
        r#"
        INSERT INTO work_order_logs (work_order_id, user_id, action_type, title, notes)
        VALUES ($1, $2, 'GESTION_MCT', $3, $4)
        RETURNING id, work_order_id, user_id, action_type, title, notes, created_at
        "#,
    )
    .bind(order_id)
    .bind(auth_user.user_id)
    .bind(effective_title)
    .bind(&effective_notes)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("orders/logs operation", e))?;

    log.user_name = Some(auth_user.full_name.clone());
    log.user_username = Some(auth_user.username.clone());
    log.user_role_name = Some(auth_user.role_name.clone());

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("create_order_log commit", e))?;

    Ok(Json(log))
}
