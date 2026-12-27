use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::Json,
    Extension,
};
use chrono::{NaiveDate, Utc};
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::{atomic::AtomicBool, Arc};
use uuid::Uuid;
use crate::auth::{require_any_perm, AuthenticatedUser};
use crate::services::export_security::check_export_not_cancelled_http;
use crate::models::{
    DashboardCustomerRecurrenceQueryParams, DashboardCustomerRecurrenceResponse,
    RecurrenceCategoryOption, RecurrenceCustomerGroup, RecurrenceOrderBrief,
    RecurrenceTransitionPair, RecurrenceTransitionSummary, WarrantyActorImpact,
    WarrantyAuditCustomerCase, WarrantyAuditDashboardPayload, WarrantyAuditOrderItem,
    WarrantyAuditSummary, WarrantyPolicySettings, WarrantyPolicySummary, WarrantySchemeRule,
};

use crate::routes::filters::*;

#[derive(sqlx::FromRow)]
pub(super) struct RecurrenceCatRow {
    pub(super) code: String,
    pub(super) name: String,
    pub(super) color: String,
}

const COMPACT_TAB_EJECUTADA: u16 = 1;
const COMPACT_TAB_ANULADA: u16 = 2;

const COMPACT_AUDIT_SIN_REVISAR: u16 = 0;
const COMPACT_AUDIT_NO_APLICA: u16 = 1;
const COMPACT_AUDIT_CONFIRMADA: u16 = 2;
const COMPACT_AUDIT_GARANTIA_OCULTA: u16 = 3;
const COMPACT_AUDIT_DESCARTADA_SOSPECHA: u16 = 4;

const COMPACT_CAT_SIN_CATEGORIA: u16 = 0;
const COMPACT_CAT_REPARACION: u16 = 1;
const COMPACT_CAT_ADICION: u16 = 4;
const COMPACT_CAT_GARANTIA: u16 = 5;

type CompactActorGroupKey = (Option<Uuid>, usize, Option<Uuid>, usize);
type CompactSeqPrevTuple = (usize, i64, u16, bool, bool);
type SortedActorEntry = (Option<Uuid>, String, Option<Uuid>, String, CompactActorAcc);

const REL_DROP: u8 = 0;
const REL_IN_PERIOD: u8 = 1;
const REL_POST_CONTINUATION: u8 = 2;
const REL_PREV_REFERENCE: u8 = 3;

fn rel_str(rel: u8) -> &'static str {
    match rel {
        REL_IN_PERIOD => "IN_PERIOD",
        REL_POST_CONTINUATION => "POST_CONTINUATION",
        REL_PREV_REFERENCE => "PREV_REFERENCE",
        _ => "DROP",
    }
}

pub(super) struct BoundedTopK<T: Ord> {
    limit: usize,
    heap: std::collections::BinaryHeap<T>,
}

impl<T: Ord> BoundedTopK<T> {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            limit,
            heap: std::collections::BinaryHeap::with_capacity(limit.min(512).saturating_add(1)),
        }
    }

    pub(super) fn push(&mut self, item: T) {
        if self.limit == 0 {
            return;
        }
        if self.heap.len() < self.limit {
            self.heap.push(item);
        } else if let Some(worst) = self.heap.peek()
            && item < *worst
        {
            self.heap.pop();
            self.heap.push(item);
        }
    }

    pub(super) fn into_sorted_vec(self) -> Vec<T> {
        self.heap.into_sorted_vec()
    }
}

struct CompactInterner {
    items: Vec<String>,
    index: HashMap<String, usize>,
}

impl CompactInterner {
    pub(super) fn new(preset: &[&str]) -> Self {
        let mut me = Self {
            items: Vec::with_capacity(preset.len() + 8),
            index: HashMap::with_capacity(preset.len() + 8),
        };
        for s in preset {
            me.intern(s);
        }
        me
    }

    fn intern(&mut self, val: &str) -> usize {
        if let Some(&idx) = self.index.get(val) {
            return idx;
        }
        let idx = self.items.len();
        let owned = val.to_string();
        self.items.push(owned.clone());
        self.index.insert(owned, idx);
        idx
    }

    fn get(&self, idx: usize) -> &str {
        self.items.get(idx).map(String::as_str).unwrap_or("")
    }
}

struct CompactCatEntry {
    pub(super) code: String,
    label: String,
    pub(super) color: String,
}

struct CompactCatCatalog {
    entries: Vec<CompactCatEntry>,
    index: HashMap<String, u16>,
    meta_lookup: HashMap<String, (String, String)>,
}

impl CompactCatCatalog {
    pub(super) fn new(cat_meta: HashMap<String, (String, String)>) -> Self {
        let mut catalog = Self {
            entries: Vec::with_capacity(16),
            index: HashMap::with_capacity(16),
            meta_lookup: cat_meta,
        };
        for fixed in [
            "SIN_CATEGORIA",
            "REPARACION",
            "INSTALACION",
            "TRASLADO",
            "ADICION",
            "GARANTIA_DE_SERVICIOS",
            "DESCONEXION_POR_RETIRO",
        ] {
            catalog.intern_upper(fixed);
        }
        let extra_codes: Vec<String> = catalog.meta_lookup.keys().cloned().collect();
        for code in extra_codes {
            catalog.intern_upper(&code);
        }
        catalog
    }

    fn resolve_meta(meta_lookup: &HashMap<String, (String, String)>, code: &str) -> (String, String) {
        if let Some((n, c)) = meta_lookup.get(code) {
            (n.clone(), c.clone())
        } else {
            default_category_meta(code)
        }
    }

    fn intern_upper(&mut self, upper_code: &str) -> u16 {
        if let Some(&idx) = self.index.get(upper_code) {
            return idx;
        }
        let idx = self.entries.len() as u16;
        let (label, color) = Self::resolve_meta(&self.meta_lookup, upper_code);
        let code_owned = upper_code.to_string();
        self.entries.push(CompactCatEntry {
            code: code_owned.clone(),
            label,
            color,
        });
        self.index.insert(code_owned, idx);
        idx
    }

    fn intern(&mut self, code: &str) -> u16 {
        let norm = code.trim().to_uppercase();
        self.intern_upper(&norm)
    }

    fn code(&self, id: u16) -> &str {
        self.entries.get(id as usize).map(|e| e.code.as_str()).unwrap_or("SIN_CATEGORIA")
    }

    fn label(&self, id: u16) -> &str {
        self.entries.get(id as usize).map(|e| e.label.as_str()).unwrap_or("Sin Subclasificar")
    }

    fn color(&self, id: u16) -> &str {
        self.entries.get(id as usize).map(|e| e.color.as_str()).unwrap_or("#64748B")
    }
}

struct CompactContractorMeta {
    id: Uuid,
    pub(super) name: String,
    warranty_category_codes: Vec<String>,
}

struct CompactTechMeta {
    full_name: String,
    contractor_idx: Option<usize>,
}

struct CompactActorCatalog {
    contractors: Vec<CompactContractorMeta>,
    techs: HashMap<Uuid, CompactTechMeta>,
    base_names: Vec<String>,
    base_map: HashMap<Uuid, u16>,
    otc_cat_map: HashMap<String, u16>,
    non_ense_order_types: Vec<String>,
    opt_text_interner: CompactInterner, // 0 = empty/none, 1+ = tech/contractor text
}

impl CompactActorCatalog {
    async fn load(
        conn: &mut sqlx::PgConnection,
        cat_catalog: &mut CompactCatCatalog,
    ) -> Result<Self, (StatusCode, String)> {
        let base_rows: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, name FROM bases ORDER BY id ASC")
            .fetch_all(&mut *conn)
            .await
            .map_err(|e| crate::errors::db_err("load_recurrence_bases", e))?;
        let mut base_names = vec!["Sin base".to_string()];
        let mut base_map = HashMap::with_capacity(base_rows.len());
        for (id, name) in base_rows {
            let idx = base_names.len() as u16;
            base_names.push(name);
            base_map.insert(id, idx);
        }

        let contractor_rows: Vec<(Uuid, String, Option<Vec<String>>)> =
            sqlx::query_as("SELECT id, name, warranty_category_codes FROM contractors ORDER BY id ASC")
                .fetch_all(&mut *conn)
                .await
                .map_err(|e| crate::errors::db_err("load_recurrence_contractors", e))?;
        let mut contractors = Vec::with_capacity(contractor_rows.len());
        let mut contractor_idx_by_id = HashMap::with_capacity(contractor_rows.len());
        for (id, name, codes) in contractor_rows {
            let idx = contractors.len();
            contractors.push(CompactContractorMeta {
                id,
                name,
                warranty_category_codes: codes.unwrap_or_default(),
            });
            contractor_idx_by_id.insert(id, idx);
        }

        let tech_rows: Vec<(Uuid, String, Option<Uuid>)> =
            sqlx::query_as("SELECT id, full_name, contractor_id FROM technicians ORDER BY id ASC")
                .fetch_all(&mut *conn)
                .await
                .map_err(|e| crate::errors::db_err("load_recurrence_technicians", e))?;
        let mut techs = HashMap::with_capacity(tech_rows.len());
        for (id, full_name, c_id) in tech_rows {
            let c_idx = c_id.and_then(|cid| contractor_idx_by_id.get(&cid).copied());
            techs.insert(
                id,
                CompactTechMeta {
                    full_name,
                    contractor_idx: c_idx,
                },
            );
        }

        let otc_rows: Vec<(String, Option<String>, bool)> = sqlx::query_as(
            "SELECT UPPER(TRIM(name)), NULLIF(TRIM(operation_category), ''), is_ense_applicable FROM order_type_configs ORDER BY is_ense_applicable DESC, id ASC",
        )
        .fetch_all(&mut *conn)
        .await
        .map_err(|e| crate::errors::db_err("load_recurrence_order_types", e))?;
        let mut otc_cat_map = HashMap::with_capacity(otc_rows.len());
        let mut non_ense_set = std::collections::BTreeSet::new();
        for (norm_name, op_cat, is_ense) in otc_rows {
            if !is_ense {
                non_ense_set.insert(norm_name.clone());
            }
            if let Some(cat_raw) = op_cat {
                let cat_id = cat_catalog.intern(&cat_raw);
                otc_cat_map.entry(norm_name).or_insert(cat_id);
            }
        }
        let non_ense_order_types: Vec<String> = non_ense_set.into_iter().collect();

        let mut opt_text_interner = CompactInterner::new(&[""]);
        // Pre-intern all contractor and technician strings + uuid strings once
        for c in &contractors {
            opt_text_interner.intern(&c.name);
        }
        for (tid, tm) in &techs {
            opt_text_interner.intern(&tm.full_name);
            opt_text_interner.intern(&tid.to_string());
        }

        Ok(Self {
            contractors,
            techs,
            base_names,
            base_map,
            otc_cat_map,
            non_ense_order_types,
            opt_text_interner,
        })
    }
}

#[derive(sqlx::FromRow)]
struct CompactRecurrencePgRow {
    id: Uuid,
    internal_number: i64,
    customer_code: Option<String>,
    resolved_cat_code: i16,
    other_cat: Option<String>,
    order_type_hint: Option<String>,
    tab_code: i16,
    other_tab: Option<String>,
    base_id: Option<Uuid>,
    effective_start_date: NaiveDate,
    effective_end_date: NaiveDate,
    in_selected_period: bool,
    has_completed_at: bool,
    scheduled_technician_id: Option<Uuid>,
    resolved_jireh_tech_id: Option<Uuid>,
    jireh_official_tech_trimmed: Option<String>,
    counts_toward_quota: bool,
    audit_code: i16,
    other_audit: Option<String>,
    sort_ts: chrono::DateTime<Utc>,
    customer_name: Option<String>,
    sequential: Option<String>,
    notes_summary: Option<String>,
}

#[derive(sqlx::FromRow)]
struct CompactActorGroupPgRow {
    scheduled_technician_id: Option<Uuid>,
    resolved_jireh_tech_id: Option<Uuid>,
    jireh_official_tech_trimmed: Option<String>,
    resolved_category_upper: Option<String>,
    fallback_order_type_upper: Option<String>,
    audit_status: String,
    counts_toward_quota: bool,
    row_count: i64,
}

#[derive(sqlx::FromRow)]
struct HydratedRecurrencePgRow {
    id: Uuid,
    customer_name: Option<String>,
    sequential: Option<String>,
    order_type: String,
    status_label: String,
    source_system: Option<String>,
    sector_name: Option<String>,
    colonia: Option<String>,
    origin_registered_at: Option<chrono::DateTime<Utc>>,
    jireh_completed_at: Option<chrono::DateTime<Utc>>,
    notes_summary: Option<String>,
    warranty_audit_notes: Option<String>,
    warranty_audited_at: Option<chrono::DateTime<Utc>>,
    version: i32,
}

#[derive(Clone, Copy)]
struct CompactOrder {
    id: Uuid,
    internal_number: i64,
    sort_ts_micros: i64,
    effective_start_date: NaiveDate,
    effective_end_date: NaiveDate,
    tech_norm_slot: u32,
    tech_display_slot: u32,
    contractor_display_slot: u32,
    cat_id: u16,
    base_idx: u16,
    tab_id: u16,
    audit_id: u16,
    search_idx: u32,
    in_selected_period: bool,
    has_completed_at: bool,
    counts_toward_quota: bool,
    is_catalog_warranty: bool,
}

impl CompactOrder {
    fn is_executed(&self) -> bool {
        self.has_completed_at || self.tab_id == COMPACT_TAB_EJECUTADA
    }
}

struct CompactSearchText {
    customer_name: Option<String>,
    sequential: Option<String>,
    order_type: String,
    notes_summary: Option<String>,
}

#[derive(Default)]
struct CompactActorAcc {
    total_active_orders: i64,
    regular_orders: i64,
    rejected_warranties_added: i64,
    confirmed_warranties: i64,
    pending_catalog_warranties: i64,
    hidden_warranties_deducted: i64,
}

fn fold_actor_counts(
    acc_map: &mut HashMap<CompactActorGroupKey, CompactActorAcc>,
    key: CompactActorGroupKey,
    n: i64,
    is_catalog_warranty: bool,
    audit_id: u16,
    counts_toward_quota: bool,
) {
    let entry = acc_map.entry(key).or_default();
    entry.total_active_orders += n;
    if !is_catalog_warranty {
        if audit_id == COMPACT_AUDIT_GARANTIA_OCULTA {
            entry.hidden_warranties_deducted += n;
        } else {
            entry.regular_orders += n;
        }
    } else if audit_id == COMPACT_AUDIT_NO_APLICA {
        entry.rejected_warranties_added += n;
    } else if audit_id == COMPACT_AUDIT_CONFIRMADA
        || audit_id == COMPACT_AUDIT_GARANTIA_OCULTA
        || !counts_toward_quota
    {
        entry.confirmed_warranties += n;
    } else {
        entry.pending_catalog_warranties += n;
    }
}

#[derive(Clone)]
struct CompactActiveRule {
    from_cat_id: u16,
    to_cat_id: u16,
    max_days: i64,
    require_executed_previous: bool,
}

#[derive(Clone)]
struct CompactWarrantyMatch {
    prev_idx: usize,
    gap_days: i64,
    prev_cat_id: u16,
    anchor_is_post: bool,
    rule_max_days: Option<i64>,
    is_fallback_catalog_rule: bool,
    is_rule_suspect: bool,
    is_early_addition: bool,
}

impl CompactWarrantyMatch {
    fn format_rule_label(&self, cat_catalog: &CompactCatCatalog, curr_cat_id: u16) -> Option<String> {
        if self.is_fallback_catalog_rule {
            Some("Garantía de Servicios".to_string())
        } else if self.is_rule_suspect {
            let max_d = self.rule_max_days?;
            Some(format!(
                "{} → {} (≤ {}d)",
                cat_catalog.label(self.prev_cat_id),
                cat_catalog.label(curr_cat_id),
                max_d
            ))
        } else {
            None
        }
    }
}

#[derive(Clone)]
struct CompactKeptBriefMeta {
    order: CompactOrder,
    rel: u8,
    days_since_prev: Option<i64>,
    prev_order_id: Option<Uuid>,
    prev_cat_id: Option<u16>,
    anchor_is_post: Option<bool>,
    rule_label: Option<String>,
    rule_max_days: Option<i64>,
    is_early_post_addition: bool,
    is_hidden_suspect: bool,
}

#[derive(Clone)]
struct TransitionWinner {
    cust_idx: u32,
    cust_code: String,
    base_idx: u16,
    days_between: i64,
    to_order_date: NaiveDate,
    from_id: Uuid,
    to_id: Uuid,
    anchor_is_post: bool,
    is_early: bool,
    is_early_post_addition: bool,
    same_technician: bool,
    from_meta: CompactKeptBriefMeta,
    to_meta: CompactKeptBriefMeta,
}

impl TransitionWinner {
    fn cmp_key(&self, other: &Self) -> std::cmp::Ordering {
        self.days_between
            .cmp(&other.days_between)
            .then_with(|| other.to_order_date.cmp(&self.to_order_date))
            .then_with(|| self.cust_code.cmp(&other.cust_code))
            .then_with(|| self.from_id.cmp(&other.from_id))
            .then_with(|| self.to_id.cmp(&other.to_id))
    }
}
impl PartialEq for TransitionWinner {
    fn eq(&self, other: &Self) -> bool {
        self.cmp_key(other) == std::cmp::Ordering::Equal
    }
}
impl Eq for TransitionWinner {}
impl PartialOrd for TransitionWinner {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for TransitionWinner {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.cmp_key(other)
    }
}

#[derive(Clone)]
struct CustomerWinner {
    cust_idx: u32,
    cust_code: String,
    base_idx: u16,
    total_orders: i64,
    matching_transitions_count: i64,
    min_gap_days: i64,
    latest_order_date: NaiveDate,
    oldest_order_date: NaiveDate,
    categories_sequence: Vec<String>,
    has_early_recurrence: bool,
    has_early_post_addition: bool,
    kept_briefs_asc: Vec<CompactKeptBriefMeta>,
}

impl CustomerWinner {
    fn cmp_key(&self, other: &Self) -> std::cmp::Ordering {
        other
            .total_orders
            .cmp(&self.total_orders)
            .then_with(|| self.min_gap_days.cmp(&other.min_gap_days))
            .then_with(|| other.latest_order_date.cmp(&self.latest_order_date))
            .then_with(|| self.cust_code.cmp(&other.cust_code))
    }
}
impl PartialEq for CustomerWinner {
    fn eq(&self, other: &Self) -> bool {
        self.cmp_key(other) == std::cmp::Ordering::Equal
    }
}
impl Eq for CustomerWinner {}
impl PartialOrd for CustomerWinner {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for CustomerWinner {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.cmp_key(other)
    }
}

#[derive(Clone)]
struct CaseWinner {
    cust_idx: u32,
    cust_code: String,
    base_idx: u16,
    overall_status_rank: u8,
    overall_status: &'static str,
    auditable_orders_count: i64,
    pending_count: i64,
    confirmed_count: i64,
    hidden_confirmed_count: i64,
    rejected_count: i64,
    primary_rule_summary: Option<String>,
    audit_candidate_ids_asc: Vec<Uuid>,
    min_gap_days: Option<i64>,
    latest_order_date: NaiveDate,
    oldest_order_date: NaiveDate,
    kept_briefs_asc: Vec<CompactKeptBriefMeta>,
}

impl CaseWinner {
    fn cmp_key(&self, other: &Self) -> std::cmp::Ordering {
        self.overall_status_rank
            .cmp(&other.overall_status_rank)
            .then_with(|| other.pending_count.cmp(&self.pending_count))
            .then_with(|| other.latest_order_date.cmp(&self.latest_order_date))
            .then_with(|| self.cust_code.cmp(&other.cust_code))
    }
}
impl PartialEq for CaseWinner {
    fn eq(&self, other: &Self) -> bool {
        self.cmp_key(other) == std::cmp::Ordering::Equal
    }
}
impl Eq for CaseWinner {}
impl PartialOrd for CaseWinner {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for CaseWinner {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.cmp_key(other)
    }
}

#[derive(Clone)]
struct AuditItemWinner {
    cust_idx: u32,
    cust_code: String,
    id: Uuid,
    audit_rank: u8,
    order_date: NaiveDate,
    meta: CompactKeptBriefMeta,
    suspect_reason: Option<String>,
}

impl AuditItemWinner {
    fn cmp_key(&self, other: &Self) -> std::cmp::Ordering {
        self.audit_rank
            .cmp(&other.audit_rank)
            .then_with(|| other.order_date.cmp(&self.order_date))
            .then_with(|| self.cust_code.cmp(&other.cust_code))
            .then_with(|| self.id.cmp(&other.id))
    }
}
impl PartialEq for AuditItemWinner {
    fn eq(&self, other: &Self) -> bool {
        self.cmp_key(other) == std::cmp::Ordering::Equal
    }
}
impl Eq for AuditItemWinner {}
impl PartialOrd for AuditItemWinner {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for AuditItemWinner {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.cmp_key(other)
    }
}

fn build_recurrence_scope_clause(
    binds: &mut crate::db::DynBindList,
    bases: Option<&str>,
    base_mode: Option<&str>,
    base: Option<&str>,
    auth_user: &AuthenticatedUser,
) -> (bool, String) {
    let filter_clause = build_base_clause(binds, bases, base_mode, base);
    let needs_bases_join = !filter_clause.is_empty();
    let base_col = if needs_bases_join { "b.id" } else { "wo.base_id" };
    let scope_clause = auth_user.sql_base_scope_clause(base_col);
    let sys_part = auth_user.sql_system_scope_clause("wo.source_system");
    let mut parts = Vec::new();
    if !filter_clause.is_empty() {
        parts.push(filter_clause);
    }
    if !scope_clause.is_empty() {
        parts.push(scope_clause);
    }
    if !sys_part.is_empty() {
        parts.push(sys_part);
    }
    (needs_bases_join, parts.join(" "))
}

fn build_compact_brief_from_hydrated(
    meta: &CompactKeptBriefMeta,
    hyd: &HydratedRecurrencePgRow,
    cat_catalog: &CompactCatCatalog,
    actor_catalog: &CompactActorCatalog,
    tab_interner: &CompactInterner,
    audit_interner: &CompactInterner,
) -> RecurrenceOrderBrief {
    let o = &meta.order;
    let tech_name = if o.tech_display_slot > 0 {
        Some(actor_catalog.opt_text_interner.get(o.tech_display_slot as usize).to_string())
    } else {
        None
    };
    let contractor_name = if o.contractor_display_slot > 0 {
        Some(actor_catalog.opt_text_interner.get(o.contractor_display_slot as usize).to_string())
    } else {
        None
    };
    let base_name = actor_catalog
        .base_names
        .get(o.base_idx as usize)
        .cloned()
        .unwrap_or_else(|| "Sin base".to_string());
    let rel_text = rel_str(meta.rel);
    RecurrenceOrderBrief {
        id: o.id,
        sequential: hyd.sequential.clone(),
        order_type: hyd.order_type.clone(),
        category_code: cat_catalog.code(o.cat_id).to_string(),
        category_label: cat_catalog.label(o.cat_id).to_string(),
        category_color: cat_catalog.color(o.cat_id).to_string(),
        order_date: o.effective_start_date,
        origin_registered_at: hyd.origin_registered_at,
        completed_at: hyd.jireh_completed_at,
        resolved_tab: tab_interner.get(o.tab_id as usize).to_string(),
        status_label: hyd.status_label.clone(),
        source_system: hyd.source_system.clone(),
        base_name,
        sector_name: hyd.sector_name.clone(),
        colonia: hyd.colonia.clone(),
        tech_name,
        contractor_name,
        notes_summary: hyd.notes_summary.clone(),
        days_since_previous: meta.days_since_prev,
        previous_order_id: meta.prev_order_id,
        previous_category_label: meta.prev_cat_id.map(|cid| cat_catalog.label(cid).to_string()),
        anchor_mode: meta.anchor_is_post.map(|is_post| {
            if is_post {
                "POST_CIERRE".to_string()
            } else {
                "DESDE_REGISTRO".to_string()
            }
        }),
        matched_rule_label: meta.rule_label.clone(),
        matched_rule_max_days: meta.rule_max_days,
        is_early_post_addition: meta.is_early_post_addition,
        in_selected_period: meta.rel == REL_IN_PERIOD,
        period_relation: rel_text.to_string(),
        counts_toward_quota: o.counts_toward_quota,
        warranty_audit_status: audit_interner.get(o.audit_id as usize).to_string(),
        warranty_audit_notes: hyd.warranty_audit_notes.clone(),
        is_catalog_warranty: o.is_catalog_warranty,
        is_hidden_warranty_suspect: meta.is_hidden_suspect,
        version: hyd.version,
    }
}

fn build_rules_by_to(
    warranty_cfg: &crate::models::WarrantyRulesConfigResponse,
    cat_catalog: &mut CompactCatCatalog,
) -> (i64, i64, i64, bool, HashMap<u16, Vec<CompactActiveRule>>) {
    let mut active_rules_sorted: Vec<&WarrantySchemeRule> =
        warranty_cfg.rules.iter().filter(|r| r.is_active).collect();
    active_rules_sorted.sort_by(|a, b| {
        a.priority_order
            .cmp(&b.priority_order)
            .then_with(|| a.from_category_code.cmp(&b.from_category_code))
            .then_with(|| a.to_category_code.cmp(&b.to_category_code))
    });
    let active_rules_count = active_rules_sorted.len() as i64;
    let global_warranty_days = (warranty_cfg.policy.default_warranty_days as i64).clamp(1, 365);
    let max_window_days = active_rules_sorted
        .iter()
        .map(|r| r.custom_max_days.unwrap_or(warranty_cfg.policy.default_warranty_days) as i64)
        .fold(global_warranty_days, |acc, v| acc.max(v))
        .clamp(1, 365);
    let use_exec_anchor = warranty_cfg.policy.use_execution_date_anchor;

    let mut rules_by_to: HashMap<u16, Vec<CompactActiveRule>> = HashMap::new();
    for rule in active_rules_sorted {
        let from_cat_id = cat_catalog.intern_upper(&rule.from_category_code);
        let to_cat_id = cat_catalog.intern_upper(&rule.to_category_code);
        let max_d = (rule.custom_max_days.unwrap_or(warranty_cfg.policy.default_warranty_days) as i64).max(0);
        rules_by_to
            .entry(to_cat_id)
            .or_default()
            .push(CompactActiveRule {
                from_cat_id,
                to_cat_id,
                max_days: max_d,
                require_executed_previous: rule.require_executed_previous,
            });
    }

    (
        active_rules_count,
        global_warranty_days,
        max_window_days,
        use_exec_anchor,
        rules_by_to,
    )
}

struct RecurrenceWarrantyRules<'a> {
    rules_by_to: &'a HashMap<u16, Vec<CompactActiveRule>>,
    use_exec_anchor: bool,
    global_warranty_days: i64,
    max_window_days: i64,
    early_addition_days: i64,
}

fn compute_customer_warranty_matches(
    cust_rows: &[CompactOrder],
    cfg: &RecurrenceWarrantyRules<'_>,
    warranty_matches: &mut Vec<Option<CompactWarrantyMatch>>,
    seq_prev_info: &mut Vec<Option<CompactSeqPrevTuple>>,
) {
    let RecurrenceWarrantyRules {
        rules_by_to,
        use_exec_anchor,
        global_warranty_days,
        max_window_days,
        early_addition_days,
    } = *cfg;
    let anchor_prev_date = |prev: &CompactOrder| -> NaiveDate {
        if use_exec_anchor {
            prev.effective_end_date
        } else {
            prev.effective_start_date
        }
    };
    let anchor_mode_is_post = |prev: &CompactOrder| -> bool {
        use_exec_anchor && prev.is_executed()
    };

    let n = cust_rows.len();
    warranty_matches.clear();
    warranty_matches.resize(n, None);
    seq_prev_info.clear();
    seq_prev_info.resize(n, None);

    for idx in 0..n {
        let r = &cust_rows[idx];
        if idx > 0 {
            let prev = &cust_rows[idx - 1];
            let gap = (r.effective_start_date - anchor_prev_date(prev)).num_days().max(0);
            let is_post = anchor_mode_is_post(prev);
            let is_early_add = prev.cat_id == COMPACT_CAT_ADICION
                && r.cat_id == COMPACT_CAT_REPARACION
                && gap <= early_addition_days;
            seq_prev_info[idx] = Some((idx - 1, gap, prev.cat_id, is_post, is_early_add));
        }
        if r.tab_id == COMPACT_TAB_ANULADA || idx == 0 {
            continue;
        }
        if !r.is_catalog_warranty {
            let mut found: Option<CompactWarrantyMatch> = None;
            if let Some(cand_rules) = rules_by_to.get(&r.cat_id) {
                for rule in cand_rules {
                    for j in (0..idx).rev() {
                        let prev = &cust_rows[j];
                        if prev.tab_id == COMPACT_TAB_ANULADA {
                            continue;
                        }
                        if rule.require_executed_previous && !prev.is_executed() {
                            continue;
                        }
                        if prev.cat_id != rule.from_cat_id {
                            continue;
                        }
                        let gap = (r.effective_start_date - anchor_prev_date(prev)).num_days().max(0);
                        if gap <= rule.max_days {
                            let _ = rule.to_cat_id;
                            found = Some(CompactWarrantyMatch {
                                prev_idx: j,
                                gap_days: gap,
                                prev_cat_id: prev.cat_id,
                                anchor_is_post: anchor_mode_is_post(prev),
                                rule_max_days: Some(rule.max_days),
                                is_fallback_catalog_rule: false,
                                is_rule_suspect: true,
                                is_early_addition: prev.cat_id == COMPACT_CAT_ADICION
                                    && r.cat_id == COMPACT_CAT_REPARACION
                                    && gap <= early_addition_days,
                            });
                            break;
                        }
                    }
                    if found.is_some() {
                        break;
                    }
                }
            }
            warranty_matches[idx] = found;
        } else {
            let mut found: Option<CompactWarrantyMatch> = None;
            if let Some(cand_rules) = rules_by_to.get(&r.cat_id) {
                for rule in cand_rules {
                    for j in (0..idx).rev() {
                        let prev = &cust_rows[j];
                        if prev.tab_id == COMPACT_TAB_ANULADA {
                            continue;
                        }
                        if rule.require_executed_previous && !prev.is_executed() {
                            continue;
                        }
                        if prev.cat_id != rule.from_cat_id {
                            continue;
                        }
                        let gap = (r.effective_start_date - anchor_prev_date(prev)).num_days().max(0);
                        if gap <= rule.max_days {
                            found = Some(CompactWarrantyMatch {
                                prev_idx: j,
                                gap_days: gap,
                                prev_cat_id: prev.cat_id,
                                anchor_is_post: anchor_mode_is_post(prev),
                                rule_max_days: Some(rule.max_days),
                                is_fallback_catalog_rule: true,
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
            }
            if found.is_none() {
                for j in (0..idx).rev() {
                    let prev = &cust_rows[j];
                    if prev.tab_id == COMPACT_TAB_ANULADA || !prev.is_executed() {
                        continue;
                    }
                    let gap = (r.effective_start_date - anchor_prev_date(prev)).num_days().max(0);
                    if gap <= max_window_days {
                        found = Some(CompactWarrantyMatch {
                            prev_idx: j,
                            gap_days: gap,
                            prev_cat_id: prev.cat_id,
                            anchor_is_post: anchor_mode_is_post(prev),
                            rule_max_days: Some(global_warranty_days),
                            is_fallback_catalog_rule: true,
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
}

fn classify_customer_period_relations(
    period_bounds: (Option<NaiveDate>, Option<NaiveDate>),
    max_window_days: i64,
    cust_rows: &[CompactOrder],
    warranty_matches: &[Option<CompactWarrantyMatch>],
    seq_prev_info: &[Option<CompactSeqPrevTuple>],
    period_relations: &mut Vec<u8>,
) -> bool {
    let (period_start, period_end) = period_bounds;
    let has_period_filter = period_start.is_some() || period_end.is_some();
    let n = cust_rows.len();
    period_relations.clear();
    period_relations.resize(n, REL_DROP);
    if !has_period_filter {
        period_relations.fill(REL_IN_PERIOD);
        return true;
    }

    let mut any_in = false;
    for idx in 0..n {
        let d = cust_rows[idx].effective_start_date;
        let after_start = period_start.map(|s| d >= s).unwrap_or(true);
        let before_end = period_end.map(|e| d <= e).unwrap_or(true);
        if after_start && before_end {
            period_relations[idx] = REL_IN_PERIOD;
            any_in = true;
        }
    }
    if !any_in {
        return false;
    }

    if let Some(pend) = period_end {
        for idx in 0..n {
            if cust_rows[idx].effective_start_date <= pend {
                continue;
            }
            let mut linked = false;
            if let Some(ref wm) = warranty_matches[idx] {
                let pr = period_relations[wm.prev_idx];
                if pr == REL_IN_PERIOD || pr == REL_POST_CONTINUATION {
                    linked = true;
                }
            }
            if !linked
                && let Some((p_idx, gap, _, _, _)) = seq_prev_info[idx]
            {
                let pr = period_relations[p_idx];
                if (pr == REL_IN_PERIOD || pr == REL_POST_CONTINUATION)
                    && gap <= max_window_days
                    && cust_rows[idx].tab_id != COMPACT_TAB_ANULADA
                    && cust_rows[p_idx].tab_id != COMPACT_TAB_ANULADA
                {
                    linked = true;
                }
            }
            if linked {
                period_relations[idx] = REL_POST_CONTINUATION;
            }
        }
    }

    if let Some(pstart) = period_start {
        for idx in 0..n {
            if period_relations[idx] != REL_IN_PERIOD {
                continue;
            }
            if let Some(ref wm) = warranty_matches[idx]
                && cust_rows[wm.prev_idx].effective_start_date < pstart
                && period_relations[wm.prev_idx] == REL_DROP
            {
                period_relations[wm.prev_idx] = REL_PREV_REFERENCE;
            }
            if let Some((p_idx, gap, _, _, _)) = seq_prev_info[idx]
                && cust_rows[p_idx].effective_start_date < pstart
                && gap <= max_window_days
                && period_relations[p_idx] == REL_DROP
                && cust_rows[p_idx].tab_id != COMPACT_TAB_ANULADA
            {
                period_relations[p_idx] = REL_PREV_REFERENCE;
            }
        }
    }

    true
}

async fn hydrate_winning_orders_map(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    cust_buckets: &[(String, Vec<CompactOrder>)],
    winner_cust_set: &std::collections::HashSet<u32>,
) -> Result<(HashMap<Uuid, HydratedRecurrencePgRow>, HashMap<u32, String>), (StatusCode, String)> {
    let mut winning_ids_set: std::collections::HashSet<Uuid> = std::collections::HashSet::new();
    for &cidx in winner_cust_set {
        for r in &cust_buckets[cidx as usize].1 {
            winning_ids_set.insert(r.id);
        }
    }
    let winning_ids: Vec<Uuid> = winning_ids_set.into_iter().collect();

    let hydrated_map: HashMap<Uuid, HydratedRecurrencePgRow> = if winning_ids.is_empty() {
        HashMap::new()
    } else {
        let rows: Vec<HydratedRecurrencePgRow> = sqlx::query_as(
            r#"
            SELECT
                wo.id,
                wo.customer_name,
                wo.sequential,
                wo.order_type::text AS order_type,
                COALESCE(st.status_label, NULLIF(TRIM(wo.jireh_official_status), ''), COALESCE(NULLIF(TRIM(wo.resolved_tab), ''), 'ABIERTA')) AS status_label,
                wo.source_system,
                COALESCE(sec.name, NULLIF(TRIM(wo.sectorization), ''), wo.sector) AS sector_name,
                wo.colonia,
                wo.origin_registered_at,
                wo.jireh_completed_at,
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
                wo.warranty_audit_notes,
                wo.warranty_audited_at,
                wo.version
            FROM work_orders wo
            LEFT JOIN LATERAL (
                SELECT COALESCE(jos.name, NULLIF(TRIM(wo.jireh_official_status), ''), wo.resolved_tab) AS status_label
                FROM external_status_mappings esm
                LEFT JOIN jantrar_order_statuses jos ON jos.id = esm.jantrar_status_id
                WHERE UPPER(TRIM(esm.source_system)) = UPPER(TRIM(COALESCE(wo.source_system, 'JIREH_SPS')))
                  AND UPPER(TRIM(esm.external_status_name)) = UPPER(TRIM(wo.jireh_official_status))
                LIMIT 1
            ) st ON TRUE
            LEFT JOIN LATERAL (
                SELECT s.name
                FROM jireh_colonia_sectors jcs
                JOIN sectors s ON s.id = jcs.sector_id
                WHERE UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(wo.colonia))
                ORDER BY jcs.updated_at DESC
                LIMIT 1
            ) sec ON TRUE
            WHERE wo.id = ANY($1::uuid[])
            "#,
        )
        .bind(&winning_ids)
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("get_customer_recurrence_analytics hydrate", e))?;

        let mut map = HashMap::with_capacity(rows.len());
        for r in rows {
            map.insert(r.id, r);
        }
        map
    };

    let mut winner_cust_names: HashMap<u32, String> = HashMap::with_capacity(winner_cust_set.len());
    for &cidx in winner_cust_set {
        let cname = cust_buckets[cidx as usize]
            .1
            .iter()
            .find_map(|o| {
                hydrated_map
                    .get(&o.id)
                    .and_then(|h| h.customer_name.as_ref())
                    .filter(|n| !n.trim().is_empty())
                    .cloned()
            })
            .unwrap_or_else(|| "Sin nombre".to_string());
        winner_cust_names.insert(cidx, cname);
    }

    Ok((hydrated_map, winner_cust_names))
}

fn assemble_actor_impacts(
    actor_acc_map: HashMap<CompactActorGroupKey, CompactActorAcc>,
    actor_catalog: &CompactActorCatalog,
    contractor_suspects_map: &HashMap<String, i64>,
    tech_suspects_map: &HashMap<String, i64>,
) -> (Vec<WarrantyActorImpact>, Vec<WarrantyActorImpact>) {
    struct ActorFinalAcc {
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

    let mut sorted_actor_entries: Vec<SortedActorEntry> = actor_acc_map
        .into_iter()
        .map(|((cid, cslot, tid, tslot), acc)| {
            (
                cid,
                actor_catalog.opt_text_interner.get(cslot).to_string(),
                tid,
                actor_catalog.opt_text_interner.get(tslot).to_string(),
                acc,
            )
        })
        .collect();
    sorted_actor_entries.sort_by(|a, b| {
        a.1.cmp(&b.1)
            .then_with(|| a.3.cmp(&b.3))
            .then_with(|| a.0.cmp(&b.0))
            .then_with(|| a.2.cmp(&b.2))
    });

    let mut contractor_map: HashMap<(Option<Uuid>, String), ActorFinalAcc> = HashMap::new();
    let mut tech_map: HashMap<(Option<Uuid>, String), ActorFinalAcc> = HashMap::new();
    for (cid, cname, tid, tname, ar) in sorted_actor_entries {
        let c_entry = contractor_map
            .entry((cid, cname.clone()))
            .or_insert_with(|| ActorFinalAcc {
                actor_id: cid,
                actor_name: cname.clone(),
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
            .entry((tid, tname.clone()))
            .or_insert_with(|| ActorFinalAcc {
                actor_id: tid,
                actor_name: tname,
                secondary_label: Some(cname),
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

    let finalize_impacts = |map: HashMap<(Option<Uuid>, String), ActorFinalAcc>,
                            suspects: &HashMap<String, i64>|
     -> Vec<WarrantyActorImpact> {
        let mut list: Vec<WarrantyActorImpact> = map
            .into_values()
            .map(|acc| {
                let computable_orders = acc.regular_orders + acc.rejected_warranties_added;
                let net_real_warranties = acc.confirmed_warranties
                    + acc.pending_catalog_warranties
                    + acc.hidden_warranties_deducted;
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

    let contractor_impacts = finalize_impacts(contractor_map, contractor_suspects_map);
    let mut tech_impacts = finalize_impacts(tech_map, tech_suspects_map);
    if tech_impacts.len() > 60 {
        tech_impacts.truncate(60);
    }
    (contractor_impacts, tech_impacts)
}

pub async fn get_dashboard_customer_recurrence(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<DashboardCustomerRecurrenceQueryParams>,
) -> Result<Json<DashboardCustomerRecurrenceResponse>, (StatusCode, String)> {
    require_any_perm(
        &auth_user,
        &["can_view_dashboard_recurrence", "can_view_dashboard_warranties"],
        "No tienes permiso para acceder a Reincidencia o Garantías del Dashboard.",
    )?;
    let pool = crate::db::require_pool(&pool)?;
    compute_customer_recurrence_analytics(pool, &auth_user, &params, None)
        .await
        .map(Json)
}

#[derive(Clone, Copy, Debug)]
pub(super) enum RecurrenceComputeMode {
    Standard {
        audit_limit_override: Option<usize>,
    },
    WarrantyAuditOnly {
        max_audit_items: usize,
    },
}

pub(super) async fn compute_customer_recurrence_analytics(
    pool: &PgPool,
    auth_user: &AuthenticatedUser,
    params: &DashboardCustomerRecurrenceQueryParams,
    audit_limit_override: Option<usize>,
) -> Result<DashboardCustomerRecurrenceResponse, (StatusCode, String)> {
    // Ejecutar toda lectura (catálogos, Fase 1 y Fase 2) bajo un único snapshot MVCC REPEATABLE READ READ ONLY
    // para evitar inconsistencias entre selección e hidratación ante ediciones/eliminaciones concurrentes.
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("get_customer_recurrence_analytics begin snapshot", e))?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("get_customer_recurrence_analytics isolation", e))?;

    let resp = compute_customer_recurrence_analytics_on_tx(
        &mut tx,
        auth_user,
        params,
        RecurrenceComputeMode::Standard {
            audit_limit_override,
        },
        None,
    )
    .await?;

    let _ = tx.commit().await;
    Ok(resp)
}

pub(super) async fn compute_customer_recurrence_analytics_on_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    auth_user: &AuthenticatedUser,
    params: &DashboardCustomerRecurrenceQueryParams,
    mode: RecurrenceComputeMode,
    cancel_flag: Option<&AtomicBool>,
) -> Result<DashboardCustomerRecurrenceResponse, (StatusCode, String)> {
    const EARLY_WINDOW_DAYS: i64 = 2;

    if let Some(flag) = cancel_flag {
        check_export_not_cancelled_http(flag)?;
    }

    let (period_start, period_end) = resolve_optional_period_bounds(
        params.date_from.as_deref(),
        params.date_to.as_deref(),
        params.month.as_deref(),
    );

    let warranty_cfg = match crate::routes::settings::load_warranty_rules_config_readonly(tx).await {
        Ok(cfg) => cfg,
        Err(_) => crate::models::WarrantyRulesConfigResponse {
            policy: WarrantyPolicySettings {
                id: Uuid::nil(),
                default_warranty_days: 30,
                use_execution_date_anchor: true,
                created_at: Utc::now(),
                updated_at: Utc::now(),
            },
            rules: Vec::new(),
        },
    };
    let lookback_days = warranty_cfg
        .rules
        .iter()
        .filter(|r| r.is_active)
        .map(|r| r.effective_max_days as i64)
        .fold(warranty_cfg.policy.default_warranty_days as i64, |acc, v| acc.max(v))
        .clamp(1, 365);

    let cat_rows: Vec<RecurrenceCatRow> = sqlx::query_as(
        "SELECT code, name, color FROM operation_subcategories ORDER BY name ASC",
    )
    .fetch_all(&mut **tx)
    .await
    .unwrap_or_default();

    let mut cat_meta: HashMap<String, (String, String)> = HashMap::new();
    for cr in cat_rows {
        cat_meta.insert(cr.code.trim().to_uppercase(), (cr.name, cr.color));
    }
    let mut cat_catalog = CompactCatCatalog::new(cat_meta);
    let mut actor_catalog = CompactActorCatalog::load(tx, &mut cat_catalog).await?;

    let mut tab_interner = CompactInterner::new(&[
        "ABIERTA",
        "EJECUTADA",
        "ANULADA",
        "PROGRAMADA",
        "REPROGRAMADA",
    ]);
    let mut audit_interner = CompactInterner::new(&[
        "SIN_REVISAR",
        "NO_APLICA",
        "CONFIRMADA",
        "GARANTIA_OCULTA",
        "DESCARTADA_SOSPECHA",
    ]);

    let mut rec_binds = crate::db::DynBindList::starting_at(1);
    let (needs_bases_join, base_clause) = build_recurrence_scope_clause(
        &mut rec_binds,
        params.bases.as_deref(),
        params.base_mode.as_deref(),
        params.base.as_deref(),
        auth_user,
    );
    let ense_clause = crate::db::build_ense_catalog_clause(
        actor_catalog.non_ense_order_types.clone(),
        &mut rec_binds,
        "wo.order_type",
    );

    let mut fetch_date_parts: Vec<String> = Vec::new();
    let mut in_period_parts: Vec<String> = Vec::new();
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

    let mut test_actor_binds = crate::db::DynBindList::starting_at(1);
    let actor_probe_date = build_date_clause(
        &mut test_actor_binds,
        params.date_from.as_deref(),
        params.date_to.as_deref(),
        params.month.as_deref(),
    );
    let single_pass_actor =
        actor_probe_date.is_empty() && period_start.is_none() && period_end.is_none();

    let include_canceled = params.include_canceled.unwrap_or(false);
    let canceled_clause = if include_canceled {
        ""
    } else {
        "AND COALESCE(wo.resolved_tab, 'ABIERTA') <> 'ANULADA'"
    };
    let early_addition_only = params.early_addition_only.unwrap_or(true);
    let early_addition_days = params.early_addition_days.unwrap_or(2).clamp(0, 30);
    let limit = params.limit.unwrap_or(150).clamp(10, 500) as usize;

    let from_cat_filter = params.from_categories.as_deref().or(params.from_category.as_deref());
    let from_mode = normalize_filter_mode(params.from_mode.as_deref());
    let to_cat_filter = params.to_categories.as_deref().or(params.to_category.as_deref());
    let to_mode = normalize_filter_mode(params.to_mode.as_deref());
    let from_list = parse_csv_items(from_cat_filter, None, &["ALL", "TODAS", "TODOS"]);
    let to_list = parse_csv_items(to_cat_filter, None, &["ALL", "TODAS", "TODOS"]);
    let max_days_filter = params.max_days;
    let norm_search = params
        .search
        .as_deref()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());
    let has_search = norm_search.is_some();

    let bases_join_sql = if needs_bases_join {
        "LEFT JOIN bases b ON b.id = wo.base_id"
    } else {
        ""
    };
    let cust_filter_sql = if single_pass_actor {
        ""
    } else {
        "AND NULLIF(TRIM(wo.customer_code), '') IS NOT NULL"
    };
    let search_cols_sql = if has_search {
        r#"
            wo.customer_name,
            wo.sequential,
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
            wo.order_type::text AS order_type_hint
        "#
    } else {
        r#"
            NULL::text AS customer_name,
            NULL::text AS sequential,
            NULL::text AS notes_summary,
            CASE WHEN NULLIF(TRIM(wo.resolved_category), '') IS NULL THEN wo.order_type::text ELSE NULL::text END AS order_type_hint
        "#
    };

    let query_str = format!(
        r#"
        SELECT
            wo.id,
            wo.internal_number,
            wo.customer_code::text AS customer_code,
            CASE NULLIF(UPPER(TRIM(wo.resolved_category)), '')
                WHEN 'SIN_CATEGORIA' THEN 0::smallint
                WHEN 'REPARACION' THEN 1::smallint
                WHEN 'INSTALACION' THEN 2::smallint
                WHEN 'TRASLADO' THEN 3::smallint
                WHEN 'ADICION' THEN 4::smallint
                WHEN 'GARANTIA_DE_SERVICIOS' THEN 5::smallint
                WHEN 'DESCONEXION_POR_RETIRO' THEN 6::smallint
                ELSE CASE WHEN NULLIF(UPPER(TRIM(wo.resolved_category)), '') IS NULL THEN -2::smallint ELSE -1::smallint END
            END AS resolved_cat_code,
            CASE
                WHEN NULLIF(UPPER(TRIM(wo.resolved_category)), '') IS NOT NULL
                 AND UPPER(TRIM(wo.resolved_category)) NOT IN (
                     'SIN_CATEGORIA', 'REPARACION', 'INSTALACION', 'TRASLADO',
                     'ADICION', 'GARANTIA_DE_SERVICIOS', 'DESCONEXION_POR_RETIRO'
                 )
                THEN UPPER(TRIM(wo.resolved_category))
                ELSE NULL::text
            END AS other_cat,
            CASE COALESCE(NULLIF(TRIM(wo.resolved_tab), ''), 'ABIERTA')
                WHEN 'ABIERTA' THEN 0::smallint
                WHEN 'EJECUTADA' THEN 1::smallint
                WHEN 'ANULADA' THEN 2::smallint
                WHEN 'PROGRAMADA' THEN 3::smallint
                WHEN 'REPROGRAMADA' THEN 4::smallint
                ELSE -1::smallint
            END AS tab_code,
            CASE
                WHEN COALESCE(NULLIF(TRIM(wo.resolved_tab), ''), 'ABIERTA') NOT IN (
                    'ABIERTA', 'EJECUTADA', 'ANULADA', 'PROGRAMADA', 'REPROGRAMADA'
                )
                THEN COALESCE(NULLIF(TRIM(wo.resolved_tab), ''), 'ABIERTA')
                ELSE NULL::text
            END AS other_tab,
            wo.base_id,
            COALESCE(wo.order_date, wo.origin_registered_at::date, wo.created_at::date) AS effective_start_date,
            COALESCE(wo.jireh_completed_at::date, wo.order_date, wo.origin_registered_at::date, wo.created_at::date) AS effective_end_date,
            ({in_period_expr}) AS in_selected_period,
            (wo.jireh_completed_at IS NOT NULL) AS has_completed_at,
            wo.scheduled_technician_id,
            wo.resolved_jireh_tech_id,
            CASE
                WHEN wo.scheduled_technician_id IS NULL AND wo.resolved_jireh_tech_id IS NULL
                THEN NULLIF(TRIM(wo.jireh_official_tech), '')
                ELSE NULL::text
            END AS jireh_official_tech_trimmed,
            COALESCE(wo.counts_toward_quota, TRUE) AS counts_toward_quota,
            CASE UPPER(TRIM(COALESCE(wo.warranty_audit_status, 'SIN_REVISAR')))
                WHEN 'SIN_REVISAR' THEN 0::smallint
                WHEN 'NO_APLICA' THEN 1::smallint
                WHEN 'CONFIRMADA' THEN 2::smallint
                WHEN 'GARANTIA_OCULTA' THEN 3::smallint
                WHEN 'DESCARTADA_SOSPECHA' THEN 4::smallint
                ELSE -1::smallint
            END AS audit_code,
            CASE
                WHEN UPPER(TRIM(COALESCE(wo.warranty_audit_status, 'SIN_REVISAR'))) NOT IN (
                    'SIN_REVISAR', 'NO_APLICA', 'CONFIRMADA', 'GARANTIA_OCULTA', 'DESCARTADA_SOSPECHA'
                )
                THEN UPPER(TRIM(COALESCE(wo.warranty_audit_status, 'SIN_REVISAR')))
                ELSE NULL::text
            END AS other_audit,
            COALESCE(wo.origin_registered_at, wo.order_date::timestamptz, wo.created_at) AS sort_ts,
            {search_cols_sql}
        FROM work_orders wo
        {bases_join_sql}
        WHERE NOT wo.is_excluded_from_ense
          {ense_clause}
          {cust_filter_sql}
          {canceled_clause}
          {base_clause}
          {fetch_date_clause}
        "#,
        in_period_expr = in_period_expr,
        search_cols_sql = search_cols_sql,
        bases_join_sql = bases_join_sql,
        ense_clause = ense_clause,
        cust_filter_sql = cust_filter_sql,
        canceled_clause = canceled_clause,
        base_clause = base_clause,
        fetch_date_clause = fetch_date_clause,
    );

    let pg_rows: Vec<CompactRecurrencePgRow> = crate::db::apply_dyn_binds_as(
        sqlx::query_as(&query_str),
        rec_binds.values(),
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("get_customer_recurrence_analytics orders", e))?;

    if let Some(flag) = cancel_flag {
        check_export_not_cancelled_http(flag)?;
    }

    let mut actor_acc_map: HashMap<CompactActorGroupKey, CompactActorAcc> =
        HashMap::new();
    let sin_proveedor_slot = actor_catalog
        .opt_text_interner
        .intern("Sin Proveedor / Técnico sin vincular");
    let sin_tecnico_slot = actor_catalog
        .opt_text_interner
        .intern("Sin Técnico Asignado");

    let mut cust_head_map: HashMap<String, usize> = HashMap::new();
    let mut cust_buckets: Vec<(String, Vec<CompactOrder>)> = Vec::new();
    let mut raw_code_overrides: HashMap<Uuid, String> = HashMap::new();
    let mut search_arena: Vec<CompactSearchText> = if has_search {
        Vec::with_capacity(pg_rows.len())
    } else {
        Vec::new()
    };

    for row in pg_rows {
        let t_meta = row
            .scheduled_technician_id
            .and_then(|tid| actor_catalog.techs.get(&tid));
        let jt_meta = row
            .resolved_jireh_tech_id
            .and_then(|tid| actor_catalog.techs.get(&tid));
        let c_idx = t_meta
            .and_then(|m| m.contractor_idx)
            .or_else(|| jt_meta.and_then(|m| m.contractor_idx));

        let explicit_cat_id: Option<u16> = match row.resolved_cat_code {
            0..=6 => Some(row.resolved_cat_code as u16),
            -1 => row.other_cat.as_deref().map(|s| cat_catalog.intern(s)),
            _ => row
                .order_type_hint
                .as_deref()
                .and_then(|ot| actor_catalog.otc_cat_map.get(&ot.trim().to_uppercase()).copied()),
        };
        let cat_id = explicit_cat_id.unwrap_or(COMPACT_CAT_SIN_CATEGORIA);

        let is_catalog_warranty = match explicit_cat_id {
            Some(COMPACT_CAT_GARANTIA) => true,
            Some(cid) => c_idx
                .map(|ci| {
                    let cat_upper = cat_catalog.code(cid);
                    actor_catalog.contractors[ci]
                        .warranty_category_codes
                        .iter()
                        .any(|w| w == cat_upper)
                })
                .unwrap_or(false),
            None => c_idx
                .map(|ci| {
                    actor_catalog.contractors[ci]
                        .warranty_category_codes
                        .iter()
                        .any(|w| w.is_empty())
                })
                .unwrap_or(false),
        };

        let audit_id: u16 = match row.audit_code {
            0..=4 => row.audit_code as u16,
            _ => audit_interner.intern(row.other_audit.as_deref().unwrap_or("SIN_REVISAR")) as u16,
        };

        if single_pass_actor {
            let actor_contractor_id = c_idx.map(|ci| actor_catalog.contractors[ci].id);
            let actor_contractor_slot = match c_idx {
                Some(ci) => actor_catalog
                    .opt_text_interner
                    .intern(&actor_catalog.contractors[ci].name),
                None => sin_proveedor_slot,
            };
            let actor_tech_id = row.scheduled_technician_id.or(row.resolved_jireh_tech_id);
            let actor_tech_slot = if let Some(tm) = t_meta {
                actor_catalog.opt_text_interner.intern(&tm.full_name)
            } else if let Some(jtm) = jt_meta {
                actor_catalog.opt_text_interner.intern(&jtm.full_name)
            } else if let Some(ref raw_jtech) = row.jireh_official_tech_trimmed {
                actor_catalog.opt_text_interner.intern(raw_jtech)
            } else {
                sin_tecnico_slot
            };
            fold_actor_counts(
                &mut actor_acc_map,
                (actor_contractor_id, actor_contractor_slot, actor_tech_id, actor_tech_slot),
                1,
                is_catalog_warranty,
                audit_id,
                row.counts_toward_quota,
            );
        }

        let Some(raw_code) = row.customer_code.as_deref() else {
            continue;
        };
        let norm_code = raw_code.trim().to_uppercase();
        if norm_code.is_empty() {
            continue;
        }
        if raw_code != norm_code {
            raw_code_overrides.insert(row.id, raw_code.to_string());
        }

        let tab_id: u16 = match row.tab_code {
            0..=4 => row.tab_code as u16,
            _ => tab_interner.intern(row.other_tab.as_deref().unwrap_or("ABIERTA")) as u16,
        };
        let base_idx = row
            .base_id
            .and_then(|bid| actor_catalog.base_map.get(&bid).copied())
            .unwrap_or(0);

        let contractor_display_slot = match c_idx {
            Some(ci) => actor_catalog
                .opt_text_interner
                .intern(&actor_catalog.contractors[ci].name) as u32,
            None => 0,
        };
        // Note: scoped_orders prioritizes jt over t, whereas actor_base prioritizes t over jt.
        let (tech_display_slot, tech_norm_slot) = if let Some(jtm) = jt_meta {
            let d = actor_catalog.opt_text_interner.intern(&jtm.full_name) as u32;
            let k = row
                .resolved_jireh_tech_id
                .map(|id| actor_catalog.opt_text_interner.intern(&id.to_string()) as u32)
                .unwrap_or(0);
            (d, k)
        } else if let Some(tm) = t_meta {
            let d = actor_catalog.opt_text_interner.intern(&tm.full_name) as u32;
            let k = row
                .scheduled_technician_id
                .map(|id| actor_catalog.opt_text_interner.intern(&id.to_string()) as u32)
                .unwrap_or(0);
            (d, k)
        } else if let Some(ref raw_jtech) = row.jireh_official_tech_trimmed {
            let d = actor_catalog.opt_text_interner.intern(raw_jtech) as u32;
            let norm_jt = raw_jtech.trim().to_uppercase();
            let k = if norm_jt.is_empty() {
                0
            } else {
                actor_catalog.opt_text_interner.intern(&norm_jt) as u32
            };
            (d, k)
        } else {
            (0, 0)
        };

        let search_idx = if has_search {
            let idx = search_arena.len() as u32;
            search_arena.push(CompactSearchText {
                customer_name: row.customer_name,
                sequential: row.sequential,
                order_type: row.order_type_hint.unwrap_or_default(),
                notes_summary: row.notes_summary,
            });
            idx
        } else {
            0
        };

        let compact = CompactOrder {
            id: row.id,
            internal_number: row.internal_number,
            sort_ts_micros: row.sort_ts.timestamp_micros(),
            effective_start_date: row.effective_start_date,
            effective_end_date: row.effective_end_date,
            tech_norm_slot,
            tech_display_slot,
            contractor_display_slot,
            cat_id,
            base_idx,
            tab_id,
            audit_id,
            search_idx,
            in_selected_period: row.in_selected_period,
            has_completed_at: row.has_completed_at,
            counts_toward_quota: row.counts_toward_quota,
            is_catalog_warranty,
        };

        if let Some(&b_idx) = cust_head_map.get(&norm_code) {
            cust_buckets[b_idx].1.push(compact);
        } else {
            let b_idx = cust_buckets.len();
            cust_head_map.insert(norm_code.clone(), b_idx);
            cust_buckets.push((norm_code, vec![compact]));
        }
    }

    if !single_pass_actor {
        let mut actor_binds = crate::db::DynBindList::starting_at(1);
        let (actor_needs_bases, actor_base_clause) = build_recurrence_scope_clause(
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
        let actor_ense_clause = crate::db::build_ense_catalog_clause(
            actor_catalog.non_ense_order_types.clone(),
            &mut actor_binds,
            "wo.order_type",
        );
        let actor_bases_join = if actor_needs_bases {
            "LEFT JOIN bases b ON b.id = wo.base_id"
        } else {
            ""
        };
        let actor_query_str = format!(
            r#"
            SELECT
                wo.scheduled_technician_id,
                wo.resolved_jireh_tech_id,
                CASE
                    WHEN wo.scheduled_technician_id IS NULL AND wo.resolved_jireh_tech_id IS NULL
                    THEN NULLIF(TRIM(wo.jireh_official_tech), '')
                    ELSE NULL::text
                END AS jireh_official_tech_trimmed,
                NULLIF(UPPER(TRIM(wo.resolved_category)), '') AS resolved_category_upper,
                CASE
                    WHEN NULLIF(TRIM(wo.resolved_category), '') IS NULL
                    THEN UPPER(TRIM(wo.order_type))
                    ELSE NULL::text
                END AS fallback_order_type_upper,
                UPPER(TRIM(COALESCE(wo.warranty_audit_status, 'SIN_REVISAR'))) AS audit_status,
                COALESCE(wo.counts_toward_quota, TRUE) AS counts_toward_quota,
                COUNT(*)::bigint AS row_count
            FROM work_orders wo
            {actor_bases_join}
            WHERE NOT wo.is_excluded_from_ense
              {actor_ense_clause}
              {canceled_clause}
              {actor_base_clause}
              {actor_date_clause}
            GROUP BY 1, 2, 3, 4, 5, 6, 7
            "#,
            actor_bases_join = actor_bases_join,
            actor_ense_clause = actor_ense_clause,
            canceled_clause = canceled_clause,
            actor_base_clause = actor_base_clause,
            actor_date_clause = actor_date_clause,
        );

        let actor_groups: Vec<CompactActorGroupPgRow> = crate::db::apply_dyn_binds_as(
            sqlx::query_as(&actor_query_str),
            actor_binds.values(),
        )
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("get_customer_recurrence_analytics actors", e))?;

        for grp in actor_groups {
            let t_meta = grp
                .scheduled_technician_id
                .and_then(|tid| actor_catalog.techs.get(&tid));
            let jt_meta = grp
                .resolved_jireh_tech_id
                .and_then(|tid| actor_catalog.techs.get(&tid));
            let c_idx = t_meta
                .and_then(|m| m.contractor_idx)
                .or_else(|| jt_meta.and_then(|m| m.contractor_idx));

            let cat_upper_opt: Option<u16> = if let Some(ref rc) = grp.resolved_category_upper {
                Some(cat_catalog.intern_upper(rc))
            } else if let Some(ref ot) = grp.fallback_order_type_upper {
                actor_catalog.otc_cat_map.get(ot.as_str()).copied()
            } else {
                None
            };

            let is_catalog_warranty = match cat_upper_opt {
                Some(COMPACT_CAT_GARANTIA) => true,
                Some(cid) => c_idx
                    .map(|ci| {
                        let cat_upper = cat_catalog.code(cid);
                        actor_catalog.contractors[ci]
                            .warranty_category_codes
                            .iter()
                            .any(|w| w == cat_upper)
                    })
                    .unwrap_or(false),
                None => c_idx
                    .map(|ci| {
                        actor_catalog.contractors[ci]
                            .warranty_category_codes
                            .iter()
                            .any(|w| w.is_empty())
                    })
                    .unwrap_or(false),
            };
            let audit_id = audit_interner.intern(&grp.audit_status) as u16;
            let actor_contractor_id = c_idx.map(|ci| actor_catalog.contractors[ci].id);
            let actor_contractor_slot = match c_idx {
                Some(ci) => actor_catalog
                    .opt_text_interner
                    .intern(&actor_catalog.contractors[ci].name),
                None => sin_proveedor_slot,
            };
            let actor_tech_id = grp.scheduled_technician_id.or(grp.resolved_jireh_tech_id);
            let actor_tech_slot = if let Some(tm) = t_meta {
                actor_catalog.opt_text_interner.intern(&tm.full_name)
            } else if let Some(jtm) = jt_meta {
                actor_catalog.opt_text_interner.intern(&jtm.full_name)
            } else if let Some(ref raw_jtech) = grp.jireh_official_tech_trimmed {
                actor_catalog.opt_text_interner.intern(raw_jtech)
            } else {
                sin_tecnico_slot
            };

            fold_actor_counts(
                &mut actor_acc_map,
                (actor_contractor_id, actor_contractor_slot, actor_tech_id, actor_tech_slot),
                grp.row_count,
                is_catalog_warranty,
                audit_id,
                grp.counts_toward_quota,
            );
        }
    }

    // Prepare warranty scheme rules indexed by to_category_id
    let (
        active_rules_count,
        global_warranty_days,
        max_window_days,
        use_exec_anchor,
        rules_by_to,
    ) = build_rules_by_to(&warranty_cfg, &mut cat_catalog);

    let explicit_addition_included = from_mode == "include"
        && from_list.iter().any(|c| c.eq_ignore_ascii_case("ADICION"));
    let has_active_transition_filter =
        !from_list.is_empty() || !to_list.is_empty() || max_days_filter.is_some();

    struct SummaryAcc {
        total_cases: i64,
        early_cases: i64,
        sum_days: i64,
        min_days: i64,
        max_days: i64,
    }
    let mut cat_counts: HashMap<u16, i64> = HashMap::new();
    let mut summary_map: HashMap<(u16, u16), SummaryAcc> = HashMap::new();
    let mut tech_suspects_map: HashMap<String, i64> = HashMap::new();
    let mut contractor_suspects_map: HashMap<String, i64> = HashMap::new();

    let mut total_multi_customers: i64 = 0;
    let mut total_multi_orders: i64 = 0;
    let mut total_transitions: i64 = 0;
    let mut early_transitions_count: i64 = 0;
    let mut early_addition_cases_count: i64 = 0;

    let mut catalog_warranties_total: i64 = 0;
    let mut catalog_confirmed_count: i64 = 0;
    let mut catalog_pending_count: i64 = 0;
    let mut rejected_no_aplica_count: i64 = 0;
    let mut hidden_warranties_count: i64 = 0;
    let mut hidden_suspects_count: i64 = 0;
    let mut hidden_dismissed_count: i64 = 0;

    let (topk_limit, audit_limit, warranty_only_cap): (usize, usize, Option<usize>) = match mode {
        RecurrenceComputeMode::Standard { audit_limit_override } => {
            (limit, audit_limit_override.unwrap_or(limit), None)
        }
        RecurrenceComputeMode::WarrantyAuditOnly { max_audit_items } => {
            (0, max_audit_items, Some(max_audit_items))
        }
    };
    let mut matched_audit_items_count: usize = 0;
    let mut trans_heap = BoundedTopK::<TransitionWinner>::new(topk_limit);
    let mut cust_heap = BoundedTopK::<CustomerWinner>::new(topk_limit);
    let mut case_heap = BoundedTopK::<CaseWinner>::new(topk_limit);
    let mut audit_heap = BoundedTopK::<AuditItemWinner>::new(audit_limit);

    // Reusable per-customer scratch buffers
    let mut warranty_matches: Vec<Option<CompactWarrantyMatch>> = Vec::new();
    let mut seq_prev_info: Vec<Option<CompactSeqPrevTuple>> = Vec::new();
    let mut period_relations: Vec<u8> = Vec::new();
    let mut kept_indices: Vec<usize> = Vec::new();
    let mut old_to_kept_idx: HashMap<usize, usize> = HashMap::new();
    let mut kept_briefs_asc: Vec<CompactKeptBriefMeta> = Vec::new();
    let mut kept_seq_prev: Vec<Option<CompactSeqPrevTuple>> = Vec::new();
    let mut categories_seq: Vec<String> = Vec::new();

    for (cust_idx_usize, (norm_code, cust_rows)) in cust_buckets.iter_mut().enumerate() {
        if cust_idx_usize & 255 == 0
            && let Some(flag) = cancel_flag
        {
            check_export_not_cancelled_http(flag)?;
        }
        let has_in_period = cust_rows.iter().any(|r| r.in_selected_period);
        if !has_in_period {
            continue;
        }
        // Replicate old SQL filter: single-order customer kept only if catalog warranty or non-SIN_REVISAR in period
        if cust_rows.len() == 1 {
            let only = &cust_rows[0];
            if !only.is_catalog_warranty && only.audit_id == COMPACT_AUDIT_SIN_REVISAR {
                continue;
            }
        }
        if cust_rows.len() > 1 {
            cust_rows.sort_by(|a, b| {
                a.sort_ts_micros
                    .cmp(&b.sort_ts_micros)
                    .then_with(|| a.internal_number.cmp(&b.internal_number))
                    .then_with(|| a.id.cmp(&b.id))
            });
        }

        let cust_code = raw_code_overrides
            .get(&cust_rows[0].id)
            .cloned()
            .unwrap_or_else(|| norm_code.clone());
        let cust_base_idx = cust_rows.last().map(|r| r.base_idx).unwrap_or(0);
        let cust_idx = cust_idx_usize as u32;

        let cust_name_lower = if has_search {
            let resolved_name = cust_rows
                .iter()
                .find_map(|r| {
                    search_arena[r.search_idx as usize]
                        .customer_name
                        .as_deref()
                        .filter(|n| !n.trim().is_empty())
                })
                .unwrap_or("Sin nombre");
            resolved_name.to_lowercase()
        } else {
            String::new()
        };
        let cust_code_lower = if has_search {
            cust_code.to_lowercase()
        } else {
            String::new()
        };

        let warranty_cfg_ctx = RecurrenceWarrantyRules {
            rules_by_to: &rules_by_to,
            use_exec_anchor,
            global_warranty_days,
            max_window_days,
            early_addition_days,
        };
        compute_customer_warranty_matches(
            cust_rows,
            &warranty_cfg_ctx,
            &mut warranty_matches,
            &mut seq_prev_info,
        );

        if !classify_customer_period_relations(
            (period_start, period_end),
            max_window_days,
            cust_rows,
            &warranty_matches,
            &seq_prev_info,
            &mut period_relations,
        ) {
            continue;
        }

        kept_indices.clear();
        for (i, &rel) in period_relations.iter().enumerate() {
            if rel != REL_DROP {
                kept_indices.push(i);
            }
        }
        if kept_indices.is_empty() {
            continue;
        }

        old_to_kept_idx.clear();
        for (new_i, &old_i) in kept_indices.iter().enumerate() {
            old_to_kept_idx.insert(old_i, new_i);
        }

        kept_briefs_asc.clear();
        kept_seq_prev.clear();
        categories_seq.clear();

        let mut cust_has_audit_candidate = false;
        let mut cust_audit_targets_count: i64 = 0;
        let mut cust_pending_count: i64 = 0;
        let mut cust_confirmed_count: i64 = 0;
        let mut cust_hidden_confirmed_count: i64 = 0;
        let mut cust_rejected_count: i64 = 0;
        let mut cust_primary_rule_summary: Option<String> = None;
        let mut cust_audit_candidate_ids: Vec<Uuid> = Vec::new();
        let mut cust_warranty_min_gap: Option<i64> = None;

        for &orig_idx in &kept_indices {
            let r = &cust_rows[orig_idx];
            let rel = period_relations[orig_idx];
            let counts_in_period_scope = rel == REL_IN_PERIOD || rel == REL_POST_CONTINUATION;
            if counts_in_period_scope {
                *cat_counts.entry(r.cat_id).or_insert(0) += 1;
            }

            let wm = warranty_matches[orig_idx].as_ref();
            let seq_p = seq_prev_info[orig_idx].and_then(|(old_p, gap, p_cat, is_post, is_early_add)| {
                old_to_kept_idx
                    .get(&old_p)
                    .map(|&new_p| (new_p, gap, p_cat, is_post, is_early_add))
            });
            kept_seq_prev.push(seq_p);

            let effective_prev_id = wm
                .map(|m| cust_rows[m.prev_idx].id)
                .or_else(|| seq_p.map(|p| kept_briefs_asc[p.0].order.id));
            let effective_days_since_prev = wm.map(|m| m.gap_days).or_else(|| seq_p.map(|p| p.1));
            let effective_prev_cat_id = wm.map(|m| m.prev_cat_id).or_else(|| seq_p.map(|p| p.2));
            let effective_anchor_is_post = wm.map(|m| m.anchor_is_post).or_else(|| seq_p.map(|p| p.3));
            let effective_is_early_add = wm
                .map(|m| m.is_early_addition)
                .unwrap_or_else(|| seq_p.map(|p| p.4).unwrap_or(false));

            let is_suspect_pattern =
                counts_in_period_scope && wm.map(|m| m.is_rule_suspect).unwrap_or(false);
            let is_hidden_suspect = is_suspect_pattern && r.audit_id == COMPACT_AUDIT_SIN_REVISAR;
            let suspect_reason = if is_suspect_pattern {
                wm.map(|m| {
                    format!(
                        "{} → {} en {}d{}",
                        cat_catalog.label(m.prev_cat_id),
                        cat_catalog.label(r.cat_id),
                        m.gap_days,
                        if m.anchor_is_post {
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
                        cat_catalog.label(m.prev_cat_id),
                        if m.anchor_is_post {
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
                let tech_lbl = if r.tech_display_slot > 0 {
                    actor_catalog.opt_text_interner.get(r.tech_display_slot as usize)
                } else {
                    "Sin Técnico Asignado"
                };
                let contr_lbl = if r.contractor_display_slot > 0 {
                    actor_catalog.opt_text_interner.get(r.contractor_display_slot as usize)
                } else {
                    "Sin Proveedor / Técnico sin vincular"
                };
                *tech_suspects_map.entry(tech_lbl.to_string()).or_insert(0) += 1;
                *contractor_suspects_map.entry(contr_lbl.to_string()).or_insert(0) += 1;
            }

            let rule_label = wm.and_then(|m| m.format_rule_label(&cat_catalog, r.cat_id));
            let brief_meta = CompactKeptBriefMeta {
                order: *r,
                rel,
                days_since_prev: effective_days_since_prev,
                prev_order_id: effective_prev_id,
                prev_cat_id: effective_prev_cat_id,
                anchor_is_post: effective_anchor_is_post,
                rule_label,
                rule_max_days: wm.and_then(|m| m.rule_max_days),
                is_early_post_addition: effective_is_early_add,
                is_hidden_suspect,
            };

            let is_audit_candidate = counts_in_period_scope
                && (r.is_catalog_warranty
                    || r.audit_id != COMPACT_AUDIT_SIN_REVISAR
                    || is_suspect_pattern);
            if is_audit_candidate {
                cust_audit_targets_count += 1;
                if r.is_catalog_warranty {
                    match r.audit_id {
                        COMPACT_AUDIT_NO_APLICA => cust_rejected_count += 1,
                        COMPACT_AUDIT_CONFIRMADA | COMPACT_AUDIT_GARANTIA_OCULTA => {
                            cust_confirmed_count += 1
                        }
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
                    match r.audit_id {
                        COMPACT_AUDIT_GARANTIA_OCULTA => {
                            cust_confirmed_count += 1;
                            cust_hidden_confirmed_count += 1;
                        }
                        COMPACT_AUDIT_DESCARTADA_SOSPECHA => cust_rejected_count += 1,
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
                cust_audit_candidate_ids.push(r.id);
                if let Some(gd) = effective_days_since_prev {
                    cust_warranty_min_gap = Some(cust_warranty_min_gap.map(|m| m.min(gd)).unwrap_or(gd));
                }

                let matches_audit_search = if let Some(ref q) = norm_search {
                    let st = &search_arena[r.search_idx as usize];
                    let tech_s = if r.tech_display_slot > 0 {
                        actor_catalog.opt_text_interner.get(r.tech_display_slot as usize)
                    } else {
                        ""
                    };
                    cust_code_lower.contains(q)
                        || cust_name_lower.contains(q)
                        || st.order_type.to_lowercase().contains(q)
                        || st.sequential.as_deref().unwrap_or("").to_lowercase().contains(q)
                        || tech_s.to_lowercase().contains(q)
                        || st.notes_summary.as_deref().unwrap_or("").to_lowercase().contains(q)
                } else {
                    true
                };

                if matches_audit_search {
                    cust_has_audit_candidate = true;
                    if r.is_catalog_warranty {
                        catalog_warranties_total += 1;
                        match r.audit_id {
                            COMPACT_AUDIT_NO_APLICA => rejected_no_aplica_count += 1,
                            COMPACT_AUDIT_CONFIRMADA | COMPACT_AUDIT_GARANTIA_OCULTA => {
                                catalog_confirmed_count += 1
                            }
                            _ => {
                                if !r.counts_toward_quota {
                                    catalog_confirmed_count += 1;
                                } else {
                                    catalog_pending_count += 1;
                                }
                            }
                        }
                    } else {
                        match r.audit_id {
                            COMPACT_AUDIT_GARANTIA_OCULTA => hidden_warranties_count += 1,
                            COMPACT_AUDIT_DESCARTADA_SOSPECHA => hidden_dismissed_count += 1,
                            _ => {
                                if is_hidden_suspect {
                                    hidden_suspects_count += 1;
                                }
                            }
                        }
                    }

                    let audit_rank = if is_hidden_suspect {
                        0u8
                    } else if r.is_catalog_warranty && r.audit_id == COMPACT_AUDIT_SIN_REVISAR {
                        1u8
                    } else if r.audit_id == COMPACT_AUDIT_GARANTIA_OCULTA
                        || r.audit_id == COMPACT_AUDIT_CONFIRMADA
                    {
                        2u8
                    } else if r.audit_id == COMPACT_AUDIT_NO_APLICA {
                        3u8
                    } else {
                        4u8
                    };

                    matched_audit_items_count += 1;
                    if let Some(max_cap) = warranty_only_cap
                        && matched_audit_items_count > max_cap
                    {
                        return Err((
                            StatusCode::PAYLOAD_TOO_LARGE,
                            format!(
                                "El reporte de garantías excede el límite seguro de {} registros por archivo Excel. Acota el período o filtra por base para exportarlo.",
                                max_cap
                            ),
                        ));
                    }

                    audit_heap.push(AuditItemWinner {
                        cust_idx,
                        cust_code: cust_code.clone(),
                        id: r.id,
                        audit_rank,
                        order_date: r.effective_start_date,
                        meta: brief_meta.clone(),
                        suspect_reason,
                    });
                }
            }

            let cat_label = cat_catalog.label(r.cat_id);
            if categories_seq.last().map(String::as_str) != Some(cat_label) {
                categories_seq.push(cat_label.to_string());
            }
            kept_briefs_asc.push(brief_meta);
        }

        if cust_has_audit_candidate
            && let (Some(first_b), Some(last_b)) = (kept_briefs_asc.first(), kept_briefs_asc.last())
        {
            let (overall_status_rank, overall_status) = if cust_pending_count > 0 {
                (0u8, "PENDIENTE")
            } else if cust_confirmed_count > 0 && cust_rejected_count > 0 {
                (1u8, "MIXTO")
            } else if cust_confirmed_count > 0 {
                (2u8, "GARANTIA")
            } else {
                (3u8, "NO_APLICA")
            };
            case_heap.push(CaseWinner {
                cust_idx,
                cust_code: cust_code.clone(),
                base_idx: cust_base_idx,
                overall_status_rank,
                overall_status,
                auditable_orders_count: cust_audit_targets_count,
                pending_count: cust_pending_count,
                confirmed_count: cust_confirmed_count,
                hidden_confirmed_count: cust_hidden_confirmed_count,
                rejected_count: cust_rejected_count,
                primary_rule_summary: cust_primary_rule_summary,
                audit_candidate_ids_asc: cust_audit_candidate_ids,
                min_gap_days: cust_warranty_min_gap,
                latest_order_date: last_b.order.effective_start_date,
                oldest_order_date: first_b.order.effective_start_date,
                kept_briefs_asc: kept_briefs_asc.clone(),
            });
        }

        if kept_briefs_asc.len() < 2 {
            continue;
        }

        let mut customer_min_gap = i64::MAX;
        let mut has_early_rec = false;
        let mut has_early_add = false;
        let mut matching_trans_for_customer: i64 = 0;

        for i in 1..kept_briefs_asc.len() {
            if kept_briefs_asc[i].rel == REL_PREV_REFERENCE {
                continue;
            }
            let prev_meta = &kept_briefs_asc[i - 1];
            let curr_meta = &kept_briefs_asc[i];
            let prev_o = &prev_meta.order;
            let curr_o = &curr_meta.order;

            let days_between = kept_seq_prev[i]
                .map(|p| p.1)
                .unwrap_or_else(|| {
                    (curr_o.effective_start_date - prev_o.effective_end_date)
                        .num_days()
                        .max(0)
                });
            let is_add_to_rep =
                prev_o.cat_id == COMPACT_CAT_ADICION && curr_o.cat_id == COMPACT_CAT_REPARACION;
            let is_early_add = is_add_to_rep && days_between <= early_addition_days;

            if early_addition_only
                && is_add_to_rep
                && days_between > early_addition_days
                && !explicit_addition_included
            {
                continue;
            }

            let summary_entry = summary_map
                .entry((prev_o.cat_id, curr_o.cat_id))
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

            if !matches_filter_set(cat_catalog.code(prev_o.cat_id), &from_list, from_mode) {
                continue;
            }
            if !matches_filter_set(cat_catalog.code(curr_o.cat_id), &to_list, to_mode) {
                continue;
            }
            if let Some(max_d) = max_days_filter
                && days_between > max_d
            {
                continue;
            }

            if let Some(ref q) = norm_search {
                let st_prev = &search_arena[prev_o.search_idx as usize];
                let st_curr = &search_arena[curr_o.search_idx as usize];
                let matches_cust = cust_code_lower.contains(q)
                    || cust_name_lower.contains(q)
                    || st_prev.order_type.to_lowercase().contains(q)
                    || st_curr.order_type.to_lowercase().contains(q)
                    || st_prev
                        .notes_summary
                        .as_deref()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(q)
                    || st_curr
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
            let same_tech = prev_o.tech_norm_slot > 0 && prev_o.tech_norm_slot == curr_o.tech_norm_slot;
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
            total_transitions += 1;

            let anchor_is_post = kept_seq_prev[i].map(|p| p.3).unwrap_or(false);
            trans_heap.push(TransitionWinner {
                cust_idx,
                cust_code: cust_code.clone(),
                base_idx: cust_base_idx,
                days_between,
                to_order_date: curr_o.effective_start_date,
                from_id: prev_o.id,
                to_id: curr_o.id,
                anchor_is_post,
                is_early,
                is_early_post_addition: is_early_add,
                same_technician: same_tech,
                from_meta: prev_meta.clone(),
                to_meta: curr_meta.clone(),
            });
        }

        if has_active_transition_filter && matching_trans_for_customer == 0 {
            continue;
        }
        if let Some(ref q) = norm_search {
            let matches_any = cust_code_lower.contains(q)
                || cust_name_lower.contains(q)
                || kept_briefs_asc.iter().any(|b| {
                    let st = &search_arena[b.order.search_idx as usize];
                    st.order_type.to_lowercase().contains(q)
                        || st
                            .notes_summary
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
            customer_min_gap = kept_seq_prev.iter().flatten().map(|p| p.1).min().unwrap_or(0);
        }

        let (Some(first_brief), Some(last_brief)) = (kept_briefs_asc.first(), kept_briefs_asc.last()) else {
            continue;
        };
        let oldest_date = first_brief.order.effective_start_date;
        let latest_date = last_brief.order.effective_start_date;
        total_multi_customers += 1;
        total_multi_orders += kept_briefs_asc.len() as i64;

        cust_heap.push(CustomerWinner {
            cust_idx,
            cust_code,
            base_idx: cust_base_idx,
            total_orders: kept_briefs_asc.len() as i64,
            matching_transitions_count: matching_trans_for_customer,
            min_gap_days: customer_min_gap,
            latest_order_date: latest_date,
            oldest_order_date: oldest_date,
            categories_sequence: categories_seq.clone(),
            has_early_recurrence: has_early_rec,
            has_early_post_addition: has_early_add,
            kept_briefs_asc: std::mem::take(&mut kept_briefs_asc),
        });
    }

    // Collect deduplicated winning order IDs for Phase 2 hydration
    let trans_winners = trans_heap.into_sorted_vec();
    let cust_winners = cust_heap.into_sorted_vec();
    let case_winners = case_heap.into_sorted_vec();
    let audit_winners = audit_heap.into_sorted_vec();

    let mut winner_cust_set: std::collections::HashSet<u32> = std::collections::HashSet::new();
    for w in &trans_winners {
        winner_cust_set.insert(w.cust_idx);
    }
    for w in &cust_winners {
        winner_cust_set.insert(w.cust_idx);
    }
    for w in &case_winners {
        winner_cust_set.insert(w.cust_idx);
    }
    for w in &audit_winners {
        winner_cust_set.insert(w.cust_idx);
    }

    if let Some(flag) = cancel_flag {
        check_export_not_cancelled_http(flag)?;
    }

    let (hydrated_map, winner_cust_names) =
        hydrate_winning_orders_map(tx, &cust_buckets, &winner_cust_set).await?;

    let transitions_out: Vec<RecurrenceTransitionPair> = trans_winners
        .into_iter()
        .filter_map(|w| {
            let from_hyd = hydrated_map.get(&w.from_id)?;
            let to_hyd = hydrated_map.get(&w.to_id)?;
            let customer_name = winner_cust_names
                .get(&w.cust_idx)
                .cloned()
                .unwrap_or_else(|| "Sin nombre".to_string());
            let base_name = actor_catalog
                .base_names
                .get(w.base_idx as usize)
                .cloned()
                .unwrap_or_else(|| "Sin base".to_string());
            Some(RecurrenceTransitionPair {
                customer_code: w.cust_code,
                customer_name,
                base_name,
                days_between: w.days_between,
                anchor_mode: if w.anchor_is_post {
                    "POST_CIERRE".to_string()
                } else {
                    "DESDE_REGISTRO".to_string()
                },
                is_early: w.is_early,
                is_early_post_addition: w.is_early_post_addition,
                same_technician: w.same_technician,
                from_order: build_compact_brief_from_hydrated(
                    &w.from_meta,
                    from_hyd,
                    &cat_catalog,
                    &actor_catalog,
                    &tab_interner,
                    &audit_interner,
                ),
                to_order: build_compact_brief_from_hydrated(
                    &w.to_meta,
                    to_hyd,
                    &cat_catalog,
                    &actor_catalog,
                    &tab_interner,
                    &audit_interner,
                ),
            })
        })
        .collect();

    let customers_out: Vec<RecurrenceCustomerGroup> = cust_winners
        .into_iter()
        .map(|w| {
            let customer_name = winner_cust_names
                .get(&w.cust_idx)
                .cloned()
                .unwrap_or_else(|| "Sin nombre".to_string());
            let base_name = actor_catalog
                .base_names
                .get(w.base_idx as usize)
                .cloned()
                .unwrap_or_else(|| "Sin base".to_string());
            let mut orders_desc: Vec<RecurrenceOrderBrief> = w
                .kept_briefs_asc
                .iter()
                .filter_map(|m| {
                    hydrated_map.get(&m.order.id).map(|h| {
                        build_compact_brief_from_hydrated(
                            m,
                            h,
                            &cat_catalog,
                            &actor_catalog,
                            &tab_interner,
                            &audit_interner,
                        )
                    })
                })
                .collect();
            orders_desc.reverse();
            RecurrenceCustomerGroup {
                customer_code: w.cust_code,
                customer_name,
                base_name,
                total_orders: w.total_orders,
                matching_transitions_count: w.matching_transitions_count,
                min_gap_days: w.min_gap_days,
                latest_order_date: w.latest_order_date,
                oldest_order_date: w.oldest_order_date,
                categories_sequence: w.categories_sequence,
                has_early_recurrence: w.has_early_recurrence,
                has_early_post_addition: w.has_early_post_addition,
                orders: orders_desc,
            }
        })
        .collect();

    let warranty_customer_cases: Vec<WarrantyAuditCustomerCase> = case_winners
        .into_iter()
        .map(|w| {
            let customer_name = winner_cust_names
                .get(&w.cust_idx)
                .cloned()
                .unwrap_or_else(|| "Sin nombre".to_string());
            let base_name = actor_catalog
                .base_names
                .get(w.base_idx as usize)
                .cloned()
                .unwrap_or_else(|| "Sin base".to_string());
            let mut latest_notes_preview: Option<String> = None;
            for cid in &w.audit_candidate_ids_asc {
                if let Some(ns) = hydrated_map.get(cid).and_then(|h| h.notes_summary.as_ref()) {
                    latest_notes_preview = Some(ns.clone());
                }
            }
            let mut orders_desc: Vec<RecurrenceOrderBrief> = w
                .kept_briefs_asc
                .iter()
                .filter_map(|m| {
                    hydrated_map.get(&m.order.id).map(|h| {
                        build_compact_brief_from_hydrated(
                            m,
                            h,
                            &cat_catalog,
                            &actor_catalog,
                            &tab_interner,
                            &audit_interner,
                        )
                    })
                })
                .collect();
            orders_desc.reverse();
            let total_case_orders = orders_desc.len() as i64;
            WarrantyAuditCustomerCase {
                customer_code: w.cust_code,
                customer_name,
                base_name,
                total_case_orders,
                auditable_orders_count: w.auditable_orders_count,
                pending_count: w.pending_count,
                confirmed_count: w.confirmed_count,
                hidden_confirmed_count: w.hidden_confirmed_count,
                rejected_count: w.rejected_count,
                overall_status: w.overall_status.to_string(),
                primary_rule_summary: w.primary_rule_summary,
                latest_notes_preview,
                min_gap_days: w.min_gap_days,
                latest_order_date: w.latest_order_date,
                oldest_order_date: w.oldest_order_date,
                orders: orders_desc,
            }
        })
        .collect();

    let audit_items_out: Vec<WarrantyAuditOrderItem> = audit_winners
        .into_iter()
        .filter_map(|w| {
            let hyd = hydrated_map.get(&w.id)?;
            let customer_name = winner_cust_names
                .get(&w.cust_idx)
                .cloned()
                .unwrap_or_else(|| "Sin nombre".to_string());
            let o = &w.meta.order;
            let tech_name = if o.tech_display_slot > 0 {
                Some(actor_catalog.opt_text_interner.get(o.tech_display_slot as usize).to_string())
            } else {
                None
            };
            let contractor_name = if o.contractor_display_slot > 0 {
                Some(actor_catalog.opt_text_interner.get(o.contractor_display_slot as usize).to_string())
            } else {
                None
            };
            let base_name = actor_catalog
                .base_names
                .get(o.base_idx as usize)
                .cloned()
                .unwrap_or_else(|| "Sin base".to_string());
            let rel_text = rel_str(w.meta.rel);
            Some(WarrantyAuditOrderItem {
                id: w.id,
                version: hyd.version,
                customer_code: w.cust_code,
                customer_name: Some(customer_name),
                sequential: hyd.sequential.clone(),
                order_type: hyd.order_type.clone(),
                category_code: cat_catalog.code(o.cat_id).to_string(),
                category_label: cat_catalog.label(o.cat_id).to_string(),
                category_color: cat_catalog.color(o.cat_id).to_string(),
                order_date: o.effective_start_date,
                completed_at: hyd.jireh_completed_at,
                resolved_tab: tab_interner.get(o.tab_id as usize).to_string(),
                status_label: hyd.status_label.clone(),
                base_name,
                tech_name,
                contractor_name,
                is_catalog_warranty: o.is_catalog_warranty,
                is_hidden_warranty_suspect: w.meta.is_hidden_suspect,
                suspect_reason: w.suspect_reason,
                matched_rule_label: w.meta.rule_label,
                in_selected_period: w.meta.rel == REL_IN_PERIOD,
                period_relation: rel_text.to_string(),
                previous_order_id: w.meta.prev_order_id,
                previous_category_label: w
                    .meta
                    .prev_cat_id
                    .map(|cid| cat_catalog.label(cid).to_string()),
                days_since_previous: w.meta.days_since_prev,
                warranty_audit_status: audit_interner.get(o.audit_id as usize).to_string(),
                warranty_audit_notes: hyd.warranty_audit_notes.clone(),
                warranty_audited_at: hyd.warranty_audited_at,
                counts_toward_quota: o.counts_toward_quota,
                notes_summary: hyd.notes_summary.clone(),
            })
        })
        .collect();

    let mut category_options: Vec<RecurrenceCategoryOption> = cat_counts
        .into_iter()
        .map(|(cat_id, count)| RecurrenceCategoryOption {
            code: cat_catalog.code(cat_id).to_string(),
            name: cat_catalog.label(cat_id).to_string(),
            color: cat_catalog.color(cat_id).to_string(),
            count,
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
        .map(|((from_id, to_id), acc)| {
            let from_code = cat_catalog.code(from_id);
            let to_code = cat_catalog.code(to_id);
            let avg = if acc.total_cases > 0 {
                ((acc.sum_days as f64 / acc.total_cases as f64) * 10.0).round() / 10.0
            } else {
                0.0
            };
            RecurrenceTransitionSummary {
                is_addition_to_repair: from_code == "ADICION" && to_code == "REPARACION",
                from_category: from_code.to_string(),
                from_label: cat_catalog.label(from_id).to_string(),
                from_color: cat_catalog.color(from_id).to_string(),
                to_category: to_code.to_string(),
                to_label: cat_catalog.label(to_id).to_string(),
                to_color: cat_catalog.color(to_id).to_string(),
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

    let (contractor_impacts, tech_impacts) = assemble_actor_impacts(
        actor_acc_map,
        &actor_catalog,
        &contractor_suspects_map,
        &tech_suspects_map,
    );

    let net_real_warranties =
        (catalog_warranties_total - rejected_no_aplica_count) + hidden_warranties_count;
    let net_confirmed_warranties = catalog_confirmed_count + hidden_warranties_count;

    Ok(DashboardCustomerRecurrenceResponse {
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
        transitions: transitions_out,
        customers: customers_out,
        warranty_audit: WarrantyAuditDashboardPayload {
            policy: WarrantyPolicySummary {
                default_warranty_days: warranty_cfg.policy.default_warranty_days,
                use_execution_date_anchor: warranty_cfg.policy.use_execution_date_anchor,
                active_rules_count,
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
            items: audit_items_out,
            customer_cases: warranty_customer_cases,
            contractor_impacts,
            tech_impacts,
        },
    })
}
