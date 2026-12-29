use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Extension, Json,
};
use chrono::{NaiveDate, Utc};
use sqlx::PgPool;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use uuid::Uuid;

use crate::auth::{require_any_perm, require_perm, AuthenticatedUser};

use crate::models::{
    MctAlertsQueryParams, MctAlertsResponse, MctReprogrammedAlertItem,
    OrderCategoriesQueryParams, OrderCategorySummary, OrderQueryParams,
    OrderVersionsLookupRequest, OrderVersionsLookupResponse, PaginatedOrders, WorkOrder,
};
use super::exclusions::fetch_outside_ense_alert_feed;
use super::scope::*;

pub async fn get_order_categories_summary(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<OrderCategoriesQueryParams>,
) -> Result<Json<Vec<OrderCategorySummary>>, (StatusCode, String)> {
    require_any_perm(
        &auth_user,
        &[
            "can_view_orders",
            "can_view_dashboard",
            "can_view_catalog_order_types",
            "can_view_catalogs_masters",
        ],
        "No tienes permiso para consultar el resumen de categorías de órdenes.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let bases_list: Vec<String> = params
        .bases
        .as_deref()
        .map(|s| s.split(',').map(|b| b.trim().to_string()).filter(|b| !b.is_empty()).collect())
        .unwrap_or_default();
    let base_mode = params.base_mode.as_deref().unwrap_or("include");
    let base_filter = params.base.as_deref().filter(|b| *b != "TODAS" && !b.is_empty());

    let mut cat_binds = crate::db::DynBindList::starting_at(1);
    let filter_base_clause = if !bases_list.is_empty() {
        let ph = cat_binds.push_text_vec(bases_list);
        if base_mode == "exclude" {
            format!("AND NOT (b.code = ANY({ph}::text[]) OR b.name = ANY({ph}::text[]))")
        } else {
            format!("AND (b.code = ANY({ph}::text[]) OR b.name = ANY({ph}::text[]))")
        }
    } else if let Some(b) = base_filter {
        let ph_eq = cat_binds.push_text(b.to_string());
        let ph_ilike = cat_binds.push_text(crate::db::escape_ilike_pattern(b));
        format!("AND (b.code = {ph_eq} OR b.name ILIKE {ph_ilike} ESCAPE '\\')")
    } else {
        String::new()
    };
    let base_clause = format!(
        "{} {} {}",
        filter_base_clause,
        auth_user.sql_base_scope_clause("wo.base_id"),
        auth_user.sql_system_scope_clause("wo.source_system")
    );

    let date_clause = crate::routes::filters::build_date_clause(
        &mut cat_binds,
        params.date_from.as_deref(),
        params.date_to.as_deref(),
        params.month.as_deref(),
    );

    let query_str = format!(
        r#"
        SELECT 
            COALESCE(NULLIF(TRIM(wo.resolved_category), ''), 'SIN_CATEGORIA') AS category,
            COUNT(*) AS total,
            COUNT(*) FILTER (
                WHERE wo.resolved_tab = 'ABIERTA' AND wo.scheduled_technician_id IS NOT NULL
            ) AS programadas,
            COUNT(*) FILTER (
                WHERE wo.resolved_tab = 'ABIERTA' AND wo.scheduled_technician_id IS NULL
            ) AS pendientes,
            COUNT(*) FILTER (
                WHERE wo.resolved_tab = 'EJECUTADA'
            ) AS finalizadas,
            COUNT(*) FILTER (
                WHERE wo.resolved_tab = 'ANULADA'
            ) AS anuladas
        FROM work_orders wo
        JOIN bases b ON b.id = wo.base_id
        WHERE NOT wo.is_excluded_from_ense
          {}
          {}
        GROUP BY COALESCE(NULLIF(TRIM(wo.resolved_category), ''), 'SIN_CATEGORIA')
        ORDER BY total DESC
        "#,
        base_clause,
        date_clause
    );

    let rows = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, OrderCategorySummary>(&query_str),
        cat_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("orders_categories_summary", e))?;

    Ok(Json(rows))
}

struct OrdersFilterContext<'a> {
    params: &'a OrderQueryParams,
    base_filter: Option<&'a str>,
    status_filter: Option<&'a str>,
    order_type_filter: Option<&'a str>,
    search_pattern: Option<String>,
    tab: &'a str,
    order_types_list: Vec<String>,
    order_type_mode: &'a str,
    bases_list: Vec<String>,
    base_mode: &'a str,
    company_mode: &'a str,
    company_uuids: Vec<Uuid>,
    technicians_list: Vec<String>,
    technician_mode: &'a str,
    has_unassigned: bool,
    has_origin_only: bool,
    filter_tech_uuids: Vec<Uuid>,
    sectors_list: Vec<String>,
    sector_mode: &'a str,
    mct_statuses_list: Vec<String>,
    mct_status_mode: &'a str,
    has_notes_clause: &'static str,
    notes_pattern: Option<String>,
    reason_pattern: Option<String>,
    plan_pattern: Option<String>,
    equip_pattern: Option<String>,
    source_system_items: Vec<String>,
    source_system_mode: &'static str,
    priorities_list: Vec<i32>,
    priority_mode: &'a str,
    admin_patterns: crate::db::AdminOriginPatterns,
    tech_audit_items: Vec<String>,
    tech_audit_mode: &'static str,
    has_tech_audit: bool,
    needs_t_for_audit: bool,
    has_technician_filter: bool,
    has_sector_filter: bool,
    has_mct_status_filter: bool,
    search_tech_ids: Vec<Uuid>,
    search_sector_ids: Vec<Uuid>,
    needs_b_join: bool,
    needs_jtc_join: bool,
    needs_sec_join: bool,
}

impl<'a> OrdersFilterContext<'a> {
    async fn parse(pool: &PgPool, params: &'a OrderQueryParams) -> Result<Self, (StatusCode, String)> {
        let base_filter = params.base.as_deref().map(str::trim).filter(|b| *b != "TODAS" && !b.is_empty());
        let status_filter = params.status.as_deref().map(str::trim).filter(|s| *s != "TODAS" && !s.is_empty());
        let order_type_filter = params.order_type.as_deref().map(str::trim).filter(|ot| *ot != "TODAS" && !ot.is_empty());
        let search_filter = params.search.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let search_pattern = search_filter.map(|s| format!("%{}%", crate::db::escape_ilike_pattern(s)));
        let tab = params.tab.as_deref().unwrap_or("pendientes");

        let order_types_list: Vec<String> = params
            .order_types
            .as_deref()
            .map(|s| s.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect())
            .unwrap_or_default();
        let order_type_mode = params.order_type_mode.as_deref().unwrap_or("include");

        let bases_list: Vec<String> = params
            .bases
            .as_deref()
            .map(|s| s.split(',').map(|b| b.trim().to_string()).filter(|b| !b.is_empty()).collect())
            .unwrap_or_default();
        let base_mode = params.base_mode.as_deref().unwrap_or("include");

        let company_mode = params.company_mode.as_deref().unwrap_or("include");
        let mut company_uuids: Vec<Uuid> = Vec::new();
        if let Some(raw_comp) = params.companies.as_deref() {
            for tok in raw_comp.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                let id = Uuid::parse_str(tok).map_err(|_| {
                    (StatusCode::BAD_REQUEST, "Identificador de contratista inválido.".to_string())
                })?;
                company_uuids.push(id);
            }
        } else if let Some(cid) = params.company_id {
            company_uuids.push(cid);
        }

        let technicians_list: Vec<String> = params
            .technicians
            .as_deref()
            .map(|s| s.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect())
            .unwrap_or_default();
        let technician_mode = params.technician_mode.as_deref().unwrap_or("include");
        let has_unassigned = technicians_list.iter().any(|t| t == "SIN_ASIGNAR" || t == "UNASSIGNED");
        let has_origin_only = technicians_list.iter().any(|t| t == "CON_ORIGEN_SIN_JANTRAR");
        let mut filter_tech_uuids: Vec<Uuid> = Vec::new();
        for tok in technicians_list
            .iter()
            .filter(|t| *t != "SIN_ASIGNAR" && *t != "UNASSIGNED" && *t != "CON_ORIGEN_SIN_JANTRAR")
        {
            let id = Uuid::parse_str(tok).map_err(|_| {
                (StatusCode::BAD_REQUEST, "Identificador de técnico inválido.".to_string())
            })?;
            filter_tech_uuids.push(id);
        }

        let sectors_list: Vec<String> = params
            .sectors
            .as_deref()
            .map(|s| s.split(',').map(|sec| sec.trim().to_string()).filter(|sec| !sec.is_empty()).collect())
            .unwrap_or_default();
        let sector_mode = params.sector_mode.as_deref().unwrap_or("include");

        let mct_statuses_list: Vec<String> = params
            .mct_statuses
            .as_deref()
            .map(|s| s.split(',').map(|st| st.trim().to_string()).filter(|st| !st.is_empty()).collect())
            .unwrap_or_default();
        let mct_status_mode = params.mct_status_mode.as_deref().unwrap_or("include");

        let has_notes_clause = match params.has_notes.as_deref() {
            Some("with") | Some("yes") => "AND wo.origin_notes IS NOT NULL AND TRIM(wo.origin_notes) != ''",
            Some("without") | Some("no") => "AND (wo.origin_notes IS NULL OR TRIM(wo.origin_notes) = '')",
            _ => "",
        };

        let notes_pattern = params.notes_search.as_deref().map(str::trim).filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", crate::db::escape_ilike_pattern(s)));
        let reason_pattern = params.order_reason.as_deref().map(str::trim).filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", crate::db::escape_ilike_pattern(s)));
        let plan_pattern = params.plan_name.as_deref().map(str::trim).filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", crate::db::escape_ilike_pattern(s)));
        let equip_pattern = params.equipment_search.as_deref().map(str::trim).filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", crate::db::escape_ilike_pattern(s)));

        let source_system_items: Vec<String> = crate::routes::filters::parse_csv_items(
            params.source_systems.as_deref(),
            params.source_system.as_deref(),
            &["TODOS", "ALL"],
        )
        .into_iter()
        .map(|s| s.to_uppercase())
        .collect();
        let source_system_mode = crate::routes::filters::normalize_filter_mode(params.source_system_mode.as_deref());

        let priorities_list: Vec<i32> = params
            .priorities
            .as_deref()
            .map(|s| {
                s.split(',')
                    .filter_map(|p| p.trim().parse::<i32>().ok())
                    .filter(|p| (1..=4).contains(p))
                    .collect()
            })
            .unwrap_or_default();
        let priority_mode = params.priority_mode.as_deref().unwrap_or("include");

        let admin_fut = crate::db::load_admin_origin_patterns(pool);
        let search_fut = async {
            if let Some(ref pat) = search_pattern {
                let (t_res, s_res) = tokio::join!(
                    sqlx::query_scalar::<_, Uuid>(
                        "SELECT id FROM technicians WHERE full_name ILIKE $1 ESCAPE '\\'",
                    )
                    .bind(pat)
                    .fetch_all(pool),
                    sqlx::query_scalar::<_, Uuid>(
                        "SELECT id FROM sectors WHERE name ILIKE $1 ESCAPE '\\'",
                    )
                    .bind(pat)
                    .fetch_all(pool),
                );
                (t_res.unwrap_or_default(), s_res.unwrap_or_default())
            } else {
                (Vec::new(), Vec::new())
            }
        };
        let (admin_res, (search_tech_ids, search_sector_ids)) =
            tokio::join!(admin_fut, search_fut);
        let admin_patterns = admin_res?;

        let tech_audit_items = crate::routes::filters::parse_csv_items(
            params.tech_audits.as_deref(),
            params.tech_audit.as_deref(),
            &["ALL", "TODOS"],
        );
        let tech_audit_mode =
            crate::routes::filters::normalize_filter_mode(params.tech_audit_mode.as_deref());
        let has_tech_audit = tech_audit_items.iter().any(|item| matches!(
            item.trim().to_ascii_lowercase().as_str(),
            "mismatch" | "discrepancia" | "confirmed_mismatch" | "match" | "admin_origin" | "unlinked" | "no_origin_tech"
        ));
        let needs_t_for_audit = tech_audit_items.iter().any(|item| matches!(
            item.trim().to_ascii_lowercase().as_str(),
            "mismatch" | "discrepancia" | "confirmed_mismatch" | "match" | "unlinked" | "no_origin_tech"
        ));

        let has_technician_filter = !technicians_list.is_empty() || params.technician_id.is_some();
        let has_sector_filter = !sectors_list.is_empty() || params.sector_id.is_some() || params.sector.is_some();
        let has_mct_status_filter = !mct_statuses_list.is_empty() || status_filter.is_some();

        let needs_b_join = !bases_list.is_empty() || base_filter.is_some();
        let needs_jtc_join = !company_uuids.is_empty();
        let needs_sec_join = !sectors_list.is_empty() || params.sector.as_deref().is_some_and(|s| s != "UNLINKED");

        Ok(Self {
            params,
            base_filter,
            status_filter,
            order_type_filter,
            search_pattern,
            tab,
            order_types_list,
            order_type_mode,
            bases_list,
            base_mode,
            company_mode,
            company_uuids,
            technicians_list,
            technician_mode,
            has_unassigned,
            has_origin_only,
            filter_tech_uuids,
            sectors_list,
            sector_mode,
            mct_statuses_list,
            mct_status_mode,
            has_notes_clause,
            notes_pattern,
            reason_pattern,
            plan_pattern,
            equip_pattern,
            source_system_items,
            source_system_mode,
            priorities_list,
            priority_mode,
            admin_patterns,
            tech_audit_items,
            tech_audit_mode,
            has_tech_audit,
            needs_t_for_audit,
            has_technician_filter,
            has_sector_filter,
            has_mct_status_filter,
            search_tech_ids,
            search_sector_ids,
            needs_b_join,
            needs_jtc_join,
            needs_sec_join,
        })
    }

    fn build_tech_audit_sql(&self, binds: &mut crate::db::DynBindList) -> String {
        if !self.has_tech_audit {
            return String::new();
        }
        let is_scheduled_tab = matches!(self.tab, "programadas" | "con_tecnico");
        let needs_admin_pred = self.tech_audit_items.iter().any(|item| {
            matches!(
                item.trim().to_ascii_lowercase().as_str(),
                "confirmed_mismatch" | "match" | "admin_origin" | "unlinked" | "no_origin_tech"
            ) || (is_scheduled_tab
                && matches!(
                    item.trim().to_ascii_lowercase().as_str(),
                    "mismatch" | "discrepancia"
                ))
        });
        let admin_pred = if needs_admin_pred {
            crate::db::build_admin_origin_predicate_sql(
                &self.admin_patterns,
                binds,
                "wo.jireh_official_tech",
            )
        } else {
            "FALSE".to_string()
        };
        let tcs = build_tech_completion_status_sql(&admin_pred, false);
        let parts: Vec<String> = self
            .tech_audit_items
            .iter()
            .filter_map(|item| match item.trim().to_ascii_lowercase().as_str() {
                "mismatch" | "discrepancia" => {
                    if is_scheduled_tab {
                        Some(format!("({})", build_scheduled_tech_mismatch_filter_sql(&admin_pred)))
                    } else {
                        Some(format!("({})", TECH_MISMATCH_FILTER_SQL))
                    }
                }
                "confirmed_mismatch" => Some(format!("({}) = 'MISMATCH'", tcs)),
                "match" => Some(format!("({}) = 'MATCH'", tcs)),
                "admin_origin" => Some(format!("(wo.resolved_tab = 'EJECUTADA' AND ({}))", admin_pred)),
                "unlinked" => Some(format!("({}) = 'UNLINKED'", tcs)),
                "no_origin_tech" => Some(format!("({}) = 'NO_ORIGIN_TECH'", tcs)),
                _ => None,
            })
            .collect();
        if parts.is_empty() {
            String::new()
        } else {
            let combined = parts.join(" OR ");
            if self.tech_audit_mode == "exclude" {
                format!("AND NOT ({})", combined)
            } else {
                format!("AND ({})", combined)
            }
        }
    }

    fn build_shared_sql(
        &self,
        auth_user: &AuthenticatedUser,
        binds: &mut crate::db::DynBindList,
        search_ph: &str,
        include_row_filters: bool,
    ) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.search_pattern.is_some() {
            let mut extra_or = String::new();
            if !self.search_tech_ids.is_empty() {
                let ph = binds.push_uuid_vec(self.search_tech_ids.clone());
                extra_or.push_str(&format!(" OR wo.scheduled_technician_id = ANY({ph}::uuid[])"));
            }
            if !self.search_sector_ids.is_empty() {
                let ph = binds.push_uuid_vec(self.search_sector_ids.clone());
                extra_or.push_str(&format!(" OR wo.resolved_sector_id = ANY({ph}::uuid[])"));
            }
            parts.push(format!("AND (wo.search_text ILIKE {search_ph} ESCAPE '\\'{extra_or})"));
        } else {
            parts.push(format!("AND ({search_ph}::text IS NULL OR TRUE)"));
        }

        if !self.bases_list.is_empty() {
            let ph = binds.push_text_vec(self.bases_list.clone());
            if self.base_mode == "exclude" {
                parts.push(format!("AND NOT (b.code = ANY({ph}::text[]) OR b.name = ANY({ph}::text[]))"));
            } else {
                parts.push(format!("AND (b.code = ANY({ph}::text[]) OR b.name = ANY({ph}::text[]))"));
            }
        } else if let Some(b) = self.base_filter {
            let ph_eq = binds.push_text(b.to_string());
            let ph_il = binds.push_text(crate::db::escape_ilike_pattern(b));
            parts.push(format!("AND (b.code = {ph_eq} OR b.name ILIKE {ph_il} ESCAPE '\\')"));
        }
        parts.push(auth_user.sql_base_scope_clause("wo.base_id"));
        parts.push(auth_user.sql_system_scope_clause("wo.source_system"));

        if !self.order_types_list.is_empty() {
            let ph = binds.push_text_vec(self.order_types_list.clone());
            if self.order_type_mode == "exclude" {
                parts.push(format!("AND NOT (wo.order_type = ANY({ph}::text[]))"));
            } else {
                parts.push(format!("AND (wo.order_type = ANY({ph}::text[]))"));
            }
        } else if let Some(ot) = self.order_type_filter {
            let ph = binds.push_text(ot.to_string());
            parts.push(format!("AND wo.order_type = {ph}"));
        }

        if !self.company_uuids.is_empty() {
            let ph = binds.push_uuid_vec(self.company_uuids.clone());
            if self.params.companies.is_some() && self.company_mode == "exclude" {
                parts.push(format!("AND NOT (t.contractor_id = ANY({ph}::uuid[]) OR jtc.id = ANY({ph}::uuid[]))"));
            } else {
                parts.push(format!("AND (t.contractor_id = ANY({ph}::uuid[]) OR jtc.id = ANY({ph}::uuid[]))"));
            }
        }

        if include_row_filters {
            let strict_ordexa_tech_filter = matches!(self.tab, "programadas" | "con_tecnico");
            if !self.technicians_list.is_empty() {
                if self.technician_mode == "exclude" {
                    if self.has_unassigned {
                        parts.push("AND wo.scheduled_technician_id IS NOT NULL".to_string());
                    }
                    if self.has_origin_only {
                        let admin_pred = crate::db::build_admin_origin_predicate_sql(
                            &self.admin_patterns,
                            binds,
                            "wo.jireh_official_tech",
                        );
                        parts.push(format!("AND NOT (wo.scheduled_technician_id IS NULL AND NULLIF(TRIM(wo.jireh_official_tech), '') IS NOT NULL AND NOT ({}))", admin_pred));
                    }
                    if !self.filter_tech_uuids.is_empty() {
                        let ph = binds.push_uuid_vec(self.filter_tech_uuids.clone());
                        if strict_ordexa_tech_filter {
                            parts.push(format!("AND (wo.scheduled_technician_id IS NULL OR NOT (wo.scheduled_technician_id = ANY({ph}::uuid[])))"));
                        } else {
                            parts.push(format!("AND ((wo.scheduled_technician_id IS NULL OR NOT (wo.scheduled_technician_id = ANY({ph}::uuid[]))) AND (wo.resolved_jireh_tech_id IS NULL OR NOT (wo.resolved_jireh_tech_id = ANY({ph}::uuid[]))))"));
                        }
                    }
                } else {
                    let mut or_parts: Vec<String> = Vec::new();
                    if self.has_unassigned {
                        or_parts.push("wo.scheduled_technician_id IS NULL".to_string());
                    }
                    if self.has_origin_only {
                        let admin_pred = crate::db::build_admin_origin_predicate_sql(
                            &self.admin_patterns,
                            binds,
                            "wo.jireh_official_tech",
                        );
                        or_parts.push(format!("(wo.scheduled_technician_id IS NULL AND NULLIF(TRIM(wo.jireh_official_tech), '') IS NOT NULL AND NOT ({}))", admin_pred));
                    }
                    if !self.filter_tech_uuids.is_empty() {
                        let ph = binds.push_uuid_vec(self.filter_tech_uuids.clone());
                        if strict_ordexa_tech_filter {
                            or_parts.push(format!("wo.scheduled_technician_id = ANY({ph}::uuid[])"));
                        } else {
                            or_parts.push(format!("(wo.scheduled_technician_id = ANY({ph}::uuid[]) OR wo.resolved_jireh_tech_id = ANY({ph}::uuid[]))"));
                        }
                    }
                    if !or_parts.is_empty() {
                        parts.push(format!("AND ({})", or_parts.join(" OR ")));
                    }
                }
            } else if let Some(tid) = self.params.technician_id {
                let ph = binds.push_uuid(tid);
                if strict_ordexa_tech_filter {
                    parts.push(format!("AND wo.scheduled_technician_id = {ph}"));
                } else {
                    parts.push(format!("AND (wo.scheduled_technician_id = {ph} OR wo.resolved_jireh_tech_id = {ph})"));
                }
            }

            if !self.sectors_list.is_empty() {
                let has_unlinked = self.sectors_list.iter().any(|s| s == "UNLINKED");
                let sec_names: Vec<String> = self.sectors_list.iter().filter(|s| *s != "UNLINKED").cloned().collect();
                if self.sector_mode == "exclude" {
                    if has_unlinked {
                        parts.push("AND (wo.resolved_sector_id IS NOT NULL OR (wo.sectorization IS NOT NULL AND TRIM(wo.sectorization) != ''))".to_string());
                    }
                    if !sec_names.is_empty() {
                        let ph = binds.push_text_vec(sec_names);
                        parts.push(format!("AND NOT (sec.name = ANY({ph}::text[]) OR wo.sectorization = ANY({ph}::text[]))"));
                    }
                } else if has_unlinked && !sec_names.is_empty() {
                    let ph = binds.push_text_vec(sec_names);
                    parts.push(format!("AND ((wo.resolved_sector_id IS NULL AND (wo.sectorization IS NULL OR TRIM(wo.sectorization) = '')) OR sec.name = ANY({ph}::text[]) OR wo.sectorization = ANY({ph}::text[]))"));
                } else if has_unlinked {
                    parts.push("AND (wo.resolved_sector_id IS NULL AND (wo.sectorization IS NULL OR TRIM(wo.sectorization) = ''))".to_string());
                } else if !sec_names.is_empty() {
                    let ph = binds.push_text_vec(sec_names);
                    parts.push(format!("AND (sec.name = ANY({ph}::text[]) OR wo.sectorization = ANY({ph}::text[]))"));
                }
            } else if let Some(sector_id) = self.params.sector_id {
                let ph = binds.push_uuid(sector_id);
                parts.push(format!("AND wo.resolved_sector_id = {ph}"));
            } else if let Some(ref sec) = self.params.sector {
                if sec == "UNLINKED" {
                    parts.push("AND (wo.resolved_sector_id IS NULL AND (wo.sectorization IS NULL OR TRIM(wo.sectorization) = ''))".to_string());
                } else {
                    let ph = binds.push_text(sec.clone());
                    parts.push(format!("AND (sec.name = {ph} OR wo.sectorization = {ph})"));
                }
            }

            if !self.mct_statuses_list.is_empty() {
                let ph = binds.push_text_vec(self.mct_statuses_list.clone());
                if self.mct_status_mode == "exclude" {
                    parts.push(format!("AND NOT (COALESCE(ms.code, '') = ANY({ph}::text[]))"));
                } else {
                    parts.push(format!("AND COALESCE(ms.code, '') = ANY({ph}::text[])"));
                }
            } else if let Some(st) = self.status_filter {
                let ph = binds.push_text(st.to_string());
                parts.push(format!("AND COALESCE(ms.code, '') = {ph}"));
            }
        }

        if !self.has_notes_clause.is_empty() {
            parts.push(self.has_notes_clause.to_string());
        }
        if let Some(ref pat) = self.notes_pattern {
            let ph = binds.push_text(pat.clone());
            parts.push(format!("AND wo.origin_notes ILIKE {ph} ESCAPE '\\'"));
        }
        if let Some(ref pat) = self.reason_pattern {
            let ph = binds.push_text(pat.clone());
            parts.push(format!("AND wo.order_reason ILIKE {ph} ESCAPE '\\'"));
        }
        if let Some(ref pat) = self.plan_pattern {
            let ph = binds.push_text(pat.clone());
            parts.push(format!("AND wo.plan_name ILIKE {ph} ESCAPE '\\'"));
        }
        if let Some(ref pat) = self.equip_pattern {
            let ph = binds.push_text(pat.clone());
            parts.push(format!("AND (wo.equipment_details ILIKE {ph} ESCAPE '\\' OR wo.nap ILIKE {ph} ESCAPE '\\' OR wo.poste ILIKE {ph} ESCAPE '\\' OR wo.address_detail ILIKE {ph} ESCAPE '\\')"));
        }
        if !self.source_system_items.is_empty() {
            let ph = binds.push_text_vec(self.source_system_items.clone());
            if self.source_system_mode == "exclude" {
                parts.push(format!("AND NOT (UPPER(TRIM(COALESCE(wo.source_system, ''))) = ANY({ph}::text[]))"));
            } else {
                parts.push(format!("AND UPPER(TRIM(COALESCE(wo.source_system, ''))) = ANY({ph}::text[])"));
            }
        }
        if !self.priorities_list.is_empty() {
            let ph = binds.push_i32_vec(self.priorities_list.clone());
            if self.priority_mode == "exclude" {
                parts.push(format!("AND NOT (wo.priority_level = ANY({ph}::int4[]))"));
            } else {
                parts.push(format!("AND wo.priority_level = ANY({ph}::int4[])"));
            }
        }
        let date_clause = crate::routes::filters::build_date_clause(
            binds,
            self.params.date_from.as_deref(),
            self.params.date_to.as_deref(),
            self.params.month.as_deref(),
        );
        if !date_clause.is_empty() {
            parts.push(date_clause);
        }
        parts.join(" ")
    }

    fn tab_joins(&self) -> String {
        format!(
            "{}{}{}",
            if self.needs_b_join { " LEFT JOIN bases b ON b.id = wo.base_id" } else { "" },
            " LEFT JOIN technicians t ON t.id = wo.scheduled_technician_id",
            if self.needs_jtc_join {
                " LEFT JOIN technicians jt ON jt.id = wo.resolved_jireh_tech_id LEFT JOIN contractors jtc ON jtc.id = jt.contractor_id"
            } else {
                ""
            }
        )
    }

    fn build_row_joins(&self, include_ms: bool) -> String {
        let needs_t_in_where = self.needs_jtc_join || self.needs_t_for_audit;
        let mut s = String::new();
        if self.needs_b_join {
            s.push_str(" LEFT JOIN bases b ON b.id = wo.base_id");
        }
        if include_ms {
            s.push_str(" LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id");
        }
        if needs_t_in_where {
            s.push_str(" LEFT JOIN technicians t ON t.id = wo.scheduled_technician_id");
        }
        if self.needs_jtc_join {
            s.push_str(" LEFT JOIN technicians jt ON jt.id = wo.resolved_jireh_tech_id LEFT JOIN contractors jtc ON jtc.id = jt.contractor_id");
        }
        if self.needs_sec_join {
            s.push_str(" LEFT JOIN sectors sec ON sec.id = wo.resolved_sector_id");
        }
        s
    }
}

fn build_antiquity_clause(
    params: &OrderQueryParams,
    days_expr: &str,
    green_max: i32,
    yellow_max: i32,
    red_min: i32,
) -> String {
    let antiquities_list: Vec<String> = params
        .antiquities
        .as_deref()
        .map(|s| s.split(',').map(|a| a.trim().to_lowercase()).filter(|a| !a.is_empty()).collect())
        .unwrap_or_default();
    let antiquity_mode = params.antiquity_mode.as_deref().unwrap_or("include");

    if !antiquities_list.is_empty() {
        let mut conditions: Vec<String> = Vec::new();
        for item in &antiquities_list {
            match item.as_str() {
                "criticas" => conditions.push(format!("(COALESCE({}, 0) >= {} AND COALESCE(ms.code, '') <> 'REPROGRAMADA')", days_expr, red_min)),
                "atencion" => conditions.push(format!("(COALESCE({}, 0) BETWEEN {} AND {} AND COALESCE(ms.code, '') <> 'REPROGRAMADA')", days_expr, green_max + 1, yellow_max)),
                "al_dia" => conditions.push(format!("(COALESCE({}, 0) <= {} AND COALESCE(ms.code, '') <> 'REPROGRAMADA')", days_expr, green_max)),
                "reprogramadas" => conditions.push("COALESCE(ms.code, '') = 'REPROGRAMADA'".to_string()),
                _ => {}
            }
        }
        if conditions.is_empty() {
            String::new()
        } else {
            let combined = conditions.join(" OR ");
            if antiquity_mode == "exclude" {
                format!("AND NOT ({})", combined)
            } else {
                format!("AND ({})", combined)
            }
        }
    } else {
        match params.antiquity.as_deref() {
            Some("criticas") => format!("AND COALESCE({}, 0) >= {} AND COALESCE(ms.code, '') <> 'REPROGRAMADA'", days_expr, red_min),
            Some("atencion") => format!("AND COALESCE({}, 0) BETWEEN {} AND {} AND COALESCE(ms.code, '') <> 'REPROGRAMADA'", days_expr, green_max + 1, yellow_max),
            Some("al_dia") => format!("AND COALESCE({}, 0) <= {} AND COALESCE(ms.code, '') <> 'REPROGRAMADA'", days_expr, green_max),
            Some("reprogramadas") => "AND COALESCE(ms.code, '') = 'REPROGRAMADA'".to_string(),
            _ => String::new(),
        }
    }
}

fn resolve_orders_sort_clauses(sort_by: Option<&str>, tab: &str, days_expr: &str) -> (String, String) {
    match sort_by {
        Some("antiquity_desc") => (
            format!("ORDER BY {} DESC, wo.order_date ASC, COALESCE(wo.origin_registered_at, wo.created_at) ASC, wo.sequential ASC", days_expr),
            "ORDER BY wo.computed_days_elapsed DESC, wo.order_date ASC, COALESCE(wo.origin_registered_at, wo.created_at) ASC, wo.sequential ASC".to_string(),
        ),
        Some("antiquity_asc") => (
            format!("ORDER BY {} ASC, wo.order_date ASC, COALESCE(wo.origin_registered_at, wo.created_at) ASC, wo.sequential ASC", days_expr),
            "ORDER BY wo.computed_days_elapsed ASC, wo.order_date ASC, COALESCE(wo.origin_registered_at, wo.created_at) ASC, wo.sequential ASC".to_string(),
        ),
        Some("date_desc") => {
            let clause = "ORDER BY wo.order_date DESC, COALESCE(wo.origin_registered_at, wo.created_at) DESC, wo.sequential DESC".to_string();
            (clause.clone(), clause)
        }
        Some("date_asc") => {
            let clause = "ORDER BY wo.order_date ASC, COALESCE(wo.origin_registered_at, wo.created_at) ASC, wo.sequential ASC".to_string();
            (clause.clone(), clause)
        }
        Some("priority_asc") => {
            let clause = "ORDER BY wo.priority_level ASC, wo.order_date ASC, COALESCE(wo.origin_registered_at, wo.created_at) ASC, wo.sequential ASC".to_string();
            (clause.clone(), clause)
        }
        Some("priority_desc") => {
            let clause = "ORDER BY wo.priority_level DESC, wo.order_date ASC, COALESCE(wo.origin_registered_at, wo.created_at) ASC, wo.sequential ASC".to_string();
            (clause.clone(), clause)
        }
        _ => {
            let clause = if tab == "finalizadas" || tab == "anuladas" {
                "ORDER BY COALESCE(wo.jireh_completed_at, wo.updated_at) DESC, wo.order_date DESC, wo.sequential DESC".to_string()
            } else {
                "ORDER BY wo.order_date ASC, COALESCE(wo.origin_registered_at, wo.created_at) ASC, wo.sequential ASC".to_string()
            };
            (clause.clone(), clause)
        }
    }
}

async fn fetch_unlinked_branch_warnings(
    pool: &PgPool,
    all_bases: bool,
    sys_scope: &str,
) -> (i64, i64, Vec<String>) {
    if !all_bases {
        return (0, 0, Vec::new());
    }
    let q = format!(
        r#"
        SELECT
            CONCAT(COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH'), ': ', UPPER(TRIM(wo.jireh_sucursal))) AS branch_label,
            COUNT(*)::bigint AS orders_count
        FROM work_orders wo
        WHERE wo.base_id IS NULL AND NOT wo.is_excluded_from_ense {}
        GROUP BY 1
        ORDER BY 1 ASC
        "#,
        sys_scope
    );
    let rows: Vec<(String, i64)> = sqlx::query_as(&q)
        .fetch_all(pool)
        .await
        .unwrap_or_default();

    let unlinked_orders_count: i64 = rows.iter().map(|(_, cnt)| *cnt).sum();
    let unlinked_bases_count = rows.len() as i64;
    let unlinked_names: Vec<String> = rows.into_iter().take(5).map(|(label, _)| label).collect();
    (unlinked_bases_count, unlinked_orders_count, unlinked_names)
}

async fn fetch_unlinked_status_warnings(
    pool: &PgPool,
    auth_user: &AuthenticatedUser,
    sys_scope: &str,
) -> (i64, Vec<String>) {
    let distinct_status_query = if auth_user.all_bases && auth_user.all_systems {
        r#"
        WITH RECURSIVE distinct_sys AS (
            (
                SELECT COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS') AS sys
                FROM work_orders wo
                WHERE NOT wo.is_excluded_from_ense
                ORDER BY 1 ASC
                LIMIT 1
            )
            UNION ALL
            SELECT next_s.sys
            FROM distinct_sys d
            CROSS JOIN LATERAL (
                SELECT COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS') AS sys
                FROM work_orders wo
                WHERE NOT wo.is_excluded_from_ense
                  AND COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS') > d.sys
                ORDER BY 1 ASC
                LIMIT 1
            ) next_s
        ),
        distinct_st AS (
            (
                SELECT ds.sys, wo_st.st
                FROM distinct_sys ds
                CROSS JOIN LATERAL (
                    SELECT UPPER(TRIM(wo.jireh_official_status)) AS st
                    FROM work_orders wo
                    WHERE NOT wo.is_excluded_from_ense
                      AND COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS') = ds.sys
                      AND UPPER(TRIM(wo.jireh_official_status)) IS NOT NULL
                    ORDER BY 1 ASC
                    LIMIT 1
                ) wo_st
            )
            UNION ALL
            SELECT d.sys, next_st.st
            FROM distinct_st d
            CROSS JOIN LATERAL (
                SELECT UPPER(TRIM(wo.jireh_official_status)) AS st
                FROM work_orders wo
                WHERE NOT wo.is_excluded_from_ense
                  AND COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS') = d.sys
                  AND UPPER(TRIM(wo.jireh_official_status)) > d.st
                ORDER BY 1 ASC
                LIMIT 1
            ) next_st
        ),
        null_st AS (
            SELECT ds.sys, NULL::text AS st
            FROM distinct_sys ds
            WHERE EXISTS (
                SELECT 1
                FROM work_orders wo
                WHERE NOT wo.is_excluded_from_ense
                  AND COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS') = ds.sys
                  AND UPPER(TRIM(wo.jireh_official_status)) IS NULL
            )
        )
        SELECT sys, st FROM distinct_st
        UNION ALL
        SELECT sys, st FROM null_st
        ORDER BY sys ASC, st ASC NULLS LAST
        "#
        .to_string()
    } else {
        format!(
            r#"
            SELECT
                COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS') AS sys,
                UPPER(TRIM(wo.jireh_official_status)) AS st
            FROM work_orders wo
            WHERE NOT wo.is_excluded_from_ense {} {}
            GROUP BY
                COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS'),
                UPPER(TRIM(wo.jireh_official_status))
            ORDER BY 1 ASC, 2 ASC NULLS LAST
            "#,
            auth_user.sql_base_scope_clause("wo.base_id"),
            sys_scope
        )
    };
    let distinct_sys_statuses: Vec<(String, Option<String>)> = sqlx::query_as(&distinct_status_query)
        .fetch_all(pool)
        .await
        .unwrap_or_default();

    let mapped_statuses: Vec<(String, String)> = sqlx::query_as(
        r#"
        SELECT UPPER(TRIM(source_system)), UPPER(TRIM(external_status_name))
        FROM external_status_mappings
        WHERE jantrar_status_id IS NOT NULL
        "#,
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    let mapped_status_set: HashSet<(String, String)> = mapped_statuses.into_iter().collect();

    let unlinked_status_labels: Vec<String> = distinct_sys_statuses
        .into_iter()
        .filter(|(sys, st)| {
            let norm_st = st.as_deref().unwrap_or("");
            !mapped_status_set.contains(&(sys.to_uppercase(), norm_st.to_string()))
        })
        .map(|(sys, st)| format!("{}: {}", sys, st.as_deref().unwrap_or("")))
        .collect();
    let unlinked_statuses_count = unlinked_status_labels.len() as i64;
    let unlinked_status_names: Vec<String> = unlinked_status_labels.into_iter().take(5).collect();
    (unlinked_statuses_count, unlinked_status_names)
}

pub async fn list_orders(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<OrderQueryParams>,
) -> Result<Json<PaginatedOrders>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_orders",
        "Tu nivel de acceso no incluye el módulo Control de Órdenes.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let page = params.page.unwrap_or(1).max(1);
    let limit = params.limit.unwrap_or(25).clamp(1, 500);
    let offset = page.saturating_sub(1).saturating_mul(limit);

    let ctx = OrdersFilterContext::parse(pool.as_ref(), &params).await?;

    // 1. Conteo de órdenes por pestañas operativas (para badges en tiempo real)
    #[derive(sqlx::FromRow)]
    struct TabCounts {
        cnt_pendientes: i64,
        cnt_programadas: i64,
        cnt_finalizadas: i64,
        cnt_anuladas: i64,
        cnt_todas: i64,
        cnt_fuera_ense: i64,
        cnt_tech_mismatch: i64,
        cnt_scheduled_tech_mismatch: i64,
    }

    let tab_joins = ctx.tab_joins();
    let mut tab_binds = crate::db::DynBindList::starting_at(2);
    let tab_shared_where = ctx.build_shared_sql(&auth_user, &mut tab_binds, "$1", false);
    let admin_pred_tab = crate::db::build_admin_origin_predicate_sql(
        &ctx.admin_patterns,
        &mut tab_binds,
        "wo.jireh_official_tech",
    );
    let scheduled_tech_mismatch_filter = build_scheduled_tech_mismatch_filter_sql(&admin_pred_tab);
    let tab_counts_query = format!(
        r#"
        SELECT 
            COUNT(*) FILTER (
                WHERE NOT wo.is_excluded_from_ense
                  AND wo.resolved_tab = 'ABIERTA'
                  AND wo.scheduled_technician_id IS NULL
            ) AS cnt_pendientes,
            COUNT(*) FILTER (
                WHERE NOT wo.is_excluded_from_ense
                  AND wo.resolved_tab = 'ABIERTA'
                  AND wo.scheduled_technician_id IS NOT NULL
            ) AS cnt_programadas,
            COUNT(*) FILTER (
                WHERE NOT wo.is_excluded_from_ense
                  AND wo.resolved_tab = 'EJECUTADA'
            ) AS cnt_finalizadas,
            COUNT(*) FILTER (
                WHERE NOT wo.is_excluded_from_ense
                  AND wo.resolved_tab = 'ANULADA'
            ) AS cnt_anuladas,
            COUNT(*) FILTER (
                WHERE NOT wo.is_excluded_from_ense
            ) AS cnt_todas,
            COUNT(*) FILTER (
                WHERE wo.is_excluded_from_ense
            ) AS cnt_fuera_ense,
            COUNT(*) FILTER (
                WHERE {tech_mismatch_filter}
            ) AS cnt_tech_mismatch,
            COUNT(*) FILTER (
                WHERE {scheduled_tech_mismatch_filter}
            ) AS cnt_scheduled_tech_mismatch
        FROM work_orders wo{tab_joins}
        WHERE TRUE
          {tab_shared_where}
        "#,
        tech_mismatch_filter = TECH_MISMATCH_FILTER_SQL,
        scheduled_tech_mismatch_filter = scheduled_tech_mismatch_filter,
        tab_joins = tab_joins,
        tab_shared_where = tab_shared_where
    );

    let tab_counts_fut = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, TabCounts>(&tab_counts_query).bind(&ctx.search_pattern),
        tab_binds.values(),
    )
    .fetch_one(pool.as_ref());

    let sla_settings_fut = sqlx::query_as::<_, crate::models::SlaThresholdSettings>(
        "SELECT id, green_max_days, yellow_max_days, red_min_days, enabled_tabs, created_at, updated_at FROM sla_threshold_settings LIMIT 1",
    )
    .fetch_optional(pool.as_ref());

    let (tab_counts_res, sla_settings_res) = tokio::join!(tab_counts_fut, sla_settings_fut);
    let tab_counts = tab_counts_res.unwrap_or(TabCounts {
        cnt_pendientes: 0,
        cnt_programadas: 0,
        cnt_finalizadas: 0,
        cnt_anuladas: 0,
        cnt_todas: 0,
        cnt_fuera_ense: 0,
        cnt_tech_mismatch: 0,
        cnt_scheduled_tech_mismatch: 0,
    });

    let tab_clause = match ctx.tab {
        "fuera_ense" => "AND wo.is_excluded_from_ense",
        "programadas" | "con_tecnico" => "AND NOT wo.is_excluded_from_ense AND wo.resolved_tab = 'ABIERTA' AND wo.scheduled_technician_id IS NOT NULL",
        "finalizadas" | "ejecutadas" => "AND NOT wo.is_excluded_from_ense AND wo.resolved_tab = 'EJECUTADA'",
        "anuladas" => "AND NOT wo.is_excluded_from_ense AND wo.resolved_tab = 'ANULADA'",
        "todas" => "AND NOT wo.is_excluded_from_ense",
        _ => "AND NOT wo.is_excluded_from_ense AND wo.resolved_tab = 'ABIERTA' AND wo.scheduled_technician_id IS NULL",
    };

    let sla_settings = sla_settings_res.unwrap_or(None);

    let green_max = sla_settings.as_ref().map(|s| s.green_max_days).unwrap_or(1);
    let yellow_max = sla_settings.as_ref().map(|s| s.yellow_max_days).unwrap_or(3);
    let red_min = sla_settings.as_ref().map(|s| s.red_min_days).unwrap_or(4);

    let days_expr = r#"(CASE 
        WHEN wo.resolved_tab IN ('EJECUTADA', 'ANULADA') OR ms.code = 'CERRADA_CONFIRMADA' THEN
            CASE 
                WHEN ms.code = 'REPROGRAMADA' AND wo.scheduled_date IS NOT NULL THEN
                    GREATEST(0, (COALESCE(wo.jireh_completed_at::date, wo.updated_at::date, CURRENT_DATE) - wo.scheduled_date))
                ELSE
                    GREATEST(0, (COALESCE(wo.jireh_completed_at::date, wo.updated_at::date, CURRENT_DATE) - wo.order_date))
            END
        WHEN ms.code = 'REPROGRAMADA' AND wo.scheduled_date IS NOT NULL THEN
            (CURRENT_DATE - wo.scheduled_date)
        ELSE
            GREATEST(0, (CURRENT_DATE - wo.order_date))
    END)"#;

    let antiquity_clause = build_antiquity_clause(&params, days_expr, green_max, yellow_max, red_min);

    let can_reuse_tab_count = params.scheduled_date.is_none()
        && !ctx.has_technician_filter
        && !ctx.has_sector_filter
        && !ctx.has_mct_status_filter
        && antiquity_clause.is_empty()
        && !ctx.has_tech_audit;

    let needs_ms_in_where = ctx.has_mct_status_filter || !antiquity_clause.is_empty();
    let sched_date_clause = if params.scheduled_date.is_some() {
        "wo.scheduled_date = $1"
    } else {
        "($1::date IS NULL OR TRUE)"
    };

    let count_plan = if can_reuse_tab_count {
        Err(match ctx.tab {
            "fuera_ense" => tab_counts.cnt_fuera_ense,
            "programadas" | "con_tecnico" => tab_counts.cnt_programadas,
            "finalizadas" | "ejecutadas" => tab_counts.cnt_finalizadas,
            "anuladas" => tab_counts.cnt_anuladas,
            "todas" => tab_counts.cnt_todas,
            _ => tab_counts.cnt_pendientes,
        })
    } else {
        let mut count_binds = crate::db::DynBindList::starting_at(3);
        let count_shared_sql = ctx.build_shared_sql(&auth_user, &mut count_binds, "$2", true);
        let count_tech_audit_clause = ctx.build_tech_audit_sql(&mut count_binds);
        let count_joins = ctx.build_row_joins(needs_ms_in_where);
        let count_query_str = format!(
            r#"
            SELECT COUNT(*)
            FROM work_orders wo{count_joins}
            WHERE {sched_date_clause}
              {count_shared_sql}
              {antiquity_clause}
              {tab_clause}
              {count_tech_audit_clause}
            "#,
            count_joins = count_joins,
            sched_date_clause = sched_date_clause,
            count_shared_sql = count_shared_sql,
            antiquity_clause = antiquity_clause,
            tab_clause = tab_clause,
            count_tech_audit_clause = count_tech_audit_clause
        );
        Ok((count_query_str, count_binds))
    };

    let (order_by_clause, outer_order_by_clause) =
        resolve_orders_sort_clauses(params.sort_by.as_deref(), ctx.tab, days_expr);

    let needs_ms_in_sort = matches!(params.sort_by.as_deref(), Some("antiquity_desc" | "antiquity_asc"));
    let needs_ms_in_cte = needs_ms_in_where || needs_ms_in_sort;
    let cte_joins = ctx.build_row_joins(needs_ms_in_cte);
    let cte_days_col = if needs_ms_in_sort {
        format!(", ({})::int AS computed_days_elapsed", days_expr)
    } else {
        String::new()
    };
    let outer_days_col = if needs_ms_in_sort {
        "wo.computed_days_elapsed".to_string()
    } else {
        format!("({})::int", days_expr)
    };

    let mut orders_binds = crate::db::DynBindList::starting_at(5);
    let orders_shared_sql = ctx.build_shared_sql(&auth_user, &mut orders_binds, "$2", true);
    let orders_tech_audit_clause = ctx.build_tech_audit_sql(&mut orders_binds);
    let admin_pred_select = crate::db::build_admin_origin_predicate_sql(
        &ctx.admin_patterns,
        &mut orders_binds,
        "wo.jireh_official_tech",
    );
    let orders_tcs_sql = build_tech_completion_status_sql(&admin_pred_select, false);
    let orders_query_str = format!(
        r#"
        WITH paged_orders AS (
            SELECT wo.*{cte_days_col}
            FROM work_orders wo{cte_joins}
            WHERE {sched_date_clause}
              {orders_shared_sql}
              {antiquity_clause}
              {tab_clause}
              {orders_tech_audit_clause}
            {order_by_clause}
            LIMIT $3 OFFSET $4
        )
        SELECT 
            wo.id,
            wo.internal_number,
            wo.customer_code,
            wo.sequential,
            wo.customer_name,
            wo.phone_primary,
            wo.phone_secondary,
            wo.identification,
            wo.equipment_details,
            wo.nap,
            wo.poste,
            wo.order_reason,
            wo.origin_notes,
            wo.base_id,
            b.name AS base_name,
            b.code AS base_code,
            wo.sector,
            wo.colonia,
            COALESCE(sec.name, wo.sectorization) AS sectorization,
            wo.address_detail,
            wo.order_type,
            wo.plan_name,
            wo.origin_registered_at,
            wo.origin_visit_date,
            wo.jireh_completed_at,
            wo.jireh_official_status,
            wo.jireh_official_tech,
            wo.scheduled_date,
            wo.scheduled_technician_id,
            t.full_name AS scheduled_technician_name,
            t.code AS scheduled_technician_code,
            jt.id AS jireh_mapped_technician_id,
            jt.full_name AS jireh_mapped_technician_name,
            jtc.name AS jireh_mapped_contractor_name,
            wo.mct_status_id,
            ms.name AS mct_status_name,
            ms.code AS mct_status_code,
            ms.color_hex AS mct_status_color,
            wo.priority_level,
            wo.is_excluded_from_ense,
            wo.exclusion_reason,
            wo.excluded_at,
            wo.source_system,
            wo.counts_toward_quota,
            wo.quota_exempt_reason,
            wo.warranty_audit_status,
            wo.warranty_audit_notes,
            wo.warranty_audited_at,
            oer.id AS pending_outside_ense_request_id,
            oer.request_reason AS pending_outside_ense_reason,
            oeru.full_name AS pending_outside_ense_by_name,
            oer.created_at AS pending_outside_ense_at,
            wo.version,
            ({admin_pred_select}) AS is_admin_origin_tech,
            ({orders_tcs_sql}) AS tech_completion_status,
            wo.resolved_tab AS operational_category,
            jos.name AS jantrar_status_name,
            jos.color_hex AS jantrar_status_color,
            {outer_days_col} AS days_elapsed,
            wo.created_at,
            wo.updated_at
        FROM paged_orders wo
        LEFT JOIN external_status_mappings esm 
             ON UPPER(TRIM(esm.source_system)) = UPPER(TRIM(COALESCE(wo.source_system, 'JIREH_SPS')))
            AND UPPER(TRIM(esm.external_status_name)) = UPPER(TRIM(wo.jireh_official_status))
        LEFT JOIN jantrar_order_statuses jos ON jos.id = esm.jantrar_status_id
        LEFT JOIN bases b ON b.id = wo.base_id
        LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
        LEFT JOIN technicians t ON t.id = wo.scheduled_technician_id
        LEFT JOIN technicians jt ON jt.id = wo.resolved_jireh_tech_id
        LEFT JOIN contractors jtc ON jtc.id = jt.contractor_id
        LEFT JOIN sectors sec ON sec.id = wo.resolved_sector_id
        LEFT JOIN outside_ense_requests oer ON oer.work_order_id = wo.id AND oer.status = 'PENDING'
        LEFT JOIN users oeru ON oeru.id = oer.requested_by_user_id
        {outer_order_by_clause}
        "#,
        cte_days_col = cte_days_col,
        cte_joins = cte_joins,
        sched_date_clause = sched_date_clause,
        orders_shared_sql = orders_shared_sql,
        antiquity_clause = antiquity_clause,
        tab_clause = tab_clause,
        orders_tech_audit_clause = orders_tech_audit_clause,
        admin_pred_select = admin_pred_select,
        orders_tcs_sql = orders_tcs_sql,
        outer_days_col = outer_days_col,
        order_by_clause = order_by_clause,
        outer_order_by_clause = outer_order_by_clause
    );

    let count_fut = async {
        match &count_plan {
            Err(cached) => Ok(*cached),
            Ok((count_query_str, count_binds)) => crate::db::apply_dyn_binds_scalar(
                sqlx::query_scalar::<_, i64>(count_query_str)
                    .bind(params.scheduled_date)
                    .bind(&ctx.search_pattern),
                count_binds.values(),
            )
            .fetch_one(pool.as_ref())
            .await
            .map_err(|e| crate::errors::db_err("orders_list_count", e)),
        }
    };

    let orders_fut = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, WorkOrder>(&orders_query_str)
            .bind(params.scheduled_date)
            .bind(&ctx.search_pattern)
            .bind(limit)
            .bind(offset),
        orders_binds.values(),
    )
    .fetch_all(pool.as_ref());

    let sys_scope = auth_user.sql_system_scope_clause("wo.source_system");
    let excluded_query_str = format!(
        "SELECT id, version FROM work_orders WHERE is_excluded_from_ense = TRUE {} {} ORDER BY id ASC",
        auth_user.sql_base_scope_clause("base_id"),
        auth_user.sql_system_scope_clause("source_system")
    );

    let (count_res, orders_res, unlinked_info, (unlinked_statuses_count, unlinked_status_names), excluded_res) =
        tokio::join!(
            count_fut,
            orders_fut,
            fetch_unlinked_branch_warnings(pool.as_ref(), auth_user.all_bases, &sys_scope),
            fetch_unlinked_status_warnings(pool.as_ref(), &auth_user, &sys_scope),
            sqlx::query_as::<_, (Uuid, i32)>(&excluded_query_str).fetch_all(pool.as_ref()),
        );

    let count_query = count_res?;
    let orders = orders_res.map_err(|e| crate::errors::db_err("orders_list_fetch", e))?;
    let excluded_scope_pairs =
        excluded_res.map_err(|e| crate::errors::db_err("orders_list_excluded_snapshot", e))?;
    let excluded_scope_count = excluded_scope_pairs.len() as i64;
    let excluded_snapshot_hash = compute_excluded_snapshot_hash(&excluded_scope_pairs);

    Ok(Json(PaginatedOrders {
        total: count_query,
        page,
        limit,
        orders,
        count_pendientes: tab_counts.cnt_pendientes,
        count_programadas: tab_counts.cnt_programadas,
        count_finalizadas: tab_counts.cnt_finalizadas,
        count_anuladas: tab_counts.cnt_anuladas,
        count_todas: tab_counts.cnt_todas,
        count_fuera_ense: tab_counts.cnt_fuera_ense,
        count_tech_mismatch: tab_counts.cnt_tech_mismatch,
        count_scheduled_tech_mismatch: tab_counts.cnt_scheduled_tech_mismatch,
        unlinked_bases_count: unlinked_info.0,
        unlinked_orders_count: unlinked_info.1,
        unlinked_base_names: unlinked_info.2,
        unlinked_statuses_count,
        unlinked_status_names,
        excluded_scope_count,
        excluded_snapshot_hash,
    }))
}

pub(super) async fn fetch_work_order_by_id(
    pool: &PgPool,
    order_id: Uuid,
) -> Result<Option<WorkOrder>, (StatusCode, String)> {
    let admin_patterns = crate::db::load_admin_origin_patterns(pool).await?;
    let mut dyn_binds = crate::db::DynBindList::starting_at(2);
    let admin_pred = crate::db::build_admin_origin_predicate_sql(
        &admin_patterns,
        &mut dyn_binds,
        "wo.jireh_official_tech",
    );
    let tech_completion_status_sql = build_tech_completion_status_sql(&admin_pred, true);
    let sql = format!(
        r#"
        SELECT 
            wo.id, wo.internal_number, wo.customer_code, wo.sequential, wo.customer_name,
            wo.phone_primary, wo.phone_secondary, wo.identification, wo.equipment_details,
            wo.nap, wo.poste, wo.order_reason, wo.origin_notes,
            wo.base_id, b.name AS base_name, b.code AS base_code, wo.sector, wo.colonia,
            COALESCE(sec.name, wo.sectorization) AS sectorization,
            wo.address_detail, wo.order_type, wo.plan_name, wo.origin_registered_at,
            wo.origin_visit_date, wo.jireh_completed_at, wo.jireh_official_status,
            wo.jireh_official_tech, wo.scheduled_date, wo.scheduled_technician_id,
            t.full_name AS scheduled_technician_name, t.code AS scheduled_technician_code,
            jt.id AS jireh_mapped_technician_id,
            jt.full_name AS jireh_mapped_technician_name,
            jtc.name AS jireh_mapped_contractor_name,
            wo.mct_status_id, ms.name AS mct_status_name, ms.code AS mct_status_code,
            ms.color_hex AS mct_status_color, wo.priority_level,
            wo.is_excluded_from_ense, wo.exclusion_reason, wo.excluded_at,
            wo.source_system,
            wo.counts_toward_quota,
            wo.quota_exempt_reason,
            wo.warranty_audit_status,
            wo.warranty_audit_notes,
            wo.warranty_audited_at,
            oer.id AS pending_outside_ense_request_id,
            oer.request_reason AS pending_outside_ense_reason,
            oeru.full_name AS pending_outside_ense_by_name,
            oer.created_at AS pending_outside_ense_at,
            wo.version,
            ({admin_pred}) AS is_admin_origin_tech,
            ({tech_completion_status_sql}) AS tech_completion_status,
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
            END)::int AS days_elapsed,
            wo.created_at, wo.updated_at
        FROM work_orders wo
        LEFT JOIN bases b ON b.id = wo.base_id
        LEFT JOIN jireh_base_mappings jbm ON jbm.base_id = b.id
             AND UPPER(TRIM(COALESCE(NULLIF(TRIM(jbm.source_system), ''), 'JIREH_SPS'))) = UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS')))
             AND jbm.jireh_branch_name = UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.jireh_sucursal), ''), b.name)))
        LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
        LEFT JOIN technicians t ON t.id = wo.scheduled_technician_id
        LEFT JOIN jireh_technician_mappings jtm ON jtm.jireh_tech_name = wo.jireh_official_tech
        LEFT JOIN technicians jt ON jt.id = jtm.technician_id
        LEFT JOIN contractors jtc ON jtc.id = jt.contractor_id
        LEFT JOIN jireh_colonia_sectors jcs ON UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(wo.colonia))
        LEFT JOIN sectors sec ON sec.id = jcs.sector_id
        LEFT JOIN outside_ense_requests oer ON oer.work_order_id = wo.id AND oer.status = 'PENDING'
        LEFT JOIN users oeru ON oeru.id = oer.requested_by_user_id
        WHERE wo.id = $1
        "#,
        admin_pred = admin_pred,
        tech_completion_status_sql = tech_completion_status_sql
    );
    crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, WorkOrder>(&sql).bind(order_id),
        dyn_binds.values(),
    )
    .fetch_optional(pool)
    .await
    .map_err(|e| crate::errors::db_err("get_order_by_id", e))
}

pub async fn get_order_by_id(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(order_id): Path<Uuid>,
) -> Result<Json<WorkOrder>, (StatusCode, String)> {
    require_any_perm(
        &auth_user,
        &[
            "can_view_orders",
            "can_view_technicians_monitor",
            "can_view_field_visibility",
            "can_view_dashboard",
            "can_view_dashboard_recurrence",
            "can_view_dashboard_warranties",
            "can_view_coverage_map",
            "can_view_import",
            "can_move_out_of_ense",
            "can_view_activity_logs",
        ],
        "No tienes permiso para consultar el detalle de órdenes de trabajo.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    ensure_orders_in_user_scope(pool.as_ref(), &auth_user, &[order_id]).await?;

    let ord = fetch_work_order_by_id(pool.as_ref(), order_id)
        .await?
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Orden no encontrada".to_string()))?;

    Ok(Json(ord))
}

pub async fn lookup_order_versions(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<OrderVersionsLookupRequest>,
) -> Result<Json<OrderVersionsLookupResponse>, (StatusCode, String)> {
    require_any_perm(
        &auth_user,
        &[
            "can_view_orders",
            "can_view_dashboard_warranties",
            "can_move_out_of_ense",
            "can_delete_orders",
            "can_view_import",
        ],
        "No tienes permiso para consultar versiones de órdenes.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    if payload.order_ids.is_empty() {
        return Ok(Json(OrderVersionsLookupResponse {
            versions: HashMap::new(),
        }));
    }
    if payload.order_ids.len() > 1000 {
        return Err((
            StatusCode::BAD_REQUEST,
            "No puedes consultar más de 1000 versiones de órdenes por solicitud.".to_string(),
        ));
    }

    let mut unique_ids = Vec::with_capacity(payload.order_ids.len());
    let mut seen = HashSet::with_capacity(payload.order_ids.len());
    for id in payload.order_ids {
        if seen.insert(id) {
            unique_ids.push(id);
        }
    }

    ensure_orders_in_user_scope(pool.as_ref(), &auth_user, &unique_ids).await?;

    let query_str = format!(
        "SELECT id, version FROM work_orders WHERE id = ANY($1) {} {}",
        auth_user.sql_base_scope_clause("base_id"),
        auth_user.sql_system_scope_clause("source_system")
    );
    let rows = sqlx::query_as::<_, (Uuid, i32)>(&query_str)
        .bind(&unique_ids)
        .fetch_all(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("lookup_order_versions", e))?;

    Ok(Json(OrderVersionsLookupResponse {
        versions: rows.into_iter().collect(),
    }))
}

pub async fn get_mct_alerts(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<MctAlertsQueryParams>,
) -> Result<Json<MctAlertsResponse>, (StatusCode, String)> {
    require_any_perm(
        &auth_user,
        &[
            "can_view_orders",
            "can_view_import",
            "can_move_out_of_ense",
            "can_view_checklists",
        ],
        "No tienes permiso para consultar notificaciones y alertas.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let ref_date: NaiveDate = if let Some(d) = params.reference_date {
        d
    } else {
        sqlx::query_scalar::<_, NaiveDate>("SELECT (NOW() AT TIME ZONE 'America/Tegucigalpa')::date")
            .fetch_one(pool.as_ref())
            .await
            .unwrap_or_else(|_| Utc::now().date_naive())
    };
    let tomorrow_date = ref_date + chrono::Duration::days(1);

    let red_min: i32 = sqlx::query_scalar::<_, i32>(
        "SELECT red_min_days FROM sla_threshold_settings ORDER BY created_at ASC LIMIT 1",
    )
    .fetch_optional(pool.as_ref())
    .await
    .unwrap_or(None)
    .unwrap_or(4);

    let bases_list: Vec<String> = params
        .bases
        .as_deref()
        .map(|s| s.split(',').map(|b| b.trim().to_string()).filter(|b| !b.is_empty()).collect())
        .unwrap_or_default();
    let base_mode = params.base_mode.as_deref().unwrap_or("include");
    let filter_base_clause = if !bases_list.is_empty() {
        if base_mode == "exclude" {
            "AND NOT (b.code = ANY($3::text[]) OR b.name = ANY($3::text[]))"
        } else {
            "AND (b.code = ANY($3::text[]) OR b.name = ANY($3::text[]))"
        }
    } else {
        "AND ($3::text[] IS NOT NULL OR TRUE)"
    };
    let base_clause = format!(
        "{} {} {}",
        filter_base_clause,
        auth_user.sql_base_scope_clause("wo.base_id"),
        auth_user.sql_system_scope_clause("wo.source_system")
    );

    // Resumen general discreto de órdenes abiertas que superan el umbral rojo de SLA (sin listar ni sonar)
    let sla_sql = format!(
        r#"
        SELECT COUNT(*)
        FROM work_orders wo
        LEFT JOIN bases b ON b.id = wo.base_id
        LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
        WHERE NOT wo.is_excluded_from_ense
          AND wo.resolved_tab = 'ABIERTA'
          AND COALESCE(ms.code, '') <> 'REPROGRAMADA'
          AND GREATEST(0, ($1 - wo.order_date)) >= $2
          {}
        "#,
        base_clause
    );
    let can_view_orders = auth_user.has_perm("can_view_orders");
    let critical_sla_count = if can_view_orders {
        sqlx::query_scalar::<_, i64>(&sla_sql)
            .bind(ref_date)
            .bind(red_min)
            .bind(&bases_list)
            .fetch_one(pool.as_ref())
            .await
            .unwrap_or(0)
    } else {
        0
    };

    // Órdenes reprogramadas (Opción B + Extra: hoy/atrasadas y preventivas para mañana)
    let alerts_sql = format!(
        r#"
        SELECT
            wo.id,
            wo.customer_code,
            wo.sequential,
            wo.customer_name,
            wo.colonia,
            COALESCE(b.name, 'Sin Base') AS base_name,
            wo.order_type,
            wo.scheduled_date,
            wo.scheduled_technician_id,
            t.full_name AS scheduled_technician_name,
            ms.code AS mct_status_code,
            ms.name AS mct_status_name,
            ms.color_hex AS mct_status_color,
            wo.priority_level,
            last_log.notes AS last_reschedule_note,
            CASE
                WHEN wo.scheduled_date <= $1 THEN 'DUE_OR_OVERDUE'
                ELSE 'PREVENTIVE_TOMORROW'
            END AS alert_kind
        FROM work_orders wo
        LEFT JOIN bases b ON b.id = wo.base_id
        LEFT JOIN technicians t ON t.id = wo.scheduled_technician_id
        LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
        LEFT JOIN LATERAL (
            SELECT notes
            FROM work_order_logs l
            WHERE l.work_order_id = wo.id
              AND (l.title ILIKE '%Reprogramación%' OR l.action_type = 'CAMBIO_SITUACION')
            ORDER BY l.created_at DESC
            LIMIT 1
        ) last_log ON true
        WHERE NOT wo.is_excluded_from_ense
          AND wo.resolved_tab = 'ABIERTA'
          AND wo.scheduled_date IS NOT NULL
          AND wo.scheduled_date <= $2
          AND (
              ms.code = 'REPROGRAMADA'
              OR (
                  wo.scheduled_technician_id IS NULL
                  AND EXISTS (
                      SELECT 1 FROM work_order_logs rl
                      WHERE rl.work_order_id = wo.id
                        AND rl.title = 'Reprogramación de Fecha'
                  )
              )
          )
          {}
        ORDER BY wo.scheduled_date ASC, wo.priority_level ASC, wo.order_date ASC
        LIMIT 200
        "#,
        base_clause
    );

    let items = if can_view_orders {
        sqlx::query_as::<_, MctReprogrammedAlertItem>(&alerts_sql)
            .bind(ref_date)
            .bind(tomorrow_date)
            .bind(&bases_list)
            .fetch_all(pool.as_ref())
            .await
            .map_err(|e| crate::errors::db_err("mct_alerts_query", e))?
    } else {
        Vec::new()
    };

    let mut due_or_overdue_today = Vec::new();
    let mut preventive_tomorrow = Vec::new();
    for item in items {
        if item.alert_kind == "DUE_OR_OVERDUE" {
            due_or_overdue_today.push(item);
        } else {
            preventive_tomorrow.push(item);
        }
    }

    let (
        pending_outside_ense_count,
        pending_outside_ense_requests,
        unseen_outside_ense_decisions_count,
        my_outside_ense_decisions,
    ) = fetch_outside_ense_alert_feed(pool.as_ref(), &auth_user).await;

    let (
        pending_checklist_reopen_count,
        pending_checklist_reopen_requests,
        unseen_checklist_reopen_decisions_count,
        my_checklist_reopen_decisions,
    ) = crate::routes::checklists::fetch_checklist_reopen_alert_feed(pool.as_ref(), &auth_user).await;

    Ok(Json(MctAlertsResponse {
        reference_date: ref_date,
        tomorrow_date,
        due_or_overdue_today,
        preventive_tomorrow,
        critical_sla_count,
        critical_sla_min_days: red_min,
        pending_outside_ense_count,
        pending_outside_ense_requests,
        unseen_outside_ense_decisions_count,
        my_outside_ense_decisions,
        pending_checklist_reopen_count,
        pending_checklist_reopen_requests,
        unseen_checklist_reopen_decisions_count,
        my_checklist_reopen_decisions,
    }))
}
