use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub struct DashboardQueryParams {
    pub base: Option<String>,
    pub bases: Option<String>,
    pub base_mode: Option<String>,
    pub limit: Option<i64>,
    pub category: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub month: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct DashboardDrilldownQueryParams {
    pub base: Option<String>,
    pub bases: Option<String>,
    pub base_mode: Option<String>,
    pub exact_base: Option<String>,
    pub colonia: Option<String>,
    pub sector: Option<String>,
    pub order_type: Option<String>,
    pub category: Option<String>,
    pub status_scope: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub month: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct DashboardZonesQueryParams {
    pub base: Option<String>,
    pub bases: Option<String>,
    pub base_mode: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub month: Option<String>,
    pub limit: Option<i64>,
    pub zone_mode: Option<String>,
    pub status_scope: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ZoneMetricItem {
    pub zone_name: String,
    pub base_name: String,
    pub base_code: String,
    pub linked_sector_name: Option<String>,
    pub total: i64,
    pub pendientes: i64,
    pub programadas: i64,
    pub finalizadas: i64,
    pub anuladas: i64,
    pub instalaciones: i64,
    pub reparaciones: i64,
    pub retiros: i64,
    pub adiciones: i64,
    pub garantias: i64,
    pub traslados: i64,
    pub otras: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct BaseZonesBreakdown {
    pub base_id: Uuid,
    pub base_name: String,
    pub base_code: String,
    pub total: i64,
    pub pendientes: i64,
    pub programadas: i64,
    pub finalizadas: i64,
    pub anuladas: i64,
    pub distinct_zones_count: i64,
    pub total_instalaciones: i64,
    pub total_reparaciones: i64,
    pub total_retiros: i64,
    pub total_otros: i64,
    pub top_installations: Vec<ZoneMetricItem>,
    pub top_repairs: Vec<ZoneMetricItem>,
    pub top_all_zones: Vec<ZoneMetricItem>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct DashboardZonesStatsResponse {
    pub total_ense: i64,
    pub zone_mode: String,
    pub status_scope: String,
    pub limit: i64,
    pub bases: Vec<BaseZonesBreakdown>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct TopNeighborhoodRepair {
    pub colonia: String,
    pub base_name: String,
    pub base_code: String,
    pub total: i64,
    pub pendientes: i64,
    pub programadas: i64,
    pub finalizadas: i64,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct TopOldestOrder {
    pub id: Uuid,
    pub customer_code: String,
    pub sequential: Option<String>,
    pub customer_name: Option<String>,
    pub order_type: String,
    pub operation_category: Option<String>,
    pub colonia: Option<String>,
    pub sector: Option<String>,
    pub base_name: String,
    pub origin_registered_at: Option<DateTime<Utc>>,
    pub scheduled_date: Option<NaiveDate>,
    pub scheduled_technician_name: Option<String>,
    pub mct_status_code: Option<String>,
    pub mct_status_name: Option<String>,
    pub antiquity_days: i32,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct TopSubcategoryType {
    pub order_type: String,
    pub operation_category: String,
    pub total: i64,
    pub pendientes: i64,
    pub programadas: i64,
    pub finalizadas: i64,
    pub anuladas: i64,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct DashboardDrilldownOrder {
    pub id: Uuid,
    pub internal_number: i64,
    pub customer_code: String,
    pub sequential: Option<String>,
    pub customer_name: Option<String>,
    pub order_type: String,
    pub operation_category: Option<String>,
    pub colonia: Option<String>,
    pub sector: Option<String>,
    pub base_name: String,
    pub origin_registered_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub scheduled_date: Option<NaiveDate>,
    pub scheduled_technician_id: Option<Uuid>,
    pub scheduled_technician_name: Option<String>,
    pub jireh_official_tech: Option<String>,
    pub source_system: Option<String>,
    pub mct_status_code: Option<String>,
    pub mct_status_name: Option<String>,
    pub jireh_official_status: Option<String>,
    pub operational_category: Option<String>,
    pub priority_level: i32,
    pub version: i32,
    pub antiquity_days: i32,
}


#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct DashboardKpis {
    pub total: i64,
    pub finalizadas: i64,
    pub programadas: i64,
    pub pendientes: i64,
    pub anuladas: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardStatusItem {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub color_hex: String,
    pub target_tab: String,
    pub sort_order: i32,
    pub count: i64,
    pub percentage: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardGeneralStats {
    pub total_ense: i64,
    pub statuses: Vec<DashboardStatusItem>,
    pub unmapped_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardCategoryItem {
    pub id: Option<Uuid>,
    pub code: String,
    pub name: String,
    pub color: String,
    pub description: Option<String>,
    pub total: i64,
    pub pendientes: i64,
    pub programadas: i64,
    pub finalizadas: i64,
    pub anuladas: i64,
    pub percentage: f64,
    pub top_types: Vec<TopSubcategoryType>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardCategoriesStats {
    pub total_ense: i64,
    pub categories: Vec<DashboardCategoryItem>,
    pub unclassified_category: Option<DashboardCategoryItem>,
}

#[derive(Debug, Deserialize)]
pub struct DashboardTechniciansQueryParams {
    pub month: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub base: Option<String>,
    pub bases: Option<String>,
    pub base_mode: Option<String>,
    pub contractor_id: Option<Uuid>,
    pub contractors: Option<String>,
    pub contractor_mode: Option<String>,
    pub technician_id: Option<Uuid>,
    pub technicians: Option<String>,
    pub technician_mode: Option<String>,
    pub category: Option<String>,
    pub categories: Option<String>,
    pub category_mode: Option<String>,
    pub only_with_activity: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TechnicianDayCell {
    pub date: String,
    pub day: u32,
    pub executed_count: i64,
    pub counted_executed_count: i64,
    pub route_total_count: i64,
    pub exempt_count: i64,
    pub counted_route_count: i64,
    pub unassigned_route_count: i64,
    pub rescheduled_count: i64,
    pub active_or_other_count: i64,
    pub effectiveness_pct: f64,
    pub day_role_code: Option<String>,
    pub day_role_name: Option<String>,
    pub contract_limit: Option<i32>,
    pub effective_target: Option<i32>,
    pub can_justify_shortage: bool,
    pub shortage_justified: bool,
    pub shortage_justification_note: Option<String>,
    pub quota_compliance_pct: Option<f64>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TechnicianMonthlyRow {
    pub technician_id: Uuid,
    pub code: String,
    pub full_name: String,
    pub contractor_id: Option<Uuid>,
    pub contractor_name: String,
    pub base_name: String,
    #[serde(default = "default_true")]
    pub is_active: bool,
    pub allow_mixed_categories: bool,
    pub total_executed: i64,
    pub total_counted_executed: i64,
    pub total_route: i64,
    pub total_counted_route: i64,
    pub total_exempt_warranties: i64,
    pub total_rejected_warranties: i64,
    pub total_unassigned_route: i64,
    pub total_rescheduled: i64,
    pub total_active_or_other: i64,
    pub effectiveness_pct: f64,
    pub active_days_count: i64,
    pub avg_executed_per_active_day: f64,
    pub total_contract_target: i64,
    pub total_effective_target: i64,
    pub quota_compliance_pct: Option<f64>,
    pub under_quota_days_count: i64,
    pub justified_shortage_days_count: i64,
    pub daily_breakdown: Vec<TechnicianDayCell>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContractorProductivitySummary {
    pub contractor_id: Option<Uuid>,
    pub contractor_name: String,
    pub active_technicians_count: i64,
    pub total_executed: i64,
    pub total_counted_executed: i64,
    pub total_route: i64,
    pub total_counted_route: i64,
    pub total_exempt_warranties: i64,
    pub total_rejected_warranties: i64,
    pub effectiveness_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JustifyTechnicianDayShortageRequest {
    pub technician_id: Uuid,
    pub work_date: NaiveDate,
    pub justified: bool,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailyAggregateBar {
    pub date: String,
    pub day: u32,
    pub executed_count: i64,
    pub route_total_count: i64,
    pub unassigned_route_count: i64,
    pub rescheduled_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardTechniciansProductivityResponse {
    pub month: String,
    pub date_from: String,
    pub date_to: String,
    pub days_in_month: Vec<String>,
    pub total_executed: i64,
    pub total_counted_executed: i64,
    pub total_route: i64,
    pub total_counted_route: i64,
    pub total_exempt_warranties: i64,
    pub total_unassigned_route: i64,
    pub total_rescheduled: i64,
    pub global_effectiveness_pct: f64,
    pub active_technicians_count: i64,
    pub daily_totals: Vec<DailyAggregateBar>,
    pub contractor_totals: Vec<ContractorProductivitySummary>,
    pub technicians: Vec<TechnicianMonthlyRow>,
}

#[derive(Debug, Deserialize)]
pub struct TechnicianDayOrdersQueryParams {
    pub technician_id: Uuid,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub month: Option<String>,
    pub base: Option<String>,
    pub bases: Option<String>,
    pub base_mode: Option<String>,
    pub category: Option<String>,
    pub categories: Option<String>,
    pub category_mode: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct TechnicianDayOrderDetail {
    pub work_order_id: Uuid,
    pub route_history_id: Option<Uuid>,
    pub customer_code: String,
    pub sequential: Option<String>,
    pub customer_name: Option<String>,
    pub order_type: String,
    pub operation_category: Option<String>,
    pub colonia: Option<String>,
    pub sector: Option<String>,
    pub base_name: String,
    pub route_date: NaiveDate,
    pub day_status: String,
    pub mct_label: Option<String>,
    pub mct_color: Option<String>,
    pub notes: Option<String>,
    pub jireh_official_status: Option<String>,
    pub jireh_completed_at: Option<DateTime<Utc>>,
    pub scheduled_date: Option<NaiveDate>,
    pub can_discard_from_route: bool,
    pub counts_toward_quota: bool,
    pub quota_exempt_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct AvailableMonth {
    pub month_str: String,
    pub count: i64,
}

