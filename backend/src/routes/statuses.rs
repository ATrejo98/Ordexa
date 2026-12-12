use axum::{
    extract::{Path, State},
    http::StatusCode,
    Extension, Json,
};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

use crate::auth::{require_global_scope, require_governance_admin, require_perm, AuthenticatedUser};

use crate::models::{
    CreateCatalogStatusRequest, CreateJantrarOrderStatusRequest, ExternalStatusMappingView,
    JantrarOrderStatus, MctTrackingStatus, SaveExternalStatusMappingRequest,
    UpdateCatalogStatusRequest, UpdateJantrarOrderStatusRequest,
};

/// Helper compartido para normalizar un texto en un código único de catálogo (ej: "Sin Cobertura" -> "SIN_COBERTURA")
pub fn normalize_catalog_code(name: &str, fallback: &str) -> String {
    let mut normalized = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            'á' | 'Á' => normalized.push('A'),
            'é' | 'É' => normalized.push('E'),
            'í' | 'Í' => normalized.push('I'),
            'ó' | 'Ó' => normalized.push('O'),
            'ú' | 'Ú' | 'ü' | 'Ü' => normalized.push('U'),
            'ñ' | 'Ñ' => normalized.push('N'),
            c if c.is_ascii_alphanumeric() => normalized.push(c.to_ascii_uppercase()),
            ' ' | '-' | '/' | '.' | '_'
                if !normalized.ends_with('_') && !normalized.is_empty() => {
                    normalized.push('_');
                }
            _ => {}
        }
    }
    let trimmed = normalized.trim_matches('_');
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

/// Helper para normalizar un texto en un código de estado (ej: "Sin Cobertura" -> "SIN_COBERTURA")
fn generate_status_code(name: &str) -> String {
    normalize_catalog_code(name, "ESTADO_MCT")
}

/// Listar todas las situaciones MCT con el conteo de órdenes asociadas
pub async fn list_statuses(
    State(pool): State<Option<Arc<PgPool>>>,
) -> Result<Json<Vec<MctTrackingStatus>>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    let statuses = sqlx::query_as::<_, MctTrackingStatus>(
        r#"
        SELECT 
            s.id, 
            s.code, 
            s.name, 
            s.color_hex, 
            s.is_final, 
            s.sort_order, 
            s.target_tab,
            COALESCE(
                (SELECT COUNT(*) FROM work_orders wo WHERE wo.mct_status_id = s.id),
                0
            )::int8 AS orders_count,
            s.created_at 
        FROM mct_tracking_statuses s
        ORDER BY s.sort_order ASC, s.name ASC
        "#,
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("list_statuses", e))?;

    Ok(Json(statuses))
}

/// Crear una nueva situación MCT en el catálogo
pub async fn create_status(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<CreateCatalogStatusRequest>,
) -> Result<Json<MctTrackingStatus>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_catalog_mct_statuses",
        "No tienes permiso para crear estados en Catálogos Maestros.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo cuentas con alcance global en todas las bases y sistemas pueden crear estados MCT globales.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "El nombre de la situación es obligatorio".to_string()));
    }

    // Código: si viene en el payload se limpia; si no, se genera a partir del nombre
    let mut code = match payload.code {
        Some(ref c) if !c.trim().is_empty() => generate_status_code(c.trim()),
        _ => generate_status_code(&name),
    };

    // Asegurar unicidad del código si ya existe
    let existing_code_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM mct_tracking_statuses WHERE code = $1"
    )
    .bind(&code)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("create_status check duplicate", e))?;

    if existing_code_count > 0 {
        code = format!("{}_{}", code, Uuid::new_v4().to_string()[..4].to_uppercase());
    }

    let color_hex = payload.color_hex.unwrap_or_else(|| "#0080FF".to_string());
    let is_final = payload.is_final.unwrap_or(false);

    // Calcular sort_order si no se especifica
    let sort_order = match payload.sort_order {
        Some(order) => order,
        None => {
            let max_order: Option<i32> = sqlx::query_scalar(
                "SELECT MAX(sort_order) FROM mct_tracking_statuses"
            )
            .fetch_one(pool.as_ref())
            .await
            .map_err(|e| crate::errors::db_err("create_status max sort_order", e))?;

            max_order.unwrap_or(0) + 10
        }
    };

    let target_tab = match payload.target_tab.as_deref() {
        Some("EN_EJECUCION") => "EN_EJECUCION",
        Some("EJECUTADA") => "EJECUTADA",
        Some("ANULADA") => "ANULADA",
        _ => "ABIERTA",
    };

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("create_status begin tx", e))?;

    let status = sqlx::query_as::<_, MctTrackingStatus>(
        r#"
        INSERT INTO mct_tracking_statuses (code, name, color_hex, is_final, sort_order, target_tab)
        VALUES ($1, $2, $3, $4, $5, $6)
        RETURNING id, code, name, color_hex, is_final, sort_order, target_tab, 0::int8 AS orders_count, created_at
        "#,
    )
    .bind(&code)
    .bind(&name)
    .bind(&color_hex)
    .bind(is_final)
    .bind(sort_order)
    .bind(target_tab)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err_with_conflict("create_status", "Ya existe una situación MCT con ese código o nombre", e))?;

    let details = format!("Se creó la situación MCT '{}' ({}).", status.name, status.code);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "CATALOGOS",
            action_type: "SITUACION_MCT_CREADA",
            title: "Situación MCT creada",
            details: Some(&details),
            target_label: Some(&status.code),
            after_data: Some(serde_json::json!({
                "id": status.id,
                "code": &status.code,
                "name": &status.name,
                "target_tab": &status.target_tab,
                "is_final": status.is_final,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("create_status commit", e))?;

    Ok(Json(status))
}

/// Actualizar una situación MCT existente
pub async fn update_status(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<UpdateCatalogStatusRequest>,
) -> Result<Json<MctTrackingStatus>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_catalog_mct_statuses",
        "No tienes permiso para modificar estados en Catálogos Maestros.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo cuentas con alcance global pueden modificar estados MCT globales.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "El nombre de la situación es obligatorio".to_string()));
    }

    let before_row = sqlx::query_as::<_, (String, String, String, bool)>(
        "SELECT code, name, target_tab, is_final FROM mct_tracking_statuses WHERE id = $1"
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("update_status lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Situación MCT no encontrada".to_string()))?;

    let color_hex = if payload.color_hex.trim().is_empty() {
        "#0080FF".to_string()
    } else {
        payload.color_hex.trim().to_string()
    };

    let target_tab = match payload.target_tab.as_deref() {
        Some("EN_EJECUCION") => "EN_EJECUCION",
        Some("EJECUTADA") => "EJECUTADA",
        Some("ANULADA") => "ANULADA",
        _ => "ABIERTA",
    };

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("update_status begin tx", e))?;

    let updated = sqlx::query_as::<_, MctTrackingStatus>(
        r#"
        UPDATE mct_tracking_statuses
        SET name = $1,
            color_hex = $2,
            is_final = $3,
            sort_order = $4,
            target_tab = $5
        WHERE id = $6
        RETURNING 
            id, 
            code, 
            name, 
            color_hex, 
            is_final, 
            sort_order, 
            target_tab,
            COALESCE(
                (SELECT COUNT(*) FROM work_orders wo WHERE wo.mct_status_id = $6),
                0
            )::int8 AS orders_count,
            created_at
        "#,
    )
    .bind(&name)
    .bind(&color_hex)
    .bind(payload.is_final)
    .bind(payload.sort_order)
    .bind(target_tab)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("update_status", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Situación MCT no encontrada".to_string()))?;

    let details = format!("Se actualizó la situación MCT '{}' ({}).", updated.name, updated.code);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "CATALOGOS",
            action_type: "SITUACION_MCT_EDITADA",
            title: "Situación MCT actualizada",
            details: Some(&details),
            target_label: Some(&updated.code),
            before_data: Some(serde_json::json!({
                "code": &before_row.0,
                "name": &before_row.1,
                "target_tab": &before_row.2,
                "is_final": before_row.3,
            })),
            after_data: Some(serde_json::json!({
                "code": &updated.code,
                "name": &updated.name,
                "target_tab": &updated.target_tab,
                "is_final": updated.is_final,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("update_status commit", e))?;

    Ok(Json(updated))
}

/// Eliminar una situación MCT (etiqueta operativa opcional)
pub async fn delete_status(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_catalog_mct_statuses",
        "No tienes permiso para eliminar estados en Catálogos Maestros.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo cuentas con alcance global pueden eliminar estados MCT globales.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("delete_status begin tx", e))?;

    // 1. Verificar que la etiqueta exista
    let existing = sqlx::query_as::<_, (Uuid, String, String)>(
        "SELECT id, code, name FROM mct_tracking_statuses WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("delete_status lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Situación MCT no encontrada".to_string()))?;

    // 2. Desvincular referencias heredadas en mapeos externos y limpiar etiqueta en órdenes
    sqlx::query("UPDATE external_status_mappings SET mct_status_id = NULL WHERE mct_status_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_status unlink mappings", e))?;

    sqlx::query("UPDATE work_orders SET mct_status_id = NULL WHERE mct_status_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_status unlink orders", e))?;

    // 3. Eliminar etiqueta MCT del catálogo
    sqlx::query("DELETE FROM mct_tracking_statuses WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_status delete", e))?;

    let details = format!("Se eliminó la situación MCT '{}' ({}).", existing.2, existing.1);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "CATALOGOS",
            action_type: "SITUACION_MCT_ELIMINADA",
            title: "Situación MCT eliminada",
            details: Some(&details),
            target_label: Some(&existing.1),
            before_data: Some(serde_json::json!({
                "id": existing.0,
                "code": &existing.1,
                "name": &existing.2,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("delete_status commit", e))?;

    Ok(StatusCode::NO_CONTENT)
}

// ==========================================
// CATÁLOGO DE ESTADOS DE ORDEN EN JANTRAR
// ==========================================

/// Listar todos los estados de orden creados en JANTRAR con conteos de mapeos y órdenes
pub async fn list_jantrar_statuses(
    State(pool): State<Option<Arc<PgPool>>>,
) -> Result<Json<Vec<JantrarOrderStatus>>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    let rows = sqlx::query_as::<_, JantrarOrderStatus>(
        r#"
        WITH wo_status_agg AS (
            SELECT
                COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS') AS norm_sys,
                UPPER(TRIM(wo.jireh_official_status)) AS norm_st,
                COUNT(*)::int8 AS cnt
            FROM work_orders wo
            WHERE NOT wo.is_excluded_from_ense
            GROUP BY 1, 2
        ),
        esm_counts AS (
            SELECT
                esm.jantrar_status_id,
                COUNT(DISTINCT esm.id)::int8 AS mapped_external_statuses_count,
                COALESCE(SUM(wsa.cnt), 0)::int8 AS orders_count
            FROM external_status_mappings esm
            LEFT JOIN wo_status_agg wsa
                   ON wsa.norm_sys = UPPER(TRIM(esm.source_system))
                  AND wsa.norm_st = UPPER(TRIM(esm.external_status_name))
            WHERE esm.jantrar_status_id IS NOT NULL
            GROUP BY esm.jantrar_status_id
        )
        SELECT 
            jos.id,
            jos.code,
            jos.name,
            jos.color_hex,
            jos.target_tab,
            jos.description,
            jos.is_system,
            jos.sort_order,
            jos.created_at,
            jos.updated_at,
            COALESCE(ec.mapped_external_statuses_count, 0)::int8 AS mapped_external_statuses_count,
            COALESCE(ec.orders_count, 0)::int8 AS orders_count
        FROM jantrar_order_statuses jos
        LEFT JOIN esm_counts ec ON ec.jantrar_status_id = jos.id
        ORDER BY jos.sort_order ASC, jos.name ASC
        "#
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("list_jantrar_statuses", e))?;

    Ok(Json(rows))
}

/// Crear un nuevo estado de orden en JANTRAR
pub async fn create_jantrar_status(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<CreateJantrarOrderStatusRequest>,
) -> Result<(StatusCode, Json<JantrarOrderStatus>), (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para modificar estados operativos en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let name = payload.name.trim();
    if name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "El nombre del estado es obligatorio".to_string()));
    }

    let code = payload.code
        .map(|c| c.trim().to_uppercase())
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| generate_status_code(name));

    let color_hex = payload.color_hex.unwrap_or_else(|| "#3B82F6".to_string());
    let target_tab = match payload.target_tab.trim().to_uppercase().as_str() {
        "ABIERTA" => "ABIERTA",
        "EJECUTADA" => "EJECUTADA",
        "ANULADA" => "ANULADA",
        _ => return Err((StatusCode::BAD_REQUEST, "Pestaña destino no válida. Opciones: ABIERTA, EJECUTADA, ANULADA".to_string())),
    };

    let sort_order = payload.sort_order.unwrap_or(10);

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("create_jantrar_status begin tx", e))?;

    let row = sqlx::query_as::<_, JantrarOrderStatus>(
        r#"
        INSERT INTO jantrar_order_statuses (code, name, color_hex, target_tab, description, is_system, sort_order)
        VALUES ($1, $2, $3, $4, $5, false, $6)
        RETURNING id, code, name, color_hex, target_tab, description, is_system, sort_order, created_at, updated_at, 0::int8 AS mapped_external_statuses_count, 0::int8 AS orders_count
        "#
    )
    .bind(&code)
    .bind(name)
    .bind(&color_hex)
    .bind(target_tab)
    .bind(payload.description)
    .bind(sort_order)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err_with_conflict("create_jantrar_status", "Ya existe un estado JANTRAR con ese código o nombre", e))?;

    let details = format!("Se creó el estado operativo JANTRAR '{}' ({}) en pestaña {}.", row.name, row.code, row.target_tab);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "ESTADO_JANTRAR_CREADO",
            title: "Estado JANTRAR creado",
            details: Some(&details),
            target_label: Some(&row.code),
            after_data: Some(serde_json::json!({
                "id": row.id,
                "code": &row.code,
                "name": &row.name,
                "target_tab": &row.target_tab,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("create_jantrar_status commit", e))?;

    Ok((StatusCode::CREATED, Json(row)))
}

/// Actualizar un estado de orden de JANTRAR
pub async fn update_jantrar_status(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<UpdateJantrarOrderStatusRequest>,
) -> Result<StatusCode, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para modificar estados operativos en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let existing = sqlx::query_as::<_, (bool, String, String, String)>(
        "SELECT is_system, target_tab, code, name FROM jantrar_order_statuses WHERE id = $1"
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("update_jantrar_status lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Estado no encontrado".to_string()))?;

    let name = payload.name.as_deref().unwrap_or("").trim();
    if name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "El nombre del estado no puede estar vacío".to_string()));
    }

    let target_tab = if existing.0 {
        existing.1.clone()
    } else if let Some(tt) = payload.target_tab.as_deref() {
        match tt.trim().to_uppercase().as_str() {
            "ABIERTA" | "EJECUTADA" | "ANULADA" => tt.trim().to_uppercase(),
            _ => return Err((StatusCode::BAD_REQUEST, "Pestaña destino no válida".to_string())),
        }
    } else {
        existing.1.clone()
    };

    let color_hex = payload.color_hex.unwrap_or_else(|| "#3B82F6".to_string());
    let sort_order = payload.sort_order.unwrap_or(10);

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("update_jantrar_status begin tx", e))?;

    sqlx::query(
        r#"
        UPDATE jantrar_order_statuses
        SET name = $1, color_hex = $2, target_tab = $3, description = $4, sort_order = $5, updated_at = CURRENT_TIMESTAMP
        WHERE id = $6
        "#
    )
    .bind(name)
    .bind(color_hex)
    .bind(&target_tab)
    .bind(payload.description)
    .bind(sort_order)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("update_jantrar_status", e))?;

    // Sincronizar operational_category en external_status_mappings asociados
    sqlx::query(
        "UPDATE external_status_mappings SET operational_category = $1 WHERE jantrar_status_id = $2"
    )
    .bind(&target_tab)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("update_jantrar_status sync mappings", e))?;

    let details = format!("Se actualizó el estado operativo JANTRAR '{}' ({}).", name, existing.2);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "ESTADO_JANTRAR_EDITADO",
            title: "Estado JANTRAR actualizado",
            details: Some(&details),
            target_label: Some(&existing.2),
            before_data: Some(serde_json::json!({
                "code": &existing.2,
                "name": &existing.3,
                "target_tab": &existing.1,
            })),
            after_data: Some(serde_json::json!({
                "code": &existing.2,
                "name": name,
                "target_tab": &target_tab,
            })),
            ..Default::default()
        },
    )
    .await?;

    crate::db::sync_resolved_tabs_all(&mut *tx).await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("update_jantrar_status commit", e))?;

    Ok(StatusCode::OK)
}

/// Eliminar un estado de orden de JANTRAR
pub async fn delete_jantrar_status(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para eliminar estados operativos en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let existing = sqlx::query_as::<_, (bool, String, String, String)>(
        "SELECT is_system, code, name, target_tab FROM jantrar_order_statuses WHERE id = $1"
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_jantrar_status lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Estado no encontrado".to_string()))?;

    if existing.0 {
        return Err((StatusCode::BAD_REQUEST, "No se pueden eliminar los estados base del sistema".to_string()));
    }

    let mappings_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM external_status_mappings WHERE jantrar_status_id = $1"
    )
    .bind(id)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_jantrar_status check mappings", e))?;

    if mappings_count > 0 {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("No se puede eliminar porque está vinculado a {} estado(s) de sistemas externos. Desvincúlelos primero.", mappings_count)
        ));
    }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("delete_jantrar_status begin tx", e))?;

    sqlx::query("DELETE FROM jantrar_order_statuses WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_jantrar_status", e))?;

    let details = format!("Se eliminó el estado operativo JANTRAR '{}' ({}).", existing.2, existing.1);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "ESTADO_JANTRAR_ELIMINADO",
            title: "Estado JANTRAR eliminado",
            details: Some(&details),
            target_label: Some(&existing.1),
            before_data: Some(serde_json::json!({
                "id": id,
                "code": &existing.1,
                "name": &existing.2,
                "target_tab": &existing.3,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("delete_jantrar_status commit", e))?;

    Ok(StatusCode::NO_CONTENT)
}

// ==========================================
// HOMOLOGACIÓN DE ESTADOS EXTERNOS
// ==========================================

/// Listar todas las homologaciones de estados detectados por sistema
pub async fn list_status_mappings(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<Vec<ExternalStatusMappingView>>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    let wo_scope = format!(
        "{} {}",
        auth_user.sql_base_scope_clause("wo.base_id"),
        auth_user.sql_system_scope_clause("wo.source_system")
    );
    let esm_sys_scope = auth_user.sql_system_scope_clause("esm.source_system");
    let query_str = format!(
        r#"
        SELECT 
            esm.id,
            esm.source_system,
            esm.external_status_name,
            COALESCE(
                (SELECT COUNT(*) FROM work_orders wo 
                 WHERE UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS'))) = UPPER(TRIM(esm.source_system))
                   AND UPPER(TRIM(wo.jireh_official_status)) = UPPER(TRIM(esm.external_status_name))
                   AND NOT wo.is_excluded_from_ense
                   {}),
                0
            )::int8 AS orders_count,
            COALESCE(jos.target_tab, esm.operational_category) AS operational_category,
            esm.jantrar_status_id,
            jos.name AS jantrar_status_name,
            jos.code AS jantrar_status_code,
            jos.color_hex AS jantrar_status_color,
            COALESCE(jos.target_tab, esm.operational_category) AS target_tab
        FROM external_status_mappings esm
        LEFT JOIN jantrar_order_statuses jos ON jos.id = esm.jantrar_status_id
        WHERE TRUE {}
        ORDER BY esm.source_system ASC, esm.external_status_name ASC
        "#,
        wo_scope, esm_sys_scope
    );
    let rows = sqlx::query_as::<_, ExternalStatusMappingView>(&query_str)
        .fetch_all(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("list_status_mappings", e))?;

    Ok(Json(rows))
}

/// Guardar o actualizar la clasificación operativa de un estado externo
pub async fn save_status_mapping(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<SaveExternalStatusMappingRequest>,
) -> Result<StatusCode, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para homologar estados externos en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let source_system = payload.source_system.trim().to_uppercase();
    let external_status = payload.external_status_name.trim().to_uppercase();
    if source_system.is_empty() || external_status.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Sistema y estado de origen son obligatorios".to_string()));
    }

    let prev_mapping: Option<Option<Uuid>> = sqlx::query_scalar(
        "SELECT jantrar_status_id FROM external_status_mappings WHERE source_system = $1 AND external_status_name = $2"
    )
    .bind(&source_system)
    .bind(&external_status)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("save_status_mapping prev lookup", e))?;

    let (jantrar_status_id, target_tab) = if let Some(js_id) = payload.jantrar_status_id {
        let tt = sqlx::query_scalar::<_, String>(
            "SELECT target_tab FROM jantrar_order_statuses WHERE id = $1"
        )
        .bind(js_id)
        .fetch_optional(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("save_status_mapping jantrar lookup", e))?;
        (Some(js_id), tt)
    } else {
        (None, None)
    };

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("save_status_mapping begin tx", e))?;

    // Upsert en external_status_mappings
    sqlx::query(
        r#"
        INSERT INTO external_status_mappings (source_system, external_status_name, jantrar_status_id, operational_category, updated_at)
        VALUES ($1, $2, $3, $4, CURRENT_TIMESTAMP)
        ON CONFLICT (source_system, external_status_name) DO UPDATE
        SET jantrar_status_id = EXCLUDED.jantrar_status_id,
            operational_category = EXCLUDED.operational_category,
            updated_at = CURRENT_TIMESTAMP
        "#,
    )
    .bind(&source_system)
    .bind(&external_status)
    .bind(jantrar_status_id)
    .bind(&target_tab)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("save_status_mapping upsert", e))?;

    let details = format!(
        "Se homologó el estado '{}' ({}) -> pestaña {:?}.",
        external_status, source_system, target_tab
    );
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "ESTADO_EXTERNO_HOMOLOGADO",
            title: "Homologación de estado externo actualizada",
            details: Some(&details),
            source_system: Some(&source_system),
            target_label: Some(&external_status),
            before_data: prev_mapping.map(|prev_id| serde_json::json!({
                "jantrar_status_id": prev_id,
            })),
            after_data: Some(serde_json::json!({
                "source_system": &source_system,
                "external_status_name": &external_status,
                "jantrar_status_id": jantrar_status_id,
                "target_tab": &target_tab,
            })),
            ..Default::default()
        },
    )
    .await?;

    crate::db::sync_resolved_tabs_all(&mut *tx).await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("save_status_mapping commit", e))?;

    Ok(StatusCode::OK)
}

/// Desclasificar un estado externo
pub async fn delete_status_mapping(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para eliminar homologaciones en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let prev = sqlx::query_as::<_, (String, String, Option<Uuid>)>(
        "SELECT source_system, external_status_name, jantrar_status_id FROM external_status_mappings WHERE id = $1"
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_status_mapping lookup", e))?;

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("delete_status_mapping begin tx", e))?;

    // Poner jantrar_status_id = NULL, operational_category = NULL
    sqlx::query("UPDATE external_status_mappings SET jantrar_status_id = NULL, operational_category = NULL, updated_at = CURRENT_TIMESTAMP WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_status_mapping", e))?;

    if let Some((src_sys, ext_name, prev_js)) = prev {
        let details = format!("Se desclasificó el estado externo '{}' ({}).", ext_name, src_sys);
        crate::audit::log_actor_event_tx(
            &mut tx,
            &auth_user,
            crate::audit::ActivityEvent {
                module: "GOBERNANZA",
                action_type: "ESTADO_EXTERNO_DESCLASIFICADO",
                title: "Estado externo desclasificado",
                details: Some(&details),
                source_system: Some(&src_sys),
                target_label: Some(&ext_name),
                before_data: Some(serde_json::json!({
                    "id": id,
                    "jantrar_status_id": prev_js,
                })),
                ..Default::default()
            },
        )
        .await?;
    }

    crate::db::sync_resolved_tabs_all(&mut *tx).await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("delete_status_mapping commit", e))?;

    Ok(StatusCode::NO_CONTENT)
}

/// Limpiar estados externos obsoletos sin órdenes asociadas
pub async fn purge_unused_status_mappings(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<StatusCode, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para depurar homologaciones en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("purge_unused_status_mappings begin tx", e))?;

    let res = sqlx::query(
        r#"
        DELETE FROM external_status_mappings esm
        WHERE NOT EXISTS (
            SELECT 1 FROM work_orders wo
            WHERE UPPER(TRIM(COALESCE(wo.source_system, 'JIREH_SPS'))) = UPPER(TRIM(esm.source_system))
              AND UPPER(TRIM(wo.jireh_official_status)) = UPPER(TRIM(esm.external_status_name))
        )
        "#,
    )
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("purge_unused_status_mappings", e))?;

    let details = format!("Se depuraron {} registro(s) obsoleto(s) de estados externos sin órdenes.", res.rows_affected());
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "ESTADOS_EXTERNOS_DEPURADOS",
            title: "Depuración de estados externos huérfanos",
            details: Some(&details),
            after_data: Some(serde_json::json!({
                "purged_count": res.rows_affected(),
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("purge_unused_status_mappings commit", e))?;

    Ok(StatusCode::OK)
}
