use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

use crate::services::jireh_parser::ParsedJirehOrder;

#[derive(Debug, Serialize, Deserialize)]
pub struct ImportSummary {
    pub file_name: String,
    pub total_rows: usize,
    pub imported_new: usize,
    pub updated: usize,
    pub skipped_non_ense: usize,
    pub errors: Vec<String>,
}


#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct FieldDiff {
    pub field_key: String,
    pub field_label: String,
    pub old_value: Option<String>,
    pub new_value: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ImportPreviewNewOrder {
    pub customer_code: String,
    pub sequential: String,
    pub customer_name: String,
    pub order_type: String,
    pub sucursal: String,
    pub estado: Option<String>,
    pub tecnico: Option<String>,
    pub sector: Option<String>,
    pub barrio: Option<String>,
    pub plan_name: Option<String>,
    pub fecha_registro: Option<String>,
    pub fecha_fin: Option<String>,
    pub origin_notes: Option<String>,
    pub order_reason: Option<String>,
    pub requires_fecha_fin: bool,
    #[serde(default = "default_source_system")]
    pub source_system: String,
    #[serde(default)]
    pub existing_order_version: Option<i32>,
    pub raw_order: ParsedJirehOrder,
}

fn default_source_system() -> String {
    "JIREH".to_string()
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ImportPreviewUpdatedOrder {
    pub customer_code: String,
    pub sequential: String,
    pub customer_name: String,
    pub order_type: String,
    pub sucursal: String,
    pub changes: Vec<FieldDiff>,
    pub requires_fecha_fin: bool,
    #[serde(default = "default_source_system")]
    pub source_system: String,
    #[serde(default)]
    pub existing_order_version: Option<i32>,
    pub raw_order: ParsedJirehOrder,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SkippedOrderTypeSummary {
    pub type_id: Option<Uuid>,
    pub name: String,
    pub count: usize,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ImportPreviewResponse {
    pub file_name: String,
    #[serde(default = "default_source_system")]
    pub system_code: String,
    #[serde(default = "default_source_system")]
    pub system_name: String,
    pub total_rows: usize,
    pub skipped_non_ense: usize,
    pub unchanged_count: usize,
    pub new_orders: Vec<ImportPreviewNewOrder>,
    pub updated_orders: Vec<ImportPreviewUpdatedOrder>,
    #[serde(default)]
    pub non_ense_orders: Vec<ImportPreviewNewOrder>,
    #[serde(default)]
    pub skipped_types: Vec<SkippedOrderTypeSummary>,
}

#[derive(Debug, Deserialize)]
pub struct CommitImportRequest {
    pub file_name: String,
    pub orders: Vec<ParsedJirehOrder>,
    #[serde(default)]
    pub record_batch: Option<bool>,
    #[serde(default)]
    pub batch_total_records: Option<i32>,
    #[serde(default)]
    pub batch_new_records: Option<i32>,
    #[serde(default)]
    pub batch_updated_records: Option<i32>,
    #[serde(default)]
    pub batch_error_count: Option<i32>,
    #[serde(default)]
    pub batch_source_system: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct BatchExcludePreviewOrdersRequest {
    pub orders: Vec<ParsedJirehOrder>,
    pub reason: String,
    #[serde(default)]
    pub expected_versions: Option<HashMap<String, i32>>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct LastSweepInfo {
    pub id: Uuid,
    pub file_name: String,
    pub source_system: String,
    pub total_records: i32,
    pub new_records: i32,
    pub updated_records: i32,
    pub created_at: DateTime<Utc>,
}


#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct SystemSweepSummary {
    pub system_id: Uuid,
    pub system_code: String,
    pub system_name: String,
    pub is_active: bool,
    pub orders_count: i64,
    pub batch_id: Option<Uuid>,
    pub file_name: Option<String>,
    pub total_records: Option<i32>,
    pub new_records: Option<i32>,
    pub updated_records: Option<i32>,
    pub last_sweep_at: Option<DateTime<Utc>>,
}

