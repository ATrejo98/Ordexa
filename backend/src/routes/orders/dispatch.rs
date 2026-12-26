use axum::{
    extract::{Path, State},
    http::StatusCode,
    Extension, Json,
};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

use crate::auth::{require_perm, AuthenticatedUser};

use crate::models::{
    BatchPriorityRequest, BatchScheduleRequest, BatchScheduleResponse, BatchUnassignRequest,
    BatchUnassignResponse, UpdateMctStatusRequest, UpdateOrderPriorityRequest, WorkOrder,
};
use super::queries::fetch_work_order_by_id;
use super::scope::*;

pub(super) struct RouteHistoryEntry<'a> {
    pub(super) technician_id: Uuid,
    pub(super) route_date: chrono::NaiveDate,
    pub(super) outcome: &'a str,
    pub(super) mct_status_id: Option<Uuid>,
    pub(super) mct_label_snapshot: Option<&'a str>,
    pub(super) notes: Option<&'a str>,
    pub(super) counts_toward_quota: Option<bool>,
    pub(super) quota_exempt_reason: Option<&'a str>,
}

pub(super) async fn upsert_route_history(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    work_order_id: Uuid,
    entry: RouteHistoryEntry<'_>,
) -> Result<(), (StatusCode, String)> {
    sqlx::query(
        r#"
        INSERT INTO technician_route_history (
            work_order_id, technician_id, route_date, outcome, mct_status_id, mct_label_snapshot,
            notes, is_valid, counts_toward_quota, quota_exempt_reason
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, TRUE, COALESCE($8, TRUE), $9)
        ON CONFLICT (work_order_id, technician_id, route_date) DO UPDATE SET
            outcome = EXCLUDED.outcome,
            mct_status_id = COALESCE(EXCLUDED.mct_status_id, technician_route_history.mct_status_id),
            mct_label_snapshot = COALESCE(EXCLUDED.mct_label_snapshot, technician_route_history.mct_label_snapshot),
            notes = COALESCE(EXCLUDED.notes, technician_route_history.notes),
            is_valid = TRUE,
            counts_toward_quota = COALESCE($8, technician_route_history.counts_toward_quota),
            quota_exempt_reason = CASE
                WHEN $8 IS NOT NULL AND $8 = FALSE THEN COALESCE($9, technician_route_history.quota_exempt_reason)
                WHEN $8 IS NOT NULL AND $8 = TRUE THEN NULL
                ELSE technician_route_history.quota_exempt_reason
            END,
            updated_at = CURRENT_TIMESTAMP
        "#,
    )
    .bind(work_order_id)
    .bind(entry.technician_id)
    .bind(entry.route_date)
    .bind(entry.outcome)
    .bind(entry.mct_status_id)
    .bind(entry.mct_label_snapshot)
    .bind(entry.notes)
    .bind(entry.counts_toward_quota)
    .bind(entry.quota_exempt_reason)
    .execute(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("upsert_route_history", e))?;
    Ok(())
}

pub(super) async fn remove_route_history(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    work_order_id: Uuid,
    technician_id: Uuid,
    route_date: chrono::NaiveDate,
) -> Result<(), (StatusCode, String)> {
    sqlx::query(
        "DELETE FROM technician_route_history WHERE work_order_id = $1 AND technician_id = $2 AND route_date = $3",
    )
    .bind(work_order_id)
    .bind(technician_id)
    .bind(route_date)
    .execute(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("remove_route_history", e))?;
    Ok(())
}

pub(super) async fn cleanup_empty_auto_daily_role(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    technician_id: Uuid,
    work_date: chrono::NaiveDate,
) -> Result<(), (StatusCode, String)> {
    let remaining: i64 = sqlx::query_scalar(
        r#"
        WITH rem AS (
            SELECT trh.work_order_id
            FROM technician_route_history trh
            WHERE trh.technician_id = $1
              AND trh.route_date = $2
              AND trh.is_valid = TRUE
            UNION
            SELECT wo.id AS work_order_id
            FROM work_orders wo
            WHERE wo.scheduled_technician_id = $1
              AND wo.scheduled_date = $2
              AND NOT wo.is_excluded_from_ense
        )
        SELECT COUNT(*) FROM rem
        "#,
    )
    .bind(technician_id)
    .bind(work_date)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("cleanup_empty_auto_daily_role check", e))?;

    if remaining == 0 {
        sqlx::query(
            r#"
            UPDATE technician_daily_assignments
            SET assigned_category_code = NULL,
                role_source = 'FREE',
                shortage_justified = FALSE,
                adjusted_quota = NULL,
                updated_at = CURRENT_TIMESTAMP
            WHERE technician_id = $1
              AND work_date = $2
              AND role_source = 'AUTO_FIRST_ORDER'
            "#,
        )
        .bind(technician_id)
        .bind(work_date)
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("cleanup_empty_auto_daily_role reset", e))?;
    }
    Ok(())
}

pub(super) struct DispatchValidationResult {
    pub(super) used_exception: bool,
    pub(super) per_order_quota: std::collections::HashMap<Uuid, (bool, Option<String>)>,
}

pub(super) struct DispatchRuleParams<'a> {
    pub(super) order_ids: &'a [Uuid],
    pub(super) allow_exception: bool,
    pub(super) exception_reason: Option<&'a str>,
    pub(super) counts_toward_quota_override: Option<bool>,
    pub(super) quota_exempt_reason: Option<&'a str>,
}

pub(super) async fn validate_and_apply_dispatch_rules(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    technician_id: Uuid,
    work_date: chrono::NaiveDate,
    params: DispatchRuleParams<'_>,
) -> Result<DispatchValidationResult, (StatusCode, String)> {
    let DispatchRuleParams {
        order_ids,
        allow_exception,
        exception_reason,
        counts_toward_quota_override,
        quota_exempt_reason,
    } = params;
    #[derive(sqlx::FromRow)]
    struct TechPolicyRow {
        full_name: String,
        is_active: bool,
        crew_role: String,
        contractor_id: Option<Uuid>,
        contractor_name: Option<String>,
        allow_mixed_categories: bool,
        allow_mct_exceptions: bool,
        default_daily_limit: Option<i32>,
        warranty_category_codes: Vec<String>,
    }

    let policy = sqlx::query_as::<_, TechPolicyRow>(
        r#"
        SELECT
            t.full_name,
            t.is_active,
            t.crew_role,
            t.contractor_id,
            c.name AS contractor_name,
            COALESCE(c.allow_mixed_categories, TRUE) AS allow_mixed_categories,
            COALESCE(c.allow_mct_exceptions, TRUE) AS allow_mct_exceptions,
            c.default_daily_limit,
            COALESCE(c.warranty_category_codes, '{}') AS warranty_category_codes
        FROM technicians t
        LEFT JOIN contractors c ON c.id = t.contractor_id
        WHERE t.id = $1
        FOR UPDATE OF t
        "#,
    )
    .bind(technician_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Técnico no encontrado".to_string()))?;

    if !policy.is_active {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("El técnico {} se encuentra inactivo y no puede recibir asignaciones.", policy.full_name),
        ));
    }
    if policy.crew_role != "LIDER" {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "El técnico {} está registrado como Auxiliar y no puede recibir órdenes de trabajo.",
                policy.full_name
            ),
        ));
    }

    let contractor_label = policy
        .contractor_name
        .as_deref()
        .unwrap_or("la empresa del técnico");

    let limit_rows: Vec<(String, i32)> = if let Some(cid) = policy.contractor_id {
        sqlx::query_as(
            "SELECT UPPER(TRIM(category_code)), daily_max_orders FROM contractor_category_limits WHERE contractor_id = $1",
        )
        .bind(cid)
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    } else {
        Vec::new()
    };
    let limits_map: std::collections::HashMap<String, i32> = limit_rows.into_iter().collect();

    let quota_groups: Vec<crate::models::ContractorQuotaGroup> = if let Some(cid) = policy.contractor_id {
        sqlx::query_as(
            r#"
            SELECT id, contractor_id, code, name, daily_max_orders, category_codes, is_catch_all, sort_order
            FROM contractor_quota_groups
            WHERE contractor_id = $1
            ORDER BY sort_order ASC, name ASC
            "#,
        )
        .bind(cid)
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    } else {
        Vec::new()
    };

    let subcat_rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT UPPER(TRIM(code)), name FROM operation_subcategories",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let cat_names: std::collections::HashMap<String, String> = subcat_rows.into_iter().collect();

    let warranty_set: std::collections::HashSet<String> = policy
        .warranty_category_codes
        .iter()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .collect();

    let incoming_rows: Vec<(Uuid, String, String, Option<String>)> = sqlx::query_as(
        r#"
        SELECT
            wo.id,
            UPPER(TRIM(COALESCE(NULLIF(TRIM(otc.operation_category), ''), 'SIN_CATEGORIA'))) AS cat,
            UPPER(TRIM(COALESCE(wo.warranty_audit_status, 'SIN_REVISAR'))) AS audit_status,
            wo.quota_exempt_reason
        FROM work_orders wo
        LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.name)) = UPPER(TRIM(wo.order_type))
        WHERE wo.id = ANY($1)
        "#,
    )
    .bind(order_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let mut per_order_quota: std::collections::HashMap<Uuid, (bool, Option<String>)> = std::collections::HashMap::new();
    let mut incoming_by_bucket: std::collections::HashMap<String, i64> = std::collections::HashMap::new();

    let resolve_bucket = |cat: &str| -> String {
        if !quota_groups.is_empty()
            && let Some(g) = crate::routes::companies::resolve_quota_group_for_category(cat, &quota_groups) {
                return g.code.trim().to_uppercase();
            }
        cat.to_string()
    };

    let bucket_label = |code: &str| -> String {
        if !quota_groups.is_empty()
            && let Some(g) = quota_groups.iter().find(|g| g.code.trim().to_uppercase() == code) {
                return g.name.clone();
            }
        cat_names.get(code).cloned().unwrap_or_else(|| code.to_string())
    };

    let bucket_limit = |code: &str| -> Option<i32> {
        if !quota_groups.is_empty()
            && let Some(g) = quota_groups.iter().find(|g| g.code.trim().to_uppercase() == code) {
                return Some(g.daily_max_orders);
            }
        limits_map.get(code).copied().or(policy.default_daily_limit)
    };

    let default_exempt_reason = quota_exempt_reason
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| Some("GARANTIA_PROVEEDOR".to_string()));

    for (oid, cat, audit_status, existing_reason) in &incoming_rows {
        let is_warranty_cat = warranty_set.contains(cat);
        let (counts, exempt_reason) = match audit_status.as_str() {
            "CONFIRMADA" | "GARANTIA_OCULTA" => {
                if counts_toward_quota_override == Some(true) {
                    (true, None)
                } else {
                    let fallback_r = if audit_status == "GARANTIA_OCULTA" {
                        Some("GARANTIA_OCULTA_REINCIDENCIA".to_string())
                    } else {
                        default_exempt_reason.clone()
                    };
                    (false, existing_reason.clone().or(fallback_r))
                }
            }
            "NO_APLICA" => {
                if counts_toward_quota_override == Some(false) {
                    (false, default_exempt_reason.clone())
                } else {
                    (true, None)
                }
            }
            _ => {
                if is_warranty_cat {
                    let c = counts_toward_quota_override.unwrap_or(false);
                    (c, if c { None } else { default_exempt_reason.clone() })
                } else {
                    (true, None)
                }
            }
        };
        if counts {
            let bucket = resolve_bucket(cat);
            *incoming_by_bucket.entry(bucket).or_insert(0) += 1;
            per_order_quota.insert(*oid, (true, None));
        } else {
            per_order_quota.insert(*oid, (false, exempt_reason));
        }
    }

    let existing_rows: Vec<(String, i64)> = sqlx::query_as(
        r#"
        WITH day_orders AS (
            SELECT
                trh.work_order_id,
                COALESCE(trh.counts_toward_quota, TRUE) AS counts_toward_quota
            FROM technician_route_history trh
            JOIN work_orders wo ON wo.id = trh.work_order_id
            WHERE trh.technician_id = $1
              AND trh.route_date = $2
              AND trh.is_valid = TRUE
              AND NOT wo.is_excluded_from_ense
              AND NOT (trh.work_order_id = ANY($3))
            UNION ALL
            SELECT
                wo.id AS work_order_id,
                COALESCE(wo.counts_toward_quota, TRUE) AS counts_toward_quota
            FROM work_orders wo
            WHERE wo.scheduled_technician_id = $1
              AND wo.scheduled_date = $2
              AND NOT wo.is_excluded_from_ense
              AND NOT (wo.id = ANY($3))
              AND NOT EXISTS (
                  SELECT 1 FROM technician_route_history trh2
                  WHERE trh2.work_order_id = wo.id
                    AND trh2.technician_id = wo.scheduled_technician_id
                    AND trh2.route_date = wo.scheduled_date
              )
        )
        SELECT
            UPPER(TRIM(COALESCE(NULLIF(TRIM(otc.operation_category), ''), 'SIN_CATEGORIA'))) AS cat,
            COUNT(*)::bigint AS cnt
        FROM day_orders d
        JOIN work_orders wo ON wo.id = d.work_order_id
        LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.name)) = UPPER(TRIM(wo.order_type))
        WHERE d.counts_toward_quota = TRUE
        GROUP BY 1
        "#,
    )
    .bind(technician_id)
    .bind(work_date)
    .bind(order_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let mut existing_by_bucket: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
    for (cat, cnt) in existing_rows {
        let b = resolve_bucket(&cat);
        *existing_by_bucket.entry(b).or_insert(0) += cnt;
    }

    let explicit_role_raw: Option<String> = sqlx::query_scalar::<_, Option<String>>(
        "SELECT assigned_category_code FROM technician_daily_assignments WHERE technician_id = $1 AND work_date = $2",
    )
    .bind(technician_id)
    .bind(work_date)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .flatten()
    .map(|s| s.trim().to_uppercase())
    .filter(|s| !s.is_empty());

    let explicit_role = explicit_role_raw.map(|r| {
        if !quota_groups.is_empty() && !quota_groups.iter().any(|g| g.code.trim().to_uppercase() == r) {
            resolve_bucket(&r)
        } else {
            r
        }
    });

    let existing_known_buckets: Vec<String> = existing_by_bucket
        .keys()
        .filter(|c| c.as_str() != "SIN_CATEGORIA")
        .cloned()
        .collect();
    let incoming_known_buckets: Vec<String> = incoming_by_bucket
        .keys()
        .filter(|c| c.as_str() != "SIN_CATEGORIA")
        .cloned()
        .collect();

    let active_role = explicit_role.clone().or_else(|| {
        if !policy.allow_mixed_categories && existing_known_buckets.len() == 1 {
            Some(existing_known_buckets[0].clone())
        } else {
            None
        }
    });

    let mut violations: Vec<String> = Vec::new();

    if !policy.allow_mixed_categories && !incoming_known_buckets.is_empty() {
        if incoming_known_buckets.len() > 1 {
            let names: Vec<String> = incoming_known_buckets.iter().map(|c| bucket_label(c)).collect();
            violations.push(format!(
                "No se permite mixtear grupos/tipos incompatibles en el mismo lote/día bajo {} ({}).",
                contractor_label,
                names.join(" + ")
            ));
        }
        if let Some(ref role) = active_role {
            for inc in &incoming_known_buckets {
                if inc != role {
                    violations.push(format!(
                        "{} tiene turno de «{}» el {} bajo {} (no se permite mixtear con «{}»).",
                        policy.full_name,
                        bucket_label(role),
                        work_date,
                        contractor_label,
                        bucket_label(inc)
                    ));
                }
            }
        }
    }

    let mut all_buckets: std::collections::HashSet<String> = existing_by_bucket.keys().cloned().collect();
    all_buckets.extend(incoming_by_bucket.keys().cloned());

    let mut total_after_all: i64 = 0;
    for b in &all_buckets {
        let ex = *existing_by_bucket.get(b).unwrap_or(&0);
        let inc = *incoming_by_bucket.get(b).unwrap_or(&0);
        let tot = ex + inc;
        total_after_all += tot;

        if inc > 0
            && let Some(limit) = bucket_limit(b)
                && tot > limit as i64 {
                    violations.push(format!(
                        "Tope diario de «{}» excedido para {} el {}: quedaría con {}/{} órdenes.",
                        bucket_label(b),
                        policy.full_name,
                        work_date,
                        tot,
                        limit
                    ));
                }
    }

    let used_exception = !violations.is_empty();
    if used_exception {
        let joined = violations.join(" ");
        if !policy.allow_mct_exceptions {
            return Err((
                StatusCode::BAD_REQUEST,
                format!(
                    "[BLOQUEO_ESTRICTO] {} ({} no admite excepciones MCT).",
                    joined, contractor_label
                ),
            ));
        }
        if !allow_exception {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("[REQUIERE_EXCEPCION_MCT] {}", joined),
            ));
        }
        let reason_clean = exception_reason.map(|s| s.trim()).unwrap_or("");
        if reason_clean.is_empty() {
            return Err((
                StatusCode::BAD_REQUEST,
                "Debes indicar el motivo obligatorio para autorizar la Excepción MCT.".to_string(),
            ));
        }
    }

    let target_role = active_role.or_else(|| {
        if incoming_known_buckets.len() == 1 {
            Some(incoming_known_buckets[0].clone())
        } else {
            None
        }
    });

    if let Some(ref role_code) = target_role {
        if explicit_role.is_none() && !incoming_known_buckets.is_empty() {
            sqlx::query(
                r#"
                INSERT INTO technician_daily_assignments (technician_id, work_date, assigned_category_code, role_source)
                VALUES ($1, $2, $3, 'AUTO_FIRST_ORDER')
                ON CONFLICT (technician_id, work_date)
                DO UPDATE SET
                    assigned_category_code = COALESCE(NULLIF(TRIM(technician_daily_assignments.assigned_category_code), ''), EXCLUDED.assigned_category_code),
                    role_source = CASE
                        WHEN technician_daily_assignments.assigned_category_code IS NULL OR TRIM(technician_daily_assignments.assigned_category_code) = ''
                        THEN 'AUTO_FIRST_ORDER'
                        ELSE technician_daily_assignments.role_source
                    END,
                    updated_at = CURRENT_TIMESTAMP
                "#,
            )
            .bind(technician_id)
            .bind(work_date)
            .bind(role_code)
            .execute(&mut **tx)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Error fijando turno automático diario: {}", e)))?;
        }

        if let Some(role_limit) = bucket_limit(role_code)
            && total_after_all >= role_limit as i64 {
                sqlx::query(
                    r#"
                    UPDATE technician_daily_assignments
                    SET shortage_justified = FALSE,
                        adjusted_quota = NULL,
                        updated_at = CURRENT_TIMESTAMP
                    WHERE technician_id = $1 AND work_date = $2
                    "#,
                )
                .bind(technician_id)
                .bind(work_date)
                .execute(&mut **tx)
                .await
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
            }
    }

    Ok(DispatchValidationResult {
        used_exception,
        per_order_quota,
    })
}

pub async fn batch_schedule_orders(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<BatchScheduleRequest>,
) -> Result<Json<BatchScheduleResponse>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_orders",
        "Tu nivel de acceso es de solo lectura y no permite programar órdenes.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    if payload.order_ids.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Debes seleccionar al menos una orden para programar".to_string()));
    }

    ensure_orders_in_user_scope(pool.as_ref(), &auth_user, &payload.order_ids).await?;

    let notes = payload.notes.trim();
    if notes.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "La nota de programación es obligatoria para justificar la asignación".to_string(),
        ));
    }

    let tech_row = sqlx::query_as::<_, (Uuid, String, Option<Uuid>, String)>(
        "SELECT id, full_name, base_id, crew_role FROM technicians WHERE id = $1 AND is_active = TRUE",
    )
    .bind(payload.scheduled_technician_id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Técnico seleccionado no encontrado o inactivo".to_string()))?;

    let tech_full_name = tech_row.1;
    let tech_base_id = tech_row.2;

    if tech_row.3 != "LIDER" {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "El técnico '{}' está registrado como Auxiliar y no puede recibir programación de órdenes.",
                tech_full_name
            ),
        ));
    }

    if !auth_user.can_access_base(tech_base_id) {
        return Err((
            StatusCode::FORBIDDEN,
            "No puedes asignar órdenes a un técnico de una base fuera de tu alcance.".to_string(),
        ));
    }
    if tech_base_id.is_none() {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "El técnico '{}' está desvinculado de toda base operativa. Asígnale una base en Catálogos antes de programarlo.",
                tech_full_name
            ),
        ));
    }

    // Validar que la fecha programada no sea anterior a la fecha detectada por el sistema para ninguna orden
    let invalid_order = sqlx::query!(
        r#"
        SELECT internal_number, customer_code, 
               COALESCE(origin_registered_at::date, created_at::date) as detected_date
        FROM work_orders
        WHERE id = ANY($1) 
          AND COALESCE(origin_registered_at::date, created_at::date) > $2
        LIMIT 1
        "#,
        &payload.order_ids,
        payload.scheduled_date
    )
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    if let Some(inv) = invalid_order {
        let det_str = inv.detected_date.map(|d| d.to_string()).unwrap_or_else(|| "desconocida".to_string());
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "La fecha de programación ({}) no puede ser anterior a la fecha en que el sistema detectó la orden #{} ({}).",
                payload.scheduled_date, inv.internal_number, det_str
            ),
        ));
    }

    let programada_status_row: Option<(Uuid, String)> = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT id, name FROM mct_tracking_statuses WHERE code = 'PROGRAMADA' LIMIT 1",
    )
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let programada_status_id = programada_status_row.as_ref().map(|r| r.0);
    let programada_status_name = programada_status_row.as_ref().map(|r| r.1.clone());

    let mut tx = pool.begin().await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Error al iniciar transacción: {}", e),
        )
    })?;

    let expected_list = require_expected_versions_map(&payload.order_ids, payload.expected_versions.as_ref())?;
    assert_orders_optimistic_versions(&mut tx, &expected_list).await?;

    let validation = validate_and_apply_dispatch_rules(
        &mut tx,
        payload.scheduled_technician_id,
        payload.scheduled_date,
        DispatchRuleParams {
            order_ids: &payload.order_ids,
            allow_exception: payload.allow_exception.unwrap_or(false),
            exception_reason: payload.exception_reason.as_deref(),
            counts_toward_quota_override: payload.counts_toward_quota,
            quota_exempt_reason: payload.quota_exempt_reason.as_deref(),
        },
    )
    .await?;

    let effective_notes = if validation.used_exception {
        let reason = payload.exception_reason.as_deref().unwrap_or("").trim();
        format!("{} [EXCEPCIÓN MCT: {}]", notes, reason)
    } else {
        notes.to_string()
    };

    let updated_count = payload.order_ids.len();
    let requested_priority = payload.priority_level.filter(|p| (1..=4).contains(p));

    for order_id in &payload.order_ids {
        let (order_counts_quota, order_exempt_reason) = validation
            .per_order_quota
            .get(order_id)
            .cloned()
            .unwrap_or((true, None));

        sqlx::query(
            r#"
            UPDATE work_orders
            SET scheduled_date = $1,
                scheduled_technician_id = $2,
                mct_status_id = $3,
                counts_toward_quota = $4,
                quota_exempt_reason = $5,
                warranty_audit_status = CASE
                    WHEN warranty_audit_status = 'SIN_REVISAR'
                     AND UPPER(TRIM(COALESCE(resolved_category, ''))) = 'GARANTIA_DE_SERVICIOS'
                    THEN CASE WHEN $4 THEN 'NO_APLICA' ELSE 'CONFIRMADA' END
                    ELSE warranty_audit_status
                END,
                priority_level = COALESCE($6, priority_level),
                updated_at = CURRENT_TIMESTAMP
            WHERE id = $7
            "#,
        )
        .bind(payload.scheduled_date)
        .bind(payload.scheduled_technician_id)
        .bind(programada_status_id)
        .bind(order_counts_quota)
        .bind(order_exempt_reason.as_deref())
        .bind(requested_priority)
        .bind(order_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

        upsert_route_history(
            &mut tx,
            *order_id,
            RouteHistoryEntry {
                technician_id: payload.scheduled_technician_id,
                route_date: payload.scheduled_date,
                outcome: "ASSIGNED",
                mct_status_id: programada_status_id,
                mct_label_snapshot: programada_status_name.as_deref(),
                notes: Some(effective_notes.as_str()),
                counts_toward_quota: Some(order_counts_quota),
                quota_exempt_reason: order_exempt_reason.as_deref(),
            },
        )
        .await?;

        sqlx::query!(
            r#"
            INSERT INTO work_order_logs (work_order_id, user_id, action_type, title, notes)
            VALUES ($1, $2, 'PROGRAMACION', $3, $4)
            "#,
            order_id,
            auth_user.user_id,
            if validation.used_exception {
                format!("Programado por Excepción MCT a {} para {}", tech_full_name, payload.scheduled_date)
            } else {
                format!("Programado a técnico: {} para {}", tech_full_name, payload.scheduled_date)
            },
            effective_notes
        )
        .execute(&mut *tx)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }

    tx.commit().await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Error al confirmar asignación masiva: {}", e),
        )
    })?;

    Ok(Json(BatchScheduleResponse {
        updated_count,
        technician_name: tech_full_name,
        scheduled_date: payload.scheduled_date,
    }))
}

pub async fn batch_unassign_orders(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<BatchUnassignRequest>,
) -> Result<Json<BatchUnassignResponse>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_orders",
        "Tu nivel de acceso es de solo lectura y no permite desasignar órdenes.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    if payload.order_ids.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Debes seleccionar al menos una orden para desasignar".to_string()));
    }

    ensure_orders_in_user_scope(pool.as_ref(), &auth_user, &payload.order_ids).await?;

    let por_programar_status_id: Option<Uuid> = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM mct_tracking_statuses WHERE code = 'POR_PROGRAMAR' LIMIT 1",
    )
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let was_in_route = payload.was_in_route.unwrap_or(false);
    let chosen_label: Option<(Uuid, String)> = if let Some(ms_id) = payload.mct_status_id {
        sqlx::query_as::<_, (Uuid, String)>(
            "SELECT id, name FROM mct_tracking_statuses WHERE id = $1 LIMIT 1",
        )
        .bind(ms_id)
        .fetch_optional(pool.as_ref())
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    } else {
        None
    };

    let target_order_mct_id = if was_in_route && chosen_label.is_some() {
        chosen_label.as_ref().map(|r| r.0)
    } else {
        por_programar_status_id
    };

    let mut tx = pool.begin().await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Error al iniciar transacción: {}", e),
        )
    })?;

    let expected_list = require_expected_versions_map(&payload.order_ids, payload.expected_versions.as_ref())?;
    assert_orders_optimistic_versions(&mut tx, &expected_list).await?;

    let default_note = if was_in_route {
        if let Some((_, ref lbl)) = chosen_label {
            format!("Retiro de técnico tras visita en ruta ({})", lbl)
        } else {
            "Retiro de técnico tras gestión en ruta sin cierre".to_string()
        }
    } else {
        "Retiro administrativo de técnico (no salió a ruta)".to_string()
    };
    let note_text = payload
        .notes
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(&default_note);

    let mut touched_pairs: std::collections::HashSet<(Uuid, chrono::NaiveDate)> = std::collections::HashSet::new();

    for order_id in &payload.order_ids {
        let cur_row = sqlx::query!(
            "SELECT scheduled_technician_id, scheduled_date FROM work_orders WHERE id = $1",
            order_id
        )
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

        if let Some(cur) = cur_row
            && let (Some(prev_tech), Some(prev_date)) = (cur.scheduled_technician_id, cur.scheduled_date) {
                if was_in_route {
                    upsert_route_history(
                        &mut tx,
                        *order_id,
                        RouteHistoryEntry {
                            technician_id: prev_tech,
                            route_date: prev_date,
                            outcome: "UNASSIGNED_ROUTE",
                            mct_status_id: chosen_label.as_ref().map(|r| r.0),
                            mct_label_snapshot: chosen_label.as_ref().map(|r| r.1.as_str()),
                            notes: Some(note_text),
                            counts_toward_quota: None,
                            quota_exempt_reason: None,
                        },
                    )
                    .await?;
                } else {
                    remove_route_history(&mut tx, *order_id, prev_tech, prev_date).await?;
                    touched_pairs.insert((prev_tech, prev_date));
                }
            }

        sqlx::query(
            r#"
            UPDATE work_orders
            SET scheduled_date = NULL,
                scheduled_technician_id = NULL,
                mct_status_id = $1,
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
        .bind(target_order_mct_id)
        .bind(order_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

        sqlx::query!(
            r#"
            INSERT INTO work_order_logs (work_order_id, user_id, action_type, title, notes)
            VALUES ($1, $2, 'DESASIGNACION_MASIVA', $3, $4)
            "#,
            order_id,
            auth_user.user_id,
            if was_in_route {
                "Retiro masivo (Sí anduvo en ruta)"
            } else {
                "Retiro masivo administrativo (No anduvo en ruta)"
            },
            note_text
        )
        .execute(&mut *tx)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }

    for (pt, pd) in touched_pairs {
        cleanup_empty_auto_daily_role(&mut tx, pt, pd).await?;
    }

    tx.commit().await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Error al confirmar desasignación masiva: {}", e),
        )
    })?;

    Ok(Json(BatchUnassignResponse {
        updated_count: payload.order_ids.len(),
    }))
}

pub async fn update_order_mct_status(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(order_id): Path<Uuid>,
    Json(payload): Json<UpdateMctStatusRequest>,
) -> Result<Json<WorkOrder>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_orders",
        "Tu nivel de acceso es de solo lectura y no permite modificar asignación ni situación MCT.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    ensure_orders_in_user_scope(pool.as_ref(), &auth_user, &[order_id]).await?;

    if let Some(tid) = payload.scheduled_technician_id {
        let tech_row = sqlx::query_as::<_, (Option<Uuid>, bool, String, String)>(
            "SELECT base_id, is_active, full_name, crew_role FROM technicians WHERE id = $1",
        )
        .bind(tid)
        .fetch_optional(pool.as_ref())
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Técnico no encontrado.".to_string()))?;
        if !tech_row.1 {
            return Err((
                StatusCode::BAD_REQUEST,
                "El técnico seleccionado se encuentra inactivo.".to_string(),
            ));
        }
        if tech_row.3 != "LIDER" {
            return Err((
                StatusCode::BAD_REQUEST,
                format!(
                    "El técnico '{}' está registrado como Auxiliar y no puede recibir programación de órdenes.",
                    tech_row.2
                ),
            ));
        }
        if !auth_user.can_access_base(tech_row.0) {
            return Err((
                StatusCode::FORBIDDEN,
                "No puedes asignar un técnico de una base fuera de tu alcance.".to_string(),
            ));
        }
        if tech_row.0.is_none() {
            return Err((
                StatusCode::BAD_REQUEST,
                format!(
                    "El técnico '{}' está desvinculado de toda base operativa. Asígnale una base en Catálogos antes de asignarle órdenes.",
                    tech_row.2
                ),
            ));
        }
    }

    let notes = payload.notes.as_deref().unwrap_or("").trim();
    if notes.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Debes escribir una nota explicando el motivo del cambio de situación.".to_string(),
        ));
    }

    let status_opt = if payload.mct_status_code.trim().is_empty() {
        None
    } else {
        sqlx::query_as::<_, crate::models::MctTrackingStatus>(
            "SELECT id, code, name, color_hex, is_final, sort_order, target_tab, created_at FROM mct_tracking_statuses WHERE code = $1",
        )
        .bind(&payload.mct_status_code)
        .fetch_optional(pool.as_ref())
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    };

    let is_unassigning = payload.clear_technician.unwrap_or(false) 
        || (payload.scheduled_technician_id.is_none() && payload.mct_status_code == "POR_PROGRAMAR");

    let is_clearing_date = payload.clear_date.unwrap_or(false)
        || (is_unassigning && payload.scheduled_date.is_none());

    let has_scheduling_action = is_unassigning
        || is_clearing_date
        || payload.scheduled_date.is_some()
        || payload.scheduled_technician_id.is_some();

    if status_opt.is_none() && !has_scheduling_action {
        return Err((StatusCode::NOT_FOUND, "Situación MCT no encontrada".to_string()));
    }

    let status_id_opt: Option<Uuid> = status_opt.as_ref().map(|s| s.id);
    let route_label_row: Option<(Uuid, String)> = if let Some(rid) = payload.route_mct_status_id {
        sqlx::query_as::<_, (Uuid, String)>(
            "SELECT id, name FROM mct_tracking_statuses WHERE id = $1 LIMIT 1",
        )
        .bind(rid)
        .fetch_optional(pool.as_ref())
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    } else {
        status_opt.as_ref().map(|s| (s.id, s.name.clone()))
    };
    let route_label_id = route_label_row.as_ref().map(|r| r.0);
    let route_label_name = route_label_row.as_ref().map(|r| r.1.clone());

    if !is_unassigning
        && let Some(sched_date) = payload.scheduled_date {
            let order_info = sqlx::query!(
                r#"
                SELECT internal_number, COALESCE(origin_registered_at::date, created_at::date) as detected_date
                FROM work_orders
                WHERE id = $1
                "#,
                order_id
            )
            .fetch_optional(pool.as_ref())
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

            if let Some(ord) = order_info
                && let Some(det_date) = ord.detected_date
                    && sched_date < det_date {
                        return Err((
                            StatusCode::BAD_REQUEST,
                            format!(
                                "La fecha de programación ({}) no puede ser anterior a la fecha en que el sistema detectó la orden ({}).",
                                sched_date, det_date
                            ),
                        ));
                    }
        }

    let mut tx = pool.begin().await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Error iniciando transacción: {}", e),
        )
    })?;

    let exp_ver = require_expected_version(payload.expected_version)?;
    assert_orders_optimistic_versions(&mut tx, &[(order_id, exp_ver)]).await?;

    let prev_state = sqlx::query!(
        "SELECT scheduled_technician_id, scheduled_date, mct_status_id FROM work_orders WHERE id = $1",
        order_id
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let was_in_route = payload.was_in_route.unwrap_or(false);
    let is_reschedule = payload.is_reschedule.unwrap_or(false) || payload.mct_status_code == "REPROGRAMADA";
    let mut used_dispatch_exception = false;

    if is_unassigning {
        if let Some(ref prev) = prev_state
            && let (Some(pt), Some(pd)) = (prev.scheduled_technician_id, prev.scheduled_date) {
                if was_in_route {
                    let lbl_id = payload.route_mct_status_id.or_else(|| {
                        if payload.mct_status_code != "POR_PROGRAMAR" { status_id_opt } else { None }
                    });
                    let lbl_name = if payload.route_mct_status_id.is_some() {
                        route_label_name.as_deref()
                    } else if payload.mct_status_code != "POR_PROGRAMAR" {
                        status_opt.as_ref().map(|s| s.name.as_str())
                    } else {
                        None
                    };
                    upsert_route_history(
                        &mut tx,
                        order_id,
                        RouteHistoryEntry {
                            technician_id: pt,
                            route_date: pd,
                            outcome: "UNASSIGNED_ROUTE",
                            mct_status_id: lbl_id,
                            mct_label_snapshot: lbl_name,
                            notes: Some(notes),
                            counts_toward_quota: None,
                            quota_exempt_reason: None,
                        },
                    )
                    .await?;
                } else {
                    remove_route_history(&mut tx, order_id, pt, pd).await?;
                }
            }

        let target_mct_id = if was_in_route && payload.route_mct_status_id.is_some() {
            payload.route_mct_status_id
        } else {
            status_id_opt
        };

        if is_clearing_date {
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
            .bind(target_mct_id)
            .bind(order_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        } else {
            sqlx::query(
                r#"
                UPDATE work_orders
                SET mct_status_id = $1,
                    scheduled_date = COALESCE($2, scheduled_date),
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
                WHERE id = $3
                "#,
            )
            .bind(target_mct_id)
            .bind(payload.scheduled_date)
            .bind(order_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        }

        if !was_in_route
            && let Some(ref prev) = prev_state
                && let (Some(pt), Some(pd)) = (prev.scheduled_technician_id, prev.scheduled_date) {
                    cleanup_empty_auto_daily_role(&mut tx, pt, pd).await?;
                }
    } else {
        let new_tech_id = payload
            .scheduled_technician_id
            .or_else(|| prev_state.as_ref().and_then(|p| p.scheduled_technician_id));
        let new_date = payload
            .scheduled_date
            .or_else(|| prev_state.as_ref().and_then(|p| p.scheduled_date));

        let mut dispatched_quota: Option<(bool, Option<String>)> = None;
        if let (Some(nt), Some(nd)) = (new_tech_id, new_date) {
            let prev_tech = prev_state.as_ref().and_then(|p| p.scheduled_technician_id);
            let prev_date = prev_state.as_ref().and_then(|p| p.scheduled_date);
            if Some(nt) != prev_tech || Some(nd) != prev_date {
                let validation = validate_and_apply_dispatch_rules(
                    &mut tx,
                    nt,
                    nd,
                    DispatchRuleParams {
                        order_ids: &[order_id],
                        allow_exception: payload.allow_exception.unwrap_or(false),
                        exception_reason: payload.exception_reason.as_deref(),
                        counts_toward_quota_override: payload.counts_toward_quota,
                        quota_exempt_reason: payload.quota_exempt_reason.as_deref(),
                    },
                )
                .await?;
                used_dispatch_exception = validation.used_exception;
                dispatched_quota = validation.per_order_quota.get(&order_id).cloned();
            }
        }

        if let Some(ref prev) = prev_state
            && let (Some(pt), Some(pd)) = (prev.scheduled_technician_id, prev.scheduled_date)
                && (new_tech_id != Some(pt) || new_date != Some(pd)) {
                    if was_in_route {
                        let outcome = if is_reschedule { "RESCHEDULED" } else { "UNASSIGNED_ROUTE" };
                        let fallback_snap = if is_reschedule { Some("Reprogramada") } else { None };
                        let snap = route_label_name.as_deref().or(fallback_snap);
                        upsert_route_history(
                            &mut tx,
                            order_id,
                            RouteHistoryEntry {
                                technician_id: pt,
                                route_date: pd,
                                outcome,
                                mct_status_id: route_label_id,
                                mct_label_snapshot: snap,
                                notes: Some(notes),
                                counts_toward_quota: None,
                                quota_exempt_reason: None,
                            },
                        )
                        .await?;
                    } else {
                        remove_route_history(&mut tx, order_id, pt, pd).await?;
                    }
                }

        let quota_override: Option<bool> = dispatched_quota
            .as_ref()
            .map(|x| x.0)
            .or(payload.counts_toward_quota);
        let exempt_override: Option<String> = if let Some((c, r)) = &dispatched_quota {
            if !*c {
                r.clone()
            } else {
                None
            }
        } else {
            payload
                .quota_exempt_reason
                .as_deref()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };

        let target_mct_id = payload.route_mct_status_id.or(status_id_opt);
        if payload.mct_status_code == "PROGRAMADA" && target_mct_id.is_none() {
            sqlx::query(
                r#"
                UPDATE work_orders
                SET mct_status_id = NULL,
                    scheduled_date = COALESCE($1, scheduled_date),
                    scheduled_technician_id = COALESCE($2, scheduled_technician_id),
                    counts_toward_quota = COALESCE($3::boolean, counts_toward_quota),
                    quota_exempt_reason = CASE
                        WHEN $3::boolean IS FALSE THEN $4
                        WHEN $3::boolean IS TRUE THEN NULL
                        ELSE quota_exempt_reason
                    END,
                    warranty_audit_status = CASE
                        WHEN $3::boolean IS NOT NULL
                         AND warranty_audit_status = 'SIN_REVISAR'
                         AND UPPER(TRIM(COALESCE(resolved_category, ''))) = 'GARANTIA_DE_SERVICIOS'
                        THEN CASE WHEN $3::boolean THEN 'NO_APLICA' ELSE 'CONFIRMADA' END
                        ELSE warranty_audit_status
                    END,
                    updated_at = CURRENT_TIMESTAMP
                WHERE id = $5
                "#,
            )
            .bind(payload.scheduled_date)
            .bind(payload.scheduled_technician_id)
            .bind(quota_override)
            .bind(exempt_override.as_deref())
            .bind(order_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        } else {
            sqlx::query(
                r#"
                UPDATE work_orders
                SET mct_status_id = COALESCE($1, mct_status_id),
                    scheduled_date = COALESCE($2, scheduled_date),
                    scheduled_technician_id = COALESCE($3, scheduled_technician_id),
                    counts_toward_quota = COALESCE($4::boolean, counts_toward_quota),
                    quota_exempt_reason = CASE
                        WHEN $4::boolean IS FALSE THEN $5
                        WHEN $4::boolean IS TRUE THEN NULL
                        ELSE quota_exempt_reason
                    END,
                    warranty_audit_status = CASE
                        WHEN $4::boolean IS NOT NULL
                         AND warranty_audit_status = 'SIN_REVISAR'
                         AND UPPER(TRIM(COALESCE(resolved_category, ''))) = 'GARANTIA_DE_SERVICIOS'
                        THEN CASE WHEN $4::boolean THEN 'NO_APLICA' ELSE 'CONFIRMADA' END
                        ELSE warranty_audit_status
                    END,
                    updated_at = CURRENT_TIMESTAMP
                WHERE id = $6
                "#,
            )
            .bind(target_mct_id)
            .bind(payload.scheduled_date)
            .bind(payload.scheduled_technician_id)
            .bind(quota_override)
            .bind(exempt_override.as_deref())
            .bind(order_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        }

        if !was_in_route
            && let Some(ref prev) = prev_state
                && let (Some(pt), Some(pd)) = (prev.scheduled_technician_id, prev.scheduled_date)
                    && (new_tech_id != Some(pt) || new_date != Some(pd)) {
                        cleanup_empty_auto_daily_role(&mut tx, pt, pd).await?;
                    }

        if let (Some(nt), Some(nd)) = (new_tech_id, new_date) {
            upsert_route_history(
                &mut tx,
                order_id,
                RouteHistoryEntry {
                    technician_id: nt,
                    route_date: nd,
                    outcome: "ASSIGNED",
                    mct_status_id: target_mct_id,
                    mct_label_snapshot: route_label_name.as_deref(),
                    notes: Some(notes),
                    counts_toward_quota: quota_override,
                    quota_exempt_reason: exempt_override.as_deref(),
                },
            )
            .await?;
        }
    }

    let log_title = if is_unassigning && was_in_route {
        if let Some(ref lbl) = route_label_name {
            if payload.route_mct_status_id.is_some() || payload.mct_status_code != "POR_PROGRAMAR" {
                format!("Retiro de técnico (Sí anduvo en ruta: {})", lbl)
            } else {
                "Retiro de técnico (Sí anduvo en ruta)".to_string()
            }
        } else {
            "Retiro de técnico (Sí anduvo en ruta)".to_string()
        }
    } else if is_unassigning {
        "Retiro de técnico (No salió a ruta / Corrección)".to_string()
    } else if used_dispatch_exception {
        "Asignación por Excepción MCT".to_string()
    } else {
        status_opt
            .as_ref()
            .map(|s| format!("Cambio a situación: {}", s.name))
            .unwrap_or_else(|| "Actualización de programación".to_string())
    };

    let _ = sqlx::query!(
        r#"
        INSERT INTO work_order_logs (work_order_id, user_id, action_type, title, notes)
        VALUES ($1, $2, 'CAMBIO_SITUACION', $3, $4)
        "#,
        order_id,
        auth_user.user_id,
        log_title,
        notes
    )
    .execute(&mut *tx)
    .await;

    tx.commit().await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Error confirmando actualización de estado MCT: {}", e),
        )
    })?;

    let updated_order = fetch_work_order_by_id(pool.as_ref(), order_id)
        .await?
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Orden no encontrada tras actualizar".to_string()))?;

    Ok(Json(updated_order))
}

async fn fetch_priority_label(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, level: i32) -> String {
    sqlx::query_scalar::<_, String>("SELECT name FROM priority_configs WHERE level = $1")
        .bind(level as i16)
        .fetch_optional(&mut **tx)
        .await
        .unwrap_or(None)
        .unwrap_or_else(|| format!("Nivel {}", level))
}

pub async fn update_order_priority(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(order_id): Path<Uuid>,
    Json(payload): Json<UpdateOrderPriorityRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_orders",
        "Tu nivel de acceso es de solo lectura y no permite cambiar la prioridad de órdenes.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    ensure_orders_in_user_scope(pool.as_ref(), &auth_user, &[order_id]).await?;

    if !(1..=4).contains(&payload.priority_level) {
        return Err((
            StatusCode::BAD_REQUEST,
            "La prioridad debe ser un nivel entre 1 (Urgente) y 4 (Baja)".to_string(),
        ));
    }

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("update_order_priority begin tx", e))?;

    let prev = sqlx::query_scalar::<_, i32>(
        "SELECT priority_level FROM work_orders WHERE id = $1 FOR UPDATE",
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("update_order_priority lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Orden no encontrada".to_string()))?;

    let exp_ver = require_expected_version(payload.expected_version)?;
    assert_orders_optimistic_versions(&mut tx, &[(order_id, exp_ver)]).await?;

    sqlx::query("UPDATE work_orders SET priority_level = $1, updated_at = CURRENT_TIMESTAMP WHERE id = $2")
        .bind(payload.priority_level)
        .bind(order_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("update_order_priority update", e))?;

    let priority_name = fetch_priority_label(&mut tx, payload.priority_level).await;

    let note_txt = payload
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("Prioridad cambiada de nivel {} a {} ({}). {}", prev, payload.priority_level, priority_name, s))
        .unwrap_or_else(|| format!("Prioridad cambiada de nivel {} a {} ({}).", prev, payload.priority_level, priority_name));

    let _ = sqlx::query(
        "INSERT INTO work_order_logs (work_order_id, user_id, action_type, title, notes) VALUES ($1, $2, 'CAMBIO_PRIORIDAD', 'Cambio de Prioridad', $3)",
    )
    .bind(order_id)
    .bind(auth_user.user_id)
    .bind(&note_txt)
    .execute(&mut *tx)
    .await;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("update_order_priority commit", e))?;

    Ok(Json(serde_json::json!({
        "id": order_id,
        "priority_level": payload.priority_level,
        "priority_name": priority_name,
    })))
}

pub async fn batch_update_priority(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<BatchPriorityRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_orders",
        "Tu nivel de acceso es de solo lectura y no permite cambiar la prioridad en lote.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    if payload.order_ids.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Debes seleccionar al menos una orden".to_string(),
        ));
    }
    ensure_orders_in_user_scope(pool.as_ref(), &auth_user, &payload.order_ids).await?;
    if !(1..=4).contains(&payload.priority_level) {
        return Err((
            StatusCode::BAD_REQUEST,
            "La prioridad debe estar entre 1 y 4".to_string(),
        ));
    }

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("batch_update_priority begin tx", e))?;

    let expected_list = require_expected_versions_map(&payload.order_ids, payload.expected_versions.as_ref())?;
    assert_orders_optimistic_versions(&mut tx, &expected_list).await?;

    let updated = sqlx::query(
        "UPDATE work_orders SET priority_level = $1, updated_at = CURRENT_TIMESTAMP WHERE id = ANY($2)",
    )
    .bind(payload.priority_level)
    .bind(&payload.order_ids)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("batch_update_priority update", e))?
    .rows_affected();

    let priority_name = fetch_priority_label(&mut tx, payload.priority_level).await;

    let note_txt = payload
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("Prioridad masiva asignada a {} (nivel {}): {}", priority_name, payload.priority_level, s))
        .unwrap_or_else(|| format!("Prioridad masiva asignada a {} (nivel {}).", priority_name, payload.priority_level));

    let _ = sqlx::query(
        r#"
        INSERT INTO work_order_logs (work_order_id, user_id, action_type, title, notes)
        SELECT id, $1, 'CAMBIO_PRIORIDAD', 'Cambio de Prioridad en Lote', $2
        FROM UNNEST($3::uuid[]) AS id
        "#,
    )
    .bind(auth_user.user_id)
    .bind(&note_txt)
    .bind(&payload.order_ids)
    .execute(&mut *tx)
    .await;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("batch_update_priority commit", e))?;

    Ok(Json(serde_json::json!({
        "updated_count": updated,
        "priority_level": payload.priority_level,
        "priority_name": priority_name,
    })))
}

pub async fn update_order_warranty_audit(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(order_id): Path<Uuid>,
    Json(payload): Json<crate::models::UpdateWarrantyAuditRequest>,
) -> Result<Json<crate::models::WarrantyAuditUpdateResult>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_dashboard_warranties",
        "No tienes permiso para auditar garantías operativas.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    ensure_orders_in_user_scope(pool.as_ref(), &auth_user, &[order_id]).await?;

    let status_norm = payload.audit_status.trim().to_uppercase();
    let (counts_toward_quota, quota_exempt_reason, is_audited): (bool, Option<&'static str>, bool) =
        match status_norm.as_str() {
            "CONFIRMADA" => (false, Some("GARANTIA_PROVEEDOR"), true),
            "NO_APLICA" => (true, None, true),
            "GARANTIA_OCULTA" => (false, Some("GARANTIA_OCULTA_REINCIDENCIA"), true),
            "DESCARTADA_SOSPECHA" => (true, None, true),
            "SIN_REVISAR" => (true, None, false),
            _ => {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "Estado de auditoría de garantía inválido".to_string(),
                ));
            }
        };

    let clean_notes = payload
        .notes
        .as_deref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("begin update_order_warranty_audit tx", e))?;

    let exists: Option<i32> = sqlx::query_scalar(
        "SELECT version FROM work_orders WHERE id = $1 FOR UPDATE",
    )
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("lock work_order for warranty audit", e))?;
    if exists.is_none() {
        return Err((StatusCode::NOT_FOUND, "Orden no encontrada".to_string()));
    }

    let exp_ver = require_expected_version(payload.expected_version)?;
    assert_orders_optimistic_versions(&mut tx, &[(order_id, exp_ver)]).await?;

    let audited_at_val = if is_audited {
        Some(chrono::Utc::now())
    } else {
        None
    };
    let audited_by_val = if is_audited {
        Some(auth_user.user_id)
    } else {
        None
    };

    let updated_version: i32 = sqlx::query_scalar(
        r#"
        UPDATE work_orders
        SET warranty_audit_status = $1,
            warranty_audit_notes = $2,
            warranty_audited_at = $3,
            warranty_audited_by = $4,
            counts_toward_quota = $5,
            quota_exempt_reason = $6,
            version = CASE
                WHEN warranty_audit_status IS NOT DISTINCT FROM $1
                 AND warranty_audit_notes IS DISTINCT FROM $2
                THEN version + 1
                ELSE version
            END,
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $7
        RETURNING version
        "#,
    )
    .bind(&status_norm)
    .bind(clean_notes.as_deref())
    .bind(audited_at_val)
    .bind(audited_by_val)
    .bind(counts_toward_quota)
    .bind(quota_exempt_reason)
    .bind(order_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("update_order_warranty_audit update", e))?;

    sqlx::query(
        r#"
        UPDATE technician_route_history
        SET counts_toward_quota = $1,
            quota_exempt_reason = $2
        WHERE work_order_id = $3
          AND is_valid = TRUE
        "#,
    )
    .bind(counts_toward_quota)
    .bind(quota_exempt_reason)
    .bind(order_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let audit_title = match status_norm.as_str() {
        "CONFIRMADA" => "Auditoría: Confirmada como Garantía Real",
        "NO_APLICA" => "Auditoría: No aplica como Garantía (Computable al técnico/proveedor)",
        "GARANTIA_OCULTA" => "Auditoría: Recatalogada como Garantía Oculta (Exenta de cupo)",
        "DESCARTADA_SOSPECHA" => "Auditoría: Sospecha de Garantía Oculta desestimada",
        _ => "Auditoría de Garantía restablecida a Sin Revisar",
    };

    let _ = sqlx::query(
        r#"
        INSERT INTO work_order_logs (work_order_id, user_id, action_type, title, notes)
        VALUES ($1, $2, 'AUDITORIA_GARANTIA', $3, $4)
        "#,
    )
    .bind(order_id)
    .bind(auth_user.user_id)
    .bind(audit_title)
    .bind(clean_notes.as_deref())
    .execute(&mut *tx)
    .await;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("warranty_audit_commit", e))?;

    Ok(Json(crate::models::WarrantyAuditUpdateResult {
        id: order_id,
        warranty_audit_status: status_norm,
        warranty_audit_notes: clean_notes,
        warranty_audited_at: audited_at_val,
        counts_toward_quota,
        quota_exempt_reason: quota_exempt_reason.map(|s| s.to_string()),
        version: updated_version,
    }))
}
