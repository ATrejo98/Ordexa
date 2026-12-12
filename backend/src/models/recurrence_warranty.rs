use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Deserialize)]
pub struct DashboardCustomerRecurrenceQueryParams {
    pub base: Option<String>,
    pub bases: Option<String>,
    pub base_mode: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub month: Option<String>,
    pub include_canceled: Option<bool>,
    pub from_category: Option<String>,
    pub from_categories: Option<String>,
    pub from_mode: Option<String>,
    pub to_category: Option<String>,
    pub to_categories: Option<String>,
    pub to_mode: Option<String>,
    pub max_days: Option<i64>,
    pub early_addition_only: Option<bool>,
    pub early_addition_days: Option<i64>,
    pub search: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecurrenceCategoryOption {
    pub code: String,
    pub name: String,
    pub color: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecurrenceTransitionSummary {
    pub from_category: String,
    pub from_label: String,
    pub from_color: String,
    pub to_category: String,
    pub to_label: String,
    pub to_color: String,
    pub total_cases: i64,
    pub early_cases: i64,
    pub avg_days: f64,
    pub min_days: i64,
    pub max_days: i64,
    pub is_addition_to_repair: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct WarrantyPolicySettings {
    pub id: Uuid,
    pub default_warranty_days: i32,
    pub use_execution_date_anchor: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarrantySchemeRule {
    pub id: Uuid,
    pub from_category_code: String,
    pub to_category_code: String,
    pub from_category_label: String,
    pub from_category_color: String,
    pub to_category_label: String,
    pub to_category_color: String,
    pub custom_max_days: Option<i32>,
    pub effective_max_days: i32,
    pub require_executed_previous: bool,
    pub priority_order: i32,
    pub is_active: bool,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarrantyRulesConfigResponse {
    pub policy: WarrantyPolicySettings,
    pub rules: Vec<WarrantySchemeRule>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateWarrantyPolicyRequest {
    pub default_warranty_days: i32,
    pub use_execution_date_anchor: bool,
}

#[derive(Debug, Deserialize)]
pub struct SaveWarrantySchemeRuleRequest {
    pub from_category_code: String,
    pub to_category_code: String,
    pub custom_max_days: Option<i32>,
    pub require_executed_previous: Option<bool>,
    pub priority_order: Option<i32>,
    pub is_active: Option<bool>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarrantyPolicySummary {
    pub default_warranty_days: i32,
    pub use_execution_date_anchor: bool,
    pub active_rules_count: i64,
    pub effective_lookback_days: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecurrenceOrderBrief {
    pub id: Uuid,
    pub sequential: Option<String>,
    pub order_type: String,
    pub category_code: String,
    pub category_label: String,
    pub category_color: String,
    pub order_date: NaiveDate,
    pub origin_registered_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub resolved_tab: String,
    pub status_label: String,
    pub source_system: Option<String>,
    pub base_name: String,
    pub sector_name: Option<String>,
    pub colonia: Option<String>,
    pub tech_name: Option<String>,
    pub contractor_name: Option<String>,
    pub notes_summary: Option<String>,
    pub days_since_previous: Option<i64>,
    pub previous_order_id: Option<Uuid>,
    pub previous_category_label: Option<String>,
    pub anchor_mode: Option<String>,
    pub matched_rule_label: Option<String>,
    pub matched_rule_max_days: Option<i64>,
    pub is_early_post_addition: bool,
    pub in_selected_period: bool,
    pub period_relation: String,
    pub counts_toward_quota: bool,
    pub warranty_audit_status: String,
    pub warranty_audit_notes: Option<String>,
    pub is_catalog_warranty: bool,
    pub is_hidden_warranty_suspect: bool,
    pub version: i32,
}

#[derive(Debug, Deserialize)]
pub struct UpdateWarrantyAuditRequest {
    pub audit_status: String,
    pub notes: Option<String>,
    #[serde(default)]
    pub expected_version: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarrantyAuditUpdateResult {
    pub id: Uuid,
    pub warranty_audit_status: String,
    pub warranty_audit_notes: Option<String>,
    pub warranty_audited_at: Option<DateTime<Utc>>,
    pub counts_toward_quota: bool,
    pub quota_exempt_reason: Option<String>,
    pub version: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarrantyAuditSummary {
    pub catalog_warranties_total: i64,
    pub catalog_confirmed_count: i64,
    pub catalog_pending_count: i64,
    pub rejected_no_aplica_count: i64,
    pub hidden_warranties_count: i64,
    pub hidden_suspects_count: i64,
    pub hidden_dismissed_count: i64,
    pub net_real_warranties: i64,
    pub net_confirmed_warranties: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarrantyAuditOrderItem {
    pub id: Uuid,
    pub version: i32,
    pub customer_code: String,
    pub customer_name: Option<String>,
    pub sequential: Option<String>,
    pub order_type: String,
    pub category_code: String,
    pub category_label: String,
    pub category_color: String,
    pub order_date: NaiveDate,
    pub completed_at: Option<DateTime<Utc>>,
    pub resolved_tab: String,
    pub status_label: String,
    pub base_name: String,
    pub tech_name: Option<String>,
    pub contractor_name: Option<String>,
    pub is_catalog_warranty: bool,
    pub is_hidden_warranty_suspect: bool,
    pub suspect_reason: Option<String>,
    pub matched_rule_label: Option<String>,
    pub in_selected_period: bool,
    pub period_relation: String,
    pub previous_order_id: Option<Uuid>,
    pub previous_category_label: Option<String>,
    pub days_since_previous: Option<i64>,
    pub warranty_audit_status: String,
    pub warranty_audit_notes: Option<String>,
    pub warranty_audited_at: Option<DateTime<Utc>>,
    pub counts_toward_quota: bool,
    pub notes_summary: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarrantyAuditCustomerCase {
    pub customer_code: String,
    pub customer_name: String,
    pub base_name: String,
    pub total_case_orders: i64,
    pub auditable_orders_count: i64,
    pub pending_count: i64,
    pub confirmed_count: i64,
    pub hidden_confirmed_count: i64,
    pub rejected_count: i64,
    pub overall_status: String,
    pub primary_rule_summary: Option<String>,
    pub latest_notes_preview: Option<String>,
    pub min_gap_days: Option<i64>,
    pub latest_order_date: NaiveDate,
    pub oldest_order_date: NaiveDate,
    pub orders: Vec<RecurrenceOrderBrief>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarrantyActorImpact {
    pub actor_id: Option<Uuid>,
    pub actor_name: String,
    pub secondary_label: Option<String>,
    pub total_active_orders: i64,
    pub regular_orders: i64,
    pub rejected_warranties_added: i64,
    pub computable_orders: i64,
    pub confirmed_warranties: i64,
    pub pending_catalog_warranties: i64,
    pub hidden_warranties_deducted: i64,
    pub net_real_warranties: i64,
    pub hidden_suspects_pending: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarrantyAuditDashboardPayload {
    pub policy: WarrantyPolicySummary,
    pub summary: WarrantyAuditSummary,
    pub items: Vec<WarrantyAuditOrderItem>,
    pub customer_cases: Vec<WarrantyAuditCustomerCase>,
    pub contractor_impacts: Vec<WarrantyActorImpact>,
    pub tech_impacts: Vec<WarrantyActorImpact>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecurrenceTransitionPair {
    pub customer_code: String,
    pub customer_name: String,
    pub base_name: String,
    pub days_between: i64,
    pub anchor_mode: String,
    pub is_early: bool,
    pub is_early_post_addition: bool,
    pub same_technician: bool,
    pub from_order: RecurrenceOrderBrief,
    pub to_order: RecurrenceOrderBrief,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecurrenceCustomerGroup {
    pub customer_code: String,
    pub customer_name: String,
    pub base_name: String,
    pub total_orders: i64,
    pub matching_transitions_count: i64,
    pub min_gap_days: i64,
    pub latest_order_date: NaiveDate,
    pub oldest_order_date: NaiveDate,
    pub categories_sequence: Vec<String>,
    pub has_early_recurrence: bool,
    pub has_early_post_addition: bool,
    pub orders: Vec<RecurrenceOrderBrief>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardCustomerRecurrenceResponse {
    pub include_canceled: bool,
    pub early_addition_only: bool,
    pub early_addition_days: i64,
    pub total_multi_customers: i64,
    pub total_multi_orders: i64,
    pub total_transitions: i64,
    pub early_transitions_count: i64,
    pub early_addition_cases_count: i64,
    pub category_options: Vec<RecurrenceCategoryOption>,
    pub transitions_summary: Vec<RecurrenceTransitionSummary>,
    pub transitions: Vec<RecurrenceTransitionPair>,
    pub customers: Vec<RecurrenceCustomerGroup>,
    pub warranty_audit: WarrantyAuditDashboardPayload,
}

