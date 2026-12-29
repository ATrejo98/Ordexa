use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Extension, Json,
};
use sqlx::PgPool;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tracing::error;
use uuid::Uuid;

use crate::auth::{require_any_perm, require_perm, AuthenticatedUser};

use crate::models::{
    AcknowledgeOutsideEnseDecisionsPayload, BatchDeleteOrdersRequest, BatchDeleteOrdersResponse,
    BatchExcludePreviewOrdersRequest, BatchReviewOutsideEnseRequestsPayload,
    CreateOutsideEnseRequestPayload, CreateOutsideEnseRequestResponse,
    DeleteAllExcludedOrdersRequest, DeleteOrderQuery, OutsideEnseRequestItem,
    OutsideEnseRequestsListResponse, OutsideEnseRequestsQueryParams,
    ReviewOutsideEnseRequestPayload,
};
use super::scope::*;

pub async fn batch_exclude_from_ense(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<crate::models::ExcludeFromEnseRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_move_out_of_ense",
        "No tienes permiso para trasladar o reincorporar órdenes Fuera de Área.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    if payload.order_ids.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Debe seleccionar al menos una orden".to_string(),
        ));
    }

    ensure_orders_in_user_scope(pool.as_ref(), &auth_user, &payload.order_ids).await?;

    let mut tx = pool.begin().await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Error iniciando transacción: {}", e),
        )
    })?;

    let expected_list = require_expected_versions_map(&payload.order_ids, payload.expected_versions.as_ref())?;
    assert_orders_optimistic_versions(&mut tx, &expected_list).await?;

    let reason_val = if payload.reason.trim().is_empty() {
        if payload.exclude {
            "No corresponde al área operativa / Otra división".to_string()
        } else {
            String::new()
        }
    } else {
        payload.reason.trim().to_string()
    };

    let update_res = sqlx::query(
        r#"
        UPDATE work_orders
        SET is_excluded_from_ense = $1,
            exclusion_reason = CASE WHEN $1 THEN $2 ELSE NULL END,
            excluded_at = CASE WHEN $1 THEN CURRENT_TIMESTAMP ELSE NULL END,
            updated_at = CURRENT_TIMESTAMP
        WHERE id = ANY($3)
        "#,
    )
    .bind(payload.exclude)
    .bind(&reason_val)
    .bind(&payload.order_ids)
    .execute(&mut *tx)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let action_str = if payload.exclude {
        "TRASLADO_FUERA_ENSE"
    } else {
        "REINCORPORACION_ENSE"
    };

    let title_str = if payload.exclude {
        "Traslado a Fuera de Área"
    } else {
        "Reincorporación a Mesa de Control"
    };

    let note_str = if payload.exclude {
        format!("Trasladada a 'Fuera de Área': {}", reason_val)
    } else {
        "Orden reincorporada a la Mesa de Control".to_string()
    };

    if !payload.order_ids.is_empty() {
        let _ = sqlx::query(
            r#"
            INSERT INTO work_order_logs (work_order_id, user_id, action_type, title, notes)
            SELECT DISTINCT id, $2, $3, $4, $5
            FROM UNNEST($1::uuid[]) AS u(id)
            "#,
        )
        .bind(&payload.order_ids)
        .bind(auth_user.user_id)
        .bind(action_str)
        .bind(title_str)
        .bind(&note_str)
        .execute(&mut *tx)
        .await;
    }

    tx.commit().await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Error confirmando transacción: {}", e),
        )
    })?;

    Ok(Json(serde_json::json!({
        "success": true,
        "updated_count": update_res.rows_affected(),
        "exclude": payload.exclude
    })))
}

pub async fn delete_order(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Query(query): Query<DeleteOrderQuery>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_delete_orders",
        "Solo Gerencia puede eliminar órdenes de trabajo permanentemente.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("delete_order begin tx", e))?;

    #[derive(sqlx::FromRow)]
    struct DeletedOrderSnap {
        customer_code: String,
        sequential: Option<String>,
        customer_name: Option<String>,
        base_id: Option<Uuid>,
        source_system: Option<String>,
    }
    let snap: DeletedOrderSnap = sqlx::query_as(
        "SELECT customer_code, sequential, customer_name, base_id, source_system FROM work_orders WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("delete_order lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Orden no encontrada".to_string()))?;

    ensure_orders_in_user_scope_conn(&mut tx, &auth_user, &[id]).await?;

    let exp_ver = require_expected_version(query.expected_version)?;
    assert_orders_optimistic_versions(&mut tx, &[(id, exp_ver)]).await?;

    let res = sqlx::query("DELETE FROM work_orders WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_order", e))?;

    if res.rows_affected() == 0 {
        return Err((StatusCode::NOT_FOUND, "Orden no encontrada".to_string()));
    }

    let title = format!("Orden #{} Eliminada Permanentemente", snap.customer_code);
    let details = format!(
        "Cliente: {} · Ticket: {}",
        snap.customer_name.as_deref().unwrap_or("Sin nombre"),
        snap.sequential.as_deref().unwrap_or("-")
    );
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "FUERA_ENSE",
            action_type: "ORDEN_ELIMINADA",
            title: &title,
            details: Some(&details),
            customer_code: Some(&snap.customer_code),
            order_sequential: snap.sequential.as_deref(),
            base_id: snap.base_id,
            source_system: snap.source_system.as_deref(),
            target_label: snap.customer_name.as_deref(),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("delete_order commit", e))?;

    Ok(Json(serde_json::json!({
        "success": true,
        "deleted_count": res.rows_affected(),
    })))
}

pub async fn batch_delete_orders(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<BatchDeleteOrdersRequest>,
) -> Result<Json<BatchDeleteOrdersResponse>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_delete_orders",
        "Solo Gerencia puede eliminar órdenes de trabajo permanentemente.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    if payload.order_ids.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Debe seleccionar al menos una orden para eliminar".to_string(),
        ));
    }

    ensure_orders_in_user_scope(pool.as_ref(), &auth_user, &payload.order_ids).await?;
    let expected_list =
        require_expected_versions_map(&payload.order_ids, payload.expected_versions.as_ref())?;

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("batch_delete_orders begin tx", e))?;

    assert_orders_optimistic_versions(&mut tx, &expected_list).await?;

    let codes: Vec<String> = sqlx::query_scalar(
        "SELECT customer_code FROM work_orders WHERE id = ANY($1) LIMIT 20",
    )
    .bind(&payload.order_ids)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("batch_delete_orders lookup", e))?;

    let res = sqlx::query("DELETE FROM work_orders WHERE id = ANY($1)")
        .bind(&payload.order_ids)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("batch_delete_orders", e))?;

    let del_count = res.rows_affected();
    if del_count > 0 {
        let title = format!("Eliminación en Lote ({} OTs)", del_count);
        let details = format!("Códigos afectados: {}", codes.join(", "));
        crate::audit::log_actor_event_tx(
            &mut tx,
            &auth_user,
            crate::audit::ActivityEvent {
                module: "FUERA_ENSE",
                action_type: "ORDENES_ELIMINADAS_LOTE",
                title: &title,
                details: Some(&details),
                ..Default::default()
            },
        )
        .await?;
    }

    tx.commit().await.map_err(|e| crate::errors::db_err("batch_delete_orders commit", e))?;

    Ok(Json(BatchDeleteOrdersResponse {
        success: true,
        deleted_count: res.rows_affected(),
    }))
}

pub async fn delete_all_excluded_orders(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    payload: Option<Json<DeleteAllExcludedOrdersRequest>>,
) -> Result<Json<BatchDeleteOrdersResponse>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_delete_orders",
        "Solo Gerencia puede eliminar órdenes de trabajo permanentemente.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let req_payload = payload.map(|Json(p)| p);
    let expected_count = req_payload
        .as_ref()
        .and_then(|p| p.expected_count)
        .ok_or_else(|| {
            (
                StatusCode::PRECONDITION_REQUIRED,
                "Se requiere expected_count para validar concurrencia antes de vaciar Fuera de Área. Actualiza la vista e inténtalo de nuevo.".to_string(),
            )
        })?;
    let expected_snapshot_hash = req_payload
        .as_ref()
        .and_then(|p| p.expected_snapshot_hash.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            (
                StatusCode::PRECONDITION_REQUIRED,
                "Se requiere expected_snapshot_hash para garantizar el conjunto exacto en Fuera de Área. Actualiza la vista e inténtalo de nuevo.".to_string(),
            )
        })?
        .to_ascii_lowercase();

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("delete_all_excluded_orders begin tx", e))?;

    let scope = format!(
        "{} {}",
        auth_user.sql_base_scope_clause("base_id"),
        auth_user.sql_system_scope_clause("source_system")
    );
    let select_sql = format!(
        "SELECT id, version FROM work_orders WHERE is_excluded_from_ense = TRUE {} ORDER BY id ASC FOR UPDATE",
        scope
    );
    let locked_pairs: Vec<(Uuid, i32)> = sqlx::query_as(&select_sql)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_all_excluded_orders lock", e))?;

    let current_snapshot_hash = compute_excluded_snapshot_hash(&locked_pairs);
    if locked_pairs.len() as i64 != expected_count {
        return Err((
            StatusCode::CONFLICT,
            format!(
                "Conflicto de concurrencia: el total de órdenes en Fuera de Área cambió ({} en tu vista vs {} en base de datos). Se actualizará la lista antes de vaciar.",
                expected_count,
                locked_pairs.len()
            ),
        ));
    }
    if current_snapshot_hash != expected_snapshot_hash {
        return Err((
            StatusCode::CONFLICT,
            "Conflicto de concurrencia: aunque el conteo coincide, el conjunto o versión de las órdenes en Fuera de Área fue modificado por otro usuario. Se actualizará la lista antes de vaciar.".to_string(),
        ));
    }

    let locked_ids: Vec<Uuid> = locked_pairs.into_iter().map(|(id, _)| id).collect();

    let del_count = if locked_ids.is_empty() {
        0
    } else {
        let res = sqlx::query("DELETE FROM work_orders WHERE id = ANY($1)")
            .bind(&locked_ids)
            .execute(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("delete_all_excluded_orders", e))?;
        res.rows_affected()
    };

    if del_count > 0 {
        let title = format!("Vaciado de Pestaña Fuera de Área ({} OTs)", del_count);
        crate::audit::log_actor_event_tx(
            &mut tx,
            &auth_user,
            crate::audit::ActivityEvent {
                module: "FUERA_ENSE",
                action_type: "VACIADO_FUERA_ENSE",
                title: &title,
                details: Some("Se eliminaron permanentemente todas las órdenes archivadas en Fuera de Área dentro del alcance del usuario."),
                ..Default::default()
            },
        )
        .await?;
    }

    tx.commit().await.map_err(|e| crate::errors::db_err("delete_all_excluded_orders commit", e))?;

    Ok(Json(BatchDeleteOrdersResponse {
        success: true,
        deleted_count: del_count,
    }))
}

// =========================================================================
// FLUJO DE SOLICITUDES Y APROBACIÓN PARA TRASLADO FUERA DE ÁREA ENSE
// =========================================================================

const OUTSIDE_ENSE_REQUEST_SELECT: &str = r#"
    SELECT
        r.id,
        r.batch_id,
        r.work_order_id,
        wo.customer_code,
        wo.sequential,
        wo.customer_name,
        wo.base_id,
        COALESCE(b.name, NULLIF(TRIM(wo.jireh_sucursal), ''), 'Sin Base') AS base_name,
        wo.sector,
        wo.colonia,
        wo.order_type,
        wo.resolved_tab,
        wo.source_system,
        wo.jireh_official_status,
        st.full_name AS scheduled_technician_name,
        wo.scheduled_date,
        wo.is_excluded_from_ense,
        wo.version AS work_order_version,
        r.requested_by_user_id,
        req_u.full_name AS requested_by_name,
        req_u.username AS requested_by_username,
        req_role.name AS requested_by_role_name,
        r.request_reason,
        r.status,
        r.reviewed_by_user_id,
        rev_u.full_name AS reviewed_by_name,
        r.review_note,
        r.reviewed_at,
        r.requester_seen_at,
        r.created_at,
        r.updated_at
    FROM outside_ense_requests r
    INNER JOIN work_orders wo ON wo.id = r.work_order_id
    LEFT JOIN bases b ON b.id = wo.base_id
    LEFT JOIN technicians st ON st.id = wo.scheduled_technician_id
    INNER JOIN users req_u ON req_u.id = r.requested_by_user_id
    LEFT JOIN roles req_role ON req_role.id = req_u.role_id
    LEFT JOIN users rev_u ON rev_u.id = r.reviewed_by_user_id
"#;

pub(super) async fn fetch_outside_ense_alert_feed(
    pool: &PgPool,
    auth_user: &AuthenticatedUser,
) -> (i64, Vec<OutsideEnseRequestItem>, i64, Vec<OutsideEnseRequestItem>) {
    let scope = format!(
        "{} {}",
        auth_user.sql_base_scope_clause("wo.base_id"),
        auth_user.sql_system_scope_clause("wo.source_system")
    );
    let can_review = auth_user.has_perm("can_move_out_of_ense");

    let (pending_count, pending_items) = if can_review {
        let count_sql = format!(
            r#"
            SELECT COUNT(*)
            FROM outside_ense_requests r
            INNER JOIN work_orders wo ON wo.id = r.work_order_id
            WHERE r.status = 'PENDING' {}
            "#,
            scope
        );
        let cnt = sqlx::query_scalar::<_, i64>(&count_sql)
            .fetch_one(pool)
            .await
            .unwrap_or(0);

        let items_sql = format!(
            r#"
            {}
            WHERE r.status = 'PENDING' {}
            ORDER BY r.created_at DESC
            LIMIT 50
            "#,
            OUTSIDE_ENSE_REQUEST_SELECT, scope
        );
        let items = sqlx::query_as::<_, OutsideEnseRequestItem>(&items_sql)
            .fetch_all(pool)
            .await
            .unwrap_or_default();
        (cnt, items)
    } else {
        (0, Vec::new())
    };

    let can_view_orders_side = ["can_view_orders", "can_move_out_of_ense", "can_view_import"]
        .iter()
        .any(|k| auth_user.has_perm(k));
    if !can_view_orders_side {
        return (0, Vec::new(), 0, Vec::new());
    }

    let unseen_sql = format!(
        r#"
        SELECT COUNT(*)
        FROM outside_ense_requests r
        INNER JOIN work_orders wo ON wo.id = r.work_order_id
        WHERE r.requested_by_user_id = $1
          AND r.requester_seen_at IS NULL
          AND r.status IN ('APPROVED', 'REJECTED')
          {}
        "#,
        scope
    );
    let unseen_count = sqlx::query_scalar::<_, i64>(&unseen_sql)
        .bind(auth_user.user_id)
        .fetch_one(pool)
        .await
        .unwrap_or(0);

    let decisions_sql = format!(
        r#"
        {}
        WHERE r.requested_by_user_id = $1
          AND r.requester_seen_at IS NULL
          AND r.status IN ('APPROVED', 'REJECTED')
          {}
        ORDER BY COALESCE(r.reviewed_at, r.updated_at) DESC
        LIMIT 30
        "#,
        OUTSIDE_ENSE_REQUEST_SELECT, scope
    );
    let my_decisions = sqlx::query_as::<_, OutsideEnseRequestItem>(&decisions_sql)
        .bind(auth_user.user_id)
        .fetch_all(pool)
        .await
        .unwrap_or_default();

    (pending_count, pending_items, unseen_count, my_decisions)
}

pub async fn list_outside_ense_requests(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<OutsideEnseRequestsQueryParams>,
) -> Result<Json<OutsideEnseRequestsListResponse>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    let can_review = auth_user.has_perm("can_move_out_of_ense");
    let scope_clause = format!(
        "{} {}",
        auth_user.sql_base_scope_clause("wo.base_id"),
        auth_user.sql_system_scope_clause("wo.source_system")
    );
    let requester_clause = if !can_review || params.mine_only.unwrap_or(false) {
        "AND r.requested_by_user_id = $1".to_string()
    } else {
        String::new()
    };

    let search_pattern = params
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", s));

    let search_clause = if search_pattern.is_some() {
        r#"AND (
            wo.customer_code ILIKE $2
            OR COALESCE(wo.sequential, '') ILIKE $2
            OR COALESCE(wo.customer_name, '') ILIKE $2
            OR COALESCE(wo.colonia, '') ILIKE $2
            OR COALESCE(b.name, '') ILIKE $2
            OR r.request_reason ILIKE $2
            OR COALESCE(r.review_note, '') ILIKE $2
            OR req_u.full_name ILIKE $2
            OR req_u.username ILIKE $2
        )"#
    } else {
        "AND ($2::text IS NULL OR TRUE)"
    };

    #[derive(sqlx::FromRow)]
    struct ReqCounts {
        cnt_pending: i64,
        cnt_approved: i64,
        cnt_rejected: i64,
        cnt_cancelled: i64,
        cnt_all: i64,
    }

    let counts_sql = format!(
        r#"
        SELECT
            COUNT(*) FILTER (WHERE r.status = 'PENDING') AS cnt_pending,
            COUNT(*) FILTER (WHERE r.status = 'APPROVED') AS cnt_approved,
            COUNT(*) FILTER (WHERE r.status = 'REJECTED') AS cnt_rejected,
            COUNT(*) FILTER (WHERE r.status = 'CANCELLED') AS cnt_cancelled,
            COUNT(*) AS cnt_all
        FROM outside_ense_requests r
        INNER JOIN work_orders wo ON wo.id = r.work_order_id
        LEFT JOIN bases b ON b.id = wo.base_id
        INNER JOIN users req_u ON req_u.id = r.requested_by_user_id
        WHERE TRUE
          {}
          {}
          {}
        "#,
        scope_clause, requester_clause, search_clause
    );

    let counts = sqlx::query_as::<_, ReqCounts>(&counts_sql)
        .bind(auth_user.user_id)
        .bind(&search_pattern)
        .fetch_one(pool.as_ref())
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Error contando solicitudes: {}", e)))?;

    let status_norm = params
        .status
        .as_deref()
        .map(str::trim)
        .unwrap_or("ALL")
        .to_ascii_uppercase();
    let status_bind: Option<String> = match status_norm.as_str() {
        "PENDING" | "APPROVED" | "REJECTED" | "CANCELLED" => Some(status_norm),
        _ => None,
    };
    let status_clause = if status_bind.is_some() {
        "AND r.status = $4"
    } else {
        ""
    };

    let limit = params.limit.unwrap_or(200).clamp(1, 500);
    let list_sql = format!(
        r#"
        {}
        WHERE TRUE
          {}
          {}
          {}
          {}
        ORDER BY CASE WHEN r.status = 'PENDING' THEN 0 ELSE 1 END, r.created_at DESC
        LIMIT $3
        "#,
        OUTSIDE_ENSE_REQUEST_SELECT, scope_clause, requester_clause, search_clause, status_clause
    );

    let mut q = sqlx::query_as::<_, OutsideEnseRequestItem>(&list_sql)
        .bind(auth_user.user_id)
        .bind(&search_pattern)
        .bind(limit);
    if let Some(ref st) = status_bind {
        q = q.bind(st);
    }
    let requests = q
        .fetch_all(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("outside_ense_list", e))?;

    let unseen_sql = format!(
        r#"
        SELECT COUNT(*)
        FROM outside_ense_requests r
        INNER JOIN work_orders wo ON wo.id = r.work_order_id
        WHERE r.requested_by_user_id = $1
          AND r.requester_seen_at IS NULL
          AND r.status IN ('APPROVED', 'REJECTED')
          {}
        "#,
        scope_clause
    );
    let unseen_decisions_count = sqlx::query_scalar::<_, i64>(&unseen_sql)
        .bind(auth_user.user_id)
        .fetch_one(pool.as_ref())
        .await
        .unwrap_or(0);

    Ok(Json(OutsideEnseRequestsListResponse {
        requests,
        count_pending: counts.cnt_pending,
        count_approved: counts.cnt_approved,
        count_rejected: counts.cnt_rejected,
        count_cancelled: counts.cnt_cancelled,
        count_all: counts.cnt_all,
        unseen_decisions_count,
        can_review,
    }))
}

async fn insert_outside_ense_requests_for_orders(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    auth_user: &AuthenticatedUser,
    order_ids: &[Uuid],
    reason: &str,
) -> Result<CreateOutsideEnseRequestResponse, (StatusCode, String)> {
    let mut unique_ids: Vec<Uuid> = Vec::with_capacity(order_ids.len());
    let mut seen_ids: HashSet<Uuid> = HashSet::with_capacity(order_ids.len());
    for &id in order_ids {
        if seen_ids.insert(id) {
            unique_ids.push(id);
        }
    }

    let order_states: Vec<(Uuid, bool)> = sqlx::query_as(
        "SELECT id, is_excluded_from_ense FROM work_orders WHERE id = ANY($1) ORDER BY id ASC FOR UPDATE",
    )
    .bind(&unique_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let excluded_set: HashSet<Uuid> = order_states
        .iter()
        .filter(|(_, exc)| *exc)
        .map(|(id, _)| *id)
        .collect();
    let existing_orders_set: HashSet<Uuid> = order_states.iter().map(|(id, _)| *id).collect();

    let existing_pending: Vec<Uuid> = sqlx::query_scalar(
        "SELECT work_order_id FROM outside_ense_requests WHERE work_order_id = ANY($1) AND status = 'PENDING' ORDER BY id ASC FOR UPDATE",
    )
    .bind(&unique_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let pending_set: HashSet<Uuid> = existing_pending.into_iter().collect();

    let mut to_create: Vec<Uuid> = Vec::new();
    let mut skipped_existing_pending_count = 0usize;
    let mut skipped_already_excluded_count = 0usize;

    for id in unique_ids {
        if !existing_orders_set.contains(&id) {
            continue;
        }
        if excluded_set.contains(&id) {
            skipped_already_excluded_count += 1;
            continue;
        }
        if pending_set.contains(&id) {
            skipped_existing_pending_count += 1;
            continue;
        }
        to_create.push(id);
    }

    if to_create.is_empty() {
        return Err(if skipped_existing_pending_count > 0 {
            (
                StatusCode::CONFLICT,
                "Las órdenes seleccionadas ya tienen una solicitud Fuera de Área pendiente de revisión.".to_string(),
            )
        } else if skipped_already_excluded_count > 0 {
            (
                StatusCode::CONFLICT,
                "Las órdenes seleccionadas ya se encuentran en Fuera de Área.".to_string(),
            )
        } else {
            (
                StatusCode::BAD_REQUEST,
                "No se encontraron órdenes válidas para solicitar traslado.".to_string(),
            )
        });
    }

    let batch_id = Uuid::new_v4();
    let note_txt = format!(
        "Solicitud de traslado Fuera de Área enviada por {} para aprobación de Supervisión. Motivo: {}. La orden continúa visible y contabilizada en Mesa de Control mientras se revisa.",
        auth_user.full_name, reason
    );

    sqlx::query(
        r#"
        INSERT INTO outside_ense_requests (batch_id, work_order_id, requested_by_user_id, request_reason, status)
        SELECT $1, oid, $2, $3, 'PENDING'
        FROM UNNEST($4::uuid[]) AS oid
        "#,
    )
    .bind(batch_id)
    .bind(auth_user.user_id)
    .bind(reason)
    .bind(&to_create)
    .execute(&mut **tx)
    .await
    .map_err(|e| {
        if let Some(db_err) = e.as_database_error()
            && db_err.code().as_deref() == Some("23505")
        {
            return (
                StatusCode::CONFLICT,
                "Conflicto de concurrencia: otro usuario acaba de enviar una solicitud Fuera de Área pendiente para una de estas órdenes.".to_string(),
            );
        }
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Error creando solicitudes Fuera de Área: {}", e),
        )
    })?;

    let _ = sqlx::query(
        r#"
        INSERT INTO work_order_logs (work_order_id, user_id, action_type, title, notes)
        SELECT oid, $1, 'SOLICITUD_FUERA_ENSE', 'Solicitud de Traslado Fuera de Área', $2
        FROM UNNEST($3::uuid[]) AS oid
        "#,
    )
    .bind(auth_user.user_id)
    .bind(&note_txt)
    .bind(&to_create)
    .execute(&mut **tx)
    .await;

    Ok(CreateOutsideEnseRequestResponse {
        success: true,
        batch_id,
        created_count: to_create.len(),
        skipped_existing_pending_count,
        skipped_already_excluded_count,
    })
}

pub async fn create_outside_ense_requests(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<CreateOutsideEnseRequestPayload>,
) -> Result<Json<CreateOutsideEnseRequestResponse>, (StatusCode, String)> {
    require_any_perm(
        &auth_user,
        &["can_manage_orders", "can_move_out_of_ense", "can_view_import"],
        "Tu nivel de acceso es de solo lectura y no permite solicitar traslado Fuera de Área.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    if payload.order_ids.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Debes seleccionar al menos una orden para enviar la solicitud.".to_string(),
        ));
    }

    let reason_val = payload.reason.trim();
    if reason_val.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Debes indicar el motivo por el cual solicitas mover la orden Fuera de Área.".to_string(),
        ));
    }

    ensure_orders_in_user_scope(pool.as_ref(), &auth_user, &payload.order_ids).await?;
    let expected_list =
        require_expected_versions_map(&payload.order_ids, payload.expected_versions.as_ref())?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Error iniciando transacción: {}", e)))?;

    assert_orders_optimistic_versions(&mut tx, &expected_list).await?;

    let res = insert_outside_ense_requests_for_orders(&mut tx, &auth_user, &payload.order_ids, reason_val).await?;

    tx.commit()
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Error confirmando solicitud: {}", e)))?;

    Ok(Json(res))
}

pub async fn request_exclude_preview_orders(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<BatchExcludePreviewOrdersRequest>,
) -> Result<Json<CreateOutsideEnseRequestResponse>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_import",
        "No tienes permiso para solicitar el traslado de órdenes desde importación.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    if payload.orders.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "No se enviaron órdenes para solicitar traslado.".to_string(),
        ));
    }

    let reason_val = payload.reason.trim();
    if reason_val.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Debes indicar el motivo de la solicitud Fuera de Área.".to_string(),
        ));
    }

    let base_mappings = load_branch_base_mappings(pool.as_ref()).await?;

    let mut prepared_items: Vec<(String, String, String, Option<Uuid>)> =
        Vec::with_capacity(payload.orders.len());
    for order in &payload.orders {
        let (target_system, norm_cust, seq_val) = normalize_wo_key(
            order.source_system.as_deref(),
            &order.customer_code,
            order.sequential.as_deref(),
        )?;
        let norm_sucursal = normalize_wo_branch(&order.sucursal);
        let base_id = base_mappings.get(&(target_system.clone(), norm_sucursal)).copied();
        prepared_items.push((target_system, norm_cust, seq_val, base_id));
    }
    validate_import_batch_scope(pool.as_ref(), &auth_user, &prepared_items).await?;

    let status_tab_mappings = load_status_tab_mappings(pool.as_ref()).await;

    let mut tx = pool
        .begin()
        .await
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Error iniciando transacción.".to_string()))?;

    lock_and_validate_preview_orders(
        &mut tx,
        &prepared_items,
        payload.expected_versions.as_ref(),
        true,
    )
    .await?;

    let mut order_ids: Vec<Uuid> = Vec::with_capacity(payload.orders.len());

    for (order, (target_system, norm_cust, seq_val, base_id)) in payload.orders.iter().zip(prepared_items) {
        let sys_upper = target_system.clone();
        let norm_sucursal = normalize_wo_branch(&order.sucursal);
        let reg_at = order.fecha_registro.as_deref().and_then(parse_flexible_datetime);
        let visit_date = order.fecha_visita.as_deref().and_then(parse_flexible_date);
        let comp_at = order.fecha_fin.as_deref().and_then(parse_flexible_datetime);
        let norm_status = order.estado.as_deref().unwrap_or("").trim().to_uppercase();
        let resolved_tab = resolve_order_tab(&status_tab_mappings, &sys_upper, &norm_status);

        // Se ingresa o actualiza en ENSE (is_excluded_from_ense = FALSE) para que permanezca en cuadro y conteos hasta aprobación
        let rec_id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO work_orders (
                customer_code, sequential, customer_name, base_id, sector, colonia, sectorization,
                address_detail, order_type, plan_name, origin_registered_at, origin_visit_date,
                jireh_completed_at, jireh_official_status, jireh_official_tech, mct_status_id,
                priority_level, identification, phone_primary, equipment_details, nap, poste,
                order_reason, origin_notes, jireh_sucursal, source_system, resolved_tab,
                is_excluded_from_ense, updated_at
            )
            VALUES (
                $1, $2, $3, $4, $5, $6, NULL,
                $7, $8, $9, $10, $11, $12, $13, $14, NULL, 3, $15, $16, $17, $18, $19, $20, $21, $22, $23, $24,
                FALSE, CURRENT_TIMESTAMP
            )
            ON CONFLICT (source_system, customer_code, sequential) DO UPDATE SET
                customer_name = EXCLUDED.customer_name,
                base_id = COALESCE(EXCLUDED.base_id, work_orders.base_id),
                updated_at = CURRENT_TIMESTAMP
            RETURNING id
            "#,
        )
        .bind(&norm_cust)
        .bind(&seq_val)
        .bind(&order.customer_name)
        .bind(base_id)
        .bind(&order.sector)
        .bind(&order.barrio)
        .bind(&order.direccion)
        .bind(&order.order_type)
        .bind(&order.plan_name)
        .bind(reg_at)
        .bind(visit_date)
        .bind(comp_at)
        .bind(&order.estado)
        .bind(&order.tecnico)
        .bind(&order.identification)
        .bind(&order.phone_primary)
        .bind(&order.equipment_details)
        .bind(&order.nap)
        .bind(&order.poste)
        .bind(&order.order_reason)
        .bind(&order.origin_notes)
        .bind(&norm_sucursal)
        .bind(&target_system)
        .bind(&resolved_tab)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| {
            error!("Error registrando orden de vista previa {}: {}", norm_cust, e);
            (StatusCode::INTERNAL_SERVER_ERROR, "Error registrando orden de vista previa.".to_string())
        })?;

        order_ids.push(rec_id);
    }

    let res = insert_outside_ense_requests_for_orders(&mut tx, &auth_user, &order_ids, reason_val).await?;

    tx.commit()
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Error confirmando solicitud desde importación: {}", e)))?;

    Ok(Json(res))
}

async fn execute_review_outside_ense_requests(
    pool: &PgPool,
    auth_user: &AuthenticatedUser,
    request_ids: &[Uuid],
    approve: bool,
    note_opt: Option<&str>,
    expected_order_versions: Option<&HashMap<Uuid, i32>>,
) -> Result<serde_json::Value, (StatusCode, String)> {
    require_perm(
        auth_user,
        "can_move_out_of_ense",
        "No tienes permiso para aprobar o rechazar solicitudes Fuera de Área.",
    )?;

    if request_ids.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Debes seleccionar al menos una solicitud.".to_string(),
        ));
    }

    let clean_note = note_opt
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());

    if !approve && clean_note.is_none() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Debes indicar el motivo del rechazo para notificar al Oficial.".to_string(),
        ));
    }

    let mut unique_req_ids: Vec<Uuid> = Vec::with_capacity(request_ids.len());
    let mut seen_req: HashSet<Uuid> = HashSet::with_capacity(request_ids.len());
    for &rid in request_ids {
        if seen_req.insert(rid) {
            unique_req_ids.push(rid);
        }
    }

    #[derive(sqlx::FromRow)]
    struct PendingReqTarget {
        id: Uuid,
        work_order_id: Uuid,
        status: String,
        request_reason: String,
        requested_by_name: String,
    }

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("review_outside_ense begin tx", e))?;

    let targets: Vec<PendingReqTarget> = sqlx::query_as(
        r#"
        SELECT r.id, r.work_order_id, r.status, r.request_reason, u.full_name AS requested_by_name
        FROM outside_ense_requests r
        INNER JOIN users u ON u.id = r.requested_by_user_id
        INNER JOIN work_orders wo ON wo.id = r.work_order_id
        WHERE r.id = ANY($1)
        ORDER BY r.id ASC
        FOR UPDATE OF r, wo
        "#,
    )
    .bind(&unique_req_ids)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("review_outside_ense lock requests", e))?;

    if targets.len() != unique_req_ids.len() {
        return Err((
            StatusCode::NOT_FOUND,
            "Una o más solicitudes seleccionadas no existen o su orden asociada fue eliminada.".to_string(),
        ));
    }

    let order_ids: Vec<Uuid> = targets.iter().map(|t| t.work_order_id).collect();
    ensure_orders_in_user_scope_conn(&mut tx, auth_user, &order_ids).await?;

    let non_pending: Vec<&PendingReqTarget> = targets
        .iter()
        .filter(|t| t.status != "PENDING")
        .collect();
    if !non_pending.is_empty() {
        return Err((
            StatusCode::CONFLICT,
            format!(
                "Conflicto de estado: {} solicitud(es) ya fue(ron) revisada(s) o cancelada(s) por otro usuario. Se actualizará la bandeja.",
                non_pending.len()
            ),
        ));
    }

    if approve {
        let exp_map = expected_order_versions.ok_or_else(|| {
            (
                StatusCode::PRECONDITION_REQUIRED,
                "Se requiere la versión actual de la orden (expected_order_version / expected_order_versions) para aprobar traslados Fuera de Área.".to_string(),
            )
        })?;
        let mut expected_pairs: Vec<(Uuid, i32)> = Vec::with_capacity(targets.len());
        for t in &targets {
            let exp_ver = exp_map
                .get(&t.id)
                .or_else(|| exp_map.get(&t.work_order_id))
                .copied()
                .ok_or_else(|| {
                    (
                        StatusCode::PRECONDITION_REQUIRED,
                        "Falta la versión esperada de una o más órdenes asociadas a las solicitudes seleccionadas.".to_string(),
                    )
                })?;
            expected_pairs.push((t.work_order_id, exp_ver));
        }
        assert_orders_optimistic_versions(&mut tx, &expected_pairs).await?;
    } else if let Some(exp_map) = expected_order_versions {
        let expected_pairs: Vec<(Uuid, i32)> = targets
            .iter()
            .filter_map(|t| {
                exp_map
                    .get(&t.id)
                    .or_else(|| exp_map.get(&t.work_order_id))
                    .copied()
                    .map(|v| (t.work_order_id, v))
            })
            .collect();
        if !expected_pairs.is_empty() {
            assert_orders_optimistic_versions(&mut tx, &expected_pairs).await?;
        }
    }

    let new_status = if approve { "APPROVED" } else { "REJECTED" };
    let mut processed_count = 0usize;

    for target in &targets {
        let upd = sqlx::query(
            r#"
            UPDATE outside_ense_requests
            SET status = $1,
                reviewed_by_user_id = $2,
                review_note = $3,
                reviewed_at = CURRENT_TIMESTAMP,
                requester_seen_at = NULL,
                updated_at = CURRENT_TIMESTAMP
            WHERE id = $4 AND status = 'PENDING'
            "#,
        )
        .bind(new_status)
        .bind(auth_user.user_id)
        .bind(&clean_note)
        .bind(target.id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("review_outside_ense update request", e))?;

        if upd.rows_affected() == 0 {
            return Err((
                StatusCode::CONFLICT,
                "Conflicto de estado: una solicitud cambió de estado antes de guardar la revisión.".to_string(),
            ));
        }
        processed_count += 1;

        if approve {
            let final_exclusion_reason = match &clean_note {
                Some(sup_note) => format!("{} — Aprobación: {}", target.request_reason, sup_note),
                None => target.request_reason.clone(),
            };
            sqlx::query(
                r#"
                UPDATE work_orders
                SET is_excluded_from_ense = TRUE,
                    exclusion_reason = $1,
                    excluded_at = CURRENT_TIMESTAMP,
                    updated_at = CURRENT_TIMESTAMP
                WHERE id = $2
                "#,
            )
            .bind(&final_exclusion_reason)
            .bind(target.work_order_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("review_outside_ense exclude wo", e))?;

            let log_note = format!(
                "Solicitud de {} aprobada por {}. Motivo original: {}.{}",
                target.requested_by_name,
                auth_user.full_name,
                target.request_reason,
                clean_note
                    .as_deref()
                    .map(|n| format!(" Nota supervisión: {}", n))
                    .unwrap_or_default()
            );
            let _ = sqlx::query(
                r#"
                INSERT INTO work_order_logs (work_order_id, user_id, action_type, title, notes)
                VALUES ($1, $2, 'TRASLADO_FUERA_ENSE', 'Solicitud Fuera de Área Aprobada', $3)
                "#,
            )
            .bind(target.work_order_id)
            .bind(auth_user.user_id)
            .bind(&log_note)
            .execute(&mut *tx)
            .await;
        } else {
            let rej_reason = clean_note.as_deref().unwrap_or("Rechazada por Supervisión");
            let log_note = format!(
                "Solicitud de {} rechazada por {}. Motivo de rechazo: {}. La orden continúa activa en Mesa de Control.",
                target.requested_by_name, auth_user.full_name, rej_reason
            );
            let _ = sqlx::query(
                r#"
                INSERT INTO work_order_logs (work_order_id, user_id, action_type, title, notes)
                VALUES ($1, $2, 'RECHAZO_FUERA_ENSE', 'Solicitud Fuera de Área Rechazada', $3)
                "#,
            )
            .bind(target.work_order_id)
            .bind(auth_user.user_id)
            .bind(&log_note)
            .execute(&mut *tx)
            .await;
        }
    }

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("review_outside_ense commit", e))?;

    Ok(serde_json::json!({
        "success": true,
        "processed_count": processed_count,
        "decision": new_status,
    }))
}

pub async fn approve_outside_ense_request(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    payload: Option<Json<ReviewOutsideEnseRequestPayload>>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;
    let (note, expected_map) = match payload {
        Some(Json(p)) => (
            p.note,
            p.expected_order_version.map(|v| HashMap::from([(id, v)])),
        ),
        None => (None, None),
    };
    let val = execute_review_outside_ense_requests(
        pool.as_ref(),
        &auth_user,
        &[id],
        true,
        note.as_deref(),
        expected_map.as_ref(),
    )
    .await?;
    Ok(Json(val))
}

pub async fn reject_outside_ense_request(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<ReviewOutsideEnseRequestPayload>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;
    let expected_map = payload
        .expected_order_version
        .map(|v| HashMap::from([(id, v)]));
    let val = execute_review_outside_ense_requests(
        pool.as_ref(),
        &auth_user,
        &[id],
        false,
        payload.note.as_deref(),
        expected_map.as_ref(),
    )
    .await?;
    Ok(Json(val))
}

pub async fn batch_review_outside_ense_requests(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<BatchReviewOutsideEnseRequestsPayload>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;
    let decision_upper = payload.decision.trim().to_ascii_uppercase();
    let approve = match decision_upper.as_str() {
        "APPROVE" | "APPROVED" | "APROBAR" => true,
        "REJECT" | "REJECTED" | "RECHAZAR" => false,
        _ => {
            return Err((
                StatusCode::BAD_REQUEST,
                "Decisión inválida. Usa APPROVE o REJECT.".to_string(),
            ));
        }
    };
    let val = execute_review_outside_ense_requests(
        pool.as_ref(),
        &auth_user,
        &payload.request_ids,
        approve,
        payload.note.as_deref(),
        payload.expected_order_versions.as_ref(),
    )
    .await?;
    Ok(Json(val))
}

pub async fn cancel_outside_ense_request(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    #[derive(sqlx::FromRow)]
    struct ReqOwnerRow {
        work_order_id: Uuid,
        requested_by_user_id: Uuid,
        status: String,
    }

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("cancel_outside_ense_request begin tx", e))?;

    let row: ReqOwnerRow = sqlx::query_as(
        "SELECT work_order_id, requested_by_user_id, status FROM outside_ense_requests WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("cancel_outside_ense_request lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Solicitud no encontrada".to_string()))?;

    ensure_orders_in_user_scope_conn(&mut tx, &auth_user, &[row.work_order_id]).await?;

    if row.requested_by_user_id != auth_user.user_id && !auth_user.has_perm("can_move_out_of_ense") {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes permiso para cancelar la solicitud de otro usuario.".to_string(),
        ));
    }

    if row.status != "PENDING" {
        return Err((
            StatusCode::CONFLICT,
            format!(
                "Conflicto de estado: esta solicitud ya fue atendida ({}) y no puede cancelarse. Se actualizará la bandeja.",
                row.status
            ),
        ));
    }

    let upd = sqlx::query(
        r#"
        UPDATE outside_ense_requests
        SET status = 'CANCELLED',
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $1 AND status = 'PENDING'
        "#,
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("cancel_outside_ense_request update", e))?;

    if upd.rows_affected() == 0 {
        return Err((
            StatusCode::CONFLICT,
            "Conflicto de estado: la solicitud cambió de estado antes de cancelarse.".to_string(),
        ));
    }

    let _ = sqlx::query(
        r#"
        INSERT INTO work_order_logs (work_order_id, user_id, action_type, title, notes)
        VALUES ($1, $2, 'CANCELACION_SOLICITUD_FUERA_ENSE', 'Solicitud Fuera de ENSE Cancelada', $3)
        "#,
    )
    .bind(row.work_order_id)
    .bind(auth_user.user_id)
    .bind(format!("Solicitud retirada por {} antes de su revisión.", auth_user.full_name))
    .execute(&mut *tx)
    .await;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("cancel_outside_ense_request commit", e))?;

    Ok(Json(serde_json::json!({ "success": true })))
}

pub async fn acknowledge_outside_ense_decisions(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    payload: Option<Json<AcknowledgeOutsideEnseDecisionsPayload>>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    let request_ids = payload.map(|Json(p)| p.request_ids).unwrap_or_default();
    let res = if request_ids.is_empty() {
        sqlx::query(
            r#"
            UPDATE outside_ense_requests
            SET requester_seen_at = CURRENT_TIMESTAMP,
                updated_at = CURRENT_TIMESTAMP
            WHERE requested_by_user_id = $1
              AND requester_seen_at IS NULL
              AND status IN ('APPROVED', 'REJECTED')
            "#,
        )
        .bind(auth_user.user_id)
        .execute(pool.as_ref())
        .await
    } else {
        sqlx::query(
            r#"
            UPDATE outside_ense_requests
            SET requester_seen_at = CURRENT_TIMESTAMP,
                updated_at = CURRENT_TIMESTAMP
            WHERE requested_by_user_id = $1
              AND requester_seen_at IS NULL
              AND status IN ('APPROVED', 'REJECTED')
              AND id = ANY($2)
            "#,
        )
        .bind(auth_user.user_id)
        .bind(&request_ids)
        .execute(pool.as_ref())
        .await
    }
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Error marcando notificaciones como leídas: {}", e)))?;

    Ok(Json(serde_json::json!({
        "success": true,
        "updated_count": res.rows_affected(),
    })))
}
