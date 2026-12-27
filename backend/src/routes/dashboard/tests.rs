use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::Json,
    Extension,
};
use chrono::{NaiveDate, Utc};
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;
use crate::auth::AuthenticatedUser;
use crate::models::{
    DashboardCustomerRecurrenceQueryParams, DashboardCustomerRecurrenceResponse,
    RecurrenceCategoryOption, RecurrenceCustomerGroup, RecurrenceOrderBrief,
    RecurrenceTransitionPair, RecurrenceTransitionSummary, WarrantyActorImpact,
    WarrantyAuditCustomerCase, WarrantyAuditDashboardPayload, WarrantyAuditOrderItem,
    WarrantyAuditSummary, WarrantyPolicySettings, WarrantyPolicySummary,
    WarrantySchemeRule,
};
use super::*;
use crate::routes::filters::*;
use super::recurrence::{BoundedTopK, RecurrenceCatRow};

#[derive(sqlx::FromRow, Clone)]
struct RecurrenceRawOrderRow {
    id: Uuid,
    customer_code: String,
    customer_name: Option<String>,
    sequential: Option<String>,
    order_type: String,
    resolved_category: String,
    resolved_tab: String,
    status_label: String,
    source_system: Option<String>,
    base_name: String,
    sector_name: Option<String>,
    colonia: Option<String>,
    effective_start_date: NaiveDate,
    effective_end_date: NaiveDate,
    origin_registered_at: Option<chrono::DateTime<Utc>>,
    jireh_completed_at: Option<chrono::DateTime<Utc>>,
    tech_name: Option<String>,
    tech_norm_key: Option<String>,
    contractor_name: Option<String>,
    notes_summary: Option<String>,
    counts_toward_quota: bool,
    warranty_audit_status: String,
    warranty_audit_notes: Option<String>,
    warranty_audited_at: Option<chrono::DateTime<Utc>>,
    is_catalog_warranty: bool,
    version: i32,
}


#[derive(sqlx::FromRow, Clone)]
struct WarrantyActorAggRow {
    contractor_id: Option<Uuid>,
    contractor_name: String,
    tech_id: Option<Uuid>,
    tech_name: String,
    total_active_orders: i64,
    regular_orders: i64,
    rejected_warranties_added: i64,
    confirmed_warranties: i64,
    pending_catalog_warranties: i64,
    hidden_warranties_deducted: i64,
}

#[derive(Clone)]
struct WarrantyMatchInfo {
    prev_idx: usize,
    gap_days: i64,
    prev_cat_label: String,
    anchor_mode: String,
    rule_label: Option<String>,
    rule_max_days: Option<i64>,
    is_rule_suspect: bool,
    is_early_addition: bool,
}


type SeqPrevTuple = (usize, i64, String, String, String, bool);


#[derive(Default)]
struct RecurrenceFilterOptions<'a> {
    period_start: Option<NaiveDate>,
    period_end: Option<NaiveDate>,
    include_canceled: bool,
    from_cat_filter: Option<&'a str>,
    from_mode_filter: Option<&'a str>,
    to_cat_filter: Option<&'a str>,
    to_mode_filter: Option<&'a str>,
    max_days_filter: Option<i64>,
    early_addition_only: bool,
    early_addition_days: i64,
    search_filter: Option<&'a str>,
    limit: usize,
}


fn build_customer_recurrence_analytics(
    rows: Vec<RecurrenceRawOrderRow>,
    actor_rows: &[WarrantyActorAggRow],
    cat_meta: &HashMap<String, (String, String)>,
    warranty_policy: &WarrantyPolicySettings,
    warranty_rules: &[WarrantySchemeRule],
    opts: RecurrenceFilterOptions<'_>,
) -> DashboardCustomerRecurrenceResponse {
    let RecurrenceFilterOptions {
        period_start,
        period_end,
        include_canceled,
        from_cat_filter,
        from_mode_filter,
        to_cat_filter,
        to_mode_filter,
        max_days_filter,
        early_addition_only,
        early_addition_days,
        search_filter,
        limit,
    } = opts;
    const EARLY_WINDOW_DAYS: i64 = 2;

    let resolve_meta = |code: &str| -> (String, String) {
        let key = code.trim().to_uppercase();
        if let Some((n, c)) = cat_meta.get(&key) {
            (n.clone(), c.clone())
        } else {
            default_category_meta(&key)
        }
    };

    let mut active_rules: Vec<&WarrantySchemeRule> =
        warranty_rules.iter().filter(|r| r.is_active).collect();
    active_rules.sort_by(|a, b| {
        a.priority_order
            .cmp(&b.priority_order)
            .then_with(|| a.from_category_code.cmp(&b.from_category_code))
            .then_with(|| a.to_category_code.cmp(&b.to_category_code))
    });

    let global_warranty_days = (warranty_policy.default_warranty_days as i64).clamp(1, 365);
    let max_window_days = active_rules
        .iter()
        .map(|r| r.custom_max_days.unwrap_or(warranty_policy.default_warranty_days) as i64)
        .fold(global_warranty_days, |acc, v| acc.max(v))
        .clamp(1, 365);

    let mut cat_counts: HashMap<String, i64> = HashMap::new();
    let mut by_customer: HashMap<String, Vec<RecurrenceRawOrderRow>> = HashMap::new();
    for r in rows {
        let norm_code = r.customer_code.trim().to_uppercase();
        if norm_code.is_empty() {
            continue;
        }
        by_customer.entry(norm_code).or_default().push(r);
    }

    struct SummaryAcc {
        total_cases: i64,
        early_cases: i64,
        sum_days: i64,
        min_days: i64,
        max_days: i64,
    }
    let mut summary_map: HashMap<(String, String), SummaryAcc> = HashMap::new();
    let mut all_transitions: Vec<RecurrenceTransitionPair> = Vec::new();
    let mut customers_out: Vec<RecurrenceCustomerGroup> = Vec::new();
    let mut warranty_customer_cases: Vec<WarrantyAuditCustomerCase> = Vec::new();
    let mut total_multi_orders: i64 = 0;

    let from_list = parse_csv_items(from_cat_filter, None, &["ALL", "TODAS", "TODOS"]);
    let from_mode = normalize_filter_mode(from_mode_filter);
    let to_list = parse_csv_items(to_cat_filter, None, &["ALL", "TODAS", "TODOS"]);
    let to_mode = normalize_filter_mode(to_mode_filter);
    let norm_search = search_filter
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());

    let mut early_addition_cases_count: i64 = 0;
    let mut early_transitions_count: i64 = 0;

    let mut audit_items_map: HashMap<Uuid, WarrantyAuditOrderItem> = HashMap::new();
    let mut tech_suspects_map: HashMap<String, i64> = HashMap::new();
    let mut contractor_suspects_map: HashMap<String, i64> = HashMap::new();

    for (_norm_code, cust_rows) in by_customer {
        let cust_code = cust_rows[0].customer_code.clone();
        let cust_name = cust_rows
            .iter()
            .find_map(|r| r.customer_name.clone().filter(|n| !n.trim().is_empty()))
            .unwrap_or_else(|| "Sin nombre".to_string());
        let cust_base_name = cust_rows
            .last()
            .map(|r| r.base_name.clone())
            .unwrap_or_else(|| "Sin base".to_string());

        let row_anchor_prev_date = |prev: &RecurrenceRawOrderRow| -> NaiveDate {
            if warranty_policy.use_execution_date_anchor {
                prev.effective_end_date
            } else {
                prev.effective_start_date
            }
        };
        let row_anchor_mode = |prev: &RecurrenceRawOrderRow| -> String {
            if warranty_policy.use_execution_date_anchor
                && (prev.jireh_completed_at.is_some() || prev.resolved_tab == "EJECUTADA")
            {
                "POST_CIERRE".to_string()
            } else {
                "DESDE_REGISTRO".to_string()
            }
        };
        let row_is_executed = |prev: &RecurrenceRawOrderRow| -> bool {
            prev.jireh_completed_at.is_some() || prev.resolved_tab == "EJECUTADA"
        };

        // Paso 1: Para cada OT del cliente, calcular coincidencia de regla de garantía y vínculo secuencial
        let mut warranty_matches: Vec<Option<WarrantyMatchInfo>> = vec![None; cust_rows.len()];
        let mut seq_prev_info: Vec<Option<SeqPrevTuple>> =
            vec![None; cust_rows.len()];

        for idx in 0..cust_rows.len() {
            let r = &cust_rows[idx];
            let cat_code = r.resolved_category.trim().to_uppercase();
            let (cat_label, _) = resolve_meta(&cat_code);

            if idx > 0 {
                let prev = &cust_rows[idx - 1];
                let prev_cat = prev.resolved_category.trim().to_uppercase();
                let (prev_lbl, _) = resolve_meta(&prev_cat);
                let gap = (r.effective_start_date - row_anchor_prev_date(prev)).num_days().max(0);
                let anchor = row_anchor_mode(prev);
                let is_early_add =
                    prev_cat == "ADICION" && cat_code == "REPARACION" && gap <= early_addition_days;
                seq_prev_info[idx] = Some((idx - 1, gap, prev_cat, prev_lbl, anchor, is_early_add));
            }

            if r.resolved_tab == "ANULADA" || idx == 0 {
                continue;
            }

            if !r.is_catalog_warranty {
                let mut found: Option<WarrantyMatchInfo> = None;
                for rule in &active_rules {
                    if rule.to_category_code != cat_code {
                        continue;
                    }
                    let max_d = (rule.custom_max_days.unwrap_or(warranty_policy.default_warranty_days)
                        as i64)
                        .max(0);
                    for j in (0..idx).rev() {
                        let prev = &cust_rows[j];
                        if prev.resolved_tab == "ANULADA" {
                            continue;
                        }
                        if rule.require_executed_previous && !row_is_executed(prev) {
                            continue;
                        }
                        let prev_cat = prev.resolved_category.trim().to_uppercase();
                        if prev_cat != rule.from_category_code {
                            continue;
                        }
                        let gap = (r.effective_start_date - row_anchor_prev_date(prev))
                            .num_days()
                            .max(0);
                        if gap <= max_d {
                            let (prev_lbl, _) = resolve_meta(&prev_cat);
                            let anchor = row_anchor_mode(prev);
                            let r_label =
                                format!("{} → {} (≤ {}d)", prev_lbl, cat_label, max_d);
                            found = Some(WarrantyMatchInfo {
                                prev_idx: j,
                                gap_days: gap,
                                prev_cat_label: prev_lbl,
                                anchor_mode: anchor,
                                rule_label: Some(r_label),
                                rule_max_days: Some(max_d),
                                is_rule_suspect: true,
                                is_early_addition: prev_cat == "ADICION"
                                    && cat_code == "REPARACION"
                                    && gap <= early_addition_days,
                            });
                            break;
                        }
                    }
                    if found.is_some() {
                        break;
                    }
                }
                warranty_matches[idx] = found;
            } else {
                // Para OT ya catalogada como Garantía de Servicios: buscar regla activa si existe,
                // o la última OT ejecutada dentro de la ventana global como referencia comparativa.
                let mut found: Option<WarrantyMatchInfo> = None;
                for rule in &active_rules {
                    if rule.to_category_code != cat_code {
                        continue;
                    }
                    let max_d = (rule.custom_max_days.unwrap_or(warranty_policy.default_warranty_days)
                        as i64)
                        .max(0);
                    for j in (0..idx).rev() {
                        let prev = &cust_rows[j];
                        if prev.resolved_tab == "ANULADA" {
                            continue;
                        }
                        if rule.require_executed_previous && !row_is_executed(prev) {
                            continue;
                        }
                        let prev_cat = prev.resolved_category.trim().to_uppercase();
                        if prev_cat != rule.from_category_code {
                            continue;
                        }
                        let gap = (r.effective_start_date - row_anchor_prev_date(prev))
                            .num_days()
                            .max(0);
                        if gap <= max_d {
                            let (prev_lbl, _) = resolve_meta(&prev_cat);
                            let anchor = row_anchor_mode(prev);
                            found = Some(WarrantyMatchInfo {
                                prev_idx: j,
                                gap_days: gap,
                                prev_cat_label: prev_lbl,
                                anchor_mode: anchor,
                                rule_label: Some("Garantía de Servicios".to_string()),
                                rule_max_days: Some(max_d),
                                is_rule_suspect: false,
                                is_early_addition: false,
                            });
                            break;
                        }
                    }
                    if found.is_some() {
                        break;
                    }
                }
                if found.is_none() {
                    for j in (0..idx).rev() {
                        let prev = &cust_rows[j];
                        if prev.resolved_tab == "ANULADA" || !row_is_executed(prev) {
                            continue;
                        }
                        let prev_cat = prev.resolved_category.trim().to_uppercase();
                        let (prev_lbl, _) = resolve_meta(&prev_cat);
                        let gap = (r.effective_start_date - row_anchor_prev_date(prev))
                            .num_days()
                            .max(0);
                        if gap <= max_window_days {
                            found = Some(WarrantyMatchInfo {
                                prev_idx: j,
                                gap_days: gap,
                                prev_cat_label: prev_lbl,
                                anchor_mode: row_anchor_mode(prev),
                                rule_label: Some("Garantía de Servicios".to_string()),
                                rule_max_days: Some(global_warranty_days),
                                is_rule_suspect: false,
                                is_early_addition: false,
                            });
                            break;
                        }
                    }
                }
                warranty_matches[idx] = found;
            }
        }

        // Paso 2: Resolver relación con el período filtrado (Noviembre vs Diciembre vs Histórico)
        let mut period_relations: Vec<&'static str> = vec!["DROP"; cust_rows.len()];
        let has_period_filter = period_start.is_some() || period_end.is_some();

        if !has_period_filter {
            period_relations.fill("IN_PERIOD");
        } else {
            for idx in 0..cust_rows.len() {
                let d = cust_rows[idx].effective_start_date;
                let after_start = period_start.map(|s| d >= s).unwrap_or(true);
                let before_end = period_end.map(|e| d <= e).unwrap_or(true);
                if after_start && before_end {
                    period_relations[idx] = "IN_PERIOD";
                }
            }

            if !period_relations.contains(&"IN_PERIOD") {
                continue;
            }

            // Continuaciones posteriores (> period_end): incluir si continúan una OT del período dentro de ventana
            if let Some(pend) = period_end {
                for idx in 0..cust_rows.len() {
                    if cust_rows[idx].effective_start_date <= pend {
                        continue;
                    }
                    let mut linked_to_active = false;
                    if let Some(ref wm) = warranty_matches[idx] {
                        let pr = period_relations[wm.prev_idx];
                        if pr == "IN_PERIOD" || pr == "POST_CONTINUATION" {
                            linked_to_active = true;
                        }
                    }
                    if !linked_to_active
                        && let Some((p_idx, gap, _, _, _, _)) = seq_prev_info[idx] {
                            let pr = period_relations[p_idx];
                            if (pr == "IN_PERIOD" || pr == "POST_CONTINUATION")
                                && gap <= max_window_days
                                && cust_rows[idx].resolved_tab != "ANULADA"
                                && cust_rows[p_idx].resolved_tab != "ANULADA"
                            {
                                linked_to_active = true;
                            }
                        }
                    if linked_to_active {
                        period_relations[idx] = "POST_CONTINUATION";
                    }
                }
            }

            // Referencias previas (< period_start): incluir solo las OTs ejecutadas previas referenciadas por OTs del período
            if let Some(pstart) = period_start {
                for idx in 0..cust_rows.len() {
                    if period_relations[idx] != "IN_PERIOD" {
                        continue;
                    }
                    if let Some(ref wm) = warranty_matches[idx]
                        && cust_rows[wm.prev_idx].effective_start_date < pstart
                            && period_relations[wm.prev_idx] == "DROP"
                        {
                            period_relations[wm.prev_idx] = "PREV_REFERENCE";
                        }
                    if let Some((p_idx, gap, _, _, _, _)) = seq_prev_info[idx]
                        && cust_rows[p_idx].effective_start_date < pstart
                            && gap <= max_window_days
                            && period_relations[p_idx] == "DROP"
                            && cust_rows[p_idx].resolved_tab != "ANULADA"
                        {
                            period_relations[p_idx] = "PREV_REFERENCE";
                        }
                }
            }
        }

        let kept_indices: Vec<usize> = (0..cust_rows.len())
            .filter(|&i| period_relations[i] != "DROP")
            .collect();
        if kept_indices.is_empty() {
            continue;
        }

        let mut old_to_kept_idx: HashMap<usize, usize> = HashMap::new();
        for (new_i, &old_i) in kept_indices.iter().enumerate() {
            old_to_kept_idx.insert(old_i, new_i);
        }

        let mut briefs_asc: Vec<RecurrenceOrderBrief> = Vec::with_capacity(kept_indices.len());
        let mut kept_raw_refs: Vec<&RecurrenceRawOrderRow> = Vec::with_capacity(kept_indices.len());
        let mut kept_relations: Vec<&'static str> = Vec::with_capacity(kept_indices.len());
        let mut kept_seq_prev: Vec<Option<SeqPrevTuple>> =
            Vec::with_capacity(kept_indices.len());
        let mut categories_seq: Vec<String> = Vec::new();
        let mut cust_has_audit_candidate = false;
        let mut cust_audit_targets_count: i64 = 0;
        let mut cust_pending_count: i64 = 0;
        let mut cust_confirmed_count: i64 = 0;
        let mut cust_hidden_confirmed_count: i64 = 0;
        let mut cust_rejected_count: i64 = 0;
        let mut cust_primary_rule_summary: Option<String> = None;
        let mut cust_latest_notes_preview: Option<String> = None;
        let mut cust_warranty_min_gap: Option<i64> = None;

        for (new_i, &orig_idx) in kept_indices.iter().enumerate() {
            let r = &cust_rows[orig_idx];
            let rel = period_relations[orig_idx];
            let counts_in_period_scope = rel == "IN_PERIOD" || rel == "POST_CONTINUATION";
            let cat_code = r.resolved_category.trim().to_uppercase();
            let (cat_label, cat_color) = resolve_meta(&cat_code);
            let audit_status_norm = r.warranty_audit_status.trim().to_uppercase();

            if counts_in_period_scope {
                *cat_counts.entry(cat_code.clone()).or_insert(0) += 1;
            }

            let wm = warranty_matches[orig_idx].as_ref();
            let seq_p = seq_prev_info[orig_idx]
                .as_ref()
                .and_then(|(old_p, gap, pc, pl, am, ea)| {
                    old_to_kept_idx
                        .get(old_p)
                        .map(|&new_p| (new_p, *gap, pc.clone(), pl.clone(), am.clone(), *ea))
                });
            kept_seq_prev.push(seq_p.clone());

            let effective_prev_id = wm
                .map(|m| cust_rows[m.prev_idx].id)
                .or_else(|| seq_p.as_ref().map(|p| kept_raw_refs[p.0].id));
            let effective_days_since_prev = wm
                .map(|m| m.gap_days)
                .or_else(|| seq_p.as_ref().map(|p| p.1));
            let effective_prev_cat_label = wm
                .map(|m| m.prev_cat_label.clone())
                .or_else(|| seq_p.as_ref().map(|p| p.3.clone()));
            let effective_anchor_mode = wm
                .map(|m| m.anchor_mode.clone())
                .or_else(|| seq_p.as_ref().map(|p| p.4.clone()));
            let effective_is_early_add = wm
                .map(|m| m.is_early_addition)
                .unwrap_or_else(|| seq_p.as_ref().map(|p| p.5).unwrap_or(false));

            let is_suspect_pattern =
                counts_in_period_scope && wm.map(|m| m.is_rule_suspect).unwrap_or(false);
            let is_hidden_suspect = is_suspect_pattern && audit_status_norm == "SIN_REVISAR";
            let suspect_reason = if is_suspect_pattern {
                wm.map(|m| {
                    format!(
                        "{} → {} en {}d{}",
                        m.prev_cat_label,
                        cat_label,
                        m.gap_days,
                        if m.anchor_mode == "POST_CIERRE" {
                            " post-ejecución"
                        } else {
                            ""
                        }
                    )
                })
            } else if r.is_catalog_warranty {
                wm.map(|m| {
                    format!(
                        "Garantía de servicios · {}d tras {} ({})",
                        m.gap_days,
                        m.prev_cat_label,
                        if m.anchor_mode == "POST_CIERRE" {
                            "post-ejecución"
                        } else {
                            "desde reg."
                        }
                    )
                })
            } else {
                None
            };

            if is_hidden_suspect {
                let tech_lbl = r
                    .tech_name
                    .clone()
                    .unwrap_or_else(|| "Sin Técnico Asignado".to_string());
                let contr_lbl = r
                    .contractor_name
                    .clone()
                    .unwrap_or_else(|| "Sin Proveedor / Técnico sin vincular".to_string());
                *tech_suspects_map.entry(tech_lbl).or_insert(0) += 1;
                *contractor_suspects_map.entry(contr_lbl).or_insert(0) += 1;
            }

            let is_audit_candidate = counts_in_period_scope
                && (r.is_catalog_warranty || audit_status_norm != "SIN_REVISAR" || is_suspect_pattern);

            if is_audit_candidate {
                cust_audit_targets_count += 1;
                if r.is_catalog_warranty {
                    match audit_status_norm.as_str() {
                        "NO_APLICA" => cust_rejected_count += 1,
                        "CONFIRMADA" | "GARANTIA_OCULTA" => cust_confirmed_count += 1,
                        _ => {
                            if !r.counts_toward_quota {
                                cust_confirmed_count += 1;
                            } else {
                                cust_pending_count += 1;
                                cust_confirmed_count += 1;
                            }
                        }
                    }
                } else {
                    match audit_status_norm.as_str() {
                        "GARANTIA_OCULTA" => {
                            cust_confirmed_count += 1;
                            cust_hidden_confirmed_count += 1;
                        }
                        "DESCARTADA_SOSPECHA" => cust_rejected_count += 1,
                        _ => {
                            if is_hidden_suspect {
                                cust_pending_count += 1;
                            }
                        }
                    }
                }
                if let Some(ref reason) = suspect_reason {
                    cust_primary_rule_summary = Some(reason.clone());
                } else if cust_primary_rule_summary.is_none() && r.is_catalog_warranty {
                    cust_primary_rule_summary = Some("Garantía de Servicios".to_string());
                }
                if let Some(ref ns) = r.notes_summary {
                    cust_latest_notes_preview = Some(ns.clone());
                }
                if let Some(gd) = effective_days_since_prev {
                    cust_warranty_min_gap =
                        Some(cust_warranty_min_gap.map(|m| m.min(gd)).unwrap_or(gd));
                }

                let matches_audit_search = if let Some(ref q) = norm_search {
                    cust_code.to_lowercase().contains(q)
                        || cust_name.to_lowercase().contains(q)
                        || r.order_type.to_lowercase().contains(q)
                        || r.sequential.as_deref().unwrap_or("").to_lowercase().contains(q)
                        || r.tech_name.as_deref().unwrap_or("").to_lowercase().contains(q)
                        || r.notes_summary.as_deref().unwrap_or("").to_lowercase().contains(q)
                } else {
                    true
                };

                if matches_audit_search {
                    cust_has_audit_candidate = true;
                    audit_items_map.entry(r.id).or_insert(WarrantyAuditOrderItem {
                        id: r.id,
                        version: r.version,
                        customer_code: cust_code.clone(),
                        customer_name: Some(cust_name.clone()),
                        sequential: r.sequential.clone(),
                        order_type: r.order_type.clone(),
                        category_code: cat_code.clone(),
                        category_label: cat_label.clone(),
                        category_color: cat_color.clone(),
                        order_date: r.effective_start_date,
                        completed_at: r.jireh_completed_at,
                        resolved_tab: r.resolved_tab.clone(),
                        status_label: r.status_label.clone(),
                        base_name: r.base_name.clone(),
                        tech_name: r.tech_name.clone(),
                        contractor_name: r.contractor_name.clone(),
                        is_catalog_warranty: r.is_catalog_warranty,
                        is_hidden_warranty_suspect: is_hidden_suspect,
                        suspect_reason: suspect_reason.clone(),
                        matched_rule_label: wm.and_then(|m| m.rule_label.clone()),
                        in_selected_period: rel == "IN_PERIOD",
                        period_relation: rel.to_string(),
                        previous_order_id: effective_prev_id,
                        previous_category_label: effective_prev_cat_label.clone(),
                        days_since_previous: effective_days_since_prev,
                        warranty_audit_status: audit_status_norm.clone(),
                        warranty_audit_notes: r.warranty_audit_notes.clone(),
                        warranty_audited_at: r.warranty_audited_at,
                        counts_toward_quota: r.counts_toward_quota,
                        notes_summary: r.notes_summary.clone(),
                    });
                }
            }

            if categories_seq.last() != Some(&cat_label) {
                categories_seq.push(cat_label.clone());
            }

            kept_raw_refs.push(r);
            kept_relations.push(rel);
            briefs_asc.push(RecurrenceOrderBrief {
                id: r.id,
                sequential: r.sequential.clone(),
                order_type: r.order_type.clone(),
                category_code: cat_code,
                category_label: cat_label,
                category_color: cat_color,
                order_date: r.effective_start_date,
                origin_registered_at: r.origin_registered_at,
                completed_at: r.jireh_completed_at,
                resolved_tab: r.resolved_tab.clone(),
                status_label: r.status_label.clone(),
                source_system: r.source_system.clone(),
                base_name: r.base_name.clone(),
                sector_name: r.sector_name.clone(),
                colonia: r.colonia.clone(),
                tech_name: r.tech_name.clone(),
                contractor_name: r.contractor_name.clone(),
                notes_summary: r.notes_summary.clone(),
                days_since_previous: effective_days_since_prev,
                previous_order_id: effective_prev_id,
                previous_category_label: effective_prev_cat_label,
                anchor_mode: effective_anchor_mode,
                matched_rule_label: wm.and_then(|m| m.rule_label.clone()),
                matched_rule_max_days: wm.and_then(|m| m.rule_max_days),
                is_early_post_addition: effective_is_early_add,
                in_selected_period: rel == "IN_PERIOD",
                period_relation: rel.to_string(),
                counts_toward_quota: r.counts_toward_quota,
                warranty_audit_status: audit_status_norm,
                warranty_audit_notes: r.warranty_audit_notes.clone(),
                is_catalog_warranty: r.is_catalog_warranty,
                is_hidden_warranty_suspect: is_hidden_suspect,
                version: r.version,
            });
            let _ = new_i;
        }

        // Construir caso por cliente para pestaña Garantías (si tiene al menos 1 orden auditable)
        if cust_has_audit_candidate
            && let (Some(first_brief), Some(last_brief)) = (briefs_asc.first(), briefs_asc.last())
        {
            let overall_status = if cust_pending_count > 0 {
                "PENDIENTE".to_string()
            } else if cust_confirmed_count > 0 && cust_rejected_count > 0 {
                "MIXTO".to_string()
            } else if cust_confirmed_count > 0 {
                "GARANTIA".to_string()
            } else {
                "NO_APLICA".to_string()
            };
            let oldest_d = first_brief.order_date;
            let latest_d = last_brief.order_date;
            let mut orders_desc = briefs_asc.clone();
            orders_desc.reverse();

            warranty_customer_cases.push(WarrantyAuditCustomerCase {
                customer_code: cust_code.clone(),
                customer_name: cust_name.clone(),
                base_name: cust_base_name.clone(),
                total_case_orders: orders_desc.len() as i64,
                auditable_orders_count: cust_audit_targets_count,
                pending_count: cust_pending_count,
                confirmed_count: cust_confirmed_count,
                hidden_confirmed_count: cust_hidden_confirmed_count,
                rejected_count: cust_rejected_count,
                overall_status,
                primary_rule_summary: cust_primary_rule_summary,
                latest_notes_preview: cust_latest_notes_preview,
                min_gap_days: cust_warranty_min_gap,
                latest_order_date: latest_d,
                oldest_order_date: oldest_d,
                orders: orders_desc,
            });
        }

        // Estadística de Reincidencia (> 1 OT en la ventana del cliente)
        if kept_raw_refs.len() < 2 {
            continue;
        }

        let mut customer_min_gap = i64::MAX;
        let mut has_early_rec = false;
        let mut has_early_add = false;
        let mut matching_trans_for_customer: i64 = 0;
        let base_name = cust_base_name;

        for i in 1..kept_raw_refs.len() {
            if kept_relations[i] == "PREV_REFERENCE" {
                continue;
            }
            let prev_raw = kept_raw_refs[i - 1];
            let curr_raw = kept_raw_refs[i];
            let prev_brief = &briefs_asc[i - 1];
            let curr_brief = &briefs_asc[i];
            let days_between = kept_seq_prev[i]
                .as_ref()
                .map(|p| p.1)
                .unwrap_or_else(|| {
                    (curr_raw.effective_start_date - prev_raw.effective_end_date)
                        .num_days()
                        .max(0)
                });
            let is_add_to_rep =
                prev_brief.category_code == "ADICION" && curr_brief.category_code == "REPARACION";
            let is_early_add =
                is_add_to_rep && days_between <= early_addition_days;

            let explicit_addition_included = from_mode == "include"
                && from_list.iter().any(|c| c.eq_ignore_ascii_case("ADICION"));
            if early_addition_only
                && is_add_to_rep
                && days_between > early_addition_days
                && !explicit_addition_included
            {
                continue;
            }

            let summary_entry = summary_map
                .entry((prev_brief.category_code.clone(), curr_brief.category_code.clone()))
                .or_insert(SummaryAcc {
                    total_cases: 0,
                    early_cases: 0,
                    sum_days: 0,
                    min_days: i64::MAX,
                    max_days: i64::MIN,
                });
            summary_entry.total_cases += 1;
            if days_between <= EARLY_WINDOW_DAYS {
                summary_entry.early_cases += 1;
            }
            summary_entry.sum_days += days_between;
            summary_entry.min_days = summary_entry.min_days.min(days_between);
            summary_entry.max_days = summary_entry.max_days.max(days_between);

            if !matches_filter_set(&prev_brief.category_code, &from_list, from_mode) {
                continue;
            }
            if !matches_filter_set(&curr_brief.category_code, &to_list, to_mode) {
                continue;
            }
            if let Some(max_d) = max_days_filter
                && days_between > max_d {
                    continue;
                }

            if let Some(ref q) = norm_search {
                let matches_cust = cust_code.to_lowercase().contains(q)
                    || cust_name.to_lowercase().contains(q)
                    || prev_brief.order_type.to_lowercase().contains(q)
                    || curr_brief.order_type.to_lowercase().contains(q)
                    || prev_brief
                        .notes_summary
                        .as_deref()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(q)
                    || curr_brief
                        .notes_summary
                        .as_deref()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(q);
                if !matches_cust {
                    continue;
                }
            }

            let is_early = days_between <= EARLY_WINDOW_DAYS;
            let same_tech = match (prev_raw.tech_norm_key.as_ref(), curr_raw.tech_norm_key.as_ref()) {
                (Some(a), Some(b)) if !a.is_empty() && !b.is_empty() => a == b,
                _ => false,
            };

            if is_early {
                has_early_rec = true;
                early_transitions_count += 1;
            }
            if is_early_add {
                has_early_add = true;
                early_addition_cases_count += 1;
            }

            customer_min_gap = customer_min_gap.min(days_between);
            matching_trans_for_customer += 1;

            all_transitions.push(RecurrenceTransitionPair {
                customer_code: cust_code.clone(),
                customer_name: cust_name.clone(),
                base_name: base_name.clone(),
                days_between,
                anchor_mode: kept_seq_prev[i]
                    .as_ref()
                    .map(|p| p.4.clone())
                    .unwrap_or_else(|| "DESDE_REGISTRO".to_string()),
                is_early,
                is_early_post_addition: is_early_add,
                same_technician: same_tech,
                from_order: prev_brief.clone(),
                to_order: curr_brief.clone(),
            });
        }

        let has_active_transition_filter =
            !from_list.is_empty() || !to_list.is_empty() || max_days_filter.is_some();

        if has_active_transition_filter && matching_trans_for_customer == 0 {
            continue;
        }
        if let Some(ref q) = norm_search {
            let matches_any = cust_code.to_lowercase().contains(q)
                || cust_name.to_lowercase().contains(q)
                || briefs_asc.iter().any(|b| {
                    b.order_type.to_lowercase().contains(q)
                        || b.notes_summary
                            .as_deref()
                            .unwrap_or("")
                            .to_lowercase()
                            .contains(q)
                });
            if !matches_any {
                continue;
            }
        }

        if customer_min_gap == i64::MAX {
            customer_min_gap = kept_seq_prev
                .iter()
                .flatten()
                .map(|p| p.1)
                .min()
                .unwrap_or(0);
        }

        let (Some(first_brief), Some(last_brief)) = (briefs_asc.first(), briefs_asc.last()) else {
            continue;
        };
        let oldest_date = first_brief.order_date;
        let latest_date = last_brief.order_date;

        briefs_asc.reverse();
        total_multi_orders += briefs_asc.len() as i64;

        customers_out.push(RecurrenceCustomerGroup {
            customer_code: cust_code,
            customer_name: cust_name,
            base_name,
            total_orders: briefs_asc.len() as i64,
            matching_transitions_count: matching_trans_for_customer,
            min_gap_days: customer_min_gap,
            latest_order_date: latest_date,
            oldest_order_date: oldest_date,
            categories_sequence: categories_seq,
            has_early_recurrence: has_early_rec,
            has_early_post_addition: has_early_add,
            orders: briefs_asc,
        });
    }

    let mut category_options: Vec<RecurrenceCategoryOption> = cat_counts
        .into_iter()
        .map(|(code, count)| {
            let (name, color) = resolve_meta(&code);
            RecurrenceCategoryOption {
                code,
                name,
                color,
                count,
            }
        })
        .collect();
    category_options.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.code.cmp(&b.code))
    });

    let mut transitions_summary: Vec<RecurrenceTransitionSummary> = summary_map
        .into_iter()
        .map(|((from_cat, to_cat), acc)| {
            let (from_label, from_color) = resolve_meta(&from_cat);
            let (to_label, to_color) = resolve_meta(&to_cat);
            let avg = if acc.total_cases > 0 {
                ((acc.sum_days as f64 / acc.total_cases as f64) * 10.0).round() / 10.0
            } else {
                0.0
            };
            RecurrenceTransitionSummary {
                is_addition_to_repair: from_cat == "ADICION" && to_cat == "REPARACION",
                from_category: from_cat,
                from_label,
                from_color,
                to_category: to_cat,
                to_label,
                to_color,
                total_cases: acc.total_cases,
                early_cases: acc.early_cases,
                avg_days: avg,
                min_days: acc.min_days,
                max_days: acc.max_days,
            }
        })
        .collect();
    transitions_summary.sort_by(|a, b| {
        b.early_cases
            .cmp(&a.early_cases)
            .then_with(|| b.total_cases.cmp(&a.total_cases))
            .then_with(|| {
                a.avg_days
                    .partial_cmp(&b.avg_days)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| a.from_category.cmp(&b.from_category))
            .then_with(|| a.to_category.cmp(&b.to_category))
    });

    all_transitions.sort_by(|a, b| {
        a.days_between
            .cmp(&b.days_between)
            .then_with(|| b.to_order.order_date.cmp(&a.to_order.order_date))
            .then_with(|| a.customer_code.cmp(&b.customer_code))
            .then_with(|| a.from_order.id.cmp(&b.from_order.id))
            .then_with(|| a.to_order.id.cmp(&b.to_order.id))
    });

    customers_out.sort_by(|a, b| {
        b.total_orders
            .cmp(&a.total_orders)
            .then_with(|| a.min_gap_days.cmp(&b.min_gap_days))
            .then_with(|| b.latest_order_date.cmp(&a.latest_order_date))
            .then_with(|| a.customer_code.cmp(&b.customer_code))
    });

    warranty_customer_cases.sort_by(|a, b| {
        let rank_st = |s: &str| match s {
            "PENDIENTE" => 0u8,
            "MIXTO" => 1u8,
            "GARANTIA" => 2u8,
            _ => 3u8,
        };
        rank_st(&a.overall_status)
            .cmp(&rank_st(&b.overall_status))
            .then_with(|| b.pending_count.cmp(&a.pending_count))
            .then_with(|| b.latest_order_date.cmp(&a.latest_order_date))
            .then_with(|| a.customer_code.cmp(&b.customer_code))
    });

    let total_multi_customers = customers_out.len() as i64;
    let total_transitions = all_transitions.len() as i64;

    if all_transitions.len() > limit {
        all_transitions.truncate(limit);
    }
    if customers_out.len() > limit {
        customers_out.truncate(limit);
    }
    if warranty_customer_cases.len() > limit {
        warranty_customer_cases.truncate(limit);
    }

    let mut audit_items: Vec<WarrantyAuditOrderItem> = audit_items_map.into_values().collect();
    let mut catalog_warranties_total: i64 = 0;
    let mut catalog_confirmed_count: i64 = 0;
    let mut catalog_pending_count: i64 = 0;
    let mut rejected_no_aplica_count: i64 = 0;
    let mut hidden_warranties_count: i64 = 0;
    let mut hidden_suspects_count: i64 = 0;
    let mut hidden_dismissed_count: i64 = 0;

    for it in &audit_items {
        if it.is_catalog_warranty {
            catalog_warranties_total += 1;
            match it.warranty_audit_status.as_str() {
                "NO_APLICA" => rejected_no_aplica_count += 1,
                "CONFIRMADA" | "GARANTIA_OCULTA" => catalog_confirmed_count += 1,
                _ => {
                    if !it.counts_toward_quota {
                        catalog_confirmed_count += 1;
                    } else {
                        catalog_pending_count += 1;
                    }
                }
            }
        } else {
            match it.warranty_audit_status.as_str() {
                "GARANTIA_OCULTA" => hidden_warranties_count += 1,
                "DESCARTADA_SOSPECHA" => hidden_dismissed_count += 1,
                _ => {
                    if it.is_hidden_warranty_suspect {
                        hidden_suspects_count += 1;
                    }
                }
            }
        }
    }

    let net_real_warranties =
        (catalog_warranties_total - rejected_no_aplica_count) + hidden_warranties_count;
    let net_confirmed_warranties = catalog_confirmed_count + hidden_warranties_count;

    audit_items.sort_by(|a, b| {
        let rank = |it: &WarrantyAuditOrderItem| -> u8 {
            if it.is_hidden_warranty_suspect {
                0
            } else if it.is_catalog_warranty && it.warranty_audit_status == "SIN_REVISAR" {
                1
            } else if it.warranty_audit_status == "GARANTIA_OCULTA" || it.warranty_audit_status == "CONFIRMADA" {
                2
            } else if it.warranty_audit_status == "NO_APLICA" {
                3
            } else {
                4
            }
        };
        rank(a)
            .cmp(&rank(b))
            .then_with(|| b.order_date.cmp(&a.order_date))
            .then_with(|| a.customer_code.cmp(&b.customer_code))
            .then_with(|| a.id.cmp(&b.id))
    });
    if audit_items.len() > limit {
        audit_items.truncate(limit);
    }

    struct ActorAcc {
        actor_id: Option<Uuid>,
        actor_name: String,
        secondary_label: Option<String>,
        total_active_orders: i64,
        regular_orders: i64,
        rejected_warranties_added: i64,
        confirmed_warranties: i64,
        pending_catalog_warranties: i64,
        hidden_warranties_deducted: i64,
    }

    let mut contractor_map: HashMap<(Option<Uuid>, String), ActorAcc> = HashMap::new();
    let mut tech_map: HashMap<(Option<Uuid>, String), ActorAcc> = HashMap::new();

    let mut sorted_actor_rows: Vec<&WarrantyActorAggRow> = actor_rows.iter().collect();
    sorted_actor_rows.sort_by(|a, b| {
        a.contractor_name
            .cmp(&b.contractor_name)
            .then_with(|| a.tech_name.cmp(&b.tech_name))
            .then_with(|| a.contractor_id.cmp(&b.contractor_id))
            .then_with(|| a.tech_id.cmp(&b.tech_id))
    });

    for ar in sorted_actor_rows {
        let c_entry = contractor_map
            .entry((ar.contractor_id, ar.contractor_name.clone()))
            .or_insert_with(|| ActorAcc {
                actor_id: ar.contractor_id,
                actor_name: ar.contractor_name.clone(),
                secondary_label: None,
                total_active_orders: 0,
                regular_orders: 0,
                rejected_warranties_added: 0,
                confirmed_warranties: 0,
                pending_catalog_warranties: 0,
                hidden_warranties_deducted: 0,
            });
        c_entry.total_active_orders += ar.total_active_orders;
        c_entry.regular_orders += ar.regular_orders;
        c_entry.rejected_warranties_added += ar.rejected_warranties_added;
        c_entry.confirmed_warranties += ar.confirmed_warranties;
        c_entry.pending_catalog_warranties += ar.pending_catalog_warranties;
        c_entry.hidden_warranties_deducted += ar.hidden_warranties_deducted;

        let t_entry = tech_map
            .entry((ar.tech_id, ar.tech_name.clone()))
            .or_insert_with(|| ActorAcc {
                actor_id: ar.tech_id,
                actor_name: ar.tech_name.clone(),
                secondary_label: Some(ar.contractor_name.clone()),
                total_active_orders: 0,
                regular_orders: 0,
                rejected_warranties_added: 0,
                confirmed_warranties: 0,
                pending_catalog_warranties: 0,
                hidden_warranties_deducted: 0,
            });
        t_entry.total_active_orders += ar.total_active_orders;
        t_entry.regular_orders += ar.regular_orders;
        t_entry.rejected_warranties_added += ar.rejected_warranties_added;
        t_entry.confirmed_warranties += ar.confirmed_warranties;
        t_entry.pending_catalog_warranties += ar.pending_catalog_warranties;
        t_entry.hidden_warranties_deducted += ar.hidden_warranties_deducted;
    }

    let finalize_impacts = |map: HashMap<(Option<Uuid>, String), ActorAcc>,
                            suspects: &HashMap<String, i64>|
     -> Vec<WarrantyActorImpact> {
        let mut list: Vec<WarrantyActorImpact> = map
            .into_values()
            .map(|acc| {
                let computable_orders = acc.regular_orders + acc.rejected_warranties_added;
                let net_real_warranties =
                    acc.confirmed_warranties + acc.pending_catalog_warranties + acc.hidden_warranties_deducted;
                let hidden_suspects_pending = suspects.get(&acc.actor_name).copied().unwrap_or(0);
                WarrantyActorImpact {
                    actor_id: acc.actor_id,
                    actor_name: acc.actor_name,
                    secondary_label: acc.secondary_label,
                    total_active_orders: acc.total_active_orders,
                    regular_orders: acc.regular_orders,
                    rejected_warranties_added: acc.rejected_warranties_added,
                    computable_orders,
                    confirmed_warranties: acc.confirmed_warranties,
                    pending_catalog_warranties: acc.pending_catalog_warranties,
                    hidden_warranties_deducted: acc.hidden_warranties_deducted,
                    net_real_warranties,
                    hidden_suspects_pending,
                }
            })
            .collect();
        list.sort_by(|a, b| {
            b.net_real_warranties
                .cmp(&a.net_real_warranties)
                .then_with(|| b.rejected_warranties_added.cmp(&a.rejected_warranties_added))
                .then_with(|| b.hidden_suspects_pending.cmp(&a.hidden_suspects_pending))
                .then_with(|| b.computable_orders.cmp(&a.computable_orders))
                .then_with(|| a.actor_name.cmp(&b.actor_name))
                .then_with(|| a.actor_id.cmp(&b.actor_id))
        });
        list
    };

    let contractor_impacts = finalize_impacts(contractor_map, &contractor_suspects_map);
    let mut tech_impacts = finalize_impacts(tech_map, &tech_suspects_map);
    if tech_impacts.len() > 60 {
        tech_impacts.truncate(60);
    }

    DashboardCustomerRecurrenceResponse {
        include_canceled,
        early_addition_only,
        early_addition_days,
        total_multi_customers,
        total_multi_orders,
        total_transitions,
        early_transitions_count,
        early_addition_cases_count,
        category_options,
        transitions_summary,
        transitions: all_transitions,
        customers: customers_out,
        warranty_audit: WarrantyAuditDashboardPayload {
            policy: WarrantyPolicySummary {
                default_warranty_days: warranty_policy.default_warranty_days,
                use_execution_date_anchor: warranty_policy.use_execution_date_anchor,
                active_rules_count: active_rules.len() as i64,
                effective_lookback_days: max_window_days,
            },
            summary: WarrantyAuditSummary {
                catalog_warranties_total,
                catalog_confirmed_count,
                catalog_pending_count,
                rejected_no_aplica_count,
                hidden_warranties_count,
                hidden_suspects_count,
                hidden_dismissed_count,
                net_real_warranties,
                net_confirmed_warranties,
            },
            items: audit_items,
            customer_cases: warranty_customer_cases,
            contractor_impacts,
            tech_impacts,
        },
    }
}


    fn test_policy_and_rules() -> (WarrantyPolicySettings, Vec<WarrantySchemeRule>) {
        let now = Utc::now();
        let policy = WarrantyPolicySettings {
            id: Uuid::nil(),
            default_warranty_days: 30,
            use_execution_date_anchor: true,
            created_at: now,
            updated_at: now,
        };
        let mk_rule = |from: &str, to: &str, custom: Option<i32>, prio: i32| WarrantySchemeRule {
            id: Uuid::new_v4(),
            from_category_code: from.to_string(),
            to_category_code: to.to_string(),
            from_category_label: from.to_string(),
            from_category_color: "#F59E0B".to_string(),
            to_category_label: to.to_string(),
            to_category_color: "#F59E0B".to_string(),
            custom_max_days: custom,
            effective_max_days: custom.unwrap_or(30),
            require_executed_previous: true,
            priority_order: prio,
            is_active: true,
            notes: None,
            created_at: now,
            updated_at: now,
        };
        let rules = vec![
            mk_rule("REPARACION", "REPARACION", None, 10),
            mk_rule("INSTALACION", "REPARACION", None, 20),
            mk_rule("GARANTIA_DE_SERVICIOS", "REPARACION", None, 30),
            mk_rule("TRASLADO", "REPARACION", None, 40),
            mk_rule("ADICION", "REPARACION", Some(2), 50),
        ];
        (policy, rules)
    }

    fn make_test_row(
        cust: &str,
        cat: &str,
        start: NaiveDate,
        end: NaiveDate,
        completed: bool,
        seq: &str,
    ) -> RecurrenceRawOrderRow {
        RecurrenceRawOrderRow {
            id: Uuid::new_v4(),
            customer_code: cust.to_string(),
            customer_name: Some(format!("Cliente {}", cust)),
            sequential: Some(seq.to_string()),
            order_type: format!("OT {}", cat),
            resolved_category: cat.to_string(),
            resolved_tab: if completed { "EJECUTADA" } else { "ABIERTA" }.to_string(),
            status_label: if completed { "EJECUTADA" } else { "ABIERTA" }.to_string(),
            source_system: Some("ISP".to_string()),
            base_name: "SAN PEDRO SULA".to_string(),
            sector_name: None,
            colonia: Some("CENTRO".to_string()),
            effective_start_date: start,
            effective_end_date: end,
            origin_registered_at: None,
            jireh_completed_at: if completed {
                Some(end.and_hms_opt(12, 0, 0).unwrap().and_utc())
            } else {
                None
            },
            tech_name: Some("CARLOS PEREZ".to_string()),
            tech_norm_key: Some("CARLOS PEREZ".to_string()),
            contractor_name: Some("OPTICAL".to_string()),
            notes_summary: None,
            counts_toward_quota: true,
            warranty_audit_status: "SIN_REVISAR".to_string(),
            warranty_audit_notes: None,
            warranty_audited_at: None,
            is_catalog_warranty: cat == "GARANTIA_DE_SERVICIOS",
            version: 1,
        }
    }

    #[test]
    fn base_clause_handles_include_exclude_and_coalesce() {
        let mut empty_binds = crate::db::DynBindList::starting_at(1);
        assert_eq!(build_base_clause(&mut empty_binds, None, None, None), "");
        assert_eq!(build_base_clause(&mut empty_binds, None, None, Some("TODAS")), "");
        assert!(empty_binds.values().is_empty());

        let mut inc_binds = crate::db::DynBindList::starting_at(1);
        let inc = build_base_clause(&mut inc_binds, Some("COF,SPS"), Some("include"), None);
        assert_eq!(
            inc,
            "AND (COALESCE(b.code, '') = ANY($1::text[]) OR COALESCE(b.name, '') = ANY($1::text[]))"
        );
        assert!(matches!(
            inc_binds.values(),
            [crate::db::DynBindVal::TextVec(v)] if v == &vec!["COF".to_string(), "SPS".to_string()]
        ));

        let mut exc_binds = crate::db::DynBindList::starting_at(1);
        let exc = build_base_clause(&mut exc_binds, Some("COF"), Some("exclude"), None);
        assert_eq!(
            exc,
            "AND NOT (COALESCE(b.code, '') = ANY($1::text[]) OR COALESCE(b.name, '') = ANY($1::text[]))"
        );
        assert!(matches!(
            exc_binds.values(),
            [crate::db::DynBindVal::TextVec(v)] if v == &vec!["COF".to_string()]
        ));

        let mut pin_binds = crate::db::DynBindList::starting_at(3);
        let pin_inc = build_base_clause_for_expr(
            &mut pin_binds,
            Some("O'Connor"),
            Some("include"),
            None,
            "COALESCE(sb.code, cb.code, '')",
            "COALESCE(sb.name, cb.name, '')",
        );
        assert_eq!(
            pin_inc,
            "AND (COALESCE(sb.code, cb.code, '') = ANY($3::text[]) OR COALESCE(sb.name, cb.name, '') = ANY($3::text[]))"
        );
        assert!(matches!(
            pin_binds.values(),
            [crate::db::DynBindVal::TextVec(v)] if v == &vec!["O'Connor".to_string()]
        ));
    }

    #[test]
    fn recurrence_analytics_measures_post_close_days_filters_late_additions_and_orders_newest_first() {
        let mut cat_meta = HashMap::new();
        cat_meta.insert("INSTALACION".to_string(), ("Instalación".to_string(), "#10B981".to_string()));
        cat_meta.insert("ADICION".to_string(), ("Adición".to_string(), "#0080FF".to_string()));
        cat_meta.insert("REPARACION".to_string(), ("Reparación".to_string(), "#F59E0B".to_string()));

        let d1 = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 11, 3).unwrap();
        let d3 = NaiveDate::from_ymd_opt(2026, 11, 4).unwrap();
        let d4 = NaiveDate::from_ymd_opt(2026, 11, 20).unwrap();

        let mut hidden_rep = make_test_row("400", "REPARACION", d3, d3, false, "008");
        hidden_rep.warranty_audit_status = "GARANTIA_OCULTA".to_string();
        hidden_rep.counts_toward_quota = false;

        let mut false_warranty = make_test_row("500", "GARANTIA_DE_SERVICIOS", d3, d3, false, "009");
        false_warranty.warranty_audit_status = "NO_APLICA".to_string();
        false_warranty.counts_toward_quota = true;

        let rows = vec![
            make_test_row("100", "INSTALACION", d1, d2, true, "001"),
            make_test_row("100", "REPARACION", d3, d3, false, "002"),
            make_test_row("200", "ADICION", d2, d2, true, "003"),
            make_test_row("200", "REPARACION", d3, d3, false, "004"),
            make_test_row("300", "ADICION", d1, d1, true, "005"),
            make_test_row("300", "REPARACION", d4, d4, false, "006"),
            make_test_row("400", "REPARACION", d2, d2, true, "007"),
            hidden_rep,
            false_warranty,
        ];

        let actor_rows = vec![WarrantyActorAggRow {
            contractor_id: None,
            contractor_name: "OPTICAL".to_string(),
            tech_id: None,
            tech_name: "CARLOS PEREZ".to_string(),
            total_active_orders: 9,
            regular_orders: 7,
            rejected_warranties_added: 1,
            confirmed_warranties: 0,
            pending_catalog_warranties: 0,
            hidden_warranties_deducted: 1,
        }];

        let (policy, rules) = test_policy_and_rules();
        let res = build_customer_recurrence_analytics(
            rows.clone(),
            &actor_rows,
            &cat_meta,
            &policy,
            &rules,
            RecurrenceFilterOptions {
                early_addition_only: true,
                early_addition_days: 2,
                limit: 100,
                ..Default::default()
            },
        );

        assert_eq!(res.total_multi_customers, 4);
        assert_eq!(res.early_addition_cases_count, 1);
        let inst_rep = res
            .transitions
            .iter()
            .find(|t| t.customer_code == "100")
            .expect("client 100 transition");
        assert_eq!(inst_rep.days_between, 1);
        assert_eq!(inst_rep.anchor_mode, "POST_CIERRE");
        assert!(!res.transitions.iter().any(|t| t.customer_code == "300"));

        let c100 = res.customers.iter().find(|c| c.customer_code == "100").unwrap();
        assert_eq!(c100.orders[0].sequential.as_deref(), Some("002"));
        assert_eq!(c100.orders[1].sequential.as_deref(), Some("001"));

        assert_eq!(res.warranty_audit.summary.catalog_warranties_total, 1);
        assert_eq!(res.warranty_audit.summary.rejected_no_aplica_count, 1);
        assert_eq!(res.warranty_audit.summary.hidden_warranties_count, 1);
        assert_eq!(res.warranty_audit.summary.net_real_warranties, 1);
        assert_eq!(res.warranty_audit.summary.hidden_suspects_count, 2);
        assert_eq!(res.warranty_audit.contractor_impacts[0].computable_orders, 8);
        assert_eq!(res.warranty_audit.contractor_impacts[0].net_real_warranties, 1);
        assert_eq!(res.warranty_audit.customer_cases.len(), 4);

        // Validar filtros multi-categoría Incluir / Excluir en Reincidencia
        let res_excl = build_customer_recurrence_analytics(
            rows,
            &actor_rows,
            &cat_meta,
            &policy,
            &rules,
            RecurrenceFilterOptions {
                from_cat_filter: Some("ADICION"),
                from_mode_filter: Some("exclude"),
                early_addition_only: true,
                early_addition_days: 2,
                limit: 100,
                ..Default::default()
            },
        );
        assert!(!res_excl.transitions.iter().any(|t| t.from_order.category_code == "ADICION"));
        assert!(res_excl.transitions.iter().any(|t| t.customer_code == "100"));
    }

    #[test]
    fn warranty_engine_matches_prior_executed_across_intermediate_order_and_handles_cross_month_filter() {
        let mut cat_meta = HashMap::new();
        cat_meta.insert("REPARACION".to_string(), ("Reparación".to_string(), "#F59E0B".to_string()));
        cat_meta.insert("ADICION".to_string(), ("Adición".to_string(), "#0080FF".to_string()));

        // Caso A: OT intermedia (Día 0 Reparación ejecutada -> Día 1 Adición -> Día 4 Reparación)
        let d0 = NaiveDate::from_ymd_opt(2026, 11, 10).unwrap();
        let d1 = NaiveDate::from_ymd_opt(2026, 11, 11).unwrap();
        let d4 = NaiveDate::from_ymd_opt(2026, 11, 14).unwrap();
        let rep0 = make_test_row("700", "REPARACION", d0, d0, true, "A1");
        let rep0_id = rep0.id;
        let add1 = make_test_row("700", "ADICION", d1, d1, true, "A2");
        let rep4 = make_test_row("700", "REPARACION", d4, d4, false, "A3");

        let (policy, rules) = test_policy_and_rules();
        let res_inter = build_customer_recurrence_analytics(
            vec![rep0, add1, rep4],
            &[],
            &cat_meta,
            &policy,
            &rules,
            RecurrenceFilterOptions {
                early_addition_only: true,
                early_addition_days: 2,
                limit: 50,
                ..Default::default()
            },
        );
        let case_700 = res_inter
            .warranty_audit
            .customer_cases
            .iter()
            .find(|c| c.customer_code == "700")
            .expect("client 700 warranty case");
        let order_a3 = case_700.orders.iter().find(|o| o.sequential.as_deref() == Some("A3")).unwrap();
        assert!(order_a3.is_hidden_warranty_suspect);
        assert_eq!(order_a3.previous_order_id, Some(rep0_id));
        assert_eq!(order_a3.days_since_previous, Some(4));

        // Caso B: Cruce de mes (Juan Trejo: 30 nov ejecutada -> 1 dic -> 5 dic)
        let nov30 = NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
        let dec01 = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let dec05 = NaiveDate::from_ymd_opt(2026, 12, 5).unwrap();
        let nov_start = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        let nov_end = NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
        let dec_start = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let dec_end = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();

        let j1 = make_test_row("JUAN", "REPARACION", nov30, nov30, true, "JT1");
        let j2 = make_test_row("JUAN", "REPARACION", dec01, dec01, false, "JT2");
        let j3 = make_test_row("JUAN", "REPARACION", dec05, dec05, false, "JT3");

        // Filtro Noviembre: aparece Juan con 3 OTs (30 nov IN_PERIOD + 1 dic y 5 dic POST_CONTINUATION)
        let res_nov = build_customer_recurrence_analytics(
            vec![j1.clone(), j2.clone(), j3.clone()],
            &[],
            &cat_meta,
            &policy,
            &rules,
            RecurrenceFilterOptions {
                period_start: Some(nov_start),
                period_end: Some(nov_end),
                early_addition_only: true,
                early_addition_days: 2,
                limit: 50,
                ..Default::default()
            },
        );
        let juan_nov = res_nov
            .warranty_audit
            .customer_cases
            .iter()
            .find(|c| c.customer_code == "JUAN")
            .expect("Juan visible in November filter");
        assert_eq!(juan_nov.total_case_orders, 3);
        assert_eq!(juan_nov.pending_count, 2);

        // Filtro Diciembre: solo cuentan 1 dic y 5 dic (2 auditables), pero 30 nov entra como PREV_REFERENCE en el modal
        let res_dec = build_customer_recurrence_analytics(
            vec![j1, j2, j3],
            &[],
            &cat_meta,
            &policy,
            &rules,
            RecurrenceFilterOptions {
                period_start: Some(dec_start),
                period_end: Some(dec_end),
                early_addition_only: true,
                early_addition_days: 2,
                limit: 50,
                ..Default::default()
            },
        );
        let juan_dec = res_dec
            .warranty_audit
            .customer_cases
            .iter()
            .find(|c| c.customer_code == "JUAN")
            .expect("Juan visible in December filter");
        assert_eq!(juan_dec.total_case_orders, 3);
        assert_eq!(juan_dec.auditable_orders_count, 2);
        let ref_nov = juan_dec.orders.iter().find(|o| o.sequential.as_deref() == Some("JT1")).unwrap();
        assert_eq!(ref_nov.period_relation, "PREV_REFERENCE");
        assert!(!ref_nov.in_selected_period);
        let jt2_dec = juan_dec.orders.iter().find(|o| o.sequential.as_deref() == Some("JT2")).unwrap();
        assert!(jt2_dec.is_hidden_warranty_suspect);
        assert_eq!(jt2_dec.days_since_previous, Some(1));
    }

    #[test]
    fn bounded_topk_preserves_exact_top_n_order() {
        #[derive(Clone, Eq, PartialEq, Debug)]
        struct Item {
            score: i32,
            id: &'static str,
        }
        impl Ord for Item {
            fn cmp(&self, other: &Self) -> std::cmp::Ordering {
                other.score.cmp(&self.score).then_with(|| self.id.cmp(other.id))
            }
        }
        impl PartialOrd for Item {
            fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
                Some(self.cmp(other))
            }
        }

        let input = vec![
            Item { score: 10, id: "c" },
            Item { score: 30, id: "b" },
            Item { score: 30, id: "a" },
            Item { score: 5, id: "z" },
            Item { score: 20, id: "m" },
            Item { score: 30, id: "d" },
        ];
        let mut heap = BoundedTopK::new(3);
        for it in input.iter().cloned() {
            heap.push(it);
        }
        let mut expected = input;
        expected.sort();
        expected.truncate(3);
        assert_eq!(heap.into_sorted_vec(), expected);
    }

    async fn get_dashboard_customer_recurrence_reference_for_test(
        pool: &PgPool,
        auth_user: &AuthenticatedUser,
        params: &DashboardCustomerRecurrenceQueryParams,
    ) -> Result<DashboardCustomerRecurrenceResponse, (StatusCode, String)> {
        let mut rec_binds = crate::db::DynBindList::starting_at(1);
        let base_clause = build_scoped_wo_clause(
            &mut rec_binds,
            params.bases.as_deref(),
            params.base_mode.as_deref(),
            params.base.as_deref(),
            auth_user,
        );
        let (period_start, period_end) = resolve_optional_period_bounds(
            params.date_from.as_deref(),
            params.date_to.as_deref(),
            params.month.as_deref(),
        );
        let warranty_cfg =
            crate::routes::settings::load_warranty_rules_config(pool).await?;
        let lookback_days = warranty_cfg
            .rules
            .iter()
            .filter(|r| r.is_active)
            .map(|r| r.effective_max_days as i64)
            .fold(warranty_cfg.policy.default_warranty_days as i64, |acc, v| acc.max(v))
            .clamp(1, 365);

        let mut fetch_date_parts = Vec::new();
        let mut in_period_parts = Vec::new();
        if let Some(ps) = period_start {
            let f_start = ps - chrono::Duration::days(lookback_days);
            let ph_f_start = rec_binds.push_date(f_start);
            fetch_date_parts.push(format!(
                "AND COALESCE(wo.order_date, wo.origin_registered_at::date, wo.created_at::date) >= {ph_f_start}::date"
            ));
            let ph_ps = rec_binds.push_date(ps);
            in_period_parts.push(format!(
                "COALESCE(wo.order_date, wo.origin_registered_at::date, wo.created_at::date) >= {ph_ps}::date"
            ));
        }
        if let Some(pe) = period_end {
            let f_end = pe + chrono::Duration::days(lookback_days);
            let ph_f_end = rec_binds.push_date(f_end);
            fetch_date_parts.push(format!(
                "AND COALESCE(wo.order_date, wo.origin_registered_at::date, wo.created_at::date) <= {ph_f_end}::date"
            ));
            let ph_pe = rec_binds.push_date(pe);
            in_period_parts.push(format!(
                "COALESCE(wo.order_date, wo.origin_registered_at::date, wo.created_at::date) <= {ph_pe}::date"
            ));
        }
        let fetch_date_clause = fetch_date_parts.join(" ");
        let in_period_expr = if in_period_parts.is_empty() {
            "TRUE".to_string()
        } else {
            in_period_parts.join(" AND ")
        };
        let include_canceled = params.include_canceled.unwrap_or(false);
        let canceled_clause = if include_canceled {
            ""
        } else {
            "AND COALESCE(wo.resolved_tab, 'ABIERTA') <> 'ANULADA'"
        };
        let early_addition_only = params.early_addition_only.unwrap_or(true);
        let early_addition_days = params.early_addition_days.unwrap_or(2).clamp(0, 30);
        let limit = params.limit.unwrap_or(150).clamp(10, 500) as usize;

        let cat_rows: Vec<RecurrenceCatRow> =
            sqlx::query_as("SELECT code, name, color FROM operation_subcategories ORDER BY name ASC")
                .fetch_all(pool)
                .await
                .unwrap_or_default();
        let mut cat_meta = HashMap::new();
        for cr in cat_rows {
            cat_meta.insert(cr.code.trim().to_uppercase(), (cr.name, cr.color));
        }

        let query_str = format!(
            r#"
            WITH scoped_orders AS (
                SELECT
                    wo.id,
                    wo.customer_code,
                    wo.customer_name,
                    wo.sequential,
                    wo.order_type,
                    COALESCE(NULLIF(TRIM(wo.resolved_category), ''), NULLIF(TRIM(otc.operation_category), ''), 'SIN_CATEGORIA') AS resolved_category,
                    COALESCE(NULLIF(TRIM(wo.resolved_tab), ''), 'ABIERTA') AS resolved_tab,
                    COALESCE(st.status_label, NULLIF(TRIM(wo.jireh_official_status), ''), COALESCE(NULLIF(TRIM(wo.resolved_tab), ''), 'ABIERTA')) AS status_label,
                    wo.source_system,
                    COALESCE(b.name, 'Sin base') AS base_name,
                    COALESCE(sec.name, NULLIF(TRIM(wo.sectorization), ''), wo.sector) AS sector_name,
                    wo.colonia,
                    COALESCE(wo.order_date, wo.origin_registered_at::date, wo.created_at::date) AS effective_start_date,
                    COALESCE(wo.jireh_completed_at::date, wo.order_date, wo.origin_registered_at::date, wo.created_at::date) AS effective_end_date,
                    ({in_period_expr}) AS in_selected_period,
                    wo.origin_registered_at,
                    wo.jireh_completed_at,
                    COALESCE(jt.full_name, t.full_name, NULLIF(TRIM(wo.jireh_official_tech), '')) AS tech_name,
                    COALESCE(jt.id::text, t.id::text, NULLIF(UPPER(TRIM(wo.jireh_official_tech)), '')) AS tech_norm_key,
                    COALESCE(c1.name, c2.name) AS contractor_name,
                    NULLIF(
                        CONCAT_WS(
                            E'\n',
                            NULLIF(TRIM(wo.origin_notes), ''),
                            CASE
                                WHEN NULLIF(TRIM(wo.order_reason), '') IS NOT NULL
                                 AND UPPER(TRIM(COALESCE(wo.origin_notes, ''))) NOT LIKE '%' || UPPER(TRIM(wo.order_reason)) || '%'
                                THEN 'Motivo: ' || TRIM(wo.order_reason)
                                ELSE NULL
                            END
                        ),
                        ''
                    ) AS notes_summary,
                    COALESCE(wo.counts_toward_quota, TRUE) AS counts_toward_quota,
                    UPPER(TRIM(COALESCE(wo.warranty_audit_status, 'SIN_REVISAR'))) AS warranty_audit_status,
                    wo.warranty_audit_notes,
                    wo.warranty_audited_at,
                    (
                        UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.resolved_category), ''), NULLIF(TRIM(otc.operation_category), ''), ''))) = 'GARANTIA_DE_SERVICIOS'
                        OR COALESCE(
                            UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.resolved_category), ''), NULLIF(TRIM(otc.operation_category), ''), ''))) = ANY(COALESCE(c1.warranty_category_codes, c2.warranty_category_codes, ARRAY[]::text[])),
                            FALSE
                        )
                    ) AS is_catalog_warranty,
                    COALESCE(wo.origin_registered_at, wo.order_date::timestamptz, wo.created_at) AS sort_ts,
                    wo.internal_number,
                    wo.version
                FROM work_orders wo
                LEFT JOIN bases b ON b.id = wo.base_id
                LEFT JOIN LATERAL (
                    SELECT operation_category, is_ense_applicable
                    FROM order_type_configs
                    WHERE UPPER(TRIM(name)) = UPPER(TRIM(wo.order_type))
                    ORDER BY is_ense_applicable DESC, id ASC
                    LIMIT 1
                ) otc ON TRUE
                LEFT JOIN LATERAL (
                    SELECT COALESCE(jos.name, NULLIF(TRIM(wo.jireh_official_status), ''), wo.resolved_tab) AS status_label
                    FROM external_status_mappings esm
                    LEFT JOIN jantrar_order_statuses jos ON jos.id = esm.jantrar_status_id
                    WHERE UPPER(TRIM(esm.source_system)) = UPPER(TRIM(COALESCE(wo.source_system, 'JIREH_SPS')))
                      AND UPPER(TRIM(esm.external_status_name)) = UPPER(TRIM(wo.jireh_official_status))
                    LIMIT 1
                ) st ON TRUE
                LEFT JOIN technicians t ON t.id = wo.scheduled_technician_id
                LEFT JOIN contractors c1 ON c1.id = t.contractor_id
                LEFT JOIN technicians jt ON jt.id = wo.resolved_jireh_tech_id
                LEFT JOIN contractors c2 ON c2.id = jt.contractor_id
                LEFT JOIN LATERAL (
                    SELECT s.name
                    FROM jireh_colonia_sectors jcs
                    JOIN sectors s ON s.id = jcs.sector_id
                    WHERE UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(wo.colonia))
                    ORDER BY jcs.updated_at DESC
                    LIMIT 1
                ) sec ON TRUE
                WHERE NOT wo.is_excluded_from_ense
                  AND COALESCE(otc.is_ense_applicable, TRUE)
                  AND NULLIF(TRIM(wo.customer_code), '') IS NOT NULL
                  {canceled_clause}
                  {base_clause}
                  {fetch_date_clause}
            ),
            anchor_customers AS (
                SELECT DISTINCT UPPER(TRIM(customer_code)) AS norm_code
                FROM scoped_orders
                WHERE in_selected_period
            ),
            multi_customers AS (
                SELECT UPPER(TRIM(so.customer_code)) AS norm_code
                FROM scoped_orders so
                JOIN anchor_customers ac ON ac.norm_code = UPPER(TRIM(so.customer_code))
                GROUP BY UPPER(TRIM(so.customer_code))
                HAVING COUNT(*) > 1
            )
            SELECT
                so.id, so.customer_code, so.customer_name, so.sequential, so.order_type,
                so.resolved_category, so.resolved_tab, so.status_label, so.source_system,
                so.base_name, so.sector_name, so.colonia, so.effective_start_date, so.effective_end_date,
                so.origin_registered_at, so.jireh_completed_at, so.tech_name, so.tech_norm_key,
                so.contractor_name, so.notes_summary, so.counts_toward_quota, so.warranty_audit_status,
                so.warranty_audit_notes, so.warranty_audited_at, so.is_catalog_warranty, so.version
            FROM scoped_orders so
            JOIN anchor_customers ac ON ac.norm_code = UPPER(TRIM(so.customer_code))
            LEFT JOIN multi_customers mc ON mc.norm_code = UPPER(TRIM(so.customer_code))
            WHERE mc.norm_code IS NOT NULL
               OR (so.is_catalog_warranty AND so.in_selected_period)
               OR (so.warranty_audit_status <> 'SIN_REVISAR' AND so.in_selected_period)
            ORDER BY UPPER(TRIM(so.customer_code)) ASC, so.sort_ts ASC, so.internal_number ASC, so.id ASC
            "#,
        );
        let rows: Vec<RecurrenceRawOrderRow> =
            crate::db::apply_dyn_binds_as(sqlx::query_as(&query_str), rec_binds.values())
                .fetch_all(pool)
                .await
                .map_err(|e| crate::errors::db_err("ref orders", e))?;

        let mut actor_binds = crate::db::DynBindList::starting_at(1);
        let actor_base_clause = build_scoped_wo_clause(
            &mut actor_binds,
            params.bases.as_deref(),
            params.base_mode.as_deref(),
            params.base.as_deref(),
            auth_user,
        );
        let actor_date_clause = build_date_clause(
            &mut actor_binds,
            params.date_from.as_deref(),
            params.date_to.as_deref(),
            params.month.as_deref(),
        );
        let actor_query_str = format!(
            r#"
            WITH actor_base AS (
                SELECT
                    COALESCE(c1.id, c2.id) AS contractor_id,
                    COALESCE(c1.name, c2.name, 'Sin Proveedor / Técnico sin vincular') AS contractor_name,
                    COALESCE(wo.scheduled_technician_id, wo.resolved_jireh_tech_id) AS tech_id,
                    COALESCE(t.full_name, jt.full_name, NULLIF(TRIM(wo.jireh_official_tech), ''), 'Sin Técnico Asignado') AS tech_name,
                    (
                        UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.resolved_category), ''), NULLIF(TRIM(otc.operation_category), ''), ''))) = 'GARANTIA_DE_SERVICIOS'
                        OR COALESCE(
                            UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.resolved_category), ''), NULLIF(TRIM(otc.operation_category), ''), ''))) = ANY(COALESCE(c1.warranty_category_codes, c2.warranty_category_codes, ARRAY[]::text[])),
                            FALSE
                        )
                    ) AS is_catalog_warranty,
                    UPPER(TRIM(COALESCE(wo.warranty_audit_status, 'SIN_REVISAR'))) AS audit_status,
                    COALESCE(wo.counts_toward_quota, TRUE) AS counts_toward_quota
                FROM work_orders wo
                LEFT JOIN bases b ON b.id = wo.base_id
                LEFT JOIN LATERAL (
                    SELECT operation_category, is_ense_applicable
                    FROM order_type_configs
                    WHERE UPPER(TRIM(name)) = UPPER(TRIM(wo.order_type))
                    ORDER BY is_ense_applicable DESC, id ASC
                    LIMIT 1
                ) otc ON TRUE
                LEFT JOIN technicians t ON t.id = wo.scheduled_technician_id
                LEFT JOIN contractors c1 ON c1.id = t.contractor_id
                LEFT JOIN technicians jt ON jt.id = wo.resolved_jireh_tech_id
                LEFT JOIN contractors c2 ON c2.id = jt.contractor_id
                WHERE NOT wo.is_excluded_from_ense
                  AND COALESCE(otc.is_ense_applicable, TRUE)
                  {canceled_clause}
                  {actor_base_clause}
                  {actor_date_clause}
            )
            SELECT
                contractor_id,
                contractor_name,
                tech_id,
                tech_name,
                COUNT(*)::bigint AS total_active_orders,
                COUNT(*) FILTER (WHERE NOT is_catalog_warranty AND audit_status <> 'GARANTIA_OCULTA')::bigint AS regular_orders,
                COUNT(*) FILTER (WHERE is_catalog_warranty AND audit_status = 'NO_APLICA')::bigint AS rejected_warranties_added,
                COUNT(*) FILTER (WHERE is_catalog_warranty AND (audit_status IN ('CONFIRMADA', 'GARANTIA_OCULTA') OR (audit_status <> 'NO_APLICA' AND NOT counts_toward_quota)))::bigint AS confirmed_warranties,
                COUNT(*) FILTER (WHERE is_catalog_warranty AND audit_status NOT IN ('NO_APLICA', 'CONFIRMADA', 'GARANTIA_OCULTA') AND counts_toward_quota)::bigint AS pending_catalog_warranties,
                COUNT(*) FILTER (WHERE NOT is_catalog_warranty AND audit_status = 'GARANTIA_OCULTA')::bigint AS hidden_warranties_deducted
            FROM actor_base
            GROUP BY contractor_id, contractor_name, tech_id, tech_name
            "#,
        );
        let actor_rows: Vec<WarrantyActorAggRow> =
            crate::db::apply_dyn_binds_as(sqlx::query_as(&actor_query_str), actor_binds.values())
                .fetch_all(pool)
                .await
                .map_err(|e| crate::errors::db_err("ref actors", e))?;

        Ok(build_customer_recurrence_analytics(
            rows,
            &actor_rows,
            &cat_meta,
            &warranty_cfg.policy,
            &warranty_cfg.rules,
            RecurrenceFilterOptions {
                period_start,
                period_end,
                include_canceled,
                from_cat_filter: params.from_categories.as_deref().or(params.from_category.as_deref()),
                from_mode_filter: params.from_mode.as_deref(),
                to_cat_filter: params.to_categories.as_deref().or(params.to_category.as_deref()),
                to_mode_filter: params.to_mode.as_deref(),
                max_days_filter: params.max_days,
                early_addition_only,
                early_addition_days,
                search_filter: params.search.as_deref(),
                limit,
            },
        ))
    }

    #[tokio::test]
    async fn recurrence_5c_matches_reference_engine_across_all_edge_cases() {
        dotenvy::dotenv().ok();
        let url = std::env::var("TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .expect("TEST_DATABASE_URL o DATABASE_URL requerida");
        let pool = Arc::new(
            sqlx::postgres::PgPoolOptions::new()
                .max_connections(4)
                .connect(&url)
                .await
                .expect("connect pool"),
        );
        crate::db::run_migrations(pool.as_ref())
            .await
            .expect("migrations");

        let tag = Uuid::new_v4().simple().to_string()[..8].to_uppercase();
        let b1_id = Uuid::new_v4();
        let b2_id = Uuid::new_v4();
        let c1_id = Uuid::new_v4();
        let c2_id = Uuid::new_v4();
        let t1_id = Uuid::new_v4();
        let t2_id = Uuid::new_v4();
        let sec_id = Uuid::new_v4();
        let jos_id = Uuid::new_v4();
        let b1_code = format!("R5B1{}", &tag[..4]);
        let b2_code = format!("R5B2{}", &tag[..4]);
        let sys1 = format!("R5SYS1_{}", tag);
        let sys2 = format!("R5SYS2_{}", tag);
        let ot_rep = format!("OT_5C_REP_{}", tag);
        let ot_nonense = format!("OT_5C_NONENSE_{}", tag);
        let ot_cwar = format!("OT_5C_CWAR_{}", tag);
        let cust_var_code = format!("GARANTIA_EXTRA_{}", tag);
        let colonia = format!("COL_5C_{}", tag);
        let cust_pref = format!("R5C_{}_", tag);
        let mut inserted_wo_ids: Vec<Uuid> = Vec::new();

        let test_res: Result<(), String> = async {
            sqlx::query("INSERT INTO bases (id, code, name, is_active) VALUES ($1, $2, $3, TRUE), ($4, $5, $6, TRUE)")
                .bind(b1_id)
                .bind(&b1_code)
                .bind(format!("Base 5C Uno {}", tag))
                .bind(b2_id)
                .bind(&b2_code)
                .bind(format!("Base 5C Dos {}", tag))
                .execute(pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;

            sqlx::query("INSERT INTO contractors (id, name, is_active, default_daily_limit, warranty_category_codes) VALUES ($1, $2, TRUE, 20, $3), ($4, $5, TRUE, 20, ARRAY[]::text[])")
                .bind(c1_id)
                .bind(format!("CONTR_5C_1_{}", tag))
                .bind(vec![cust_var_code.clone()])
                .bind(c2_id)
                .bind(format!("CONTR_5C_2_{}", tag))
                .execute(pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;

            sqlx::query("INSERT INTO technicians (id, code, full_name, base_id, contractor_id, is_active) VALUES ($1, $2, $3, $4, $5, TRUE), ($6, $7, $8, $9, $10, TRUE)")
                .bind(t1_id)
                .bind(format!("5CT1{}", &tag[..4]))
                .bind(format!("Tech 5C Uno {}", tag))
                .bind(b1_id)
                .bind(c1_id)
                .bind(t2_id)
                .bind(format!("5CT2{}", &tag[..4]))
                .bind(format!("Tech 5C Dos {}", tag))
                .bind(b2_id)
                .bind(c2_id)
                .execute(pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;

            sqlx::query("INSERT INTO sectors (id, name, code, base_id, is_active) VALUES ($1, $2, $3, $4, TRUE)")
                .bind(sec_id)
                .bind(format!("SECTOR_5C_{}", tag))
                .bind(format!("S5C{}", &tag[..4]))
                .bind(b1_id)
                .execute(pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;

            sqlx::query("INSERT INTO jireh_colonia_sectors (colonia_name, sector_id) VALUES ($1, $2)")
                .bind(&colonia)
                .bind(sec_id)
                .execute(pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;

            sqlx::query("INSERT INTO order_type_configs (name, is_ense_applicable, operation_category) VALUES ($1, TRUE, 'REPARACION'), ($2, FALSE, 'REPARACION'), ($3, TRUE, $4)")
                .bind(&ot_rep)
                .bind(&ot_nonense)
                .bind(&ot_cwar)
                .bind(&cust_var_code)
                .execute(pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;

            sqlx::query("INSERT INTO jantrar_order_statuses (id, code, name, color_hex, target_tab, is_system, sort_order) VALUES ($1, $2, $3, '#0080FF', 'ABIERTA', FALSE, 99)")
                .bind(jos_id)
                .bind(format!("ST5C_{}", tag))
                .bind(format!("Estado 5C {}", tag))
                .execute(pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;

            sqlx::query("INSERT INTO external_status_mappings (source_system, external_status_name, jantrar_status_id, operational_category) VALUES ($1, $2, $3, 'ABIERTA')")
                .bind(&sys1)
                .bind(format!("RAW_ST_{}", tag))
                .bind(jos_id)
                .execute(pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;

            struct WoSeed<'a> {
                cust_code: Option<String>,
                cust_name: Option<String>,
                seq: &'a str,
                ot: &'a str,
                res_cat: Option<&'a str>,
                tab: &'a str,
                sys: &'a str,
                base_id: Uuid,
                dt: &'a str,
                comp_dt: Option<&'a str>,
                sched_t: Option<Uuid>,
                jireh_t: Option<Uuid>,
                jireh_raw_t: Option<&'a str>,
                audit_st: &'a str,
                counts_quota: bool,
                notes: Option<&'a str>,
                reason: Option<&'a str>,
                excl: bool,
                colonia_v: Option<&'a str>,
            }

            let mut seeds: Vec<WoSeed> = vec![
                // 1) Null resolved_category & null resolved_sector_id + mixed case cust_code + early ADICION->REPARACION + notes/reason
                WoSeed {
                    cust_code: Some(format!("{}nullcat_{}", cust_pref.to_lowercase(), tag)),
                    cust_name: None,
                    seq: "NC1",
                    ot: &ot_rep,
                    res_cat: None,
                    tab: "EJECUTADA",
                    sys: &sys1,
                    base_id: b1_id,
                    dt: "2026-12-01",
                    comp_dt: Some("2026-12-01"),
                    sched_t: Some(t1_id),
                    jireh_t: None,
                    jireh_raw_t: None,
                    audit_st: "SIN_REVISAR",
                    counts_quota: true,
                    notes: Some("Revision en campo"),
                    reason: None,
                    excl: false,
                    colonia_v: Some(&colonia),
                },
                WoSeed {
                    cust_code: Some(format!("{}NULLCAT_{}", cust_pref, tag)),
                    cust_name: Some(format!("Cliente NullCat {}", tag)),
                    seq: "NC2",
                    ot: "OT_ADICION",
                    res_cat: Some("ADICION"),
                    tab: "EJECUTADA",
                    sys: &sys1,
                    base_id: b1_id,
                    dt: "2026-12-02",
                    comp_dt: Some("2026-12-02"),
                    sched_t: Some(t1_id),
                    jireh_t: None,
                    jireh_raw_t: None,
                    audit_st: "SIN_REVISAR",
                    counts_quota: true,
                    notes: Some("Instalacion punto extra"),
                    reason: Some("cable roto"),
                    excl: false,
                    colonia_v: None,
                },
                WoSeed {
                    cust_code: Some(format!("{}NULLCAT_{}", cust_pref, tag)),
                    cust_name: Some(format!("Cliente NullCat {}", tag)),
                    seq: "NC3",
                    ot: &ot_rep,
                    res_cat: Some("REPARACION"),
                    tab: "ABIERTA",
                    sys: &sys1,
                    base_id: b1_id,
                    dt: "2026-12-03",
                    comp_dt: None,
                    sched_t: Some(t1_id),
                    jireh_t: None,
                    jireh_raw_t: None,
                    audit_st: "SIN_REVISAR",
                    counts_quota: true,
                    notes: None,
                    reason: Some("Sin senal"),
                    excl: false,
                    colonia_v: None,
                },
                // 2) Cross-month PREV_REFERENCE + POST_CONTINUATION + jt vs t precedence + canceled
                WoSeed {
                    cust_code: Some(format!("{}CROSS_{}", cust_pref, tag)),
                    cust_name: Some("Cliente CrossMonth".to_string()),
                    seq: "CR1",
                    ot: "OT_INST",
                    res_cat: Some("INSTALACION"),
                    tab: "EJECUTADA",
                    sys: &sys1,
                    base_id: b1_id,
                    dt: "2026-11-28",
                    comp_dt: Some("2026-11-28"),
                    sched_t: Some(t1_id),
                    jireh_t: Some(t2_id),
                    jireh_raw_t: None,
                    audit_st: "SIN_REVISAR",
                    counts_quota: true,
                    notes: None,
                    reason: None,
                    excl: false,
                    colonia_v: None,
                },
                WoSeed {
                    cust_code: Some(format!("{}CROSS_{}", cust_pref, tag)),
                    cust_name: Some("Cliente CrossMonth".to_string()),
                    seq: "CR2",
                    ot: &ot_rep,
                    res_cat: Some("REPARACION"),
                    tab: "EJECUTADA",
                    sys: &sys1,
                    base_id: b2_id,
                    dt: "2026-12-10",
                    comp_dt: Some("2026-12-10"),
                    sched_t: Some(t1_id),
                    jireh_t: Some(t2_id),
                    jireh_raw_t: None,
                    audit_st: "GARANTIA_OCULTA",
                    counts_quota: true,
                    notes: Some("Garantia oculta confirmada"),
                    reason: None,
                    excl: false,
                    colonia_v: None,
                },
                WoSeed {
                    cust_code: Some(format!("{}CROSS_{}", cust_pref, tag)),
                    cust_name: Some("Cliente CrossMonth".to_string()),
                    seq: "CR_CANC",
                    ot: &ot_rep,
                    res_cat: Some("REPARACION"),
                    tab: "ANULADA",
                    sys: &sys1,
                    base_id: b2_id,
                    dt: "2026-12-12",
                    comp_dt: None,
                    sched_t: None,
                    jireh_t: None,
                    jireh_raw_t: Some("TECH_RAW_CROSS"),
                    audit_st: "SIN_REVISAR",
                    counts_quota: true,
                    notes: None,
                    reason: None,
                    excl: false,
                    colonia_v: None,
                },
                WoSeed {
                    cust_code: Some(format!("{}CROSS_{}", cust_pref, tag)),
                    cust_name: Some("Cliente CrossMonth".to_string()),
                    seq: "CR3",
                    ot: &ot_rep,
                    res_cat: Some("REPARACION"),
                    tab: "ABIERTA",
                    sys: &sys2,
                    base_id: b2_id,
                    dt: "2027-01-02",
                    comp_dt: None,
                    sched_t: Some(t2_id),
                    jireh_t: None,
                    jireh_raw_t: None,
                    audit_st: "DESCARTADA_SOSPECHA",
                    counts_quota: true,
                    notes: None,
                    reason: None,
                    excl: false,
                    colonia_v: None,
                },
                // 3) Audit states + custom contractor warranty category + counts_toward_quota=false
                WoSeed {
                    cust_code: Some(format!("{}AUDIT_{}", cust_pref, tag)),
                    cust_name: Some("Cliente Audit States".to_string()),
                    seq: "AU1",
                    ot: &ot_rep,
                    res_cat: Some("REPARACION"),
                    tab: "EJECUTADA",
                    sys: &sys2,
                    base_id: b2_id,
                    dt: "2026-12-04",
                    comp_dt: Some("2026-12-04"),
                    sched_t: Some(t1_id),
                    jireh_t: None,
                    jireh_raw_t: None,
                    audit_st: "SIN_REVISAR",
                    counts_quota: true,
                    notes: None,
                    reason: None,
                    excl: false,
                    colonia_v: None,
                },
                WoSeed {
                    cust_code: Some(format!("{}AUDIT_{}", cust_pref, tag)),
                    cust_name: Some("Cliente Audit States".to_string()),
                    seq: "AU2",
                    ot: &ot_cwar,
                    res_cat: None,
                    tab: "EJECUTADA",
                    sys: &sys1,
                    base_id: b1_id,
                    dt: "2026-12-08",
                    comp_dt: Some("2026-12-08"),
                    sched_t: Some(t1_id),
                    jireh_t: None,
                    jireh_raw_t: None,
                    audit_st: "NO_APLICA",
                    counts_quota: true,
                    notes: Some("Rechazada"),
                    reason: None,
                    excl: false,
                    colonia_v: None,
                },
                WoSeed {
                    cust_code: Some(format!("{}AUDIT_{}", cust_pref, tag)),
                    cust_name: Some("Cliente Audit States".to_string()),
                    seq: "AU3",
                    ot: "GARANTIA_STD",
                    res_cat: Some("GARANTIA_DE_SERVICIOS"),
                    tab: "ABIERTA",
                    sys: &sys2,
                    base_id: b2_id,
                    dt: "2026-12-11",
                    comp_dt: None,
                    sched_t: Some(t2_id),
                    jireh_t: None,
                    jireh_raw_t: None,
                    audit_st: "SIN_REVISAR",
                    counts_quota: false,
                    notes: None,
                    reason: None,
                    excl: false,
                    colonia_v: None,
                },
                // 4) Single-order customers & empty customer_code & non-ENSE / is_excluded_from_ense
                WoSeed {
                    cust_code: Some(format!("{}SING_NORM_{}", cust_pref, tag)),
                    cust_name: Some("Single Normal".to_string()),
                    seq: "SN1",
                    ot: &ot_rep,
                    res_cat: Some("REPARACION"),
                    tab: "ABIERTA",
                    sys: &sys1,
                    base_id: b1_id,
                    dt: "2026-12-05",
                    comp_dt: None,
                    sched_t: Some(t1_id),
                    jireh_t: None,
                    jireh_raw_t: None,
                    audit_st: "SIN_REVISAR",
                    counts_quota: true,
                    notes: None,
                    reason: None,
                    excl: false,
                    colonia_v: None,
                },
                WoSeed {
                    cust_code: Some(format!("{}SING_WAR_{}", cust_pref, tag)),
                    cust_name: Some("Single Warranty".to_string()),
                    seq: "SW1",
                    ot: "GARANTIA_STD",
                    res_cat: Some("GARANTIA_DE_SERVICIOS"),
                    tab: "ABIERTA",
                    sys: &sys1,
                    base_id: b1_id,
                    dt: "2026-12-06",
                    comp_dt: None,
                    sched_t: None,
                    jireh_t: None,
                    jireh_raw_t: Some("RAW_UNLINKED_TECH"),
                    audit_st: "SIN_REVISAR",
                    counts_quota: true,
                    notes: None,
                    reason: None,
                    excl: false,
                    colonia_v: None,
                },
                WoSeed {
                    cust_code: Some(format!("{}SING_NORM2_{}", cust_pref, tag)),
                    cust_name: Some("Single Unlinked Contractor".to_string()),
                    seq: "EC1",
                    ot: &ot_rep,
                    res_cat: Some("REPARACION"),
                    tab: "EJECUTADA",
                    sys: &sys1,
                    base_id: b1_id,
                    dt: "2026-12-07",
                    comp_dt: Some("2026-12-07"),
                    sched_t: None,
                    jireh_t: None,
                    jireh_raw_t: None,
                    audit_st: "SIN_REVISAR",
                    counts_quota: true,
                    notes: None,
                    reason: None,
                    excl: false,
                    colonia_v: None,
                },
                WoSeed {
                    cust_code: Some(format!("{}SING_WAR2_{}", cust_pref, tag)),
                    cust_name: None,
                    seq: "EC2",
                    ot: &ot_rep,
                    res_cat: Some("GARANTIA_DE_SERVICIOS"),
                    tab: "ABIERTA",
                    sys: &sys2,
                    base_id: b2_id,
                    dt: "2026-12-07",
                    comp_dt: None,
                    sched_t: Some(t2_id),
                    jireh_t: None,
                    jireh_raw_t: None,
                    audit_st: "CONFIRMADA",
                    counts_quota: true,
                    notes: None,
                    reason: None,
                    excl: false,
                    colonia_v: None,
                },
                WoSeed {
                    cust_code: Some(format!("{}EXCL_{}", cust_pref, tag)),
                    cust_name: Some("Excluded".to_string()),
                    seq: "EX1",
                    ot: &ot_nonense,
                    res_cat: Some("REPARACION"),
                    tab: "ABIERTA",
                    sys: &sys1,
                    base_id: b1_id,
                    dt: "2026-12-09",
                    comp_dt: None,
                    sched_t: Some(t1_id),
                    jireh_t: None,
                    jireh_raw_t: None,
                    audit_st: "SIN_REVISAR",
                    counts_quota: true,
                    notes: None,
                    reason: None,
                    excl: false,
                    colonia_v: None,
                },
                WoSeed {
                    cust_code: Some(format!("{}EXCL_{}", cust_pref, tag)),
                    cust_name: Some("Excluded".to_string()),
                    seq: "EX2",
                    ot: &ot_rep,
                    res_cat: Some("REPARACION"),
                    tab: "ABIERTA",
                    sys: &sys1,
                    base_id: b1_id,
                    dt: "2026-12-10",
                    comp_dt: None,
                    sched_t: Some(t1_id),
                    jireh_t: None,
                    jireh_raw_t: None,
                    audit_st: "SIN_REVISAR",
                    counts_quota: true,
                    notes: None,
                    reason: None,
                    excl: true,
                    colonia_v: None,
                },
            ];

            // Add 14 customers tied at 2 orders / 2 days gap + same timestamp ties to test LIMIT=10 determinism
            for i in 1..=14 {
                let ccode = format!("{}TIE_{:02}_{}", cust_pref, i, tag);
                seeds.push(WoSeed {
                    cust_code: Some(ccode.clone()),
                    cust_name: Some(format!("Cliente Tie {:02}", i)),
                    seq: "T1",
                    ot: &ot_rep,
                    res_cat: Some("REPARACION"),
                    tab: "EJECUTADA",
                    sys: &sys1,
                    base_id: b1_id,
                    dt: "2026-12-10",
                    comp_dt: Some("2026-12-10"),
                    sched_t: Some(t1_id),
                    jireh_t: None,
                    jireh_raw_t: None,
                    audit_st: "SIN_REVISAR",
                    counts_quota: true,
                    notes: None,
                    reason: None,
                    excl: false,
                    colonia_v: None,
                });
                seeds.push(WoSeed {
                    cust_code: Some(ccode),
                    cust_name: Some(format!("Cliente Tie {:02}", i)),
                    seq: "T2",
                    ot: &ot_rep,
                    res_cat: Some("REPARACION"),
                    tab: "ABIERTA",
                    sys: &sys1,
                    base_id: b1_id,
                    dt: "2026-12-12",
                    comp_dt: None,
                    sched_t: Some(t1_id),
                    jireh_t: None,
                    jireh_raw_t: None,
                    audit_st: "SIN_REVISAR",
                    counts_quota: true,
                    notes: None,
                    reason: None,
                    excl: false,
                    colonia_v: None,
                });
            }

            let raw_st_val = format!("RAW_ST_{}", tag);
            for s in seeds {
                let wid = Uuid::new_v4();
                inserted_wo_ids.push(wid);
                sqlx::query(
                    r#"
                    INSERT INTO work_orders (
                        id, customer_code, customer_name, sequential, order_type,
                        resolved_category, resolved_tab, jireh_official_status, source_system, base_id,
                        colonia, order_date, origin_registered_at, jireh_completed_at,
                        scheduled_technician_id, resolved_jireh_tech_id, jireh_official_tech,
                        warranty_audit_status, counts_toward_quota, origin_notes, order_reason,
                        is_excluded_from_ense, created_at, updated_at
                    ) VALUES (
                        $1, $2, $3, $4, $5,
                        $6, $7, $8, $9, $10,
                        $11, $12::date, ($12 || 'T10:00:00Z')::timestamptz,
                        CASE WHEN $13::text IS NOT NULL THEN ($13 || 'T18:00:00Z')::timestamptz ELSE NULL END,
                        $14, $15, $16,
                        $17, $18, $19, $20,
                        $21, ($12 || 'T10:00:00Z')::timestamptz, ($12 || 'T10:00:00Z')::timestamptz
                    )
                    "#,
                )
                .bind(wid)
                .bind(s.cust_code)
                .bind(s.cust_name)
                .bind(s.seq)
                .bind(s.ot)
                .bind(s.res_cat)
                .bind(s.tab)
                .bind(&raw_st_val)
                .bind(s.sys)
                .bind(s.base_id)
                .bind(s.colonia_v)
                .bind(s.dt)
                .bind(s.comp_dt)
                .bind(s.sched_t)
                .bind(s.jireh_t)
                .bind(s.jireh_raw_t)
                .bind(s.audit_st)
                .bind(s.counts_quota)
                .bind(s.notes)
                .bind(s.reason)
                .bind(s.excl)
                .execute(pool.as_ref())
                .await
                .map_err(|e| format!("insert test wo: {}", e))?;
            }

            let global_user = AuthenticatedUser {
                session_id: Uuid::nil(),
                user_id: Uuid::nil(),
                username: "parity_admin".to_string(),
                full_name: "Parity Admin".to_string(),
                role_id: Uuid::nil(),
                role_code: "GERENCIA_ENSE".to_string(),
                role_name: "Gerencia ENSE".to_string(),
                department: "Operaciones".to_string(),
                hierarchy_rank: 100,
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
                permissions: serde_json::json!({
                    "can_view_dashboard": true,
                    "can_view_dashboard_recurrence": true,
                    "can_view_dashboard_warranties": true
                }),
                resolved_flags: None,
            };

            let scoped_user = AuthenticatedUser {
                all_bases: false,
                allowed_base_ids: vec![b1_id],
                all_systems: false,
                allowed_system_codes: vec![sys1.clone()],
                ..global_user.clone()
            };

            let mk_params = || DashboardCustomerRecurrenceQueryParams {
                base: None,
                bases: None,
                base_mode: None,
                date_from: None,
                date_to: None,
                month: None,
                include_canceled: None,
                from_category: None,
                from_categories: None,
                from_mode: None,
                to_category: None,
                to_categories: None,
                to_mode: None,
                max_days: None,
                early_addition_only: None,
                early_addition_days: None,
                search: None,
                limit: Some(50),
            };

            let variants: Vec<(&str, AuthenticatedUser, DashboardCustomerRecurrenceQueryParams)> = vec![
                ("full_global", global_user.clone(), mk_params()),
                (
                    "month_dec_limit10_ties",
                    global_user.clone(),
                    DashboardCustomerRecurrenceQueryParams {
                        month: Some("2026-12".to_string()),
                        limit: Some(10),
                        ..mk_params()
                    },
                ),
                (
                    "month_dec_early_add_false",
                    global_user.clone(),
                    DashboardCustomerRecurrenceQueryParams {
                        month: Some("2026-12".to_string()),
                        early_addition_only: Some(false),
                        ..mk_params()
                    },
                ),
                (
                    "date_range_cat_filter",
                    global_user.clone(),
                    DashboardCustomerRecurrenceQueryParams {
                        date_from: Some("2026-12-01".to_string()),
                        date_to: Some("2026-12-31".to_string()),
                        from_categories: Some("ADICION,REPARACION".to_string()),
                        from_mode: Some("include".to_string()),
                        max_days: Some(15),
                        ..mk_params()
                    },
                ),
                (
                    "exclude_from_cat_with_canceled",
                    global_user.clone(),
                    DashboardCustomerRecurrenceQueryParams {
                        include_canceled: Some(true),
                        from_categories: Some("ADICION".to_string()),
                        from_mode: Some("exclude".to_string()),
                        to_categories: Some("REPARACION".to_string()),
                        ..mk_params()
                    },
                ),
                (
                    "search_reason_cable_roto",
                    global_user.clone(),
                    DashboardCustomerRecurrenceQueryParams {
                        search: Some("cable roto".to_string()),
                        ..mk_params()
                    },
                ),
                (
                    "search_nullcat_mixed_case",
                    global_user.clone(),
                    DashboardCustomerRecurrenceQueryParams {
                        search: Some("nullcat".to_string()),
                        ..mk_params()
                    },
                ),
                (
                    "scoped_user_with_bases_param",
                    scoped_user,
                    DashboardCustomerRecurrenceQueryParams {
                        bases: Some(b1_code.clone()),
                        month: Some("2026-12".to_string()),
                        ..mk_params()
                    },
                ),
            ];

            for (label, user, params) in variants {
                let ref_resp =
                    get_dashboard_customer_recurrence_reference_for_test(pool.as_ref(), &user, &params)
                        .await
                        .map_err(|e| format!("ref variant {} failed: {:?}", label, e))?;
                let Json(new_resp) = get_dashboard_customer_recurrence(
                    State(Some(pool.clone())),
                    Extension(user),
                    Query(params),
                )
                .await
                .map_err(|e| format!("5c variant {} failed: {:?}", label, e))?;

                let ref_json = serde_json::to_value(&ref_resp).map_err(|e| e.to_string())?;
                let new_json = serde_json::to_value(&new_resp).map_err(|e| e.to_string())?;
                if ref_json != new_json {
                    return Err(format!(
                        "Paridad 5C falló en variante '{}'.\nRef summary: {:?}\nNew summary: {:?}\nRef custs: {}\nNew custs: {}",
                        label,
                        ref_resp.warranty_audit.summary,
                        new_resp.warranty_audit.summary,
                        ref_resp.customers.len(),
                        new_resp.customers.len(),
                    ));
                }
            }

            Ok(())
        }
        .await;

        let _ = sqlx::query("DELETE FROM work_orders WHERE id = ANY($1)")
            .bind(&inserted_wo_ids)
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM external_status_mappings WHERE source_system = $1")
            .bind(&sys1)
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM jantrar_order_statuses WHERE id = $1")
            .bind(jos_id)
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM order_type_configs WHERE name = ANY($1)")
            .bind(vec![ot_rep, ot_nonense, ot_cwar])
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM jireh_colonia_sectors WHERE colonia_name = $1")
            .bind(&colonia)
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM sectors WHERE id = $1")
            .bind(sec_id)
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM technicians WHERE id = ANY($1)")
            .bind(vec![t1_id, t2_id])
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM contractors WHERE id = ANY($1)")
            .bind(vec![c1_id, c2_id])
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM bases WHERE id = ANY($1)")
            .bind(vec![b1_id, b2_id])
            .execute(pool.as_ref())
            .await;

        if let Err(e) = test_res {
            panic!("{}", e);
        }
    }

    #[tokio::test]
    async fn concurrent_recurrence_phase1_phase2_snapshot_consistency() {
        dotenvy::dotenv().ok();
        let url = std::env::var("TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .expect("TEST_DATABASE_URL o DATABASE_URL requerida");
        let pool = Arc::new(
            sqlx::postgres::PgPoolOptions::new()
                .max_connections(8)
                .connect(&url)
                .await
                .expect("connect pool"),
        );
        crate::db::run_migrations(pool.as_ref())
            .await
            .expect("migrations");

        let tag = Uuid::new_v4().simple().to_string()[..8].to_uppercase();
        let base_id = Uuid::new_v4();
        let cust_code = format!("SNAP_{}", tag);
        let wo1_id = Uuid::new_v4();
        let wo2_id = Uuid::new_v4();

        let res: Result<(), String> = async {
            sqlx::query("INSERT INTO bases (id, code, name, is_active) VALUES ($1, $2, $3, TRUE)")
                .bind(base_id)
                .bind(format!("SN{}", &tag[..4]))
                .bind(format!("Base Snap {}", tag))
                .execute(pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;

            for (wid, seq, dt, tab) in [
                (wo1_id, "S1", "2026-12-10", "EJECUTADA"),
                (wo2_id, "S2", "2026-12-12", "ABIERTA"),
            ] {
                sqlx::query(
                    r#"
                    INSERT INTO work_orders (
                        id, customer_code, customer_name, sequential, order_type,
                        resolved_category, resolved_tab, source_system, base_id,
                        order_date, origin_registered_at,
                        jireh_completed_at, warranty_audit_status, counts_toward_quota,
                        warranty_audit_notes, is_excluded_from_ense, created_at, updated_at
                    ) VALUES (
                        $1, $2, 'Snapshot Cust', $3, 'REPARACION',
                        'REPARACION', $4, 'JIREH_SPS', $5,
                        $6::date, ($6 || 'T10:00:00Z')::timestamptz,
                        CASE WHEN $4 = 'EJECUTADA' THEN ($6 || 'T18:00:00Z')::timestamptz ELSE NULL END,
                        'SIN_REVISAR', TRUE, 'initial_note', FALSE,
                        ($6 || 'T10:00:00Z')::timestamptz, ($6 || 'T10:00:00Z')::timestamptz
                    )
                    "#,
                )
                .bind(wid)
                .bind(&cust_code)
                .bind(seq)
                .bind(tab)
                .bind(base_id)
                .bind(dt)
                .execute(pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;
            }

            let user = AuthenticatedUser {
                session_id: Uuid::nil(),
                user_id: Uuid::nil(),
                username: "snap_admin".to_string(),
                full_name: "Snap Admin".to_string(),
                role_id: Uuid::nil(),
                role_code: "GERENCIA_ENSE".to_string(),
                role_name: "Gerencia ENSE".to_string(),
                department: "Operaciones".to_string(),
                hierarchy_rank: 100,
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
                permissions: serde_json::json!({
                    "can_view_dashboard": true,
                    "can_view_dashboard_recurrence": true,
                    "can_view_dashboard_warranties": true
                }),
                resolved_flags: None,
            };

            let mut params = DashboardCustomerRecurrenceQueryParams {
                base: None,
                bases: Some(format!("SN{}", &tag[..4])),
                base_mode: None,
                date_from: None,
                date_to: None,
                month: Some("2026-12".to_string()),
                include_canceled: None,
                from_category: None,
                from_categories: None,
                from_mode: None,
                to_category: None,
                to_categories: None,
                to_mode: None,
                max_days: None,
                early_addition_only: None,
                early_addition_days: None,
                search: None,
                limit: Some(50),
            };
            let p_mut = pool.clone();
            let stop_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let stop_w = stop_flag.clone();
            let mutator = tokio::spawn(async move {
                let mut iter = 0u32;
                while !stop_w.load(std::sync::atomic::Ordering::Relaxed) && iter < 40 {
                    iter += 1;
                    let note = if iter % 2 == 1 { "mutated_note" } else { "initial_note" };
                    let st = if iter % 2 == 1 { "GARANTIA_OCULTA" } else { "SIN_REVISAR" };
                    let _ = sqlx::query(
                        "UPDATE work_orders SET warranty_audit_status = $1, warranty_audit_notes = $2, updated_at = NOW() WHERE id = $3",
                    )
                    .bind(st)
                    .bind(note)
                    .bind(wo2_id)
                    .execute(p_mut.as_ref())
                    .await;
                    tokio::time::sleep(std::time::Duration::from_millis(2)).await;
                }
            });

            for _ in 0..12 {
                let Json(resp) = get_dashboard_customer_recurrence(
                    State(Some(pool.clone())),
                    Extension(user.clone()),
                    Query(params.clone()),
                )
                .await
                .map_err(|e| format!("snapshot read failed: {:?}", e))?;

                if let Some(cust) = resp.customers.iter().find(|c| c.customer_code == cust_code) {
                    let ord2 = cust
                        .orders
                        .iter()
                        .find(|o| o.id == wo2_id)
                        .ok_or("wo2 debe existir consistentemente en hydrated orders")?;
                    // Invariant under REPEATABLE READ: Phase 1 audit_status & Phase 2 notes/version ALWAYS from same commit!
                    match (ord2.warranty_audit_status.as_str(), ord2.warranty_audit_notes.as_deref()) {
                        ("SIN_REVISAR", Some("initial_note"))
                        | ("GARANTIA_OCULTA", Some("mutated_note")) => {}
                        other => {
                            return Err(format!(
                                "Torn read detectado entre Fase 1 y Fase 2: {:?} (version={})",
                                other, ord2.version
                            ));
                        }
                    }
                    if let Some(audit_it) = resp.warranty_audit.items.iter().find(|i| i.id == wo2_id)
                        && (audit_it.warranty_audit_status != ord2.warranty_audit_status
                            || audit_it.warranty_audit_notes != ord2.warranty_audit_notes
                            || audit_it.version != ord2.version)
                    {
                        return Err("Divergencia interna entre audit_item y brief bajo snapshot".to_string());
                    }
                }
                params.month = Some("2026-12".to_string());
            }

            stop_flag.store(true, std::sync::atomic::Ordering::Relaxed);
            let _ = mutator.await;
            Ok(())
        }
        .await;

        let _ = sqlx::query("DELETE FROM work_orders WHERE id = ANY($1)")
            .bind(vec![wo1_id, wo2_id])
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM bases WHERE id = $1")
            .bind(base_id)
            .execute(pool.as_ref())
            .await;

        if let Err(e) = res {
            panic!("{}", e);
        }
    }
