use axum::{
    body::Body,
    extract::{Query, State},
    http::{header, HeaderValue, StatusCode},
    response::Response,
    Extension, Json,
};
use chrono::{DateTime, FixedOffset, Utc};
use rust_xlsxwriter::{
    Color, Format, FormatAlign, FormatBorder, Table, TableColumn, TableStyle, Workbook, Worksheet,
};
use sqlx::PgPool;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{atomic::AtomicBool, Arc, LazyLock};
use std::time::Duration;
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::auth::{require_perm, AuthenticatedUser};
use crate::models::{
    FieldVisibilityCompanySummary, FieldVisibilityOrderRow, FieldVisibilityQueryParams,
    FieldVisibilityResponse, FieldVisibilityTechSummary, FieldVisibilityTypeSummary,
};
use crate::routes::filters::{
    build_base_clause, build_upper_text_list_clause, normalize_filter_mode, parse_csv_items,
};
use crate::services::export_security::{
    acquire_export_permit, check_export_not_cancelled, check_export_not_cancelled_http,
    map_blocking_export_result, sanitize_spreadsheet_cell, ExportCancelGuard,
};

const MAX_FIELD_VISIBILITY_ROWS: i64 = 2500;
const FIELD_VISIBILITY_EXPORT_BATCH_SIZE: i64 = 2500;
const MAX_FIELD_VISIBILITY_EXPORT_ROWS: usize = 50_000;
const PROP_COMPANY_TOKEN: &str = "PROPIA";

static FIELD_VIS_EXCEL_EXPORT_SEMAPHORE: LazyLock<Arc<Semaphore>> =
    LazyLock::new(|| Arc::new(Semaphore::new(3)));

#[derive(Clone, Copy)]
enum FieldVisibilityLoadMode<'a> {
    UiPreview,
    ExcelExport { cancel_flag: &'a AtomicBool },
}

#[derive(sqlx::FromRow, Clone, Debug)]
struct OrderTypeMetaSqlRow {
    name: String,
    operation_category: Option<String>,
    unified_type_name: Option<String>,
}

fn build_contractor_clause(
    binds: &mut crate::db::DynBindList,
    raw_companies: Option<&str>,
    mode: Option<&str>,
) -> Result<String, (StatusCode, String)> {
    let tokens = parse_csv_items(raw_companies, None, &["ALL", "TODOS", "TODAS"]);
    if tokens.is_empty() {
        return Ok(String::new());
    }

    let mut include_own_company = false;
    let mut ids: Vec<Uuid> = Vec::new();
    for tok in tokens {
        if tok.eq_ignore_ascii_case(PROP_COMPANY_TOKEN)
            || tok.eq_ignore_ascii_case("SIN_EMPRESA")
            || tok.eq_ignore_ascii_case("EMPRESA PROPIA")
        {
            include_own_company = true;
        } else {
            let id = Uuid::parse_str(tok.trim()).map_err(|_| {
                (
                    StatusCode::BAD_REQUEST,
                    "Identificador de empresa / contratista inválido.".to_string(),
                )
            })?;
            ids.push(id);
        }
    }

    let is_exclude = normalize_filter_mode(mode) == "exclude";
    if is_exclude {
        let mut conds = Vec::new();
        if include_own_company {
            conds.push("t.contractor_id IS NOT NULL".to_string());
        }
        if !ids.is_empty() {
            let ph = binds.push_uuid_vec(ids);
            conds.push(format!(
                "(t.contractor_id IS NULL OR NOT (t.contractor_id = ANY({ph}::uuid[])))"
            ));
        }
        if conds.is_empty() {
            Ok(String::new())
        } else {
            Ok(format!("AND ({})", conds.join(" AND ")))
        }
    } else {
        let mut conds = Vec::new();
        if include_own_company {
            conds.push("t.contractor_id IS NULL".to_string());
        }
        if !ids.is_empty() {
            let ph = binds.push_uuid_vec(ids);
            conds.push(format!("t.contractor_id = ANY({ph}::uuid[])"));
        }
        if conds.is_empty() {
            Ok(String::new())
        } else {
            Ok(format!("AND ({})", conds.join(" OR ")))
        }
    }
}

fn build_scheduled_date_clause(
    binds: &mut crate::db::DynBindList,
    params: &FieldVisibilityQueryParams,
) -> String {
    if let Some(exact) = params.scheduled_date {
        let ph = binds.push_date(exact);
        return format!("AND wo.scheduled_date = {ph}::date");
    }
    let mut parts = Vec::new();
    if let Some(df) = params
        .sched_from
        .as_deref()
        .and_then(crate::db::parse_strict_iso_date)
    {
        let ph = binds.push_date(df);
        parts.push(format!("AND wo.scheduled_date >= {ph}::date"));
    }
    if let Some(dt) = params
        .sched_to
        .as_deref()
        .and_then(crate::db::parse_strict_iso_date)
    {
        let ph = binds.push_date(dt);
        parts.push(format!("AND wo.scheduled_date <= {ph}::date"));
    }
    parts.join(" ")
}

async fn load_field_visibility_dataset(
    pool: &PgPool,
    auth_user: &AuthenticatedUser,
    params: &FieldVisibilityQueryParams,
    mode: FieldVisibilityLoadMode<'_>,
) -> Result<FieldVisibilityResponse, (StatusCode, String)> {
    require_perm(
        auth_user,
        "can_view_field_visibility",
        "No tienes permiso para acceder al submódulo de Visibilidad en Campo.",
    )?;

    if let FieldVisibilityLoadMode::ExcelExport { cancel_flag } = mode {
        check_export_not_cancelled_http(cancel_flag)?;
    }

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("field_visibility begin tx", e))?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("field_visibility isolation", e))?;

    let ot_meta_rows: Vec<OrderTypeMetaSqlRow> = sqlx::query_as(
        "SELECT name, operation_category, unified_type_name FROM order_type_configs",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("field_visibility ot_configs", e))?;

    let mut ot_meta_map: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
    for r in ot_meta_rows {
        let key = r.name.trim().to_uppercase();
        if !key.is_empty() {
            ot_meta_map
                .entry(key)
                .or_insert((r.operation_category, r.unified_type_name));
        }
    }

    let mut binds = crate::db::DynBindList::starting_at(1);

    let base_clause = build_base_clause(
        &mut binds,
        params.bases.as_deref(),
        params.base_mode.as_deref(),
        params.base.as_deref(),
    );
    let user_base_scope = auth_user.sql_base_scope_clause("wo.base_id");
    let user_sys_scope = auth_user.sql_system_scope_clause("wo.source_system");

    let ot_items = parse_csv_items(
        params.order_types.as_deref(),
        None,
        &["TODAS", "TODOS", "ALL"],
    );
    let order_type_clause = if !ot_items.is_empty() {
        let ph = binds.push_text_vec(ot_items);
        if normalize_filter_mode(params.order_type_mode.as_deref()) == "exclude" {
            format!("AND NOT (wo.order_type = ANY({ph}::text[]))")
        } else {
            format!("AND wo.order_type = ANY({ph}::text[])")
        }
    } else {
        String::new()
    };

    let tech_items = parse_csv_items(
        params.technicians.as_deref(),
        None,
        &["TODOS", "ALL", "TODAS"],
    );
    let mut tech_uuids: Vec<Uuid> = Vec::with_capacity(tech_items.len());
    for raw_tid in tech_items {
        let tid = Uuid::parse_str(raw_tid.trim()).map_err(|_| {
            (
                StatusCode::BAD_REQUEST,
                "Identificador de técnico inválido.".to_string(),
            )
        })?;
        tech_uuids.push(tid);
    }
    let tech_clause = if !tech_uuids.is_empty() {
        let ph = binds.push_uuid_vec(tech_uuids);
        if normalize_filter_mode(params.technician_mode.as_deref()) == "exclude" {
            format!("AND NOT (wo.scheduled_technician_id = ANY({ph}::uuid[]))")
        } else {
            format!("AND wo.scheduled_technician_id = ANY({ph}::uuid[])")
        }
    } else {
        String::new()
    };

    let company_clause = build_contractor_clause(
        &mut binds,
        params.companies.as_deref(),
        params.company_mode.as_deref(),
    )?;

    let sector_items = parse_csv_items(params.sectors.as_deref(), None, &["ALL", "TODOS", "TODAS"]);
    let sector_clause = if !sector_items.is_empty() {
        let has_unlinked = sector_items.iter().any(|s| s == "UNLINKED");
        let named: Vec<String> = sector_items
            .into_iter()
            .filter(|s| s != "UNLINKED")
            .collect();
        if normalize_filter_mode(params.sector_mode.as_deref()) == "exclude" {
            let mut sub = Vec::new();
            if has_unlinked {
                sub.push("(wo.resolved_sector_id IS NOT NULL OR (wo.sectorization IS NOT NULL AND TRIM(wo.sectorization) != ''))".to_string());
            }
            if !named.is_empty() {
                let ph = binds.push_text_vec(named);
                sub.push(format!(
                    "NOT (COALESCE(sec.name, wo.sectorization, '') = ANY({ph}::text[]))"
                ));
            }
            if sub.is_empty() {
                String::new()
            } else {
                format!("AND ({})", sub.join(" AND "))
            }
        } else {
            let mut sub = Vec::new();
            if has_unlinked {
                sub.push("(wo.resolved_sector_id IS NULL AND (wo.sectorization IS NULL OR TRIM(wo.sectorization) = ''))".to_string());
            }
            if !named.is_empty() {
                let ph = binds.push_text_vec(named);
                sub.push(format!(
                    "COALESCE(sec.name, wo.sectorization, '') = ANY({ph}::text[])"
                ));
            }
            if sub.is_empty() {
                String::new()
            } else {
                format!("AND ({})", sub.join(" OR "))
            }
        }
    } else {
        String::new()
    };

    let mct_items = parse_csv_items(
        params.mct_statuses.as_deref(),
        None,
        &["ALL", "TODOS", "TODAS"],
    );
    let mct_clause = if !mct_items.is_empty() {
        let ph = binds.push_text_vec(mct_items);
        if normalize_filter_mode(params.mct_status_mode.as_deref()) == "exclude" {
            format!("AND NOT (COALESCE(ms.code, '') = ANY({ph}::text[]))")
        } else {
            format!("AND COALESCE(ms.code, '') = ANY({ph}::text[])")
        }
    } else {
        String::new()
    };

    let system_clause = build_upper_text_list_clause(
        &mut binds,
        "UPPER(TRIM(COALESCE(wo.source_system, '')))",
        params.source_systems.as_deref(),
        None,
        &["TODOS", "ALL", "TODAS"],
        params.source_system_mode.as_deref(),
    );

    let sched_clause = build_scheduled_date_clause(&mut binds, params);

    let search_clause = if let Some(q) = params
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let pat = format!("%{}%", crate::db::escape_ilike_pattern(q));
        let ph = binds.push_text(pat);
        format!(
            "AND (wo.search_text ILIKE {ph} ESCAPE '\\' OR t.full_name ILIKE {ph} ESCAPE '\\' OR COALESCE(c.name, 'Empresa Propia') ILIKE {ph} ESCAPE '\\' OR COALESCE(sec.name, wo.sectorization, '') ILIKE {ph} ESCAPE '\\' OR wo.address_detail ILIKE {ph} ESCAPE '\\' OR COALESCE(wo.plan_name, '') ILIKE {ph} ESCAPE '\\')"
        )
    } else {
        String::new()
    };

    let query_prefix = format!(
        r#"
        SELECT
            wo.id,
            wo.customer_code,
            wo.sequential,
            wo.customer_name,
            wo.order_type,
            NULLIF(TRIM(wo.plan_name), '') AS plan_name,
            NULLIF(TRIM(wo.resolved_category), '') AS operation_category,
            NULL::text AS unified_type_name,
            wo.order_reason,
            wo.origin_notes,
            wo.base_id,
            b.code AS base_code,
            b.name AS base_name,
            wo.colonia,
            COALESCE(sec.name, wo.sectorization, wo.sector) AS sector_name,
            wo.address_detail,
            wo.source_system,
            wo.jireh_official_status,
            jos.name AS jantrar_status_name,
            jos.color_hex AS jantrar_status_color,
            wo.order_date,
            wo.scheduled_date,
            t.id AS scheduled_technician_id,
            t.full_name AS scheduled_technician_name,
            t.code AS scheduled_technician_code,
            t.contractor_id,
            COALESCE(c.name, 'Empresa Propia') AS contractor_name,
            ms.code AS mct_status_code,
            ms.name AS mct_status_name,
            ms.color_hex AS mct_status_color,
            wo.priority_level,
            (CASE
                WHEN ms.code = 'REPROGRAMADA' AND wo.scheduled_date IS NOT NULL THEN
                    (CURRENT_DATE - wo.scheduled_date)
                ELSE
                    GREATEST(0, (CURRENT_DATE - wo.order_date))
            END)::int AS days_elapsed
        FROM work_orders wo
        JOIN technicians t ON t.id = wo.scheduled_technician_id
        LEFT JOIN contractors c ON c.id = t.contractor_id
        LEFT JOIN bases b ON b.id = wo.base_id
        LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
        LEFT JOIN sectors sec ON sec.id = wo.resolved_sector_id
        LEFT JOIN external_status_mappings esm
             ON UPPER(TRIM(esm.source_system)) = UPPER(TRIM(COALESCE(wo.source_system, 'JIREH_SPS')))
            AND UPPER(TRIM(esm.external_status_name)) = UPPER(TRIM(wo.jireh_official_status))
        LEFT JOIN jantrar_order_statuses jos ON jos.id = esm.jantrar_status_id
        WHERE NOT wo.is_excluded_from_ense
          AND wo.resolved_tab = 'ABIERTA'
          AND wo.scheduled_technician_id IS NOT NULL
          {user_base_scope}
          {user_sys_scope}
          {base_clause}
          {order_type_clause}
          {tech_clause}
          {company_clause}
          {sector_clause}
          {mct_clause}
          {system_clause}
          {sched_clause}
          {search_clause}
        "#
    );

    let mut rows: Vec<FieldVisibilityOrderRow> = match mode {
        FieldVisibilityLoadMode::UiPreview => {
            let mut ui_binds = binds;
            let limit_ph = ui_binds.push_i64(MAX_FIELD_VISIBILITY_ROWS);
            let query_str = format!(
                r#"
                {query_prefix}
                ORDER BY
                    COALESCE(c.name, 'Empresa Propia') ASC,
                    t.full_name ASC,
                    wo.scheduled_date ASC NULLS LAST,
                    wo.order_date ASC,
                    wo.sequential ASC,
                    wo.id ASC
                LIMIT {limit_ph}
                "#
            );
            crate::db::apply_dyn_binds_as(
                sqlx::query_as::<_, FieldVisibilityOrderRow>(&query_str),
                ui_binds.values(),
            )
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("field_visibility query", e))?
        }
        FieldVisibilityLoadMode::ExcelExport { cancel_flag } => {
            let infinity_date = chrono::NaiveDate::from_ymd_opt(9999, 12, 31)
                .unwrap_or(chrono::NaiveDate::MAX);
            type FvCursor = (String, String, chrono::NaiveDate, chrono::NaiveDate, String, Uuid);
            let mut cursor: Option<FvCursor> = None;
            let mut acc_rows: Vec<FieldVisibilityOrderRow> = Vec::new();

            loop {
                check_export_not_cancelled_http(cancel_flag)?;
                let mut batch_binds = binds.clone();
                let keyset_clause = if let Some((k_comp, k_tech, k_sdate, k_odate, k_seq, k_id)) = cursor {
                    let p1 = batch_binds.push_text(k_comp);
                    let p2 = batch_binds.push_text(k_tech);
                    let p3 = batch_binds.push_date(k_sdate);
                    let p4 = batch_binds.push_date(k_odate);
                    let p5 = batch_binds.push_text(k_seq);
                    let p6 = batch_binds.push_uuid(k_id);
                    format!(
                        "AND (COALESCE(c.name, 'Empresa Propia')::text, t.full_name::text, COALESCE(wo.scheduled_date, DATE '9999-12-31'), wo.order_date, COALESCE(wo.sequential, '')::text, wo.id) > ({p1}::text, {p2}::text, {p3}::date, {p4}::date, {p5}::text, {p6}::uuid)"
                    )
                } else {
                    String::new()
                };
                let limit_ph = batch_binds.push_i64(FIELD_VISIBILITY_EXPORT_BATCH_SIZE);
                let batch_sql = format!(
                    r#"
                    {query_prefix}
                    {keyset_clause}
                    ORDER BY
                        COALESCE(c.name, 'Empresa Propia')::text ASC,
                        t.full_name::text ASC,
                        COALESCE(wo.scheduled_date, DATE '9999-12-31') ASC,
                        wo.order_date ASC,
                        COALESCE(wo.sequential, '')::text ASC,
                        wo.id ASC
                    LIMIT {limit_ph}
                    "#
                );
                let batch: Vec<FieldVisibilityOrderRow> = crate::db::apply_dyn_binds_as(
                    sqlx::query_as::<_, FieldVisibilityOrderRow>(&batch_sql),
                    batch_binds.values(),
                )
                .fetch_all(&mut *tx)
                .await
                .map_err(|e| crate::errors::db_err("field_visibility export batch", e))?;

                let batch_len = batch.len();
                if batch_len == 0 {
                    break;
                }
                if acc_rows.len() + batch_len > MAX_FIELD_VISIBILITY_EXPORT_ROWS {
                    return Err((
                        StatusCode::PAYLOAD_TOO_LARGE,
                        format!(
                            "La exportación de Visibilidad en Campo supera el máximo permitido de {} órdenes por libro Excel. Filtra por empresa, base o técnico.",
                            MAX_FIELD_VISIBILITY_EXPORT_ROWS
                        ),
                    ));
                }
                cursor = batch.last().map(|r| {
                    (
                        r.contractor_name.clone(),
                        r.scheduled_technician_name.clone(),
                        r.scheduled_date.unwrap_or(infinity_date),
                        r.order_date,
                        r.sequential.clone().unwrap_or_default(),
                        r.id,
                    )
                });
                acc_rows.extend(batch);
                if (batch_len as i64) < FIELD_VISIBILITY_EXPORT_BATCH_SIZE {
                    break;
                }
            }
            acc_rows
        }
    };

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("field_visibility commit", e))?;

    for row in &mut rows {
        let key = row.order_type.trim().to_uppercase();
        if let Some((cfg_cat, cfg_unified)) = ot_meta_map.get(&key) {
            if row.operation_category.is_none() {
                row.operation_category = cfg_cat.clone();
            }
            row.unified_type_name = cfg_unified.clone();
        }
    }

    Ok(summarize_field_visibility_rows(rows))
}

fn summarize_field_visibility_rows(rows: Vec<FieldVisibilityOrderRow>) -> FieldVisibilityResponse {
    #[derive(Default)]
    struct CompanyAcc {
        contractor_id: Option<Uuid>,
        contractor_name: String,
        tech_ids: HashSet<Uuid>,
        orders_count: i64,
    }

    #[derive(Default)]
    struct TechAcc {
        technician_id: Uuid,
        technician_name: String,
        technician_code: Option<String>,
        contractor_id: Option<Uuid>,
        contractor_name: String,
        base_name: Option<String>,
        orders_count: i64,
    }

    let mut comp_map: HashMap<String, CompanyAcc> = HashMap::new();
    let mut tech_map: HashMap<Uuid, TechAcc> = HashMap::new();
    let mut type_map: BTreeMap<String, (Option<String>, i64)> = BTreeMap::new();
    let mut distinct_techs: HashSet<Uuid> = HashSet::new();

    for r in &rows {
        distinct_techs.insert(r.scheduled_technician_id);

        let comp_key = format!(
            "{}::{}",
            r.contractor_id.map(|id| id.to_string()).unwrap_or_default(),
            r.contractor_name.trim().to_uppercase()
        );
        let comp_entry = comp_map.entry(comp_key).or_insert_with(|| CompanyAcc {
            contractor_id: r.contractor_id,
            contractor_name: r.contractor_name.clone(),
            tech_ids: HashSet::new(),
            orders_count: 0,
        });
        comp_entry.tech_ids.insert(r.scheduled_technician_id);
        comp_entry.orders_count += 1;

        let tech_entry = tech_map.entry(r.scheduled_technician_id).or_insert_with(|| TechAcc {
            technician_id: r.scheduled_technician_id,
            technician_name: r.scheduled_technician_name.clone(),
            technician_code: r.scheduled_technician_code.clone(),
            contractor_id: r.contractor_id,
            contractor_name: r.contractor_name.clone(),
            base_name: r.base_name.clone(),
            orders_count: 0,
        });
        tech_entry.orders_count += 1;

        let type_entry = type_map
            .entry(r.order_type.clone())
            .or_insert_with(|| (r.unified_type_name.clone(), 0));
        type_entry.1 += 1;
    }

    let mut companies_summary: Vec<FieldVisibilityCompanySummary> = comp_map
        .into_values()
        .map(|c| FieldVisibilityCompanySummary {
            contractor_id: c.contractor_id,
            contractor_name: c.contractor_name,
            technicians_count: c.tech_ids.len() as i64,
            orders_count: c.orders_count,
        })
        .collect();
    companies_summary.sort_by(|a, b| {
        b.orders_count
            .cmp(&a.orders_count)
            .then_with(|| a.contractor_name.cmp(&b.contractor_name))
    });

    let mut technicians_summary: Vec<FieldVisibilityTechSummary> = tech_map
        .into_values()
        .map(|t| FieldVisibilityTechSummary {
            technician_id: t.technician_id,
            technician_name: t.technician_name,
            technician_code: t.technician_code,
            contractor_id: t.contractor_id,
            contractor_name: t.contractor_name,
            base_name: t.base_name,
            orders_count: t.orders_count,
        })
        .collect();
    technicians_summary.sort_by(|a, b| {
        b.orders_count
            .cmp(&a.orders_count)
            .then_with(|| a.contractor_name.cmp(&b.contractor_name))
            .then_with(|| a.technician_name.cmp(&b.technician_name))
    });

    let mut order_types_summary: Vec<FieldVisibilityTypeSummary> = type_map
        .into_iter()
        .map(|(order_type, (unified_type_name, orders_count))| FieldVisibilityTypeSummary {
            order_type,
            unified_type_name,
            orders_count,
        })
        .collect();
    order_types_summary.sort_by(|a, b| {
        b.orders_count
            .cmp(&a.orders_count)
            .then_with(|| a.order_type.cmp(&b.order_type))
    });

    FieldVisibilityResponse {
        generated_at: Utc::now(),
        total_orders: rows.len() as i64,
        total_technicians: distinct_techs.len() as i64,
        total_companies: companies_summary.len() as i64,
        orders: rows,
        companies_summary,
        technicians_summary,
        order_types_summary,
    }
}

pub async fn get_field_visibility(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<FieldVisibilityQueryParams>,
) -> Result<Json<FieldVisibilityResponse>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;
    let resp = load_field_visibility_dataset(
        pool.as_ref(),
        &auth_user,
        &params,
        FieldVisibilityLoadMode::UiPreview,
    )
    .await?;
    Ok(Json(resp))
}

fn describe_visibility_filters(params: &FieldVisibilityQueryParams) -> String {
    let mut parts: Vec<String> = Vec::new();
    let bases = parse_csv_items(params.bases.as_deref(), params.base.as_deref(), &["TODAS", "ALL"]);
    if !bases.is_empty() {
        let prefix = if normalize_filter_mode(params.base_mode.as_deref()) == "exclude" {
            "Sin bases"
        } else {
            "Bases"
        };
        parts.push(format!("{prefix}: {}", bases.join(", ")));
    }
    let companies = parse_csv_items(params.companies.as_deref(), None, &["TODAS", "ALL"]);
    if !companies.is_empty() {
        parts.push(format!("Empresas filt.: {}", companies.len()));
    }
    let techs = parse_csv_items(params.technicians.as_deref(), None, &["TODOS", "ALL"]);
    if !techs.is_empty() {
        parts.push(format!("Técnicos filt.: {}", techs.len()));
    }
    let types = parse_csv_items(params.order_types.as_deref(), None, &["TODAS", "ALL"]);
    if !types.is_empty() {
        let prefix = if normalize_filter_mode(params.order_type_mode.as_deref()) == "exclude" {
            "Sin tipos"
        } else {
            "Tipos"
        };
        parts.push(format!("{prefix}: {}", types.join(", ")));
    }
    if let Some(d) = params.scheduled_date {
        parts.push(format!("Fecha Prog.: {}", d.format("%Y-%m-%d")));
    } else if params.sched_from.is_some() || params.sched_to.is_some() {
        parts.push(format!(
            "Prog.: {} a {}",
            params.sched_from.as_deref().unwrap_or("..."),
            params.sched_to.as_deref().unwrap_or("...")
        ));
    }
    if let Some(q) = params.search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        parts.push(format!("Búsqueda: \"{}\"", q));
    }
    if parts.is_empty() {
        "Todas las asignaciones activas en campo".to_string()
    } else {
        parts.join(" · ")
    }
}

fn write_safe_text(
    sheet: &mut Worksheet,
    row: u32,
    col: u16,
    val: &str,
    fmt: &Format,
) -> Result<(), String> {
    let safe = sanitize_spreadsheet_cell(val);
    sheet
        .write_string_with_format(row, col, safe.as_ref(), fmt)
        .map_err(|e| format!("excel write_string: {e}"))?;
    Ok(())
}

fn add_excel_table(
    sheet: &mut Worksheet,
    table_name: &str,
    header_row: u32,
    first_col: u16,
    last_data_row: u32,
    headers: &[&str],
) -> Result<(), String> {
    let safe_last_row = last_data_row.max(header_row + 1);
    let last_col = first_col + (headers.len().saturating_sub(1) as u16);
    let cols: Vec<TableColumn> = headers
        .iter()
        .map(|h| TableColumn::new().set_header(*h))
        .collect();
    let table = Table::new()
        .set_name(table_name)
        .set_style(TableStyle::Medium2)
        .set_banded_rows(true)
        .set_autofilter(true)
        .set_columns(&cols);
    sheet
        .add_table(header_row, first_col, safe_last_row, last_col, &table)
        .map_err(|e| format!("excel add_table({table_name}): {e}"))?;
    Ok(())
}

fn format_generation_timestamp(
    dt: DateTime<Utc>,
    tz_offset_minutes: Option<i32>,
) -> (String, String) {
    if let Some(mins) = tz_offset_minutes {
        let clamped = mins.clamp(-720, 840);
        if let Some(offset) = FixedOffset::east_opt(clamped * 60) {
            let local = dt.with_timezone(&offset);
            return (
                local.format("%d/%m/%Y %H:%M").to_string(),
                local.format("%Y%m%d").to_string(),
            );
        }
    }
    (
        dt.format("%d/%m/%Y %H:%M UTC").to_string(),
        dt.format("%Y%m%d").to_string(),
    )
}

#[cfg(test)]
fn render_field_visibility_workbook(
    data: &FieldVisibilityResponse,
    filters_label: &str,
    tz_offset_minutes: Option<i32>,
) -> Result<Vec<u8>, String> {
    render_field_visibility_workbook_owned(data.clone(), filters_label, tz_offset_minutes, &AtomicBool::new(false))
}

fn render_field_visibility_workbook_owned(
    mut data: FieldVisibilityResponse,
    filters_label: &str,
    tz_offset_minutes: Option<i32>,
    cancel_flag: &AtomicBool,
) -> Result<Vec<u8>, String> {
    check_export_not_cancelled(cancel_flag)?;
    let mut wb = Workbook::new();

    let font = "Calibri";
    let navy = Color::RGB(0x0F2942);
    let slate_dark = Color::RGB(0x1E293B);
    let slate_mid = Color::RGB(0x475569);
    let slate_border = Color::RGB(0xCBD5E1);
    let soft_bg = Color::RGB(0xF8FAFC);

    let banner_title = Format::new()
        .set_font_name(font)
        .set_font_size(13)
        .set_bold()
        .set_font_color(Color::White)
        .set_background_color(navy)
        .set_align(FormatAlign::VerticalCenter)
        .set_indent(1);
    let meta_val = Format::new()
        .set_font_name(font)
        .set_font_size(9.5)
        .set_font_color(slate_mid)
        .set_background_color(soft_bg)
        .set_border_bottom(FormatBorder::Thin)
        .set_border_bottom_color(slate_border)
        .set_align(FormatAlign::VerticalCenter)
        .set_indent(1);
    let section_title = Format::new()
        .set_font_name(font)
        .set_font_size(10.5)
        .set_bold()
        .set_font_color(navy)
        .set_border_bottom(FormatBorder::Medium)
        .set_border_bottom_color(Color::RGB(0x0284C7))
        .set_align(FormatAlign::VerticalCenter);
    let cell_text = Format::new()
        .set_font_name(font)
        .set_font_size(9.0)
        .set_font_color(slate_dark)
        .set_border(FormatBorder::Thin)
        .set_border_color(slate_border)
        .set_align(FormatAlign::VerticalCenter);
    let cell_center = Format::new()
        .set_font_name(font)
        .set_font_size(9.0)
        .set_font_color(slate_dark)
        .set_border(FormatBorder::Thin)
        .set_border_color(slate_border)
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter);
    let cell_int = Format::new()
        .set_font_name(font)
        .set_font_size(9.0)
        .set_font_color(slate_dark)
        .set_num_format("#,##0")
        .set_border(FormatBorder::Thin)
        .set_border_color(slate_border)
        .set_align(FormatAlign::Right)
        .set_align(FormatAlign::VerticalCenter);
    let cell_pct = Format::new()
        .set_font_name(font)
        .set_font_size(9.0)
        .set_font_color(slate_dark)
        .set_num_format("0.0%")
        .set_border(FormatBorder::Thin)
        .set_border_color(slate_border)
        .set_align(FormatAlign::Right)
        .set_align(FormatAlign::VerticalCenter);
    let cell_placeholder = Format::new()
        .set_font_name(font)
        .set_font_size(9.0)
        .set_italic()
        .set_font_color(slate_mid)
        .set_border(FormatBorder::Thin)
        .set_border_color(slate_border)
        .set_align(FormatAlign::VerticalCenter);

    let (generated_label, _) = format_generation_timestamp(data.generated_at, tz_offset_minutes);

    // HOJA 1: ASIGNACIONES EN CAMPO (COMPACTA Y LEGIBLE)
    {
        let sheet = wb.add_worksheet();
        sheet
            .set_name("Asignaciones en Campo")
            .map_err(|e| format!("sheet1 name: {e}"))?;
        sheet.set_screen_gridlines(false);
        sheet.set_landscape();
        sheet.set_print_fit_to_pages(1, 0);
        let _ = sheet.set_row_height(0, 24);
        let _ = sheet.set_row_height(1, 17);
        let _ = sheet.set_row_height(2, 6);

        let last_col = 16u16;
        for c in 0..=last_col {
            sheet.write_blank(0, c, &banner_title).map_err(|e| format!("{e}"))?;
            sheet.write_blank(1, c, &meta_val).map_err(|e| format!("{e}"))?;
        }
        write_safe_text(
            sheet,
            0,
            0,
            "Visibilidad de asignaciones en campo",
            &banner_title,
        )?;
        write_safe_text(
            sheet,
            1,
            0,
            &format!("Generado: {generated_label}"),
            &meta_val,
        )?;

        let hdr_row = 3u32;
        let _ = sheet.set_row_height(hdr_row, 19);
        let _ = sheet.set_freeze_panes(hdr_row + 1, 0);
        let mut cur = hdr_row + 1;
        if data.orders.is_empty() {
            let _ = sheet.set_row_height(cur, 18);
            write_safe_text(
                sheet,
                cur,
                0,
                "Sin órdenes asignadas en campo bajo los filtros seleccionados",
                &cell_placeholder,
            )?;
            for c in 1..=last_col {
                sheet
                    .write_blank(cur, c, &cell_placeholder)
                    .map_err(|e| format!("{e}"))?;
            }
            cur += 1;
        } else {
            for (idx, r) in data.orders.iter().enumerate() {
                if idx & 255 == 0 {
                    check_export_not_cancelled(cancel_flag)?;
                }
                let _ = sheet.set_row_height(cur, 17);
                sheet
                    .write_number_with_format(cur, 0, (idx + 1) as f64, &cell_center)
                    .map_err(|e| format!("{e}"))?;
                write_safe_text(sheet, cur, 1, &r.contractor_name, &cell_text)?;
                write_safe_text(sheet, cur, 2, &r.scheduled_technician_name, &cell_text)?;
                write_safe_text(
                    sheet,
                    cur,
                    3,
                    &r.scheduled_date
                        .map(|d| d.format("%d/%m/%Y").to_string())
                        .unwrap_or_else(|| "Sin fecha".to_string()),
                    &cell_center,
                )?;
                sheet
                    .write_number_with_format(cur, 4, r.days_elapsed as f64, &cell_int)
                    .map_err(|e| format!("{e}"))?;
                write_safe_text(
                    sheet,
                    cur,
                    5,
                    r.base_code.as_deref().or(r.base_name.as_deref()).unwrap_or("Sin base"),
                    &cell_text,
                )?;
                write_safe_text(
                    sheet,
                    cur,
                    6,
                    r.sector_name.as_deref().unwrap_or("Sin sector"),
                    &cell_text,
                )?;
                write_safe_text(
                    sheet,
                    cur,
                    7,
                    r.colonia.as_deref().unwrap_or("Sin barrio"),
                    &cell_text,
                )?;
                write_safe_text(
                    sheet,
                    cur,
                    8,
                    r.address_detail.as_deref().unwrap_or(""),
                    &cell_text,
                )?;
                write_safe_text(sheet, cur, 9, &r.customer_code, &cell_center)?;
                write_safe_text(
                    sheet,
                    cur,
                    10,
                    r.sequential.as_deref().unwrap_or(""),
                    &cell_center,
                )?;
                write_safe_text(
                    sheet,
                    cur,
                    11,
                    r.customer_name.as_deref().unwrap_or(""),
                    &cell_text,
                )?;
                write_safe_text(sheet, cur, 12, &r.order_type, &cell_text)?;
                let plan_label = r
                    .plan_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("Sin plan reportado"))
                    .unwrap_or("Sin plan");
                write_safe_text(sheet, cur, 13, plan_label, &cell_text)?;
                write_safe_text(
                    sheet,
                    cur,
                    14,
                    r.mct_status_name.as_deref().unwrap_or("En Campo"),
                    &cell_text,
                )?;
                write_safe_text(
                    sheet,
                    cur,
                    15,
                    r.source_system.as_deref().unwrap_or(""),
                    &cell_center,
                )?;
                let obs = match (
                    r.order_reason.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                    r.origin_notes.as_deref().map(str::trim).filter(|s| !s.is_empty()),
                ) {
                    (Some(m), Some(n)) => format!("{m} — {n}"),
                    (Some(m), None) => m.to_string(),
                    (None, Some(n)) => n.to_string(),
                    (None, None) => String::new(),
                };
                write_safe_text(sheet, cur, 16, &obs, &cell_text)?;
                cur += 1;
            }
        }

        add_excel_table(
            sheet,
            "tbl_asignaciones_campo",
            hdr_row,
            0,
            cur - 1,
            &[
                "#",
                "Empresa / Proveedor",
                "Técnico Asignado",
                "Fecha Prog.",
                "Días",
                "Base",
                "Sector",
                "Barrio / Colonia",
                "Dirección",
                "Código",
                "Ticket",
                "Cliente",
                "Tipo de Orden",
                "Plan / Paquete",
                "Situación",
                "Sistema",
                "Motivo / Observaciones",
            ],
        )?;

        let widths: [(u16, f64); 17] = [
            (0, 4.5),
            (1, 18.0),
            (2, 21.0),
            (3, 11.0),
            (4, 6.0),
            (5, 10.5),
            (6, 12.0),
            (7, 20.0),
            (8, 24.0),
            (9, 11.0),
            (10, 10.5),
            (11, 24.0),
            (12, 19.0),
            (13, 22.0),
            (14, 13.5),
            (15, 9.5),
            (16, 24.0),
        ];
        for (col, w) in widths {
            let _ = sheet.set_column_width(col, w);
        }
    }

    // Calcular tipos por técnico antes de liberar el vector completo de órdenes
    let mut tech_types: HashMap<Uuid, BTreeSet<String>> = HashMap::new();
    for o in &data.orders {
        tech_types
            .entry(o.scheduled_technician_id)
            .or_default()
            .insert(o.order_type.clone());
    }
    data.orders = Vec::new();
    check_export_not_cancelled(cancel_flag)?;

    // HOJA 2: RESUMEN POR EMPRESA Y TÉCNICO
    {
        let sheet = wb.add_worksheet();
        sheet
            .set_name("Resumen Empresa-Técnico")
            .map_err(|e| format!("sheet2 name: {e}"))?;
        sheet.set_screen_gridlines(false);
        sheet.set_landscape();
        sheet.set_print_fit_to_pages(1, 0);
        let _ = sheet.set_row_height(0, 24);
        let _ = sheet.set_row_height(1, 17);
        let _ = sheet.set_row_height(2, 6);

        for c in 0..=4u16 {
            sheet.write_blank(0, c, &banner_title).map_err(|e| format!("{e}"))?;
            sheet.write_blank(1, c, &meta_val).map_err(|e| format!("{e}"))?;
        }
        write_safe_text(
            sheet,
            0,
            0,
            "Visibilidad de asignaciones en campo — Resumen",
            &banner_title,
        )?;
        write_safe_text(
            sheet,
            1,
            0,
            &format!("Generado: {generated_label} · Filtros: {filters_label}"),
            &meta_val,
        )?;

        let mut row = 3u32;
        let _ = sheet.set_row_height(row, 20);
        for c in 0..=3u16 {
            sheet.write_blank(row, c, &section_title).map_err(|e| format!("{e}"))?;
        }
        write_safe_text(
            sheet,
            row,
            0,
            "1. Distribución por Empresa / Proveedor",
            &section_title,
        )?;
        row += 1;

        let comp_hdr = row;
        let _ = sheet.set_row_height(comp_hdr, 19);
        let mut cur_c = comp_hdr + 1;
        let total_orders_f = data.total_orders.max(1) as f64;
        if data.companies_summary.is_empty() {
            let _ = sheet.set_row_height(cur_c, 17);
            write_safe_text(sheet, cur_c, 0, "Sin empresas con carga", &cell_placeholder)?;
            for c in 1..=3u16 {
                sheet.write_blank(cur_c, c, &cell_placeholder).map_err(|e| format!("{e}"))?;
            }
            cur_c += 1;
        } else {
            for comp in &data.companies_summary {
                let _ = sheet.set_row_height(cur_c, 17);
                write_safe_text(sheet, cur_c, 0, &comp.contractor_name, &cell_text)?;
                sheet
                    .write_number_with_format(cur_c, 1, comp.technicians_count as f64, &cell_int)
                    .map_err(|e| format!("{e}"))?;
                sheet
                    .write_number_with_format(cur_c, 2, comp.orders_count as f64, &cell_int)
                    .map_err(|e| format!("{e}"))?;
                sheet
                    .write_number_with_format(
                        cur_c,
                        3,
                        (comp.orders_count as f64) / total_orders_f,
                        &cell_pct,
                    )
                    .map_err(|e| format!("{e}"))?;
                cur_c += 1;
            }
        }
        add_excel_table(
            sheet,
            "tbl_vis_empresas",
            comp_hdr,
            0,
            cur_c - 1,
            &[
                "Empresa / Proveedor",
                "Técnicos en Campo",
                "OTs Asignadas",
                "% Participación",
            ],
        )?;
        row = cur_c + 2;

        let _ = sheet.set_row_height(row, 20);
        for c in 0..=4u16 {
            sheet.write_blank(row, c, &section_title).map_err(|e| format!("{e}"))?;
        }
        write_safe_text(
            sheet,
            row,
            0,
            "2. Carga Asignada por Técnico y Empresa",
            &section_title,
        )?;
        row += 1;

        let tech_hdr = row;
        let _ = sheet.set_row_height(tech_hdr, 19);
        let mut cur_t = tech_hdr + 1;
        if data.technicians_summary.is_empty() {
            let _ = sheet.set_row_height(cur_t, 17);
            write_safe_text(sheet, cur_t, 0, "Sin técnicos asignados", &cell_placeholder)?;
            for c in 1..=4u16 {
                sheet.write_blank(cur_t, c, &cell_placeholder).map_err(|e| format!("{e}"))?;
            }
            cur_t += 1;
        } else {
            for tech in &data.technicians_summary {
                let _ = sheet.set_row_height(cur_t, 17);
                let types_str = tech_types
                    .get(&tech.technician_id)
                    .map(|set| set.iter().cloned().collect::<Vec<_>>().join(", "))
                    .unwrap_or_default();
                write_safe_text(sheet, cur_t, 0, &tech.contractor_name, &cell_text)?;
                write_safe_text(sheet, cur_t, 1, &tech.technician_name, &cell_text)?;
                write_safe_text(
                    sheet,
                    cur_t,
                    2,
                    tech.base_name.as_deref().unwrap_or("Sin base"),
                    &cell_text,
                )?;
                sheet
                    .write_number_with_format(cur_t, 3, tech.orders_count as f64, &cell_int)
                    .map_err(|e| format!("{e}"))?;
                write_safe_text(sheet, cur_t, 4, &types_str, &cell_text)?;
                cur_t += 1;
            }
        }
        add_excel_table(
            sheet,
            "tbl_vis_tecnicos",
            tech_hdr,
            0,
            cur_t - 1,
            &[
                "Empresa / Proveedor",
                "Técnico Asignado",
                "Base",
                "OTs Asignadas",
                "Tipos de Orden Asignados",
            ],
        )?;
        row = cur_t + 2;

        let _ = sheet.set_row_height(row, 20);
        for c in 0..=3u16 {
            sheet.write_blank(row, c, &section_title).map_err(|e| format!("{e}"))?;
        }
        write_safe_text(
            sheet,
            row,
            0,
            "3. Desglose por Tipo de Orden en Campo",
            &section_title,
        )?;
        row += 1;

        let type_hdr = row;
        let _ = sheet.set_row_height(type_hdr, 19);
        let mut cur_ot = type_hdr + 1;
        if data.order_types_summary.is_empty() {
            let _ = sheet.set_row_height(cur_ot, 17);
            write_safe_text(sheet, cur_ot, 0, "Sin tipos de orden", &cell_placeholder)?;
            for c in 1..=3u16 {
                sheet.write_blank(cur_ot, c, &cell_placeholder).map_err(|e| format!("{e}"))?;
            }
            cur_ot += 1;
        } else {
            for ot in &data.order_types_summary {
                let _ = sheet.set_row_height(cur_ot, 17);
                write_safe_text(sheet, cur_ot, 0, &ot.order_type, &cell_text)?;
                write_safe_text(
                    sheet,
                    cur_ot,
                    1,
                    ot.unified_type_name.as_deref().unwrap_or(&ot.order_type),
                    &cell_text,
                )?;
                sheet
                    .write_number_with_format(cur_ot, 2, ot.orders_count as f64, &cell_int)
                    .map_err(|e| format!("{e}"))?;
                sheet
                    .write_number_with_format(
                        cur_ot,
                        3,
                        (ot.orders_count as f64) / total_orders_f,
                        &cell_pct,
                    )
                    .map_err(|e| format!("{e}"))?;
                cur_ot += 1;
            }
        }
        add_excel_table(
            sheet,
            "tbl_vis_tipos",
            type_hdr,
            0,
            cur_ot - 1,
            &[
                "Tipo de Orden",
                "Tipo Unificado ORDEXA",
                "OTs Asignadas",
                "% Participación",
            ],
        )?;

        let _ = sheet.set_column_width(0, 24.0);
        let _ = sheet.set_column_width(1, 26.0);
        let _ = sheet.set_column_width(2, 16.0);
        let _ = sheet.set_column_width(3, 14.0);
        let _ = sheet.set_column_width(4, 34.0);
    }

    data.companies_summary = Vec::new();
    data.technicians_summary = Vec::new();
    data.order_types_summary = Vec::new();
    drop(tech_types);

    check_export_not_cancelled(cancel_flag)?;
    wb.save_to_buffer()
        .map_err(|e| format!("excel save_to_buffer: {e}"))
}

pub async fn export_field_visibility_excel(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<FieldVisibilityQueryParams>,
) -> Result<Response, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_field_visibility",
        "No tienes permiso para acceder al submódulo de Visibilidad en Campo.",
    )?;
    require_perm(
        &auth_user,
        "can_export_field_visibility",
        "La descarga de Visibilidad en Campo requiere autorización desde los niveles de Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;
    let _permit = acquire_export_permit(
        &FIELD_VIS_EXCEL_EXPORT_SEMAPHORE,
        Duration::from_secs(4),
        "Visibilidad en Campo",
    )
    .await?;
    let (mut cancel_guard, cancel_flag) = ExportCancelGuard::new();

    let data = load_field_visibility_dataset(
        pool.as_ref(),
        &auth_user,
        &params,
        FieldVisibilityLoadMode::ExcelExport {
            cancel_flag: &cancel_flag,
        },
    )
    .await?;
    let filters_label = describe_visibility_filters(&params);
    let tz_offset = params.tz_offset_minutes;
    let (_, date_slug) = format_generation_timestamp(data.generated_at, tz_offset);

    let cancel_blocking = cancel_flag.clone();
    let bytes = map_blocking_export_result(
        tokio::task::spawn_blocking(move || {
            render_field_visibility_workbook_owned(data, &filters_label, tz_offset, &cancel_blocking)
        })
        .await,
        "No fue posible generar el Excel de Visibilidad en Campo",
    )?;
    cancel_guard.mark_completed();

    let filename = format!("ordexa_visibilidad_campo_{date_slug}.xlsx");
    let content_disp = format!("attachment; filename=\"{filename}\"");

    let mut resp = Response::new(Body::from(bytes));
    *resp.status_mut() = StatusCode::OK;
    let headers = resp.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        ),
    );
    if let Ok(hv) = HeaderValue::from_str(&content_disp) {
        headers.insert(header::CONTENT_DISPOSITION, hv);
    }
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Extension, Json, extract::State};
    use calamine::{open_workbook_from_rs, Data, Reader, Xlsx};
    use chrono::NaiveDate;
    use std::io::Cursor;

    fn sample_user_with_export(
        rank: i32,
        has_view_override: Option<bool>,
        has_export_override: Option<bool>,
    ) -> AuthenticatedUser {
        let mut obj = serde_json::Map::new();
        if let Some(v) = has_view_override {
            obj.insert("can_view_field_visibility".to_string(), serde_json::Value::Bool(v));
        }
        if let Some(e) = has_export_override {
            obj.insert("can_export_field_visibility".to_string(), serde_json::Value::Bool(e));
        }
        let override_json = serde_json::Value::Object(obj);
        AuthenticatedUser {
            session_id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            username: "TESTVIS".to_string(),
            full_name: "Test Visibilidad".to_string(),
            role_id: Uuid::new_v4(),
            role_code: "SUPERVISOR_MCT".to_string(),
            role_name: "Supervisor".to_string(),
            department: "Operaciones".to_string(),
            hierarchy_rank: rank,
            can_view_security_module: false,
            can_manage_roles: false,
            can_manage_users: false,
            can_assign_bases: false,
            all_bases: true,
            allowed_base_ids: vec![],
            all_systems: true,
            allowed_system_ids: vec![],
            allowed_system_codes: vec![],
            must_change_password: false,
            permissions: crate::auth::normalized_permissions(rank, &override_json),
            resolved_flags: None,
        }
    }

    fn sample_user(rank: i32, has_perm_override: Option<bool>) -> AuthenticatedUser {
        sample_user_with_export(rank, has_perm_override, has_perm_override)
    }

    #[test]
    fn summarizes_and_renders_valid_sanitized_excel_workbook() {
        let t1 = Uuid::from_u128(1);
        let t2 = Uuid::from_u128(2);
        let c1 = Uuid::from_u128(10);
        let rows = vec![
            FieldVisibilityOrderRow {
                id: Uuid::from_u128(101),
                customer_code: "000123".to_string(),
                sequential: Some("T-900".to_string()),
                customer_name: Some("=CMD|'/C calc'!A0".to_string()),
                order_type: "INSTALACION GPON".to_string(),
                plan_name: Some("=PLAN_VIP 100M".to_string()),
                operation_category: Some("INSTALACION".to_string()),
                unified_type_name: Some("Instalación".to_string()),
                order_reason: Some("+URGENTE".to_string()),
                origin_notes: Some("Llamar antes".to_string()),
                base_id: None,
                base_code: Some("SN".to_string()),
                base_name: Some("Sede Norte".to_string()),
                colonia: Some("Col. Centro".to_string()),
                sector_name: Some("Sector 1".to_string()),
                address_detail: Some("Calle Principal #4".to_string()),
                source_system: Some("CRM".to_string()),
                jireh_official_status: Some("ASIGNADA".to_string()),
                jantrar_status_name: Some("ABIERTA".to_string()),
                jantrar_status_color: None,
                order_date: NaiveDate::from_ymd_opt(2026, 12, 15).unwrap(),
                scheduled_date: Some(NaiveDate::from_ymd_opt(2026, 12, 16).unwrap()),
                scheduled_technician_id: t1,
                scheduled_technician_name: "Carlos Méndez".to_string(),
                scheduled_technician_code: Some("1001".to_string()),
                contractor_id: Some(c1),
                contractor_name: "Contratista Alfa".to_string(),
                mct_status_code: Some("EN_RUTA".to_string()),
                mct_status_name: Some("En Ruta".to_string()),
                mct_status_color: None,
                priority_level: 1,
                days_elapsed: 1,
            },
            FieldVisibilityOrderRow {
                id: Uuid::from_u128(102),
                customer_code: "000456".to_string(),
                sequential: Some("T-901".to_string()),
                customer_name: Some("María López".to_string()),
                order_type: "SIN INTERNET".to_string(),
                plan_name: Some("Hogar 100 Mbps".to_string()),
                operation_category: Some("REPARACION".to_string()),
                unified_type_name: Some("Sin Internet".to_string()),
                order_reason: None,
                origin_notes: None,
                base_id: None,
                base_code: Some("SN".to_string()),
                base_name: Some("Sede Norte".to_string()),
                colonia: Some("Col. Jardines".to_string()),
                sector_name: Some("Sector 2".to_string()),
                address_detail: Some("Av. 2".to_string()),
                source_system: Some("CRM".to_string()),
                jireh_official_status: Some("ASIGNADA".to_string()),
                jantrar_status_name: Some("ABIERTA".to_string()),
                jantrar_status_color: None,
                order_date: NaiveDate::from_ymd_opt(2026, 12, 16).unwrap(),
                scheduled_date: Some(NaiveDate::from_ymd_opt(2026, 12, 16).unwrap()),
                scheduled_technician_id: t2,
                scheduled_technician_name: "Juan Pérez".to_string(),
                scheduled_technician_code: Some("1002".to_string()),
                contractor_id: None,
                contractor_name: "Empresa Propia".to_string(),
                mct_status_code: None,
                mct_status_name: None,
                mct_status_color: None,
                priority_level: 3,
                days_elapsed: 0,
            },
        ];

        let summary = summarize_field_visibility_rows(rows);
        assert_eq!(summary.total_orders, 2);
        assert_eq!(summary.total_technicians, 2);
        assert_eq!(summary.total_companies, 2);

        let xlsx_bytes = render_field_visibility_workbook(&summary, "Todas", Some(-360))
            .expect("workbook should build cleanly");
        let mut book: Xlsx<_> = open_workbook_from_rs(Cursor::new(xlsx_bytes))
            .expect("generated xlsx should parse");
        assert_eq!(
            book.sheet_names(),
            vec![
                "Asignaciones en Campo".to_string(),
                "Resumen Empresa-Técnico".to_string()
            ]
        );

        let range = book
            .worksheet_range("Asignaciones en Campo")
            .expect("sheet1 exists");
        assert_eq!(
            range.get_value((0, 0)),
            Some(&Data::String(
                "Visibilidad de asignaciones en campo".to_string()
            ))
        );
        match range.get_value((1, 0)) {
            Some(Data::String(s)) => {
                assert!(
                    s.starts_with("Generado: "),
                    "expected generation timestamp header, got {s}"
                );
                assert!(
                    !s.contains("Corte"),
                    "header must not use obsolete 'Corte' label, got {s}"
                );
            }
            other => panic!("expected generation label string, got {other:?}"),
        }

        assert_eq!(
            range.get_value((3, 13)),
            Some(&Data::String("Plan / Paquete".to_string()))
        );

        let cust_cell = range.get_value((4, 11));
        match cust_cell {
            Some(Data::String(s)) => assert!(
                s.starts_with("'="),
                "formula cell must be spreadsheet-sanitized, got {s}"
            ),
            other => panic!("expected sanitized string cell, got {other:?}"),
        }

        let plan_formula_cell = range.get_value((4, 13));
        match plan_formula_cell {
            Some(Data::String(s)) => assert!(
                s.starts_with("'="),
                "formula plan cell must be spreadsheet-sanitized, got {s}"
            ),
            other => panic!("expected sanitized plan string cell, got {other:?}"),
        }
        assert_eq!(
            range.get_value((5, 13)),
            Some(&Data::String("Hogar 100 Mbps".to_string()))
        );

        let obs_cell = range.get_value((4, 16));
        match obs_cell {
            Some(Data::String(s)) => assert!(
                s.starts_with("'+"),
                "formula obs cell must be spreadsheet-sanitized, got {s}"
            ),
            other => panic!("expected sanitized obs cell, got {other:?}"),
        }

        let (utc_label, _) = format_generation_timestamp(summary.generated_at, None);
        assert!(utc_label.ends_with("UTC"));
        let (local_label, _) = format_generation_timestamp(summary.generated_at, Some(-9999));
        assert!(!local_label.ends_with("UTC"));
    }

    #[tokio::test]
    async fn enforces_field_visibility_permission_and_isolation() {
        let Some(pool) = crate::db::try_connect_test_pool().await else {
            return;
        };
        crate::db::run_migrations(pool.as_ref())
            .await
            .expect("migrations ok");

        // 1. Vendedor sin permiso explícito -> 403 Forbidden
        let denied_user = sample_user(20, Some(false));
        let err = get_field_visibility(
            State(Some(pool.clone())),
            Extension(denied_user.clone()),
            Query(FieldVisibilityQueryParams::default()),
        )
        .await
        .expect_err("denied user must receive 403");
        assert_eq!(err.0, StatusCode::FORBIDDEN);

        let err_xlsx = export_field_visibility_excel(
            State(Some(pool.clone())),
            Extension(denied_user),
            Query(FieldVisibilityQueryParams::default()),
        )
        .await
        .expect_err("denied user export must receive 403");
        assert_eq!(err_xlsx.0, StatusCode::FORBIDDEN);

        // 2. Vendedor con permiso explícito -> 200 OK respetando alcance
        let allowed_vendor = sample_user(20, Some(true));
        let Json(resp) = get_field_visibility(
            State(Some(pool.clone())),
            Extension(allowed_vendor.clone()),
            Query(FieldVisibilityQueryParams::default()),
        )
        .await
        .expect("vendor with explicit permission succeeds");
        assert_eq!(resp.total_orders, resp.orders.len() as i64);

        let vendor_excel = export_field_visibility_excel(
            State(Some(pool.clone())),
            Extension(allowed_vendor),
            Query(FieldVisibilityQueryParams::default()),
        )
        .await
        .expect("vendor with explicit export permission succeeds");
        assert_eq!(vendor_excel.status(), StatusCode::OK);

        // 3. Supervisor con vista habilitada pero descarga revocada desde Gobernanza -> 200 en vista, 403 en Excel
        let view_only_sup = sample_user_with_export(50, Some(true), Some(false));
        let Json(_) = get_field_visibility(
            State(Some(pool.clone())),
            Extension(view_only_sup.clone()),
            Query(FieldVisibilityQueryParams::default()),
        )
        .await
        .expect("view-only user can inspect field visibility");

        let blocked_export = export_field_visibility_excel(
            State(Some(pool)),
            Extension(view_only_sup),
            Query(FieldVisibilityQueryParams::default()),
        )
        .await
        .expect_err("view-only user must receive 403 on field visibility export");
        assert_eq!(blocked_export.0, StatusCode::FORBIDDEN);
    }
}
