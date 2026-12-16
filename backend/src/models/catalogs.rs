use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct Base {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub is_active: bool,
    #[sqlx(default)]
    pub sectors_count: Option<i64>,
    #[sqlx(default)]
    pub orders_count: Option<i64>,
    #[sqlx(default)]
    pub technicians_count: Option<i64>,
    #[sqlx(default)]
    pub mappings_count: Option<i64>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct CreateBaseRequest {
    pub code: String,
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct UpdateBaseRequest {
    pub code: String,
    pub name: String,
    pub is_active: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct JirehBaseMappingView {
    pub jireh_branch_name: String,
    pub orders_count: i64,
    pub mapping_id: Option<Uuid>,
    pub base_id: Option<Uuid>,
    pub base_name: Option<String>,
    pub base_code: Option<String>,
    #[sqlx(default)]
    pub source_systems: Option<String>,
    #[sqlx(default)]
    pub source_system: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SaveJirehBaseMappingRequest {
    pub source_system: Option<String>,
    pub jireh_branch_name: String,
    pub base_id: Uuid,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct MctTrackingStatus {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub color_hex: String,
    pub is_final: bool,
    pub sort_order: i32,
    #[sqlx(default)]
    pub target_tab: Option<String>,
    #[sqlx(default)]
    pub orders_count: i64,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct CreateCatalogStatusRequest {
    pub code: Option<String>,
    pub name: String,
    pub color_hex: Option<String>,
    pub is_final: Option<bool>,
    pub sort_order: Option<i32>,
    pub target_tab: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateCatalogStatusRequest {
    pub name: String,
    pub color_hex: String,
    pub is_final: bool,
    pub sort_order: i32,
    pub target_tab: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct JantrarOrderStatus {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub color_hex: String,
    pub target_tab: String,
    pub description: Option<String>,
    pub is_system: bool,
    pub sort_order: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[sqlx(default)]
    pub mapped_external_statuses_count: Option<i64>,
    #[sqlx(default)]
    pub orders_count: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct CreateJantrarOrderStatusRequest {
    pub code: Option<String>,
    pub name: String,
    pub color_hex: Option<String>,
    pub target_tab: String,
    pub description: Option<String>,
    pub sort_order: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateJantrarOrderStatusRequest {
    pub name: Option<String>,
    pub color_hex: Option<String>,
    pub target_tab: Option<String>,
    pub description: Option<String>,
    pub sort_order: Option<i32>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct ExternalStatusMappingView {
    pub id: Option<Uuid>,
    pub source_system: String,
    pub external_status_name: String,
    pub orders_count: i64,
    pub operational_category: Option<String>,
    pub jantrar_status_id: Option<Uuid>,
    pub jantrar_status_name: Option<String>,
    pub jantrar_status_code: Option<String>,
    pub jantrar_status_color: Option<String>,
    pub target_tab: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SaveExternalStatusMappingRequest {
    pub source_system: String,
    pub external_status_name: String,
    pub jantrar_status_id: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct OrderTypeConfig {
    pub id: Uuid,
    pub name: String,
    pub is_ense_applicable: bool,
    #[sqlx(default)]
    pub operation_category: Option<String>,
    #[sqlx(default)]
    pub unified_type_name: Option<String>,
    pub description: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[sqlx(default)]
    pub source_systems: Option<String>,
    #[sqlx(default)]
    pub orders_count: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct OperationSubcategory {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub color: String,
    pub description: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[sqlx(default)]
    pub linked_types_count: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct CreateOperationSubcategoryRequest {
    pub code: Option<String>,
    pub name: String,
    pub color: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateOperationSubcategoryRequest {
    pub code: Option<String>,
    pub name: Option<String>,
    pub color: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateOrderTypeRequest {
    pub is_ense_applicable: bool,
    pub operation_category: Option<String>,
    pub description: Option<String>,
    #[serde(default)]
    pub unified_type_name: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct EnableOrderTypeByNameRequest {
    pub name: String,
    pub is_ense_applicable: bool,
}

#[derive(Debug, Deserialize)]
pub struct BatchDeleteOrderTypesRequest {
    pub ids: Vec<Uuid>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BatchDeleteOrderTypesResponse {
    pub deleted_count: u64,
    pub skipped_count: u64,
}

#[derive(Debug, Deserialize)]
pub struct UpdateOrderTypeCategoryRequest {
    pub category: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateOrderTypeUnifiedTypeRequest {
    pub unified_type_name: Option<String>,
}


#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct ExternalSystem {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    pub is_default: bool,
    pub is_active: bool,
    #[sqlx(default)]
    pub mapped_columns_count: Option<i64>,
    #[sqlx(default)]
    pub orders_count: Option<i64>,
    #[sqlx(default)]
    pub detected_headers: Option<serde_json::Value>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct CreateExternalSystemRequest {
    pub code: String,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateExternalSystemRequest {
    pub name: String,
    pub description: Option<String>,
    pub is_active: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct SystemColumnMapping {
    pub id: Uuid,
    pub system_id: Uuid,
    pub source_column_name: String,
    pub target_field_key: String,
    pub is_required: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveColumnMappingItem {
    pub source_column_name: String,
    pub target_field_key: String,
    pub is_required: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct SaveSystemColumnMappingsRequest {
    pub mappings: Vec<SaveColumnMappingItem>,
    pub detected_headers: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TargetFieldDefinition {
    pub key: String,
    pub label: String,
    pub description: String,
    pub category: String,
    pub is_required: bool,
    pub example_hint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectHeadersResponse {
    pub file_name: String,
    pub detected_header_row: usize,
    pub total_columns: usize,
    pub headers: Vec<String>,
    pub suggested_mappings: Vec<SuggestedMapping>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SuggestedMapping {
    pub target_field_key: String,
    pub matched_source_column: String,
    pub confidence: f32,
}

