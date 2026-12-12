use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct Sector {
    pub id: Uuid,
    pub name: String,
    pub code: Option<String>,
    pub base_id: Uuid,
    pub base_name: Option<String>,
    pub base_code: Option<String>,
    pub description: Option<String>,
    pub is_active: bool,
    pub color_hex: String,
    pub fill_opacity: f64,
    pub polygon_geojson: Option<serde_json::Value>,
    #[sqlx(default)]
    pub colonias_count: i64,
    #[sqlx(default)]
    pub orders_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct CreateSectorRequest {
    pub name: String,
    pub code: Option<String>,
    pub base_id: Uuid,
    pub description: Option<String>,
    pub color_hex: Option<String>,
    pub fill_opacity: Option<f64>,
    pub polygon_geojson: Option<serde_json::Value>,
    pub auto_assign_pins: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateSectorRequest {
    pub name: String,
    pub code: Option<String>,
    pub base_id: Uuid,
    pub description: Option<String>,
    pub is_active: Option<bool>,
    pub color_hex: Option<String>,
    pub fill_opacity: Option<f64>,
    pub polygon_geojson: Option<serde_json::Value>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct JirehColoniaMappingView {
    pub colonia_name: String,
    pub orders_count: i64,
    pub mapping_id: Option<Uuid>,
    pub sector_id: Option<Uuid>,
    pub sector_name: Option<String>,
    pub sector_code: Option<String>,
    pub base_id: Option<Uuid>,
    pub base_name: Option<String>,
    pub base_code: Option<String>,
    #[sqlx(default)]
    pub source_systems: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SaveJirehColoniaMappingRequest {
    pub colonia_name: String,
    pub sector_id: Uuid,
}

#[derive(Debug, Deserialize)]
pub struct BatchSaveJirehColoniaMappingRequest {
    pub colonia_names: Vec<String>,
    pub sector_id: Uuid,
}

#[derive(Debug, Deserialize)]
pub struct UpdateSectorGeometryRequest {
    pub color_hex: Option<String>,
    pub fill_opacity: Option<f64>,
    pub polygon_geojson: Option<serde_json::Value>,
    pub auto_assign_pins: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct MapOverviewQueryParams {
    pub base_id: Option<Uuid>,
    pub bases: Option<String>,
    pub base_mode: Option<String>,
    pub status_scope: Option<String>,
    pub order_types: Option<String>,
    pub operation_categories: Option<String>,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub month: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct MapSectorView {
    pub id: Uuid,
    pub name: String,
    pub code: Option<String>,
    pub base_id: Uuid,
    pub base_name: String,
    pub base_code: String,
    pub description: Option<String>,
    pub is_active: bool,
    pub color_hex: String,
    pub fill_opacity: f64,
    pub polygon_geojson: Option<serde_json::Value>,
    pub colonias_count: i64,
    pub pinned_colonias_count: i64,
    pub linked_colonias: Vec<String>,
    pub total_orders: i64,
    pub open_orders: i64,
    pub executed_orders: i64,
    pub canceled_orders: i64,
    pub installations_count: i64,
    pub repairs_count: i64,
    pub retiros_count: i64,
    pub otros_count: i64,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct MapColoniaPinView {
    pub id: Uuid,
    pub colonia_name: String,
    pub base_id: Option<Uuid>,
    pub base_name: Option<String>,
    pub latitude: f64,
    pub longitude: f64,
    pub source: String,
    pub sector_id: Option<Uuid>,
    pub sector_name: Option<String>,
    pub sector_color: Option<String>,
    pub total_orders: i64,
    pub open_orders: i64,
    pub installations_count: i64,
    pub repairs_count: i64,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct UnlocatedColoniaItem {
    pub colonia_name: String,
    pub base_name: Option<String>,
    pub total_orders: i64,
    pub open_orders: i64,
    pub installations_count: i64,
    pub repairs_count: i64,
    pub sector_id: Option<Uuid>,
    pub sector_name: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct MapOverviewResponse {
    pub sectors: Vec<MapSectorView>,
    pub colonia_pins: Vec<MapColoniaPinView>,
    pub unlocated_colonias: Vec<UnlocatedColoniaItem>,
}

#[derive(Debug, Deserialize)]
pub struct SaveColoniaPinRequest {
    pub colonia_name: String,
    pub latitude: f64,
    pub longitude: f64,
    pub base_id: Option<Uuid>,
    pub source: Option<String>,
    pub auto_assign_sector: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct SaveColoniaPinResponse {
    pub pin: MapColoniaPinView,
    pub auto_matched_sector_id: Option<Uuid>,
    pub auto_matched_sector_name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ImportKmlSectorsResponse {
    pub created_count: usize,
    pub updated_count: usize,
    pub skipped_count: usize,
    pub auto_assigned_pins_count: usize,
    pub warnings: Vec<String>,
    pub sectors: Vec<Sector>,
}

#[derive(Debug, Serialize)]
pub struct DocsKmlFileInfo {
    pub filename: String,
    pub size_bytes: u64,
}

#[derive(Debug, Deserialize)]
pub struct ImportDocsKmlRequest {
    pub filename: String,
    pub default_base_id: Option<Uuid>,
    pub overwrite_existing: Option<bool>,
    pub auto_match_base_prefix: Option<bool>,
    pub auto_assign_pins: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct RecalculateMapSectorsResponse {
    pub pins_checked: usize,
    pub matched_count: usize,
    pub unmatched_count: usize,
}

#[derive(Debug, Deserialize)]
pub struct LocateMapPointQueryParams {
    pub lat: f64,
    pub lng: f64,
    pub status_scope: Option<String>,
    pub order_types: Option<String>,
    pub operation_categories: Option<String>,
    pub base_id: Option<Uuid>,
    pub bases: Option<String>,
    pub base_mode: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, Clone)]
pub struct LocatePointSectorCandidate {
    pub id: Uuid,
    pub name: String,
    pub code: Option<String>,
    pub base_id: Uuid,
    pub base_name: String,
    pub color_hex: String,
    pub inside_polygon: bool,
    pub distance_km: Option<f64>,
}

#[derive(Debug, Serialize, Clone)]
pub struct LocatePointColoniaCandidate {
    pub colonia_name: String,
    pub latitude: f64,
    pub longitude: f64,
    pub sector_id: Option<Uuid>,
    pub sector_name: Option<String>,
    pub sector_color: Option<String>,
    pub distance_km: f64,
    pub open_orders: i64,
    pub total_orders: i64,
}

#[derive(Debug, Serialize, sqlx::FromRow, Clone)]
pub struct LocatePointOrderItem {
    pub id: Uuid,
    pub customer_code: String,
    pub sequential: String,
    pub customer_name: String,
    pub colonia: Option<String>,
    pub address_detail: Option<String>,
    pub nap: Option<String>,
    pub poste: Option<String>,
    pub order_type: String,
    pub operation_category: Option<String>,
    pub jireh_official_status: String,
    pub mct_status_name: Option<String>,
    pub mct_status_color: Option<String>,
    pub base_name: String,
    pub sector_id: Option<Uuid>,
    pub sector_name: Option<String>,
    pub scheduled_technician_name: Option<String>,
    pub origin_registered_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, Clone)]
pub struct LocatePointOrderView {
    #[serde(flatten)]
    pub order: LocatePointOrderItem,
    pub colonia_distance_km: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct LocateMapPointResponse {
    pub latitude: f64,
    pub longitude: f64,
    pub matched_sector: Option<LocatePointSectorCandidate>,
    pub nearest_sectors: Vec<LocatePointSectorCandidate>,
    pub nearest_colonias: Vec<LocatePointColoniaCandidate>,
    pub nearby_orders: Vec<LocatePointOrderView>,
}


#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeocodeColoniaRequest {
    pub colonia_name: String,
    pub base_name: Option<String>,
    pub base_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeocodeColoniaResponse {
    pub found: bool,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub display_name: Option<String>,
    pub source: String,
    pub cached: bool,
}

