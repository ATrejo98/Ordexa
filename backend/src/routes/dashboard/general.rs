use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::Json,
    Extension,
};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;
use crate::auth::{require_any_perm, require_perm, AuthenticatedUser};
use crate::models::{
    AvailableMonth, DashboardCategoriesStats, DashboardCategoryItem, DashboardDrilldownOrder,
    DashboardDrilldownQueryParams, DashboardGeneralStats, DashboardKpis, DashboardQueryParams,
    DashboardStatusItem, TopNeighborhoodRepair, TopOldestOrder, TopSubcategoryType,
};

use crate::routes::filters::*;

pub async fn get_dashboard_kpis(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<DashboardQueryParams>,
) -> Result<Json<DashboardKpis>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_dashboard",
        "No tienes permiso para acceder al Dashboard Estadístico.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let non_ense_ot = crate::db::load_non_ense_order_types(pool.as_ref()).await?;
    let mut dyn_binds = crate::db::DynBindList::starting_at(1);
    let base_clause = build_scoped_wo_clause(&mut dyn_binds, params.bases.as_deref(), params.base_mode.as_deref(), params.base.as_deref(), &auth_user);
    let date_clause = build_date_clause(&mut dyn_binds, params.date_from.as_deref(), params.date_to.as_deref(), params.month.as_deref());
    let catalog_clause = crate::db::build_ense_catalog_clause(non_ense_ot, &mut dyn_binds, "wo.order_type");

    let query_str = format!(
        r#"
        SELECT 
            COUNT(*)::BIGINT AS total,
            COUNT(*) FILTER (
                WHERE wo.resolved_tab = 'EJECUTADA' OR COALESCE(ms.code, '') = 'CERRADA_CONFIRMADA'
            )::BIGINT AS finalizadas,
            COUNT(*) FILTER (
                WHERE wo.resolved_tab = 'ABIERTA'
                  AND COALESCE(ms.code, '') <> 'CERRADA_CONFIRMADA'
                  AND wo.scheduled_technician_id IS NOT NULL
            )::BIGINT AS programadas,
            COUNT(*) FILTER (
                WHERE wo.resolved_tab = 'ABIERTA'
                  AND COALESCE(ms.code, '') <> 'CERRADA_CONFIRMADA'
                  AND wo.scheduled_technician_id IS NULL
            )::BIGINT AS pendientes,
            COUNT(*) FILTER (
                WHERE wo.resolved_tab = 'ANULADA'
            )::BIGINT AS anuladas
        FROM work_orders wo
        JOIN bases b ON b.id = wo.base_id
        LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
        WHERE NOT wo.is_excluded_from_ense
          {}
          {}
          {}
        "#,
        catalog_clause,
        base_clause,
        date_clause
    );

    let kpis = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, DashboardKpis>(&query_str),
        dyn_binds.values(),
    )
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_kpis", e))?;

    Ok(Json(kpis))
}

pub async fn get_available_months(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<DashboardQueryParams>,
) -> Result<Json<Vec<AvailableMonth>>, (StatusCode, String)> {
    require_any_perm(
        &auth_user,
        &["can_view_dashboard", "can_view_coverage_map"],
        "No tienes permiso para consultar meses disponibles.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let non_ense_ot = crate::db::load_non_ense_order_types(pool.as_ref()).await?;
    let mut dyn_binds = crate::db::DynBindList::starting_at(1);
    let wo_scope = build_scoped_wo_clause(
        &mut dyn_binds,
        params.bases.as_deref(),
        params.base_mode.as_deref(),
        params.base.as_deref(),
        &auth_user,
    );
    let catalog_clause = crate::db::build_ense_catalog_clause(non_ense_ot, &mut dyn_binds, "wo.order_type");
    let query_str = format!(
        r#"
        SELECT 
            TO_CHAR(wo.order_date, 'YYYY-MM') AS month_str,
            COUNT(*)::BIGINT AS count
        FROM work_orders wo
        LEFT JOIN bases b ON b.id = wo.base_id
        WHERE NOT wo.is_excluded_from_ense
          AND wo.order_date IS NOT NULL
          {}
          {}
        GROUP BY month_str
        ORDER BY month_str DESC
        "#,
        catalog_clause,
        wo_scope
    );

    let rows = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, AvailableMonth>(&query_str),
        dyn_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_available_months", e))?;

    Ok(Json(rows))
}

pub async fn get_top_neighborhoods_repairs(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<DashboardQueryParams>,
) -> Result<Json<Vec<TopNeighborhoodRepair>>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_dashboard_zones",
        "No tienes permiso para acceder a Zonas y Bases del Dashboard.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let limit = params.limit.unwrap_or(10).clamp(1, 100);
    let mut dyn_binds = crate::db::DynBindList::starting_at(1);
    let base_clause = build_scoped_wo_clause(&mut dyn_binds, params.bases.as_deref(), params.base_mode.as_deref(), params.base.as_deref(), &auth_user);
    let date_clause = build_date_clause(&mut dyn_binds, params.date_from.as_deref(), params.date_to.as_deref(), params.month.as_deref());
    let limit_ph = dyn_binds.push_i64(limit);

    let query_str = format!(
        r#"
        SELECT 
            COALESCE(NULLIF(TRIM(wo.colonia), ''), 'SIN COLONIA') AS colonia,
            b.name AS base_name,
            b.code AS base_code,
            COUNT(*) AS total,
            COUNT(*) FILTER (
                WHERE UPPER(COALESCE(wo.jireh_official_status, '')) NOT IN ('TERMINADO', 'FINALIZADO', 'REALIZADO', 'LIQUIDADO', 'ANULADO', 'CANCELADO')
                  AND wo.scheduled_technician_id IS NULL
            ) AS pendientes,
            COUNT(*) FILTER (
                WHERE UPPER(COALESCE(wo.jireh_official_status, '')) NOT IN ('TERMINADO', 'FINALIZADO', 'REALIZADO', 'LIQUIDADO', 'ANULADO', 'CANCELADO')
                  AND wo.scheduled_technician_id IS NOT NULL
            ) AS programadas,
            COUNT(*) FILTER (
                WHERE UPPER(COALESCE(wo.jireh_official_status, '')) IN ('TERMINADO', 'FINALIZADO', 'REALIZADO', 'LIQUIDADO')
                   OR ms.code = 'CERRADA_CONFIRMADA'
            ) AS finalizadas
        FROM work_orders wo
        JOIN bases b ON b.id = wo.base_id
        JOIN jireh_base_mappings jbm ON jbm.base_id = b.id
             AND UPPER(TRIM(COALESCE(NULLIF(TRIM(jbm.source_system), ''), 'JIREH_SPS'))) = UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS')))
             AND jbm.jireh_branch_name = UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.jireh_sucursal), ''), b.name)))
        LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.name)) = UPPER(TRIM(wo.order_type))
        LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
        WHERE NOT wo.is_excluded_from_ense
          AND COALESCE(otc.is_ense_applicable, TRUE)
          AND UPPER(TRIM(COALESCE(otc.operation_category, ''))) = 'REPARACION'
          {}
          {}
        GROUP BY COALESCE(NULLIF(TRIM(wo.colonia), ''), 'SIN COLONIA'), b.name, b.code
        ORDER BY total DESC
        LIMIT {}
        "#,
        base_clause,
        date_clause,
        limit_ph
    );

    let rows = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, TopNeighborhoodRepair>(&query_str),
        dyn_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_top_neighborhoods_repairs", e))?;

    Ok(Json(rows))
}

pub async fn get_top_oldest_orders(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<DashboardQueryParams>,
) -> Result<Json<Vec<TopOldestOrder>>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_dashboard",
        "No tienes permiso para acceder al Dashboard Estadístico.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let limit = params.limit.unwrap_or(10).clamp(1, 100);
    let mut dyn_binds = crate::db::DynBindList::starting_at(2);
    let base_clause = build_scoped_wo_clause(&mut dyn_binds, params.bases.as_deref(), params.base_mode.as_deref(), params.base.as_deref(), &auth_user);
    let date_clause = build_date_clause(&mut dyn_binds, params.date_from.as_deref(), params.date_to.as_deref(), params.month.as_deref());

    let query_str = format!(
        r#"
        SELECT 
            wo.id,
            wo.customer_code,
            wo.sequential,
            wo.customer_name,
            wo.order_type,
            otc.operation_category,
            wo.colonia,
            wo.sector,
            b.name AS base_name,
            wo.origin_registered_at,
            wo.scheduled_date,
            t.full_name AS scheduled_technician_name,
            ms.code AS mct_status_code,
            ms.name AS mct_status_name,
            (CASE 
                WHEN UPPER(COALESCE(wo.jireh_official_status, '')) IN ('TERMINADO', 'FINALIZADO', 'REALIZADO', 'LIQUIDADO') OR ms.code = 'CERRADA_CONFIRMADA' THEN
                    CASE 
                        WHEN ms.code = 'REPROGRAMADA' AND wo.scheduled_date IS NOT NULL THEN
                            GREATEST(0, (COALESCE(wo.jireh_completed_at::date, wo.updated_at::date, CURRENT_DATE) - wo.scheduled_date))
                        ELSE
                            GREATEST(0, (COALESCE(wo.jireh_completed_at::date, wo.updated_at::date, CURRENT_DATE) - COALESCE(wo.origin_registered_at::date, wo.created_at::date)))
                    END
                WHEN UPPER(COALESCE(wo.jireh_official_status, '')) IN ('ANULADO', 'CANCELADO') THEN
                    CASE 
                        WHEN ms.code = 'REPROGRAMADA' AND wo.scheduled_date IS NOT NULL THEN
                            GREATEST(0, (COALESCE(wo.jireh_completed_at::date, wo.updated_at::date, CURRENT_DATE) - wo.scheduled_date))
                        ELSE
                            GREATEST(0, (COALESCE(wo.jireh_completed_at::date, wo.updated_at::date, CURRENT_DATE) - COALESCE(wo.origin_registered_at::date, wo.created_at::date)))
                    END
                WHEN ms.code = 'REPROGRAMADA' AND wo.scheduled_date IS NOT NULL THEN
                    (CURRENT_DATE - wo.scheduled_date)
                ELSE
                    GREATEST(0, (CURRENT_DATE - COALESCE(wo.origin_registered_at::date, wo.created_at::date)))
            END)::INTEGER AS antiquity_days
        FROM work_orders wo
        JOIN bases b ON b.id = wo.base_id
        JOIN jireh_base_mappings jbm ON jbm.base_id = b.id
             AND UPPER(TRIM(COALESCE(NULLIF(TRIM(jbm.source_system), ''), 'JIREH_SPS'))) = UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS')))
             AND jbm.jireh_branch_name = UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.jireh_sucursal), ''), b.name)))
        LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.name)) = UPPER(TRIM(wo.order_type))
        LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
        LEFT JOIN technicians t ON t.id = wo.scheduled_technician_id
        WHERE NOT wo.is_excluded_from_ense
          AND COALESCE(otc.is_ense_applicable, TRUE)
          AND UPPER(COALESCE(wo.jireh_official_status, '')) NOT IN ('TERMINADO', 'FINALIZADO', 'REALIZADO', 'LIQUIDADO', 'ANULADO', 'CANCELADO')
          AND COALESCE(ms.code, '') != 'CERRADA_CONFIRMADA'
          {}
          {}
        ORDER BY antiquity_days DESC, COALESCE(wo.origin_registered_at, wo.created_at) ASC
        LIMIT $1
        "#,
        base_clause,
        date_clause
    );

    let rows = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, TopOldestOrder>(&query_str).bind(limit),
        dyn_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_top_oldest_orders", e))?;

    Ok(Json(rows))
}

pub async fn get_top_subcategory_types(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<DashboardQueryParams>,
) -> Result<Json<Vec<TopSubcategoryType>>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_dashboard_order_types",
        "No tienes permiso para acceder a Tipos de Orden del Dashboard.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let limit = params.limit.unwrap_or(10).clamp(1, 100);
    let category = params.category.as_deref().unwrap_or("REPARACION").trim().to_uppercase();
    let mut dyn_binds = crate::db::DynBindList::starting_at(3);
    let base_clause = build_scoped_wo_clause(&mut dyn_binds, params.bases.as_deref(), params.base_mode.as_deref(), params.base.as_deref(), &auth_user);
    let date_clause = build_date_clause(&mut dyn_binds, params.date_from.as_deref(), params.date_to.as_deref(), params.month.as_deref());

    let query_str = format!(
        r#"
        SELECT 
            wo.order_type,
            COALESCE(NULLIF(TRIM(otc.operation_category), ''), 'SIN_CATEGORIA') AS operation_category,
            COUNT(*) AS total,
            COUNT(*) FILTER (
                WHERE UPPER(COALESCE(wo.jireh_official_status, '')) NOT IN ('TERMINADO', 'FINALIZADO', 'REALIZADO', 'LIQUIDADO', 'ANULADO', 'CANCELADO')
                  AND wo.scheduled_technician_id IS NULL
            ) AS pendientes,
            COUNT(*) FILTER (
                WHERE UPPER(COALESCE(wo.jireh_official_status, '')) NOT IN ('TERMINADO', 'FINALIZADO', 'REALIZADO', 'LIQUIDADO', 'ANULADO', 'CANCELADO')
                  AND wo.scheduled_technician_id IS NOT NULL
            ) AS programadas,
            COUNT(*) FILTER (
                WHERE UPPER(COALESCE(wo.jireh_official_status, '')) IN ('TERMINADO', 'FINALIZADO', 'REALIZADO', 'LIQUIDADO')
                   OR ms.code = 'CERRADA_CONFIRMADA'
            ) AS finalizadas,
            COUNT(*) FILTER (
                WHERE UPPER(COALESCE(wo.jireh_official_status, '')) IN ('ANULADO', 'CANCELADO')
            ) AS anuladas
        FROM work_orders wo
        JOIN bases b ON b.id = wo.base_id
        JOIN jireh_base_mappings jbm ON jbm.base_id = b.id
             AND UPPER(TRIM(COALESCE(NULLIF(TRIM(jbm.source_system), ''), 'JIREH_SPS'))) = UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS')))
             AND jbm.jireh_branch_name = UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.jireh_sucursal), ''), b.name)))
        LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.name)) = UPPER(TRIM(wo.order_type))
        LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
        WHERE NOT wo.is_excluded_from_ense
          AND COALESCE(otc.is_ense_applicable, TRUE)
          AND UPPER(TRIM(COALESCE(NULLIF(TRIM(otc.operation_category), ''), 'SIN_CATEGORIA'))) = $1
          {}
          {}
        GROUP BY wo.order_type, COALESCE(NULLIF(TRIM(otc.operation_category), ''), 'SIN_CATEGORIA')
        ORDER BY total DESC
        LIMIT $2
        "#,
        base_clause,
        date_clause
    );

    let rows = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, TopSubcategoryType>(&query_str)
            .bind(&category)
            .bind(limit),
        dyn_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_top_subcategory_types", e))?;

    Ok(Json(rows))
}

pub async fn get_orders_drilldown(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<DashboardDrilldownQueryParams>,
) -> Result<Json<Vec<DashboardDrilldownOrder>>, (StatusCode, String)> {
    require_any_perm(
        &auth_user,
        &["can_view_dashboard", "can_view_coverage_map"],
        "No tienes permiso para consultar el detalle de órdenes.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let limit = params.limit.unwrap_or(100).clamp(1, 500);
    let mut dyn_binds = crate::db::DynBindList::starting_at(1);
    let base_clause = build_scoped_wo_clause(&mut dyn_binds, params.bases.as_deref(), params.base_mode.as_deref(), params.base.as_deref(), &auth_user);
    let date_clause = build_date_clause(&mut dyn_binds, params.date_from.as_deref(), params.date_to.as_deref(), params.month.as_deref());

    let mut extra_filters = Vec::new();
    if let Some(eb) = params.exact_base.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let ph = dyn_binds.push_text(eb.to_string());
        extra_filters.push(format!(
            "AND (UPPER(TRIM(b.name)) = UPPER(TRIM({ph})) OR UPPER(TRIM(b.code)) = UPPER(TRIM({ph})))"
        ));
    }
    if let Some(n) = params.colonia.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if n.eq_ignore_ascii_case("SIN COLONIA") {
            extra_filters.push("AND (wo.colonia IS NULL OR TRIM(wo.colonia) = '')".to_string());
        } else {
            let ph = dyn_binds.push_text(n.to_string());
            extra_filters.push(format!("AND UPPER(TRIM(wo.colonia)) = UPPER(TRIM({ph}))"));
        }
    }
    if let Some(sec_param) = params.sector.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if sec_param.eq_ignore_ascii_case("SIN SECTOR") || sec_param.eq_ignore_ascii_case("SIN SECTORIZAR") {
            extra_filters.push(
                "AND sec.id IS NULL AND NULLIF(TRIM(wo.sectorization), '') IS NULL AND NULLIF(TRIM(wo.sector), '') IS NULL"
                    .to_string(),
            );
        } else {
            let ph = dyn_binds.push_text(sec_param.to_string());
            extra_filters.push(format!(
                "AND UPPER(TRIM(COALESCE(sec.name, NULLIF(TRIM(wo.sectorization), ''), NULLIF(TRIM(wo.sector), ''), ''))) = UPPER(TRIM({ph}))"
            ));
        }
    }
    if let Some(ot) = params.order_type.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let ph = dyn_binds.push_text(ot.to_string());
        extra_filters.push(format!("AND UPPER(TRIM(wo.order_type)) = UPPER(TRIM({ph}))"));
    }
    if let Some(cat) = params.category.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let clean = cat.to_uppercase();
        if clean == "SIN_CATEGORIA" {
            extra_filters.push("AND (otc.operation_category IS NULL OR TRIM(otc.operation_category) = '')".to_string());
        } else if clean == "OTRAS" {
            extra_filters.push(
                "AND UPPER(TRIM(COALESCE(otc.operation_category, ''))) NOT IN ('INSTALACION', 'REPARACION', 'DESCONEXION_POR_RETIRO', 'ADICION', 'GARANTIA_DE_SERVICIOS', 'TRASLADO')"
                    .to_string(),
            );
        } else if clean == "OTROS_OPERATIVOS" {
            extra_filters.push(
                "AND UPPER(TRIM(COALESCE(otc.operation_category, ''))) NOT IN ('INSTALACION', 'REPARACION', 'DESCONEXION_POR_RETIRO')"
                    .to_string(),
            );
        } else {
            let ph = dyn_binds.push_text(clean);
            extra_filters.push(format!("AND UPPER(TRIM(COALESCE(otc.operation_category, ''))) = {ph}"));
        }
    }

    let finished_sql = "(COALESCE(jos.target_tab, esm.operational_category, '') = 'EJECUTADA' OR UPPER(COALESCE(wo.jireh_official_status, '')) IN ('TERMINADO', 'FINALIZADO', 'REALIZADO', 'LIQUIDADO') OR COALESCE(ms.code, '') = 'CERRADA_CONFIRMADA')";
    let canceled_sql = "(COALESCE(jos.target_tab, esm.operational_category, '') = 'ANULADA' OR UPPER(COALESCE(wo.jireh_official_status, '')) IN ('ANULADO', 'CANCELADO'))";

    if let Some(scope) = params.status_scope.filter(|s| !s.trim().is_empty()) {
        match scope.trim().to_uppercase().as_str() {
            "OPEN" => extra_filters.push(format!("AND NOT {} AND NOT {}", finished_sql, canceled_sql)),
            "PENDING" => extra_filters.push(format!(
                "AND NOT {} AND NOT {} AND wo.scheduled_technician_id IS NULL",
                finished_sql, canceled_sql
            )),
            "SCHEDULED" => extra_filters.push(format!(
                "AND NOT {} AND NOT {} AND wo.scheduled_technician_id IS NOT NULL",
                finished_sql, canceled_sql
            )),
            "EXECUTED" => extra_filters.push(format!("AND {}", finished_sql)),
            "CANCELED" => extra_filters.push(format!("AND {}", canceled_sql)),
            _ => {}
        }
    }

    let extra_clause = extra_filters.join(" ");
    let limit_ph = dyn_binds.push_i64(limit);

    let query_str = format!(
        r#"
        SELECT 
            wo.id,
            wo.internal_number,
            wo.customer_code,
            wo.sequential,
            wo.customer_name,
            wo.order_type,
            otc.operation_category,
            wo.colonia,
            COALESCE(sec.name, NULLIF(TRIM(wo.sectorization), ''), wo.sector) AS sector,
            b.name AS base_name,
            wo.origin_registered_at,
            wo.created_at,
            wo.scheduled_date,
            wo.scheduled_technician_id,
            t.full_name AS scheduled_technician_name,
            wo.jireh_official_tech,
            wo.source_system,
            ms.code AS mct_status_code,
            ms.name AS mct_status_name,
            wo.jireh_official_status,
            COALESCE(jos.target_tab, esm.operational_category) AS operational_category,
            wo.priority_level,
            wo.version,
            (CASE 
                WHEN UPPER(COALESCE(wo.jireh_official_status, '')) IN ('TERMINADO', 'FINALIZADO', 'REALIZADO', 'LIQUIDADO') OR ms.code = 'CERRADA_CONFIRMADA' THEN
                    CASE 
                        WHEN ms.code = 'REPROGRAMADA' AND wo.scheduled_date IS NOT NULL THEN
                            GREATEST(0, (COALESCE(wo.jireh_completed_at::date, wo.updated_at::date, CURRENT_DATE) - wo.scheduled_date))
                        ELSE
                            GREATEST(0, (COALESCE(wo.jireh_completed_at::date, wo.updated_at::date, CURRENT_DATE) - COALESCE(wo.origin_registered_at::date, wo.created_at::date)))
                    END
                WHEN UPPER(COALESCE(wo.jireh_official_status, '')) IN ('ANULADO', 'CANCELADO') THEN
                    CASE 
                        WHEN ms.code = 'REPROGRAMADA' AND wo.scheduled_date IS NOT NULL THEN
                            GREATEST(0, (COALESCE(wo.jireh_completed_at::date, wo.updated_at::date, CURRENT_DATE) - wo.scheduled_date))
                        ELSE
                            GREATEST(0, (COALESCE(wo.jireh_completed_at::date, wo.updated_at::date, CURRENT_DATE) - COALESCE(wo.origin_registered_at::date, wo.created_at::date)))
                    END
                WHEN ms.code = 'REPROGRAMADA' AND wo.scheduled_date IS NOT NULL THEN
                    (CURRENT_DATE - wo.scheduled_date)
                ELSE
                    GREATEST(0, (CURRENT_DATE - COALESCE(wo.origin_registered_at::date, wo.created_at::date)))
            END)::INTEGER AS antiquity_days
        FROM work_orders wo
        JOIN bases b ON b.id = wo.base_id
        JOIN jireh_base_mappings jbm ON jbm.base_id = b.id
             AND UPPER(TRIM(COALESCE(NULLIF(TRIM(jbm.source_system), ''), 'JIREH_SPS'))) = UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS')))
             AND jbm.jireh_branch_name = UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.jireh_sucursal), ''), b.name)))
        LEFT JOIN external_status_mappings esm
             ON UPPER(TRIM(esm.source_system)) = UPPER(TRIM(COALESCE(wo.source_system, 'JIREH_SPS')))
            AND UPPER(TRIM(esm.external_status_name)) = UPPER(TRIM(wo.jireh_official_status))
        LEFT JOIN jantrar_order_statuses jos ON jos.id = esm.jantrar_status_id
        LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.name)) = UPPER(TRIM(wo.order_type))
        LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
        LEFT JOIN technicians t ON t.id = wo.scheduled_technician_id
        LEFT JOIN jireh_colonia_sectors jcs ON UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(wo.colonia))
        LEFT JOIN sectors sec ON sec.id = jcs.sector_id
        WHERE NOT wo.is_excluded_from_ense
          AND COALESCE(otc.is_ense_applicable, TRUE)
          {}
          {}
          {}
        ORDER BY COALESCE(wo.origin_registered_at, wo.created_at) DESC
        LIMIT {}
        "#,
        base_clause,
        date_clause,
        extra_clause,
        limit_ph
    );

    let q = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, DashboardDrilldownOrder>(&query_str),
        dyn_binds.values(),
    );
    let rows = q
        .fetch_all(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("dashboard_orders_drilldown", e))?;

    Ok(Json(rows))
}

#[derive(sqlx::FromRow)]
struct StatusStatRow {
    id: Uuid,
    code: String,
    name: String,
    color_hex: String,
    target_tab: String,
    sort_order: i32,
    count: i64,
    total_ense: i64,
}

pub async fn get_dashboard_general_stats(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<DashboardQueryParams>,
) -> Result<Json<DashboardGeneralStats>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_dashboard_general",
        "No tienes permiso para acceder a la pestaña General del Dashboard.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let non_ense_ot = crate::db::load_non_ense_order_types(pool.as_ref()).await?;
    let mut dyn_binds = crate::db::DynBindList::starting_at(1);
    let base_clause = build_scoped_wo_clause(&mut dyn_binds, params.bases.as_deref(), params.base_mode.as_deref(), params.base.as_deref(), &auth_user);
    let date_clause = build_date_clause(&mut dyn_binds, params.date_from.as_deref(), params.date_to.as_deref(), params.month.as_deref());
    let catalog_clause = crate::db::build_ense_catalog_clause(non_ense_ot, &mut dyn_binds, "wo.order_type");

    // Una sola agregación sobre work_orders (elimina segundo escaneo y LATERAL por fila)
    let statuses_query = format!(
        r#"
        WITH filtered_agg AS (
            SELECT
                COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS') AS norm_sys,
                UPPER(TRIM(wo.jireh_official_status)) AS norm_st,
                COUNT(*)::BIGINT AS cnt
            FROM work_orders wo
            LEFT JOIN bases b ON b.id = wo.base_id
            WHERE NOT wo.is_excluded_from_ense
              {}
              {}
              {}
            GROUP BY 1, 2
        ),
        fallback_by_tab AS (
            SELECT DISTINCT ON (fj.target_tab)
                fj.target_tab,
                fj.id
            FROM jantrar_order_statuses fj
            ORDER BY fj.target_tab, fj.is_system DESC, fj.sort_order ASC, fj.name ASC
        ),
        matched_counts AS (
            SELECT
                COALESCE(esm.jantrar_status_id, fb.id) AS matched_status_id,
                SUM(fa.cnt)::BIGINT AS cnt
            FROM filtered_agg fa
            LEFT JOIN external_status_mappings esm
                 ON UPPER(TRIM(esm.source_system)) = fa.norm_sys
                AND UPPER(TRIM(esm.external_status_name)) = fa.norm_st
            LEFT JOIN fallback_by_tab fb
                 ON esm.jantrar_status_id IS NULL
                AND fb.target_tab = esm.operational_category
            GROUP BY 1
        ),
        tot AS (
            SELECT COALESCE(SUM(cnt), 0)::BIGINT AS total_ense
            FROM filtered_agg
        )
        SELECT 
            jos.id,
            jos.code,
            jos.name,
            jos.color_hex,
            jos.target_tab,
            jos.sort_order,
            COALESCE(mc.cnt, 0)::BIGINT AS count,
            tot.total_ense
        FROM jantrar_order_statuses jos
        CROSS JOIN tot
        LEFT JOIN matched_counts mc ON mc.matched_status_id = jos.id
        ORDER BY jos.sort_order ASC, jos.name ASC
        "#,
        catalog_clause,
        base_clause,
        date_clause
    );

    let rows = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, StatusStatRow>(&statuses_query),
        dyn_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_status_stats rows", e))?;

    let total_ense = rows.first().map(|r| r.total_ense).unwrap_or(0);
    let mut mapped_sum: i64 = 0;
    let statuses: Vec<DashboardStatusItem> = rows
        .into_iter()
        .map(|r| {
            mapped_sum += r.count;
            let percentage = if total_ense > 0 {
                ((r.count as f64 / total_ense as f64) * 1000.0).round() / 10.0
            } else {
                0.0
            };
            DashboardStatusItem {
                id: r.id,
                code: r.code,
                name: r.name,
                color_hex: r.color_hex,
                target_tab: r.target_tab,
                sort_order: r.sort_order,
                count: r.count,
                percentage,
            }
        })
        .collect();

    let unmapped_count = (total_ense - mapped_sum).max(0);

    Ok(Json(DashboardGeneralStats {
        total_ense,
        statuses,
        unmapped_count,
    }))
}

#[derive(sqlx::FromRow)]
struct SubcategoryMetaRow {
    id: Uuid,
    code: String,
    name: String,
    color: String,
    description: Option<String>,
}

#[derive(sqlx::FromRow)]
struct SubcategoryAggRow {
    order_type: String,
    operation_category: String,
    is_null_cat: bool,
    total: i64,
    pendientes: i64,
    programadas: i64,
    finalizadas: i64,
    anuladas: i64,
}

#[derive(Default)]
struct CatBucketAcc {
    total: i64,
    pendientes: i64,
    programadas: i64,
    finalizadas: i64,
    anuladas: i64,
}

pub async fn get_dashboard_categories_stats(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<DashboardQueryParams>,
) -> Result<Json<DashboardCategoriesStats>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_dashboard_order_types",
        "No tienes permiso para acceder a Tipos de Orden del Dashboard.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let non_ense_ot = crate::db::load_non_ense_order_types(pool.as_ref()).await?;
    let mut dyn_binds = crate::db::DynBindList::starting_at(1);
    let base_clause = build_scoped_wo_clause(&mut dyn_binds, params.bases.as_deref(), params.base_mode.as_deref(), params.base.as_deref(), &auth_user);
    let date_clause = build_date_clause(&mut dyn_binds, params.date_from.as_deref(), params.date_to.as_deref(), params.month.as_deref());
    let catalog_clause = crate::db::build_ense_catalog_clause(non_ense_ot, &mut dyn_binds, "wo.order_type");

    let subcats = sqlx::query_as::<_, SubcategoryMetaRow>(
        "SELECT id, code, name, color, description FROM operation_subcategories ORDER BY name ASC",
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_subcategory_stats subcats", e))?;

    // Una sola agregación sobre work_orders (unifica categorías, sin clasificar y top_types)
    let agg_query = format!(
        r#"
        SELECT 
            wo.order_type,
            COALESCE(NULLIF(TRIM(wo.resolved_category), ''), 'SIN_CATEGORIA') AS operation_category,
            (wo.resolved_category IS NULL) AS is_null_cat,
            COUNT(*)::BIGINT AS total,
            COUNT(*) FILTER (
                WHERE wo.resolved_tab = 'ABIERTA' AND COALESCE(ms.code, '') <> 'CERRADA_CONFIRMADA' AND wo.scheduled_technician_id IS NULL
            )::BIGINT AS pendientes,
            COUNT(*) FILTER (
                WHERE wo.resolved_tab = 'ABIERTA' AND COALESCE(ms.code, '') <> 'CERRADA_CONFIRMADA' AND wo.scheduled_technician_id IS NOT NULL
            )::BIGINT AS programadas,
            COUNT(*) FILTER (
                WHERE wo.resolved_tab = 'EJECUTADA' OR COALESCE(ms.code, '') = 'CERRADA_CONFIRMADA'
            )::BIGINT AS finalizadas,
            COUNT(*) FILTER (
                WHERE wo.resolved_tab = 'ANULADA'
            )::BIGINT AS anuladas
        FROM work_orders wo
        JOIN bases b ON b.id = wo.base_id
        LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
        WHERE NOT wo.is_excluded_from_ense
          {catalog_clause}
          {base_clause}
          {date_clause}
        GROUP BY wo.order_type, COALESCE(NULLIF(TRIM(wo.resolved_category), ''), 'SIN_CATEGORIA'), (wo.resolved_category IS NULL)
        "#,
        catalog_clause = catalog_clause,
        base_clause = base_clause,
        date_clause = date_clause
    );

    let agg_rows = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, SubcategoryAggRow>(&agg_query),
        dyn_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_subcategory_stats agg", e))?;

    use std::collections::HashMap;
    let mut cat_buckets: HashMap<String, CatBucketAcc> = HashMap::new();
    let mut unclass_acc = CatBucketAcc::default();
    let mut top_merge: HashMap<(String, String), TopSubcategoryType> = HashMap::new();

    for r in agg_rows {
        let cat_key = r.operation_category.trim().to_uppercase();
        let entry = cat_buckets.entry(cat_key.clone()).or_default();
        entry.total += r.total;
        entry.pendientes += r.pendientes;
        entry.programadas += r.programadas;
        entry.finalizadas += r.finalizadas;
        entry.anuladas += r.anuladas;

        if r.is_null_cat {
            unclass_acc.total += r.total;
            unclass_acc.pendientes += r.pendientes;
            unclass_acc.programadas += r.programadas;
            unclass_acc.finalizadas += r.finalizadas;
            unclass_acc.anuladas += r.anuladas;
        }

        let top_entry = top_merge
            .entry((cat_key, r.order_type.clone()))
            .or_insert_with(|| TopSubcategoryType {
                order_type: r.order_type.clone(),
                operation_category: r.operation_category.clone(),
                total: 0,
                pendientes: 0,
                programadas: 0,
                finalizadas: 0,
                anuladas: 0,
            });
        top_entry.total += r.total;
        top_entry.pendientes += r.pendientes;
        top_entry.programadas += r.programadas;
        top_entry.finalizadas += r.finalizadas;
        top_entry.anuladas += r.anuladas;
    }

    let mut tops_by_cat: HashMap<String, Vec<TopSubcategoryType>> = HashMap::new();
    for ((cat_key, _), item) in top_merge {
        tops_by_cat.entry(cat_key).or_default().push(item);
    }
    for list in tops_by_cat.values_mut() {
        list.sort_by(|a, b| b.total.cmp(&a.total).then_with(|| a.order_type.cmp(&b.order_type)));
        list.truncate(10);
    }

    let mut cat_totals: Vec<(SubcategoryMetaRow, CatBucketAcc)> = subcats
        .into_iter()
        .map(|s| {
            let key = s.code.trim().to_uppercase();
            let acc = cat_buckets.remove(&key).unwrap_or_default();
            (s, acc)
        })
        .collect();
    cat_totals.sort_by(|a, b| b.1.total.cmp(&a.1.total).then_with(|| a.0.name.cmp(&b.0.name)));

    let total_ense: i64 = cat_totals.iter().map(|(_, a)| a.total).sum::<i64>() + unclass_acc.total;

    let categories: Vec<DashboardCategoryItem> = cat_totals
        .into_iter()
        .map(|(s, acc)| {
            let key = s.code.trim().to_uppercase();
            let top_types = tops_by_cat.remove(&key).unwrap_or_default();
            let percentage = if total_ense > 0 {
                ((acc.total as f64 / total_ense as f64) * 1000.0).round() / 10.0
            } else {
                0.0
            };
            DashboardCategoryItem {
                id: Some(s.id),
                code: s.code,
                name: s.name,
                color: s.color,
                description: s.description,
                total: acc.total,
                pendientes: acc.pendientes,
                programadas: acc.programadas,
                finalizadas: acc.finalizadas,
                anuladas: acc.anuladas,
                percentage,
                top_types,
            }
        })
        .collect();

    let unclassified_category = if unclass_acc.total > 0 {
        let top_types = tops_by_cat.remove("SIN_CATEGORIA").unwrap_or_default();
        let percentage = if total_ense > 0 {
            ((unclass_acc.total as f64 / total_ense as f64) * 1000.0).round() / 10.0
        } else {
            0.0
        };
        Some(DashboardCategoryItem {
            id: None,
            code: "SIN_CATEGORIA".to_string(),
            name: "Sin Subclasificar".to_string(),
            color: "#64748B".to_string(),
            description: Some("Órdenes con tipos pendientes de clasificar en el catálogo de JANTRAR".to_string()),
            total: unclass_acc.total,
            pendientes: unclass_acc.pendientes,
            programadas: unclass_acc.programadas,
            finalizadas: unclass_acc.finalizadas,
            anuladas: unclass_acc.anuladas,
            percentage,
            top_types,
        })
    } else {
        None
    };

    Ok(Json(DashboardCategoriesStats {
        total_ense,
        categories,
        unclassified_category,
    }))
}
