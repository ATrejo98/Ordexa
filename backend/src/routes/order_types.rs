use axum::{
    extract::{Path, State},
    http::StatusCode,
    Extension, Json,
};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

use crate::auth::{require_global_scope, require_perm, AuthenticatedUser};

use crate::models::{
    BatchDeleteOrderTypesRequest, BatchDeleteOrderTypesResponse, CreateOperationSubcategoryRequest,
    EnableOrderTypeByNameRequest, OperationSubcategory, OrderTypeConfig,
    UpdateOperationSubcategoryRequest, UpdateOrderTypeCategoryRequest, UpdateOrderTypeRequest,
    UpdateOrderTypeUnifiedTypeRequest,
};

pub async fn list_order_types(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<Vec<OrderTypeConfig>>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    let wo_scope = format!(
        "{} {}",
        auth_user.sql_base_scope_clause("wo.base_id"),
        auth_user.sql_system_scope_clause("wo.source_system")
    );
    let query_str = format!(
        r#"
        WITH wo_agg AS (
            SELECT
                UPPER(TRIM(wo.order_type)) AS ot_key,
                COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS') AS src_sys,
                COUNT(*)::BIGINT AS cnt
            FROM work_orders wo
            WHERE TRUE {}
            GROUP BY 1, 2
        )
        SELECT 
            otc.id, 
            otc.name, 
            otc.is_ense_applicable, 
            otc.operation_category, 
            otc.unified_type_name,
            otc.description, 
            otc.created_at, 
            otc.updated_at,
            STRING_AGG(DISTINCT COALESCE(wa.src_sys, 'JIREH_SPS'), ', ') AS source_systems,
            COALESCE(SUM(wa.cnt), 0)::BIGINT AS orders_count
        FROM order_type_configs otc
        LEFT JOIN wo_agg wa ON wa.ot_key = UPPER(TRIM(otc.name))
        GROUP BY otc.id, otc.name, otc.is_ense_applicable, otc.operation_category, otc.unified_type_name, otc.description, otc.created_at, otc.updated_at
        ORDER BY otc.is_ense_applicable DESC, orders_count DESC, otc.name ASC
        "#,
        wo_scope
    );
    let types = sqlx::query_as::<_, OrderTypeConfig>(&query_str)
        .fetch_all(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("list_order_types", e))?;

    Ok(Json(types))
}

pub async fn update_order_type(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<UpdateOrderTypeRequest>,
) -> Result<Json<OrderTypeConfig>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_catalog_order_types",
        "No tienes permiso para modificar tipos de orden en Catálogos Maestros.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo cuentas con alcance global en todas las bases y sistemas pueden modificar tipos de orden globales.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let before_ot = sqlx::query_as::<_, (String, bool, Option<String>)>(
        "SELECT name, is_ense_applicable, operation_category FROM order_type_configs WHERE id = $1"
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("update_order_type lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Tipo de orden no encontrado".to_string()))?;

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("update_order_type begin tx", e))?;

    let unified_val = payload
        .unified_type_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let updated = sqlx::query_as::<_, OrderTypeConfig>(
        r#"
        UPDATE order_type_configs
        SET is_ense_applicable = $1,
            operation_category = COALESCE($2, operation_category),
            description = COALESCE($3, description),
            unified_type_name = COALESCE($4, unified_type_name),
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $5
        RETURNING id, name, is_ense_applicable, operation_category, unified_type_name, description, created_at, updated_at, NULL::text AS source_systems, NULL::bigint AS orders_count
        "#,
    )
    .bind(payload.is_ense_applicable)
    .bind(payload.operation_category)
    .bind(payload.description)
    .bind(unified_val)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("update_order_type", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Tipo de orden no encontrado".to_string()))?;

    let details = format!(
        "Se actualizó el tipo de orden '{}' (ENSE: {}, categoría: {:?}).",
        updated.name, updated.is_ense_applicable, updated.operation_category
    );
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "CATALOGOS",
            action_type: "TIPO_ORDEN_EDITADO",
            title: "Configuración de tipo de orden actualizada",
            details: Some(&details),
            target_label: Some(&updated.name),
            before_data: Some(serde_json::json!({
                "name": &before_ot.0,
                "is_ense_applicable": before_ot.1,
                "operation_category": &before_ot.2,
            })),
            after_data: Some(serde_json::json!({
                "name": &updated.name,
                "is_ense_applicable": updated.is_ense_applicable,
                "operation_category": &updated.operation_category,
            })),
            ..Default::default()
        },
    )
    .await?;

    crate::db::sync_resolved_category_for_order_type(
        &mut *tx,
        &updated.name,
        updated.operation_category.as_deref(),
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("update_order_type commit", e))?;

    Ok(Json(updated))
}

pub async fn update_order_type_category(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<UpdateOrderTypeCategoryRequest>,
) -> Result<Json<OrderTypeConfig>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_catalog_order_types",
        "No tienes permiso para categorizar tipos de orden en Catálogos Maestros.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo cuentas con alcance global pueden categorizar tipos de orden globales.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let prev_cat: Option<Option<String>> = sqlx::query_scalar(
        "SELECT operation_category FROM order_type_configs WHERE id = $1"
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("update_order_type_category lookup", e))?;

    let cat_val = payload
        .category
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && *s != "SIN_CATEGORIA");

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("update_order_type_category begin tx", e))?;

    let updated = sqlx::query_as::<_, OrderTypeConfig>(
        r#"
        UPDATE order_type_configs
        SET operation_category = $1,
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $2
        RETURNING id, name, is_ense_applicable, operation_category, unified_type_name, description, created_at, updated_at, NULL::text AS source_systems, NULL::bigint AS orders_count
        "#,
    )
    .bind(cat_val)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("update_order_type_category", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Tipo de orden no encontrado".to_string()))?;

    let details = format!(
        "Se clasificó el tipo de orden '{}' en categoría {:?}.",
        updated.name, updated.operation_category
    );
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "CATALOGOS",
            action_type: "TIPO_ORDEN_CATEGORIZADO",
            title: "Categoría de tipo de orden actualizada",
            details: Some(&details),
            target_label: Some(&updated.name),
            before_data: prev_cat.map(|c| serde_json::json!({ "operation_category": c })),
            after_data: Some(serde_json::json!({ "operation_category": &updated.operation_category })),
            ..Default::default()
        },
    )
    .await?;

    crate::db::sync_resolved_category_for_order_type(&mut *tx, &updated.name, cat_val).await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("update_order_type_category commit", e))?;

    Ok(Json(updated))
}

pub async fn update_order_type_unified_type(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<UpdateOrderTypeUnifiedTypeRequest>,
) -> Result<Json<OrderTypeConfig>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_catalog_order_types",
        "No tienes permiso para homologar tipos de orden en Catálogos Maestros.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo cuentas con alcance global pueden homologar tipos de orden globales.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let clean_unified = payload
        .unified_type_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let Some(val) = clean_unified
        && val.chars().count() > 120
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "El tipo unificado ORDEXA no puede superar los 120 caracteres.".to_string(),
        ));
    }

    let prev_val: Option<Option<String>> = sqlx::query_scalar(
        "SELECT unified_type_name FROM order_type_configs WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("update_order_type_unified_type lookup", e))?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("update_order_type_unified_type begin tx", e))?;

    let updated = sqlx::query_as::<_, OrderTypeConfig>(
        r#"
        UPDATE order_type_configs
        SET unified_type_name = $1,
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $2
        RETURNING id, name, is_ense_applicable, operation_category, unified_type_name, description, created_at, updated_at, NULL::text AS source_systems, NULL::bigint AS orders_count
        "#,
    )
    .bind(clean_unified)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("update_order_type_unified_type", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Tipo de orden no encontrado".to_string()))?;

    let details = format!(
        "Se homologó '{}' bajo el tipo unificado ORDEXA {:?}.",
        updated.name, updated.unified_type_name
    );
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "CATALOGOS",
            action_type: "TIPO_ORDEN_HOMOLOGADO",
            title: "Tipo unificado ORDEXA actualizado",
            details: Some(&details),
            target_label: Some(&updated.name),
            before_data: prev_val.map(|v| serde_json::json!({ "unified_type_name": v })),
            after_data: Some(serde_json::json!({ "unified_type_name": &updated.unified_type_name })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("update_order_type_unified_type commit", e))?;

    Ok(Json(updated))
}

pub async fn enable_order_type_by_name(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<EnableOrderTypeByNameRequest>,
) -> Result<Json<OrderTypeConfig>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_catalog_order_types",
        "No tienes permiso para habilitar tipos de orden en Catálogos Maestros.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo cuentas con alcance global pueden habilitar tipos de orden globales.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let clean_name = payload.name.trim().to_uppercase();
    if clean_name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "El nombre del tipo de orden no puede estar vacío".to_string()));
    }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("enable_order_type_by_name begin tx", e))?;

    let record = sqlx::query_as::<_, OrderTypeConfig>(
        r#"
        INSERT INTO order_type_configs (name, is_ense_applicable, description)
        VALUES ($1, $2, 'Habilitado desde vista previa')
        ON CONFLICT (name) DO UPDATE 
        SET is_ense_applicable = EXCLUDED.is_ense_applicable, 
            updated_at = CURRENT_TIMESTAMP
        RETURNING id, name, is_ense_applicable, operation_category, unified_type_name, description, created_at, updated_at, NULL::text AS source_systems, NULL::bigint AS orders_count
        "#,
    )
    .bind(&clean_name)
    .bind(payload.is_ense_applicable)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("enable_order_type_by_name", e))?;

    let details = format!(
        "Se configuró '{}' con is_ense_applicable={}.",
        record.name, record.is_ense_applicable
    );
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "CATALOGOS",
            action_type: "TIPO_ORDEN_HABILITADO",
            title: "Tipo de orden habilitado/actualizado",
            details: Some(&details),
            target_label: Some(&record.name),
            after_data: Some(serde_json::json!({
                "id": record.id,
                "name": &record.name,
                "is_ense_applicable": record.is_ense_applicable,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("enable_order_type_by_name commit", e))?;

    Ok(Json(record))
}

pub async fn delete_order_type(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_catalog_order_types",
        "No tienes permiso para eliminar tipos de orden en Catálogos Maestros.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo cuentas con alcance global pueden eliminar tipos de orden globales.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let ot = sqlx::query_as::<_, OrderTypeConfig>(
        "SELECT id, name, is_ense_applicable, operation_category, unified_type_name, description, created_at, updated_at, NULL::text AS source_systems, NULL::bigint AS orders_count FROM order_type_configs WHERE id = $1"
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_order_type lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Tipo de orden no encontrado".to_string()))?;

    let orders_count = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM work_orders WHERE UPPER(TRIM(order_type)) = UPPER(TRIM($1))"
    )
    .bind(&ot.name)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_order_type check orders", e))?;

    if orders_count > 0 {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "No se puede eliminar la labor '{}' porque tiene {} orden(es) de trabajo asociadas. Debe depurar o reasignar las órdenes antes de eliminarla.",
                ot.name, orders_count
            ),
        ));
    }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("delete_order_type begin tx", e))?;

    sqlx::query("DELETE FROM order_type_configs WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_order_type", e))?;

    let details = format!("Se eliminó el tipo de orden '{}'.", ot.name);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "CATALOGOS",
            action_type: "TIPO_ORDEN_ELIMINADO",
            title: "Tipo de orden eliminado",
            details: Some(&details),
            target_label: Some(&ot.name),
            before_data: Some(serde_json::json!({
                "id": ot.id,
                "name": &ot.name,
                "operation_category": &ot.operation_category,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("delete_order_type commit", e))?;

    Ok(StatusCode::NO_CONTENT)
}

pub async fn batch_delete_order_types(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<BatchDeleteOrderTypesRequest>,
) -> Result<Json<BatchDeleteOrderTypesResponse>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_catalog_order_types",
        "No tienes permiso para eliminar tipos de orden en Catálogos Maestros.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo cuentas con alcance global pueden eliminar tipos de orden globales.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    if payload.ids.is_empty() {
        return Ok(Json(BatchDeleteOrderTypesResponse {
            deleted_count: 0,
            skipped_count: 0,
        }));
    }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("batch_delete_order_types begin tx", e))?;

    let res = sqlx::query(
        r#"
        DELETE FROM order_type_configs
        WHERE id = ANY($1)
          AND NOT EXISTS (
              SELECT 1 FROM work_orders wo
              WHERE UPPER(TRIM(wo.order_type)) = UPPER(TRIM(order_type_configs.name))
          )
        "#
    )
    .bind(&payload.ids)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("batch_delete_order_types", e))?;

    let deleted_count = res.rows_affected();
    let skipped_count = payload.ids.len() as u64 - deleted_count;

    if deleted_count > 0 {
        let details = format!("Se eliminaron {} tipos de orden (omitidos por uso: {}).", deleted_count, skipped_count);
        crate::audit::log_actor_event_tx(
            &mut tx,
            &auth_user,
            crate::audit::ActivityEvent {
                module: "CATALOGOS",
                action_type: "TIPOS_ORDEN_DEPURADOS_LOTE",
                title: "Eliminación masiva de tipos de orden",
                details: Some(&details),
                after_data: Some(serde_json::json!({
                    "requested": payload.ids.len(),
                    "deleted_count": deleted_count,
                    "skipped_count": skipped_count,
                })),
                ..Default::default()
            },
        )
        .await?;
    }

    tx.commit().await.map_err(|e| crate::errors::db_err("batch_delete_order_types commit", e))?;

    Ok(Json(BatchDeleteOrderTypesResponse {
        deleted_count,
        skipped_count,
    }))
}

pub async fn purge_unused_order_types(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<BatchDeleteOrderTypesResponse>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_catalog_order_types",
        "No tienes permiso para depurar tipos de orden en Catálogos Maestros.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo cuentas con alcance global pueden depurar tipos de orden globales.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("purge_unused_order_types begin tx", e))?;

    let res = sqlx::query(
        r#"
        DELETE FROM order_type_configs
        WHERE NOT EXISTS (
            SELECT 1 FROM work_orders wo
            WHERE UPPER(TRIM(wo.order_type)) = UPPER(TRIM(order_type_configs.name))
        )
        "#
    )
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("purge_unused_order_types", e))?;

    let deleted_count = res.rows_affected();

    let details = format!("Se purgaron {} labor(es) sin órdenes asociadas.", deleted_count);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "CATALOGOS",
            action_type: "TIPOS_ORDEN_DEPURADOS",
            title: "Depuración de tipos de orden sin órdenes",
            details: Some(&details),
            after_data: Some(serde_json::json!({ "deleted_count": deleted_count })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("purge_unused_order_types commit", e))?;

    Ok(Json(BatchDeleteOrderTypesResponse {
        deleted_count,
        skipped_count: 0,
    }))
}

pub async fn list_subcategories(
    State(pool): State<Option<Arc<PgPool>>>,
) -> Result<Json<Vec<OperationSubcategory>>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    let subcats = sqlx::query_as::<_, OperationSubcategory>(
        r#"
        SELECT 
            s.id,
            s.code,
            s.name,
            s.color,
            s.description,
            s.created_at,
            s.updated_at,
            COUNT(otc.id) AS linked_types_count
        FROM operation_subcategories s
        LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.operation_category)) = UPPER(TRIM(s.code))
        GROUP BY s.id, s.code, s.name, s.color, s.description, s.created_at, s.updated_at
        ORDER BY s.name ASC
        "#,
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("list_subcategories", e))?;

    Ok(Json(subcats))
}

pub async fn create_subcategory(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<CreateOperationSubcategoryRequest>,
) -> Result<Json<OperationSubcategory>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_catalog_order_types",
        "No tienes permiso para crear subcategorías en Catálogos Maestros.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo cuentas con alcance global pueden crear subcategorías globales.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "El nombre de subclasificación es obligatorio".to_string()));
    }
    let code = payload
        .code
        .as_deref()
        .map(|c| c.trim().to_uppercase())
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| crate::routes::statuses::normalize_catalog_code(&name, "CATEGORIA"));
    let color = payload
        .color
        .filter(|c| !c.trim().is_empty())
        .unwrap_or_else(|| "#0080FF".to_string());
    let description = payload
        .description
        .map(|d| d.trim().to_string())
        .filter(|d| !d.is_empty());

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("create_subcategory begin tx", e))?;

    let created = sqlx::query_as::<_, OperationSubcategory>(
        r#"
        INSERT INTO operation_subcategories (code, name, color, description)
        VALUES ($1, $2, $3, $4)
        RETURNING id, code, name, color, description, created_at, updated_at, 0::bigint AS linked_types_count
        "#,
    )
    .bind(code)
    .bind(name)
    .bind(color)
    .bind(description)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err_with_conflict("create_subcategory", "Ya existe una subclasificación con este código", e))?;

    let details = format!("Se creó la subclasificación '{}' ({}).", created.name, created.code);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "CATALOGOS",
            action_type: "SUBCATEGORIA_CREADA",
            title: "Subclasificación operativa creada",
            details: Some(&details),
            target_label: Some(&created.code),
            after_data: Some(serde_json::json!({
                "id": created.id,
                "code": &created.code,
                "name": &created.name,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("create_subcategory commit", e))?;

    Ok(Json(created))
}

pub async fn update_subcategory(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<UpdateOperationSubcategoryRequest>,
) -> Result<Json<OperationSubcategory>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_catalog_order_types",
        "No tienes permiso para modificar subcategorías en Catálogos Maestros.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo cuentas con alcance global pueden modificar subcategorías globales.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let existing = sqlx::query_as::<_, OperationSubcategory>(
        "SELECT id, code, name, color, description, created_at, updated_at, 0::bigint AS linked_types_count FROM operation_subcategories WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("update_subcategory lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Subclasificación no encontrada".to_string()))?;

    let new_name = match payload.name {
        Some(n) => {
            let trimmed = n.trim().to_string();
            if trimmed.is_empty() {
                return Err((StatusCode::BAD_REQUEST, "El nombre de subclasificación no puede estar vacío".to_string()));
            }
            trimmed
        }
        None => existing.name.clone(),
    };

    let new_code = match payload.code {
        Some(c) => {
            let trimmed = c.trim().to_uppercase();
            if trimmed.is_empty() {
                return Err((StatusCode::BAD_REQUEST, "El código de subclasificación no puede estar vacío".to_string()));
            }
            trimmed
        }
        None => existing.code.clone(),
    };

    let new_color = payload
        .color
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| existing.color.clone());

    let new_description = match payload.description {
        Some(d) => {
            let trimmed = d.trim().to_string();
            if trimmed.is_empty() { None } else { Some(trimmed) }
        }
        None => existing.description.clone(),
    };

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("update_subcategory begin tx", e))?;

    sqlx::query(
        r#"
        UPDATE operation_subcategories
        SET code = $1,
            name = $2,
            color = $3,
            description = $4,
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $5
        "#,
    )
    .bind(&new_code)
    .bind(&new_name)
    .bind(&new_color)
    .bind(&new_description)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err_with_conflict("update_subcategory", "Ya existe otra subclasificación con este código", e))?;

    if new_code != existing.code.trim().to_uppercase() {
        sqlx::query(
            "UPDATE order_type_configs SET operation_category = $1 WHERE UPPER(TRIM(operation_category)) = UPPER(TRIM($2))",
        )
        .bind(&new_code)
        .bind(&existing.code)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("update_subcategory cascade", e))?;
    }

    let updated = sqlx::query_as::<_, OperationSubcategory>(
        r#"
        SELECT 
            s.id,
            s.code,
            s.name,
            s.color,
            s.description,
            s.created_at,
            s.updated_at,
            COUNT(otc.id) AS linked_types_count
        FROM operation_subcategories s
        LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.operation_category)) = UPPER(TRIM(s.code))
        WHERE s.id = $1
        GROUP BY s.id, s.code, s.name, s.color, s.description, s.created_at, s.updated_at
        "#,
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("update_subcategory fetch", e))?;

    let details = format!("Se actualizó la subclasificación '{}' ({}).", updated.name, updated.code);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "CATALOGOS",
            action_type: "SUBCATEGORIA_EDITADA",
            title: "Subclasificación operativa actualizada",
            details: Some(&details),
            target_label: Some(&updated.code),
            before_data: Some(serde_json::json!({
                "code": &existing.code,
                "name": &existing.name,
            })),
            after_data: Some(serde_json::json!({
                "code": &updated.code,
                "name": &updated.name,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("update_subcategory commit", e))?;

    Ok(Json(updated))
}

pub async fn delete_subcategory(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_catalog_order_types",
        "No tienes permiso para eliminar subcategorías en Catálogos Maestros.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo cuentas con alcance global pueden eliminar subcategorías globales.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("delete_subcategory begin tx", e))?;

    let sub = sqlx::query_as::<_, OperationSubcategory>(
        "SELECT id, code, name, color, description, created_at, updated_at, 0::bigint AS linked_types_count FROM operation_subcategories WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("delete_subcategory lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Subclasificación no encontrada".to_string()))?;

    // Desvincular tipos de orden que apuntaban a este código
    sqlx::query("UPDATE order_type_configs SET operation_category = NULL WHERE UPPER(TRIM(operation_category)) = UPPER(TRIM($1))")
        .bind(&sub.code)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_subcategory unlink", e))?;

    // Eliminar subcategoría
    sqlx::query("DELETE FROM operation_subcategories WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_subcategory delete", e))?;

    let details = format!("Se eliminó la subclasificación '{}' ({}).", sub.name, sub.code);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "CATALOGOS",
            action_type: "SUBCATEGORIA_ELIMINADA",
            title: "Subclasificación operativa eliminada",
            details: Some(&details),
            target_label: Some(&sub.code),
            before_data: Some(serde_json::json!({
                "id": sub.id,
                "code": &sub.code,
                "name": &sub.name,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("delete_subcategory commit", e))?;

    Ok(StatusCode::NO_CONTENT)
}
