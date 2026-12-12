use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::Json,
    Extension,
};
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;
use crate::auth::{require_perm, AuthenticatedUser};
use crate::models::{
    BaseZonesBreakdown, DashboardZonesQueryParams, DashboardZonesStatsResponse, ZoneMetricItem,
};

use crate::routes::filters::*;

#[derive(sqlx::FromRow)]
struct ZoneRawRow {
    base_id: Uuid,
    base_name: String,
    base_code: String,
    zone_name: String,
    linked_sector_name: Option<String>,
    total: i64,
    pendientes: i64,
    programadas: i64,
    finalizadas: i64,
    anuladas: i64,
    instalaciones: i64,
    reparaciones: i64,
    retiros: i64,
    adiciones: i64,
    garantias: i64,
    traslados: i64,
    otras: i64,
}

fn build_top_zones_by_metric(
    items: &[ZoneMetricItem],
    limit: usize,
    metric: impl Fn(&ZoneMetricItem) -> i64,
) -> Vec<ZoneMetricItem> {
    let mut filtered: Vec<ZoneMetricItem> = items.iter().filter(|z| metric(z) > 0).cloned().collect();
    filtered.sort_by(|a, b| {
        metric(b)
            .cmp(&metric(a))
            .then_with(|| (b.pendientes + b.programadas).cmp(&(a.pendientes + a.programadas)))
            .then_with(|| b.total.cmp(&a.total))
            .then_with(|| a.zone_name.cmp(&b.zone_name))
    });
    filtered.truncate(limit);
    filtered
}

pub async fn get_dashboard_zones_stats(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<DashboardZonesQueryParams>,
) -> Result<Json<DashboardZonesStatsResponse>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_dashboard_zones",
        "No tienes permiso para acceder a Zonas y Bases del Dashboard.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let limit = params.limit.unwrap_or(10).clamp(1, 50) as usize;
    let zone_mode = if params
        .zone_mode
        .as_deref()
        .map(|s| s.eq_ignore_ascii_case("sector"))
        .unwrap_or(false)
    {
        "sector".to_string()
    } else {
        "colonia".to_string()
    };

    let status_scope = match params
        .status_scope
        .as_deref()
        .map(|s| s.trim().to_uppercase())
        .as_deref()
    {
        Some("OPEN") => "OPEN".to_string(),
        Some("EXECUTED") => "EXECUTED".to_string(),
        _ => "ALL".to_string(),
    };

    let non_ense_ot = crate::db::load_non_ense_order_types(pool.as_ref()).await?;
    let mut dyn_binds = crate::db::DynBindList::starting_at(1);
    let base_clause = build_scoped_wo_clause(
        &mut dyn_binds,
        params.bases.as_deref(),
        params.base_mode.as_deref(),
        params.base.as_deref(),
        &auth_user,
    );
    let date_clause = build_date_clause(
        &mut dyn_binds,
        params.date_from.as_deref(),
        params.date_to.as_deref(),
        params.month.as_deref(),
    );
    let catalog_clause = crate::db::build_ense_catalog_clause(non_ense_ot, &mut dyn_binds, "wo.order_type");

    let finished_sql = "(wo.resolved_tab = 'EJECUTADA' OR COALESCE(ms.code, '') = 'CERRADA_CONFIRMADA')";
    let canceled_sql = "(wo.resolved_tab = 'ANULADA')";

    let scope_clause = match status_scope.as_str() {
        "OPEN" => format!("AND NOT {} AND NOT {}", finished_sql, canceled_sql),
        "EXECUTED" => format!("AND {}", finished_sql),
        _ => String::new(),
    };

    let (zone_expr, sector_agg_expr) = if zone_mode == "sector" {
        (
            "COALESCE(sec.name, NULLIF(TRIM(wo.sectorization), ''), NULLIF(TRIM(wo.sector), ''), 'SIN SECTOR')",
            "NULL::text AS linked_sector_name",
        )
    } else {
        (
            "COALESCE(NULLIF(TRIM(wo.colonia), ''), 'SIN COLONIA')",
            "MAX(COALESCE(sec.name, NULLIF(TRIM(wo.sectorization), ''))) AS linked_sector_name",
        )
    };

    let query_str = format!(
        r#"
        SELECT
            b.id AS base_id,
            b.name AS base_name,
            b.code AS base_code,
            {zone_expr} AS zone_name,
            {sector_agg_expr},
            COUNT(*)::BIGINT AS total,
            COUNT(*) FILTER (
                WHERE NOT {finished_sql} AND NOT {canceled_sql} AND wo.scheduled_technician_id IS NULL
            )::BIGINT AS pendientes,
            COUNT(*) FILTER (
                WHERE NOT {finished_sql} AND NOT {canceled_sql} AND wo.scheduled_technician_id IS NOT NULL
            )::BIGINT AS programadas,
            COUNT(*) FILTER (WHERE {finished_sql})::BIGINT AS finalizadas,
            COUNT(*) FILTER (WHERE {canceled_sql})::BIGINT AS anuladas,
            COUNT(*) FILTER (WHERE wo.resolved_category = 'INSTALACION')::BIGINT AS instalaciones,
            COUNT(*) FILTER (WHERE wo.resolved_category = 'REPARACION')::BIGINT AS reparaciones,
            COUNT(*) FILTER (WHERE wo.resolved_category = 'DESCONEXION_POR_RETIRO')::BIGINT AS retiros,
            COUNT(*) FILTER (WHERE wo.resolved_category = 'ADICION')::BIGINT AS adiciones,
            COUNT(*) FILTER (WHERE wo.resolved_category = 'GARANTIA_DE_SERVICIOS')::BIGINT AS garantias,
            COUNT(*) FILTER (WHERE wo.resolved_category = 'TRASLADO')::BIGINT AS traslados,
            COUNT(*) FILTER (
                WHERE COALESCE(wo.resolved_category, '') NOT IN (
                    'INSTALACION', 'REPARACION', 'DESCONEXION_POR_RETIRO', 'ADICION', 'GARANTIA_DE_SERVICIOS', 'TRASLADO'
                )
            )::BIGINT AS otras
        FROM work_orders wo
        JOIN bases b ON b.id = wo.base_id
        LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
        LEFT JOIN sectors sec ON sec.id = wo.resolved_sector_id
        WHERE NOT wo.is_excluded_from_ense
          {catalog_clause}
          {base_clause}
          {date_clause}
          {scope_clause}
        GROUP BY b.id, b.name, b.code, {zone_expr}
        ORDER BY total DESC, zone_name ASC
        "#
    );

    let raw_rows = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, ZoneRawRow>(&query_str),
        dyn_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_zones_stats", e))?;

    struct BaseAcc {
        base_id: Uuid,
        base_name: String,
        base_code: String,
        total: i64,
        pendientes: i64,
        programadas: i64,
        finalizadas: i64,
        anuladas: i64,
        total_instalaciones: i64,
        total_reparaciones: i64,
        total_retiros: i64,
        total_otros: i64,
        zones: Vec<ZoneMetricItem>,
    }

    let mut base_map: HashMap<Uuid, BaseAcc> = HashMap::new();
    let mut total_ense: i64 = 0;

    for r in raw_rows {
        total_ense += r.total;
        let otros = r.adiciones + r.garantias + r.traslados + r.otras;
        let acc = base_map.entry(r.base_id).or_insert_with(|| BaseAcc {
            base_id: r.base_id,
            base_name: r.base_name.clone(),
            base_code: r.base_code.clone(),
            total: 0,
            pendientes: 0,
            programadas: 0,
            finalizadas: 0,
            anuladas: 0,
            total_instalaciones: 0,
            total_reparaciones: 0,
            total_retiros: 0,
            total_otros: 0,
            zones: Vec::new(),
        });

        acc.total += r.total;
        acc.pendientes += r.pendientes;
        acc.programadas += r.programadas;
        acc.finalizadas += r.finalizadas;
        acc.anuladas += r.anuladas;
        acc.total_instalaciones += r.instalaciones;
        acc.total_reparaciones += r.reparaciones;
        acc.total_retiros += r.retiros;
        acc.total_otros += otros;
        acc.zones.push(ZoneMetricItem {
            zone_name: r.zone_name,
            base_name: r.base_name,
            base_code: r.base_code,
            linked_sector_name: r.linked_sector_name,
            total: r.total,
            pendientes: r.pendientes,
            programadas: r.programadas,
            finalizadas: r.finalizadas,
            anuladas: r.anuladas,
            instalaciones: r.instalaciones,
            reparaciones: r.reparaciones,
            retiros: r.retiros,
            adiciones: r.adiciones,
            garantias: r.garantias,
            traslados: r.traslados,
            otras: r.otras,
        });
    }

    let mut bases: Vec<BaseZonesBreakdown> = base_map
        .into_values()
        .map(|mut acc| {
            let distinct_zones_count = acc.zones.len() as i64;
            let top_installations = build_top_zones_by_metric(&acc.zones, limit, |z| z.instalaciones);
            let top_repairs = build_top_zones_by_metric(&acc.zones, limit, |z| z.reparaciones);
            acc.zones.sort_by(|a, b| {
                b.total
                    .cmp(&a.total)
                    .then_with(|| (b.instalaciones + b.reparaciones).cmp(&(a.instalaciones + a.reparaciones)))
                    .then_with(|| a.zone_name.cmp(&b.zone_name))
            });
            BaseZonesBreakdown {
                base_id: acc.base_id,
                base_name: acc.base_name,
                base_code: acc.base_code,
                total: acc.total,
                pendientes: acc.pendientes,
                programadas: acc.programadas,
                finalizadas: acc.finalizadas,
                anuladas: acc.anuladas,
                distinct_zones_count,
                total_instalaciones: acc.total_instalaciones,
                total_reparaciones: acc.total_reparaciones,
                total_retiros: acc.total_retiros,
                total_otros: acc.total_otros,
                top_installations,
                top_repairs,
                top_all_zones: acc.zones,
            }
        })
        .collect();

    bases.sort_by(|a, b| b.total.cmp(&a.total).then_with(|| a.base_name.cmp(&b.base_name)));

    Ok(Json(DashboardZonesStatsResponse {
        total_ense,
        zone_mode,
        status_scope,
        limit: limit as i64,
        bases,
    }))
}

