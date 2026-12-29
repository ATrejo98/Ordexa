use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Json,
    Extension,
};
use chrono::{Datelike, NaiveDate};
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;
use crate::auth::{require_perm, AuthenticatedUser};
use crate::models::{
    ContractorProductivitySummary, DashboardTechniciansProductivityResponse,
    DashboardTechniciansQueryParams, DailyAggregateBar, JustifyTechnicianDayShortageRequest,
    TechnicianDayCell, TechnicianDayOrderDetail, TechnicianDayOrdersQueryParams,
    TechnicianMonthlyRow,
};

use crate::routes::filters::*;

#[derive(sqlx::FromRow)]
struct TechCatalogRow {
    technician_id: Uuid,
    code: String,
    full_name: String,
    contractor_id: Option<Uuid>,
    contractor_name: String,
    base_name: String,
    is_active: bool,
    allow_mixed_categories: bool,
    default_daily_limit: Option<i32>,
}

#[derive(sqlx::FromRow)]
struct TechDailyStatRow {
    technician_id: Uuid,
    activity_date: NaiveDate,
    executed_count: i64,
    counted_executed_count: i64,
    route_total_count: i64,
    counted_route_count: i64,
    exempt_count: i64,
    rejected_warranty_count: i64,
    unassigned_route_count: i64,
    rescheduled_count: i64,
    active_or_other_count: i64,
    dominant_category: Option<String>,
    counted_categories: Vec<String>,
}

#[derive(sqlx::FromRow)]
struct DailyAssignInfoRow {
    technician_id: Uuid,
    work_date: NaiveDate,
    assigned_category_code: Option<String>,
    shortage_justified: bool,
    shortage_justification_note: Option<String>,
}

fn resolve_daily_quota_role_and_limit(
    tc: &TechCatalogRow,
    d: &TechDailyStatRow,
    explicit_role_code: Option<String>,
    quota_groups_map: &HashMap<Uuid, Vec<crate::models::ContractorQuotaGroup>>,
    limits_by_contractor: &HashMap<(Uuid, String), i32>,
    subcat_names: &HashMap<String, String>,
) -> (Option<String>, Option<String>, Option<i32>) {
    let lookup_fallback_limit = |code_opt: Option<&String>| match (tc.contractor_id, code_opt) {
        (Some(cid), Some(rc)) => limits_by_contractor
            .get(&(cid, rc.clone()))
            .copied()
            .or(tc.default_daily_limit),
        _ => tc.default_daily_limit,
    };
    let dominant_raw = || {
        d.dominant_category
            .as_deref()
            .map(|s| s.trim().to_uppercase())
            .filter(|s| !s.is_empty() && s != "SIN_CATEGORIA")
    };

    let contractor_groups = tc
        .contractor_id
        .and_then(|cid| quota_groups_map.get(&cid))
        .filter(|g| !g.is_empty());

    if let Some(groups) = contractor_groups {
        let matched_group = if let Some(ref rc) = explicit_role_code {
            groups
                .iter()
                .find(|g| g.code.eq_ignore_ascii_case(rc))
                .or_else(|| crate::routes::companies::resolve_quota_group_for_category(rc, groups))
        } else {
            let mut group_freq: HashMap<String, usize> = HashMap::new();
            for cat in &d.counted_categories {
                if let Some(g) = crate::routes::companies::resolve_quota_group_for_category(cat, groups) {
                    *group_freq.entry(g.code.clone()).or_insert(0) += 1;
                }
            }
            let top_code = group_freq
                .into_iter()
                .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
                .map(|(k, _)| k);
            top_code
                .as_deref()
                .and_then(|code| groups.iter().find(|g| g.code.eq_ignore_ascii_case(code)))
        };

        if let Some(g) = matched_group {
            return (Some(g.code.clone()), Some(g.name.clone()), Some(g.daily_max_orders));
        }

        let fallback_code = explicit_role_code.or_else(dominant_raw);
        let fallback_name = fallback_code
            .as_ref()
            .map(|c| subcat_names.get(c).cloned().unwrap_or_else(|| c.clone()));
        let fallback_limit = lookup_fallback_limit(fallback_code.as_ref());
        return (fallback_code, fallback_name, fallback_limit);
    }

    let mut cat_freq: HashMap<String, usize> = HashMap::new();
    for cat in &d.counted_categories {
        *cat_freq.entry(cat.trim().to_uppercase()).or_insert(0) += 1;
    }
    let dominant_counted = cat_freq
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
        .map(|(k, _)| k);

    let rc = explicit_role_code.or(dominant_counted).or_else(dominant_raw);
    let rn = rc
        .as_ref()
        .map(|c| subcat_names.get(c).cloned().unwrap_or_else(|| c.clone()));
    let lim = lookup_fallback_limit(rc.as_ref());
    (rc, rn, lim)
}

pub async fn get_dashboard_technicians_productivity(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<DashboardTechniciansQueryParams>,
) -> Result<Json<DashboardTechniciansProductivityResponse>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_dashboard_technicians",
        "No tienes permiso para acceder a Productividad de Técnicos.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let (month_label, start_date, end_date) = resolve_month_or_range(
        params.month.as_deref(),
        params.date_from.as_deref(),
        params.date_to.as_deref(),
    );

    let mut days_in_month: Vec<String> = Vec::new();
    let mut cur = start_date;
    while cur <= end_date && days_in_month.len() < 62 {
        days_in_month.push(cur.format("%Y-%m-%d").to_string());
        if let Some(next) = cur.succ_opt() {
            cur = next;
        } else {
            break;
        }
    }

    let mut tech_binds = crate::db::DynBindList::starting_at(1);
    let base_clause = build_scoped_base_clause(&mut tech_binds, params.bases.as_deref(), params.base_mode.as_deref(), params.base.as_deref(), &auth_user);
    let contractor_clause = build_uuid_list_clause(
        &mut tech_binds,
        "t.contractor_id",
        true,
        params.contractors.as_deref(),
        params.contractor_id,
        params.contractor_mode.as_deref(),
    );
    let technician_clause = build_uuid_list_clause(
        &mut tech_binds,
        "t.id",
        false,
        params.technicians.as_deref(),
        params.technician_id,
        params.technician_mode.as_deref(),
    );

    let non_ense_ot = crate::db::load_non_ense_order_types(pool.as_ref()).await?;
    let mut stat_binds = crate::db::DynBindList::starting_at(3);
    let wo_scope_clause = build_scoped_wo_clause(&mut stat_binds, params.bases.as_deref(), params.base_mode.as_deref(), params.base.as_deref(), &auth_user);
    let category_clause = build_categories_clause(
        &mut stat_binds,
        "UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.resolved_category), ''), 'SIN_CATEGORIA')))",
        params.categories.as_deref(),
        params.category.as_deref(),
        params.category_mode.as_deref(),
    );
    let catalog_clause = crate::db::build_ense_catalog_clause(non_ense_ot, &mut stat_binds, "wo.order_type");

    // 1. Obtener catálogo activo de técnicos de JANTRAR filtrado por base/empresa/técnico
    let techs_query = format!(
        r#"
        SELECT 
            t.id AS technician_id,
            t.code,
            t.full_name,
            t.contractor_id,
            COALESCE(c.name, 'Empresa Propia') AS contractor_name,
            COALESCE(b.name, 'Sin Base Asignada') AS base_name,
            t.is_active,
            COALESCE(c.allow_mixed_categories, TRUE) AS allow_mixed_categories,
            c.default_daily_limit
        FROM technicians t
        LEFT JOIN bases b ON b.id = t.base_id
        LEFT JOIN contractors c ON c.id = t.contractor_id
        WHERE t.crew_role = 'LIDER'
          {}
          {}
          {}
        ORDER BY t.full_name ASC
        "#,
        contractor_clause,
        technician_clause,
        base_clause
    );

    let tech_catalog = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, TechCatalogRow>(&techs_query),
        tech_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_technicians_daily_productivity catalog", e))?;

    let limit_rows: Vec<(Uuid, String, i32)> = sqlx::query_as(
        "SELECT contractor_id, UPPER(TRIM(category_code)), daily_max_orders FROM contractor_category_limits",
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_technicians_daily_productivity limits", e))?;
    let mut limits_by_contractor: HashMap<(Uuid, String), i32> = HashMap::new();
    for (cid, code, lim) in limit_rows {
        limits_by_contractor.insert((cid, code), lim);
    }

    let subcats: Vec<(String, String)> = sqlx::query_as(
        "SELECT UPPER(TRIM(code)), name FROM operation_subcategories",
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_technicians_daily_productivity subcats", e))?;
    let subcat_names: HashMap<String, String> = subcats.into_iter().collect();

    let daily_assigns = sqlx::query_as::<_, DailyAssignInfoRow>(
        r#"
        SELECT technician_id, work_date, assigned_category_code, shortage_justified, shortage_justification_note
        FROM technician_daily_assignments
        WHERE work_date BETWEEN $1 AND $2
        "#,
    )
    .bind(start_date)
    .bind(end_date)
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_technicians_daily_productivity daily_assigns", e))?;
    let mut daily_assign_map: HashMap<(Uuid, NaiveDate), DailyAssignInfoRow> = HashMap::new();
    for da in daily_assigns {
        daily_assign_map.insert((da.technician_id, da.work_date), da);
    }

    let single_quota_contractor = if params.contractors.is_none() {
        params.contractor_id
    } else {
        None
    };
    let quota_groups_map =
        crate::routes::companies::load_quota_groups_map(pool, single_quota_contractor).await?;

    // 2. Consulta combinada de Ejecutadas (fecha fin JIREH + estado EJECUTADA JANTRAR) + Huella diaria en ruta
    let stats_query = format!(
        r#"
        WITH executed_events AS (
            SELECT DISTINCT
                wo.id AS work_order_id,
                COALESCE(wo.resolved_jireh_tech_id, wo.scheduled_technician_id) AS technician_id,
                COALESCE(
                    (wo.jireh_completed_at AT TIME ZONE 'UTC')::date,
                    wo.scheduled_date,
                    (wo.updated_at AT TIME ZONE 'UTC')::date
                ) AS activity_date,
                COALESCE(NULLIF(TRIM(wo.resolved_category), ''), 'SIN_CATEGORIA') AS cat_code,
                CASE
                    WHEN UPPER(TRIM(COALESCE(wo.warranty_audit_status, 'SIN_REVISAR'))) IN ('CONFIRMADA', 'GARANTIA_OCULTA') THEN FALSE
                    WHEN UPPER(TRIM(COALESCE(wo.warranty_audit_status, 'SIN_REVISAR'))) = 'NO_APLICA' THEN TRUE
                    ELSE COALESCE(wo.counts_toward_quota, TRUE)
                END AS counts_toward_quota,
                (UPPER(TRIM(COALESCE(wo.warranty_audit_status, 'SIN_REVISAR'))) = 'NO_APLICA') AS is_rejected_warranty
            FROM work_orders wo
            JOIN bases b ON b.id = wo.base_id
            JOIN jireh_base_mappings jbm ON jbm.base_id = b.id
                 AND UPPER(TRIM(COALESCE(NULLIF(TRIM(jbm.source_system), ''), 'JIREH_SPS'))) = UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS')))
                 AND jbm.jireh_branch_name = UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.jireh_sucursal), ''), b.name)))
            WHERE NOT wo.is_excluded_from_ense
              {catalog_clause}
              AND wo.resolved_tab = 'EJECUTADA'
              AND COALESCE(
                    (wo.jireh_completed_at AT TIME ZONE 'UTC')::date,
                    wo.scheduled_date,
                    (wo.updated_at AT TIME ZONE 'UTC')::date
                  ) BETWEEN $1 AND $2
              {}
              {}
        ),
        route_events AS (
            SELECT
                trh.work_order_id,
                trh.technician_id,
                trh.route_date AS activity_date,
                trh.outcome,
                COALESCE(NULLIF(TRIM(wo.resolved_category), ''), 'SIN_CATEGORIA') AS cat_code,
                CASE
                    WHEN UPPER(TRIM(COALESCE(wo.warranty_audit_status, 'SIN_REVISAR'))) IN ('CONFIRMADA', 'GARANTIA_OCULTA') THEN FALSE
                    WHEN UPPER(TRIM(COALESCE(wo.warranty_audit_status, 'SIN_REVISAR'))) = 'NO_APLICA' THEN TRUE
                    ELSE COALESCE(trh.counts_toward_quota, wo.counts_toward_quota, TRUE)
                END AS counts_toward_quota,
                (UPPER(TRIM(COALESCE(wo.warranty_audit_status, 'SIN_REVISAR'))) = 'NO_APLICA') AS is_rejected_warranty
            FROM technician_route_history trh
            JOIN work_orders wo ON wo.id = trh.work_order_id
            JOIN bases b ON b.id = wo.base_id
            JOIN jireh_base_mappings jbm ON jbm.base_id = b.id
                 AND UPPER(TRIM(COALESCE(NULLIF(TRIM(jbm.source_system), ''), 'JIREH_SPS'))) = UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS')))
                 AND jbm.jireh_branch_name = UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.jireh_sucursal), ''), b.name)))
            WHERE trh.is_valid = TRUE
              AND NOT wo.is_excluded_from_ense
              {catalog_clause}
              AND trh.route_date BETWEEN $1 AND $2
              {}
              {}
            UNION
            SELECT
                wo.id AS work_order_id,
                wo.scheduled_technician_id AS technician_id,
                wo.scheduled_date AS activity_date,
                'ASSIGNED' AS outcome,
                COALESCE(NULLIF(TRIM(wo.resolved_category), ''), 'SIN_CATEGORIA') AS cat_code,
                CASE
                    WHEN UPPER(TRIM(COALESCE(wo.warranty_audit_status, 'SIN_REVISAR'))) IN ('CONFIRMADA', 'GARANTIA_OCULTA') THEN FALSE
                    WHEN UPPER(TRIM(COALESCE(wo.warranty_audit_status, 'SIN_REVISAR'))) = 'NO_APLICA' THEN TRUE
                    ELSE COALESCE(wo.counts_toward_quota, TRUE)
                END AS counts_toward_quota,
                (UPPER(TRIM(COALESCE(wo.warranty_audit_status, 'SIN_REVISAR'))) = 'NO_APLICA') AS is_rejected_warranty
            FROM work_orders wo
            JOIN bases b ON b.id = wo.base_id
            JOIN jireh_base_mappings jbm ON jbm.base_id = b.id
                 AND UPPER(TRIM(COALESCE(NULLIF(TRIM(jbm.source_system), ''), 'JIREH_SPS'))) = UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS')))
                 AND jbm.jireh_branch_name = UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.jireh_sucursal), ''), b.name)))
            WHERE NOT wo.is_excluded_from_ense
              {catalog_clause}
              AND wo.scheduled_technician_id IS NOT NULL
              AND wo.scheduled_date BETWEEN $1 AND $2
              AND NOT EXISTS (
                  SELECT 1 FROM technician_route_history trh2
                  WHERE trh2.work_order_id = wo.id
                    AND trh2.technician_id = wo.scheduled_technician_id
                    AND trh2.route_date = wo.scheduled_date
              )
              {}
              {}
        ),
        combined_day_orders AS (
            SELECT
                COALESCE(re.work_order_id, ee.work_order_id) AS work_order_id,
                COALESCE(re.technician_id, ee.technician_id) AS technician_id,
                COALESCE(re.activity_date, ee.activity_date) AS activity_date,
                (ee.work_order_id IS NOT NULL) AS is_executed,
                re.outcome AS route_outcome,
                COALESCE(re.cat_code, ee.cat_code, 'SIN_CATEGORIA') AS cat_code,
                COALESCE(re.counts_toward_quota, ee.counts_toward_quota, TRUE) AS counts_toward_quota,
                COALESCE(re.is_rejected_warranty, ee.is_rejected_warranty, FALSE) AS is_rejected_warranty
            FROM route_events re
            FULL OUTER JOIN executed_events ee
              ON ee.work_order_id = re.work_order_id
             AND ee.technician_id = re.technician_id
             AND ee.activity_date = re.activity_date
            WHERE COALESCE(re.technician_id, ee.technician_id) IS NOT NULL
        )
        SELECT
            technician_id,
            activity_date,
            COUNT(*) FILTER (WHERE is_executed)::bigint AS executed_count,
            COUNT(*) FILTER (WHERE is_executed AND counts_toward_quota)::bigint AS counted_executed_count,
            COUNT(*)::bigint AS route_total_count,
            COUNT(*) FILTER (WHERE counts_toward_quota)::bigint AS counted_route_count,
            COUNT(*) FILTER (WHERE NOT counts_toward_quota)::bigint AS exempt_count,
            COUNT(*) FILTER (WHERE is_rejected_warranty)::bigint AS rejected_warranty_count,
            COUNT(*) FILTER (WHERE NOT is_executed AND route_outcome = 'UNASSIGNED_ROUTE')::bigint AS unassigned_route_count,
            COUNT(*) FILTER (WHERE NOT is_executed AND route_outcome = 'RESCHEDULED')::bigint AS rescheduled_count,
            COUNT(*) FILTER (WHERE NOT is_executed AND (route_outcome IS NULL OR route_outcome = 'ASSIGNED'))::bigint AS active_or_other_count,
            MODE() WITHIN GROUP (ORDER BY cat_code) FILTER (WHERE cat_code <> 'SIN_CATEGORIA') AS dominant_category,
            COALESCE(ARRAY_AGG(cat_code) FILTER (WHERE counts_toward_quota AND cat_code <> 'SIN_CATEGORIA'), ARRAY[]::text[]) AS counted_categories
        FROM combined_day_orders
        GROUP BY technician_id, activity_date
        ORDER BY activity_date ASC
        "#,
        wo_scope_clause,
        category_clause,
        wo_scope_clause,
        category_clause,
        wo_scope_clause,
        category_clause,
        catalog_clause = catalog_clause,
    );

    let stat_rows = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, TechDailyStatRow>(&stats_query)
            .bind(start_date)
            .bind(end_date),
        stat_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_technicians_daily_productivity stats", e))?;

    let mut stats_by_tech: HashMap<Uuid, Vec<TechDailyStatRow>> = HashMap::new();
    for r in stat_rows {
        stats_by_tech.entry(r.technician_id).or_default().push(r);
    }

    let only_with_activity = params.only_with_activity.unwrap_or(false);
    let mut tech_rows: Vec<TechnicianMonthlyRow> = Vec::new();
    let mut daily_agg_map: HashMap<NaiveDate, (i64, i64, i64, i64)> = HashMap::new();

    let mut global_executed: i64 = 0;
    let mut global_counted_executed: i64 = 0;
    let mut global_route: i64 = 0;
    let mut global_counted_route: i64 = 0;
    let mut global_exempt_warranties: i64 = 0;
    let mut global_unassigned: i64 = 0;
    let mut global_rescheduled: i64 = 0;
    let mut active_technicians_count: i64 = 0;

    struct ContractorAcc {
        contractor_id: Option<Uuid>,
        contractor_name: String,
        active_techs: i64,
        total_executed: i64,
        total_counted_executed: i64,
        total_route: i64,
        total_counted_route: i64,
        total_exempt_warranties: i64,
        total_rejected_warranties: i64,
    }
    let mut contractor_acc_map: HashMap<(Option<Uuid>, String), ContractorAcc> = HashMap::new();

    for tc in tech_catalog {
        let day_entries = stats_by_tech.remove(&tc.technician_id).unwrap_or_default();
        if !tc.is_active && day_entries.is_empty() {
            continue;
        }
        let mut total_executed: i64 = 0;
        let mut total_counted_executed: i64 = 0;
        let mut total_route: i64 = 0;
        let mut total_counted_route: i64 = 0;
        let mut total_exempt_warranties: i64 = 0;
        let mut total_rejected_warranties: i64 = 0;
        let mut total_unassigned: i64 = 0;
        let mut total_rescheduled: i64 = 0;
        let mut total_active: i64 = 0;
        let mut total_contract_target: i64 = 0;
        let mut total_effective_target: i64 = 0;
        let mut under_quota_days_count: i64 = 0;
        let mut justified_shortage_days_count: i64 = 0;
        let mut daily_breakdown: Vec<TechnicianDayCell> = Vec::new();

        for d in day_entries {
            total_executed += d.executed_count;
            total_counted_executed += d.counted_executed_count;
            total_route += d.route_total_count;
            total_counted_route += d.counted_route_count;
            total_exempt_warranties += d.exempt_count;
            total_rejected_warranties += d.rejected_warranty_count;
            total_unassigned += d.unassigned_route_count;
            total_rescheduled += d.rescheduled_count;
            total_active += d.active_or_other_count;

            let agg = daily_agg_map.entry(d.activity_date).or_insert((0, 0, 0, 0));
            agg.0 += d.executed_count;
            agg.1 += d.route_total_count;
            agg.2 += d.unassigned_route_count;
            agg.3 += d.rescheduled_count;

            let eff = if d.route_total_count > 0 {
                ((d.executed_count as f64 / d.route_total_count as f64) * 1000.0).round() / 10.0
            } else {
                0.0
            };

            let da_opt = daily_assign_map.get(&(tc.technician_id, d.activity_date));
            let explicit_role_code = da_opt
                .and_then(|da| da.assigned_category_code.as_ref())
                .map(|s| s.trim().to_uppercase())
                .filter(|s| !s.is_empty());

            let (day_role_code, day_role_name, contract_limit) = resolve_daily_quota_role_and_limit(
                &tc,
                &d,
                explicit_role_code,
                &quota_groups_map,
                &limits_by_contractor,
                &subcat_names,
            );

            let can_justify_shortage = contract_limit
                .map(|lim| d.counted_route_count > 0 && d.counted_route_count < lim as i64)
                .unwrap_or(false);
            let shortage_justified = can_justify_shortage
                && da_opt.map(|da| da.shortage_justified).unwrap_or(false);
            let shortage_justification_note = da_opt
                .and_then(|da| da.shortage_justification_note.clone())
                .filter(|_| shortage_justified);

            let effective_target = contract_limit.map(|lim| {
                if shortage_justified {
                    d.counted_route_count as i32
                } else {
                    lim
                }
            });

            if let Some(lim) = contract_limit {
                total_contract_target += lim as i64;
            }
            if let Some(et) = effective_target {
                total_effective_target += et as i64;
            }
            if can_justify_shortage {
                if shortage_justified {
                    justified_shortage_days_count += 1;
                } else {
                    under_quota_days_count += 1;
                }
            }

            let quota_compliance_pct = effective_target
                .filter(|t| *t > 0)
                .map(|t| ((d.counted_executed_count as f64 / t as f64) * 1000.0).round() / 10.0);

            daily_breakdown.push(TechnicianDayCell {
                date: d.activity_date.format("%Y-%m-%d").to_string(),
                day: d.activity_date.day(),
                executed_count: d.executed_count,
                counted_executed_count: d.counted_executed_count,
                route_total_count: d.route_total_count,
                counted_route_count: d.counted_route_count,
                exempt_count: d.exempt_count,
                unassigned_route_count: d.unassigned_route_count,
                rescheduled_count: d.rescheduled_count,
                active_or_other_count: d.active_or_other_count,
                effectiveness_pct: eff,
                day_role_code,
                day_role_name,
                contract_limit,
                effective_target,
                can_justify_shortage,
                shortage_justified,
                shortage_justification_note,
                quota_compliance_pct,
            });
        }

        if total_route > 0 {
            active_technicians_count += 1;
        }

        if only_with_activity && total_route == 0 {
            continue;
        }

        global_executed += total_executed;
        global_counted_executed += total_counted_executed;
        global_route += total_route;
        global_counted_route += total_counted_route;
        global_exempt_warranties += total_exempt_warranties;
        global_unassigned += total_unassigned;
        global_rescheduled += total_rescheduled;

        let c_acc = contractor_acc_map
            .entry((tc.contractor_id, tc.contractor_name.clone()))
            .or_insert_with(|| ContractorAcc {
                contractor_id: tc.contractor_id,
                contractor_name: tc.contractor_name.clone(),
                active_techs: 0,
                total_executed: 0,
                total_counted_executed: 0,
                total_route: 0,
                total_counted_route: 0,
                total_exempt_warranties: 0,
                total_rejected_warranties: 0,
            });
        if total_route > 0 {
            c_acc.active_techs += 1;
        }
        c_acc.total_executed += total_executed;
        c_acc.total_counted_executed += total_counted_executed;
        c_acc.total_route += total_route;
        c_acc.total_counted_route += total_counted_route;
        c_acc.total_exempt_warranties += total_exempt_warranties;
        c_acc.total_rejected_warranties += total_rejected_warranties;

        let active_days_count = daily_breakdown.len() as i64;
        let avg_exec = if active_days_count > 0 {
            ((total_executed as f64 / active_days_count as f64) * 10.0).round() / 10.0
        } else {
            0.0
        };
        let eff_pct = if total_route > 0 {
            ((total_executed as f64 / total_route as f64) * 1000.0).round() / 10.0
        } else {
            0.0
        };
        let tech_quota_pct = if total_effective_target > 0 {
            Some(((total_counted_executed as f64 / total_effective_target as f64) * 1000.0).round() / 10.0)
        } else {
            None
        };

        tech_rows.push(TechnicianMonthlyRow {
            technician_id: tc.technician_id,
            code: tc.code,
            full_name: tc.full_name,
            contractor_id: tc.contractor_id,
            contractor_name: tc.contractor_name,
            base_name: tc.base_name,
            is_active: tc.is_active,
            allow_mixed_categories: tc.allow_mixed_categories,
            total_executed,
            total_counted_executed,
            total_route,
            total_counted_route,
            total_exempt_warranties,
            total_rejected_warranties,
            total_unassigned_route: total_unassigned,
            total_rescheduled,
            total_active_or_other: total_active,
            effectiveness_pct: eff_pct,
            active_days_count,
            avg_executed_per_active_day: avg_exec,
            total_contract_target,
            total_effective_target,
            quota_compliance_pct: tech_quota_pct,
            under_quota_days_count,
            justified_shortage_days_count,
            daily_breakdown,
        });
    }

    tech_rows.sort_by(|a, b| {
        b.total_executed
            .cmp(&a.total_executed)
            .then_with(|| b.total_route.cmp(&a.total_route))
            .then_with(|| a.full_name.cmp(&b.full_name))
    });

    let mut contractor_totals: Vec<ContractorProductivitySummary> = contractor_acc_map
        .into_values()
        .filter(|c| c.total_route > 0 || !only_with_activity)
        .map(|c| {
            let eff = if c.total_route > 0 {
                ((c.total_executed as f64 / c.total_route as f64) * 1000.0).round() / 10.0
            } else {
                0.0
            };
            ContractorProductivitySummary {
                contractor_id: c.contractor_id,
                contractor_name: c.contractor_name,
                active_technicians_count: c.active_techs,
                total_executed: c.total_executed,
                total_counted_executed: c.total_counted_executed,
                total_route: c.total_route,
                total_counted_route: c.total_counted_route,
                total_exempt_warranties: c.total_exempt_warranties,
                total_rejected_warranties: c.total_rejected_warranties,
                effectiveness_pct: eff,
            }
        })
        .collect();
    contractor_totals.sort_by(|a, b| {
        b.total_counted_executed
            .cmp(&a.total_counted_executed)
            .then_with(|| b.total_route.cmp(&a.total_route))
            .then_with(|| a.contractor_name.cmp(&b.contractor_name))
    });

    let daily_totals: Vec<DailyAggregateBar> = days_in_month
        .iter()
        .filter_map(|ds| {
            let d = NaiveDate::parse_from_str(ds, "%Y-%m-%d").ok()?;
            let (ex, rt, un, rs) = daily_agg_map.get(&d).copied().unwrap_or((0, 0, 0, 0));
            Some(DailyAggregateBar {
                date: ds.clone(),
                day: d.day(),
                executed_count: ex,
                route_total_count: rt,
                unassigned_route_count: un,
                rescheduled_count: rs,
            })
        })
        .collect();

    let global_effectiveness_pct = if global_route > 0 {
        ((global_executed as f64 / global_route as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };

    Ok(Json(DashboardTechniciansProductivityResponse {
        month: month_label,
        date_from: start_date.format("%Y-%m-%d").to_string(),
        date_to: end_date.format("%Y-%m-%d").to_string(),
        days_in_month,
        total_executed: global_executed,
        total_counted_executed: global_counted_executed,
        total_route: global_route,
        total_counted_route: global_counted_route,
        total_exempt_warranties: global_exempt_warranties,
        total_unassigned_route: global_unassigned,
        total_rescheduled: global_rescheduled,
        global_effectiveness_pct,
        active_technicians_count,
        daily_totals,
        contractor_totals,
        technicians: tech_rows,
    }))
}

pub async fn get_technician_day_orders(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<TechnicianDayOrdersQueryParams>,
) -> Result<Json<Vec<TechnicianDayOrderDetail>>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_dashboard_technicians",
        "No tienes permiso para acceder a Productividad de Técnicos.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    if !auth_user.all_bases {
        let tech_bid = sqlx::query_scalar::<_, Option<Uuid>>("SELECT base_id FROM technicians WHERE id = $1")
            .bind(params.technician_id)
            .fetch_optional(pool.as_ref())
            .await
            .map_err(|e| crate::errors::db_err("get_technician_day_orders lookup", e))?
            .ok_or_else(|| (StatusCode::NOT_FOUND, "Técnico no encontrado.".to_string()))?;
        if !auth_user.can_access_base(tech_bid) {
            return Err((StatusCode::FORBIDDEN, "No tienes acceso a la base de este técnico.".to_string()));
        }
    }

    let (_, start_date, end_date) = resolve_month_or_range(
        params.month.as_deref(),
        params.date_from.as_deref(),
        params.date_to.as_deref(),
    );

    let mut dyn_binds = crate::db::DynBindList::starting_at(4);
    let wo_scope_clause = build_scoped_wo_clause(&mut dyn_binds, params.bases.as_deref(), params.base_mode.as_deref(), params.base.as_deref(), &auth_user);
    let category_clause = build_categories_clause(
        &mut dyn_binds,
        "UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.resolved_category), ''), NULLIF(TRIM(otc.operation_category), ''), 'SIN_CATEGORIA')))",
        params.categories.as_deref(),
        params.category.as_deref(),
        params.category_mode.as_deref(),
    );

    let query_str = format!(
        r#"
        WITH executed_events AS (
            SELECT DISTINCT
                wo.id AS work_order_id,
                COALESCE(
                    (SELECT jtm.technician_id 
                     FROM jireh_technician_mappings jtm 
                     WHERE UPPER(TRIM(jtm.jireh_tech_name)) = UPPER(TRIM(wo.jireh_official_tech)) 
                     LIMIT 1),
                    wo.scheduled_technician_id
                ) AS technician_id,
                COALESCE(
                    (wo.jireh_completed_at AT TIME ZONE 'UTC')::date,
                    wo.scheduled_date,
                    (wo.updated_at AT TIME ZONE 'UTC')::date
                ) AS activity_date,
                COALESCE(wo.counts_toward_quota, TRUE) AS counts_toward_quota,
                wo.quota_exempt_reason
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
            WHERE NOT wo.is_excluded_from_ense
              AND COALESCE(otc.is_ense_applicable, TRUE)
              AND (
                  COALESCE(jos.target_tab, esm.operational_category) = 'EJECUTADA'
                  OR UPPER(COALESCE(wo.jireh_official_status, '')) IN ('TERMINADO', 'FINALIZADO', 'CERRADO', 'CONTROL DE CALIDAD', 'REALIZADO', 'LIQUIDADO')
              )
              AND COALESCE(
                    (wo.jireh_completed_at AT TIME ZONE 'UTC')::date,
                    wo.scheduled_date,
                    (wo.updated_at AT TIME ZONE 'UTC')::date
                  ) BETWEEN $2 AND $3
              {}
              {}
        ),
        route_events AS (
            SELECT
                trh.id AS route_history_id,
                trh.work_order_id,
                trh.technician_id,
                trh.route_date AS activity_date,
                trh.outcome,
                trh.mct_status_id AS route_mct_status_id,
                trh.mct_label_snapshot,
                trh.notes AS route_notes,
                COALESCE(trh.counts_toward_quota, wo.counts_toward_quota, TRUE) AS counts_toward_quota,
                COALESCE(trh.quota_exempt_reason, wo.quota_exempt_reason) AS quota_exempt_reason
            FROM technician_route_history trh
            JOIN work_orders wo ON wo.id = trh.work_order_id
            JOIN bases b ON b.id = wo.base_id
            JOIN jireh_base_mappings jbm ON jbm.base_id = b.id
                 AND UPPER(TRIM(COALESCE(NULLIF(TRIM(jbm.source_system), ''), 'JIREH_SPS'))) = UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS')))
                 AND jbm.jireh_branch_name = UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.jireh_sucursal), ''), b.name)))
            LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.name)) = UPPER(TRIM(wo.order_type))
            WHERE trh.is_valid = TRUE
              AND trh.technician_id = $1
              AND trh.route_date BETWEEN $2 AND $3
              AND NOT wo.is_excluded_from_ense
              AND COALESCE(otc.is_ense_applicable, TRUE)
              {}
              {}
            UNION ALL
            SELECT
                NULL::uuid AS route_history_id,
                wo.id AS work_order_id,
                wo.scheduled_technician_id AS technician_id,
                wo.scheduled_date AS activity_date,
                'ASSIGNED' AS outcome,
                wo.mct_status_id AS route_mct_status_id,
                NULL::text AS mct_label_snapshot,
                NULL::text AS route_notes,
                COALESCE(wo.counts_toward_quota, TRUE) AS counts_toward_quota,
                wo.quota_exempt_reason
            FROM work_orders wo
            JOIN bases b ON b.id = wo.base_id
            JOIN jireh_base_mappings jbm ON jbm.base_id = b.id
                 AND UPPER(TRIM(COALESCE(NULLIF(TRIM(jbm.source_system), ''), 'JIREH_SPS'))) = UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS')))
                 AND jbm.jireh_branch_name = UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.jireh_sucursal), ''), b.name)))
            LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.name)) = UPPER(TRIM(wo.order_type))
            WHERE NOT wo.is_excluded_from_ense
              AND COALESCE(otc.is_ense_applicable, TRUE)
              AND wo.scheduled_technician_id = $1
              AND wo.scheduled_date BETWEEN $2 AND $3
              AND NOT EXISTS (
                  SELECT 1 FROM technician_route_history trh2
                  WHERE trh2.work_order_id = wo.id
                    AND trh2.technician_id = wo.scheduled_technician_id
                    AND trh2.route_date = wo.scheduled_date
              )
              {}
              {}
        ),
        combined AS (
            SELECT
                COALESCE(re.work_order_id, ee.work_order_id) AS work_order_id,
                re.route_history_id,
                COALESCE(re.activity_date, ee.activity_date) AS route_date,
                (ee.work_order_id IS NOT NULL) AS is_executed_on_day,
                re.outcome,
                re.route_mct_status_id,
                re.mct_label_snapshot,
                re.route_notes,
                COALESCE(re.counts_toward_quota, ee.counts_toward_quota, TRUE) AS counts_toward_quota,
                COALESCE(re.quota_exempt_reason, ee.quota_exempt_reason) AS quota_exempt_reason
            FROM route_events re
            FULL OUTER JOIN (SELECT * FROM executed_events WHERE technician_id = $1) ee
              ON ee.work_order_id = re.work_order_id
             AND ee.activity_date = re.activity_date
        )
        SELECT
            wo.id AS work_order_id,
            c.route_history_id,
            wo.customer_code,
            wo.sequential,
            wo.customer_name,
            wo.order_type,
            otc.operation_category,
            wo.colonia,
            COALESCE(sec.name, wo.sector) AS sector,
            b.name AS base_name,
            c.route_date,
            CASE
                WHEN c.is_executed_on_day THEN 'EJECUTADA'
                WHEN c.outcome = 'UNASSIGNED_ROUTE' THEN 'NO_CONCRETADA_RUTA'
                WHEN c.outcome = 'RESCHEDULED' THEN 'REPROGRAMADA'
                WHEN COALESCE(jos.target_tab, esm.operational_category) = 'ANULADA'
                  OR UPPER(COALESCE(wo.jireh_official_status, '')) IN ('ANULADO', 'CANCELADO') THEN 'ANULADA'
                ELSE 'ASIGNADA_ABIERTA'
            END AS day_status,
            COALESCE(c.mct_label_snapshot, rms.name, ms.name) AS mct_label,
            COALESCE(rms.color_hex, ms.color_hex) AS mct_color,
            c.route_notes AS notes,
            wo.jireh_official_status,
            wo.jireh_completed_at,
            wo.scheduled_date,
            (c.route_history_id IS NOT NULL AND NOT c.is_executed_on_day AND c.outcome IN ('UNASSIGNED_ROUTE', 'RESCHEDULED')) AS can_discard_from_route,
            c.counts_toward_quota,
            c.quota_exempt_reason
        FROM combined c
        JOIN work_orders wo ON wo.id = c.work_order_id
        JOIN bases b ON b.id = wo.base_id
        LEFT JOIN external_status_mappings esm
             ON UPPER(TRIM(esm.source_system)) = UPPER(TRIM(COALESCE(wo.source_system, 'JIREH_SPS')))
            AND UPPER(TRIM(esm.external_status_name)) = UPPER(TRIM(wo.jireh_official_status))
        LEFT JOIN jantrar_order_statuses jos ON jos.id = esm.jantrar_status_id
        LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.name)) = UPPER(TRIM(wo.order_type))
        LEFT JOIN mct_tracking_statuses rms ON rms.id = c.route_mct_status_id
        LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
        LEFT JOIN jireh_colonia_sectors jcs ON UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(wo.colonia))
        LEFT JOIN sectors sec ON sec.id = jcs.sector_id
        ORDER BY
            CASE
                WHEN c.is_executed_on_day THEN 1
                WHEN c.outcome = 'UNASSIGNED_ROUTE' THEN 2
                WHEN c.outcome = 'RESCHEDULED' THEN 3
                ELSE 4
            END ASC,
            c.route_date DESC,
            wo.customer_code ASC
        "#,
        wo_scope_clause,
        category_clause,
        wo_scope_clause,
        category_clause,
        wo_scope_clause,
        category_clause,
    );

    let rows = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, TechnicianDayOrderDetail>(&query_str)
            .bind(params.technician_id)
            .bind(start_date)
            .bind(end_date),
        dyn_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_technician_day_orders", e))?;

    Ok(Json(rows))
}

pub async fn discard_technician_route_history(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_dashboard_technicians",
        "No tienes permiso para modificar historial de rutas del Dashboard.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    #[derive(sqlx::FromRow)]
    struct RouteOwnershipRow {
        tech_base_id: Option<Uuid>,
        wo_base_id: Option<Uuid>,
        wo_source_system: Option<String>,
    }

    let owner = sqlx::query_as::<_, RouteOwnershipRow>(
        r#"
        SELECT t.base_id AS tech_base_id, wo.base_id AS wo_base_id, wo.source_system AS wo_source_system
        FROM technician_route_history trh
        JOIN technicians t ON t.id = trh.technician_id
        JOIN work_orders wo ON wo.id = trh.work_order_id
        WHERE trh.id = $1
        "#,
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("discard_technician_route_history lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Registro de ruta no encontrado".to_string()))?;

    if !auth_user.can_access_base(owner.tech_base_id)
        || !auth_user.can_access_base(owner.wo_base_id)
        || !auth_user.can_access_system_code(owner.wo_source_system.as_deref())
    {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes acceso para modificar registros de ruta fuera de tu alcance.".to_string(),
        ));
    }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("discard_technician_route_history begin tx", e))?;

    let row: Option<(Uuid, NaiveDate)> = sqlx::query_as(
        r#"
        UPDATE technician_route_history
        SET is_valid = FALSE, updated_at = CURRENT_TIMESTAMP
        WHERE id = $1
        RETURNING technician_id, route_date
        "#,
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("discard_technician_route_history update", e))?;

    let (tech_id, route_date) = row.ok_or_else(|| {
        (StatusCode::NOT_FOUND, "Registro de ruta no encontrado".to_string())
    })?;

    let remaining: i64 = sqlx::query_scalar(
        r#"
        WITH rem AS (
            SELECT trh.work_order_id FROM technician_route_history trh
            WHERE trh.technician_id = $1 AND trh.route_date = $2 AND trh.is_valid = TRUE
            UNION
            SELECT wo.id AS work_order_id FROM work_orders wo
            WHERE wo.scheduled_technician_id = $1 AND wo.scheduled_date = $2 AND NOT wo.is_excluded_from_ense
        )
        SELECT COUNT(*) FROM rem
        "#,
    )
    .bind(tech_id)
    .bind(route_date)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("discard_technician_route_order count remaining", e))?;

    if remaining == 0 {
        sqlx::query(
            r#"
            UPDATE technician_daily_assignments
            SET assigned_category_code = NULL,
                role_source = 'FREE',
                shortage_justified = FALSE,
                adjusted_quota = NULL,
                updated_at = CURRENT_TIMESTAMP
            WHERE technician_id = $1 AND work_date = $2 AND role_source = 'AUTO_FIRST_ORDER'
            "#,
        )
        .bind(tech_id)
        .bind(route_date)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("discard_technician_route_order reset role", e))?;
    }

    let details = format!("Fecha de ruta: {}", route_date);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "TECNICOS",
            action_type: "DESCARTE_RUTA",
            title: "Registro de Ruta Descartado en Productividad",
            details: Some(&details),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("discard_technician_route_history commit", e))?;

    Ok(StatusCode::NO_CONTENT)
}

pub async fn justify_technician_day_shortage(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<JustifyTechnicianDayShortageRequest>,
) -> Result<StatusCode, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_dashboard_technicians",
        "No tienes permiso para justificar cuotas en el Dashboard Estadístico.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    if !auth_user.all_bases {
        let tech_bid = sqlx::query_scalar::<_, Option<Uuid>>("SELECT base_id FROM technicians WHERE id = $1")
            .bind(payload.technician_id)
            .fetch_optional(pool.as_ref())
            .await
            .map_err(|e| crate::errors::db_err("justify_technician_day_shortage lookup tech", e))?
            .ok_or_else(|| (StatusCode::NOT_FOUND, "Técnico no encontrado".to_string()))?;
        if !auth_user.can_access_base(tech_bid) {
            return Err((StatusCode::FORBIDDEN, "No tienes acceso a la base de este técnico.".to_string()));
        }
    }

    let tech_meta: Option<(Option<Uuid>, Option<i32>)> = sqlx::query_as(
        r#"
        SELECT t.contractor_id, c.default_daily_limit
        FROM technicians t
        LEFT JOIN contractors c ON c.id = t.contractor_id
        WHERE t.id = $1 AND t.is_active = TRUE
        "#,
    )
    .bind(payload.technician_id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("justify_technician_day_shortage tech meta", e))?;

    let (contractor_id, default_daily_limit) = tech_meta
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Técnico no encontrado".to_string()))?;

    if !payload.justified {
        sqlx::query(
            r#"
            UPDATE technician_daily_assignments
            SET shortage_justified = FALSE,
                adjusted_quota = NULL,
                shortage_justification_note = NULL,
                justified_at = NULL,
                updated_at = CURRENT_TIMESTAMP
            WHERE technician_id = $1 AND work_date = $2
            "#,
        )
        .bind(payload.technician_id)
        .bind(payload.work_date)
        .execute(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("justify_technician_day_shortage clear", e))?;
        return Ok(StatusCode::OK);
    }

    let wo_scope_sql = format!(
        "{} {}",
        auth_user.sql_base_scope_clause("wo.base_id"),
        auth_user.sql_system_scope_clause("wo.source_system")
    );
    let day_summary_sql = format!(
        r#"
        WITH executed_events AS (
            SELECT DISTINCT
                wo.id AS work_order_id,
                UPPER(TRIM(COALESCE(NULLIF(TRIM(otc.operation_category), ''), 'SIN_CATEGORIA'))) AS cat_code,
                COALESCE(wo.counts_toward_quota, TRUE) AS counts_toward_quota
            FROM work_orders wo
            LEFT JOIN external_status_mappings esm
                 ON UPPER(TRIM(esm.source_system)) = UPPER(TRIM(COALESCE(wo.source_system, 'JIREH_SPS')))
                AND UPPER(TRIM(esm.external_status_name)) = UPPER(TRIM(wo.jireh_official_status))
            LEFT JOIN jantrar_order_statuses jos ON jos.id = esm.jantrar_status_id
            LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.name)) = UPPER(TRIM(wo.order_type))
            WHERE NOT wo.is_excluded_from_ense
              AND COALESCE(otc.is_ense_applicable, TRUE)
              {}
              AND (
                  COALESCE(jos.target_tab, esm.operational_category) = 'EJECUTADA'
                  OR UPPER(COALESCE(wo.jireh_official_status, '')) IN ('TERMINADO', 'FINALIZADO', 'CERRADO', 'CONTROL DE CALIDAD', 'REALIZADO', 'LIQUIDADO')
              )
              AND COALESCE(
                    (SELECT jtm.technician_id
                     FROM jireh_technician_mappings jtm
                     WHERE UPPER(TRIM(jtm.jireh_tech_name)) = UPPER(TRIM(wo.jireh_official_tech))
                     LIMIT 1),
                    wo.scheduled_technician_id
                  ) = $1
              AND COALESCE(
                    (wo.jireh_completed_at AT TIME ZONE 'UTC')::date,
                    wo.scheduled_date,
                    (wo.updated_at AT TIME ZONE 'UTC')::date
                  ) = $2
        ),
        route_events AS (
            SELECT
                trh.work_order_id,
                UPPER(TRIM(COALESCE(NULLIF(TRIM(otc.operation_category), ''), 'SIN_CATEGORIA'))) AS cat_code,
                COALESCE(trh.counts_toward_quota, wo.counts_toward_quota, TRUE) AS counts_toward_quota
            FROM technician_route_history trh
            JOIN work_orders wo ON wo.id = trh.work_order_id
            LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.name)) = UPPER(TRIM(wo.order_type))
            WHERE trh.is_valid = TRUE
              AND trh.technician_id = $1
              AND trh.route_date = $2
              AND NOT wo.is_excluded_from_ense
              AND COALESCE(otc.is_ense_applicable, TRUE)
              {}
            UNION
            SELECT
                wo.id AS work_order_id,
                UPPER(TRIM(COALESCE(NULLIF(TRIM(otc.operation_category), ''), 'SIN_CATEGORIA'))) AS cat_code,
                COALESCE(wo.counts_toward_quota, TRUE) AS counts_toward_quota
            FROM work_orders wo
            LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.name)) = UPPER(TRIM(wo.order_type))
            WHERE NOT wo.is_excluded_from_ense
              AND COALESCE(otc.is_ense_applicable, TRUE)
              AND wo.scheduled_technician_id = $1
              AND wo.scheduled_date = $2
              {}
        ),
        combined AS (
            SELECT
                COALESCE(re.work_order_id, ee.work_order_id) AS work_order_id,
                COALESCE(re.cat_code, ee.cat_code, 'SIN_CATEGORIA') AS cat_code,
                COALESCE(re.counts_toward_quota, ee.counts_toward_quota, TRUE) AS counts_toward_quota
            FROM route_events re
            FULL OUTER JOIN executed_events ee ON ee.work_order_id = re.work_order_id
        )
        SELECT
            COUNT(*) FILTER (WHERE counts_toward_quota)::bigint AS counted_cnt,
            COALESCE(ARRAY_AGG(cat_code) FILTER (WHERE counts_toward_quota AND cat_code <> 'SIN_CATEGORIA'), ARRAY[]::text[]) AS counted_cats
        FROM combined
        "#,
        wo_scope_sql, wo_scope_sql, wo_scope_sql
    );
    let day_summary: (i64, Vec<String>) = sqlx::query_as(&day_summary_sql)
        .bind(payload.technician_id)
        .bind(payload.work_date)
        .fetch_one(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("justify_technician_day_shortage summary", e))?;

    let route_total_count = day_summary.0;
    if route_total_count == 0 {
        return Err((
            StatusCode::BAD_REQUEST,
            "No hay órdenes computables a cuota asignadas ni ejecutadas en esta fecha para justificar.".to_string(),
        ));
    }

    let explicit_role: Option<String> = sqlx::query_scalar::<_, Option<String>>(
        "SELECT assigned_category_code FROM technician_daily_assignments WHERE technician_id = $1 AND work_date = $2",
    )
    .bind(payload.technician_id)
    .bind(payload.work_date)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("justify_technician_day_shortage role", e))?
    .flatten()
    .map(|s| s.trim().to_uppercase())
    .filter(|s| !s.is_empty());

    let quota_groups_map = crate::routes::companies::load_quota_groups_map(pool, contractor_id).await?;
    let groups = contractor_id
        .and_then(|cid| quota_groups_map.get(&cid))
        .filter(|g| !g.is_empty());

    let (effective_role, contract_limit): (Option<String>, Option<i32>) = if let Some(groups) = groups {
        let matched = if let Some(ref rc) = explicit_role {
            groups
                .iter()
                .find(|g| g.code.eq_ignore_ascii_case(rc))
                .or_else(|| crate::routes::companies::resolve_quota_group_for_category(rc, groups))
        } else {
            let mut group_freq: HashMap<String, usize> = HashMap::new();
            for cat in &day_summary.1 {
                if let Some(g) = crate::routes::companies::resolve_quota_group_for_category(cat, groups) {
                    *group_freq.entry(g.code.clone()).or_insert(0) += 1;
                }
            }
            let top = group_freq
                .into_iter()
                .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
                .map(|(k, _)| k);
            top.as_deref()
                .and_then(|code| groups.iter().find(|g| g.code.eq_ignore_ascii_case(code)))
        };
        if let Some(g) = matched {
            (Some(g.code.clone()), Some(g.daily_max_orders))
        } else {
            (explicit_role.clone(), default_daily_limit)
        }
    } else {
        let mut cat_freq: HashMap<String, usize> = HashMap::new();
        for cat in &day_summary.1 {
            *cat_freq.entry(cat.trim().to_uppercase()).or_insert(0) += 1;
        }
        let dominant_cat = cat_freq
            .into_iter()
            .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
            .map(|(k, _)| k);
        let eff = explicit_role.or(dominant_cat);
        let lim = match (contractor_id, eff.as_ref()) {
            (Some(cid), Some(rc)) => {
                let lim: Option<i32> = sqlx::query_scalar(
                    "SELECT daily_max_orders FROM contractor_category_limits WHERE contractor_id = $1 AND UPPER(TRIM(category_code)) = $2 LIMIT 1",
                )
                .bind(cid)
                .bind(rc)
                .fetch_optional(pool.as_ref())
                .await
                .map_err(|e| crate::errors::db_err("justify_technician_day_shortage limit", e))?;
                lim.or(default_daily_limit)
            }
            _ => default_daily_limit,
        };
        (eff, lim)
    };

    let limit = contract_limit.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            "Esta empresa o categoría no tiene configurada una meta diaria contractual.".to_string(),
        )
    })?;

    if route_total_count >= limit as i64 {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "No aplica justificación de baja demanda: el técnico alcanzó {}/{} asignaciones ese día.",
                route_total_count, limit
            ),
        ));
    }

    let note_clean = payload
        .note
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("Justificado por Supervisor MCT: falta de OTs disponibles en bandeja");

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("justify_technician_day_shortage begin tx", e))?;

    sqlx::query(
        r#"
        INSERT INTO technician_daily_assignments (
            technician_id, work_date, assigned_category_code, role_source,
            adjusted_quota, shortage_justified, shortage_justification_note, justified_at
        )
        VALUES ($1, $2, $3, 'AUTO_FIRST_ORDER', $4, TRUE, $5, CURRENT_TIMESTAMP)
        ON CONFLICT (technician_id, work_date)
        DO UPDATE SET
            assigned_category_code = COALESCE(NULLIF(TRIM(technician_daily_assignments.assigned_category_code), ''), EXCLUDED.assigned_category_code),
            adjusted_quota = EXCLUDED.adjusted_quota,
            shortage_justified = TRUE,
            shortage_justification_note = EXCLUDED.shortage_justification_note,
            justified_at = CURRENT_TIMESTAMP,
            updated_at = CURRENT_TIMESTAMP
        "#,
    )
    .bind(payload.technician_id)
    .bind(payload.work_date)
    .bind(&effective_role)
    .bind(route_total_count as i32)
    .bind(note_clean)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("justify_technician_day_shortage", e))?;

    let details = format!(
        "Fecha: {} · Rol: {} · Cupo ajustado: {} · Motivo: {}",
        payload.work_date,
        effective_role.as_deref().unwrap_or("SIN_ROL"),
        route_total_count,
        note_clean
    );
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "TECNICOS",
            action_type: "JUSTIFICACION_CUOTA",
            title: "Cuota Diaria de Técnico Justificada",
            details: Some(&details),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("justify_technician_day_shortage commit", e))?;

    Ok(StatusCode::OK)
}
