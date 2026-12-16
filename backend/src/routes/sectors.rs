use axum::{
    extract::{Multipart, Path, Query, State},
    http::StatusCode,
    Extension, Json,
};
use serde_json::Value;
use sqlx::PgPool;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;

use crate::auth::{require_any_perm, require_governance_admin, require_perm, AuthenticatedUser};

use crate::config::Config;
use crate::models::{
    BatchSaveJirehColoniaMappingRequest, CreateSectorRequest, DocsKmlFileInfo,
    GeocodeColoniaRequest, GeocodeColoniaResponse, ImportDocsKmlRequest,
    ImportKmlSectorsResponse, JirehColoniaMappingView, LocateMapPointQueryParams,
    LocateMapPointResponse, LocatePointColoniaCandidate, LocatePointOrderItem,
    LocatePointOrderView, LocatePointSectorCandidate, MapColoniaPinView,
    MapOverviewQueryParams, MapOverviewResponse, MapSectorView, RecalculateMapSectorsResponse,
    SaveColoniaPinRequest, SaveColoniaPinResponse, SaveJirehColoniaMappingRequest, Sector,
    UnlocatedColoniaItem, UpdateSectorGeometryRequest, UpdateSectorRequest,
};
use crate::routes::filters::{build_base_clause, build_base_clause_for_expr, build_date_clause};
use crate::services::geocode::GeocodeService;
#[cfg(test)]
use crate::services::kml_parser::{extract_kml_text, parse_kml_sectors};
use crate::services::kml_parser::point_in_geojson;

async fn fetch_sector_by_id<'e, E: sqlx::PgExecutor<'e>>(
    exec: E,
    id: Uuid,
) -> Result<Sector, (StatusCode, String)> {
    sqlx::query_as::<_, Sector>(
        r#"
        SELECT 
            s.id,
            s.name,
            s.code,
            s.base_id,
            b.name AS base_name,
            b.code AS base_code,
            s.description,
            s.is_active,
            COALESCE(NULLIF(TRIM(s.color_hex), ''), '#0080FF') AS color_hex,
            COALESCE(s.fill_opacity, 0.35) AS fill_opacity,
            s.polygon_geojson,
            COALESCE((SELECT COUNT(*)::int8 FROM jireh_colonia_sectors WHERE sector_id = s.id), 0) AS colonias_count,
            COALESCE(
                (SELECT COUNT(*)::int8
                 FROM work_orders wo
                 JOIN jireh_colonia_sectors jcs ON UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(wo.colonia))
                 WHERE jcs.sector_id = s.id),
                0
            ) AS orders_count,
            s.created_at,
            s.updated_at
        FROM sectors s
        JOIN bases b ON b.id = s.base_id
        WHERE s.id = $1
        "#,
    )
    .bind(id)
    .fetch_one(exec)
    .await
    .map_err(|e| crate::errors::db_err("fetch_sector_by_id", e))
}

async fn link_colonia_to_sector_db(
    conn: &mut sqlx::PgConnection,
    auth_user: &AuthenticatedUser,
    colonia_upper: &str,
    sector_id: Uuid,
    sector_name: &str,
    base_id: Uuid,
) -> Result<Uuid, (StatusCode, String)> {
    if !auth_user.can_access_base(Some(base_id)) {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes permiso para vincular colonias a un sector fuera de tu alcance.".to_string(),
        ));
    }

    if !auth_user.all_bases {
        let existing_base: Option<Uuid> = sqlx::query_scalar(
            r#"
            SELECT s.base_id
            FROM jireh_colonia_sectors jcs
            JOIN sectors s ON s.id = jcs.sector_id
            WHERE UPPER(TRIM(jcs.colonia_name)) = $1
            LIMIT 1
            "#,
        )
        .bind(colonia_upper)
        .fetch_optional(&mut *conn)
        .await
        .map_err(|e| crate::errors::db_err("link_colonia_to_sector_db check base", e))?;

        if let Some(prev_bid) = existing_base
            && !auth_user.can_access_base(Some(prev_bid)) {
                return Err((
                    StatusCode::FORBIDDEN,
                    "Esta colonia pertenece actualmente a un sector de otra base territorial.".to_string(),
                ));
            }
    }

    let mapping_id = sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO jireh_colonia_sectors (colonia_name, sector_id, updated_at)
        VALUES ($1, $2, CURRENT_TIMESTAMP)
        ON CONFLICT (colonia_name) DO UPDATE
        SET sector_id = EXCLUDED.sector_id, updated_at = CURRENT_TIMESTAMP
        RETURNING id
        "#,
    )
    .bind(colonia_upper)
    .bind(sector_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| crate::errors::db_err("link_colonia_to_sector_db upsert", e))?;

    let wo_scope = format!(
        "{} {}",
        auth_user.sql_base_scope_clause("base_id"),
        auth_user.sql_system_scope_clause("source_system")
    );
    let update_sql = format!(
        r#"
        UPDATE work_orders
        SET sectorization = $1,
            base_id = COALESCE(base_id, $2),
            resolved_sector_id = $3
        WHERE UPPER(TRIM(colonia)) = $4
          AND (base_id IS NULL OR base_id = $2)
          {}
        "#,
        wo_scope
    );
    sqlx::query(&update_sql)
        .bind(sector_name)
        .bind(base_id)
        .bind(sector_id)
        .bind(colonia_upper)
        .execute(&mut *conn)
        .await
        .map_err(|e| crate::errors::db_err("link_colonia_to_sector_db sync orders", e))?;

    Ok(mapping_id)
}

pub async fn list_sectors(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<Vec<Sector>>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    let sector_scope = auth_user.sql_base_scope_clause("s.base_id");
    let wo_sys_scope = auth_user.sql_system_scope_clause("wo.source_system");
    let query_str = format!(
        r#"
        SELECT 
            s.id,
            s.name,
            s.code,
            s.base_id,
            b.name AS base_name,
            b.code AS base_code,
            s.description,
            s.is_active,
            COALESCE(NULLIF(TRIM(s.color_hex), ''), '#0080FF') AS color_hex,
            COALESCE(s.fill_opacity, 0.35) AS fill_opacity,
            s.polygon_geojson,
            COALESCE(
                (SELECT COUNT(*)::int8 
                 FROM jireh_colonia_sectors jcs 
                 WHERE jcs.sector_id = s.id),
                0
            ) AS colonias_count,
            COALESCE(
                (SELECT COUNT(*)::int8 
                 FROM work_orders wo 
                 JOIN jireh_colonia_sectors jcs ON UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(wo.colonia))
                 WHERE jcs.sector_id = s.id {wo_sys_scope}),
                0
            ) AS orders_count,
            s.created_at,
            s.updated_at
        FROM sectors s
        JOIN bases b ON b.id = s.base_id
        WHERE TRUE {}
        ORDER BY b.name ASC, s.name ASC
        "#,
        sector_scope
    );

    let sectors = sqlx::query_as::<_, Sector>(&query_str)
        .fetch_all(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("list_sectors", e))?;

    Ok(Json(sectors))
}

pub async fn create_sector(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<CreateSectorRequest>,
) -> Result<Json<Sector>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_edit_coverage_map",
        "No tienes permiso para crear sectores ni modificar el Mapa de Cobertura.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    if !auth_user.can_access_base(Some(payload.base_id)) {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes permiso para crear sectores en esta base.".to_string(),
        ));
    }

    let name = payload.name.trim().to_uppercase();
    if name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "El nombre de la sectorización es OBLIGATORIO".to_string()));
    }

    // Validar que la base_id exista (Base es OBLIGATORIA)
    let base = sqlx::query_as::<_, (Uuid, String, String)>(
        "SELECT id, name, code FROM bases WHERE id = $1"
    )
    .bind(payload.base_id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("create_sector lookup base", e))?
    .ok_or_else(|| (StatusCode::BAD_REQUEST, "Debes seleccionar una Base / Sucursal válida para el sector".to_string()))?;

    let code = payload.code.map(|c| c.trim().to_uppercase()).filter(|c| !c.is_empty());
    let description = payload.description.map(|d| d.trim().to_string()).filter(|d| !d.is_empty());
    let color_hex = crate::db::sanitize_hex_color(payload.color_hex.as_deref(), "#0080FF");
    let fill_opacity = payload.fill_opacity.unwrap_or(0.35).clamp(0.1, 0.85);

    // Validar nombre duplicado
    let exists = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM sectors WHERE UPPER(TRIM(name)) = $1"
    )
    .bind(&name)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("create_sector check duplicate", e))?;

    if exists > 0 {
        return Err((StatusCode::BAD_REQUEST, format!("Ya existe un sector o sectorización con el nombre '{}'", name)));
    }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("create_sector begin tx", e))?;

    let sector_id = sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO sectors (name, code, base_id, description, is_active, color_hex, fill_opacity, polygon_geojson)
        VALUES ($1, $2, $3, $4, TRUE, $5, $6, $7)
        RETURNING id
        "#,
    )
    .bind(&name)
    .bind(&code)
    .bind(base.0)
    .bind(&description)
    .bind(&color_hex)
    .bind(fill_opacity)
    .bind(&payload.polygon_geojson)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err_with_conflict("create_sector", "Ya existe un sector con ese nombre o código", e))?;

    if payload.polygon_geojson.is_some() && payload.auto_assign_pins.unwrap_or(true) {
        let _ = run_pin_sector_matching(&mut tx, &auth_user, Some(sector_id)).await?;
    }

    let created = fetch_sector_by_id(&mut *tx, sector_id).await?;

    let details = format!("Se creó el sector '{}' en base '{}'.", created.name, base.1);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "SECTORES",
            action_type: "SECTOR_CREADO",
            title: "Sector territorial creado",
            details: Some(&details),
            base_id: Some(created.base_id),
            target_label: Some(&created.name),
            after_data: Some(serde_json::json!({
                "id": created.id,
                "name": &created.name,
                "code": &created.code,
                "base_id": created.base_id,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("create_sector commit", e))?;

    Ok(Json(created))
}

pub async fn update_sector(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<UpdateSectorRequest>,
) -> Result<Json<Sector>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_edit_coverage_map",
        "No tienes permiso para editar sectores ni modificar el Mapa de Cobertura.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let before_sector = sqlx::query_as::<_, (String, Option<String>, Uuid, bool)>(
        "SELECT name, code, base_id, is_active FROM sectors WHERE id = $1"
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("update_sector lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Sector no encontrado.".to_string()))?;

    if !auth_user.all_bases
        && (!auth_user.can_access_base(Some(before_sector.2)) || !auth_user.can_access_base(Some(payload.base_id)))
    {
        return Err((StatusCode::FORBIDDEN, "No tienes acceso a la base de este sector.".to_string()));
    }

    let name = payload.name.trim().to_uppercase();
    if name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "El nombre de la sectorización es OBLIGATORIO".to_string()));
    }

    // Validar base_id
    let _ = sqlx::query_as::<_, (Uuid, String, String)>(
        "SELECT id, name, code FROM bases WHERE id = $1"
    )
    .bind(payload.base_id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("update_sector lookup base", e))?
    .ok_or_else(|| (StatusCode::BAD_REQUEST, "Debes seleccionar una Base / Sucursal válida para el sector".to_string()))?;

    let code = payload.code.map(|c| c.trim().to_uppercase()).filter(|c| !c.is_empty());
    let description = payload.description.map(|d| d.trim().to_string()).filter(|d| !d.is_empty());
    let is_active = payload.is_active.unwrap_or(true);
    let color_hex = payload.color_hex.as_deref().map(|c| crate::db::sanitize_hex_color(Some(c), "#0080FF"));
    let fill_opacity = payload.fill_opacity.map(|o| o.clamp(0.1, 0.85));

    let exists = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM sectors WHERE UPPER(TRIM(name)) = $1 AND id != $2"
    )
    .bind(&name)
    .bind(id)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("update_sector check duplicate", e))?;

    if exists > 0 {
        return Err((StatusCode::BAD_REQUEST, format!("Ya existe otro sector con el nombre '{}'", name)));
    }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("update_sector begin tx", e))?;

    sqlx::query(
        r#"
        UPDATE sectors
        SET name = $1,
            code = $2,
            base_id = $3,
            description = $4,
            is_active = $5,
            color_hex = COALESCE($6, color_hex),
            fill_opacity = COALESCE($7, fill_opacity),
            polygon_geojson = COALESCE($8, polygon_geojson),
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $9
        "#,
    )
    .bind(&name)
    .bind(&code)
    .bind(payload.base_id)
    .bind(&description)
    .bind(is_active)
    .bind(&color_hex)
    .bind(fill_opacity)
    .bind(&payload.polygon_geojson)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("update_sector", e))?;

    let updated = fetch_sector_by_id(&mut *tx, id).await?;

    // Sincronizar nombre y resolved_sector_id en work_orders dentro del alcance del usuario y base del sector
    let wo_scope = format!(
        "{} {}",
        auth_user.sql_base_scope_clause("wo.base_id"),
        auth_user.sql_system_scope_clause("wo.source_system")
    );
    let sync_sql = format!(
        r#"
        UPDATE work_orders wo
        SET sectorization = $1,
            resolved_sector_id = $2
        FROM jireh_colonia_sectors jcs
        WHERE (wo.resolved_sector_id = $2 OR UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(wo.colonia)))
          AND jcs.sector_id = $2
          AND (wo.base_id IS NULL OR wo.base_id = $3)
          {}
        "#,
        wo_scope
    );
    sqlx::query(&sync_sql)
        .bind(&name)
        .bind(id)
        .bind(payload.base_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("update_sector sync orders", e))?;

    let details = format!("Se actualizó el sector '{}'.", updated.name);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "SECTORES",
            action_type: "SECTOR_EDITADO",
            title: "Sector territorial actualizado",
            details: Some(&details),
            base_id: Some(updated.base_id),
            target_label: Some(&updated.name),
            before_data: Some(serde_json::json!({
                "name": &before_sector.0,
                "code": &before_sector.1,
                "base_id": before_sector.2,
                "is_active": before_sector.3,
            })),
            after_data: Some(serde_json::json!({
                "name": &updated.name,
                "code": &updated.code,
                "base_id": updated.base_id,
                "is_active": updated.is_active,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("update_sector commit", e))?;

    Ok(Json(updated))
}

pub async fn delete_sector(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_edit_coverage_map",
        "No tienes permiso para eliminar sectores del Mapa de Cobertura.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let sector_info = sqlx::query_as::<_, (String, Uuid)>(
        "SELECT name, base_id FROM sectors WHERE id = $1"
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_sector lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Sector no encontrado.".to_string()))?;

    let (sector_name, cur_bid) = sector_info;

    if !auth_user.can_access_base(Some(cur_bid)) {
        return Err((StatusCode::FORBIDDEN, "No tienes acceso a la base de este sector.".to_string()));
    }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("delete_sector begin tx", e))?;

    // Limpiar sectorization y resolved_sector_id en work_orders dentro de la base/sistema autorizados
    let wo_scope = format!(
        "{} {}",
        auth_user.sql_base_scope_clause("wo.base_id"),
        auth_user.sql_system_scope_clause("wo.source_system")
    );
    let cleanup_sql = format!(
        r#"
        UPDATE work_orders wo
        SET sectorization = NULL,
            resolved_sector_id = NULL
        WHERE (
            wo.resolved_sector_id = $1
            OR UPPER(TRIM(wo.colonia)) IN (
                SELECT UPPER(TRIM(colonia_name)) FROM jireh_colonia_sectors WHERE sector_id = $1
            )
        )
          AND (wo.base_id IS NULL OR wo.base_id = $2)
          {}
        "#,
        wo_scope
    );
    sqlx::query(&cleanup_sql)
        .bind(id)
        .bind(cur_bid)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_sector cleanup orders", e))?;

    sqlx::query("DELETE FROM sectors WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_sector", e))?;

    let details = format!("Se eliminó el sector '{}'.", sector_name);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "SECTORES",
            action_type: "SECTOR_ELIMINADO",
            title: "Sector territorial eliminado",
            details: Some(&details),
            base_id: Some(cur_bid),
            target_label: Some(&sector_name),
            before_data: Some(serde_json::json!({
                "id": id,
                "name": &sector_name,
                "base_id": cur_bid,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("delete_sector commit", e))?;

    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_jireh_colonia_mappings(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<Vec<JirehColoniaMappingView>>, (StatusCode, String)> {
    require_any_perm(
        &auth_user,
        &["can_view_coverage_map", "can_view_governance", "can_manage_governance"],
        "No tienes permiso para consultar mapeos de colonias.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let wo_scope = format!(
        "{} {}",
        auth_user.sql_base_scope_clause("wo.base_id"),
        auth_user.sql_system_scope_clause("wo.source_system")
    );
    let query_str = format!(
        r#"
        SELECT 
            UPPER(TRIM(wo.colonia)) AS colonia_name,
            COUNT(*)::int8 AS orders_count,
            jcs.id AS mapping_id,
            jcs.sector_id,
            s.name AS sector_name,
            s.code AS sector_code,
            s.base_id,
            b.name AS base_name,
            b.code AS base_code,
            STRING_AGG(DISTINCT COALESCE(wo.source_system, 'JIREH'), ', ') AS source_systems
        FROM work_orders wo
        LEFT JOIN jireh_colonia_sectors jcs ON UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(wo.colonia))
        LEFT JOIN sectors s ON s.id = jcs.sector_id
        LEFT JOIN bases b ON b.id = s.base_id
        WHERE wo.colonia IS NOT NULL AND TRIM(wo.colonia) != '' {}
        GROUP BY UPPER(TRIM(wo.colonia)), jcs.id, jcs.sector_id, s.name, s.code, s.base_id, b.name, b.code
        ORDER BY (jcs.id IS NULL) DESC, orders_count DESC, UPPER(TRIM(wo.colonia)) ASC
        "#,
        wo_scope
    );

    let mappings = sqlx::query_as::<_, JirehColoniaMappingView>(&query_str)
        .fetch_all(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("list_jireh_colonia_mappings", e))?;

    Ok(Json(mappings))
}

pub async fn save_jireh_colonia_mapping(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<SaveJirehColoniaMappingRequest>,
) -> Result<Json<JirehColoniaMappingView>, (StatusCode, String)> {
    if !auth_user.has_perm("can_edit_coverage_map")
        && require_governance_admin(&auth_user, "").is_err()
    {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes permiso para modificar homologaciones de colonias.".to_string(),
        ));
    }
    let pool = crate::db::require_pool(&pool)?;

    if !auth_user.all_bases {
        let sec_bid = sqlx::query_scalar::<_, Uuid>("SELECT base_id FROM sectors WHERE id = $1")
            .bind(payload.sector_id)
            .fetch_optional(pool.as_ref())
            .await
            .map_err(|e| crate::errors::db_err("save_jireh_colonia_mapping check base", e))?
            .ok_or_else(|| (StatusCode::NOT_FOUND, "El sector seleccionado no existe".to_string()))?;
        if !auth_user.can_access_base(Some(sec_bid)) {
            return Err((StatusCode::FORBIDDEN, "No tienes acceso a la base de este sector.".to_string()));
        }
    }

    let colonia_name = payload.colonia_name.trim().to_uppercase();
    if colonia_name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "El nombre de la colonia de JIREH es OBLIGATORIO".to_string()));
    }

    // Verificar sector y base
    let sector = sqlx::query_as::<_, (Uuid, String, Option<String>, Uuid, String, String)>(
        r#"
        SELECT s.id, s.name, s.code, s.base_id, b.name AS base_name, b.code AS base_code
        FROM sectors s
        JOIN bases b ON b.id = s.base_id
        WHERE s.id = $1
        "#
    )
    .bind(payload.sector_id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("save_jireh_colonia_mapping lookup sector", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "El sector seleccionado no existe".to_string()))?;

    if !auth_user.can_access_base(Some(sector.3)) {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes acceso a la base de este sector.".to_string(),
        ));
    }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("save_jireh_colonia_mapping begin tx", e))?;

    let mapping_id = link_colonia_to_sector_db(
        &mut tx,
        &auth_user,
        &colonia_name,
        sector.0,
        &sector.1,
        sector.3,
    )
    .await?;

    // Conteo de órdenes de esta colonia dentro del alcance del usuario
    let wo_scope = format!(
        "{} {}",
        auth_user.sql_base_scope_clause("base_id"),
        auth_user.sql_system_scope_clause("source_system")
    );
    let count_sql = format!(
        "SELECT COUNT(*) FROM work_orders WHERE UPPER(TRIM(colonia)) = $1 {}",
        wo_scope
    );
    let orders_count = sqlx::query_scalar::<_, i64>(&count_sql)
        .bind(&colonia_name)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("save_jireh_colonia_mapping count orders", e))?;

    let details = format!(
        "Se vinculó la colonia '{}' al sector '{}' (base '{}').",
        colonia_name, sector.1, sector.4
    );
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "SECTORES",
            action_type: "COLONIA_HOMOLOGADA",
            title: "Colonia homologada a sector",
            details: Some(&details),
            base_id: Some(sector.3),
            target_label: Some(&colonia_name),
            after_data: Some(serde_json::json!({
                "mapping_id": mapping_id,
                "colonia_name": &colonia_name,
                "sector_id": sector.0,
                "sector_name": &sector.1,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("save_jireh_colonia_mapping commit", e))?;

    Ok(Json(JirehColoniaMappingView {
        colonia_name,
        orders_count,
        mapping_id: Some(mapping_id),
        sector_id: Some(sector.0),
        sector_name: Some(sector.1),
        sector_code: sector.2,
        base_id: Some(sector.3),
        base_name: Some(sector.4),
        base_code: Some(sector.5),
        source_systems: None,
    }))
}

pub async fn batch_save_jireh_colonia_mappings(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<BatchSaveJirehColoniaMappingRequest>,
) -> Result<Json<usize>, (StatusCode, String)> {
    if !auth_user.has_perm("can_edit_coverage_map")
        && require_governance_admin(&auth_user, "").is_err()
    {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes permiso para modificar homologaciones de colonias.".to_string(),
        ));
    }
    let pool = crate::db::require_pool(&pool)?;

    if payload.colonia_names.is_empty() {
        return Ok(Json(0));
    }

    let sector = sqlx::query_as::<_, (Uuid, String, Uuid)>(
        "SELECT id, name, base_id FROM sectors WHERE id = $1"
    )
    .bind(payload.sector_id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("batch_save_jireh_colonia_mappings lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "El sector seleccionado no existe".to_string()))?;

    if !auth_user.can_access_base(Some(sector.2)) {
        return Err((StatusCode::FORBIDDEN, "No tienes acceso a la base de este sector.".to_string()));
    }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("batch_save_jireh_colonia_mappings begin tx", e))?;

    let mut count = 0;
    for col in payload.colonia_names {
        let clean_col = col.trim().to_uppercase();
        if clean_col.is_empty() {
            continue;
        }

        link_colonia_to_sector_db(
            &mut tx,
            &auth_user,
            &clean_col,
            sector.0,
            &sector.1,
            sector.2,
        )
        .await?;
        count += 1;
    }

    if count > 0 {
        let title = format!("Vinculación Masiva al Sector: {}", sector.1);
        let details = format!("{} colonia(s) vinculada(s) al sector '{}'", count, sector.1);
        crate::audit::log_actor_event_tx(
            &mut tx,
            &auth_user,
            crate::audit::ActivityEvent {
                module: "MAPA",
                action_type: "MAPA_COLONIAS_LOTE",
                title: &title,
                details: Some(&details),
                base_id: Some(sector.2),
                target_label: Some(&sector.1),
                ..Default::default()
            },
        )
        .await?;
    }

    tx.commit().await.map_err(|e| crate::errors::db_err("batch_save_jireh_colonia_mappings commit", e))?;

    Ok(Json(count))
}

pub async fn delete_jireh_colonia_mapping(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, (StatusCode, String)> {
    if !auth_user.has_perm("can_edit_coverage_map")
        && require_governance_admin(&auth_user, "").is_err()
    {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes permiso para eliminar homologaciones de colonias.".to_string(),
        ));
    }
    let pool = crate::db::require_pool(&pool)?;

    // Validar base de la homologación y limpiar sectorization en work_orders del alcance
    let existing_row: Option<(String, Uuid)> = sqlx::query_as(
        r#"
        SELECT jcs.colonia_name, s.base_id
        FROM jireh_colonia_sectors jcs
        JOIN sectors s ON s.id = jcs.sector_id
        WHERE jcs.id = $1
        "#,
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_jireh_colonia_mapping lookup", e))?;

    let (colonia_name, sector_base_id) = existing_row
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Homologación de colonia no encontrada.".to_string()))?;

    if !auth_user.can_access_base(Some(sector_base_id)) {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes acceso para desvincular colonias de un sector fuera de tu alcance.".to_string(),
        ));
    }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("delete_jireh_colonia_mapping begin tx", e))?;

    let wo_scope = format!(
        "{} {}",
        auth_user.sql_base_scope_clause("base_id"),
        auth_user.sql_system_scope_clause("source_system")
    );
    let cleanup_sql = format!(
        r#"
        UPDATE work_orders
        SET sectorization = NULL, resolved_sector_id = NULL
        WHERE UPPER(TRIM(colonia)) = UPPER(TRIM($1))
          AND (base_id IS NULL OR base_id = $2)
          {}
        "#,
        wo_scope
    );
    sqlx::query(&cleanup_sql)
        .bind(&colonia_name)
        .bind(sector_base_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_jireh_colonia_mapping cleanup orders", e))?;

    sqlx::query("DELETE FROM jireh_colonia_sectors WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_jireh_colonia_mapping", e))?;

    let details = format!("Se eliminó el vínculo territorial de la colonia '{}'.", colonia_name);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "SECTORES",
            action_type: "COLONIA_MAPEO_ELIMINADO",
            title: "Homologación de colonia eliminada",
            details: Some(&details),
            base_id: Some(sector_base_id),
            target_label: Some(&colonia_name),
            before_data: Some(serde_json::json!({
                "id": id,
                "colonia_name": &colonia_name,
                "base_id": sector_base_id,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("delete_jireh_colonia_mapping commit", e))?;

    Ok(StatusCode::NO_CONTENT)
}

async fn run_pin_sector_matching(
    conn: &mut sqlx::PgConnection,
    auth_user: &AuthenticatedUser,
    specific_sector_id: Option<Uuid>,
) -> Result<RecalculateMapSectorsResponse, (StatusCode, String)> {
    #[derive(sqlx::FromRow)]
    struct SectorPolyRow {
        id: Uuid,
        name: String,
        base_id: Uuid,
        polygon_geojson: Option<Value>,
    }

    #[derive(sqlx::FromRow)]
    struct PinCoordRow {
        colonia_name: String,
        latitude: f64,
        longitude: f64,
    }

    let sec_scope = auth_user.sql_base_scope_clause("base_id");
    let sectors = if let Some(sid) = specific_sector_id {
        sqlx::query_as::<_, SectorPolyRow>(
            "SELECT id, name, base_id, polygon_geojson FROM sectors WHERE id = $1 AND polygon_geojson IS NOT NULL",
        )
        .bind(sid)
        .fetch_all(&mut *conn)
        .await
    } else {
        let q = format!(
            "SELECT id, name, base_id, polygon_geojson FROM sectors WHERE is_active = TRUE AND polygon_geojson IS NOT NULL {} ORDER BY name ASC",
            sec_scope
        );
        sqlx::query_as::<_, SectorPolyRow>(&q)
            .fetch_all(&mut *conn)
            .await
    }
    .map_err(|e| crate::errors::db_err("run_pin_sector_matching sectors", e))?;

    for sec in &sectors {
        if !auth_user.can_access_base(Some(sec.base_id)) {
            return Err((
                StatusCode::FORBIDDEN,
                "No tienes acceso a la base de ese sector.".to_string(),
            ));
        }
    }

    let pins = if auth_user.all_bases {
        sqlx::query_as::<_, PinCoordRow>(
            "SELECT colonia_name, latitude, longitude FROM colonia_locations",
        )
        .fetch_all(&mut *conn)
        .await
    } else if auth_user.allowed_base_ids.is_empty() {
        Ok(Vec::new())
    } else {
        sqlx::query_as::<_, PinCoordRow>(
            r#"
            SELECT cl.colonia_name, cl.latitude, cl.longitude
            FROM colonia_locations cl
            LEFT JOIN jireh_colonia_sectors jcs ON UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(cl.colonia_name))
            LEFT JOIN sectors sec ON sec.id = jcs.sector_id
            WHERE (COALESCE(sec.base_id, cl.base_id) IS NULL AND sec.id IS NULL)
               OR COALESCE(sec.base_id, cl.base_id) = ANY($1)
            "#,
        )
        .bind(&auth_user.allowed_base_ids)
        .fetch_all(&mut *conn)
        .await
    }
    .map_err(|e| crate::errors::db_err("run_pin_sector_matching pins", e))?;

    let pins_checked = pins.len();
    let mut matched_count = 0usize;

    for pin in &pins {
        let matched = sectors.iter().find(|sec| {
            sec.polygon_geojson
                .as_ref()
                .map(|g| point_in_geojson(pin.latitude, pin.longitude, g))
                .unwrap_or(false)
        });
        if let Some(sec) = matched {
            link_colonia_to_sector_db(
                &mut *conn,
                auth_user,
                &pin.colonia_name.trim().to_uppercase(),
                sec.id,
                &sec.name,
                sec.base_id,
            )
            .await?;
            matched_count += 1;
        }
    }

    Ok(RecalculateMapSectorsResponse {
        pins_checked,
        matched_count,
        unmatched_count: pins_checked.saturating_sub(matched_count),
    })
}

pub async fn update_sector_geometry(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<UpdateSectorGeometryRequest>,
) -> Result<Json<Sector>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_edit_coverage_map",
        "No tienes permiso para editar la geometría de sectores en el Mapa de Cobertura.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    if !auth_user.all_bases {
        let base_id = sqlx::query_scalar::<_, Uuid>("SELECT base_id FROM sectors WHERE id = $1")
            .bind(id)
            .fetch_optional(pool.as_ref())
            .await
            .map_err(|e| crate::errors::db_err("update_sector_geometry lookup", e))?
            .ok_or_else(|| (StatusCode::NOT_FOUND, "Sector no encontrado".to_string()))?;
        if !auth_user.can_access_base(Some(base_id)) {
            return Err((StatusCode::FORBIDDEN, "No tienes acceso a la base de este sector.".to_string()));
        }
    }

    let exists = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM sectors WHERE id = $1")
        .bind(id)
        .fetch_one(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("update_sector_geometry check", e))?;
    if exists == 0 {
        return Err((StatusCode::NOT_FOUND, "Sector no encontrado".to_string()));
    }

    let color_hex = payload
        .color_hex
        .as_deref()
        .map(|c| crate::db::sanitize_hex_color(Some(c), "#0080FF"));
    let fill_opacity = payload.fill_opacity.map(|o| o.clamp(0.1, 0.85));

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("update_sector_geometry begin tx", e))?;

    sqlx::query(
        r#"
        UPDATE sectors
        SET color_hex = COALESCE($1, color_hex),
            fill_opacity = COALESCE($2, fill_opacity),
            polygon_geojson = COALESCE($3, polygon_geojson),
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $4
        "#,
    )
    .bind(&color_hex)
    .bind(fill_opacity)
    .bind(&payload.polygon_geojson)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("update_sector_geometry update", e))?;

    if payload.auto_assign_pins.unwrap_or(false) {
        let _ = run_pin_sector_matching(&mut tx, &auth_user, Some(id)).await?;
    }

    let updated = fetch_sector_by_id(&mut *tx, id).await?;
    let title = format!("Polígono/Estilo de Sector Modificado: {}", updated.name);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "MAPA",
            action_type: "MAPA_POLIGONO_SECTOR",
            title: &title,
            details: Some("Actualización de polígono o color en Mapa de Cobertura."),
            base_id: Some(updated.base_id),
            target_label: Some(&updated.name),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("update_sector_geometry commit", e))?;
    Ok(Json(updated))
}

fn resolve_docs_directory() -> Option<PathBuf> {
    let candidates = [PathBuf::from("docs"), PathBuf::from("../docs")];
    candidates.into_iter().find(|p| p.is_dir())
}

struct KmlImportOptions<'a> {
    filename: &'a str,
    default_base_id: Option<Uuid>,
    overwrite_existing: bool,
    auto_match_base_prefix: bool,
    auto_assign_pins: bool,
    audit_title: &'a str,
}

async fn process_kml_bytes(
    pool: &PgPool,
    auth_user: &AuthenticatedUser,
    bytes: &[u8],
    opts: KmlImportOptions<'_>,
) -> Result<ImportKmlSectorsResponse, (StatusCode, String)> {
    let parsed_sectors = crate::services::kml_parser::extract_and_parse_kml_blocking(
        bytes.to_vec(),
        opts.filename.to_string(),
    )
    .await?;

    if parsed_sectors.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "No se encontraron polígonos válidos dentro del archivo KML/KMZ.".to_string(),
        ));
    }

    if let Some(bid) = opts.default_base_id
        && !auth_user.can_access_base(Some(bid)) {
            return Err((
                StatusCode::FORBIDDEN,
                "No tienes acceso a la base seleccionada para importar sectores.".to_string(),
            ));
        }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("process_kml_bytes begin tx", e))?;

    let base_scope_sql = auth_user.sql_base_scope_clause("id");
    let bases_sql = format!(
        "SELECT id, name, code FROM bases WHERE TRUE {} ORDER BY is_active DESC, name ASC",
        base_scope_sql
    );
    let allowed_bases = sqlx::query_as::<_, (Uuid, String, String)>(&bases_sql)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("apply_kml_items allowed_bases", e))?;

    if allowed_bases.is_empty() {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes bases autorizadas para importar sectores.".to_string(),
        ));
    }

    let fallback_base_id = match opts.default_base_id {
        Some(bid) if allowed_bases.iter().any(|b| b.0 == bid) => bid,
        Some(_) => {
            return Err((
                StatusCode::BAD_REQUEST,
                "La base seleccionada por defecto no existe o no está autorizada.".to_string(),
            ))
        }
        None => allowed_bases[0].0,
    };

    let fallback_base_name = allowed_bases
        .iter()
        .find(|b| b.0 == fallback_base_id)
        .map(|b| b.1.clone())
        .unwrap_or_default();

    struct PreparedKmlAction {
        item: crate::services::kml_parser::ParsedKmlSector,
        chosen_base_id: Uuid,
        existing_id: Option<Uuid>,
        warning: Option<String>,
    }

    let mut prepared: Vec<PreparedKmlAction> = Vec::with_capacity(parsed_sectors.len());
    for item in parsed_sectors {
        let mut chosen_base_id = fallback_base_id;
        let mut warning = None;
        if opts.auto_match_base_prefix
            && let Some((prefix, _)) = item.name.split_once('-') {
                let p_clean = prefix.trim().to_uppercase();
                if !p_clean.is_empty() {
                    if let Some(found_base) = allowed_bases.iter().find(|b| {
                        let code_up = b.2.trim().to_uppercase();
                        let name_up = b.1.trim().to_uppercase();
                        code_up == p_clean || name_up == p_clean || name_up.contains(&p_clean)
                    }) {
                        chosen_base_id = found_base.0;
                    } else if chosen_base_id == fallback_base_id {
                        warning = Some(format!(
                            "El prefijo '{}' de '{}' no coincide con una Base autorizada aún; se asignó a '{}'.",
                            p_clean, item.name, fallback_base_name
                        ));
                    }
                }
            }

        let existing: Option<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT id, base_id FROM sectors WHERE UPPER(TRIM(name)) = $1 LIMIT 1",
        )
        .bind(&item.name)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("apply_kml_items existing sector", e))?;

        let existing_id = match existing {
            Some((sec_id, sec_base_id)) => {
                if !auth_user.can_access_base(Some(sec_base_id)) {
                    if opts.overwrite_existing {
                        return Err((
                            StatusCode::FORBIDDEN,
                            format!(
                                "El sector '{}' pertenece a una base territorial fuera de tu alcance.",
                                item.name
                            ),
                        ));
                    }
                    Some(sec_id)
                } else {
                    Some(sec_id)
                }
            }
            None => None,
        };

        prepared.push(PreparedKmlAction {
            item,
            chosen_base_id,
            existing_id,
            warning,
        });
    }

    let mut created_count = 0usize;
    let mut updated_count = 0usize;
    let mut skipped_count = 0usize;
    let mut warnings: Vec<String> = Vec::new();
    let mut touched_ids: Vec<Uuid> = Vec::new();

    for act in prepared {
        if let Some(w) = act.warning {
            warnings.push(w);
        }
        if let Some(sec_id) = act.existing_id {
            if opts.overwrite_existing {
                sqlx::query(
                    r#"
                    UPDATE sectors
                    SET code = COALESCE(NULLIF(TRIM(code), ''), $1),
                        description = COALESCE($2, description),
                        color_hex = $3,
                        fill_opacity = $4,
                        polygon_geojson = $5,
                        updated_at = CURRENT_TIMESTAMP
                    WHERE id = $6
                    "#,
                )
                .bind(&act.item.name)
                .bind(&act.item.description)
                .bind(&act.item.color_hex)
                .bind(act.item.fill_opacity)
                .bind(&act.item.polygon_geojson)
                .bind(sec_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| crate::errors::db_err("apply_kml_items update sector", e))?;
                updated_count += 1;
                touched_ids.push(sec_id);
            } else {
                skipped_count += 1;
            }
        } else {
            let new_id = sqlx::query_scalar::<_, Uuid>(
                r#"
                INSERT INTO sectors (name, code, base_id, description, is_active, color_hex, fill_opacity, polygon_geojson)
                VALUES ($1, $2, $3, $4, TRUE, $5, $6, $7)
                RETURNING id
                "#,
            )
            .bind(&act.item.name)
            .bind(&act.item.name)
            .bind(act.chosen_base_id)
            .bind(&act.item.description)
            .bind(&act.item.color_hex)
            .bind(act.item.fill_opacity)
            .bind(&act.item.polygon_geojson)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("apply_kml_items insert sector", e))?;
            created_count += 1;
            touched_ids.push(new_id);
        }
    }

    let mut auto_assigned_pins_count = 0usize;
    if opts.auto_assign_pins && !touched_ids.is_empty() {
        let mut unique_ids = Vec::with_capacity(touched_ids.len());
        for sid in &touched_ids {
            if !unique_ids.contains(sid) {
                unique_ids.push(*sid);
            }
        }
        for sid in unique_ids {
            let match_res = run_pin_sector_matching(&mut tx, auth_user, Some(sid)).await?;
            auto_assigned_pins_count += match_res.matched_count;
        }
    }

    let mut result_sectors = Vec::with_capacity(touched_ids.len());
    for sid in touched_ids {
        result_sectors.push(fetch_sector_by_id(&mut *tx, sid).await?);
    }

    let details = format!(
        "Creados: {} · Actualizados: {} · Omitidos: {} · Pines auto-sectorizados: {}",
        created_count, updated_count, skipped_count, auto_assigned_pins_count
    );
    crate::audit::log_actor_event_tx(
        &mut tx,
        auth_user,
        crate::audit::ActivityEvent {
            module: "MAPA",
            action_type: "MAPA_IMPORT_KML",
            title: opts.audit_title,
            details: Some(&details),
            base_id: opts.default_base_id,
            target_label: Some(opts.filename),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("process_kml_bytes commit", e))?;

    Ok(ImportKmlSectorsResponse {
        created_count,
        updated_count,
        skipped_count,
        auto_assigned_pins_count,
        warnings,
        sectors: result_sectors,
    })
}

pub async fn import_kml_sectors(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    mut multipart: Multipart,
) -> Result<Json<ImportKmlSectorsResponse>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_edit_coverage_map",
        "No tienes permiso para importar polígonos KML/KMZ al Mapa de Cobertura.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let mut file_bytes: Option<Vec<u8>> = None;
    let mut filename = "sectores.kml".to_string();
    let mut default_base_id: Option<Uuid> = None;
    let mut overwrite_existing = true;
    let mut auto_match_base_prefix = true;
    let mut auto_assign_pins = true;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| crate::errors::bad_request_err("import_kml_sectors multipart", "Formato multipart inválido al subir KML/KMZ.", e))?
    {
        let field_name = field.name().unwrap_or_default().to_string();
        match field_name.as_str() {
            "file" => {
                if let Some(fname) = field.file_name() {
                    let clean_up = fname.trim();
                    let lower_up = clean_up.to_ascii_lowercase();
                    if !lower_up.ends_with(".kml") && !lower_up.ends_with(".kmz") {
                        return Err((
                            StatusCode::BAD_REQUEST,
                            "Solo se permiten archivos .kml o .kmz para importar sectores."
                                .to_string(),
                        ));
                    }
                    filename = clean_up.to_string();
                }
                let data = field
                    .bytes()
                    .await
                    .map_err(|e| crate::errors::bad_request_err("import_kml_sectors read bytes", "Error al leer el archivo KML/KMZ.", e))?;
                if data.len() > 25 * 1024 * 1024 {
                    return Err((
                        StatusCode::PAYLOAD_TOO_LARGE,
                        "El archivo KML/KMZ excede el límite máximo de 25 MB.".to_string(),
                    ));
                }
                file_bytes = Some(data.to_vec());
            }
            "default_base_id" | "base_id" => {
                let text = field.text().await.unwrap_or_default();
                if let Ok(uid) = Uuid::parse_str(text.trim()) {
                    default_base_id = Some(uid);
                }
            }
            "overwrite_existing" => {
                let text = field.text().await.unwrap_or_default();
                overwrite_existing = !text.trim().eq_ignore_ascii_case("false");
            }
            "auto_match_base_prefix" => {
                let text = field.text().await.unwrap_or_default();
                auto_match_base_prefix = !text.trim().eq_ignore_ascii_case("false");
            }
            "auto_assign_pins" => {
                let text = field.text().await.unwrap_or_default();
                auto_assign_pins = !text.trim().eq_ignore_ascii_case("false");
            }
            _ => {}
        }
    }

    let bytes = file_bytes.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            "Debes adjuntar un archivo .kml o .kmz en el campo 'file'.".to_string(),
        )
    })?;

    let title = format!("Importación KML de Cobertura: {}", filename);
    let res = process_kml_bytes(
        pool.as_ref(),
        &auth_user,
        &bytes,
        KmlImportOptions {
            filename: &filename,
            default_base_id,
            overwrite_existing,
            auto_match_base_prefix,
            auto_assign_pins,
            audit_title: &title,
        },
    )
    .await?;

    Ok(Json(res))
}

pub async fn list_docs_kml_files(
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<Vec<DocsKmlFileInfo>>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_edit_coverage_map",
        "No tienes permiso para importar polígonos KML/KMZ.",
    )?;
    let mut list = Vec::new();
    if let Some(dir) = resolve_docs_directory()
        && let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
                    continue;
                };
                let lower = fname.to_lowercase();
                if lower.ends_with(".kml") || lower.ends_with(".kmz") {
                    let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
                    list.push(DocsKmlFileInfo {
                        filename: fname.to_string(),
                        size_bytes,
                    });
                }
            }
        }
    list.sort_by(|a, b| a.filename.cmp(&b.filename));
    Ok(Json(list))
}

pub fn validate_docs_kml_filename(raw: &str) -> Result<String, (StatusCode, String)> {
    let clean = raw.trim();
    if clean.is_empty()
        || clean.len() > 180
        || clean.starts_with('.')
        || clean.contains('/')
        || clean.contains('\\')
        || clean.contains("..")
        || clean.contains(':')
        || clean.chars().any(|c| c.is_control())
    {
        return Err((StatusCode::BAD_REQUEST, "Nombre de archivo inválido.".to_string()));
    }

    let mut comps = std::path::Path::new(clean).components();
    match (comps.next(), comps.next()) {
        (Some(std::path::Component::Normal(_)), None) => {}
        _ => {
            return Err((StatusCode::BAD_REQUEST, "Nombre de archivo inválido.".to_string()));
        }
    }

    let lower = clean.to_ascii_lowercase();
    if !lower.ends_with(".kml") && !lower.ends_with(".kmz") {
        return Err((
            StatusCode::BAD_REQUEST,
            "Solo se permiten archivos .kml o .kmz desde docs/.".to_string(),
        ));
    }

    Ok(clean.to_string())
}

pub async fn import_docs_kml(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<ImportDocsKmlRequest>,
) -> Result<Json<ImportKmlSectorsResponse>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_edit_coverage_map",
        "No tienes permiso para importar archivos KML/KMZ al Mapa de Cobertura.",
    )?;

    let clean_name = validate_docs_kml_filename(&payload.filename)?;

    let pool = crate::db::require_pool(&pool)?;

    let docs_dir = resolve_docs_directory().ok_or_else(|| {
        (StatusCode::NOT_FOUND, "Directorio docs/ no encontrado en el servidor.".to_string())
    })?;

    let target_name = clean_name.clone();
    let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, (StatusCode, String)> {
        let canon_docs = std::fs::canonicalize(&docs_dir).map_err(|_| {
            (
                StatusCode::NOT_FOUND,
                "Directorio docs/ no accesible en el servidor.".to_string(),
            )
        })?;
        let candidate = docs_dir.join(&target_name);
        let symlink_meta = std::fs::symlink_metadata(&candidate).map_err(|_| {
            (
                StatusCode::NOT_FOUND,
                format!("El archivo '{}' no existe en docs/.", target_name),
            )
        })?;
        if symlink_meta.file_type().is_symlink() || !symlink_meta.is_file() {
            return Err((
                StatusCode::BAD_REQUEST,
                "Archivo inválido en docs/.".to_string(),
            ));
        }
        let canon_target = std::fs::canonicalize(&candidate).map_err(|_| {
            (
                StatusCode::NOT_FOUND,
                format!("El archivo '{}' no existe en docs/.", target_name),
            )
        })?;
        if !canon_target.starts_with(&canon_docs) {
            return Err((
                StatusCode::BAD_REQUEST,
                "Ruta de archivo fuera del directorio permitido.".to_string(),
            ));
        }
        if symlink_meta.len() > 25 * 1024 * 1024 {
            return Err((
                StatusCode::PAYLOAD_TOO_LARGE,
                "El archivo KML/KMZ excede el límite de 25 MB.".to_string(),
            ));
        }
        std::fs::read(&canon_target).map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Error leyendo el archivo KML/KMZ desde docs/.".to_string(),
            )
        })
    })
    .await
    .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Error interno leyendo archivo.".to_string()))??;

    let title = format!("Importación KML (Docs): {}", clean_name);
    let res = process_kml_bytes(
        pool.as_ref(),
        &auth_user,
        &bytes,
        KmlImportOptions {
            filename: &clean_name,
            default_base_id: payload.default_base_id,
            overwrite_existing: payload.overwrite_existing.unwrap_or(true),
            auto_match_base_prefix: payload.auto_match_base_prefix.unwrap_or(true),
            auto_assign_pins: payload.auto_assign_pins.unwrap_or(true),
            audit_title: &title,
        },
    )
    .await?;

    Ok(Json(res))
}

fn parse_csv_upper_list(raw: Option<&str>) -> Vec<String> {
    raw.unwrap_or("")
        .split(',')
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .collect()
}

fn build_map_order_type_clause(
    binds: &mut crate::db::DynBindList,
    order_types: Option<&str>,
    operation_categories: Option<&str>,
) -> String {
    let mut clause = String::new();
    let ot_list = parse_csv_upper_list(order_types);
    if !ot_list.is_empty() {
        let ph = binds.push_text_vec(ot_list);
        clause.push_str(&format!(
            " AND UPPER(TRIM(COALESCE(wo.order_type, ''))) = ANY({ph}::text[])"
        ));
    }
    let cat_list = parse_csv_upper_list(operation_categories);
    if !cat_list.is_empty() {
        let ph = binds.push_text_vec(cat_list);
        clause.push_str(&format!(
            " AND UPPER(TRIM(COALESCE(otc.operation_category, ''))) = ANY({ph}::text[])"
        ));
    }
    clause
}

fn map_status_scope_parts(raw: Option<&str>) -> (&'static str, &'static str, &'static str, String) {
    let status_scope = match raw
        .map(|s| s.trim().to_uppercase())
        .as_deref()
    {
        Some("OPEN") => "OPEN",
        Some("EXECUTED") => "EXECUTED",
        _ => "ALL",
    };

    let finished_sql = "(COALESCE(jos.target_tab, esm.operational_category, '') = 'EJECUTADA' OR UPPER(COALESCE(wo.jireh_official_status, '')) IN ('TERMINADO', 'FINALIZADO', 'REALIZADO', 'LIQUIDADO') OR COALESCE(ms.code, '') = 'CERRADA_CONFIRMADA')";
    let canceled_sql = "(COALESCE(jos.target_tab, esm.operational_category, '') = 'ANULADA' OR UPPER(COALESCE(wo.jireh_official_status, '')) IN ('ANULADO', 'CANCELADO'))";

    let scope_clause = match status_scope {
        "OPEN" => format!("AND NOT {} AND NOT {}", finished_sql, canceled_sql),
        "EXECUTED" => format!("AND {}", finished_sql),
        _ => String::new(),
    };

    (status_scope, finished_sql, canceled_sql, scope_clause)
}

fn haversine_km(lat1: f64, lng1: f64, lat2: f64, lng2: f64) -> f64 {
    const EARTH_RADIUS_KM: f64 = 6371.0088;
    let d_lat = (lat2 - lat1).to_radians();
    let d_lng = (lng2 - lng1).to_radians();
    let a = (d_lat * 0.5).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (d_lng * 0.5).sin().powi(2);
    let c = 2.0 * a.sqrt().atan2((1.0 - a).max(0.0).sqrt());
    (EARTH_RADIUS_KM * c * 1000.0).round() / 1000.0
}

fn accumulate_ring_coords(
    ring: &[Value],
    sum_lat: &mut f64,
    sum_lng: &mut f64,
    count: &mut usize,
) {
    for pt in ring {
        if let Some(arr) = pt.as_array()
            && arr.len() >= 2
            && let (Some(lng), Some(lat)) = (arr[0].as_f64(), arr[1].as_f64())
            && lat.is_finite()
            && lng.is_finite()
        {
            *sum_lat += lat;
            *sum_lng += lng;
            *count += 1;
        }
    }
}

fn geojson_centroid(geom: &Value) -> Option<(f64, f64)> {
    let gtype = geom.get("type").and_then(|v| v.as_str())?;
    let coords = geom.get("coordinates").and_then(|v| v.as_array())?;
    let (mut sum_lat, mut sum_lng, mut count) = (0.0, 0.0, 0usize);
    match gtype {
        "Polygon" => {
            if let Some(outer) = coords.first().and_then(|r| r.as_array()) {
                accumulate_ring_coords(outer, &mut sum_lat, &mut sum_lng, &mut count);
            }
        }
        "MultiPolygon" => {
            for poly in coords {
                if let Some(rings) = poly.as_array()
                    && let Some(outer) = rings.first().and_then(|r| r.as_array())
                {
                    accumulate_ring_coords(outer, &mut sum_lat, &mut sum_lng, &mut count);
                }
            }
        }
        _ => return None,
    }
    if count == 0 {
        None
    } else {
        Some((sum_lat / count as f64, sum_lng / count as f64))
    }
}

pub async fn get_map_overview(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<MapOverviewQueryParams>,
) -> Result<Json<MapOverviewResponse>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_coverage_map",
        "No tienes permiso para ver el Mapa de Cobertura.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let (_status_scope, finished_sql, canceled_sql, scope_clause) =
        map_status_scope_parts(params.status_scope.as_deref());

    let mut sec_binds = crate::db::DynBindList::starting_at(1);
    let sec_base_clause = build_base_clause(
        &mut sec_binds,
        params.bases.as_deref(),
        params.base_mode.as_deref(),
        None,
    );
    let wo_scope_clause = format!(
        "{} {}",
        auth_user.sql_base_scope_clause("wo.base_id"),
        auth_user.sql_system_scope_clause("wo.source_system")
    );
    let sector_scope_clause = auth_user.sql_base_scope_clause("s.base_id");
    let pin_scope_clause = auth_user.sql_base_scope_clause("COALESCE(sec.base_id, cl.base_id)");

    #[derive(sqlx::FromRow)]
    struct RawSectorRow {
        id: Uuid,
        name: String,
        code: Option<String>,
        base_id: Uuid,
        base_name: String,
        base_code: String,
        description: Option<String>,
        is_active: bool,
        color_hex: String,
        fill_opacity: f64,
        polygon_geojson: Option<Value>,
        colonias_count: i64,
        pinned_colonias_count: i64,
    }

    let sector_filter = params
        .base_id
        .map(|bid| format!("AND s.base_id = {}", sec_binds.push_uuid(bid)))
        .unwrap_or_default();

    let raw_sectors_query = format!(
        r#"
        SELECT
            s.id,
            s.name,
            s.code,
            s.base_id,
            b.name AS base_name,
            b.code AS base_code,
            s.description,
            s.is_active,
            COALESCE(NULLIF(TRIM(s.color_hex), ''), '#0080FF') AS color_hex,
            COALESCE(s.fill_opacity, 0.35) AS fill_opacity,
            s.polygon_geojson,
            COALESCE((SELECT COUNT(*)::int8 FROM jireh_colonia_sectors jcs WHERE jcs.sector_id = s.id), 0) AS colonias_count,
            COALESCE((
                SELECT COUNT(*)::int8
                FROM jireh_colonia_sectors jcs
                JOIN colonia_locations cl ON UPPER(TRIM(cl.colonia_name)) = UPPER(TRIM(jcs.colonia_name))
                WHERE jcs.sector_id = s.id
            ), 0) AS pinned_colonias_count
        FROM sectors s
        JOIN bases b ON b.id = s.base_id
        WHERE TRUE {sector_filter} {sec_base_clause} {sector_scope_clause}
        ORDER BY b.name ASC, s.name ASC
        "#
    );
    let raw_sectors = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, RawSectorRow>(&raw_sectors_query),
        sec_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_map_overview raw_sectors", e))?;

    #[derive(sqlx::FromRow)]
    struct SectorColoniaRow {
        sector_id: Uuid,
        colonia_name: String,
    }

    let linked_rows = sqlx::query_as::<_, SectorColoniaRow>(
        "SELECT sector_id, colonia_name FROM jireh_colonia_sectors ORDER BY colonia_name ASC",
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_map_overview linked_rows", e))?;

    let mut linked_by_sector: HashMap<Uuid, Vec<String>> = HashMap::new();
    for lr in linked_rows {
        linked_by_sector
            .entry(lr.sector_id)
            .or_default()
            .push(lr.colonia_name);
    }

    #[derive(sqlx::FromRow)]
    struct SectorMetricsRow {
        sector_id: Uuid,
        total_orders: i64,
        open_orders: i64,
        executed_orders: i64,
        canceled_orders: i64,
        installations_count: i64,
        repairs_count: i64,
        retiros_count: i64,
        otros_count: i64,
    }

    let mut met_binds = crate::db::DynBindList::starting_at(1);
    let met_single_base_clause = params
        .base_id
        .map(|bid| format!("AND b.id = {}", met_binds.push_uuid(bid)))
        .unwrap_or_default();
    let met_base_clause = build_base_clause(
        &mut met_binds,
        params.bases.as_deref(),
        params.base_mode.as_deref(),
        None,
    );
    let met_date_clause = build_date_clause(
        &mut met_binds,
        params.date_from.as_deref(),
        params.date_to.as_deref(),
        params.month.as_deref(),
    );
    let met_ot_clause = build_map_order_type_clause(
        &mut met_binds,
        params.order_types.as_deref(),
        params.operation_categories.as_deref(),
    );

    let metrics_query = format!(
        r#"
        SELECT
            COALESCE(jcs.sector_id, sec_txt.id) AS sector_id,
            COUNT(*)::BIGINT AS total_orders,
            COUNT(*) FILTER (WHERE NOT {finished_sql} AND NOT {canceled_sql})::BIGINT AS open_orders,
            COUNT(*) FILTER (WHERE {finished_sql})::BIGINT AS executed_orders,
            COUNT(*) FILTER (WHERE {canceled_sql})::BIGINT AS canceled_orders,
            COUNT(*) FILTER (WHERE UPPER(TRIM(COALESCE(otc.operation_category, ''))) = 'INSTALACION')::BIGINT AS installations_count,
            COUNT(*) FILTER (WHERE UPPER(TRIM(COALESCE(otc.operation_category, ''))) = 'REPARACION')::BIGINT AS repairs_count,
            COUNT(*) FILTER (WHERE UPPER(TRIM(COALESCE(otc.operation_category, ''))) = 'DESCONEXION_POR_RETIRO')::BIGINT AS retiros_count,
            COUNT(*) FILTER (WHERE UPPER(TRIM(COALESCE(otc.operation_category, ''))) NOT IN ('INSTALACION', 'REPARACION', 'DESCONEXION_POR_RETIRO'))::BIGINT AS otros_count
        FROM work_orders wo
        LEFT JOIN bases b ON b.id = wo.base_id
        LEFT JOIN external_status_mappings esm
             ON UPPER(TRIM(esm.source_system)) = UPPER(TRIM(COALESCE(wo.source_system, 'JIREH_SPS')))
            AND UPPER(TRIM(esm.external_status_name)) = UPPER(TRIM(wo.jireh_official_status))
        LEFT JOIN jantrar_order_statuses jos ON jos.id = esm.jantrar_status_id
        LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.name)) = UPPER(TRIM(wo.order_type))
        LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
        LEFT JOIN jireh_colonia_sectors jcs ON UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(wo.colonia))
        LEFT JOIN sectors sec_txt ON UPPER(TRIM(sec_txt.name)) = UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.sectorization), ''), '')))
        WHERE NOT wo.is_excluded_from_ense
          AND COALESCE(jcs.sector_id, sec_txt.id) IS NOT NULL
          {met_single_base_clause}
          {met_base_clause}
          {met_date_clause}
          {met_ot_clause}
          {scope_clause}
          {wo_scope_clause}
        GROUP BY COALESCE(jcs.sector_id, sec_txt.id)
        "#
    );

    let metric_rows = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, SectorMetricsRow>(&metrics_query),
        met_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_map_overview metric_rows", e))?;

    let mut metrics_map: HashMap<Uuid, SectorMetricsRow> = HashMap::new();
    for m in metric_rows {
        metrics_map.insert(m.sector_id, m);
    }

    let sectors: Vec<MapSectorView> = raw_sectors
        .into_iter()
        .map(|s| {
            let m = metrics_map.get(&s.id);
            MapSectorView {
                id: s.id,
                name: s.name,
                code: s.code,
                base_id: s.base_id,
                base_name: s.base_name,
                base_code: s.base_code,
                description: s.description,
                is_active: s.is_active,
                color_hex: s.color_hex,
                fill_opacity: s.fill_opacity,
                polygon_geojson: s.polygon_geojson,
                colonias_count: s.colonias_count,
                pinned_colonias_count: s.pinned_colonias_count,
                linked_colonias: linked_by_sector.remove(&s.id).unwrap_or_default(),
                total_orders: m.map(|x| x.total_orders).unwrap_or(0),
                open_orders: m.map(|x| x.open_orders).unwrap_or(0),
                executed_orders: m.map(|x| x.executed_orders).unwrap_or(0),
                canceled_orders: m.map(|x| x.canceled_orders).unwrap_or(0),
                installations_count: m.map(|x| x.installations_count).unwrap_or(0),
                repairs_count: m.map(|x| x.repairs_count).unwrap_or(0),
                retiros_count: m.map(|x| x.retiros_count).unwrap_or(0),
                otros_count: m.map(|x| x.otros_count).unwrap_or(0),
            }
        })
        .collect();

    let mut wo_agg_binds = crate::db::DynBindList::starting_at(1);
    let pin_single_base_clause = params
        .base_id
        .map(|bid| format!("AND b.id = {}", wo_agg_binds.push_uuid(bid)))
        .unwrap_or_default();
    let pin_agg_base_clause = build_base_clause(
        &mut wo_agg_binds,
        params.bases.as_deref(),
        params.base_mode.as_deref(),
        None,
    );
    let pin_date_clause = build_date_clause(
        &mut wo_agg_binds,
        params.date_from.as_deref(),
        params.date_to.as_deref(),
        params.month.as_deref(),
    );
    let pin_ot_clause = build_map_order_type_clause(
        &mut wo_agg_binds,
        params.order_types.as_deref(),
        params.operation_categories.as_deref(),
    );

    #[derive(sqlx::FromRow)]
    struct ColoniaWoAggRow {
        colonia_name: String,
        base_name: Option<String>,
        total_orders: i64,
        open_orders: i64,
        installations_count: i64,
        repairs_count: i64,
    }

    // Una sola agregación sobre work_orders compartida por colonia_pins y unlocated_colonias (evita doble escaneo y sort en disco)
    let wo_colonia_agg_query = format!(
        r#"
        SELECT
            UPPER(TRIM(wo.colonia)) AS colonia_name,
            MAX(b.name) AS base_name,
            COUNT(*)::BIGINT AS total_orders,
            COUNT(*) FILTER (WHERE NOT {finished_sql} AND NOT {canceled_sql})::BIGINT AS open_orders,
            COUNT(*) FILTER (WHERE UPPER(TRIM(COALESCE(otc.operation_category, ''))) = 'INSTALACION')::BIGINT AS installations_count,
            COUNT(*) FILTER (WHERE UPPER(TRIM(COALESCE(otc.operation_category, ''))) = 'REPARACION')::BIGINT AS repairs_count
        FROM work_orders wo
        LEFT JOIN bases b ON b.id = wo.base_id
        LEFT JOIN external_status_mappings esm
             ON UPPER(TRIM(esm.source_system)) = UPPER(TRIM(COALESCE(wo.source_system, 'JIREH_SPS')))
            AND UPPER(TRIM(esm.external_status_name)) = UPPER(TRIM(wo.jireh_official_status))
        LEFT JOIN jantrar_order_statuses jos ON jos.id = esm.jantrar_status_id
        LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.name)) = UPPER(TRIM(wo.order_type))
        LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
        WHERE NOT wo.is_excluded_from_ense
          AND wo.colonia IS NOT NULL AND TRIM(wo.colonia) != ''
          {pin_single_base_clause}
          {pin_agg_base_clause}
          {pin_date_clause}
          {pin_ot_clause}
          {scope_clause}
          {wo_scope_clause}
        GROUP BY UPPER(TRIM(wo.colonia))
        "#
    );

    let wo_col_agg_rows = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, ColoniaWoAggRow>(&wo_colonia_agg_query),
        wo_agg_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_map_overview wo_colonia_agg", e))?;

    let mut agg_by_col: HashMap<String, ColoniaWoAggRow> = HashMap::with_capacity(wo_col_agg_rows.len());
    let mut nonzero_col_keys: Vec<String> = Vec::new();
    for row in wo_col_agg_rows {
        if row.total_orders > 0 {
            nonzero_col_keys.push(row.colonia_name.clone());
        }
        agg_by_col.insert(row.colonia_name.clone(), row);
    }

    let mut cl_binds = crate::db::DynBindList::starting_at(1);
    let pin_raw_clause = build_base_clause_for_expr(
        &mut cl_binds,
        params.bases.as_deref(),
        params.base_mode.as_deref(),
        None,
        "COALESCE(sb.code, cb.code, '')",
        "COALESCE(sb.name, cb.name, '')",
    );
    let pin_base_cond = if pin_raw_clause.is_empty() {
        "TRUE".to_string()
    } else if params.base_mode.as_deref() == Some("exclude") {
        pin_raw_clause.trim_start_matches("AND ").trim().to_string()
    } else {
        let inner = pin_raw_clause.trim_start_matches("AND ").trim();
        let nz_ph = cl_binds.push_text_vec(nonzero_col_keys);
        format!("({} OR UPPER(TRIM(cl.colonia_name)) = ANY({}::text[]))", inner, nz_ph)
    };
    let pin_scope_cond = if pin_scope_clause.trim().is_empty() {
        "TRUE".to_string()
    } else {
        pin_scope_clause.trim_start_matches("AND ").trim().to_string()
    };

    #[derive(sqlx::FromRow)]
    struct PinMetaRow {
        id: Uuid,
        colonia_name: String,
        col_key: String,
        base_id: Option<Uuid>,
        base_name: Option<String>,
        latitude: f64,
        longitude: f64,
        source: String,
        sector_id: Option<Uuid>,
        sector_name: Option<String>,
        sector_color: Option<String>,
        include_pin: bool,
    }

    let pins_meta_query = format!(
        r#"
        SELECT
            cl.id,
            cl.colonia_name,
            UPPER(TRIM(cl.colonia_name)) AS col_key,
            COALESCE(sec.base_id, cl.base_id) AS base_id,
            COALESCE(sb.name, cb.name) AS base_name,
            cl.latitude,
            cl.longitude,
            cl.source,
            sec.id AS sector_id,
            sec.name AS sector_name,
            sec.color_hex AS sector_color,
            COALESCE(({pin_scope_cond}) AND ({pin_base_cond}), FALSE) AS include_pin
        FROM colonia_locations cl
        LEFT JOIN bases cb ON cb.id = cl.base_id
        LEFT JOIN jireh_colonia_sectors jcs ON UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(cl.colonia_name))
        LEFT JOIN sectors sec ON sec.id = jcs.sector_id
        LEFT JOIN bases sb ON sb.id = sec.base_id
        "#
    );

    let pin_meta_rows = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, PinMetaRow>(&pins_meta_query),
        cl_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_map_overview colonia_pins_meta", e))?;

    let mut all_cl_keys: std::collections::HashSet<String> = std::collections::HashSet::with_capacity(pin_meta_rows.len());
    let mut colonia_pins: Vec<MapColoniaPinView> = Vec::new();
    for r in pin_meta_rows {
        all_cl_keys.insert(r.col_key.clone());
        if !r.include_pin {
            continue;
        }
        let agg = agg_by_col.get(&r.col_key);
        colonia_pins.push(MapColoniaPinView {
            id: r.id,
            colonia_name: r.colonia_name,
            base_id: r.base_id,
            base_name: r.base_name,
            latitude: r.latitude,
            longitude: r.longitude,
            source: r.source,
            sector_id: r.sector_id,
            sector_name: r.sector_name,
            sector_color: r.sector_color,
            total_orders: agg.map(|a| a.total_orders).unwrap_or(0),
            open_orders: agg.map(|a| a.open_orders).unwrap_or(0),
            installations_count: agg.map(|a| a.installations_count).unwrap_or(0),
            repairs_count: agg.map(|a| a.repairs_count).unwrap_or(0),
        });
    }
    colonia_pins.sort_by(|a, b| b.total_orders.cmp(&a.total_orders).then_with(|| a.colonia_name.cmp(&b.colonia_name)));

    #[derive(sqlx::FromRow)]
    struct JcsSectorRow {
        col_key: String,
        sector_id: Option<Uuid>,
        sector_name: Option<String>,
    }

    let jcs_sec_rows = sqlx::query_as::<_, JcsSectorRow>(
        r#"
        SELECT
            UPPER(TRIM(jcs.colonia_name)) AS col_key,
            MAX(sec.id::text)::uuid AS sector_id,
            MAX(sec.name) AS sector_name
        FROM jireh_colonia_sectors jcs
        LEFT JOIN sectors sec ON sec.id = jcs.sector_id
        GROUP BY 1
        "#,
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_map_overview jcs_sector_meta", e))?;

    let mut jcs_sec_map: HashMap<String, (Option<Uuid>, Option<String>)> = HashMap::with_capacity(jcs_sec_rows.len());
    for jr in jcs_sec_rows {
        jcs_sec_map.insert(jr.col_key, (jr.sector_id, jr.sector_name));
    }

    let mut unlocated_colonias: Vec<UnlocatedColoniaItem> = agg_by_col
        .into_iter()
        .filter(|(k, _)| !all_cl_keys.contains(k))
        .map(|(k, a)| {
            let (sector_id, sector_name) = jcs_sec_map.get(&k).cloned().unwrap_or((None, None));
            UnlocatedColoniaItem {
                colonia_name: a.colonia_name,
                base_name: a.base_name,
                total_orders: a.total_orders,
                open_orders: a.open_orders,
                installations_count: a.installations_count,
                repairs_count: a.repairs_count,
                sector_id,
                sector_name,
            }
        })
        .collect();
    unlocated_colonias.sort_by(|a, b| b.total_orders.cmp(&a.total_orders).then_with(|| a.colonia_name.cmp(&b.colonia_name)));

    Ok(Json(MapOverviewResponse {
        sectors,
        colonia_pins,
        unlocated_colonias,
    }))
}

pub async fn locate_map_point(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<LocateMapPointQueryParams>,
) -> Result<Json<LocateMapPointResponse>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_coverage_map",
        "No tienes permiso para consultar ubicaciones en el Mapa de Cobertura.",
    )?;
    if !params.lat.is_finite()
        || !params.lng.is_finite()
        || !(-90.0..=90.0).contains(&params.lat)
        || !(-180.0..=180.0).contains(&params.lng)
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "Coordenadas inválidas. Usa latitud (-90..90) y longitud (-180..180).".to_string(),
        ));
    }
    let pool = crate::db::require_pool(&pool)?;

    let effective_scope_raw = params.status_scope.as_deref().or(Some("OPEN"));
    let (_status_scope, finished_sql, canceled_sql, scope_clause) =
        map_status_scope_parts(effective_scope_raw);
    let wo_scope_clause = format!(
        "{} {}",
        auth_user.sql_base_scope_clause("wo.base_id"),
        auth_user.sql_system_scope_clause("wo.source_system")
    );
    let sector_scope_clause = auth_user.sql_base_scope_clause("s.base_id");
    let pin_scope_clause = auth_user.sql_base_scope_clause("COALESCE(sec.base_id, cl.base_id)");

    #[derive(sqlx::FromRow)]
    struct SectorPolyRow {
        id: Uuid,
        name: String,
        code: Option<String>,
        base_id: Uuid,
        base_name: String,
        color_hex: String,
        polygon_geojson: Value,
    }

    let mut sec_binds = crate::db::DynBindList::starting_at(1);
    let sec_single_base = params
        .base_id
        .map(|bid| format!("AND s.base_id = {}", sec_binds.push_uuid(bid)))
        .unwrap_or_default();
    let sec_base_clause = build_base_clause(
        &mut sec_binds,
        params.bases.as_deref(),
        params.base_mode.as_deref(),
        None,
    );
    let sec_sql = format!(
        r#"
        SELECT
            s.id,
            s.name,
            s.code,
            s.base_id,
            b.name AS base_name,
            COALESCE(NULLIF(TRIM(s.color_hex), ''), '#0080FF') AS color_hex,
            s.polygon_geojson
        FROM sectors s
        JOIN bases b ON b.id = s.base_id
        WHERE s.is_active = TRUE
          AND s.polygon_geojson IS NOT NULL
          {sec_single_base}
          {sec_base_clause}
          {sector_scope_clause}
        ORDER BY b.name ASC, s.name ASC
        "#
    );
    let poly_rows = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, SectorPolyRow>(&sec_sql),
        sec_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("locate_map_point sectors", e))?;

    let mut sector_candidates: Vec<LocatePointSectorCandidate> = poly_rows
        .into_iter()
        .map(|row| {
            let inside = point_in_geojson(params.lat, params.lng, &row.polygon_geojson);
            let dist = geojson_centroid(&row.polygon_geojson)
                .map(|(clat, clng)| haversine_km(params.lat, params.lng, clat, clng));
            LocatePointSectorCandidate {
                id: row.id,
                name: row.name,
                code: row.code,
                base_id: row.base_id,
                base_name: row.base_name,
                color_hex: row.color_hex,
                inside_polygon: inside,
                distance_km: dist,
            }
        })
        .collect();

    sector_candidates.sort_by(|a, b| {
        b.inside_polygon
            .cmp(&a.inside_polygon)
            .then_with(|| {
                a.distance_km
                    .unwrap_or(f64::MAX)
                    .total_cmp(&b.distance_km.unwrap_or(f64::MAX))
            })
    });

    let matched_sector = sector_candidates.iter().find(|s| s.inside_polygon).cloned();
    let nearest_sectors: Vec<LocatePointSectorCandidate> =
        sector_candidates.into_iter().take(3).collect();

    #[derive(sqlx::FromRow)]
    struct RawPinCountRow {
        colonia_name: String,
        latitude: f64,
        longitude: f64,
        sector_id: Option<Uuid>,
        sector_name: Option<String>,
        sector_color: Option<String>,
        open_orders: i64,
        total_orders: i64,
    }

    let mut col_binds = crate::db::DynBindList::starting_at(1);
    let col_single_base = params
        .base_id
        .map(|bid| format!("AND b.id = {}", col_binds.push_uuid(bid)))
        .unwrap_or_default();
    let col_agg_base = build_base_clause(
        &mut col_binds,
        params.bases.as_deref(),
        params.base_mode.as_deref(),
        None,
    );
    let col_ot_clause = build_map_order_type_clause(
        &mut col_binds,
        params.order_types.as_deref(),
        params.operation_categories.as_deref(),
    );
    let col_pin_base = build_base_clause_for_expr(
        &mut col_binds,
        params.bases.as_deref(),
        params.base_mode.as_deref(),
        None,
        "COALESCE(sb.code, cb.code, '')",
        "COALESCE(sb.name, cb.name, '')",
    );
    let col_sql = format!(
        r#"
        SELECT
            cl.colonia_name,
            cl.latitude,
            cl.longitude,
            sec.id AS sector_id,
            sec.name AS sector_name,
            sec.color_hex AS sector_color,
            COALESCE(agg.open_orders, 0)::BIGINT AS open_orders,
            COALESCE(agg.total_orders, 0)::BIGINT AS total_orders
        FROM colonia_locations cl
        LEFT JOIN bases cb ON cb.id = cl.base_id
        LEFT JOIN jireh_colonia_sectors jcs ON UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(cl.colonia_name))
        LEFT JOIN sectors sec ON sec.id = jcs.sector_id
        LEFT JOIN bases sb ON sb.id = sec.base_id
        LEFT JOIN (
            SELECT
                UPPER(TRIM(wo.colonia)) AS c_key,
                COUNT(*)::BIGINT AS total_orders,
                COUNT(*) FILTER (WHERE NOT {finished_sql} AND NOT {canceled_sql})::BIGINT AS open_orders
            FROM work_orders wo
            LEFT JOIN bases b ON b.id = wo.base_id
            LEFT JOIN external_status_mappings esm
                 ON UPPER(TRIM(esm.source_system)) = UPPER(TRIM(COALESCE(wo.source_system, 'JIREH_SPS')))
                AND UPPER(TRIM(esm.external_status_name)) = UPPER(TRIM(wo.jireh_official_status))
            LEFT JOIN jantrar_order_statuses jos ON jos.id = esm.jantrar_status_id
            LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.name)) = UPPER(TRIM(wo.order_type))
            LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
            WHERE NOT wo.is_excluded_from_ense
              AND wo.colonia IS NOT NULL AND TRIM(wo.colonia) != ''
              {col_single_base}
              {col_agg_base}
              {col_ot_clause}
              {scope_clause}
              {wo_scope_clause}
            GROUP BY UPPER(TRIM(wo.colonia))
        ) agg ON agg.c_key = UPPER(TRIM(cl.colonia_name))
        WHERE TRUE {pin_scope_clause} {col_pin_base}
        "#
    );
    let pin_rows = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, RawPinCountRow>(&col_sql),
        col_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("locate_map_point colonias", e))?;

    let mut colonia_dist_map: HashMap<String, f64> = HashMap::new();
    let mut colonia_candidates: Vec<LocatePointColoniaCandidate> = pin_rows
        .into_iter()
        .map(|p| {
            let dist = haversine_km(params.lat, params.lng, p.latitude, p.longitude);
            colonia_dist_map.insert(p.colonia_name.trim().to_uppercase(), dist);
            LocatePointColoniaCandidate {
                colonia_name: p.colonia_name,
                latitude: p.latitude,
                longitude: p.longitude,
                sector_id: p.sector_id,
                sector_name: p.sector_name,
                sector_color: p.sector_color,
                distance_km: dist,
                open_orders: p.open_orders,
                total_orders: p.total_orders,
            }
        })
        .collect();
    colonia_candidates.sort_by(|a, b| a.distance_km.total_cmp(&b.distance_km));

    let close_colonia_keys: Vec<String> = colonia_candidates
        .iter()
        .filter(|c| c.distance_km <= 3.5)
        .take(8)
        .map(|c| c.colonia_name.trim().to_uppercase())
        .collect();
    let fallback_colonia_keys: Vec<String> = colonia_candidates
        .iter()
        .filter(|c| c.distance_km <= 15.0)
        .take(5)
        .map(|c| c.colonia_name.trim().to_uppercase())
        .collect();
    let nearest_colonias: Vec<LocatePointColoniaCandidate> =
        colonia_candidates.into_iter().take(5).collect();

    let limit = params.limit.unwrap_or(40).clamp(1, 100);
    let fetch_limit = (limit * 4).clamp(60, 250);
    let matched_sector_id = matched_sector.as_ref().map(|s| s.id);
    let fallback_sector_id = matched_sector_id.or_else(|| nearest_sectors.first().map(|s| s.id));
    let target_colonia_keys = if matched_sector_id.is_some() {
        close_colonia_keys
    } else {
        fallback_colonia_keys
    };

    let nearby_orders = if matched_sector_id.is_none()
        && target_colonia_keys.is_empty()
        && fallback_sector_id.is_none()
    {
        Vec::new()
    } else {
        let mut ord_binds = crate::db::DynBindList::starting_at(1);
        let ord_single_base = params
            .base_id
            .map(|bid| format!("AND b.id = {}", ord_binds.push_uuid(bid)))
            .unwrap_or_default();
        let ord_base_clause = build_base_clause(
            &mut ord_binds,
            params.bases.as_deref(),
            params.base_mode.as_deref(),
            None,
        );
        let ord_ot_clause = build_map_order_type_clause(
            &mut ord_binds,
            params.order_types.as_deref(),
            params.operation_categories.as_deref(),
        );

        let mut spatial_terms: Vec<String> = Vec::new();
        if let Some(sec) = &matched_sector {
            let sid_ph = ord_binds.push_uuid(sec.id);
            let sname_ph = ord_binds.push_text(sec.name.trim().to_uppercase());
            spatial_terms.push(format!(
                "(wo.resolved_sector_id = {sid_ph} OR jcs.sector_id = {sid_ph} OR UPPER(TRIM(COALESCE(wo.sectorization, ''))) = {sname_ph})"
            ));
        } else if let Some(near_sec) = nearest_sectors
            .first()
            .filter(|s| s.distance_km.unwrap_or(f64::MAX) <= 10.0)
        {
            let sid_ph = ord_binds.push_uuid(near_sec.id);
            let sname_ph = ord_binds.push_text(near_sec.name.trim().to_uppercase());
            spatial_terms.push(format!(
                "(wo.resolved_sector_id = {sid_ph} OR jcs.sector_id = {sid_ph} OR UPPER(TRIM(COALESCE(wo.sectorization, ''))) = {sname_ph})"
            ));
        }
        if !target_colonia_keys.is_empty() {
            let col_ph = ord_binds.push_text_vec(target_colonia_keys);
            spatial_terms.push(format!("UPPER(TRIM(COALESCE(wo.colonia, ''))) = ANY({col_ph}::text[])"));
        }
        let spatial_clause = if spatial_terms.is_empty() {
            "AND FALSE".to_string()
        } else {
            format!("AND ({})", spatial_terms.join(" OR "))
        };
        let lim_ph = ord_binds.push_i64(fetch_limit);

        let orders_sql = format!(
            r#"
            SELECT
                wo.id,
                COALESCE(wo.customer_code, '') AS customer_code,
                COALESCE(wo.sequential, '') AS sequential,
                COALESCE(wo.customer_name, '') AS customer_name,
                wo.colonia,
                wo.address_detail,
                wo.nap,
                wo.poste,
                COALESCE(wo.order_type, '') AS order_type,
                otc.operation_category,
                COALESCE(wo.jireh_official_status, '') AS jireh_official_status,
                ms.name AS mct_status_name,
                ms.color_hex AS mct_status_color,
                b.name AS base_name,
                COALESCE(sec.id, jcs.sector_id) AS sector_id,
                COALESCE(sec.name, NULLIF(TRIM(wo.sectorization), '')) AS sector_name,
                t.full_name AS scheduled_technician_name,
                wo.origin_registered_at
            FROM work_orders wo
            JOIN bases b ON b.id = wo.base_id
            LEFT JOIN external_status_mappings esm
                 ON UPPER(TRIM(esm.source_system)) = UPPER(TRIM(COALESCE(wo.source_system, 'JIREH_SPS')))
                AND UPPER(TRIM(esm.external_status_name)) = UPPER(TRIM(wo.jireh_official_status))
            LEFT JOIN jantrar_order_statuses jos ON jos.id = esm.jantrar_status_id
            LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.name)) = UPPER(TRIM(wo.order_type))
            LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
            LEFT JOIN jireh_colonia_sectors jcs ON UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(wo.colonia))
            LEFT JOIN sectors sec ON sec.id = COALESCE(wo.resolved_sector_id, jcs.sector_id)
            LEFT JOIN technicians t ON t.id = wo.scheduled_technician_id
            WHERE NOT wo.is_excluded_from_ense
              {ord_single_base}
              {ord_base_clause}
              {ord_ot_clause}
              {scope_clause}
              {wo_scope_clause}
              {spatial_clause}
            ORDER BY (wo.scheduled_technician_id IS NOT NULL) ASC, COALESCE(wo.origin_registered_at, wo.created_at) ASC
            LIMIT {lim_ph}
            "#
        );

        let rows = crate::db::apply_dyn_binds_as(
            sqlx::query_as::<_, LocatePointOrderItem>(&orders_sql),
            ord_binds.values(),
        )
        .fetch_all(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("locate_map_point orders", e))?;

        let mut enriched: Vec<LocatePointOrderView> = rows
            .into_iter()
            .map(|order| {
                let dist = order
                    .colonia
                    .as_deref()
                    .map(|c| c.trim().to_uppercase())
                    .and_then(|k| colonia_dist_map.get(&k).copied());
                LocatePointOrderView {
                    order,
                    colonia_distance_km: dist,
                }
            })
            .collect();

        enriched.sort_by(|a, b| {
            let a_in_sec = matched_sector_id
                .map(|sid| a.order.sector_id == Some(sid))
                .unwrap_or(false);
            let b_in_sec = matched_sector_id
                .map(|sid| b.order.sector_id == Some(sid))
                .unwrap_or(false);
            b_in_sec
                .cmp(&a_in_sec)
                .then_with(|| {
                    a.order
                        .scheduled_technician_name
                        .is_some()
                        .cmp(&b.order.scheduled_technician_name.is_some())
                })
                .then_with(|| {
                    a.colonia_distance_km
                        .unwrap_or(f64::MAX)
                        .total_cmp(&b.colonia_distance_km.unwrap_or(f64::MAX))
                })
                .then_with(|| a.order.origin_registered_at.cmp(&b.order.origin_registered_at))
        });

        enriched.truncate(limit as usize);
        enriched
    };

    Ok(Json(LocateMapPointResponse {
        latitude: params.lat,
        longitude: params.lng,
        matched_sector,
        nearest_sectors,
        nearest_colonias,
        nearby_orders,
    }))
}

pub async fn save_colonia_pin(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<SaveColoniaPinRequest>,
) -> Result<Json<SaveColoniaPinResponse>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_edit_coverage_map",
        "No tienes permiso para ubicar o mover pines en el Mapa de Cobertura.",
    )?;
    if !auth_user.all_bases
        && let Some(bid) = payload.base_id
            && !auth_user.can_access_base(Some(bid)) {
                return Err((StatusCode::FORBIDDEN, "No tienes acceso a la base seleccionada.".to_string()));
            }
    let pool = crate::db::require_pool(&pool)?;

    let colonia_name = payload.colonia_name.trim().to_uppercase();
    if colonia_name.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "El nombre de la colonia es obligatorio.".to_string(),
        ));
    }
    if !payload.latitude.is_finite() || !payload.longitude.is_finite() {
        return Err((StatusCode::BAD_REQUEST, "Coordenadas inválidas.".to_string()));
    }

    if !auth_user.all_bases {
        let existing_owner_base: Option<Uuid> = sqlx::query_scalar(
            r#"
            SELECT COALESCE(sec.base_id, cl.base_id)
            FROM colonia_locations cl
            LEFT JOIN jireh_colonia_sectors jcs ON UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(cl.colonia_name))
            LEFT JOIN sectors sec ON sec.id = jcs.sector_id
            WHERE UPPER(TRIM(cl.colonia_name)) = $1
            LIMIT 1
            "#,
        )
        .bind(&colonia_name)
        .fetch_optional(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("save_colonia_pin check owner base", e))?
        .flatten();

        if let Some(owner_bid) = existing_owner_base
            && !auth_user.can_access_base(Some(owner_bid)) {
                return Err((
                    StatusCode::FORBIDDEN,
                    "Esta colonia pertenece a una base territorial fuera de tu alcance.".to_string(),
                ));
            }
    }

    let source = payload
        .source
        .as_deref()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "MANUAL".to_string());

    let mut auto_matched_sector_id: Option<Uuid> = None;
    let mut auto_matched_sector_name: Option<String> = None;
    let mut resolved_base_id = payload.base_id;

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("save_colonia_pin begin tx", e))?;

    if payload.auto_assign_sector.unwrap_or(true) {
        #[derive(sqlx::FromRow)]
        struct PolyCandidate {
            id: Uuid,
            name: String,
            base_id: Uuid,
            polygon_geojson: Option<Value>,
        }

        let sec_scope = auth_user.sql_base_scope_clause("base_id");
        let cand_sql = format!(
            "SELECT id, name, base_id, polygon_geojson FROM sectors WHERE is_active = TRUE AND polygon_geojson IS NOT NULL {} ORDER BY name ASC",
            sec_scope
        );
        let candidates = sqlx::query_as::<_, PolyCandidate>(&cand_sql)
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("save_colonia_pin candidates", e))?;

        if let Some(found) = candidates.into_iter().find(|s| {
            s.polygon_geojson
                .as_ref()
                .map(|g| point_in_geojson(payload.latitude, payload.longitude, g))
                .unwrap_or(false)
        }) {
            auto_matched_sector_id = Some(found.id);
            auto_matched_sector_name = Some(found.name.clone());
            resolved_base_id = Some(found.base_id);
            link_colonia_to_sector_db(
                &mut tx,
                &auth_user,
                &colonia_name,
                found.id,
                &found.name,
                found.base_id,
            )
            .await?;
        }
    }

    if !auth_user.all_bases && !auth_user.can_access_base(resolved_base_id) {
        if resolved_base_id.is_none() {
            resolved_base_id = auth_user.allowed_base_ids.first().copied();
        }
        if !auth_user.can_access_base(resolved_base_id) {
            return Err((
                StatusCode::FORBIDDEN,
                "Debes ubicar el pin dentro de un sector o base autorizada.".to_string(),
            ));
        }
    }

    let pin_id = sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO colonia_locations (colonia_name, base_id, latitude, longitude, source, updated_at)
        VALUES ($1, $2, $3, $4, $5, CURRENT_TIMESTAMP)
        ON CONFLICT (colonia_name) DO UPDATE
        SET base_id = COALESCE(EXCLUDED.base_id, colonia_locations.base_id),
            latitude = EXCLUDED.latitude,
            longitude = EXCLUDED.longitude,
            source = EXCLUDED.source,
            updated_at = CURRENT_TIMESTAMP
        RETURNING id
        "#,
    )
    .bind(&colonia_name)
    .bind(resolved_base_id)
    .bind(payload.latitude)
    .bind(payload.longitude)
    .bind(&source)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("save_colonia_pin upsert", e))?;

    let wo_scope = format!(
        "{} {}",
        auth_user.sql_base_scope_clause("wo.base_id"),
        auth_user.sql_system_scope_clause("wo.source_system")
    );
    let pin_sql = format!(
        r#"
        SELECT
            cl.id,
            cl.colonia_name,
            COALESCE(sec.base_id, cl.base_id) AS base_id,
            COALESCE(sb.name, cb.name) AS base_name,
            cl.latitude,
            cl.longitude,
            cl.source,
            sec.id AS sector_id,
            sec.name AS sector_name,
            sec.color_hex AS sector_color,
            COALESCE((SELECT COUNT(*)::BIGINT FROM work_orders wo WHERE NOT wo.is_excluded_from_ense AND UPPER(TRIM(wo.colonia)) = UPPER(TRIM(cl.colonia_name)) {}), 0) AS total_orders,
            0::BIGINT AS open_orders,
            0::BIGINT AS installations_count,
            0::BIGINT AS repairs_count
        FROM colonia_locations cl
        LEFT JOIN bases cb ON cb.id = cl.base_id
        LEFT JOIN jireh_colonia_sectors jcs ON UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(cl.colonia_name))
        LEFT JOIN sectors sec ON sec.id = jcs.sector_id
        LEFT JOIN bases sb ON sb.id = sec.base_id
        WHERE cl.id = $1
        "#,
        wo_scope
    );
    let pin = sqlx::query_as::<_, MapColoniaPinView>(&pin_sql)
        .bind(pin_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("save_colonia_pin reload", e))?;

    let title = format!("Pin de Colonia Guardado: {}", pin.colonia_name);
    let details = match &auto_matched_sector_name {
        Some(sec) => format!("Lat: {:.5}, Lng: {:.5} · Auto-asignado a sector '{}'", pin.latitude, pin.longitude, sec),
        None => format!("Lat: {:.5}, Lng: {:.5}", pin.latitude, pin.longitude),
    };
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "MAPA",
            action_type: "MAPA_PIN_COLONIA",
            title: &title,
            details: Some(&details),
            base_id: pin.base_id,
            target_label: Some(&pin.colonia_name),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("save_colonia_pin commit", e))?;

    Ok(Json(SaveColoniaPinResponse {
        pin,
        auto_matched_sector_id,
        auto_matched_sector_name,
    }))
}

pub async fn delete_colonia_pin(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(colonia_name): Path<String>,
) -> Result<StatusCode, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_edit_coverage_map",
        "No tienes permiso para quitar pines del Mapa de Cobertura.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let clean_col = colonia_name.trim().to_uppercase();
    if !auth_user.all_bases {
        let pin_base: Option<Uuid> = sqlx::query_scalar(
            r#"
            SELECT COALESCE(sec.base_id, cl.base_id)
            FROM colonia_locations cl
            LEFT JOIN jireh_colonia_sectors jcs ON UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(cl.colonia_name))
            LEFT JOIN sectors sec ON sec.id = jcs.sector_id
            WHERE UPPER(TRIM(cl.colonia_name)) = $1
            LIMIT 1
            "#,
        )
        .bind(&clean_col)
        .fetch_optional(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("delete_colonia_pin lookup base", e))?
        .flatten();

        if let Some(p_bid) = pin_base
            && !auth_user.can_access_base(Some(p_bid)) {
                return Err((
                    StatusCode::FORBIDDEN,
                    "No tienes acceso para eliminar pines de una base territorial fuera de tu alcance.".to_string(),
                ));
            }
    }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("delete_colonia_pin begin tx", e))?;

    sqlx::query("DELETE FROM colonia_locations WHERE UPPER(TRIM(colonia_name)) = $1")
        .bind(&clean_col)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_colonia_pin", e))?;

    let title = format!("Pin de Colonia Retirado: {}", clean_col);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "MAPA",
            action_type: "MAPA_PIN_ELIMINADO",
            title: &title,
            target_label: Some(&clean_col),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("delete_colonia_pin commit", e))?;

    Ok(StatusCode::NO_CONTENT)
}

pub async fn recalculate_map_sectors(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<RecalculateMapSectorsResponse>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_edit_coverage_map",
        "No tienes permiso para auto-sectorizar el Mapa de Cobertura.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("recalculate_map_sectors begin tx", e))?;

    let res = run_pin_sector_matching(&mut tx, &auth_user, None).await?;
    let details = format!(
        "Revisados: {} · Vinculados: {} · Sin sector: {}",
        res.pins_checked, res.matched_count, res.unmatched_count
    );
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "MAPA",
            action_type: "MAPA_RECALCULO_SECTORES",
            title: "Auto-sectorización de Colonias en Mapa",
            details: Some(&details),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("recalculate_map_sectors commit", e))?;

    Ok(Json(res))
}

pub async fn geocode_colonia(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(config): Extension<Config>,
    Extension(geocode_service): Extension<Arc<GeocodeService>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<GeocodeColoniaRequest>,
) -> Result<Json<GeocodeColoniaResponse>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_edit_coverage_map",
        "No tienes permiso para geocodificar colonias en el Mapa de Cobertura.",
    )?;

    let pool = crate::db::require_pool(&pool)?;

    if !auth_user.all_bases
        && let Some(bid) = payload.base_id
        && !auth_user.can_access_base(Some(bid))
    {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes acceso a la base seleccionada para geocodificar.".to_string(),
        ));
    }

    let mut effective_base_name = payload
        .base_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    if let Some(bid) = payload.base_id
        && effective_base_name.is_none()
        && let Some(bname) = sqlx::query_scalar::<_, String>("SELECT name FROM bases WHERE id = $1")
            .bind(bid)
            .fetch_optional(pool.as_ref())
            .await
            .map_err(|e| crate::errors::db_err("geocode_colonia lookup base_id", e))?
    {
        effective_base_name = Some(bname);
    }

    if !auth_user.all_bases
        && payload.base_id.is_none()
        && let Some(ref bname) = effective_base_name
    {
        let matched_bid: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM bases WHERE UPPER(TRIM(name)) = UPPER(TRIM($1)) LIMIT 1")
                .bind(bname)
                .fetch_optional(pool.as_ref())
                .await
                .map_err(|e| crate::errors::db_err("geocode_colonia lookup base_name", e))?;
        if let Some(bid) = matched_bid
            && !auth_user.can_access_base(Some(bid))
        {
            return Err((
                StatusCode::FORBIDDEN,
                "La base indicada está fuera de tu alcance territorial.".to_string(),
            ));
        }
    }

    if !auth_user.all_bases {
        let col_upper = payload.colonia_name.trim().to_uppercase();
        let owner_base: Option<Uuid> = sqlx::query_scalar(
            r#"
            SELECT COALESCE(sec.base_id, cl.base_id)
            FROM colonia_locations cl
            LEFT JOIN jireh_colonia_sectors jcs ON UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(cl.colonia_name))
            LEFT JOIN sectors sec ON sec.id = jcs.sector_id
            WHERE UPPER(TRIM(cl.colonia_name)) = $1
            LIMIT 1
            "#,
        )
        .bind(&col_upper)
        .fetch_optional(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("geocode_colonia owner base", e))?
        .flatten();
        if let Some(owner_bid) = owner_base
            && !auth_user.can_access_base(Some(owner_bid))
        {
            return Err((
                StatusCode::FORBIDDEN,
                "Esta colonia pertenece a una base fuera de tu alcance territorial.".to_string(),
            ));
        }
    }

    let result = geocode_service
        .geocode_colonia(
            pool.as_ref(),
            &config,
            &payload.colonia_name,
            effective_base_name.as_deref(),
        )
        .await?;

    Ok(Json(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_docs_kml_filename_against_traversal_and_drive_prefixes() {
        assert!(validate_docs_kml_filename("COBERTURA MCT CABLENET.kml").is_ok());
        assert!(validate_docs_kml_filename("mapa.KMZ").is_ok());

        for bad in [
            "",
            "   ",
            "../secret.kml",
            "..\\secret.kml",
            "sub/map.kml",
            "sub\\map.kml",
            "C:secret.kml",
            "C:\\Windows\\system.kml",
            ".hidden.kml",
            "malicious.txt",
            "archive.zip",
            "bad\0.kml",
        ] {
            assert!(
                validate_docs_kml_filename(bad).is_err(),
                "Debe rechazarse nombre inseguro: {:?}",
                bad
            );
        }
    }

    #[test]
    fn validates_real_kml_sample_under_oleada1_limits() {
        let candidates = [
            std::path::PathBuf::from("docs/COBERTURA MCT CABLENET.kml"),
            std::path::PathBuf::from("../docs/COBERTURA MCT CABLENET.kml"),
        ];
        let path = candidates
            .into_iter()
            .find(|p| p.is_file())
            .expect("Debe existir docs/COBERTURA MCT CABLENET.kml en el repositorio");
        let bytes = std::fs::read(&path).expect("Lectura de KML real");
        assert!(
            bytes.len() <= 20 * 1024 * 1024,
            "Archivo KML real excede límite de 20 MiB"
        );
        let xml = extract_kml_text(&bytes, "COBERTURA MCT CABLENET.kml")
            .expect("Extracción XML bajo límites de seguridad");
        assert!(
            xml.len() <= 25 * 1024 * 1024,
            "XML extraído excede límite de 25 MiB"
        );
        let parsed = parse_kml_sectors(&xml).expect("Parseo KML real");
        assert!(!parsed.is_empty(), "El KML real debe producir polígonos válidos");
        assert!(
            parsed.len() <= 5_000,
            "Cantidad de placemarks ({}) dentro del tope",
            parsed.len()
        );
    }

    #[test]
    fn computes_haversine_and_geojson_centroid_accurately() {
        assert_eq!(haversine_km(15.5049, -87.9721, 15.5049, -87.9721), 0.0);
        // SPS centro -> Choloma centro (~13-16 km)
        let dist = haversine_km(15.5049, -87.9721, 15.6144, -87.9530);
        assert!(dist > 11.0 && dist < 15.0, "distancia inesperada: {}", dist);

        let poly = serde_json::json!({
            "type": "Polygon",
            "coordinates": [[
                [-88.0, 15.0],
                [-87.8, 15.0],
                [-87.8, 15.2],
                [-88.0, 15.2],
                [-88.0, 15.0]
            ]]
        });
        let (clat, clng) = geojson_centroid(&poly).expect("centroide válido");
        assert!((clat - 15.08).abs() < 0.05);
        assert!((clng - (-87.92)).abs() < 0.05);
    }

    #[test]
    fn parses_csv_order_types_and_status_scope_consistently() {
        let items = parse_csv_upper_list(Some(" averia fibra , , reparacion , "));
        assert_eq!(items, vec!["AVERIA FIBRA", "REPARACION"]);

        let (scope_open, _, _, sql_open) = map_status_scope_parts(Some("open"));
        assert_eq!(scope_open, "OPEN");
        assert!(sql_open.contains("AND NOT"));

        let (scope_all, _, _, sql_all) = map_status_scope_parts(None);
        assert_eq!(scope_all, "ALL");
        assert!(sql_all.is_empty());
    }
}
