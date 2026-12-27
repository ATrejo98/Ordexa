use axum::{
    extract::{Path, State},
    http::StatusCode,
    Extension, Json,
};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

use crate::auth::{require_any_perm, require_governance_admin, AuthenticatedUser};
use crate::models::{
    Base, CreateBaseRequest, JirehBaseMappingView, SaveJirehBaseMappingRequest,
    UpdateBaseRequest,
};

pub async fn list_bases(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<Vec<Base>>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    let base_scope = auth_user.sql_base_scope_clause("b.id");
    let sys_wo_scope = auth_user.sql_system_scope_clause("wo.source_system");
    let sys_jbm_scope = auth_user.sql_system_scope_clause("jbm.source_system");
    let query_str = format!(
        r#"
        SELECT 
            b.id,
            b.code,
            b.name,
            b.is_active,
            COALESCE(
                (SELECT COUNT(*)::int8 FROM sectors s WHERE s.base_id = b.id),
                0
            ) AS sectors_count,
            COALESCE(
                (SELECT COUNT(*)::int8 FROM work_orders wo WHERE wo.base_id = b.id {}),
                0
            ) AS orders_count,
            COALESCE(
                (SELECT COUNT(*)::int8 FROM technicians t WHERE t.base_id = b.id),
                0
            ) AS technicians_count,
            COALESCE(
                (SELECT COUNT(*)::int8 FROM jireh_base_mappings jbm WHERE jbm.base_id = b.id {}),
                0
            ) AS mappings_count,
            b.created_at
        FROM bases b
        WHERE TRUE {}
        ORDER BY b.name ASC
        "#,
        sys_wo_scope, sys_jbm_scope, base_scope
    );

    let bases = sqlx::query_as::<_, Base>(&query_str)
        .fetch_all(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("list_bases", e))?;

    Ok(Json(bases))
}

pub async fn create_base(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<CreateBaseRequest>,
) -> Result<Json<Base>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para modificar Catálogos Maestros.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let name = payload.name.trim().to_uppercase();
    if name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "El nombre de la base/sucursal es OBLIGATORIO".to_string()));
    }

    let code = payload.code.trim().to_uppercase();
    if code.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "El código de la base/sucursal es OBLIGATORIO".to_string()));
    }

    let exists = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM bases WHERE UPPER(TRIM(code)) = $1 OR UPPER(TRIM(name)) = $2"
    )
    .bind(&code)
    .bind(&name)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("create_base check duplicate", e))?;

    if exists > 0 {
        return Err((StatusCode::BAD_REQUEST, format!("Ya existe una base registrada con el código '{}' o nombre '{}'", code, name)));
    }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("create_base begin tx", e))?;

    let base = sqlx::query_as::<_, Base>(
        r#"
        INSERT INTO bases (code, name, is_active)
        VALUES ($1, $2, TRUE)
        RETURNING id, code, name, is_active, 
                  0::int8 AS sectors_count, 0::int8 AS orders_count, 
                  0::int8 AS technicians_count, 0::int8 AS mappings_count, 
                  created_at
        "#,
    )
    .bind(&code)
    .bind(&name)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err_with_conflict("create_base", "Ya existe una base con ese código o nombre", e))?;

    let details = format!("Se creó la base '{}' ({}).", base.name, base.code);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "BASE_CREADA",
            title: "Base operativa creada",
            details: Some(&details),
            base_id: Some(base.id),
            target_label: Some(&base.code),
            after_data: Some(serde_json::json!({
                "id": base.id,
                "code": &base.code,
                "name": &base.name,
                "is_active": base.is_active,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("create_base commit", e))?;

    Ok(Json(base))
}

pub async fn update_base(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<UpdateBaseRequest>,
) -> Result<Json<Base>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para modificar Catálogos Maestros.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let name = payload.name.trim().to_uppercase();
    let code = payload.code.trim().to_uppercase();
    let is_active = payload.is_active.unwrap_or(true);

    if name.is_empty() || code.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Nombre y código son requeridos".to_string()));
    }

    let before_base = sqlx::query_as::<_, (String, String, bool)>(
        "SELECT code, name, is_active FROM bases WHERE id = $1"
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("update_base lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "La base no existe".to_string()))?;

    let exists = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM bases WHERE (UPPER(TRIM(code)) = $1 OR UPPER(TRIM(name)) = $2) AND id != $3"
    )
    .bind(&code)
    .bind(&name)
    .bind(id)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("update_base check duplicate", e))?;

    if exists > 0 {
        return Err((StatusCode::BAD_REQUEST, format!("Ya existe otra base con el código '{}' o nombre '{}'", code, name)));
    }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("update_base begin tx", e))?;

    let base = sqlx::query_as::<_, Base>(
        r#"
        UPDATE bases
        SET code = $1, name = $2, is_active = $3
        WHERE id = $4
        RETURNING 
            id, code, name, is_active,
            COALESCE((SELECT COUNT(*)::int8 FROM sectors s WHERE s.base_id = $4), 0) AS sectors_count,
            COALESCE((SELECT COUNT(*)::int8 FROM work_orders wo WHERE wo.base_id = $4), 0) AS orders_count,
            COALESCE((SELECT COUNT(*)::int8 FROM technicians t WHERE t.base_id = $4), 0) AS technicians_count,
            COALESCE((SELECT COUNT(*)::int8 FROM jireh_base_mappings jbm WHERE jbm.base_id = $4), 0) AS mappings_count,
            created_at
        "#,
    )
    .bind(&code)
    .bind(&name)
    .bind(is_active)
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err_with_conflict("update_base", "Ya existe otra base con ese código o nombre", e))?;

    let details = format!("Se actualizó la base '{}' ({}).", base.name, base.code);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "BASE_EDITADA",
            title: "Base operativa actualizada",
            details: Some(&details),
            base_id: Some(base.id),
            target_label: Some(&base.code),
            before_data: Some(serde_json::json!({
                "code": &before_base.0,
                "name": &before_base.1,
                "is_active": before_base.2,
            })),
            after_data: Some(serde_json::json!({
                "code": &base.code,
                "name": &base.name,
                "is_active": base.is_active,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("update_base commit", e))?;

    Ok(Json(base))
}

pub async fn delete_base(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para modificar Catálogos Maestros.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let base_info = sqlx::query_as::<_, (String, String)>(
        "SELECT name, code FROM bases WHERE id = $1"
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_base lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "La base no existe".to_string()))?;

    let base_label = format!("{} ({})", base_info.0, base_info.1);

    // 1. Validar si tiene órdenes asociadas
    let orders_count = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM work_orders WHERE base_id = $1"
    )
    .bind(id)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_base check orders", e))?;

    if orders_count > 0 {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("No se puede eliminar la base '{}' porque tiene {} orden(es) de trabajo asociada(s). Desasigna o reubica las órdenes antes de eliminarla.", base_label, orders_count)
        ));
    }

    // 2. Validar si tiene técnicos asociados
    let technicians_count = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM technicians WHERE base_id = $1"
    )
    .bind(id)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_base check technicians", e))?;

    if technicians_count > 0 {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("No se puede eliminar la base '{}' porque tiene {} técnico(s) de campo asignado(s). Desvincúlalos de esta base o reasígnalos a otra en 'Catálogos Maestros > Técnicos de Campo' antes de eliminarla.", base_label, technicians_count)
        ));
    }

    // 3. Validar si tiene sectores territoriales asociados
    let sectors_count = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM sectors WHERE base_id = $1"
    )
    .bind(id)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_base check sectors", e))?;

    if sectors_count > 0 {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("No se puede eliminar la base '{}' porque tiene {} sector(es) territorial(es) asociado(s). Reasigna o elimina los sectores territoriales antes de eliminarla.", base_label, sectors_count)
        ));
    }

    // 4. Validar si tiene sucursales externas homologadas
    let mappings_count = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM jireh_base_mappings WHERE base_id = $1"
    )
    .bind(id)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_base check mappings", e))?;

    if mappings_count > 0 {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("No se puede eliminar la base '{}' porque tiene {} sucursal(es) externa(s) vinculada(s). Desvincula la homologación en '2. Homologación de Sucursales' antes de eliminarla.", base_label, mappings_count)
        ));
    }

    // 5. Validar si tiene usuarios asignados en alcance o base principal
    let users_count = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(DISTINCT id) FROM users WHERE base_id = $1 OR EXISTS (SELECT 1 FROM user_bases ub WHERE ub.user_id = users.id AND ub.base_id = $1)"
    )
    .bind(id)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_base check users", e))?;

    if users_count > 0 {
        return Err((
            StatusCode::CONFLICT,
            format!("No se puede eliminar la base '{}' porque tiene {} usuario(s) con acceso asignado a ella. Reasigna primero los usuarios.", base_label, users_count)
        ));
    }

    // 6. Validar si tiene inspecciones de checklists registradas históricamente
    let checklists_count = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM checklist_inspections WHERE base_id = $1"
    )
    .bind(id)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_base check checklists", e))?;

    if checklists_count > 0 {
        return Err((
            StatusCode::CONFLICT,
            format!("No se puede eliminar la base '{}' porque tiene {} auditoría(s) de checklist histórica(s) registrada(s). Desactívala o conserva el catálogo histórico.", base_label, checklists_count)
        ));
    }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("delete_base begin tx", e))?;

    sqlx::query("DELETE FROM bases WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_base", e))?;

    let details = format!("Se eliminó la base '{}'.", base_label);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "BASE_ELIMINADA",
            title: "Base operativa eliminada",
            details: Some(&details),
            // La fila `bases` ya fue eliminada arriba; pasar `base_id: Some(id)` violaría `system_activity_logs_base_id_fkey`.
            // Las entradas históricas de esta base pasan automáticamente a `base_id = NULL` vía `ON DELETE SET NULL`,
            // y `before_data.id` conserva la trazabilidad del registro eliminado.
            base_id: None,
            target_label: Some(&base_info.1),
            before_data: Some(serde_json::json!({
                "id": id,
                "name": &base_info.0,
                "code": &base_info.1,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("delete_base commit", e))?;

    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_jireh_base_mappings(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<Vec<JirehBaseMappingView>>, (StatusCode, String)> {
    require_any_perm(
        &auth_user,
        &["can_view_governance", "can_manage_governance"],
        "No tienes permiso para consultar mapeos de Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    // Auto-registrar sucursales que existan en work_orders y aún no estén en jireh_base_mappings
    if require_governance_admin(&auth_user, "").is_ok() {
        let _ = sqlx::query(
            r#"
            INSERT INTO jireh_base_mappings (source_system, jireh_branch_name, base_id)
            SELECT DISTINCT 
                COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS') AS source_system,
                REGEXP_REPLACE(UPPER(TRIM(wo.jireh_sucursal)), '\s+', ' ', 'g') AS jireh_branch_name,
                wo.base_id
            FROM work_orders wo
            WHERE wo.jireh_sucursal IS NOT NULL AND TRIM(wo.jireh_sucursal) != ''
            ON CONFLICT (source_system, jireh_branch_name) DO NOTHING
            "#,
        )
        .execute(pool.as_ref())
        .await;
    }

    let jbm_scope = format!(
        "{} {}",
        auth_user.sql_base_scope_clause("jbm.base_id"),
        auth_user.sql_system_scope_clause("jbm.source_system")
    );
    let wo_scope = format!(
        "{} {}",
        auth_user.sql_base_scope_clause("wo.base_id"),
        auth_user.sql_system_scope_clause("wo.source_system")
    );
    let query_str = format!(
        r#"
        WITH orders_per_system_branch AS (
            SELECT 
                COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS') AS source_system,
                REGEXP_REPLACE(UPPER(TRIM(wo.jireh_sucursal)), '\s+', ' ', 'g') AS branch_name,
                COUNT(*)::int8 AS cnt
            FROM work_orders wo
            WHERE NOT wo.is_excluded_from_ense
              AND wo.jireh_sucursal IS NOT NULL
              AND TRIM(wo.jireh_sucursal) != ''
              {}
            GROUP BY COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS'),
                     REGEXP_REPLACE(UPPER(TRIM(wo.jireh_sucursal)), '\s+', ' ', 'g')
        )
        SELECT 
            jbm.jireh_branch_name,
            COALESCE(ops.cnt, 0)::int8 AS orders_count,
            jbm.id AS mapping_id,
            jbm.base_id,
            b.name AS base_name,
            b.code AS base_code,
            jbm.source_system AS source_systems,
            jbm.source_system AS source_system
        FROM jireh_base_mappings jbm
        LEFT JOIN bases b ON b.id = jbm.base_id
        LEFT JOIN orders_per_system_branch ops 
               ON ops.source_system = jbm.source_system 
              AND ops.branch_name = jbm.jireh_branch_name
        WHERE TRUE {}
        ORDER BY (jbm.base_id IS NULL) DESC, orders_count DESC, jbm.source_system ASC, jbm.jireh_branch_name ASC;
        "#,
        wo_scope, jbm_scope
    );

    let mappings = sqlx::query_as::<_, JirehBaseMappingView>(&query_str)
        .fetch_all(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("list_jireh_base_mappings", e))?;

    Ok(Json(mappings))
}

pub async fn save_jireh_base_mapping(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<SaveJirehBaseMappingRequest>,
) -> Result<Json<JirehBaseMappingView>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para homologar sucursales en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let branch_name = payload.jireh_branch_name.split_whitespace().collect::<Vec<_>>().join(" ").to_uppercase();
    if branch_name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "El nombre de sucursal es OBLIGATORIO".to_string()));
    }

    let source_sys = payload.source_system.as_deref().unwrap_or("JIREH_SPS").trim().to_uppercase();

    let base = sqlx::query_as::<_, (Uuid, String, String)>(
        "SELECT id, name, code FROM bases WHERE id = $1"
    )
    .bind(payload.base_id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("save_jireh_base_mapping lookup base", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "La base seleccionada no existe".to_string()))?;

    let prev_base_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT base_id FROM jireh_base_mappings WHERE source_system = $1 AND jireh_branch_name = $2"
    )
    .bind(&source_sys)
    .bind(&branch_name)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("save_jireh_base_mapping prev lookup", e))?
    .flatten();

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("save_jireh_base_mapping begin tx", e))?;

    let mapping_id = sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO jireh_base_mappings (source_system, jireh_branch_name, base_id, updated_at)
        VALUES ($1, $2, $3, CURRENT_TIMESTAMP)
        ON CONFLICT (source_system, jireh_branch_name) DO UPDATE
        SET base_id = EXCLUDED.base_id, updated_at = CURRENT_TIMESTAMP
        RETURNING id
        "#,
    )
    .bind(&source_sys)
    .bind(&branch_name)
    .bind(payload.base_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("save_jireh_base_mapping upsert", e))?;

    // Actualizar base_id de todas las órdenes de esa sucursal y ese sistema
    sqlx::query(
        r#"
        UPDATE work_orders
        SET base_id = $1
        WHERE (source_system = $2 OR (source_system IS NULL AND $2 IN ('JIREH', 'JIREH_SPS')))
          AND REGEXP_REPLACE(UPPER(TRIM(COALESCE(NULLIF(TRIM(jireh_sucursal), ''), ''))), '\s+', ' ', 'g') = $3
        "#,
    )
    .bind(base.0)
    .bind(&source_sys)
    .bind(&branch_name)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("save_jireh_base_mapping sync orders", e))?;

    let orders_count = sqlx::query_scalar::<_, i64>(
        r#"
        SELECT COUNT(*) FROM work_orders
        WHERE (source_system = $1 OR (source_system IS NULL AND $1 IN ('JIREH', 'JIREH_SPS')))
          AND REGEXP_REPLACE(UPPER(TRIM(COALESCE(NULLIF(TRIM(jireh_sucursal), ''), ''))), '\s+', ' ', 'g') = $2
        "#
    )
    .bind(&source_sys)
    .bind(&branch_name)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("save_jireh_base_mapping count orders", e))?;

    let details = format!(
        "Se vinculó la sucursal externa '{}' ({}) a la base '{}' ({}). Órdenes sincronizadas: {}.",
        branch_name, source_sys, base.1, base.2, orders_count
    );
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "SUCURSAL_HOMOLOGADA",
            title: "Sucursal externa homologada a base",
            details: Some(&details),
            base_id: Some(base.0),
            source_system: Some(&source_sys),
            target_label: Some(&branch_name),
            before_data: Some(serde_json::json!({
                "source_system": &source_sys,
                "branch_name": &branch_name,
                "base_id": prev_base_id,
            })),
            after_data: Some(serde_json::json!({
                "mapping_id": mapping_id,
                "source_system": &source_sys,
                "branch_name": &branch_name,
                "base_id": base.0,
                "base_code": &base.2,
                "orders_synced": orders_count,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("save_jireh_base_mapping commit", e))?;

    Ok(Json(JirehBaseMappingView {
        jireh_branch_name: branch_name,
        orders_count,
        mapping_id: Some(mapping_id),
        base_id: Some(base.0),
        base_name: Some(base.1),
        base_code: Some(base.2),
        source_systems: Some(source_sys.clone()),
        source_system: Some(source_sys),
    }))
}

pub async fn unlink_jireh_base_mapping(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para desvincular sucursales en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let mapping = sqlx::query_as::<_, (String, String, Option<Uuid>)>(
        "SELECT source_system, jireh_branch_name, base_id FROM jireh_base_mappings WHERE id = $1"
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("unlink_jireh_base_mapping lookup", e))?;

    if let Some((source_sys, branch_name, prev_base_id)) = mapping {
        let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("unlink_jireh_base_mapping begin tx", e))?;

        sqlx::query(
            r#"
            UPDATE work_orders 
            SET base_id = NULL 
            WHERE (source_system = $1 OR (source_system IS NULL AND $1 IN ('JIREH', 'JIREH_SPS')))
              AND REGEXP_REPLACE(UPPER(TRIM(COALESCE(NULLIF(TRIM(jireh_sucursal), ''), ''))), '\s+', ' ', 'g') = $2
            "#
        )
        .bind(&source_sys)
        .bind(&branch_name)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("unlink_jireh_base_mapping unlink orders", e))?;

        sqlx::query(
            "UPDATE jireh_base_mappings SET base_id = NULL, updated_at = CURRENT_TIMESTAMP WHERE id = $1"
        )
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("unlink_jireh_base_mapping update", e))?;

        let details = format!("Se desvinculó la sucursal '{}' ({}) de su base operativa.", branch_name, source_sys);
        crate::audit::log_actor_event_tx(
            &mut tx,
            &auth_user,
            crate::audit::ActivityEvent {
                module: "GOBERNANZA",
                action_type: "SUCURSAL_DESVINCULADA",
                title: "Sucursal externa desvinculada de base",
                details: Some(&details),
                base_id: prev_base_id,
                source_system: Some(&source_sys),
                target_label: Some(&branch_name),
                before_data: Some(serde_json::json!({
                    "id": id,
                    "source_system": &source_sys,
                    "branch_name": &branch_name,
                    "base_id": prev_base_id,
                })),
                after_data: Some(serde_json::json!({
                    "id": id,
                    "source_system": &source_sys,
                    "branch_name": &branch_name,
                    "base_id": null,
                })),
                ..Default::default()
            },
        )
        .await?;

        tx.commit().await.map_err(|e| crate::errors::db_err("unlink_jireh_base_mapping commit", e))?;
    }

    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete_jireh_base_mapping(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para depurar sucursales en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let mapping = sqlx::query_as::<_, (String, String, Option<Uuid>)>(
        "SELECT source_system, jireh_branch_name, base_id FROM jireh_base_mappings WHERE id = $1"
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_jireh_base_mapping lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "La sucursal no existe en el catálogo de homologación".to_string()))?;

    let (source_sys, branch_name, prev_base_id) = mapping;

    // 1. Validar si tiene órdenes asociadas en work_orders
    let orders_count = sqlx::query_scalar::<_, i64>(
        r#"
        SELECT COUNT(*) FROM work_orders 
        WHERE (source_system = $1 OR (source_system IS NULL AND $1 IN ('JIREH', 'JIREH_SPS')))
          AND REGEXP_REPLACE(UPPER(TRIM(COALESCE(NULLIF(TRIM(jireh_sucursal), ''), ''))), '\s+', ' ', 'g') = $2
        "#
    )
    .bind(&source_sys)
    .bind(&branch_name)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_jireh_base_mapping check orders", e))?;

    if orders_count > 0 {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "No se puede eliminar la sucursal detectada '{}' ({}) porque tiene {} orden(es) de trabajo registradas. Debes desvincularla o depurar las órdenes antes de eliminarla del registro.",
                branch_name, source_sys, orders_count
            ),
        ));
    }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("delete_jireh_base_mapping begin tx", e))?;

    // 2. Borrado físico permanente de la sucursal detectada
    sqlx::query("DELETE FROM jireh_base_mappings WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_jireh_base_mapping", e))?;

    let details = format!("Se eliminó el mapeo de sucursal '{}' ({}).", branch_name, source_sys);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "SUCURSAL_MAPEO_ELIMINADO",
            title: "Registro de sucursal externa depurado",
            details: Some(&details),
            base_id: prev_base_id,
            source_system: Some(&source_sys),
            target_label: Some(&branch_name),
            before_data: Some(serde_json::json!({
                "id": id,
                "source_system": &source_sys,
                "branch_name": &branch_name,
                "base_id": prev_base_id,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("delete_jireh_base_mapping commit", e))?;

    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::normalized_permissions;

    #[tokio::test]
    async fn delete_base_succeeds_and_preserves_audit_history() {
        let Some(pool) = crate::db::try_connect_test_pool().await else {
            return;
        };
        crate::db::run_migrations(pool.as_ref())
            .await
            .expect("migrations must succeed");

        let code = format!("TB{}", &Uuid::new_v4().simple().to_string()[..6]).to_uppercase();
        let suffix: String = Uuid::new_v4()
            .simple()
            .to_string()
            .chars()
            .filter(|c| c.is_ascii_alphabetic())
            .take(6)
            .collect();
        let test_uname = if suffix.len() < 2 {
            "TESTGERBASE".to_string()
        } else {
            format!("TG{}", suffix).to_uppercase()
        };
        let ger_role = sqlx::query_as::<_, (Uuid, String, String, String, i32)>(
            "SELECT id, code, name, department, hierarchy_rank FROM roles WHERE hierarchy_rank >= 100 LIMIT 1",
        )
        .fetch_one(pool.as_ref())
        .await
        .expect("gerencia role must exist");
        let pwd_hash = crate::auth::hash_password("ClaveBaseTest#2026").expect("hash");
        let _ = sqlx::query("DELETE FROM users WHERE username = $1")
            .bind(&test_uname)
            .execute(pool.as_ref())
            .await;
        let test_uid = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems) VALUES ($1, 'Gerente Test Base', $2, $3, TRUE, TRUE) RETURNING id",
        )
        .bind(&test_uname)
        .bind(&pwd_hash)
        .bind(ger_role.0)
        .fetch_one(pool.as_ref())
        .await
        .expect("insert temp test user");

        let admin = AuthenticatedUser {
            session_id: Uuid::new_v4(),
            user_id: test_uid,
            username: test_uname.clone(),
            full_name: "Gerente Test Base".to_string(),
            role_id: ger_role.0,
            role_code: ger_role.1,
            role_name: ger_role.2,
            department: ger_role.3,
            hierarchy_rank: ger_role.4,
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
                &serde_json::json!({ "can_view_governance": true, "can_manage_governance": true }),
            ),
            resolved_flags: None,
        };

        let created = create_base(
            State(Some(pool.clone())),
            Extension(admin.clone()),
            Json(CreateBaseRequest {
                code: code.clone(),
                name: format!("Base Regression {}", code),
            }),
        )
        .await
        .expect("create_base must succeed")
        .0;

        let updated_code = format!("U{}", &code[1..]);
        let _ = update_base(
            State(Some(pool.clone())),
            Extension(admin.clone()),
            Path(created.id),
            Json(UpdateBaseRequest {
                code: updated_code.clone(),
                name: format!("Base Updated {}", updated_code),
                is_active: Some(true),
            }),
        )
        .await
        .expect("update_base must succeed");

        let del_status = delete_base(
            State(Some(pool.clone())),
            Extension(admin),
            Path(created.id),
        )
        .await
        .expect("delete_base must not fail with FK violation on system_activity_logs");
        assert_eq!(del_status, StatusCode::NO_CONTENT);

        let logs_count = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM system_activity_logs WHERE action_type = 'BASE_ELIMINADA' AND target_label = $1 AND before_data->>'id' = $2",
        )
        .bind(&updated_code)
        .bind(created.id.to_string())
        .fetch_one(pool.as_ref())
        .await
        .expect("check BASE_ELIMINADA audit row");
        assert_eq!(logs_count, 1);

        let orphaned_prev_logs = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM system_activity_logs WHERE action_type IN ('BASE_CREADA', 'BASE_EDITADA') AND target_label IN ($1, $2) AND base_id IS NULL",
        )
        .bind(&code)
        .bind(&updated_code)
        .fetch_one(pool.as_ref())
        .await
        .expect("check ON DELETE SET NULL preservation");
        assert_eq!(orphaned_prev_logs, 2);

        let _ = sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(test_uid)
            .execute(pool.as_ref())
            .await;
    }
}
