use axum::{
    body::Body,
    extract::{Query, State},
    http::{header, HeaderValue, StatusCode},
    response::Response,
    Extension,
};
use chrono::{DateTime, NaiveDate, Utc};
use rust_xlsxwriter::{
    Chart, ChartDataLabel, ChartFormat, ChartLegendPosition, ChartLine, ChartMarker,
    ChartMarkerType, ChartSolidFill, ChartType, Color, Format, FormatAlign, FormatBorder, Formula,
    Image, Table, TableColumn, TableStyle, Workbook, Worksheet,
};
use sqlx::PgPool;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{atomic::AtomicBool, Arc, LazyLock};
use std::time::Duration;
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::auth::{require_perm, AuthenticatedUser};
use crate::models::{
    DashboardCustomerRecurrenceQueryParams, DashboardQueryParams, WarrantyAuditOrderItem,
};
use crate::routes::filters::{
    build_date_clause, build_scoped_base_clause, build_scoped_wo_clause, default_category_meta,
    normalize_filter_mode, parse_csv_items,
};
use crate::services::export_security::{
    acquire_export_permit, check_export_not_cancelled, check_export_not_cancelled_http,
    map_blocking_export_result, write_safe_excel_text as write_safe_text, ExportCancelGuard,
};

use super::heatmap_png::{
    render_coverage_heatmap_png, HeatPointInput, HeatmapRenderInput, SectorPolygonInput,
};
use super::recurrence::{compute_customer_recurrence_analytics_on_tx, RecurrenceComputeMode};

const MAX_WORKSHEET_NAME_LEN: usize = 31;
const DASHBOARD_ORDER_BATCH_SIZE: i64 = 2_500;
const MAX_DASHBOARD_EXPORT_ORDERS: usize = 120_000;
const MAX_DASHBOARD_EXPORT_WARRANTIES: usize = 25_000;
const DASHBOARD_EXPORT_MAX_PERMITS: usize = 3;
const DASHBOARD_EXPORT_SEM_WAIT: Duration = Duration::from_secs(4);

static DASHBOARD_EXCEL_EXPORT_SEMAPHORE: LazyLock<Arc<Semaphore>> =
    LazyLock::new(|| Arc::new(Semaphore::new(DASHBOARD_EXPORT_MAX_PERMITS)));

#[derive(sqlx::FromRow, Clone, Debug)]
struct SubcategoryMetaRow {
    code: String,
    name: String,
}

#[derive(sqlx::FromRow, Clone, Debug)]
struct OrderTypeConfigMetaRow {
    name: String,
    operation_category: Option<String>,
    unified_type_name: Option<String>,
    is_ense_applicable: bool,
}

#[derive(sqlx::FromRow, Clone, Debug)]
struct ContractorMetaRow {
    name: String,
}

#[derive(sqlx::FromRow, Clone, Debug)]
struct ColoniaSectorMapRow {
    col_key: String,
    sector_name: String,
}

#[derive(sqlx::FromRow, Clone, Debug)]
struct SectorGeoSqlRow {
    name: String,
    color_hex: String,
    fill_opacity: f64,
    polygon_geojson: Option<serde_json::Value>,
}

#[derive(sqlx::FromRow, Clone, Debug)]
struct ColoniaCoordSqlRow {
    col_key: String,
    colonia_name: String,
    latitude: f64,
    longitude: f64,
}

#[derive(sqlx::FromRow, Clone, Debug)]
struct ExportWorkOrderSqlRow {
    id: Uuid,
    created_at: DateTime<Utc>,
    customer_code: String,
    customer_name: Option<String>,
    sequential: Option<String>,
    order_type: String,
    cat_code: String,
    status_bucket: String,
    status_label: String,
    base_name: String,
    order_month_date: NaiveDate,
    start_date: NaiveDate,
    end_date: NaiveDate,
    colonia: Option<String>,
    direct_sector_name: Option<String>,
    address_detail: Option<String>,
    tech_id: Option<Uuid>,
    tech_name: String,
    contractor_name: String,
}

#[derive(sqlx::FromRow, Clone, Debug)]
struct PrevOrderLookupRow {
    id: Uuid,
    sequential: Option<String>,
    order_date: NaiveDate,
    tech_name: String,
    cat_code: String,
}

#[derive(Clone, Debug)]
struct ExportOrderRecord {
    customer_code: String,
    customer_name: String,
    sequential: String,
    order_type: String,
    unified_type: String,
    cat_code: String,
    status_bucket: String,
    status_label: String,
    base_name: String,
    month_key: String,
    start_date: NaiveDate,
    end_date: NaiveDate,
    wait_days: i64,
    colonia: String,
    sector_name: String,
    address_detail: String,
    tech_id: Option<Uuid>,
    tech_name: String,
    contractor_name: String,
}

#[derive(Clone, Debug)]
struct ExportCategoryInfo {
    code: String,
    display_name: String,
    sheet_title: String,
}

#[derive(Clone, Debug)]
struct ExportOrderTypeInfo {
    name: String,
    unified_type: String,
    cat_code: String,
}

#[derive(Clone, Debug)]
struct ExportWarrantyRecord {
    prev_cat_code: String,
    prev_date: String,
    prev_ticket: String,
    prev_tech: String,
    curr_date: String,
    curr_ticket: String,
    curr_order_type: String,
    curr_unified_type: String,
    curr_consolidated_systems: String,
    days_between: Option<i64>,
    customer_code: String,
    customer_name: String,
    colonia_or_base: String,
    curr_tech: String,
    rule_or_suspect: String,
    audit_status: String,
    audit_notes: String,
}

#[derive(Clone, Debug)]
struct ExportTechWarrantyImpact {
    tech_key: String,
    tech_name: String,
    contractor_name: String,
    confirmed_plus_hidden: i64,
}

#[derive(Clone, Debug)]
struct DashboardWorkbookInput {
    generated_at_label: String,
    generated_by: String,
    period_label: String,
    filename_period_slug: String,
    bases_label: String,
    can_view_techs: bool,
    can_view_recurrence: bool,
    can_view_warranties: bool,
    categories: Vec<ExportCategoryInfo>,
    order_types: Vec<ExportOrderTypeInfo>,
    contractors: Vec<String>,
    orders: Vec<ExportOrderRecord>,
    warranties: Vec<ExportWarrantyRecord>,
    warranty_tech_impacts: Vec<ExportTechWarrantyImpact>,
    sectors_geo: Vec<SectorPolygonInput>,
    col_coords: HashMap<String, (String, f64, f64)>,
}

#[derive(Default, Clone, Copy)]
struct BucketCounts {
    executed: i64,
    open: i64,
    canceled: i64,
}

impl BucketCounts {
    fn add_status(&mut self, status_bucket: &str) {
        match status_bucket {
            "EJECUTADA" => self.executed += 1,
            "ANULADA" => self.canceled += 1,
            _ => self.open += 1,
        }
    }

    fn total(self) -> i64 {
        self.executed + self.open + self.canceled
    }
}

struct WorkbookStyles {
    banner_title: Format,
    banner_sub: Format,
    meta_label: Format,
    meta_val: Format,
    section_title: Format,
    section_hint: Format,
    cell_text: Format,
    cell_text_center: Format,
    cell_text_wrap: Format,
    cell_blank_note: Format,
    cell_int: Format,
    cell_pct: Format,
    cell_placeholder: Format,
    total_label: Format,
    total_int: Format,
    total_pct: Format,
    kpi_card_hdr: Format,
    kpi_card_int: Format,
    kpi_card_pct: Format,
}

impl WorkbookStyles {
    fn new() -> Self {
        let font = "Calibri";
        let navy = Color::RGB(0x0F2942);
        let slate_dark = Color::RGB(0x1E293B);
        let slate_mid = Color::RGB(0x475569);
        let slate_border = Color::RGB(0xCBD5E1);
        let soft_bg = Color::RGB(0xF8FAFC);
        let total_bg = Color::RGB(0xE2E8F0);
        let note_bg = Color::RGB(0xFFFDF7);

        Self {
            banner_title: Format::new()
                .set_font_name(font)
                .set_font_size(14)
                .set_bold()
                .set_font_color(Color::White)
                .set_background_color(navy)
                .set_align(FormatAlign::VerticalCenter)
                .set_indent(1),
            banner_sub: Format::new()
                .set_font_name(font)
                .set_font_size(10)
                .set_font_color(Color::RGB(0xE2E8F0))
                .set_background_color(navy)
                .set_align(FormatAlign::VerticalCenter)
                .set_indent(1),
            meta_label: Format::new()
                .set_font_name(font)
                .set_font_size(9.5)
                .set_bold()
                .set_font_color(slate_mid)
                .set_background_color(soft_bg)
                .set_border(FormatBorder::Thin)
                .set_border_color(slate_border)
                .set_align(FormatAlign::VerticalCenter),
            meta_val: Format::new()
                .set_font_name(font)
                .set_font_size(9.5)
                .set_font_color(slate_dark)
                .set_background_color(Color::White)
                .set_border(FormatBorder::Thin)
                .set_border_color(slate_border)
                .set_align(FormatAlign::VerticalCenter),
            section_title: Format::new()
                .set_font_name(font)
                .set_font_size(11.5)
                .set_bold()
                .set_font_color(navy)
                .set_border_bottom(FormatBorder::Medium)
                .set_border_bottom_color(Color::RGB(0x0284C7))
                .set_align(FormatAlign::VerticalCenter),
            section_hint: Format::new()
                .set_font_name(font)
                .set_font_size(9)
                .set_italic()
                .set_font_color(slate_mid)
                .set_align(FormatAlign::VerticalCenter),
            cell_text: Format::new()
                .set_font_name(font)
                .set_font_size(10)
                .set_font_color(slate_dark)
                .set_border(FormatBorder::Thin)
                .set_border_color(slate_border)
                .set_align(FormatAlign::VerticalCenter),
            cell_text_center: Format::new()
                .set_font_name(font)
                .set_font_size(10)
                .set_font_color(slate_dark)
                .set_border(FormatBorder::Thin)
                .set_border_color(slate_border)
                .set_align(FormatAlign::Center)
                .set_align(FormatAlign::VerticalCenter),
            cell_text_wrap: Format::new()
                .set_font_name(font)
                .set_font_size(9.5)
                .set_font_color(slate_dark)
                .set_border(FormatBorder::Thin)
                .set_border_color(slate_border)
                .set_text_wrap()
                .set_align(FormatAlign::VerticalCenter),
            cell_blank_note: Format::new()
                .set_font_name(font)
                .set_font_size(9.5)
                .set_font_color(slate_dark)
                .set_background_color(note_bg)
                .set_border(FormatBorder::Thin)
                .set_border_color(slate_border)
                .set_text_wrap()
                .set_align(FormatAlign::VerticalCenter),
            cell_int: Format::new()
                .set_font_name(font)
                .set_font_size(10)
                .set_font_color(slate_dark)
                .set_num_format("#,##0")
                .set_border(FormatBorder::Thin)
                .set_border_color(slate_border)
                .set_align(FormatAlign::Right)
                .set_align(FormatAlign::VerticalCenter),
            cell_pct: Format::new()
                .set_font_name(font)
                .set_font_size(10)
                .set_font_color(slate_dark)
                .set_num_format("0.0%")
                .set_border(FormatBorder::Thin)
                .set_border_color(slate_border)
                .set_align(FormatAlign::Right)
                .set_align(FormatAlign::VerticalCenter),
            cell_placeholder: Format::new()
                .set_font_name(font)
                .set_font_size(9.5)
                .set_italic()
                .set_font_color(slate_mid)
                .set_border(FormatBorder::Thin)
                .set_border_color(slate_border)
                .set_align(FormatAlign::VerticalCenter),
            total_label: Format::new()
                .set_font_name(font)
                .set_font_size(10)
                .set_bold()
                .set_font_color(navy)
                .set_background_color(total_bg)
                .set_border(FormatBorder::Thin)
                .set_border_color(slate_border)
                .set_border_top(FormatBorder::Medium)
                .set_border_top_color(navy)
                .set_align(FormatAlign::VerticalCenter),
            total_int: Format::new()
                .set_font_name(font)
                .set_font_size(10)
                .set_bold()
                .set_font_color(navy)
                .set_background_color(total_bg)
                .set_num_format("#,##0")
                .set_border(FormatBorder::Thin)
                .set_border_color(slate_border)
                .set_border_top(FormatBorder::Medium)
                .set_border_top_color(navy)
                .set_align(FormatAlign::Right)
                .set_align(FormatAlign::VerticalCenter),
            total_pct: Format::new()
                .set_font_name(font)
                .set_font_size(10)
                .set_bold()
                .set_font_color(navy)
                .set_background_color(total_bg)
                .set_num_format("0.0%")
                .set_border(FormatBorder::Thin)
                .set_border_color(slate_border)
                .set_border_top(FormatBorder::Medium)
                .set_border_top_color(navy)
                .set_align(FormatAlign::Right)
                .set_align(FormatAlign::VerticalCenter),
            kpi_card_hdr: Format::new()
                .set_font_name(font)
                .set_font_size(9.5)
                .set_bold()
                .set_font_color(Color::White)
                .set_background_color(Color::RGB(0x1E3A5F))
                .set_border(FormatBorder::Thin)
                .set_border_color(navy)
                .set_align(FormatAlign::Center)
                .set_align(FormatAlign::VerticalCenter),
            kpi_card_int: Format::new()
                .set_font_name(font)
                .set_font_size(15)
                .set_bold()
                .set_font_color(navy)
                .set_background_color(soft_bg)
                .set_num_format("#,##0")
                .set_border(FormatBorder::Thin)
                .set_border_color(slate_border)
                .set_border_bottom(FormatBorder::Medium)
                .set_border_bottom_color(Color::RGB(0x0284C7))
                .set_align(FormatAlign::Center)
                .set_align(FormatAlign::VerticalCenter),
            kpi_card_pct: Format::new()
                .set_font_name(font)
                .set_font_size(15)
                .set_bold()
                .set_font_color(Color::RGB(0x0F766E))
                .set_background_color(soft_bg)
                .set_num_format("0.0%")
                .set_border(FormatBorder::Thin)
                .set_border_color(slate_border)
                .set_border_bottom(FormatBorder::Medium)
                .set_border_bottom_color(Color::RGB(0x0F766E))
                .set_align(FormatAlign::Center)
                .set_align(FormatAlign::VerticalCenter),
        }
    }
}

struct WorkbookHelper {
    table_seq: usize,
    used_sheet_names: HashSet<String>,
}

impl WorkbookHelper {
    fn new() -> Self {
        Self {
            table_seq: 0,
            used_sheet_names: HashSet::new(),
        }
    }

    fn next_table_name(&mut self, prefix: &str) -> String {
        self.table_seq += 1;
        let clean: String = prefix
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect();
        let trimmed = clean.trim_matches('_');
        let slug = if trimmed.is_empty() { "tabla" } else { trimmed };
        let short_slug: String = slug.chars().take(20).collect();
        format!("tbl_{:03}_{}", self.table_seq, short_slug)
    }

    fn unique_sheet_name(&mut self, desired: &str) -> String {
        let mut cleaned: String = desired
            .chars()
            .map(|c| match c {
                ':' | '\\' | '/' | '?' | '*' | '[' | ']' => ' ',
                _ => c,
            })
            .collect();
        cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
        if cleaned.is_empty() {
            cleaned = "Hoja".to_string();
        }
        let base: String = cleaned.chars().take(MAX_WORKSHEET_NAME_LEN).collect();
        if self.used_sheet_names.insert(base.to_lowercase()) {
            return base;
        }
        for idx in 2..=99 {
            let suffix = format!(" ({})", idx);
            let max_prefix = MAX_WORKSHEET_NAME_LEN.saturating_sub(suffix.chars().count());
            let prefix: String = cleaned.chars().take(max_prefix).collect();
            let candidate = format!("{}{}", prefix.trim_end(), suffix);
            if self.used_sheet_names.insert(candidate.to_lowercase()) {
                return candidate;
            }
        }
        format!("Hoja_{}", self.used_sheet_names.len() + 1)
    }
}

fn excel_col(col: u16) -> String {
    let mut n = (col as u32) + 1;
    let mut out = Vec::new();
    while n > 0 {
        let rem = ((n - 1) % 26) as u8;
        out.push((b'A' + rem) as char);
        n = (n - 1) / 26;
    }
    out.into_iter().rev().collect()
}

fn build_excel_table(
    helper: &mut WorkbookHelper,
    sheet: &mut Worksheet,
    prefix: &str,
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
        .set_name(helper.next_table_name(prefix))
        .set_style(TableStyle::Medium2)
        .set_banded_rows(true)
        .set_autofilter(true)
        .set_columns(&cols);
    sheet
        .add_table(header_row, first_col, safe_last_row, last_col, &table)
        .map_err(|e| format!("excel add_table({prefix}): {e}"))?;
    Ok(())
}

fn write_sheet_banner(
    sheet: &mut Worksheet,
    styles: &WorkbookStyles,
    title: &str,
    subtitle: &str,
    input: &DashboardWorkbookInput,
    col_span: u16,
) -> Result<u32, String> {
    let last_col = col_span.max(6);
    sheet.set_screen_gridlines(false);
    sheet
        .set_row_height(0, 26)
        .map_err(|e| format!("row height: {e}"))?;
    sheet
        .set_row_height(1, 18)
        .map_err(|e| format!("row height: {e}"))?;

    for c in 0..=last_col {
        sheet
            .write_blank(0, c, &styles.banner_title)
            .map_err(|e| format!("banner blank: {e}"))?;
        sheet
            .write_blank(1, c, &styles.banner_sub)
            .map_err(|e| format!("banner sub blank: {e}"))?;
    }
    write_safe_text(sheet, 0, 0, title, &styles.banner_title)?;
    write_safe_text(sheet, 1, 0, subtitle, &styles.banner_sub)?;

    sheet
        .set_row_height(2, 19)
        .map_err(|e| format!("row height: {e}"))?;
    write_safe_text(sheet, 2, 0, "Período:", &styles.meta_label)?;
    write_safe_text(sheet, 2, 1, &input.period_label, &styles.meta_val)?;
    write_safe_text(sheet, 2, 2, "Bases:", &styles.meta_label)?;
    write_safe_text(sheet, 2, 3, &input.bases_label, &styles.meta_val)?;
    write_safe_text(sheet, 2, 4, "Generado:", &styles.meta_label)?;
    write_safe_text(
        sheet,
        2,
        5,
        &format!("{} · {}", input.generated_at_label, input.generated_by),
        &styles.meta_val,
    )?;
    for c in 6..=last_col {
        sheet
            .write_blank(2, c, &styles.meta_val)
            .map_err(|e| format!("meta fill: {e}"))?;
    }
    Ok(4)
}

fn write_section_heading(
    sheet: &mut Worksheet,
    row: &mut u32,
    styles: &WorkbookStyles,
    title: &str,
    hint: Option<&str>,
    col_span: u16,
) -> Result<(), String> {
    sheet
        .set_row_height(*row, 22)
        .map_err(|e| format!("section row height: {e}"))?;
    for c in 0..=col_span {
        sheet
            .write_blank(*row, c, &styles.section_title)
            .map_err(|e| format!("section blank: {e}"))?;
    }
    write_safe_text(sheet, *row, 0, title, &styles.section_title)?;
    *row += 1;
    if let Some(h) = hint {
        sheet
            .set_row_height(*row, 16)
            .map_err(|e| format!("hint row height: {e}"))?;
        write_safe_text(sheet, *row, 0, h, &styles.section_hint)?;
        *row += 1;
    }
    Ok(())
}

fn finalize_sheet_layout(sheet: &mut Worksheet, extra_widths: &[(u16, f64)]) -> Result<(), String> {
    sheet.set_autofit_max_width(300);
    sheet.autofit();
    for (col, min_w) in extra_widths {
        sheet
            .set_column_width(*col, *min_w)
            .map_err(|e| format!("set_column_width({col}): {e}"))?;
    }
    Ok(())
}

fn category_sheet_label(code: &str, db_name: &str) -> String {
    match code.trim().to_uppercase().as_str() {
        "INSTALACION" => "Instalaciones".to_string(),
        "REPARACION" => "Reparaciones".to_string(),
        "GARANTIA_DE_SERVICIOS" => "Garantías".to_string(),
        "ADICION" => "Adiciones".to_string(),
        "TRASLADO" => "Traslados".to_string(),
        "DESCONEXION_POR_RETIRO" => "Desconexiones".to_string(),
        "SIN_CATEGORIA" => "Sin Subclasificar".to_string(),
        _ => {
            let trimmed = db_name.trim();
            if trimmed.is_empty() {
                code.to_string()
            } else {
                trimmed.to_string()
            }
        }
    }
}

fn category_sort_priority(code: &str) -> (u8, &str) {
    match code {
        "INSTALACION" => (0, code),
        "REPARACION" => (1, code),
        "GARANTIA_DE_SERVICIOS" => (2, code),
        "ADICION" => (3, code),
        "TRASLADO" => (4, code),
        "DESCONEXION_POR_RETIRO" => (5, code),
        "SIN_CATEGORIA" => (9, code),
        _ => (6, code),
    }
}

fn audit_status_label(status: &str) -> &'static str {
    match status {
        "CONFIRMADA" => "Confirmada",
        "GARANTIA_OCULTA" => "Garantía Oculta Confirmada",
        "NO_APLICA" => "Descartada (No Aplica)",
        "DESCARTADA_SOSPECHA" => "Sospecha Descartada",
        _ => "Pendiente / Sin Revisar",
    }
}

fn resolve_period_display(params: &DashboardQueryParams) -> (String, String) {
    let df = params.date_from.as_deref().and_then(crate::db::parse_strict_iso_date);
    let dt = params.date_to.as_deref().and_then(crate::db::parse_strict_iso_date);
    if df.is_some() || dt.is_some() {
        let from_str = df.map(|d| d.format("%Y-%m-%d").to_string());
        let to_str = dt.map(|d| d.format("%Y-%m-%d").to_string());
        return match (from_str, to_str) {
            (Some(f), Some(t)) => (format!("Del {} al {}", f, t), format!("{}_a_{}", f, t)),
            (Some(f), None) => (format!("Desde {}", f), format!("desde_{}", f)),
            (None, Some(t)) => (format!("Hasta {}", t), format!("hasta_{}", t)),
            (None, None) => ("Histórico completo".to_string(), "historico".to_string()),
        };
    }
    if let Some((start, _)) = params.month.as_deref().and_then(crate::db::parse_strict_year_month) {
        let ym = start.format("%Y-%m").to_string();
        return (format!("Mes {}", ym), ym);
    }
    ("Histórico completo".to_string(), "historico".to_string())
}

fn resolve_bases_display(params: &DashboardQueryParams) -> String {
    let list = parse_csv_items(
        params.bases.as_deref(),
        params.base.as_deref(),
        &["TODAS", "ALL", "TODOS"],
    );
    if list.is_empty() {
        return "Todas las bases autorizadas".to_string();
    }
    let mode = normalize_filter_mode(params.base_mode.as_deref());
    if mode == "exclude" {
        format!("Excluyendo: {}", list.join(", "))
    } else {
        list.join(", ")
    }
}

pub async fn export_dashboard_excel(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<DashboardQueryParams>,
) -> Result<Response, (StatusCode, String)> {
    export_dashboard_excel_with_semaphore(
        pool,
        auth_user,
        params,
        &DASHBOARD_EXCEL_EXPORT_SEMAPHORE,
        DASHBOARD_EXPORT_SEM_WAIT,
    )
    .await
}

async fn export_dashboard_excel_with_semaphore(
    pool: Option<Arc<PgPool>>,
    auth_user: AuthenticatedUser,
    params: DashboardQueryParams,
    semaphore: &'static Arc<Semaphore>,
    max_wait: Duration,
) -> Result<Response, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_dashboard",
        "No tienes permiso para acceder al Dashboard Estadístico.",
    )?;
    require_perm(
        &auth_user,
        "can_export_dashboard_excel",
        "La exportación estadística en Excel requiere autorización desde los niveles de Gobernanza.",
    )?;

    let pool = crate::db::require_pool(&pool)?;
    let _permit = acquire_export_permit(semaphore, max_wait, "Dashboard Estadístico").await?;
    let (mut cancel_guard, cancel_flag) = ExportCancelGuard::new();

    let input = load_dashboard_workbook_input(pool, &auth_user, &params, &cancel_flag).await?;
    let period_slug = input.filename_period_slug.clone();

    let cancel_blocking = cancel_flag.clone();
    let bytes = map_blocking_export_result(
        tokio::task::spawn_blocking(move || {
            render_dashboard_workbook_owned(input, &cancel_blocking)
        })
        .await,
        "No fue posible generar el libro de Excel",
    )?;
    cancel_guard.mark_completed();

    let safe_slug: String = period_slug
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let slug = if safe_slug.is_empty() {
        "reporte".to_string()
    } else {
        safe_slug
    };
    let filename = format!("ordexa_estadistica_{}.xlsx", slug);
    let content_disp = format!("attachment; filename=\"{}\"", filename);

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

async fn load_dashboard_workbook_input(
    pool: &PgPool,
    auth_user: &AuthenticatedUser,
    params: &DashboardQueryParams,
    cancel_flag: &AtomicBool,
) -> Result<DashboardWorkbookInput, (StatusCode, String)> {
    let can_view_techs = auth_user.has_perm("can_view_dashboard_technicians");
    let can_view_recurrence = auth_user.has_perm("can_view_dashboard_recurrence");
    let can_view_warranties = auth_user.has_perm("can_view_dashboard_warranties");

    check_export_not_cancelled_http(cancel_flag)?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("export_dashboard_excel begin snapshot", e))?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("export_dashboard_excel isolation", e))?;

    let non_ense_ot = crate::db::load_non_ense_order_types_on(&mut *tx).await?;

    let subcats: Vec<SubcategoryMetaRow> = sqlx::query_as(
        "SELECT code, name FROM operation_subcategories ORDER BY name ASC",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("export_dashboard_excel subcategories", e))?;

    let ot_configs: Vec<OrderTypeConfigMetaRow> = sqlx::query_as(
        "SELECT name, operation_category, unified_type_name, COALESCE(is_ense_applicable, TRUE) AS is_ense_applicable FROM order_type_configs ORDER BY name ASC",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("export_dashboard_excel order_type_configs", e))?;

    let contractors_rows: Vec<ContractorMetaRow> =
        sqlx::query_as("SELECT name FROM contractors ORDER BY name ASC")
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("export_dashboard_excel contractors", e))?;

    let col_sec_rows: Vec<ColoniaSectorMapRow> = sqlx::query_as(
        r#"
        SELECT
            UPPER(TRIM(jcs.colonia_name)) AS col_key,
            s.name AS sector_name
        FROM jireh_colonia_sectors jcs
        JOIN sectors s ON s.id = jcs.sector_id
        ORDER BY jcs.updated_at DESC
        "#,
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap_or_default();

    let mut col_sector_map: HashMap<String, String> = HashMap::new();
    for r in col_sec_rows {
        col_sector_map.entry(r.col_key).or_insert(r.sector_name);
    }

    let mut sec_geo_binds = crate::db::DynBindList::starting_at(1);
    let sec_geo_scope = build_scoped_base_clause(
        &mut sec_geo_binds,
        params.bases.as_deref(),
        params.base_mode.as_deref(),
        params.base.as_deref(),
        auth_user,
    );
    let sec_geo_sql = format!(
        r#"
        SELECT
            s.name,
            COALESCE(NULLIF(TRIM(s.color_hex), ''), '#0080FF') AS color_hex,
            COALESCE(s.fill_opacity, 0.35) AS fill_opacity,
            s.polygon_geojson
        FROM sectors s
        JOIN bases b ON b.id = s.base_id
        WHERE s.is_active = TRUE
          AND s.polygon_geojson IS NOT NULL
          {sec_geo_scope}
        ORDER BY s.name ASC
        "#
    );
    let sectors_geo_rows: Vec<SectorGeoSqlRow> = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, SectorGeoSqlRow>(&sec_geo_sql),
        sec_geo_binds.values(),
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap_or_default();

    let sectors_geo: Vec<SectorPolygonInput> = sectors_geo_rows
        .into_iter()
        .map(|s| SectorPolygonInput {
            name: s.name,
            color_hex: s.color_hex,
            fill_opacity: s.fill_opacity,
            polygon_geojson: s.polygon_geojson,
        })
        .collect();

    let col_coord_rows: Vec<ColoniaCoordSqlRow> = sqlx::query_as(
        r#"
        SELECT
            UPPER(TRIM(colonia_name)) AS col_key,
            colonia_name,
            latitude,
            longitude
        FROM colonia_locations
        WHERE latitude BETWEEN -90 AND 90
          AND longitude BETWEEN -180 AND 180
        "#,
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap_or_default();

    let mut col_coords: HashMap<String, (String, f64, f64)> =
        HashMap::with_capacity(col_coord_rows.len());
    for c in col_coord_rows {
        col_coords
            .entry(c.col_key)
            .or_insert((c.colonia_name, c.latitude, c.longitude));
    }

    let mut dyn_binds = crate::db::DynBindList::starting_at(1);
    let base_clause = build_scoped_wo_clause(
        &mut dyn_binds,
        params.bases.as_deref(),
        params.base_mode.as_deref(),
        params.base.as_deref(),
        auth_user,
    );
    let date_clause = build_date_clause(
        &mut dyn_binds,
        params.date_from.as_deref(),
        params.date_to.as_deref(),
        params.month.as_deref(),
    );
    let catalog_clause =
        crate::db::build_ense_catalog_clause(non_ense_ot, &mut dyn_binds, "wo.order_type");

    let orders_sql_prefix = format!(
        r#"
        SELECT
            wo.id,
            wo.created_at,
            COALESCE(NULLIF(TRIM(wo.customer_code), ''), 'SIN_CODIGO') AS customer_code,
            wo.customer_name,
            wo.sequential,
            COALESCE(NULLIF(TRIM(wo.order_type), ''), 'SIN TIPO') AS order_type,
            UPPER(TRIM(COALESCE(
                NULLIF(TRIM(wo.resolved_category), ''),
                NULLIF(TRIM(otc.operation_category), ''),
                'SIN_CATEGORIA'
            ))) AS cat_code,
            CASE
                WHEN wo.resolved_tab = 'EJECUTADA' OR COALESCE(ms.code, '') = 'CERRADA_CONFIRMADA' THEN 'EJECUTADA'
                WHEN wo.resolved_tab = 'ANULADA' THEN 'ANULADA'
                ELSE 'ABIERTA'
            END AS status_bucket,
            COALESCE(
                NULLIF(TRIM(ms.name), ''),
                NULLIF(TRIM(wo.jireh_official_status), ''),
                wo.resolved_tab,
                'Abierta'
            ) AS status_label,
            b.name AS base_name,
            COALESCE(
                wo.order_date,
                wo.origin_registered_at::date,
                wo.created_at::date
            ) AS order_month_date,
            COALESCE(
                wo.origin_registered_at::date,
                wo.order_date,
                wo.created_at::date
            ) AS start_date,
            COALESCE(
                wo.jireh_completed_at::date,
                wo.scheduled_date,
                wo.updated_at::date
            ) AS end_date,
            wo.colonia,
            COALESCE(
                sec.name,
                NULLIF(TRIM(wo.sectorization), ''),
                NULLIF(TRIM(wo.sector), '')
            ) AS direct_sector_name,
            wo.address_detail,
            t.id AS tech_id,
            COALESCE(
                NULLIF(TRIM(t.full_name), ''),
                NULLIF(TRIM(wo.jireh_official_tech), ''),
                'Sin Técnico Asignado'
            ) AS tech_name,
            CASE
                WHEN NULLIF(TRIM(c.name), '') IS NOT NULL THEN TRIM(c.name)
                WHEN t.id IS NOT NULL THEN 'Sin Empresa Asignada'
                WHEN NULLIF(TRIM(wo.jireh_official_tech), '') IS NOT NULL THEN 'Sin Empresa (Técnico sin vincular)'
                ELSE 'Sin Técnico / Sin Asignar'
            END AS contractor_name
        FROM work_orders wo
        JOIN bases b ON b.id = wo.base_id
        LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
        LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.name)) = UPPER(TRIM(wo.order_type))
        LEFT JOIN technicians t ON t.id = COALESCE(wo.resolved_jireh_tech_id, wo.scheduled_technician_id)
        LEFT JOIN contractors c ON c.id = t.contractor_id
        LEFT JOIN sectors sec ON sec.id = wo.resolved_sector_id
        WHERE NOT wo.is_excluded_from_ense
          {catalog_clause}
          {base_clause}
          {date_clause}
        "#
    );

    let mut subcat_name_map: HashMap<String, String> = HashMap::new();
    for sc in subcats {
        let code = sc.code.trim().to_uppercase();
        if !code.is_empty() {
            subcat_name_map.insert(code, sc.name.trim().to_string());
        }
    }

    let mut orders: Vec<ExportOrderRecord> = Vec::new();
    let mut order_colonia_by_id: HashMap<Uuid, String> = HashMap::new();
    let mut active_cat_codes: HashSet<String> = HashSet::new();
    let mut order_type_map: HashMap<String, (String, String)> = HashMap::new();
    let mut raw_to_unified_upper: HashMap<String, String> = HashMap::new();

    for otc in ot_configs {
        let raw_clean = otc.name.trim().to_string();
        let unified_clean = otc
            .unified_type_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&raw_clean)
            .to_string();
        raw_to_unified_upper.insert(raw_clean.to_uppercase(), unified_clean.clone());
        if otc.is_ense_applicable {
            let cat = otc
                .operation_category
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("SIN_CATEGORIA")
                .to_uppercase();
            order_type_map.insert(raw_clean, (unified_clean, cat));
        }
    }

    let mut cursor: Option<(NaiveDate, DateTime<Utc>, Uuid)> = None;
    loop {
        check_export_not_cancelled_http(cancel_flag)?;
        let mut batch_binds = dyn_binds.clone();
        let keyset_clause = if let Some((c_start, c_created, c_id)) = cursor {
            let p_d = batch_binds.push_date(c_start);
            let p_t = batch_binds.push_timestamptz(c_created);
            let p_id = batch_binds.push_uuid(c_id);
            format!(
                "AND (COALESCE(wo.origin_registered_at::date, wo.order_date, wo.created_at::date), wo.created_at, wo.id) < ({p_d}::date, {p_t}::timestamptz, {p_id}::uuid)"
            )
        } else {
            String::new()
        };
        let limit_ph = batch_binds.push_i64(DASHBOARD_ORDER_BATCH_SIZE);
        let batch_sql = format!(
            "{orders_sql_prefix} {keyset_clause} ORDER BY start_date DESC, wo.created_at DESC, wo.id DESC LIMIT {limit_ph}"
        );

        let sql_batch: Vec<ExportWorkOrderSqlRow> = crate::db::apply_dyn_binds_as(
            sqlx::query_as::<_, ExportWorkOrderSqlRow>(&batch_sql),
            batch_binds.values(),
        )
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("export_dashboard_excel orders batch", e))?;

        let batch_len = sql_batch.len();
        if batch_len == 0 {
            break;
        }
        if orders.len() + batch_len > MAX_DASHBOARD_EXPORT_ORDERS {
            return Err((
                StatusCode::PAYLOAD_TOO_LARGE,
                format!(
                    "El reporte excede el límite seguro de {} órdenes por archivo Excel. Filtra por mes, rango de fechas o base para descargarlo por partes.",
                    MAX_DASHBOARD_EXPORT_ORDERS
                ),
            ));
        }

        cursor = sql_batch
            .last()
            .map(|r| (r.start_date, r.created_at, r.id));

        orders.reserve(batch_len);
        if can_view_warranties {
            order_colonia_by_id.reserve(batch_len);
        }

        for r in sql_batch {
            let cat_code = if r.cat_code.trim().is_empty() {
                "SIN_CATEGORIA".to_string()
            } else {
                r.cat_code.trim().to_uppercase()
            };
            active_cat_codes.insert(cat_code.clone());
            let ot_clean = r.order_type.trim().to_string();
            let unified_clean = raw_to_unified_upper
                .get(&ot_clean.to_uppercase())
                .cloned()
                .unwrap_or_else(|| ot_clean.clone());
            order_type_map
                .entry(ot_clean.clone())
                .or_insert_with(|| (unified_clean.clone(), cat_code.clone()));

            let colonia_clean = r
                .colonia
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("SIN COLONIA")
                .to_string();

            let sector_name = if let Some(ds) = r
                .direct_sector_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                ds.to_string()
            } else if let Some(mapped) = col_sector_map.get(&colonia_clean.to_uppercase()) {
                mapped.clone()
            } else {
                "SIN ZONA".to_string()
            };

            let wait_days = (r.end_date - r.start_date).num_days().max(0);
            if can_view_warranties {
                order_colonia_by_id.insert(r.id, colonia_clean.clone());
            }

            orders.push(ExportOrderRecord {
                customer_code: r.customer_code.trim().to_string(),
                customer_name: r
                    .customer_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Sin Nombre")
                    .to_string(),
                sequential: r
                    .sequential
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("—")
                    .to_string(),
                order_type: ot_clean,
                unified_type: unified_clean,
                cat_code,
                status_bucket: r.status_bucket,
                status_label: r.status_label,
                base_name: r.base_name,
                month_key: r.order_month_date.format("%Y-%m").to_string(),
                start_date: r.start_date,
                end_date: r.end_date,
                wait_days,
                colonia: colonia_clean,
                sector_name,
                address_detail: r
                    .address_detail
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("—")
                    .to_string(),
                tech_id: r.tech_id,
                tech_name: r.tech_name,
                contractor_name: r.contractor_name,
            });
        }

        if (batch_len as i64) < DASHBOARD_ORDER_BATCH_SIZE {
            break;
        }
    }
    drop(col_sector_map);

    // Construir catálogo ordenado de categorías: todas las de operation_subcategories + SIN_CATEGORIA si tiene OTs
    let mut cat_codes_set: HashSet<String> = subcat_name_map.keys().cloned().collect();
    for c in &active_cat_codes {
        cat_codes_set.insert(c.clone());
    }
    if cat_codes_set.is_empty() {
        cat_codes_set.insert("INSTALACION".to_string());
        cat_codes_set.insert("REPARACION".to_string());
    }

    let mut cat_codes_sorted: Vec<String> = cat_codes_set
        .into_iter()
        .filter(|c| c != "SIN_CATEGORIA" || active_cat_codes.contains("SIN_CATEGORIA"))
        .collect();
    cat_codes_sorted.sort_by(|a, b| category_sort_priority(a).cmp(&category_sort_priority(b)));

    let categories: Vec<ExportCategoryInfo> = cat_codes_sorted
        .into_iter()
        .map(|code| {
            let db_name = subcat_name_map
                .get(&code)
                .cloned()
                .unwrap_or_else(|| default_category_meta(&code).0);
            let sheet_title = category_sheet_label(&code, &db_name);
            ExportCategoryInfo {
                code,
                display_name: db_name,
                sheet_title,
            }
        })
        .collect();

    let mut order_types: Vec<ExportOrderTypeInfo> = order_type_map
        .into_iter()
        .map(|(name, (unified_type, cat_code))| ExportOrderTypeInfo {
            name,
            unified_type,
            cat_code,
        })
        .collect();
    order_types.sort_by_key(|a| a.name.to_uppercase());

    let contractors: Vec<String> = contractors_rows
        .into_iter()
        .map(|c| c.name.trim().to_string())
        .filter(|n| !n.is_empty())
        .collect();

    let mut warranties: Vec<ExportWarrantyRecord> = Vec::new();
    let mut warranty_tech_impacts: Vec<ExportTechWarrantyImpact> = Vec::new();

    if can_view_warranties {
        let rec_params = DashboardCustomerRecurrenceQueryParams {
            base: params.base.clone(),
            bases: params.bases.clone(),
            base_mode: params.base_mode.clone(),
            date_from: params.date_from.clone(),
            date_to: params.date_to.clone(),
            month: params.month.clone(),
            from_category: None,
            to_category: None,
            from_categories: None,
            to_categories: None,
            from_mode: None,
            to_mode: None,
            max_days: None,
            include_canceled: Some(false),
            early_addition_only: Some(false),
            early_addition_days: None,
            search: None,
            limit: Some(500),
        };

        let rec_resp = compute_customer_recurrence_analytics_on_tx(
            &mut tx,
            auth_user,
            &rec_params,
            RecurrenceComputeMode::WarrantyAuditOnly {
                max_audit_items: MAX_DASHBOARD_EXPORT_WARRANTIES,
            },
            Some(cancel_flag),
        )
        .await?;

        let prev_ids: Vec<Uuid> = rec_resp
            .warranty_audit
            .items
            .iter()
            .filter_map(|it| it.previous_order_id)
            .collect();

        let mut prev_map: HashMap<Uuid, PrevOrderLookupRow> = HashMap::with_capacity(prev_ids.len());
        for chunk in prev_ids.chunks(2_500) {
            check_export_not_cancelled_http(cancel_flag)?;
            let prev_rows: Vec<PrevOrderLookupRow> = sqlx::query_as(
                r#"
                SELECT
                    wo.id,
                    wo.sequential,
                    COALESCE(wo.order_date, wo.origin_registered_at::date, wo.created_at::date) AS order_date,
                    COALESCE(NULLIF(TRIM(t.full_name), ''), NULLIF(TRIM(wo.jireh_official_tech), ''), 'Sin Técnico') AS tech_name,
                    UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.resolved_category), ''), NULLIF(TRIM(otc.operation_category), ''), 'SIN_CATEGORIA'))) AS cat_code
                FROM work_orders wo
                LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.name)) = UPPER(TRIM(wo.order_type))
                LEFT JOIN technicians t ON t.id = COALESCE(wo.resolved_jireh_tech_id, wo.scheduled_technician_id)
                WHERE wo.id = ANY($1)
                "#,
            )
            .bind(chunk)
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("export_dashboard_excel prev_orders lookup", e))?;

            for p in prev_rows {
                prev_map.insert(p.id, p);
            }
        }

        let lookup = ConsolidatedLookup::build(&order_types, &orders);
        for item in rec_resp.warranty_audit.items {
            warranties.push(build_warranty_export_record(
                &item,
                &prev_map,
                &order_colonia_by_id,
                &raw_to_unified_upper,
                &lookup,
            ));
        }
        drop(prev_map);

        for ti in rec_resp.warranty_audit.tech_impacts {
            let total_imp = ti.confirmed_warranties + ti.hidden_warranties_deducted;
            if total_imp > 0 {
                warranty_tech_impacts.push(ExportTechWarrantyImpact {
                    tech_key: ti
                        .actor_id
                        .map(|id| format!("id:{}", id))
                        .unwrap_or_else(|| format!("name:{}", ti.actor_name.trim().to_uppercase())),
                    tech_name: ti.actor_name,
                    contractor_name: ti
                        .secondary_label
                        .unwrap_or_else(|| "Sin Empresa (Técnico sin vincular)".to_string()),
                    confirmed_plus_hidden: total_imp,
                });
            }
        }
    }
    drop(order_colonia_by_id);
    drop(raw_to_unified_upper);

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("export_dashboard_excel commit snapshot", e))?;

    let (period_label, filename_period_slug) = resolve_period_display(params);
    let bases_label = resolve_bases_display(params);
    let generated_by = if auth_user.full_name.trim().is_empty() {
        auth_user.username.clone()
    } else {
        auth_user.full_name.clone()
    };

    Ok(DashboardWorkbookInput {
        generated_at_label: Utc::now().format("%Y-%m-%d %H:%M UTC").to_string(),
        generated_by,
        period_label,
        filename_period_slug,
        bases_label,
        can_view_techs,
        can_view_recurrence,
        can_view_warranties,
        categories,
        order_types,
        contractors,
        orders,
        warranties,
        warranty_tech_impacts,
        sectors_geo,
        col_coords,
    })
}

struct ConsolidatedLookup {
    systems_by_cat_unified: HashMap<(String, String), String>,
}

impl ConsolidatedLookup {
    fn build(order_types: &[ExportOrderTypeInfo], orders: &[ExportOrderRecord]) -> Self {
        let mut sets: HashMap<(String, String), BTreeSet<String>> = HashMap::new();
        for ot in order_types {
            let key = (ot.cat_code.to_uppercase(), ot.unified_type.trim().to_uppercase());
            sets.entry(key).or_default().insert(ot.name.trim().to_string());
        }
        for o in orders {
            let key = (o.cat_code.to_uppercase(), o.unified_type.trim().to_uppercase());
            sets.entry(key)
                .or_default()
                .insert(o.order_type.trim().to_string());
        }
        let systems_by_cat_unified = sets
            .into_iter()
            .map(|(k, set)| {
                let joined = set.into_iter().collect::<Vec<_>>().join(", ");
                (k, joined)
            })
            .collect();
        Self {
            systems_by_cat_unified,
        }
    }

    fn systems_for(&self, cat_code: &str, unified_type: &str, fallback_raw: &str) -> String {
        let key = (
            cat_code.trim().to_uppercase(),
            unified_type.trim().to_uppercase(),
        );
        self.systems_by_cat_unified
            .get(&key)
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback_raw.to_string())
    }
}

fn build_warranty_export_record(
    item: &WarrantyAuditOrderItem,
    prev_map: &HashMap<Uuid, PrevOrderLookupRow>,
    order_colonia_by_id: &HashMap<Uuid, String>,
    raw_to_unified_upper: &HashMap<String, String>,
    consolidated_lookup: &ConsolidatedLookup,
) -> ExportWarrantyRecord {
    let prev = item.previous_order_id.and_then(|id| prev_map.get(&id));
    let prev_cat_code = prev
        .map(|p| p.cat_code.clone())
        .or_else(|| {
            item.previous_category_label.as_deref().map(|lbl| {
                let u = lbl.trim().to_uppercase();
                if u.contains("INSTAL") {
                    "INSTALACION".to_string()
                } else if u.contains("REPAR") {
                    "REPARACION".to_string()
                } else if u.contains("GARANT") {
                    "GARANTIA_DE_SERVICIOS".to_string()
                } else {
                    u
                }
            })
        })
        .unwrap_or_else(|| item.category_code.clone());

    let prev_date = prev
        .map(|p| p.order_date.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "—".to_string());
    let prev_ticket = prev
        .and_then(|p| p.sequential.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("—")
        .to_string();
    let prev_tech = prev
        .map(|p| p.tech_name.clone())
        .unwrap_or_else(|| "—".to_string());

    let colonia = order_colonia_by_id
        .get(&item.id)
        .map(|c| format!("{} ({})", c, item.base_name))
        .unwrap_or_else(|| item.base_name.clone());

    let rule_or_suspect = item
        .matched_rule_label
        .as_deref()
        .or(item.suspect_reason.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(if item.is_catalog_warranty {
            "Catálogo de Garantía"
        } else {
            "Revisión Manual"
        })
        .to_string();

    let curr_unified_type = raw_to_unified_upper
        .get(&item.order_type.trim().to_uppercase())
        .cloned()
        .unwrap_or_else(|| item.order_type.trim().to_string());
    let curr_consolidated_systems = consolidated_lookup.systems_for(
        &item.category_code,
        &curr_unified_type,
        &item.order_type,
    );

    ExportWarrantyRecord {
        prev_cat_code,
        prev_date,
        prev_ticket,
        prev_tech,
        curr_date: item.order_date.format("%Y-%m-%d").to_string(),
        curr_ticket: item
            .sequential
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("—")
            .to_string(),
        curr_order_type: item.order_type.clone(),
        curr_unified_type,
        curr_consolidated_systems,
        days_between: item.days_since_previous,
        customer_code: item.customer_code.clone(),
        customer_name: item
            .customer_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Sin Nombre")
            .to_string(),
        colonia_or_base: colonia,
        curr_tech: item
            .tech_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Sin Técnico")
            .to_string(),
        rule_or_suspect,
        audit_status: audit_status_label(&item.warranty_audit_status).to_string(),
        audit_notes: item
            .warranty_audit_notes
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("")
            .to_string(),
    }
}

struct SummarySheetRef {
    sheet_name: String,
    kpi_row: u32,
    cat_first_row: u32,
    cat_last_row: u32,
}

struct CategorySheetRef {
    cat_code: String,
    display_name: String,
    sheet_name: String,
    unified_first_row: u32,
    unified_last_row: u32,
    react_first_row: u32,
    react_last_row: u32,
    top_col_first_row: u32,
    top_col_last_row: u32,
    comp_first_row: u32,
    comp_last_row: u32,
}

struct TechsSheetRef {
    sheet_name: String,
    inst_first_row: u32,
    inst_last_row: u32,
    rep_first_row: u32,
    rep_last_row: u32,
}

#[cfg(test)]
fn render_dashboard_workbook(input: &DashboardWorkbookInput) -> Result<Vec<u8>, String> {
    render_dashboard_workbook_owned(input.clone(), &AtomicBool::new(false))
}

fn render_dashboard_workbook_owned(
    mut input: DashboardWorkbookInput,
    cancel_flag: &AtomicBool,
) -> Result<Vec<u8>, String> {
    check_export_not_cancelled(cancel_flag)?;
    let mut workbook = Workbook::new();
    let styles = WorkbookStyles::new();
    let mut helper = WorkbookHelper::new();
    let consolidated = ConsolidatedLookup::build(&input.order_types, &input.orders);

    // Reservar la hoja #0 para Dashboard como pestaña principal
    let dash_name = helper.unique_sheet_name("Dashboard");
    {
        let dash_ws = workbook.add_worksheet();
        dash_ws
            .set_name(&dash_name)
            .map_err(|e| format!("dash sheet name: {e}"))?;
        dash_ws.set_active(true);
    }

    check_export_not_cancelled(cancel_flag)?;
    let summary_ref = write_summary_sheet(&mut workbook, &mut helper, &styles, &input)?;

    let mut cat_refs = Vec::with_capacity(input.categories.len());
    for cat in &input.categories {
        check_export_not_cancelled(cancel_flag)?;
        cat_refs.push(write_category_sheet(
            &mut workbook,
            &mut helper,
            &styles,
            &input,
            cat,
            &consolidated,
            cancel_flag,
        )?);
    }

    check_export_not_cancelled(cancel_flag)?;
    write_canceled_sheet(&mut workbook, &mut helper, &styles, &input, &consolidated)?;

    check_export_not_cancelled(cancel_flag)?;
    let techs_ref = if input.can_view_techs {
        Some(write_technicians_sheet(
            &mut workbook,
            &mut helper,
            &styles,
            &input,
        )?)
    } else {
        None
    };

    // Liberación progresiva de memoria: garantías e impactos ya fueron escritos en categorías y técnicos
    input.warranties = Vec::new();
    input.warranty_tech_impacts = Vec::new();

    if input.can_view_recurrence {
        check_export_not_cancelled(cancel_flag)?;
        write_recurrence_sheet(
            &mut workbook,
            &mut helper,
            &styles,
            &input,
            cancel_flag,
        )?;
    }

    check_export_not_cancelled(cancel_flag)?;
    let dash_ws = workbook
        .worksheet_from_index(0)
        .map_err(|e| format!("dash worksheet index: {e}"))?;
    populate_dashboard_sheet(
        dash_ws,
        &mut helper,
        &styles,
        &input,
        DashboardSheetRefs {
            summary: &summary_ref,
            categories: &cat_refs,
            techs: techs_ref.as_ref(),
        },
        cancel_flag,
    )?;

    // Liberar todas las colecciones fuente antes de comprimir/serializar el libro XLSX en memoria
    input.orders = Vec::new();
    input.order_types = Vec::new();
    input.categories = Vec::new();
    input.contractors = Vec::new();
    input.sectors_geo = Vec::new();
    input.col_coords = HashMap::new();
    drop(consolidated);
    drop(cat_refs);

    check_export_not_cancelled(cancel_flag)?;
    workbook
        .save_to_buffer()
        .map_err(|e| format!("excel save_to_buffer: {e}"))
}

fn write_bucket_count_row(
    sheet: &mut Worksheet,
    row: u32,
    start_col: u16,
    counts: BucketCounts,
    styles: &WorkbookStyles,
) -> Result<(), String> {
    let c_gen = excel_col(start_col);
    let c_ab = excel_col(start_col + 1);
    let c_ej = excel_col(start_col + 2);
    let c_an = excel_col(start_col + 3);
    let r1 = row + 1;

    sheet
        .write_formula_with_format(
            row,
            start_col,
            Formula::new(format!("={c_ab}{r1}+{c_ej}{r1}+{c_an}{r1}")),
            &styles.cell_int,
        )
        .map_err(|e| format!("formula gen: {e}"))?;
    sheet
        .write_number_with_format(row, start_col + 1, counts.open as f64, &styles.cell_int)
        .map_err(|e| format!("open num: {e}"))?;
    sheet
        .write_number_with_format(row, start_col + 2, counts.executed as f64, &styles.cell_int)
        .map_err(|e| format!("exec num: {e}"))?;
    sheet
        .write_number_with_format(row, start_col + 3, counts.canceled as f64, &styles.cell_int)
        .map_err(|e| format!("canc num: {e}"))?;
    sheet
        .write_formula_with_format(
            row,
            start_col + 4,
            Formula::new(format!("=IF({c_gen}{r1}>0,{c_ej}{r1}/{c_gen}{r1},0)")),
            &styles.cell_pct,
        )
        .map_err(|e| format!("pct eff: {e}"))?;
    sheet
        .write_formula_with_format(
            row,
            start_col + 5,
            Formula::new(format!(
                "=IF({c_gen}{r1}>0,({c_ej}{r1}+{c_an}{r1})/{c_gen}{r1},0)"
            )),
            &styles.cell_pct,
        )
        .map_err(|e| format!("pct res: {e}"))?;
    Ok(())
}

fn write_bucket_totals_row(
    sheet: &mut Worksheet,
    row: u32,
    first_data_row: u32,
    last_data_row: u32,
    label_col_span: u16,
    counts_start_col: u16,
    styles: &WorkbookStyles,
) -> Result<(), String> {
    write_safe_text(sheet, row, 0, "TOTAL GENERAL", &styles.total_label)?;
    for c in 1..label_col_span {
        sheet
            .write_blank(row, c, &styles.total_label)
            .map_err(|e| format!("total blank: {e}"))?;
    }
    let fr = first_data_row + 1;
    let lr = last_data_row + 1;
    let c_gen = excel_col(counts_start_col);
    let c_ej = excel_col(counts_start_col + 2);
    let c_an = excel_col(counts_start_col + 3);
    let tr = row + 1;

    for offset in 0..4u16 {
        let col = counts_start_col + offset;
        let col_l = excel_col(col);
        sheet
            .write_formula_with_format(
                row,
                col,
                Formula::new(format!("=SUM({col_l}{fr}:{col_l}{lr})")),
                &styles.total_int,
            )
            .map_err(|e| format!("total sum: {e}"))?;
    }
    sheet
        .write_formula_with_format(
            row,
            counts_start_col + 4,
            Formula::new(format!("=IF({c_gen}{tr}>0,{c_ej}{tr}/{c_gen}{tr},0)")),
            &styles.total_pct,
        )
        .map_err(|e| format!("total eff: {e}"))?;
    sheet
        .write_formula_with_format(
            row,
            counts_start_col + 5,
            Formula::new(format!(
                "=IF({c_gen}{tr}>0,({c_ej}{tr}+{c_an}{tr})/{c_gen}{tr},0)"
            )),
            &styles.total_pct,
        )
        .map_err(|e| format!("total res: {e}"))?;
    Ok(())
}

fn write_summary_sheet(
    workbook: &mut Workbook,
    helper: &mut WorkbookHelper,
    styles: &WorkbookStyles,
    input: &DashboardWorkbookInput,
) -> Result<SummarySheetRef, String> {
    let sheet_name = helper.unique_sheet_name("Resumen");
    let sheet = workbook.add_worksheet();
    sheet
        .set_name(&sheet_name)
        .map_err(|e| format!("sheet name: {e}"))?;

    let mut row = write_sheet_banner(
        sheet,
        styles,
        "ORDEXA — RESUMEN ESTADÍSTICO GENERAL",
        "Consolidado multi-categoría independiente de sistema origen, filtrado según criterios activos en pantalla.",
        input,
        8,
    )?;

    let mut total_counts = BucketCounts::default();
    let mut cat_counts: HashMap<String, BucketCounts> = HashMap::new();
    let mut type_counts: HashMap<String, BucketCounts> = HashMap::new();

    for o in &input.orders {
        total_counts.add_status(&o.status_bucket);
        cat_counts
            .entry(o.cat_code.clone())
            .or_default()
            .add_status(&o.status_bucket);
        type_counts
            .entry(o.order_type.to_uppercase())
            .or_default()
            .add_status(&o.status_bucket);
    }

    // 1. KPI General Table
    write_section_heading(
        sheet,
        &mut row,
        styles,
        "1. Balance General de Órdenes de Trabajo",
        Some("Generadas = Abiertas + Ejecutadas + Anuladas · Incluye % Efectividad Real y % Resolución Total."),
        7,
    )?;
    let kpi_hdr = row;
    row += 1;
    let kpi_data_row = row;
    write_safe_text(sheet, row, 0, "Total Consolidado", &styles.cell_text)?;
    write_bucket_count_row(sheet, row, 1, total_counts, styles)?;
    build_excel_table(
        helper,
        sheet,
        "resumen_kpi",
        kpi_hdr,
        0,
        row,
        &[
            "Alcance",
            "Generadas",
            "Abiertas",
            "Ejecutadas",
            "Anuladas",
            "% Efectividad (Ejec./Gen.)",
            "% Resolución ((Ejec.+Anul.)/Gen.)",
        ],
    )?;
    row += 2;

    // 2. Desglose por Categoría Operativa
    write_section_heading(
        sheet,
        &mut row,
        styles,
        "2. Desglose por Categoría Operativa (ORDEXA)",
        Some("Cada categoría cuenta con su propia pestaña analítica detallada en este libro."),
        7,
    )?;
    let cat_hdr = row;
    let cat_first_data = cat_hdr + 1;
    let mut cur = cat_first_data;
    if input.categories.is_empty() {
        write_safe_text(
            sheet,
            cur,
            0,
            "Sin categorías configuradas",
            &styles.cell_placeholder,
        )?;
        write_bucket_count_row(sheet, cur, 1, BucketCounts::default(), styles)?;
        cur += 1;
    } else {
        for cat in &input.categories {
            let counts = cat_counts.get(&cat.code).copied().unwrap_or_default();
            write_safe_text(sheet, cur, 0, &cat.display_name, &styles.cell_text)?;
            write_bucket_count_row(sheet, cur, 1, counts, styles)?;
            cur += 1;
        }
    }
    let cat_last_data = cur - 1;
    build_excel_table(
        helper,
        sheet,
        "resumen_cats",
        cat_hdr,
        0,
        cat_last_data,
        &[
            "Categoría Operativa",
            "Generadas",
            "Abiertas",
            "Ejecutadas",
            "Anuladas",
            "% Efectividad",
            "% Resolución",
        ],
    )?;
    write_bucket_totals_row(sheet, cur, cat_first_data, cat_last_data, 1, 1, styles)?;
    row = cur + 2;

    // 3. Desglose completo de todos los tipos creados en ORDEXA
    write_section_heading(
        sheet,
        &mut row,
        styles,
        "3. Desglose por Todos los Tipos de Orden Creados en ORDEXA",
        Some("Muestra el tipo original recibido del sistema, su Tipo Unificado en ORDEXA y su categoría operativa."),
        8,
    )?;
    let mut type_rows: Vec<(&ExportOrderTypeInfo, BucketCounts)> = input
        .order_types
        .iter()
        .map(|ot| {
            let c = type_counts
                .get(&ot.name.to_uppercase())
                .copied()
                .unwrap_or_default();
            (ot, c)
        })
        .collect();
    type_rows.sort_by(|a, b| {
        b.1.total()
            .cmp(&a.1.total())
            .then_with(|| a.0.name.to_uppercase().cmp(&b.0.name.to_uppercase()))
    });

    let cat_label_lookup: HashMap<&str, &str> = input
        .categories
        .iter()
        .map(|c| (c.code.as_str(), c.display_name.as_str()))
        .collect();

    let ot_hdr = row;
    let ot_first_data = ot_hdr + 1;
    let mut ot_cur = ot_first_data;
    if type_rows.is_empty() {
        write_safe_text(
            sheet,
            ot_cur,
            0,
            "Sin tipos de orden configurados",
            &styles.cell_placeholder,
        )?;
        write_safe_text(sheet, ot_cur, 1, "—", &styles.cell_text)?;
        write_safe_text(sheet, ot_cur, 2, "—", &styles.cell_text)?;
        write_bucket_count_row(sheet, ot_cur, 3, BucketCounts::default(), styles)?;
        ot_cur += 1;
    } else {
        for (ot, counts) in type_rows {
            let cat_lbl = cat_label_lookup
                .get(ot.cat_code.as_str())
                .copied()
                .unwrap_or(ot.cat_code.as_str());
            write_safe_text(sheet, ot_cur, 0, &ot.name, &styles.cell_text)?;
            write_safe_text(sheet, ot_cur, 1, &ot.unified_type, &styles.cell_text)?;
            write_safe_text(sheet, ot_cur, 2, cat_lbl, &styles.cell_text)?;
            write_bucket_count_row(sheet, ot_cur, 3, counts, styles)?;
            ot_cur += 1;
        }
    }
    let ot_last_data = ot_cur - 1;
    build_excel_table(
        helper,
        sheet,
        "resumen_tipos",
        ot_hdr,
        0,
        ot_last_data,
        &[
            "Tipo en Sistema",
            "Tipo Unificado ORDEXA",
            "Categoría Operativa",
            "Generadas",
            "Abiertas",
            "Ejecutadas",
            "Anuladas",
            "% Efectividad",
            "% Resolución",
        ],
    )?;
    write_bucket_totals_row(sheet, ot_cur, ot_first_data, ot_last_data, 3, 3, styles)?;

    finalize_sheet_layout(
        sheet,
        &[(0, 32.0), (1, 26.0), (2, 22.0), (6, 20.0), (7, 22.0), (8, 22.0)],
    )?;

    Ok(SummarySheetRef {
        sheet_name,
        kpi_row: kpi_data_row,
        cat_first_row: cat_first_data,
        cat_last_row: cat_last_data,
    })
}

struct OrderDetailTableSpec<'a> {
    prefix: &'a str,
    empty_msg: &'a str,
    date_end_col_hdr: &'a str,
    days_col_hdr: &'a str,
    cancel_flag: &'a AtomicBool,
}

fn write_order_detail_table(
    helper: &mut WorkbookHelper,
    sheet: &mut Worksheet,
    row: &mut u32,
    styles: &WorkbookStyles,
    rows: &[&ExportOrderRecord],
    spec: OrderDetailTableSpec<'_>,
    consolidated: &ConsolidatedLookup,
) -> Result<(), String> {
    let hdr_row = *row;
    let first_data = hdr_row + 1;
    let mut cur = first_data;

    if rows.is_empty() {
        write_safe_text(sheet, cur, 0, spec.empty_msg, &styles.cell_placeholder)?;
        for c in 1..12u16 {
            sheet
                .write_blank(cur, c, &styles.cell_placeholder)
                .map_err(|e| format!("empty detail fill: {e}"))?;
        }
        cur += 1;
    } else {
        for (idx, o) in rows.iter().enumerate() {
            if idx & 255 == 0 {
                check_export_not_cancelled(spec.cancel_flag)?;
            }
            let sys_list = consolidated.systems_for(&o.cat_code, &o.unified_type, &o.order_type);
            write_safe_text(
                sheet,
                cur,
                0,
                &o.start_date.format("%Y-%m-%d").to_string(),
                &styles.cell_text_center,
            )?;
            write_safe_text(
                sheet,
                cur,
                1,
                &o.end_date.format("%Y-%m-%d").to_string(),
                &styles.cell_text_center,
            )?;
            sheet
                .write_number_with_format(cur, 2, o.wait_days as f64, &styles.cell_int)
                .map_err(|e| format!("wait_days: {e}"))?;
            write_safe_text(sheet, cur, 3, &o.customer_code, &styles.cell_text_center)?;
            write_safe_text(sheet, cur, 4, &o.sequential, &styles.cell_text_center)?;
            write_safe_text(sheet, cur, 5, &o.unified_type, &styles.cell_text)?;
            write_safe_text(sheet, cur, 6, &sys_list, &styles.cell_text_wrap)?;
            write_safe_text(sheet, cur, 7, &o.customer_name, &styles.cell_text)?;
            write_safe_text(sheet, cur, 8, &o.sector_name, &styles.cell_text)?;
            write_safe_text(sheet, cur, 9, &o.colonia, &styles.cell_text)?;
            write_safe_text(sheet, cur, 10, &o.address_detail, &styles.cell_text_wrap)?;
            // Columna Observación en blanco intencionalmente para justificación manual
            sheet
                .write_string_with_format(cur, 11, "", &styles.cell_blank_note)
                .map_err(|e| format!("blank obs: {e}"))?;
            cur += 1;
        }
    }

    build_excel_table(
        helper,
        sheet,
        spec.prefix,
        hdr_row,
        0,
        cur - 1,
        &[
            "Fecha OT",
            spec.date_end_col_hdr,
            spec.days_col_hdr,
            "Código Cliente",
            "Ticket",
            "Tipo ORDEXA",
            "Tipos Consolidados (Sistemas)",
            "Nombre del Cliente",
            "Zona / Sector",
            "Barrio / Colonia",
            "Dirección",
            "Observación",
        ],
    )?;
    *row = cur + 1;
    Ok(())
}

struct SlaTableSpec<'a> {
    prefix: &'a str,
    time_col_hdr: &'a str,
    pct_col_hdr: &'a str,
    total_label: &'a str,
}

fn write_sla_reaction_table(
    helper: &mut WorkbookHelper,
    sheet: &mut Worksheet,
    row: &mut u32,
    styles: &WorkbookStyles,
    orders: &[&ExportOrderRecord],
    spec: SlaTableSpec<'_>,
) -> Result<(u32, u32), String> {
    let mut buckets = [0i64; 12]; // 0..=10 días y [11] para > 10 días
    for o in orders {
        if o.wait_days <= 10 {
            buckets[o.wait_days as usize] += 1;
        } else {
            buckets[11] += 1;
        }
    }

    let react_hdr = *row;
    let react_first = react_hdr + 1;
    let react_last = react_first + 11;
    let react_total_row = react_last + 1;
    let tot_cell = format!("$B${}", react_total_row + 1);

    for (idx, count) in buckets.iter().enumerate() {
        let cur = react_first + (idx as u32);
        let label = match idx {
            0 => "0 días".to_string(),
            1 => "1 día".to_string(),
            11 => "> 10 días".to_string(),
            n => format!("{} días", n),
        };
        write_safe_text(sheet, cur, 0, &label, &styles.cell_text)?;
        sheet
            .write_number_with_format(cur, 1, *count as f64, &styles.cell_int)
            .map_err(|e| format!("react count: {e}"))?;
        let r1 = cur + 1;
        let fr1 = react_first + 1;
        sheet
            .write_formula_with_format(
                cur,
                2,
                Formula::new(format!("=IF({tot_cell}>0,B{r1}/{tot_cell},0)")),
                &styles.cell_pct,
            )
            .map_err(|e| format!("react pct: {e}"))?;
        sheet
            .write_formula_with_format(
                cur,
                3,
                Formula::new(format!(
                    "=IF({tot_cell}>0,SUM($B${fr1}:B{r1})/{tot_cell},0)"
                )),
                &styles.cell_pct,
            )
            .map_err(|e| format!("react cum: {e}"))?;
    }
    build_excel_table(
        helper,
        sheet,
        spec.prefix,
        react_hdr,
        0,
        react_last,
        &[
            spec.time_col_hdr,
            "Cantidad de OTs",
            spec.pct_col_hdr,
            "% Acumulado",
        ],
    )?;
    write_safe_text(sheet, react_total_row, 0, spec.total_label, &styles.total_label)?;
    sheet
        .write_formula_with_format(
            react_total_row,
            1,
            Formula::new(format!("=SUM(B{}:B{})", react_first + 1, react_last + 1)),
            &styles.total_int,
        )
        .map_err(|e| format!("react total sum: {e}"))?;
    sheet
        .write_formula_with_format(
            react_total_row,
            2,
            Formula::new(format!(
                "=IF(B{}>0,SUM(C{}:C{}),0)",
                react_total_row + 1,
                react_first + 1,
                react_last + 1
            )),
            &styles.total_pct,
        )
        .map_err(|e| format!("react total pct: {e}"))?;
    sheet
        .write_formula_with_format(
            react_total_row,
            3,
            Formula::new(format!(
                "=IF(B{}>0,B{}/B{},0)",
                react_total_row + 1,
                react_total_row + 1,
                react_total_row + 1
            )),
            &styles.total_pct,
        )
        .map_err(|e| format!("react total cum: {e}"))?;

    *row = react_total_row + 2;
    Ok((react_first, react_last))
}

fn write_category_sheet(
    workbook: &mut Workbook,
    helper: &mut WorkbookHelper,
    styles: &WorkbookStyles,
    input: &DashboardWorkbookInput,
    cat: &ExportCategoryInfo,
    consolidated: &ConsolidatedLookup,
    cancel_flag: &AtomicBool,
) -> Result<CategorySheetRef, String> {
    let sheet_name = helper.unique_sheet_name(&cat.sheet_title);
    let sheet = workbook.add_worksheet();
    sheet
        .set_name(&sheet_name)
        .map_err(|e| format!("cat sheet name: {e}"))?;

    let cat_orders: Vec<&ExportOrderRecord> = input
        .orders
        .iter()
        .filter(|o| o.cat_code == cat.code)
        .collect();

    let mut row = write_sheet_banner(
        sheet,
        styles,
        &format!("ORDEXA · ANÁLISIS DE {}", cat.display_name.to_uppercase()),
        "Generadas vs Ejecutadas, Desglose por Tipo ORDEXA y Sistemas, Tiempos de Reacción, Demoras (>5 días), Top Colonias, Proveedores, Anuladas y Garantías.",
        input,
        11,
    )?;

    // 1. Generadas vs Ejecutadas
    let mut cat_counts = BucketCounts::default();
    for o in &cat_orders {
        cat_counts.add_status(&o.status_bucket);
    }
    write_section_heading(
        sheet,
        &mut row,
        styles,
        &format!("1. {} — Órdenes Generadas vs Ejecutadas", cat.display_name),
        None,
        6,
    )?;
    let sum_hdr = row;
    row += 1;
    write_safe_text(sheet, row, 0, &cat.display_name, &styles.cell_text)?;
    write_bucket_count_row(sheet, row, 1, cat_counts, styles)?;
    build_excel_table(
        helper,
        sheet,
        &format!("cat_sum_{}", cat.code),
        sum_hdr,
        0,
        row,
        &[
            "Categoría",
            "Generadas",
            "Abiertas",
            "Ejecutadas",
            "Anuladas",
            "% Efectividad",
            "% Resolución",
        ],
    )?;
    row += 2;

    // 2. Desglose General por Tipo Unificado ORDEXA vs Tipos Consolidados (Sistemas)
    struct UnifiedAgg {
        unified_label: String,
        counts: BucketCounts,
        raw_types: BTreeSet<String>,
    }
    let mut unified_map: HashMap<String, UnifiedAgg> = HashMap::new();
    for o in &cat_orders {
        let key = o.unified_type.trim().to_uppercase();
        let entry = unified_map.entry(key).or_insert_with(|| UnifiedAgg {
            unified_label: o.unified_type.clone(),
            counts: BucketCounts::default(),
            raw_types: BTreeSet::new(),
        });
        entry.counts.add_status(&o.status_bucket);
        entry.raw_types.insert(o.order_type.clone());
    }
    let mut unified_rows: Vec<UnifiedAgg> = unified_map.into_values().collect();
    unified_rows.sort_by(|a, b| {
        b.counts
            .total()
            .cmp(&a.counts.total())
            .then_with(|| a.unified_label.to_uppercase().cmp(&b.unified_label.to_uppercase()))
    });

    write_section_heading(
        sheet,
        &mut row,
        styles,
        &format!(
            "2. {} — Desglose por Tipo Unificado ORDEXA vs Tipos Consolidados (Sistemas)",
            cat.display_name
        ),
        Some("Agrupa las distintas labores de sistemas externos bajo su Tipo ORDEXA homologado."),
        8,
    )?;
    let uni_hdr = row;
    let uni_first = uni_hdr + 1;
    let uni_last = if unified_rows.is_empty() {
        uni_first
    } else {
        uni_first + (unified_rows.len() as u32) - 1
    };
    let uni_total_row = uni_last + 1;
    let uni_tot_gen_cell = format!("$C${}", uni_total_row + 1);

    if unified_rows.is_empty() {
        write_safe_text(
            sheet,
            uni_first,
            0,
            "Sin órdenes registradas en esta categoría",
            &styles.cell_placeholder,
        )?;
        write_safe_text(sheet, uni_first, 1, "—", &styles.cell_text)?;
        write_bucket_count_row(sheet, uni_first, 2, BucketCounts::default(), styles)?;
        sheet
            .write_number_with_format(uni_first, 8, 0.0, &styles.cell_pct)
            .map_err(|e| format!("uni empty pct: {e}"))?;
    } else {
        for (idx, u) in unified_rows.iter().enumerate() {
            let cur = uni_first + (idx as u32);
            let r1 = cur + 1;
            let catalog_sys = consolidated.systems_for(&cat.code, &u.unified_label, "");
            let sys_text = if catalog_sys.is_empty() {
                u.raw_types.iter().cloned().collect::<Vec<_>>().join(", ")
            } else {
                catalog_sys
            };
            write_safe_text(sheet, cur, 0, &u.unified_label, &styles.cell_text)?;
            write_safe_text(sheet, cur, 1, &sys_text, &styles.cell_text_wrap)?;
            // Cols 2..=5 Generadas, Abiertas, Ejecutadas, Anuladas + Cols 6..=7 % Efec/% Res, y ajustamos % Participación en Col 6
            sheet
                .write_formula_with_format(
                    cur,
                    2,
                    Formula::new(format!("=D{r1}+E{r1}+F{r1}")),
                    &styles.cell_int,
                )
                .map_err(|e| format!("uni gen: {e}"))?;
            sheet
                .write_number_with_format(cur, 3, u.counts.open as f64, &styles.cell_int)
                .map_err(|e| format!("uni open: {e}"))?;
            sheet
                .write_number_with_format(cur, 4, u.counts.executed as f64, &styles.cell_int)
                .map_err(|e| format!("uni exec: {e}"))?;
            sheet
                .write_number_with_format(cur, 5, u.counts.canceled as f64, &styles.cell_int)
                .map_err(|e| format!("uni canc: {e}"))?;
            sheet
                .write_formula_with_format(
                    cur,
                    6,
                    Formula::new(format!("=IF({uni_tot_gen_cell}>0,C{r1}/{uni_tot_gen_cell},0)")),
                    &styles.cell_pct,
                )
                .map_err(|e| format!("uni part: {e}"))?;
            sheet
                .write_formula_with_format(
                    cur,
                    7,
                    Formula::new(format!("=IF(C{r1}>0,E{r1}/C{r1},0)")),
                    &styles.cell_pct,
                )
                .map_err(|e| format!("uni eff: {e}"))?;
            sheet
                .write_formula_with_format(
                    cur,
                    8,
                    Formula::new(format!("=IF(C{r1}>0,(E{r1}+F{r1})/C{r1},0)")),
                    &styles.cell_pct,
                )
                .map_err(|e| format!("uni res: {e}"))?;
        }
    }
    build_excel_table(
        helper,
        sheet,
        &format!("uni_types_{}", cat.code),
        uni_hdr,
        0,
        uni_last,
        &[
            "Tipo ORDEXA",
            "Tipos Consolidados (Sistemas)",
            "Generadas",
            "Abiertas",
            "Ejecutadas",
            "Anuladas",
            "% Participación",
            "% Efectividad",
            "% Resolución",
        ],
    )?;
    write_safe_text(sheet, uni_total_row, 0, "TOTAL GENERAL", &styles.total_label)?;
    sheet
        .write_blank(uni_total_row, 1, &styles.total_label)
        .map_err(|e| format!("uni tot blank: {e}"))?;
    let ufr1 = uni_first + 1;
    let ulr1 = uni_last + 1;
    let utr1 = uni_total_row + 1;
    for col in 2..=5u16 {
        let cl = excel_col(col);
        sheet
            .write_formula_with_format(
                uni_total_row,
                col,
                Formula::new(format!("=SUM({cl}{ufr1}:{cl}{ulr1})")),
                &styles.total_int,
            )
            .map_err(|e| format!("uni tot sum: {e}"))?;
    }
    sheet
        .write_formula_with_format(
            uni_total_row,
            6,
            Formula::new(format!("=IF(C{utr1}>0,SUM(G{ufr1}:G{ulr1}),0)")),
            &styles.total_pct,
        )
        .map_err(|e| format!("uni tot part: {e}"))?;
    sheet
        .write_formula_with_format(
            uni_total_row,
            7,
            Formula::new(format!("=IF(C{utr1}>0,E{utr1}/C{utr1},0)")),
            &styles.total_pct,
        )
        .map_err(|e| format!("uni tot eff: {e}"))?;
    sheet
        .write_formula_with_format(
            uni_total_row,
            8,
            Formula::new(format!("=IF(C{utr1}>0,(E{utr1}+F{utr1})/C{utr1},0)")),
            &styles.total_pct,
        )
        .map_err(|e| format!("uni tot res: {e}"))?;
    row = uni_total_row + 2;

    // 3. Tiempos de Reacción (0 a 10 días y >10 días) para órdenes ejecutadas
    let mut executed_orders: Vec<&ExportOrderRecord> = cat_orders
        .iter()
        .copied()
        .filter(|o| o.status_bucket == "EJECUTADA")
        .collect();

    write_section_heading(
        sheet,
        &mut row,
        styles,
        "3. Tiempos de Reacción (Órdenes Ejecutadas: 0 a 10 días y > 10 días)",
        Some("Días calculados desde la fecha de creación/registro de la OT hasta su fecha de finalización."),
        4,
    )?;
    let (react_first, react_last) = write_sla_reaction_table(
        helper,
        sheet,
        &mut row,
        styles,
        &executed_orders,
        SlaTableSpec {
            prefix: &format!("react_{}", cat.code),
            time_col_hdr: "Tiempo de Reacción",
            pct_col_hdr: "% sobre Ejecutadas",
            total_label: "TOTAL EJECUTADAS",
        },
    )?;

    // 4. Órdenes con Demora (> 5 días)
    let mut delayed_orders: Vec<&ExportOrderRecord> = executed_orders
        .iter()
        .copied()
        .filter(|o| o.wait_days > 5)
        .collect();
    delayed_orders.sort_by(|a, b| {
        b.wait_days
            .cmp(&a.wait_days)
            .then_with(|| a.start_date.cmp(&b.start_date))
            .then_with(|| a.sequential.cmp(&b.sequential))
    });
    write_section_heading(
        sheet,
        &mut row,
        styles,
        &format!(
            "4. Órdenes Ejecutadas con Demora (> 5 días) — {} registro(s)",
            delayed_orders.len()
        ),
        Some("Incluye Tipo ORDEXA y Tipos Consolidados (Sistemas). La columna Observación queda en blanco para documentar la causa."),
        11,
    )?;
    write_order_detail_table(
        helper,
        sheet,
        &mut row,
        styles,
        &delayed_orders,
        OrderDetailTableSpec {
            prefix: &format!("demoras_{}", cat.code),
            empty_msg: "Sin órdenes ejecutadas con demora > 5 días en el período",
            date_end_col_hdr: "Fecha Finalización",
            days_col_hdr: "Días de Espera",
            cancel_flag,
        },
        consolidated,
    )?;
    row += 1;

    // 5. Top 10 Colonias Más Atendidas (Ejecutadas)
    struct ColoniaAgg<'a> {
        colonia: String,
        sector_counts: HashMap<&'a str, i64>,
        base_counts: HashMap<&'a str, i64>,
        executed_count: i64,
        subtype_counts: HashMap<&'a str, i64>,
    }
    let mut col_map: HashMap<String, ColoniaAgg<'_>> = HashMap::new();
    for o in &executed_orders {
        let key = o.colonia.to_uppercase();
        let entry = col_map.entry(key).or_insert_with(|| ColoniaAgg {
            colonia: o.colonia.clone(),
            sector_counts: HashMap::new(),
            base_counts: HashMap::new(),
            executed_count: 0,
            subtype_counts: HashMap::new(),
        });
        entry.executed_count += 1;
        *entry.sector_counts.entry(o.sector_name.as_str()).or_insert(0) += 1;
        *entry.base_counts.entry(o.base_name.as_str()).or_insert(0) += 1;
        *entry.subtype_counts.entry(o.unified_type.as_str()).or_insert(0) += 1;
    }
    let mut top_colonias: Vec<ColoniaAgg<'_>> = col_map.into_values().collect();
    top_colonias.sort_by(|a, b| {
        b.executed_count
            .cmp(&a.executed_count)
            .then_with(|| a.colonia.to_uppercase().cmp(&b.colonia.to_uppercase()))
    });
    top_colonias.truncate(10);

    let total_cat_exec = executed_orders.len() as i64;
    write_section_heading(
        sheet,
        &mut row,
        styles,
        &format!("5. Top 10 Colonias Más Atendidas — {} (Ejecutadas)", cat.display_name),
        None,
        5,
    )?;
    let col_hdr = row;
    let col_first = col_hdr + 1;
    let mut cur = col_first;
    if top_colonias.is_empty() {
        write_safe_text(
            sheet,
            cur,
            0,
            "Sin órdenes ejecutadas por colonia",
            &styles.cell_placeholder,
        )?;
        write_safe_text(sheet, cur, 1, "—", &styles.cell_text)?;
        write_safe_text(sheet, cur, 2, "—", &styles.cell_text)?;
        write_safe_text(sheet, cur, 3, "—", &styles.cell_text)?;
        sheet
            .write_number_with_format(cur, 4, 0.0, &styles.cell_int)
            .map_err(|e| format!("col zero: {e}"))?;
        sheet
            .write_number_with_format(cur, 5, 0.0, &styles.cell_pct)
            .map_err(|e| format!("col zero pct: {e}"))?;
        cur += 1;
    } else {
        for (idx, col_item) in top_colonias.iter().enumerate() {
            let main_sector = col_item
                .sector_counts
                .iter()
                .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
                .map(|(k, _)| *k)
                .unwrap_or("SIN ZONA");
            let main_base = col_item
                .base_counts
                .iter()
                .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
                .map(|(k, _)| *k)
                .unwrap_or("—");
            sheet
                .write_number_with_format(cur, 0, (idx + 1) as f64, &styles.cell_text_center)
                .map_err(|e| format!("col rank: {e}"))?;
            write_safe_text(sheet, cur, 1, &col_item.colonia, &styles.cell_text)?;
            write_safe_text(sheet, cur, 2, main_sector, &styles.cell_text)?;
            write_safe_text(sheet, cur, 3, main_base, &styles.cell_text)?;
            sheet
                .write_number_with_format(cur, 4, col_item.executed_count as f64, &styles.cell_int)
                .map_err(|e| format!("col cnt: {e}"))?;
            let pct = if total_cat_exec > 0 {
                (col_item.executed_count as f64) / (total_cat_exec as f64)
            } else {
                0.0
            };
            sheet
                .write_number_with_format(cur, 5, pct, &styles.cell_pct)
                .map_err(|e| format!("col pct: {e}"))?;
            cur += 1;
        }
    }
    let col_last = cur - 1;
    build_excel_table(
        helper,
        sheet,
        &format!("top_col_{}", cat.code),
        col_hdr,
        0,
        col_last,
        &[
            "Top",
            "Barrio / Colonia",
            "Zona / Sector",
            "Base Principal",
            "OTs Ejecutadas",
            "% sobre Categoría",
        ],
    )?;
    row = cur + 2;

    // Para Reparaciones: Sub-Top 5 tipos ORDEXA por cada una de las Top 3 colonias + Tipos Consolidados (Sistemas)
    if cat.code == "REPARACION" {
        write_section_heading(
            sheet,
            &mut row,
            styles,
            "5B. Sub-Top 5 de Tipos de Reparación ORDEXA — Top 3 Colonias",
            Some("Desglose de las 5 fallas agrupadas en ORDEXA más frecuentes dentro de las primeras 3 colonias y sus tipos de sistemas."),
            5,
        )?;
        if top_colonias.is_empty() {
            let sub_hdr = row;
            let cur_sub = sub_hdr + 1;
            write_safe_text(
                sheet,
                cur_sub,
                0,
                "Sin colonias con reparaciones ejecutadas",
                &styles.cell_placeholder,
            )?;
            write_safe_text(sheet, cur_sub, 1, "—", &styles.cell_text)?;
            write_safe_text(sheet, cur_sub, 2, "—", &styles.cell_text)?;
            sheet
                .write_number_with_format(cur_sub, 3, 0.0, &styles.cell_int)
                .map_err(|e| format!("sub empty: {e}"))?;
            sheet
                .write_number_with_format(cur_sub, 4, 0.0, &styles.cell_pct)
                .map_err(|e| format!("sub empty pct: {e}"))?;
            build_excel_table(
                helper,
                sheet,
                "subtop_rep_empty",
                sub_hdr,
                0,
                cur_sub,
                &[
                    "Top",
                    "Tipo ORDEXA",
                    "Tipos Consolidados (Sistemas)",
                    "OTs Ejecutadas",
                    "% en Colonia",
                ],
            )?;
            row = cur_sub + 2;
        } else {
            for (rank, col_item) in top_colonias.iter().take(3).enumerate() {
                let mut subs: Vec<(&str, i64)> = col_item
                    .subtype_counts
                    .iter()
                    .map(|(k, v)| (*k, *v))
                    .collect();
                subs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
                subs.truncate(5);

                write_safe_text(
                    sheet,
                    row,
                    0,
                    &format!(
                        "Colonia Top #{}: {} ({} OTs ejecutadas)",
                        rank + 1,
                        col_item.colonia,
                        col_item.executed_count
                    ),
                    &styles.meta_label,
                )?;
                for c in 1..5u16 {
                    sheet
                        .write_blank(row, c, &styles.meta_label)
                        .map_err(|e| format!("sub label fill: {e}"))?;
                }
                row += 1;

                let sub_hdr = row;
                let sub_first = sub_hdr + 1;
                let mut cur_sub = sub_first;
                for (sidx, (utype, ocnt)) in subs.iter().enumerate() {
                    let sys_list = consolidated.systems_for(&cat.code, utype, utype);
                    sheet
                        .write_number_with_format(
                            cur_sub,
                            0,
                            (sidx + 1) as f64,
                            &styles.cell_text_center,
                        )
                        .map_err(|e| format!("sub rank: {e}"))?;
                    write_safe_text(sheet, cur_sub, 1, utype, &styles.cell_text)?;
                    write_safe_text(sheet, cur_sub, 2, &sys_list, &styles.cell_text_wrap)?;
                    sheet
                        .write_number_with_format(cur_sub, 3, *ocnt as f64, &styles.cell_int)
                        .map_err(|e| format!("sub cnt: {e}"))?;
                    let spct = if col_item.executed_count > 0 {
                        (*ocnt as f64) / (col_item.executed_count as f64)
                    } else {
                        0.0
                    };
                    sheet
                        .write_number_with_format(cur_sub, 4, spct, &styles.cell_pct)
                        .map_err(|e| format!("sub pct: {e}"))?;
                    cur_sub += 1;
                }
                build_excel_table(
                    helper,
                    sheet,
                    &format!("subtop_rep_{}", rank + 1),
                    sub_hdr,
                    0,
                    cur_sub - 1,
                    &[
                        "Top",
                        "Tipo ORDEXA",
                        "Tipos Consolidados (Sistemas)",
                        "OTs Ejecutadas",
                        "% en Colonia",
                    ],
                )?;
                row = cur_sub + 1;
            }
            row += 1;
        }
    }

    // 6. Top Técnicos Ejecutores en la categoría (si tiene permiso de técnicos)
    if input.can_view_techs {
        let top_techs = build_top_executed_techs(&mut executed_orders, 10);
        write_section_heading(
            sheet,
            &mut row,
            styles,
            &format!("6. Top Técnicos en {} (Ejecutadas)", cat.display_name),
            None,
            5,
        )?;
        let _ = write_tech_ranking_table(
            helper,
            sheet,
            &mut row,
            styles,
            &top_techs,
            TechRankingSpec {
                prefix: &format!("techs_{}", cat.code),
                total_executed_cat: total_cat_exec,
                empty_msg: "Sin técnicos con OTs ejecutadas en esta categoría",
            },
        )?;
        row += 1;
    }

    // 7. Distribución Operativa por Empresas / Proveedores
    write_section_heading(
        sheet,
        &mut row,
        styles,
        &format!("7. Distribución Operativa por Empresa / Proveedor — {}", cat.display_name),
        Some("Empresas/proveedores según técnico asignado o ejecutor. Las OTs abiertas sin asignar, anuladas sin técnico o pendientes de homologar se listan al final para cuadrar el total."),
        6,
    )?;
    let mut comp_map: HashMap<String, BucketCounts> = HashMap::new();
    for c_name in &input.contractors {
        comp_map.entry(c_name.clone()).or_default();
    }
    for o in &cat_orders {
        comp_map
            .entry(o.contractor_name.clone())
            .or_default()
            .add_status(&o.status_bucket);
    }
    let is_unassigned_contractor_bucket = |name: &str| {
        matches!(
            name,
            "Sin Técnico / Sin Asignar"
                | "Sin Empresa (Técnico sin vincular)"
                | "Sin Empresa Asignada"
        )
    };
    let mut comp_rows: Vec<(String, BucketCounts)> = comp_map.into_iter().collect();
    comp_rows.sort_by(|a, b| {
        is_unassigned_contractor_bucket(&a.0)
            .cmp(&is_unassigned_contractor_bucket(&b.0))
            .then_with(|| b.1.total().cmp(&a.1.total()))
            .then_with(|| b.1.executed.cmp(&a.1.executed))
            .then_with(|| a.0.to_uppercase().cmp(&b.0.to_uppercase()))
    });

    let comp_hdr = row;
    let comp_first = comp_hdr + 1;
    let mut cur_comp = comp_first;
    if comp_rows.is_empty() {
        write_safe_text(
            sheet,
            cur_comp,
            0,
            "Sin empresas configuradas",
            &styles.cell_placeholder,
        )?;
        write_bucket_count_row(sheet, cur_comp, 1, BucketCounts::default(), styles)?;
        cur_comp += 1;
    } else {
        for (cname, ccounts) in comp_rows {
            write_safe_text(sheet, cur_comp, 0, &cname, &styles.cell_text)?;
            write_bucket_count_row(sheet, cur_comp, 1, ccounts, styles)?;
            cur_comp += 1;
        }
    }
    let comp_last = cur_comp - 1;
    build_excel_table(
        helper,
        sheet,
        &format!("emp_{}", cat.code),
        comp_hdr,
        0,
        comp_last,
        &[
            "Empresa / Proveedor",
            "Generadas",
            "Abiertas",
            "Ejecutadas",
            "Anuladas",
            "% Efectividad",
            "% Resolución",
        ],
    )?;
    write_bucket_totals_row(sheet, cur_comp, comp_first, comp_last, 1, 1, styles)?;
    row = cur_comp + 2;

    // 8. Órdenes Anuladas de la Categoría
    let mut canceled_orders: Vec<&ExportOrderRecord> = cat_orders
        .iter()
        .copied()
        .filter(|o| o.status_bucket == "ANULADA")
        .collect();
    canceled_orders.sort_by(|a, b| {
        b.start_date
            .cmp(&a.start_date)
            .then_with(|| a.sequential.cmp(&b.sequential))
    });
    write_section_heading(
        sheet,
        &mut row,
        styles,
        &format!(
            "8. Órdenes Anuladas en {} — {} registro(s)",
            cat.display_name,
            canceled_orders.len()
        ),
        Some("Incluye Tipo ORDEXA y Tipos Consolidados (Sistemas). La columna Observación queda en blanco para el motivo."),
        11,
    )?;
    write_order_detail_table(
        helper,
        sheet,
        &mut row,
        styles,
        &canceled_orders,
        OrderDetailTableSpec {
            prefix: &format!("anuladas_{}", cat.code),
            empty_msg: "Sin órdenes anuladas en esta categoría",
            date_end_col_hdr: "Fecha Anulación / Cierre",
            days_col_hdr: "Días Transcurridos",
            cancel_flag,
        },
        consolidated,
    )?;
    row += 1;

    // 9. Órdenes por Garantía (si tiene permiso de garantías)
    if input.can_view_warranties {
        let cat_warranties: Vec<&ExportWarrantyRecord> = input
            .warranties
            .iter()
            .filter(|w| {
                if cat.code == "GARANTIA_DE_SERVICIOS" {
                    true
                } else {
                    w.prev_cat_code == cat.code
                }
            })
            .collect();

        let confirmed = cat_warranties
            .iter()
            .filter(|w| w.audit_status == "Confirmada" || w.audit_status == "Garantía Oculta Confirmada")
            .count();
        let pending = cat_warranties
            .iter()
            .filter(|w| w.audit_status == "Pendiente / Sin Revisar")
            .count();

        write_section_heading(
            sheet,
            &mut row,
            styles,
            &format!(
                "9. Órdenes por Garantía Asociadas a {} — {} caso(s) ({} confirmadas · {} pendientes)",
                cat.display_name,
                cat_warranties.len(),
                confirmed,
                pending
            ),
            Some("La columna Observación conserva las notas de auditoría registradas o queda en blanco para documentar la causa de garantía."),
            14,
        )?;
        write_warranty_detail_table(
            helper,
            sheet,
            &mut row,
            styles,
            &format!("garantias_{}", cat.code),
            &cat_warranties,
            "Sin órdenes de garantía asociadas a esta categoría en el período",
        )?;
    }

    finalize_sheet_layout(
        sheet,
        &[
            (0, 18.0),
            (1, 24.0),
            (5, 22.0),
            (6, 26.0),
            (7, 26.0),
            (9, 24.0),
            (10, 32.0),
            (11, 32.0),
        ],
    )?;

    Ok(CategorySheetRef {
        cat_code: cat.code.clone(),
        display_name: cat.display_name.clone(),
        sheet_name,
        unified_first_row: uni_first,
        unified_last_row: uni_last,
        react_first_row: react_first,
        react_last_row: react_last,
        top_col_first_row: col_first,
        top_col_last_row: col_last,
        comp_first_row: comp_first,
        comp_last_row: comp_last,
    })
}

#[derive(Clone)]
struct RankedTechRow {
    tech_name: String,
    contractor_name: String,
    base_name: String,
    executed_count: i64,
}

fn build_top_executed_techs(
    orders: &mut [&ExportOrderRecord],
    limit: usize,
) -> Vec<RankedTechRow> {
    struct Acc<'a> {
        tech_name: String,
        contractor_counts: HashMap<&'a str, i64>,
        base_counts: HashMap<&'a str, i64>,
        count: i64,
    }
    let mut map: HashMap<String, Acc<'_>> = HashMap::new();
    for o in orders.iter() {
        let key = o
            .tech_id
            .map(|id| format!("id:{}", id))
            .unwrap_or_else(|| format!("name:{}", o.tech_name.trim().to_uppercase()));
        let entry = map.entry(key).or_insert_with(|| Acc {
            tech_name: o.tech_name.clone(),
            contractor_counts: HashMap::new(),
            base_counts: HashMap::new(),
            count: 0,
        });
        entry.count += 1;
        *entry
            .contractor_counts
            .entry(o.contractor_name.as_str())
            .or_insert(0) += 1;
        *entry.base_counts.entry(o.base_name.as_str()).or_insert(0) += 1;
    }

    let mut ranked: Vec<RankedTechRow> = map
        .into_values()
        .map(|a| RankedTechRow {
            tech_name: a.tech_name,
            contractor_name: a
                .contractor_counts
                .iter()
                .max_by(|x, y| x.1.cmp(y.1).then_with(|| y.0.cmp(x.0)))
                .map(|(k, _)| (*k).to_string())
                .unwrap_or_else(|| "Sin Empresa Asignada".to_string()),
            base_name: a
                .base_counts
                .iter()
                .max_by(|x, y| x.1.cmp(y.1).then_with(|| y.0.cmp(x.0)))
                .map(|(k, _)| (*k).to_string())
                .unwrap_or_else(|| "—".to_string()),
            executed_count: a.count,
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.executed_count
            .cmp(&a.executed_count)
            .then_with(|| a.tech_name.to_uppercase().cmp(&b.tech_name.to_uppercase()))
    });
    ranked.truncate(limit);
    ranked
}

struct TechRankingSpec<'a> {
    prefix: &'a str,
    total_executed_cat: i64,
    empty_msg: &'a str,
}

fn write_tech_ranking_table(
    helper: &mut WorkbookHelper,
    sheet: &mut Worksheet,
    row: &mut u32,
    styles: &WorkbookStyles,
    rows: &[RankedTechRow],
    spec: TechRankingSpec<'_>,
) -> Result<(u32, u32), String> {
    let hdr_row = *row;
    let first_data = hdr_row + 1;
    let mut cur = first_data;

    if rows.is_empty() {
        write_safe_text(sheet, cur, 0, spec.empty_msg, &styles.cell_placeholder)?;
        write_safe_text(sheet, cur, 1, "—", &styles.cell_text)?;
        write_safe_text(sheet, cur, 2, "—", &styles.cell_text)?;
        write_safe_text(sheet, cur, 3, "—", &styles.cell_text)?;
        sheet
            .write_number_with_format(cur, 4, 0.0, &styles.cell_int)
            .map_err(|e| format!("tech zero: {e}"))?;
        sheet
            .write_number_with_format(cur, 5, 0.0, &styles.cell_pct)
            .map_err(|e| format!("tech zero pct: {e}"))?;
        cur += 1;
    } else {
        for (idx, tr) in rows.iter().enumerate() {
            sheet
                .write_number_with_format(cur, 0, (idx + 1) as f64, &styles.cell_text_center)
                .map_err(|e| format!("tech rank: {e}"))?;
            write_safe_text(sheet, cur, 1, &tr.tech_name, &styles.cell_text)?;
            write_safe_text(sheet, cur, 2, &tr.contractor_name, &styles.cell_text)?;
            write_safe_text(sheet, cur, 3, &tr.base_name, &styles.cell_text)?;
            sheet
                .write_number_with_format(cur, 4, tr.executed_count as f64, &styles.cell_int)
                .map_err(|e| format!("tech cnt: {e}"))?;
            let pct = if spec.total_executed_cat > 0 {
                (tr.executed_count as f64) / (spec.total_executed_cat as f64)
            } else {
                0.0
            };
            sheet
                .write_number_with_format(cur, 5, pct, &styles.cell_pct)
                .map_err(|e| format!("tech pct: {e}"))?;
            cur += 1;
        }
    }

    let last_data = cur - 1;
    build_excel_table(
        helper,
        sheet,
        spec.prefix,
        hdr_row,
        0,
        last_data,
        &[
            "Top",
            "Técnico",
            "Empresa / Proveedor",
            "Base Principal",
            "OTs Ejecutadas",
            "% Participación",
        ],
    )?;

    write_safe_text(sheet, cur, 0, "TOTAL TOP", &styles.total_label)?;
    for c in 1..4u16 {
        sheet
            .write_blank(cur, c, &styles.total_label)
            .map_err(|e| format!("tech total blank: {e}"))?;
    }
    sheet
        .write_formula_with_format(
            cur,
            4,
            Formula::new(format!("=SUM(E{}:E{})", first_data + 1, last_data + 1)),
            &styles.total_int,
        )
        .map_err(|e| format!("tech total sum: {e}"))?;
    sheet
        .write_formula_with_format(
            cur,
            5,
            Formula::new(format!("=SUM(F{}:F{})", first_data + 1, last_data + 1)),
            &styles.total_pct,
        )
        .map_err(|e| format!("tech total pct: {e}"))?;
    *row = cur + 2;
    Ok((first_data, last_data))
}

fn write_warranty_detail_table(
    helper: &mut WorkbookHelper,
    sheet: &mut Worksheet,
    row: &mut u32,
    styles: &WorkbookStyles,
    prefix: &str,
    items: &[&ExportWarrantyRecord],
    empty_msg: &str,
) -> Result<(), String> {
    let hdr_row = *row;
    let first_data = hdr_row + 1;
    let mut cur = first_data;

    if items.is_empty() {
        write_safe_text(sheet, cur, 0, empty_msg, &styles.cell_placeholder)?;
        for c in 1..15u16 {
            sheet
                .write_blank(cur, c, &styles.cell_placeholder)
                .map_err(|e| format!("war empty: {e}"))?;
        }
        cur += 1;
    } else {
        for w in items {
            write_safe_text(sheet, cur, 0, &w.prev_date, &styles.cell_text_center)?;
            write_safe_text(sheet, cur, 1, &w.prev_ticket, &styles.cell_text_center)?;
            write_safe_text(sheet, cur, 2, &w.prev_tech, &styles.cell_text)?;
            write_safe_text(sheet, cur, 3, &w.curr_date, &styles.cell_text_center)?;
            write_safe_text(sheet, cur, 4, &w.curr_ticket, &styles.cell_text_center)?;
            write_safe_text(sheet, cur, 5, &w.curr_unified_type, &styles.cell_text)?;
            write_safe_text(
                sheet,
                cur,
                6,
                if w.curr_consolidated_systems.is_empty() {
                    &w.curr_order_type
                } else {
                    &w.curr_consolidated_systems
                },
                &styles.cell_text_wrap,
            )?;
            if let Some(days) = w.days_between {
                sheet
                    .write_number_with_format(cur, 7, days as f64, &styles.cell_int)
                    .map_err(|e| format!("war days: {e}"))?;
            } else {
                write_safe_text(sheet, cur, 7, "—", &styles.cell_text_center)?;
            }
            write_safe_text(sheet, cur, 8, &w.customer_code, &styles.cell_text_center)?;
            write_safe_text(sheet, cur, 9, &w.customer_name, &styles.cell_text)?;
            write_safe_text(sheet, cur, 10, &w.colonia_or_base, &styles.cell_text)?;
            write_safe_text(sheet, cur, 11, &w.curr_tech, &styles.cell_text)?;
            write_safe_text(sheet, cur, 12, &w.rule_or_suspect, &styles.cell_text)?;
            write_safe_text(sheet, cur, 13, &w.audit_status, &styles.cell_text_center)?;
            write_safe_text(sheet, cur, 14, &w.audit_notes, &styles.cell_blank_note)?;
            cur += 1;
        }
    }

    build_excel_table(
        helper,
        sheet,
        prefix,
        hdr_row,
        0,
        cur - 1,
        &[
            "Fecha OT Previa",
            "Ticket Previo",
            "Técnico Previo",
            "Fecha Garantía",
            "Ticket Garantía",
            "Tipo Garantía (ORDEXA)",
            "Tipos Consolidados (Sistemas)",
            "Días entre OTs",
            "Código Cliente",
            "Nombre del Cliente",
            "Barrio / Colonia (Base)",
            "Técnico Atiende Garantía",
            "Regla / Motivo Detectado",
            "Estado Auditoría",
            "Observación",
        ],
    )?;
    *row = cur + 1;
    Ok(())
}

fn write_canceled_sheet(
    workbook: &mut Workbook,
    helper: &mut WorkbookHelper,
    styles: &WorkbookStyles,
    input: &DashboardWorkbookInput,
    consolidated: &ConsolidatedLookup,
) -> Result<(), String> {
    let sheet_name = helper.unique_sheet_name("Anuladas y Rechazadas");
    let sheet = workbook.add_worksheet();
    sheet
        .set_name(&sheet_name)
        .map_err(|e| format!("canceled sheet name: {e}"))?;

    let mut canceled_orders: Vec<&ExportOrderRecord> = input
        .orders
        .iter()
        .filter(|o| o.status_bucket == "ANULADA")
        .collect();
    canceled_orders.sort_by(|a, b| {
        b.start_date
            .cmp(&a.start_date)
            .then_with(|| b.wait_days.cmp(&a.wait_days))
            .then_with(|| a.sequential.cmp(&b.sequential))
    });

    let mut row = write_sheet_banner(
        sheet,
        styles,
        "ORDEXA — ÓRDENES ANULADAS Y RECHAZADAS",
        "Resumen por categoría, desglose por Tipo ORDEXA y Sistemas, tabla SLA (0 a 10 días y > 10 días) y detalle completo del 100% de OTs anuladas o rechazadas.",
        input,
        15,
    )?;

    // Conteo por categoría (Generadas vs Anuladas)
    let mut cat_gen_map: HashMap<&str, i64> = HashMap::new();
    let mut cat_canc_map: HashMap<&str, i64> = HashMap::new();
    for o in &input.orders {
        *cat_gen_map.entry(o.cat_code.as_str()).or_insert(0) += 1;
        if o.status_bucket == "ANULADA" {
            *cat_canc_map.entry(o.cat_code.as_str()).or_insert(0) += 1;
        }
    }

    // 1. Resumen por Categoría Operativa
    write_section_heading(
        sheet,
        &mut row,
        styles,
        &format!(
            "1. Balance de Órdenes Anuladas / Rechazadas por Categoría — {} registro(s)",
            canceled_orders.len()
        ),
        Some("Muestra la tasa de anulación sobre el total generado en cada categoría operativa."),
        4,
    )?;
    let cat_hdr = row;
    let cat_first = cat_hdr + 1;
    let cat_last = if input.categories.is_empty() {
        cat_first
    } else {
        cat_first + (input.categories.len() as u32) - 1
    };
    let cat_tot_row = cat_last + 1;
    let tot_canc_cell = format!("$C${}", cat_tot_row + 1);

    if input.categories.is_empty() {
        write_safe_text(
            sheet,
            cat_first,
            0,
            "Sin categorías configuradas",
            &styles.cell_placeholder,
        )?;
        sheet
            .write_number_with_format(cat_first, 1, 0.0, &styles.cell_int)
            .map_err(|e| format!("canc cat gen empty: {e}"))?;
        sheet
            .write_number_with_format(cat_first, 2, 0.0, &styles.cell_int)
            .map_err(|e| format!("canc cat cnt empty: {e}"))?;
        sheet
            .write_number_with_format(cat_first, 3, 0.0, &styles.cell_pct)
            .map_err(|e| format!("canc cat rate empty: {e}"))?;
        sheet
            .write_number_with_format(cat_first, 4, 0.0, &styles.cell_pct)
            .map_err(|e| format!("canc cat share empty: {e}"))?;
    } else {
        for (idx, cat) in input.categories.iter().enumerate() {
            let cur = cat_first + (idx as u32);
            let r1 = cur + 1;
            let gen_cnt = cat_gen_map.get(cat.code.as_str()).copied().unwrap_or(0);
            let canc_cnt = cat_canc_map.get(cat.code.as_str()).copied().unwrap_or(0);
            write_safe_text(sheet, cur, 0, &cat.display_name, &styles.cell_text)?;
            sheet
                .write_number_with_format(cur, 1, gen_cnt as f64, &styles.cell_int)
                .map_err(|e| format!("canc cat gen: {e}"))?;
            sheet
                .write_number_with_format(cur, 2, canc_cnt as f64, &styles.cell_int)
                .map_err(|e| format!("canc cat cnt: {e}"))?;
            sheet
                .write_formula_with_format(
                    cur,
                    3,
                    Formula::new(format!("=IF(B{r1}>0,C{r1}/B{r1},0)")),
                    &styles.cell_pct,
                )
                .map_err(|e| format!("canc cat rate: {e}"))?;
            sheet
                .write_formula_with_format(
                    cur,
                    4,
                    Formula::new(format!("=IF({tot_canc_cell}>0,C{r1}/{tot_canc_cell},0)")),
                    &styles.cell_pct,
                )
                .map_err(|e| format!("canc cat share: {e}"))?;
        }
    }
    build_excel_table(
        helper,
        sheet,
        "anuladas_cats",
        cat_hdr,
        0,
        cat_last,
        &[
            "Categoría Operativa",
            "Generadas en Categoría",
            "Anuladas / Rechazadas",
            "% Tasa de Anulación",
            "% sobre Total Anuladas",
        ],
    )?;
    write_safe_text(sheet, cat_tot_row, 0, "TOTAL GENERAL", &styles.total_label)?;
    let cfr1 = cat_first + 1;
    let clr1 = cat_last + 1;
    let ctr1 = cat_tot_row + 1;
    sheet
        .write_formula_with_format(
            cat_tot_row,
            1,
            Formula::new(format!("=SUM(B{cfr1}:B{clr1})")),
            &styles.total_int,
        )
        .map_err(|e| format!("canc tot gen: {e}"))?;
    sheet
        .write_formula_with_format(
            cat_tot_row,
            2,
            Formula::new(format!("=SUM(C{cfr1}:C{clr1})")),
            &styles.total_int,
        )
        .map_err(|e| format!("canc tot cnt: {e}"))?;
    sheet
        .write_formula_with_format(
            cat_tot_row,
            3,
            Formula::new(format!("=IF(B{ctr1}>0,C{ctr1}/B{ctr1},0)")),
            &styles.total_pct,
        )
        .map_err(|e| format!("canc tot rate: {e}"))?;
    sheet
        .write_formula_with_format(
            cat_tot_row,
            4,
            Formula::new(format!("=IF(C{ctr1}>0,SUM(E{cfr1}:E{clr1}),0)")),
            &styles.total_pct,
        )
        .map_err(|e| format!("canc tot share: {e}"))?;
    row = cat_tot_row + 2;

    // 2. Desglose por Tipo Unificado ORDEXA vs Tipos Consolidados (Sistemas)
    let cat_name_map: HashMap<&str, &str> = input
        .categories
        .iter()
        .map(|c| (c.code.as_str(), c.display_name.as_str()))
        .collect();
    struct CancTypeAgg {
        cat_code: String,
        cat_label: String,
        unified_type: String,
        count: i64,
        raw_types: BTreeSet<String>,
    }
    let mut ctype_map: HashMap<(String, String), CancTypeAgg> = HashMap::new();
    for o in &canceled_orders {
        let cat_u = o.cat_code.to_uppercase();
        let uni_u = o.unified_type.trim().to_uppercase();
        let cat_lbl = cat_name_map
            .get(o.cat_code.as_str())
            .copied()
            .unwrap_or(o.cat_code.as_str())
            .to_string();
        let entry = ctype_map.entry((cat_u, uni_u)).or_insert_with(|| CancTypeAgg {
            cat_code: o.cat_code.clone(),
            cat_label: cat_lbl,
            unified_type: o.unified_type.clone(),
            count: 0,
            raw_types: BTreeSet::new(),
        });
        entry.count += 1;
        entry.raw_types.insert(o.order_type.clone());
    }
    let mut ctype_rows: Vec<CancTypeAgg> = ctype_map.into_values().collect();
    ctype_rows.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.cat_label.cmp(&b.cat_label))
            .then_with(|| a.unified_type.cmp(&b.unified_type))
    });

    write_section_heading(
        sheet,
        &mut row,
        styles,
        "2. Desglose de Anuladas / Rechazadas por Tipo Unificado ORDEXA",
        Some("Consolida las anulaciones por Tipo ORDEXA junto a los tipos equivalentes en sistemas externos."),
        4,
    )?;
    let ct_hdr = row;
    let ct_first = ct_hdr + 1;
    let ct_last = if ctype_rows.is_empty() {
        ct_first
    } else {
        ct_first + (ctype_rows.len() as u32) - 1
    };
    let ct_tot_row = ct_last + 1;
    let ct_tot_cell = format!("$D${}", ct_tot_row + 1);

    if ctype_rows.is_empty() {
        write_safe_text(
            sheet,
            ct_first,
            0,
            "Sin órdenes anuladas o rechazadas en el período",
            &styles.cell_placeholder,
        )?;
        write_safe_text(sheet, ct_first, 1, "—", &styles.cell_text)?;
        write_safe_text(sheet, ct_first, 2, "—", &styles.cell_text)?;
        sheet
            .write_number_with_format(ct_first, 3, 0.0, &styles.cell_int)
            .map_err(|e| format!("canc type zero: {e}"))?;
        sheet
            .write_number_with_format(ct_first, 4, 0.0, &styles.cell_pct)
            .map_err(|e| format!("canc type zero pct: {e}"))?;
    } else {
        for (idx, item) in ctype_rows.iter().enumerate() {
            let cur = ct_first + (idx as u32);
            let r1 = cur + 1;
            let sys_txt = consolidated.systems_for(&item.cat_code, &item.unified_type, "");
            let sys_display = if sys_txt.is_empty() {
                item.raw_types.iter().cloned().collect::<Vec<_>>().join(", ")
            } else {
                sys_txt
            };
            write_safe_text(sheet, cur, 0, &item.cat_label, &styles.cell_text)?;
            write_safe_text(sheet, cur, 1, &item.unified_type, &styles.cell_text)?;
            write_safe_text(sheet, cur, 2, &sys_display, &styles.cell_text_wrap)?;
            sheet
                .write_number_with_format(cur, 3, item.count as f64, &styles.cell_int)
                .map_err(|e| format!("canc type cnt: {e}"))?;
            sheet
                .write_formula_with_format(
                    cur,
                    4,
                    Formula::new(format!("=IF({ct_tot_cell}>0,D{r1}/{ct_tot_cell},0)")),
                    &styles.cell_pct,
                )
                .map_err(|e| format!("canc type pct: {e}"))?;
        }
    }
    build_excel_table(
        helper,
        sheet,
        "anuladas_tipos",
        ct_hdr,
        0,
        ct_last,
        &[
            "Categoría",
            "Tipo ORDEXA",
            "Tipos Consolidados (Sistemas)",
            "Anuladas / Rechazadas",
            "% sobre Anuladas",
        ],
    )?;
    write_safe_text(sheet, ct_tot_row, 0, "TOTAL GENERAL", &styles.total_label)?;
    sheet
        .write_blank(ct_tot_row, 1, &styles.total_label)
        .map_err(|e| format!("canc type tot b1: {e}"))?;
    sheet
        .write_blank(ct_tot_row, 2, &styles.total_label)
        .map_err(|e| format!("canc type tot b2: {e}"))?;
    sheet
        .write_formula_with_format(
            ct_tot_row,
            3,
            Formula::new(format!("=SUM(D{}:D{})", ct_first + 1, ct_last + 1)),
            &styles.total_int,
        )
        .map_err(|e| format!("canc type tot sum: {e}"))?;
    sheet
        .write_formula_with_format(
            ct_tot_row,
            4,
            Formula::new(format!(
                "=IF(D{}>0,SUM(E{}:E{}),0)",
                ct_tot_row + 1,
                ct_first + 1,
                ct_last + 1
            )),
            &styles.total_pct,
        )
        .map_err(|e| format!("canc type tot pct: {e}"))?;
    row = ct_tot_row + 2;

    // 3. Tabla SLA de 0 a 10 días y > 10 días para Anuladas / Rechazadas
    write_section_heading(
        sheet,
        &mut row,
        styles,
        "3. Tabla SLA — Órdenes Anuladas / Rechazadas (0 a 10 días y > 10 días)",
        Some("Días transcurridos desde la creación de la OT hasta su anulación, rechazo o cierre."),
        4,
    )?;
    let _ = write_sla_reaction_table(
        helper,
        sheet,
        &mut row,
        styles,
        &canceled_orders,
        SlaTableSpec {
            prefix: "sla_anuladas",
            time_col_hdr: "Tiempo SLA",
            pct_col_hdr: "% sobre Anuladas",
            total_label: "TOTAL ANULADAS / RECHAZADAS",
        },
    )?;

    // 4. Listado completo (100%) de todas las órdenes anuladas / rechazadas con Observación
    write_section_heading(
        sheet,
        &mut row,
        styles,
        &format!(
            "4. Listado Total de Órdenes Anuladas / Rechazadas — {} registro(s)",
            canceled_orders.len()
        ),
        Some("Incluye el 100% de las órdenes anuladas/rechazadas bajo los filtros actuales. La columna Observación queda en blanco para auditoría."),
        15,
    )?;
    let det_hdr = row;
    let det_first = det_hdr + 1;
    let mut cur_d = det_first;
    if canceled_orders.is_empty() {
        write_safe_text(
            sheet,
            cur_d,
            0,
            "Sin órdenes anuladas o rechazadas bajo los filtros activos",
            &styles.cell_placeholder,
        )?;
        for c in 1..16u16 {
            sheet
                .write_blank(cur_d, c, &styles.cell_placeholder)
                .map_err(|e| format!("canc det empty: {e}"))?;
        }
        cur_d += 1;
    } else {
        for o in &canceled_orders {
            let cat_lbl = cat_name_map
                .get(o.cat_code.as_str())
                .copied()
                .unwrap_or(o.cat_code.as_str());
            let sys_list = consolidated.systems_for(&o.cat_code, &o.unified_type, &o.order_type);
            write_safe_text(
                sheet,
                cur_d,
                0,
                &o.start_date.format("%Y-%m-%d").to_string(),
                &styles.cell_text_center,
            )?;
            write_safe_text(
                sheet,
                cur_d,
                1,
                &o.end_date.format("%Y-%m-%d").to_string(),
                &styles.cell_text_center,
            )?;
            sheet
                .write_number_with_format(cur_d, 2, o.wait_days as f64, &styles.cell_int)
                .map_err(|e| format!("canc sla days: {e}"))?;
            write_safe_text(sheet, cur_d, 3, cat_lbl, &styles.cell_text)?;
            write_safe_text(sheet, cur_d, 4, &o.status_label, &styles.cell_text_center)?;
            write_safe_text(sheet, cur_d, 5, &o.customer_code, &styles.cell_text_center)?;
            write_safe_text(sheet, cur_d, 6, &o.sequential, &styles.cell_text_center)?;
            write_safe_text(sheet, cur_d, 7, &o.unified_type, &styles.cell_text)?;
            write_safe_text(sheet, cur_d, 8, &sys_list, &styles.cell_text_wrap)?;
            write_safe_text(sheet, cur_d, 9, &o.customer_name, &styles.cell_text)?;
            write_safe_text(sheet, cur_d, 10, &o.sector_name, &styles.cell_text)?;
            write_safe_text(sheet, cur_d, 11, &o.colonia, &styles.cell_text)?;
            write_safe_text(sheet, cur_d, 12, &o.address_detail, &styles.cell_text_wrap)?;
            write_safe_text(sheet, cur_d, 13, &o.tech_name, &styles.cell_text)?;
            write_safe_text(sheet, cur_d, 14, &o.contractor_name, &styles.cell_text)?;
            sheet
                .write_string_with_format(cur_d, 15, "", &styles.cell_blank_note)
                .map_err(|e| format!("canc blank obs: {e}"))?;
            cur_d += 1;
        }
    }
    build_excel_table(
        helper,
        sheet,
        "anuladas_detalle_total",
        det_hdr,
        0,
        cur_d - 1,
        &[
            "Fecha OT",
            "Fecha Anulación / Cierre",
            "Días SLA",
            "Categoría",
            "Estado Origen",
            "Código Cliente",
            "Ticket",
            "Tipo ORDEXA",
            "Tipos Consolidados (Sistemas)",
            "Nombre del Cliente",
            "Zona / Sector",
            "Barrio / Colonia",
            "Dirección",
            "Técnico Asignado",
            "Empresa / Proveedor",
            "Observación",
        ],
    )?;

    finalize_sheet_layout(
        sheet,
        &[
            (0, 16.0),
            (1, 22.0),
            (3, 18.0),
            (4, 18.0),
            (7, 22.0),
            (8, 26.0),
            (9, 26.0),
            (11, 24.0),
            (12, 32.0),
            (13, 22.0),
            (14, 22.0),
            (15, 34.0),
        ],
    )
}

fn write_technicians_sheet(
    workbook: &mut Workbook,
    helper: &mut WorkbookHelper,
    styles: &WorkbookStyles,
    input: &DashboardWorkbookInput,
) -> Result<TechsSheetRef, String> {
    let sheet_name = helper.unique_sheet_name("Técnicos");
    let sheet = workbook.add_worksheet();
    sheet
        .set_name(&sheet_name)
        .map_err(|e| format!("tech sheet name: {e}"))?;

    let mut row = write_sheet_banner(
        sheet,
        styles,
        "ORDEXA — RANKING TOP 10 DE TÉCNICOS",
        "Desempeño por categoría operativa: Top 10 Instalaciones, Top 10 Reparaciones y Top 10 Órdenes de Garantía.",
        input,
        6,
    )?;

    // Top 10 Instalaciones
    let mut inst_exec: Vec<&ExportOrderRecord> = input
        .orders
        .iter()
        .filter(|o| o.cat_code == "INSTALACION" && o.status_bucket == "EJECUTADA")
        .collect();
    let inst_total = inst_exec.len() as i64;
    let inst_top = build_top_executed_techs(&mut inst_exec, 10);
    write_section_heading(
        sheet,
        &mut row,
        styles,
        "1. Top 10 Técnicos — Instalaciones (Ejecutadas)",
        None,
        5,
    )?;
    let (inst_first_row, inst_last_row) = write_tech_ranking_table(
        helper,
        sheet,
        &mut row,
        styles,
        &inst_top,
        TechRankingSpec {
            prefix: "top10_tech_inst",
            total_executed_cat: inst_total,
            empty_msg: "Sin instalaciones ejecutadas en el período",
        },
    )?;

    // Top 10 Reparaciones
    let mut rep_exec: Vec<&ExportOrderRecord> = input
        .orders
        .iter()
        .filter(|o| o.cat_code == "REPARACION" && o.status_bucket == "EJECUTADA")
        .collect();
    let rep_total = rep_exec.len() as i64;
    let rep_top = build_top_executed_techs(&mut rep_exec, 10);
    write_section_heading(
        sheet,
        &mut row,
        styles,
        "2. Top 10 Técnicos — Reparaciones (Ejecutadas)",
        None,
        5,
    )?;
    let (rep_first_row, rep_last_row) = write_tech_ranking_table(
        helper,
        sheet,
        &mut row,
        styles,
        &rep_top,
        TechRankingSpec {
            prefix: "top10_tech_rep",
            total_executed_cat: rep_total,
            empty_msg: "Sin reparaciones ejecutadas en el período",
        },
    )?;

    // Top 10 Órdenes de Garantía
    struct WarTechAcc {
        tech_name: String,
        contractor_name: String,
        audit_generated: i64,
        catalog_executed: i64,
    }
    let mut war_map: HashMap<String, WarTechAcc> = HashMap::new();
    for o in &input.orders {
        if o.cat_code == "GARANTIA_DE_SERVICIOS" && o.status_bucket == "EJECUTADA" {
            let key = o
                .tech_id
                .map(|id| format!("id:{}", id))
                .unwrap_or_else(|| format!("name:{}", o.tech_name.trim().to_uppercase()));
            let entry = war_map.entry(key).or_insert_with(|| WarTechAcc {
                tech_name: o.tech_name.clone(),
                contractor_name: o.contractor_name.clone(),
                audit_generated: 0,
                catalog_executed: 0,
            });
            entry.catalog_executed += 1;
        }
    }
    if input.can_view_warranties {
        for ti in &input.warranty_tech_impacts {
            let entry = war_map
                .entry(ti.tech_key.clone())
                .or_insert_with(|| WarTechAcc {
                    tech_name: ti.tech_name.clone(),
                    contractor_name: ti.contractor_name.clone(),
                    audit_generated: 0,
                    catalog_executed: 0,
                });
            entry.audit_generated += ti.confirmed_plus_hidden;
        }
    }

    let mut war_ranked: Vec<WarTechAcc> = war_map
        .into_values()
        .filter(|w| (w.audit_generated + w.catalog_executed) > 0)
        .collect();
    war_ranked.sort_by(|a, b| {
        (b.audit_generated + b.catalog_executed)
            .cmp(&(a.audit_generated + a.catalog_executed))
            .then_with(|| b.audit_generated.cmp(&a.audit_generated))
            .then_with(|| a.tech_name.to_uppercase().cmp(&b.tech_name.to_uppercase()))
    });
    war_ranked.truncate(10);

    write_section_heading(
        sheet,
        &mut row,
        styles,
        "3. Top 10 Técnicos — Órdenes de Garantía",
        Some("Integra garantías originadas/confirmadas en auditoría y OTs ejecutadas en categoría Garantía de Servicios."),
        5,
    )?;
    let war_hdr = row;
    let war_first = war_hdr + 1;
    let mut cur_w = war_first;
    if war_ranked.is_empty() {
        write_safe_text(
            sheet,
            cur_w,
            0,
            "Sin órdenes de garantía registradas para técnicos en el período",
            &styles.cell_placeholder,
        )?;
        write_safe_text(sheet, cur_w, 1, "—", &styles.cell_text)?;
        write_safe_text(sheet, cur_w, 2, "—", &styles.cell_text)?;
        sheet
            .write_number_with_format(cur_w, 3, 0.0, &styles.cell_int)
            .map_err(|e| format!("war zero 1: {e}"))?;
        sheet
            .write_number_with_format(cur_w, 4, 0.0, &styles.cell_int)
            .map_err(|e| format!("war zero 2: {e}"))?;
        sheet
            .write_number_with_format(cur_w, 5, 0.0, &styles.cell_int)
            .map_err(|e| format!("war zero 3: {e}"))?;
        cur_w += 1;
    } else {
        for (idx, wt) in war_ranked.iter().enumerate() {
            sheet
                .write_number_with_format(cur_w, 0, (idx + 1) as f64, &styles.cell_text_center)
                .map_err(|e| format!("war rank: {e}"))?;
            write_safe_text(sheet, cur_w, 1, &wt.tech_name, &styles.cell_text)?;
            write_safe_text(sheet, cur_w, 2, &wt.contractor_name, &styles.cell_text)?;
            sheet
                .write_number_with_format(cur_w, 3, wt.audit_generated as f64, &styles.cell_int)
                .map_err(|e| format!("war audit: {e}"))?;
            sheet
                .write_number_with_format(cur_w, 4, wt.catalog_executed as f64, &styles.cell_int)
                .map_err(|e| format!("war cat: {e}"))?;
            let r1 = cur_w + 1;
            sheet
                .write_formula_with_format(
                    cur_w,
                    5,
                    Formula::new(format!("=D{r1}+E{r1}")),
                    &styles.cell_int,
                )
                .map_err(|e| format!("war tot: {e}"))?;
            cur_w += 1;
        }
    }
    let war_last = cur_w - 1;
    build_excel_table(
        helper,
        sheet,
        "top10_tech_garantias",
        war_hdr,
        0,
        war_last,
        &[
            "Top",
            "Técnico",
            "Empresa / Proveedor",
            "Garantías Originadas (Auditoría)",
            "OTs Garantía Ejecutadas",
            "Total Garantías",
        ],
    )?;
    write_safe_text(sheet, cur_w, 0, "TOTAL TOP 10", &styles.total_label)?;
    for c in 1..3u16 {
        sheet
            .write_blank(cur_w, c, &styles.total_label)
            .map_err(|e| format!("war total blank: {e}"))?;
    }
    for col in 3..=5u16 {
        let cl = excel_col(col);
        sheet
            .write_formula_with_format(
                cur_w,
                col,
                Formula::new(format!("=SUM({cl}{}:{cl}{})", war_first + 1, war_last + 1)),
                &styles.total_int,
            )
            .map_err(|e| format!("war total sum: {e}"))?;
    }

    finalize_sheet_layout(
        sheet,
        &[(0, 10.0), (1, 28.0), (2, 24.0), (3, 22.0), (4, 20.0), (5, 18.0)],
    )?;

    Ok(TechsSheetRef {
        sheet_name,
        inst_first_row,
        inst_last_row,
        rep_first_row,
        rep_last_row,
    })
}

fn quote_excel_sheet(name: &str) -> String {
    format!("'{}'", name.replace('\'', "''"))
}

struct DashboardSheetRefs<'a> {
    summary: &'a SummarySheetRef,
    categories: &'a [CategorySheetRef],
    techs: Option<&'a TechsSheetRef>,
}

fn populate_dashboard_sheet(
    sheet: &mut Worksheet,
    helper: &mut WorkbookHelper,
    styles: &WorkbookStyles,
    input: &DashboardWorkbookInput,
    refs: DashboardSheetRefs<'_>,
    cancel_flag: &AtomicBool,
) -> Result<(), String> {
    let DashboardSheetRefs {
        summary: summary_ref,
        categories: cat_refs,
        techs: techs_ref,
    } = refs;
    let _ = write_sheet_banner(
        sheet,
        styles,
        "ORDEXA — DASHBOARD EJECUTIVO DE INDICADORES",
        "Tablero visual conectado directamente a las hojas de Resumen, Categorías y Técnicos del libro.",
        input,
        18,
    )?;

    // Cuadrícula visual equilibrada para tarjetas y gráficos lado a lado
    let col_widths: &[(u16, f64)] = &[
        (0, 18.0),
        (1, 13.0),
        (2, 11.0),
        (3, 12.0),
        (4, 12.0),
        (5, 12.0),
        (6, 12.0),
        (7, 12.0),
        (8, 12.0),
        (9, 4.0),
        (10, 13.0),
        (11, 13.0),
        (12, 12.0),
        (13, 12.0),
        (14, 12.0),
        (15, 12.0),
        (16, 12.0),
        (17, 12.0),
        (18, 12.0),
    ];
    for (c, w) in col_widths {
        sheet
            .set_column_width(*c, *w)
            .map_err(|e| format!("dash col width {c}: {e}"))?;
    }

    // Fila 4-5: 6 Tarjetas KPI enlazadas dinámicamente a Resumen
    let sum_q = quote_excel_sheet(&summary_ref.sheet_name);
    let kpi1 = summary_ref.kpi_row + 1;
    let kpi_cards: [(&str, String, bool); 6] = [
        ("Órdenes Generadas", format!("={sum_q}!B{kpi1}"), false),
        ("OTs Ejecutadas", format!("={sum_q}!D{kpi1}"), false),
        ("OTs Abiertas", format!("={sum_q}!C{kpi1}"), false),
        ("OTs Anuladas", format!("={sum_q}!E{kpi1}"), false),
        ("% Efectividad Real", format!("={sum_q}!F{kpi1}"), true),
        ("% Resolución Global", format!("={sum_q}!G{kpi1}"), true),
    ];
    sheet
        .set_row_height(4, 20)
        .map_err(|e| format!("kpi hdr row: {e}"))?;
    sheet
        .set_row_height(5, 28)
        .map_err(|e| format!("kpi val row: {e}"))?;
    for (idx, (label, formula_str, is_pct)) in kpi_cards.iter().enumerate() {
        let c1 = (idx as u16) * 2;
        let c2 = c1 + 1;
        sheet
            .merge_range(4, c1, 4, c2, label, &styles.kpi_card_hdr)
            .map_err(|e| format!("kpi merge hdr: {e}"))?;
        let val_fmt = if *is_pct {
            &styles.kpi_card_pct
        } else {
            &styles.kpi_card_int
        };
        sheet
            .merge_range(5, c1, 5, c2, "", val_fmt)
            .map_err(|e| format!("kpi merge val: {e}"))?;
        sheet
            .write_formula_with_format(5, c1, Formula::new(formula_str.clone()), val_fmt)
            .map_err(|e| format!("kpi formula: {e}"))?;
    }

    // Tabla compacta A8:C12 para alimentar gráfico de Dona Estado Global
    let mut row = 7u32;
    write_section_heading(sheet, &mut row, styles, "Estado Global", None, 2)?;
    let tbl_hdr = row;
    let first_d = tbl_hdr + 1;
    let tot_row = first_d + 3;
    let tot_r1 = tot_row + 1;

    let status_refs = [
        ("Ejecutadas", format!("={sum_q}!D{kpi1}")),
        ("Abiertas", format!("={sum_q}!C{kpi1}")),
        ("Anuladas", format!("={sum_q}!E{kpi1}")),
    ];
    for (offset, (lbl, fstr)) in status_refs.iter().enumerate() {
        let r = first_d + (offset as u32);
        let r1 = r + 1;
        write_safe_text(sheet, r, 0, lbl, &styles.cell_text)?;
        sheet
            .write_formula_with_format(r, 1, Formula::new(fstr.clone()), &styles.cell_int)
            .map_err(|e| format!("dash status val: {e}"))?;
        sheet
            .write_formula_with_format(
                r,
                2,
                Formula::new(format!("=IF($B${tot_r1}>0,B{r1}/$B${tot_r1},0)")),
                &styles.cell_pct,
            )
            .map_err(|e| format!("dash status pct: {e}"))?;
    }
    build_excel_table(
        helper,
        sheet,
        "dash_estados",
        tbl_hdr,
        0,
        first_d + 2,
        &["Estado", "OTs", "%"],
    )?;
    write_safe_text(sheet, tot_row, 0, "Total", &styles.total_label)?;
    sheet
        .write_formula_with_format(
            tot_row,
            1,
            Formula::new(format!("=SUM(B{}:B{})", first_d + 1, first_d + 3)),
            &styles.total_int,
        )
        .map_err(|e| format!("dash status sum: {e}"))?;
    sheet
        .write_formula_with_format(
            tot_row,
            2,
            Formula::new(format!("=IF(B{tot_r1}>0,B{tot_r1}/B{tot_r1},0)")),
            &styles.total_pct,
        )
        .map_err(|e| format!("dash status tot pct: {e}"))?;

    // Gráfico 1: Dona — Estado Global de Órdenes
    let mut chart_status = Chart::new(ChartType::Doughnut);
    chart_status.set_style(2).set_width(500).set_height(315).set_hole_size(52);
    chart_status
        .title()
        .set_name("Distribución Global de Estados de OT");
    chart_status.legend().set_position(ChartLegendPosition::Bottom);
    chart_status
        .add_series()
        .set_name("Estado Global")
        .set_categories(("Dashboard", first_d, 0, first_d + 2, 0))
        .set_values(("Dashboard", first_d, 1, first_d + 2, 1))
        .set_point_colors(&[
            Color::RGB(0x10B981),
            Color::RGB(0x0284C7),
            Color::RGB(0xEF4444),
        ])
        .set_data_label(
            ChartDataLabel::new()
                .show_value()
                .show_percentage(),
        );
    sheet
        .insert_chart(7, 3, &chart_status)
        .map_err(|e| format!("insert chart_status: {e}"))?;

    // Gráfico 2: Columnas — Balance por Categoría Operativa ORDEXA
    let mut chart_cats = Chart::new(ChartType::Column);
    chart_cats.set_style(2).set_width(610).set_height(315);
    chart_cats
        .title()
        .set_name("Órdenes por Categoría Operativa (ORDEXA)");
    chart_cats.legend().set_position(ChartLegendPosition::Bottom);
    let cat_colors = [
        ("Generadas", 1u16, Color::RGB(0x0F2942)),
        ("Ejecutadas", 3u16, Color::RGB(0x10B981)),
        ("Anuladas", 4u16, Color::RGB(0xEF4444)),
    ];
    for (s_name, col_idx, color) in cat_colors {
        chart_cats
            .add_series()
            .set_name(s_name)
            .set_categories((
                summary_ref.sheet_name.as_str(),
                summary_ref.cat_first_row,
                0,
                summary_ref.cat_last_row,
                0,
            ))
            .set_values((
                summary_ref.sheet_name.as_str(),
                summary_ref.cat_first_row,
                col_idx,
                summary_ref.cat_last_row,
                col_idx,
            ))
            .set_format(
                ChartFormat::new().set_solid_fill(ChartSolidFill::new().set_color(color)),
            );
    }
    sheet
        .insert_chart(7, 10, &chart_cats)
        .map_err(|e| format!("insert chart_cats: {e}"))?;

    // Gráfico 3: Lineal — Curva de Tiempos de Reacción (0..>10 días)
    let inst_ref = cat_refs.iter().find(|c| c.cat_code == "INSTALACION");
    let rep_ref = cat_refs.iter().find(|c| c.cat_code == "REPARACION");
    let primary_cat = rep_ref.or_else(|| cat_refs.first());

    if let Some(axis_cat) = inst_ref.or(primary_cat) {
        let mut chart_react = Chart::new(ChartType::Line);
        chart_react.set_style(2).set_width(600).set_height(320);
        chart_react
            .title()
            .set_name("Curva de Tiempos de Reacción (0 a 10 días y >10 días)");
        chart_react.legend().set_position(ChartLegendPosition::Bottom);

        let line_targets: Vec<(&CategorySheetRef, Color)> = match (inst_ref, rep_ref) {
            (Some(i), Some(r)) => vec![
                (i, Color::RGB(0x10B981)),
                (r, Color::RGB(0xF59E0B)),
            ],
            (Some(i), None) => vec![(i, Color::RGB(0x10B981))],
            (None, Some(r)) => vec![(r, Color::RGB(0xF59E0B))],
            (None, None) => vec![(axis_cat, Color::RGB(0x0284C7))],
        };
        for (cref, color) in line_targets {
            chart_react
                .add_series()
                .set_name(cref.display_name.as_str())
                .set_categories((
                    cref.sheet_name.as_str(),
                    cref.react_first_row,
                    0,
                    cref.react_last_row,
                    0,
                ))
                .set_values((
                    cref.sheet_name.as_str(),
                    cref.react_first_row,
                    1,
                    cref.react_last_row,
                    1,
                ))
                .set_format(
                    ChartFormat::new().set_line(ChartLine::new().set_color(color).set_width(2.25)),
                )
                .set_marker(
                    ChartMarker::new()
                        .set_type(ChartMarkerType::Circle)
                        .set_size(6),
                );
        }
        sheet
            .insert_chart(26, 0, &chart_react)
            .map_err(|e| format!("insert chart_react: {e}"))?;
    }

    // Gráfico 4: Barras Horizontales — Desglose de Reparaciones por Tipo ORDEXA (Top 12)
    if let Some(pcat) = primary_cat {
        let uni_end = pcat.unified_last_row.min(pcat.unified_first_row + 11);
        let mut chart_rep_types = Chart::new(ChartType::Bar);
        chart_rep_types.set_style(2).set_width(610).set_height(320);
        chart_rep_types
            .title()
            .set_name(&format!("{} por Tipo Unificado ORDEXA (Top 12)", pcat.display_name));
        chart_rep_types.legend().set_position(ChartLegendPosition::Bottom);
        chart_rep_types.x_axis().set_reverse();

        chart_rep_types
            .add_series()
            .set_name("Generadas")
            .set_categories((pcat.sheet_name.as_str(), pcat.unified_first_row, 0, uni_end, 0))
            .set_values((pcat.sheet_name.as_str(), pcat.unified_first_row, 2, uni_end, 2))
            .set_format(
                ChartFormat::new()
                    .set_solid_fill(ChartSolidFill::new().set_color(Color::RGB(0x0284C7))),
            )
            .set_data_label(ChartDataLabel::new().show_value());
        chart_rep_types
            .add_series()
            .set_name("Ejecutadas")
            .set_categories((pcat.sheet_name.as_str(), pcat.unified_first_row, 0, uni_end, 0))
            .set_values((pcat.sheet_name.as_str(), pcat.unified_first_row, 4, uni_end, 4))
            .set_format(
                ChartFormat::new()
                    .set_solid_fill(ChartSolidFill::new().set_color(Color::RGB(0x10B981))),
            );
        sheet
            .insert_chart(26, 10, &chart_rep_types)
            .map_err(|e| format!("insert chart_rep_types: {e}"))?;

        // Gráfico 5: Top 10 Colonias en Reparaciones (o categoría principal)
        let mut chart_cols = Chart::new(ChartType::Bar);
        chart_cols.set_style(2).set_width(600).set_height(320);
        chart_cols
            .title()
            .set_name(&format!("Top 10 Colonias — {} (Ejecutadas)", pcat.display_name));
        chart_cols.legend().set_hidden();
        chart_cols.x_axis().set_reverse();
        chart_cols
            .add_series()
            .set_name("OTs Ejecutadas")
            .set_categories((
                pcat.sheet_name.as_str(),
                pcat.top_col_first_row,
                1,
                pcat.top_col_last_row,
                1,
            ))
            .set_values((
                pcat.sheet_name.as_str(),
                pcat.top_col_first_row,
                4,
                pcat.top_col_last_row,
                4,
            ))
            .set_format(
                ChartFormat::new()
                    .set_solid_fill(ChartSolidFill::new().set_color(Color::RGB(0xF59E0B))),
            )
            .set_data_label(ChartDataLabel::new().show_value());
        sheet
            .insert_chart(45, 0, &chart_cols)
            .map_err(|e| format!("insert chart_cols: {e}"))?;

        // Gráfico 6: Distribución Operativa por Empresas / Proveedores
        let comp_end = pcat.comp_last_row.min(pcat.comp_first_row + 11);
        let mut chart_comps = Chart::new(ChartType::Bar);
        chart_comps.set_style(2).set_width(610).set_height(320);
        chart_comps
            .title()
            .set_name(&format!("Empresas / Proveedores — {}", pcat.display_name));
        chart_comps.legend().set_position(ChartLegendPosition::Bottom);
        chart_comps.x_axis().set_reverse();
        chart_comps
            .add_series()
            .set_name("Generadas")
            .set_categories((pcat.sheet_name.as_str(), pcat.comp_first_row, 0, comp_end, 0))
            .set_values((pcat.sheet_name.as_str(), pcat.comp_first_row, 1, comp_end, 1))
            .set_format(
                ChartFormat::new()
                    .set_solid_fill(ChartSolidFill::new().set_color(Color::RGB(0x334155))),
            );
        chart_comps
            .add_series()
            .set_name("Ejecutadas")
            .set_categories((pcat.sheet_name.as_str(), pcat.comp_first_row, 0, comp_end, 0))
            .set_values((pcat.sheet_name.as_str(), pcat.comp_first_row, 3, comp_end, 3))
            .set_format(
                ChartFormat::new()
                    .set_solid_fill(ChartSolidFill::new().set_color(Color::RGB(0x0F766E))),
            )
            .set_data_label(ChartDataLabel::new().show_value());
        sheet
            .insert_chart(45, 10, &chart_comps)
            .map_err(|e| format!("insert chart_comps: {e}"))?;
    }

    // Gráficos 7 y 8: Top 10 Técnicos Instalaciones vs Reparaciones (si tiene permiso)
    if let Some(tr) = techs_ref {
        let mut chart_ti = Chart::new(ChartType::Bar);
        chart_ti.set_style(2).set_width(600).set_height(320);
        chart_ti
            .title()
            .set_name("Top 10 Técnicos — Instalaciones (Ejecutadas)");
        chart_ti.legend().set_hidden();
        chart_ti.x_axis().set_reverse();
        chart_ti
            .add_series()
            .set_name("Instalaciones Ejecutadas")
            .set_categories((tr.sheet_name.as_str(), tr.inst_first_row, 1, tr.inst_last_row, 1))
            .set_values((tr.sheet_name.as_str(), tr.inst_first_row, 4, tr.inst_last_row, 4))
            .set_format(
                ChartFormat::new()
                    .set_solid_fill(ChartSolidFill::new().set_color(Color::RGB(0x10B981))),
            )
            .set_data_label(ChartDataLabel::new().show_value());
        sheet
            .insert_chart(64, 0, &chart_ti)
            .map_err(|e| format!("insert chart_ti: {e}"))?;

        let mut chart_tr = Chart::new(ChartType::Bar);
        chart_tr.set_style(2).set_width(610).set_height(320);
        chart_tr
            .title()
            .set_name("Top 10 Técnicos — Reparaciones (Ejecutadas)");
        chart_tr.legend().set_hidden();
        chart_tr.x_axis().set_reverse();
        chart_tr
            .add_series()
            .set_name("Reparaciones Ejecutadas")
            .set_categories((tr.sheet_name.as_str(), tr.rep_first_row, 1, tr.rep_last_row, 1))
            .set_values((tr.sheet_name.as_str(), tr.rep_first_row, 4, tr.rep_last_row, 4))
            .set_format(
                ChartFormat::new()
                    .set_solid_fill(ChartSolidFill::new().set_color(Color::RGB(0x0284C7))),
            )
            .set_data_label(ChartDataLabel::new().show_value());
        sheet
            .insert_chart(64, 10, &chart_tr)
            .map_err(|e| format!("insert chart_tr: {e}"))?;
    }

    // Mapas de calor PNG sobre la cobertura delineada (solo se generan si hay sectores delineados y OTs geolocalizadas)
    let build_cat_heatmap = |cat_code: &str, title: &str| -> Option<Vec<u8>> {
        if input.sectors_geo.is_empty() || input.col_coords.is_empty() {
            return None;
        }
        let mut by_col: HashMap<String, i64> = HashMap::new();
        let mut total_geo_orders = 0i64;
        for o in &input.orders {
            if o.cat_code != cat_code {
                continue;
            }
            let key = o.colonia.trim().to_uppercase();
            if input.col_coords.contains_key(&key) {
                *by_col.entry(key).or_insert(0) += 1;
                total_geo_orders += 1;
            }
        }
        if total_geo_orders <= 0 || by_col.is_empty() {
            return None;
        }
        let points: Vec<HeatPointInput> = by_col
            .into_iter()
            .filter_map(|(k, weight)| {
                input
                    .col_coords
                    .get(&k)
                    .map(|(col_name, lat, lng)| HeatPointInput {
                        colonia_name: col_name.clone(),
                        lat: *lat,
                        lng: *lng,
                        weight,
                    })
            })
            .collect();
        let delineated_count = input
            .sectors_geo
            .iter()
            .filter(|s| s.polygon_geojson.is_some())
            .count();
        let subtitle = format!(
            "{} OTs geolocalizadas · {} colonias · {} sectores",
            total_geo_orders,
            points.len(),
            delineated_count
        );
        render_coverage_heatmap_png(&HeatmapRenderInput {
            title: title.to_string(),
            subtitle,
            footer_note: format!("Cobertura: {} · {}", input.bases_label, input.period_label),
            sectors: input.sectors_geo.clone(),
            points,
        })
    };

    check_export_not_cancelled(cancel_flag)?;
    let inst_heat_png = build_cat_heatmap("INSTALACION", "MAPA DE CALOR — INSTALACIONES");
    check_export_not_cancelled(cancel_flag)?;
    let rep_heat_png = build_cat_heatmap("REPARACION", "MAPA DE CALOR — REPARACIONES");

    if inst_heat_png.is_some() || rep_heat_png.is_some() {
        let mut map_row = if techs_ref.is_some() { 83u32 } else { 64u32 };
        write_section_heading(
            sheet,
            &mut map_row,
            styles,
            "Mapas de Calor Geográficos sobre Cobertura Delineada",
            Some("Densidad territorial de Instalaciones y Reparaciones según sectores delineados y filtros activos."),
            18,
        )?;
        let mut next_col = 0u16;
        for png_bytes in [&inst_heat_png, &rep_heat_png].into_iter().flatten() {
            let image = Image::new_from_buffer(png_bytes)
                .map_err(|e| format!("heatmap image buffer: {e}"))?
                .set_scale_width(0.51)
                .set_scale_height(0.51);
            sheet
                .insert_image(map_row, next_col, &image)
                .map_err(|e| format!("insert heatmap image col {next_col}: {e}"))?;
            next_col += 10;
        }
    }

    Ok(())
}

fn write_recurrence_sheet(
    workbook: &mut Workbook,
    helper: &mut WorkbookHelper,
    styles: &WorkbookStyles,
    input: &DashboardWorkbookInput,
    cancel_flag: &AtomicBool,
) -> Result<(), String> {
    let sheet_name = helper.unique_sheet_name("Reincidencias");
    let sheet = workbook.add_worksheet();
    sheet
        .set_name(&sheet_name)
        .map_err(|e| format!("rec sheet name: {e}"))?;

    let mut row = write_sheet_banner(
        sheet,
        styles,
        "ORDEXA — CLIENTES REINCIDENTES (> 1 OT EN EL PERÍODO)",
        "Criterio alineado con el módulo Reincidencia del Dashboard: clientes con 2 o más órdenes activas/ejecutadas (excluyendo anuladas) bajo los filtros aplicados.",
        input,
        13,
    )?;

    // Agrupar por cliente normalizado dentro del período filtrado (mismo criterio > 1 OT que el Dashboard web)
    let mut groups: HashMap<String, Vec<&ExportOrderRecord>> = HashMap::new();
    for o in &input.orders {
        if o.status_bucket == "ANULADA" {
            continue;
        }
        let code_norm = o.customer_code.trim().to_uppercase();
        if code_norm.is_empty() || code_norm == "SIN_CODIGO" {
            continue;
        }
        groups.entry(code_norm).or_default().push(o);
    }

    let cat_name_map: HashMap<&str, &str> = input
        .categories
        .iter()
        .map(|c| (c.code.as_str(), c.display_name.as_str()))
        .collect();

    struct RecurrenceCustomerExport<'a> {
        code_norm: String,
        months_label: String,
        min_gap_days: i64,
        latest_date: NaiveDate,
        severity_label: &'static str,
        categories_seq: String,
        unique_techs: String,
        orders: Vec<&'a ExportOrderRecord>,
    }

    let mut qualifying: Vec<RecurrenceCustomerExport<'_>> = groups
        .into_iter()
        .filter(|(_, list)| list.len() >= 2)
        .map(|(code_norm, mut list)| {
            list.sort_by(|a, b| {
                a.start_date
                    .cmp(&b.start_date)
                    .then_with(|| a.end_date.cmp(&b.end_date))
                    .then_with(|| a.sequential.cmp(&b.sequential))
            });

            let mut months_vec: Vec<String> = Vec::new();
            let mut seen_months: HashSet<&str> = HashSet::new();
            let mut cats_vec: Vec<&str> = Vec::new();
            let mut unique_techs_vec: Vec<String> = Vec::new();
            let mut seen_techs: HashSet<String> = HashSet::new();
            let mut min_gap_days = i64::MAX;

            for (idx, o) in list.iter().enumerate() {
                if seen_months.insert(o.month_key.as_str()) {
                    months_vec.push(o.month_key.clone());
                }
                let cat_lbl = cat_name_map
                    .get(o.cat_code.as_str())
                    .copied()
                    .unwrap_or(o.cat_code.as_str());
                if cats_vec.last().copied() != Some(cat_lbl) {
                    cats_vec.push(cat_lbl);
                }
                if seen_techs.insert(o.tech_name.to_uppercase()) {
                    unique_techs_vec.push(o.tech_name.clone());
                }
                if idx > 0 {
                    let gap = (o.start_date - list[idx - 1].start_date).num_days().max(0);
                    if gap < min_gap_days {
                        min_gap_days = gap;
                    }
                }
            }
            if min_gap_days == i64::MAX {
                min_gap_days = 0;
            }
            let latest_date = list
                .last()
                .map(|o| o.start_date)
                .unwrap_or(NaiveDate::MIN);
            let severity_label = match list.len() {
                n if n >= 4 => "Crítica (≥ 4 OTs)",
                3 => "Alta (3 OTs)",
                _ => "Reincidencia (2 OTs)",
            };

            RecurrenceCustomerExport {
                code_norm,
                months_label: months_vec.join(", "),
                min_gap_days,
                latest_date,
                severity_label,
                categories_seq: cats_vec.join(" → "),
                unique_techs: unique_techs_vec.join(" · "),
                orders: list,
            }
        })
        .collect();

    qualifying.sort_by(|a, b| {
        b.orders
            .len()
            .cmp(&a.orders.len())
            .then_with(|| a.min_gap_days.cmp(&b.min_gap_days))
            .then_with(|| b.latest_date.cmp(&a.latest_date))
            .then_with(|| a.code_norm.cmp(&b.code_norm))
    });

    // 1. Resumen por Cliente Reincidente (>= 2 OTs)
    write_section_heading(
        sheet,
        &mut row,
        styles,
        &format!(
            "1. Resumen de Clientes Reincidentes — {} caso(s) (≥ 2 OTs)",
            qualifying.len()
        ),
        None,
        9,
    )?;
    let sum_hdr = row;
    let sum_first = sum_hdr + 1;
    let mut cur_s = sum_first;

    if qualifying.is_empty() {
        write_safe_text(
            sheet,
            cur_s,
            0,
            "Sin clientes con 2 o más OTs activas/ejecutadas bajo los filtros actuales",
            &styles.cell_placeholder,
        )?;
        for c in 1..10u16 {
            sheet
                .write_blank(cur_s, c, &styles.cell_placeholder)
                .map_err(|e| format!("rec sum empty: {e}"))?;
        }
        cur_s += 1;
    } else {
        for rec in &qualifying {
            let latest = rec.orders.last().unwrap_or(&rec.orders[0]);
            write_safe_text(sheet, cur_s, 0, &rec.months_label, &styles.cell_text_center)?;
            write_safe_text(sheet, cur_s, 1, &latest.customer_code, &styles.cell_text_center)?;
            write_safe_text(sheet, cur_s, 2, &latest.customer_name, &styles.cell_text)?;
            write_safe_text(sheet, cur_s, 3, &latest.base_name, &styles.cell_text)?;
            write_safe_text(sheet, cur_s, 4, &latest.colonia, &styles.cell_text)?;
            sheet
                .write_number_with_format(cur_s, 5, rec.orders.len() as f64, &styles.cell_int)
                .map_err(|e| format!("rec sum cnt: {e}"))?;
            write_safe_text(sheet, cur_s, 6, rec.severity_label, &styles.cell_text_center)?;
            sheet
                .write_number_with_format(cur_s, 7, rec.min_gap_days as f64, &styles.cell_int)
                .map_err(|e| format!("rec sum gap: {e}"))?;
            write_safe_text(sheet, cur_s, 8, &rec.categories_seq, &styles.cell_text_wrap)?;
            write_safe_text(sheet, cur_s, 9, &rec.unique_techs, &styles.cell_text_wrap)?;
            cur_s += 1;
        }
    }
    build_excel_table(
        helper,
        sheet,
        "reincidencias_resumen",
        sum_hdr,
        0,
        cur_s - 1,
        &[
            "Mes(es)",
            "Código Cliente",
            "Nombre del Cliente",
            "Base",
            "Barrio / Colonia",
            "Total OTs",
            "Nivel",
            "Mín. Días",
            "Categorías",
            "Técnicos Participantes",
        ],
    )?;
    row = cur_s + 2;

    // 2. Detalle Cronológico por Orden y Técnico
    write_section_heading(
        sheet,
        &mut row,
        styles,
        "2. Detalle de Órdenes por Cliente Reincidente y Técnico Asignado / Ejecutor",
        Some("Cada fila representa una orden individual del cliente reincidente con su técnico y empresa."),
        13,
    )?;
    let det_hdr = row;
    let det_first = det_hdr + 1;
    let mut cur_d = det_first;
    if qualifying.is_empty() {
        write_safe_text(
            sheet,
            cur_d,
            0,
            "Sin órdenes de clientes con 2 o más OTs activas/ejecutadas bajo los filtros actuales",
            &styles.cell_placeholder,
        )?;
        for c in 1..14u16 {
            sheet
                .write_blank(cur_d, c, &styles.cell_placeholder)
                .map_err(|e| format!("rec det empty: {e}"))?;
        }
        cur_d += 1;
    } else {
        for (rec_idx, rec) in qualifying.iter().enumerate() {
            if rec_idx & 255 == 0 {
                check_export_not_cancelled(cancel_flag)?;
            }
            let cnt = rec.orders.len() as f64;
            for o in &rec.orders {
                let cat_lbl = cat_name_map
                    .get(o.cat_code.as_str())
                    .copied()
                    .unwrap_or(o.cat_code.as_str());
                write_safe_text(sheet, cur_d, 0, &o.month_key, &styles.cell_text_center)?;
                write_safe_text(sheet, cur_d, 1, &o.customer_code, &styles.cell_text_center)?;
                write_safe_text(sheet, cur_d, 2, &o.customer_name, &styles.cell_text)?;
                sheet
                    .write_number_with_format(cur_d, 3, cnt, &styles.cell_int)
                    .map_err(|e| format!("rec det cnt: {e}"))?;
                write_safe_text(sheet, cur_d, 4, &o.base_name, &styles.cell_text)?;
                write_safe_text(sheet, cur_d, 5, &o.colonia, &styles.cell_text)?;
                write_safe_text(sheet, cur_d, 6, &o.sector_name, &styles.cell_text)?;
                write_safe_text(sheet, cur_d, 7, &o.sequential, &styles.cell_text_center)?;
                write_safe_text(
                    sheet,
                    cur_d,
                    8,
                    &o.start_date.format("%Y-%m-%d").to_string(),
                    &styles.cell_text_center,
                )?;
                write_safe_text(sheet, cur_d, 9, cat_lbl, &styles.cell_text)?;
                write_safe_text(sheet, cur_d, 10, &o.order_type, &styles.cell_text)?;
                write_safe_text(sheet, cur_d, 11, &o.status_label, &styles.cell_text)?;
                write_safe_text(sheet, cur_d, 12, &o.tech_name, &styles.cell_text)?;
                write_safe_text(sheet, cur_d, 13, &o.contractor_name, &styles.cell_text)?;
                cur_d += 1;
            }
        }
    }
    build_excel_table(
        helper,
        sheet,
        "reincidencias_detalle",
        det_hdr,
        0,
        cur_d - 1,
        &[
            "Mes",
            "Código Cliente",
            "Nombre del Cliente",
            "Total OTs",
            "Base",
            "Barrio / Colonia",
            "Zona / Sector",
            "Ticket",
            "Fecha OT",
            "Categoría",
            "Tipo de Orden",
            "Estado",
            "Técnico Asignado",
            "Empresa / Proveedor",
        ],
    )?;

    finalize_sheet_layout(sheet, &[(0, 14.0), (2, 26.0), (6, 22.0), (8, 24.0), (9, 28.0), (12, 24.0)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use calamine::{open_workbook_from_rs, Data, Reader, Xlsx};
    use std::io::Cursor;

    struct SampleSpec<'a> {
        id_num: u128,
        customer_code: &'a str,
        cat_code: &'a str,
        order_type: &'a str,
        unified_type: &'a str,
        status_bucket: &'a str,
        start_str: &'a str,
        end_str: &'a str,
        colonia: &'a str,
        tech_name: &'a str,
        contractor_name: &'a str,
    }

    fn sample_order(s: SampleSpec<'_>) -> ExportOrderRecord {
        let start = NaiveDate::parse_from_str(s.start_str, "%Y-%m-%d").unwrap();
        let end = NaiveDate::parse_from_str(s.end_str, "%Y-%m-%d").unwrap();
        ExportOrderRecord {
            customer_code: s.customer_code.to_string(),
            customer_name: format!("Cliente {}", s.customer_code),
            sequential: format!("00{:04}", s.id_num),
            order_type: s.order_type.to_string(),
            unified_type: s.unified_type.to_string(),
            cat_code: s.cat_code.to_string(),
            status_bucket: s.status_bucket.to_string(),
            status_label: s.status_bucket.to_string(),
            base_name: "SAN PEDRO SULA".to_string(),
            month_key: start.format("%Y-%m").to_string(),
            start_date: start,
            end_date: end,
            wait_days: (end - start).num_days().max(0),
            colonia: s.colonia.to_string(),
            sector_name: "SECTOR NORTE".to_string(),
            address_detail: "Barrio El Centro, 3 calle".to_string(),
            tech_id: Some(Uuid::from_u128(100 + (s.id_num % 3))),
            tech_name: s.tech_name.to_string(),
            contractor_name: s.contractor_name.to_string(),
        }
    }

    fn cell_as_text(cell: Option<&Data>) -> String {
        match cell {
            Some(Data::String(s)) => s.clone(),
            Some(Data::Int(i)) => i.to_string(),
            Some(Data::Float(f)) => format!("{}", f),
            Some(Data::Bool(b)) => b.to_string(),
            _ => String::new(),
        }
    }

    #[test]
    fn renders_complete_workbook_with_all_sheets_tables_and_sanitization() {
        let mut orders = vec![
            // Instalación: 1 ejecutada en día 0, 1 en día 5 (no demora), 1 en día 6 (demora > 5d), 1 en día 14 (demora > 5d y > 10d), 1 anulada 3d, 1 anulada 12d, 1 abierta
            sample_order(SampleSpec {
                id_num: 1,
                customer_code: "00123",
                cat_code: "INSTALACION",
                order_type: "Instalación GPON",
                unified_type: "Instalación GPON",
                status_bucket: "EJECUTADA",
                start_str: "2026-12-01",
                end_str: "2026-12-01",
                colonia: "Colonia Trejo",
                tech_name: "Carlos Técnico",
                contractor_name: "Contratista Alfa",
            }),
            sample_order(SampleSpec {
                id_num: 2,
                customer_code: "00999",
                cat_code: "INSTALACION",
                order_type: "Instalación GPON",
                unified_type: "Instalación GPON",
                status_bucket: "EJECUTADA",
                start_str: "2026-12-01",
                end_str: "2026-12-15",
                colonia: "Colonia Trejo",
                tech_name: "=CMD|' /C calc'!A0",
                contractor_name: "Contratista Alfa",
            }),
            sample_order(SampleSpec {
                id_num: 12,
                customer_code: "00666",
                cat_code: "INSTALACION",
                order_type: "Instalación GPON",
                unified_type: "Instalación GPON",
                status_bucket: "EJECUTADA",
                start_str: "2026-12-01",
                end_str: "2026-12-07",
                colonia: "Colonia Trejo",
                tech_name: "Carlos Técnico",
                contractor_name: "Contratista Alfa",
            }),
            sample_order(SampleSpec {
                id_num: 13,
                customer_code: "00555",
                cat_code: "INSTALACION",
                order_type: "Instalación GPON",
                unified_type: "Instalación GPON",
                status_bucket: "EJECUTADA",
                start_str: "2026-12-01",
                end_str: "2026-12-06",
                colonia: "Colonia Trejo",
                tech_name: "Carlos Técnico",
                contractor_name: "Contratista Alfa",
            }),
            sample_order(SampleSpec {
                id_num: 3,
                customer_code: "00500",
                cat_code: "INSTALACION",
                order_type: "Instalación GPON",
                unified_type: "Instalación GPON",
                status_bucket: "ANULADA",
                start_str: "2026-12-02",
                end_str: "2026-12-05",
                colonia: "Colonia Jardines",
                tech_name: "Carlos Técnico",
                contractor_name: "Contratista Alfa",
            }),
            sample_order(SampleSpec {
                id_num: 14,
                customer_code: "00501",
                cat_code: "REPARACION",
                order_type: "Sin Señal",
                unified_type: "Sin Internet",
                status_bucket: "ANULADA",
                start_str: "2026-12-01",
                end_str: "2026-12-13",
                colonia: "Colonia Jardines",
                tech_name: "Ana Reparadora",
                contractor_name: "Contratista Beta",
            }),
            sample_order(SampleSpec {
                id_num: 4,
                customer_code: "00600",
                cat_code: "INSTALACION",
                order_type: "Instalación Empresarial",
                unified_type: "Instalación Empresarial",
                status_bucket: "ABIERTA",
                start_str: "2026-12-03",
                end_str: "2026-12-03",
                colonia: "Colonia Jardines",
                tech_name: "Sin Técnico Asignado",
                contractor_name: "Sin Técnico / Sin Asignar",
            }),
            // Reparaciones: consolidación bajo "Sin Internet" (Fibra Reventada + Sin Señal + Sin Internet)
            sample_order(SampleSpec {
                id_num: 5,
                customer_code: "00777",
                cat_code: "REPARACION",
                order_type: "Fibra Reventada",
                unified_type: "Sin Internet",
                status_bucket: "EJECUTADA",
                start_str: "2026-12-01",
                end_str: "2026-12-04",
                colonia: "Colonia Satélite",
                tech_name: "Luis Reparador",
                contractor_name: "Contratista Beta",
            }),
            sample_order(SampleSpec {
                id_num: 6,
                customer_code: "00777",
                cat_code: "REPARACION",
                order_type: "Cambio de Router / ONT",
                unified_type: "Cambio de Equipo",
                status_bucket: "EJECUTADA",
                start_str: "2026-12-02",
                end_str: "2026-12-03",
                colonia: "Colonia Satélite",
                tech_name: "Luis Reparador",
                contractor_name: "Contratista Beta",
            }),
            sample_order(SampleSpec {
                id_num: 7,
                customer_code: "00777",
                cat_code: "REPARACION",
                order_type: "Sin Señal",
                unified_type: "Sin Internet",
                status_bucket: "EJECUTADA",
                start_str: "2026-12-04",
                end_str: "2026-12-05",
                colonia: "Colonia Satélite",
                tech_name: "Ana Reparadora",
                contractor_name: "Contratista Beta",
            }),
            // Mismo cliente 00777 con 4a orden en el mismo mes (dispara Reincidencias > 3!)
            sample_order(SampleSpec {
                id_num: 8,
                customer_code: "00777",
                cat_code: "REPARACION",
                order_type: "Ajuste de Potencia Óptica",
                unified_type: "Niveles Ópticos",
                status_bucket: "EJECUTADA",
                start_str: "2026-12-10",
                end_str: "2026-12-11",
                colonia: "Colonia Satélite",
                tech_name: "Luis Reparador",
                contractor_name: "Contratista Beta",
            }),
            // Cliente con 3 OTs en el mismo mes también aparece en Reincidencias (>= 2 OTs, nivel Alta)
            sample_order(SampleSpec {
                id_num: 9,
                customer_code: "00333",
                cat_code: "REPARACION",
                order_type: "Sin Internet",
                unified_type: "Sin Internet",
                status_bucket: "EJECUTADA",
                start_str: "2026-12-05",
                end_str: "2026-12-06",
                colonia: "Colonia Satélite",
                tech_name: "Luis Reparador",
                contractor_name: "Contratista Beta",
            }),
            sample_order(SampleSpec {
                id_num: 10,
                customer_code: "00333",
                cat_code: "REPARACION",
                order_type: "Fibra Reventada",
                unified_type: "Sin Internet",
                status_bucket: "EJECUTADA",
                start_str: "2026-12-06",
                end_str: "2026-12-07",
                colonia: "Colonia Satélite",
                tech_name: "Luis Reparador",
                contractor_name: "Contratista Beta",
            }),
            sample_order(SampleSpec {
                id_num: 11,
                customer_code: "00333",
                cat_code: "REPARACION",
                order_type: "Sin Señal",
                unified_type: "Sin Internet",
                status_bucket: "EJECUTADA",
                start_str: "2026-12-08",
                end_str: "2026-12-09",
                colonia: "Colonia Satélite",
                tech_name: "Luis Reparador",
                contractor_name: "Contratista Beta",
            }),
            // Cliente 00222 con 2 OTs (cruce entre meses) también aparece en Reincidencias (>= 2 OTs)
            sample_order(SampleSpec {
                id_num: 15,
                customer_code: "00222",
                cat_code: "REPARACION",
                order_type: "Sin Internet",
                unified_type: "Sin Internet",
                status_bucket: "EJECUTADA",
                start_str: "2026-11-29",
                end_str: "2026-11-30",
                colonia: "Colonia Satélite",
                tech_name: "Ana Reparadora",
                contractor_name: "Contratista Beta",
            }),
            sample_order(SampleSpec {
                id_num: 16,
                customer_code: "00222",
                cat_code: "REPARACION",
                order_type: "Sin Internet",
                unified_type: "Sin Internet",
                status_bucket: "ABIERTA",
                start_str: "2026-12-02",
                end_str: "2026-12-02",
                colonia: "Colonia Satélite",
                tech_name: "Luis Reparador",
                contractor_name: "Contratista Beta",
            }),
            // Cliente 00111 con 1 OT ejecutada + 1 ANULADA NO debe salir en Reincidencias activas
            sample_order(SampleSpec {
                id_num: 17,
                customer_code: "00111",
                cat_code: "INSTALACION",
                order_type: "Instalación GPON",
                unified_type: "Instalación GPON",
                status_bucket: "EJECUTADA",
                start_str: "2026-12-03",
                end_str: "2026-12-03",
                colonia: "Colonia Trejo",
                tech_name: "Carlos Técnico",
                contractor_name: "Contratista Alfa",
            }),
            sample_order(SampleSpec {
                id_num: 18,
                customer_code: "00111",
                cat_code: "INSTALACION",
                order_type: "Instalación GPON",
                unified_type: "Instalación GPON",
                status_bucket: "ANULADA",
                start_str: "2026-12-04",
                end_str: "2026-12-04",
                colonia: "Colonia Trejo",
                tech_name: "Sin Técnico Asignado",
                contractor_name: "Sin Técnico / Sin Asignar",
            }),
        ];
        // Neutralizar nombre cliente inyectado en orden 2 para verificar sanitize_spreadsheet_cell
        orders[1].customer_name = "+SUM(1,2)".to_string();

        let input = DashboardWorkbookInput {
            generated_at_label: "2026-12-16 10:00 UTC".to_string(),
            generated_by: "Supervisor Demo".to_string(),
            period_label: "Mes 2026-12".to_string(),
            filename_period_slug: "2026-12".to_string(),
            bases_label: "SAN PEDRO SULA".to_string(),
            can_view_techs: true,
            can_view_recurrence: true,
            can_view_warranties: true,
            categories: vec![
                ExportCategoryInfo {
                    code: "INSTALACION".to_string(),
                    display_name: "Instalación".to_string(),
                    sheet_title: "Instalaciones".to_string(),
                },
                ExportCategoryInfo {
                    code: "REPARACION".to_string(),
                    display_name: "Reparación".to_string(),
                    sheet_title: "Reparaciones".to_string(),
                },
                ExportCategoryInfo {
                    code: "ADICION".to_string(),
                    display_name: "Adición".to_string(),
                    sheet_title: "Adiciones".to_string(),
                },
            ],
            order_types: vec![
                ExportOrderTypeInfo {
                    name: "Instalación GPON".to_string(),
                    unified_type: "Instalación GPON".to_string(),
                    cat_code: "INSTALACION".to_string(),
                },
                ExportOrderTypeInfo {
                    name: "Instalación Empresarial".to_string(),
                    unified_type: "Instalación Empresarial".to_string(),
                    cat_code: "INSTALACION".to_string(),
                },
                ExportOrderTypeInfo {
                    name: "Fibra Reventada".to_string(),
                    unified_type: "Sin Internet".to_string(),
                    cat_code: "REPARACION".to_string(),
                },
                ExportOrderTypeInfo {
                    name: "Sin Señal".to_string(),
                    unified_type: "Sin Internet".to_string(),
                    cat_code: "REPARACION".to_string(),
                },
                ExportOrderTypeInfo {
                    name: "Sin Internet".to_string(),
                    unified_type: "Sin Internet".to_string(),
                    cat_code: "REPARACION".to_string(),
                },
                ExportOrderTypeInfo {
                    name: "Cambio de Router / ONT".to_string(),
                    unified_type: "Cambio de Equipo".to_string(),
                    cat_code: "REPARACION".to_string(),
                },
                ExportOrderTypeInfo {
                    name: "Ajuste de Potencia Óptica".to_string(),
                    unified_type: "Niveles Ópticos".to_string(),
                    cat_code: "REPARACION".to_string(),
                },
            ],
            contractors: vec!["Contratista Alfa".to_string(), "Contratista Beta".to_string()],
            orders,
            warranties: vec![ExportWarrantyRecord {
                prev_cat_code: "INSTALACION".to_string(),
                prev_date: "2026-12-01".to_string(),
                prev_ticket: "000001".to_string(),
                prev_tech: "Carlos Técnico".to_string(),
                curr_date: "2026-12-10".to_string(),
                curr_ticket: "000008".to_string(),
                curr_order_type: "Ajuste de Potencia Óptica".to_string(),
                curr_unified_type: "Niveles Ópticos".to_string(),
                curr_consolidated_systems: "Ajuste de Potencia Óptica".to_string(),
                days_between: Some(9),
                customer_code: "00123".to_string(),
                customer_name: "Cliente 00123".to_string(),
                colonia_or_base: "Colonia Trejo (SAN PEDRO SULA)".to_string(),
                curr_tech: "Luis Reparador".to_string(),
                rule_or_suspect: "Instalación → Reparación (<= 30d)".to_string(),
                audit_status: "Confirmada".to_string(),
                audit_notes: String::new(),
            }],
            warranty_tech_impacts: vec![ExportTechWarrantyImpact {
                tech_key: "id:101".to_string(),
                tech_name: "Carlos Técnico".to_string(),
                contractor_name: "Contratista Alfa".to_string(),
                confirmed_plus_hidden: 1,
            }],
            sectors_geo: Vec::new(),
            col_coords: HashMap::new(),
        };

        let bytes = render_dashboard_workbook(&input).expect("xlsx bytes must render cleanly");
        assert!(bytes.starts_with(b"PK"));

        // Verificar gráficos nativos de Excel y que SIN cobertura delineada NO se incrustan PNGs de mapa
        let (chart_files, media_files) = {
            let archive = zip::ZipArchive::new(Cursor::new(&bytes)).expect("xlsx zip must open");
            let charts = archive
                .file_names()
                .flatten()
                .filter(|n| n.starts_with("xl/charts/chart") && n.ends_with(".xml"))
                .count();
            let imgs = archive
                .file_names()
                .flatten()
                .filter(|n| n.starts_with("xl/media/") && n.ends_with(".png"))
                .count();
            (charts, imgs)
        };
        assert!(
            chart_files >= 6,
            "expected at least 6 native Excel charts in Dashboard, found {chart_files}"
        );
        assert_eq!(media_files, 0, "must not embed empty heatmap PNGs without delineated coverage");

        let mut xl: Xlsx<Cursor<Vec<u8>>> =
            open_workbook_from_rs(Cursor::new(bytes)).expect("calamine must parse generated xlsx");
        let names = xl.sheet_names().to_vec();
        assert_eq!(
            names,
            vec![
                "Dashboard",
                "Resumen",
                "Instalaciones",
                "Reparaciones",
                "Adiciones",
                "Anuladas y Rechazadas",
                "Técnicos",
                "Reincidencias"
            ]
        );

        // Verificar tabla de reacción (0..10 y >10), Demoras > 5 días (incluye 6d y 14d, excluye 5d), y Observación vacía
        let inst_range = xl.worksheet_range("Instalaciones").unwrap();
        let mut found_delayed_sanitized = false;
        let mut found_delayed_6d = false;
        let mut found_wrong_5d_in_delays = false;
        let mut found_gt_10_bucket = false;
        let mut found_6_days_bucket = false;
        let mut found_warranty_note_blank = false;
        let mut in_delays_section = false;
        for row in inst_range.rows() {
            let texts: Vec<String> = row.iter().map(|c| cell_as_text(Some(c))).collect();
            let first = texts.first().map(String::as_str).unwrap_or("");
            if first.starts_with("4. Órdenes Ejecutadas con Demora (> 5 días)") {
                in_delays_section = true;
            } else if first.starts_with("5. Top 10 Colonias") {
                in_delays_section = false;
            }
            if first == "6 días" {
                assert_eq!(texts.get(1).map(String::as_str), Some("1"));
                found_6_days_bucket = true;
            }
            if first == "> 10 días" {
                assert_eq!(texts.get(1).map(String::as_str), Some("1"));
                found_gt_10_bucket = true;
            }
            if in_delays_section && texts.get(3).map(String::as_str) == Some("00666") {
                assert_eq!(texts.get(2).map(String::as_str), Some("6"));
                assert_eq!(texts.get(11).map(String::as_str), Some(""));
                found_delayed_6d = true;
            }
            if in_delays_section && texts.get(3).map(String::as_str) == Some("00555") {
                found_wrong_5d_in_delays = true;
            }
            if texts.get(3).map(String::as_str) == Some("00999") {
                assert_eq!(texts.get(2).map(String::as_str), Some("14"));
                assert_eq!(texts.get(7).map(String::as_str), Some("'+SUM(1,2)"));
                assert_eq!(texts.get(11).map(String::as_str), Some(""));
                found_delayed_sanitized = true;
            }
            if texts.get(8).map(String::as_str) == Some("00123")
                && texts.get(13).map(String::as_str) == Some("Confirmada")
            {
                assert_eq!(texts.get(14).map(String::as_str), Some(""));
                found_warranty_note_blank = true;
            }
        }
        assert!(found_6_days_bucket);
        assert!(found_gt_10_bucket);
        assert!(found_delayed_6d, "executed order with 6 days wait must appear in >5d delays list");
        assert!(!found_wrong_5d_in_delays, "executed order with exactly 5 days must NOT appear in >5d delays");
        assert!(found_delayed_sanitized);
        assert!(found_warranty_note_blank);

        // Verificar pestaña dedicada "Anuladas y Rechazadas": SLA 0..10 + >10 y listado completo con Observación
        let canc_range = xl.worksheet_range("Anuladas y Rechazadas").unwrap();
        let mut saw_canc_3d_sla = false;
        let mut saw_canc_gt10_sla = false;
        let mut saw_canc_00500 = false;
        let mut saw_canc_00501 = false;
        for row in canc_range.rows() {
            let texts: Vec<String> = row.iter().map(|c| cell_as_text(Some(c))).collect();
            let first = texts.first().map(String::as_str).unwrap_or("");
            if first == "3 días" {
                assert_eq!(texts.get(1).map(String::as_str), Some("1"));
                saw_canc_3d_sla = true;
            }
            if first == "> 10 días" {
                assert_eq!(texts.get(1).map(String::as_str), Some("1"));
                saw_canc_gt10_sla = true;
            }
            if texts.get(5).map(String::as_str) == Some("00500") {
                assert_eq!(texts.get(15).map(String::as_str), Some(""));
                saw_canc_00500 = true;
            }
            if texts.get(5).map(String::as_str) == Some("00501") {
                assert_eq!(texts.get(15).map(String::as_str), Some(""));
                saw_canc_00501 = true;
            }
        }
        assert!(saw_canc_3d_sla && saw_canc_gt10_sla);
        assert!(saw_canc_00500 && saw_canc_00501);

        // Verificar Reparaciones incluye desglose consolidado Sin Internet -> Fibra Reventada, Sin Internet, Sin Señal y Sub-Top 5
        let rep_range = xl.worksheet_range("Reparaciones").unwrap();
        let mut has_subtop = false;
        let mut has_consolidated_sin_internet = false;
        for row in rep_range.rows() {
            let texts: Vec<String> = row.iter().map(|c| cell_as_text(Some(c))).collect();
            if let Some(first) = texts.first() {
                if first.contains("Colonia Top #1: Colonia Satélite") {
                    has_subtop = true;
                }
                if first == "Sin Internet"
                    && texts.get(1).map(String::as_str)
                        == Some("Fibra Reventada, Sin Internet, Sin Señal")
                {
                    has_consolidated_sin_internet = true;
                }
            }
        }
        assert!(has_subtop);
        assert!(has_consolidated_sin_internet);

        // Verificar que ninguna hoja contenga el texto ambiguo "Sin Empresa / Interno"
        // y que en Sección 7 de Instalaciones "Sin Técnico / Sin Asignar" salga después de las empresas reales
        for s_name in &names {
            let sr = xl.worksheet_range(s_name).unwrap();
            for row in sr.rows() {
                for cell in row {
                    assert!(
                        !cell_as_text(Some(cell)).contains("Sin Empresa / Interno"),
                        "sheet {s_name} must not emit 'Sin Empresa / Interno'"
                    );
                }
            }
        }
        let mut comp_order: Vec<String> = Vec::new();
        let mut in_comp_sec = false;
        for row in inst_range.rows() {
            let texts: Vec<String> = row.iter().map(|c| cell_as_text(Some(c))).collect();
            let first = texts.first().map(String::as_str).unwrap_or("");
            if first == "Empresa / Proveedor" {
                in_comp_sec = true;
                continue;
            }
            if in_comp_sec {
                if first == "TOTAL GENERAL" || first.is_empty() {
                    in_comp_sec = false;
                } else {
                    comp_order.push(first.to_string());
                }
            }
        }
        assert!(
            comp_order.first().map(String::as_str) == Some("Contratista Alfa")
                && comp_order.last().map(String::as_str) == Some("Sin Técnico / Sin Asignar"),
            "real contractors must precede unassigned bucket in Section 7, got {comp_order:?}"
        );

        // Verificar Reincidencias incluye clientes >= 2 OTs (00777 con 4, 00333 con 3, 00222 con 2)
        // y excluye cliente 00111 cuya segunda orden es ANULADA
        let rec_range = xl.worksheet_range("Reincidencias").unwrap();
        let mut saw_00777 = false;
        let mut saw_00333 = false;
        let mut saw_00222 = false;
        let mut saw_00111 = false;
        for row in rec_range.rows() {
            for cell in row {
                let t = cell_as_text(Some(cell));
                if t == "00777" {
                    saw_00777 = true;
                }
                if t == "00333" {
                    saw_00333 = true;
                }
                if t == "00222" {
                    saw_00222 = true;
                }
                if t == "00111" {
                    saw_00111 = true;
                }
            }
        }
        assert!(saw_00777);
        assert!(saw_00333);
        assert!(saw_00222);
        assert!(!saw_00111);
    }

    #[test]
    fn enforces_supervisor_or_higher_rank() {
        let low_rank_user = AuthenticatedUser {
            session_id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            username: "oficial_demo".to_string(),
            full_name: "Oficial Demo".to_string(),
            role_id: Uuid::new_v4(),
            role_code: "OFICIAL_MCT".to_string(),
            role_name: "Oficial MCT".to_string(),
            department: "OPERACIONES".to_string(),
            hierarchy_rank: 30,
            can_view_security_module: false,
            can_manage_roles: false,
            can_manage_users: false,
            can_assign_bases: false,
            all_bases: true,
            allowed_base_ids: Vec::new(),
            all_systems: true,
            allowed_system_ids: Vec::new(),
            allowed_system_codes: Vec::new(),
            must_change_password: false,
            permissions: serde_json::json!({ "can_view_dashboard": true }),
            resolved_flags: None,
        };
        assert!(require_perm(&low_rank_user, "can_view_dashboard", "denied").is_ok());
        assert!(require_perm(&low_rank_user, "can_export_dashboard_excel", "denied").is_err());

        let supervisor_user = AuthenticatedUser {
            hierarchy_rank: 50,
            ..low_rank_user.clone()
        };
        assert!(require_perm(&supervisor_user, "can_view_dashboard", "denied").is_ok());
        assert!(require_perm(&supervisor_user, "can_export_dashboard_excel", "denied").is_ok());

        let revoked_supervisor = AuthenticatedUser {
            permissions: serde_json::json!({
                "can_view_dashboard": true,
                "can_export_dashboard_excel": false
            }),
            ..supervisor_user
        };
        assert!(require_perm(&revoked_supervisor, "can_export_dashboard_excel", "denied").is_err());
    }

    #[test]
    fn renders_heatmap_pngs_conditionally_for_delineated_coverage() {
        let sector = SectorPolygonInput {
            name: "SECTOR NORTE".to_string(),
            color_hex: "#0080FF".to_string(),
            fill_opacity: 0.35,
            polygon_geojson: Some(serde_json::json!({
                "type": "Polygon",
                "coordinates": [[
                    [-88.06, 15.48],
                    [-87.98, 15.48],
                    [-87.98, 15.55],
                    [-88.06, 15.55],
                    [-88.06, 15.48]
                ]]
            })),
        };
        let mut col_coords = HashMap::new();
        col_coords.insert(
            "COLONIA TREJO".to_string(),
            ("Colonia Trejo".to_string(), 15.502, -88.032),
        );
        col_coords.insert(
            "COLONIA SATÉLITE".to_string(),
            ("Colonia Satélite".to_string(), 15.524, -88.005),
        );

        let base_orders = vec![
            sample_order(SampleSpec {
                id_num: 1,
                customer_code: "C100",
                cat_code: "INSTALACION",
                order_type: "Instalación GPON",
                unified_type: "Instalación GPON",
                status_bucket: "EJECUTADA",
                start_str: "2026-12-01",
                end_str: "2026-12-02",
                colonia: "Colonia Trejo",
                tech_name: "Carlos Técnico",
                contractor_name: "Empresa A",
            }),
            sample_order(SampleSpec {
                id_num: 2,
                customer_code: "C101",
                cat_code: "REPARACION",
                order_type: "Sin Señal",
                unified_type: "Sin Internet",
                status_bucket: "EJECUTADA",
                start_str: "2026-12-02",
                end_str: "2026-12-03",
                colonia: "Colonia Satélite",
                tech_name: "Luis Reparador",
                contractor_name: "Empresa B",
            }),
        ];

        let input_both = DashboardWorkbookInput {
            generated_at_label: "2026-12-16 14:00 UTC".to_string(),
            generated_by: "Supervisor Demo".to_string(),
            period_label: "Mes 2026-12".to_string(),
            filename_period_slug: "2026-12".to_string(),
            bases_label: "SAN PEDRO SULA".to_string(),
            can_view_techs: true,
            can_view_recurrence: false,
            can_view_warranties: false,
            categories: vec![
                ExportCategoryInfo {
                    code: "INSTALACION".to_string(),
                    display_name: "Instalación".to_string(),
                    sheet_title: "Instalaciones".to_string(),
                },
                ExportCategoryInfo {
                    code: "REPARACION".to_string(),
                    display_name: "Reparación".to_string(),
                    sheet_title: "Reparaciones".to_string(),
                },
            ],
            order_types: Vec::new(),
            contractors: Vec::new(),
            orders: base_orders.clone(),
            warranties: Vec::new(),
            warranty_tech_impacts: Vec::new(),
            sectors_geo: vec![sector.clone()],
            col_coords: col_coords.clone(),
        };

        let bytes_both = render_dashboard_workbook(&input_both).expect("both heatmaps xlsx");
        let mut archive = zip::ZipArchive::new(Cursor::new(&bytes_both)).expect("open zip");
        let mut png_names: Vec<String> = archive
            .file_names()
            .flatten()
            .filter(|n| n.starts_with("xl/media/") && n.ends_with(".png"))
            .map(|n| n.into_owned())
            .collect();
        png_names.sort();
        assert_eq!(png_names.len(), 2, "expected 2 heatmap PNGs when both categories have coverage and pins");
        for name in &png_names {
            use std::io::Read;
            let mut f = archive.by_name(name).unwrap();
            let mut hdr = [0u8; 8];
            f.read_exact(&mut hdr).unwrap();
            assert_eq!(&hdr, b"\x89PNG\r\n\x1a\n");
        }

        // Si Reparaciones no tiene OTs geolocalizadas, solo debe insertarse 1 PNG (Instalaciones)
        let input_only_inst = DashboardWorkbookInput {
            orders: vec![base_orders[0].clone()],
            ..input_both
        };
        let bytes_one = render_dashboard_workbook(&input_only_inst).expect("single heatmap xlsx");
        let archive_one = zip::ZipArchive::new(Cursor::new(&bytes_one)).expect("open zip");
        let png_one = archive_one
            .file_names()
            .flatten()
            .filter(|n| n.starts_with("xl/media/") && n.ends_with(".png"))
            .count();
        assert_eq!(png_one, 1, "must only render PNG for the category with geolocated orders");
    }

    #[tokio::test]
    async fn export_excel_endpoint_executes_real_sql_and_enforces_rbac_and_filters() {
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
        let b_id = Uuid::new_v4();
        let c_id = Uuid::new_v4();
        let t_id = Uuid::new_v4();
        let sec_id = Uuid::new_v4();
        let b_code = format!("EXB{}", &tag[..4]);
        let b_name = format!("Base Export {}", tag);
        let c_name = format!("Empresa Export {}", tag);
        let t_name = format!("Tech Export {}", tag);
        let col_name = format!("Colonia Export {}", tag);
        let ot_inst = format!("OT_EX_INST_{}", tag);
        let ot_rep = format!("OT_EX_REP_{}", tag);
        let cust_in_month = format!("EXM_{}_1", tag);
        let cust_out_month = format!("EXO_{}_2", tag);
        let cust_canc_month = format!("EXC_{}_3", tag);
        let mut inserted_wos = Vec::new();

        let setup_and_assert: Result<(), String> = async {
            sqlx::query("INSERT INTO bases (id, code, name, is_active) VALUES ($1, $2, $3, TRUE)")
                .bind(b_id)
                .bind(&b_code)
                .bind(&b_name)
                .execute(pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;

            sqlx::query("INSERT INTO contractors (id, name, is_active, default_daily_limit, warranty_category_codes) VALUES ($1, $2, TRUE, 20, ARRAY[]::text[])")
                .bind(c_id)
                .bind(&c_name)
                .execute(pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;

            sqlx::query("INSERT INTO technicians (id, code, full_name, base_id, contractor_id, is_active) VALUES ($1, $2, $3, $4, $5, TRUE)")
                .bind(t_id)
                .bind(format!("EXT{}", &tag[..4]))
                .bind(&t_name)
                .bind(b_id)
                .bind(c_id)
                .execute(pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;

            let poly_json = serde_json::json!({
                "type": "Polygon",
                "coordinates": [[
                    [-88.06, 15.48],
                    [-87.98, 15.48],
                    [-87.98, 15.55],
                    [-88.06, 15.55],
                    [-88.06, 15.48]
                ]]
            });
            sqlx::query("INSERT INTO sectors (id, name, code, base_id, is_active, polygon_geojson) VALUES ($1, $2, $3, $4, TRUE, $5)")
                .bind(sec_id)
                .bind(format!("SECTOR_EX_{}", tag))
                .bind(format!("SE{}", &tag[..4]))
                .bind(b_id)
                .bind(&poly_json)
                .execute(pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;

            sqlx::query("INSERT INTO jireh_colonia_sectors (colonia_name, sector_id) VALUES ($1, $2)")
                .bind(&col_name)
                .bind(sec_id)
                .execute(pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;

            sqlx::query("INSERT INTO colonia_locations (colonia_name, base_id, latitude, longitude, source) VALUES ($1, $2, 15.512, -88.021, 'MANUAL')")
                .bind(&col_name)
                .bind(b_id)
                .execute(pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;

            sqlx::query("INSERT INTO order_type_configs (name, is_ense_applicable, operation_category, unified_type_name) VALUES ($1, TRUE, 'INSTALACION', 'Instalación GPON'), ($2, TRUE, 'REPARACION', 'Sin Internet')")
                .bind(&ot_inst)
                .bind(&ot_rep)
                .execute(pool.as_ref())
                .await
                .map_err(|e| e.to_string())?;

            // Insertar 1 OT dentro de 2026-11 con demora 6 días (>5d), 1 OT anulada en 2026-11, 1 OT fuera de filtro (2026-10),
            // 1 segunda OT abierta sin técnico para el mismo cliente en 2026-11 (dispara Reincidencias >= 2 y "Sin Técnico / Sin Asignar")
            // y 1 OT con técnico de origen sin vincular ("Sin Empresa (Técnico sin vincular)")
            let w1 = Uuid::new_v4();
            let w2 = Uuid::new_v4();
            let w3 = Uuid::new_v4();
            let w4 = Uuid::new_v4();
            let w5 = Uuid::new_v4();
            inserted_wos.extend([w1, w2, w3, w4, w5]);

            sqlx::query(
                r#"
                INSERT INTO work_orders (
                    id, customer_code, customer_name, sequential, order_type,
                    resolved_category, resolved_tab, jireh_official_status, base_id, colonia, address_detail,
                    order_date, origin_registered_at, jireh_completed_at, jireh_official_tech,
                    scheduled_technician_id, resolved_jireh_tech_id, is_excluded_from_ense,
                    created_at, updated_at
                ) VALUES
                (
                    $1, $4, 'Cliente En Mes', '88001', $7,
                    'INSTALACION', 'EJECUTADA', 'Terminado', $9, $10, 'Calle 1 Casa 2',
                    '2026-11-02'::date, '2026-11-02T10:00:00Z'::timestamptz, '2026-11-08T16:00:00Z'::timestamptz, NULL,
                    $11, $11, FALSE, '2026-11-02T10:00:00Z'::timestamptz, '2026-11-08T16:00:00Z'::timestamptz
                ),
                (
                    $2, $5, 'Cliente Fuera Mes', '88002', $8,
                    'REPARACION', 'EJECUTADA', 'Terminado', $9, $10, 'Calle 9 Casa 9',
                    '2026-10-15'::date, '2026-10-15T10:00:00Z'::timestamptz, '2026-10-16T16:00:00Z'::timestamptz, NULL,
                    $11, $11, FALSE, '2026-10-15T10:00:00Z'::timestamptz, '2026-10-16T16:00:00Z'::timestamptz
                ),
                (
                    $3, $6, 'Cliente Anulada Mes', '88003', $7,
                    'INSTALACION', 'ANULADA', 'Rechazada', $9, $10, 'Calle 4 Casa 5',
                    '2026-11-03'::date, '2026-11-03T10:00:00Z'::timestamptz, '2026-11-10T16:00:00Z'::timestamptz, NULL,
                    $11, $11, FALSE, '2026-11-03T10:00:00Z'::timestamptz, '2026-11-10T16:00:00Z'::timestamptz
                ),
                (
                    $12, $4, 'Cliente En Mes', '88004', $7,
                    'INSTALACION', 'ABIERTA', 'Pendiente', $9, $10, 'Calle 1 Casa 2',
                    '2026-11-09'::date, '2026-11-09T10:00:00Z'::timestamptz, NULL, NULL,
                    NULL, NULL, FALSE, '2026-11-09T10:00:00Z'::timestamptz, '2026-11-09T10:00:00Z'::timestamptz
                ),
                (
                    $13, $14, 'Cliente Origen Sin Vincular', '88005', $7,
                    'INSTALACION', 'EJECUTADA', 'Terminado', $9, $10, 'Calle 7 Casa 8',
                    '2026-11-04'::date, '2026-11-04T10:00:00Z'::timestamptz, '2026-11-05T16:00:00Z'::timestamptz, 'SAC CNB SPS',
                    NULL, NULL, FALSE, '2026-11-04T10:00:00Z'::timestamptz, '2026-11-05T16:00:00Z'::timestamptz
                )
                "#,
            )
            .bind(w1)
            .bind(w2)
            .bind(w3)
            .bind(&cust_in_month)
            .bind(&cust_out_month)
            .bind(&cust_canc_month)
            .bind(&ot_inst)
            .bind(&ot_rep)
            .bind(b_id)
            .bind(&col_name)
            .bind(t_id)
            .bind(w4)
            .bind(w5)
            .bind(format!("EXU_{}_4", tag))
            .execute(pool.as_ref())
            .await
            .map_err(|e| format!("insert wos: {e}"))?;

            let official_user = AuthenticatedUser {
                session_id: Uuid::new_v4(),
                user_id: Uuid::new_v4(),
                username: "oficial_ex".to_string(),
                full_name: "Oficial Export".to_string(),
                role_id: Uuid::new_v4(),
                role_code: "OFICIAL_MCT".to_string(),
                role_name: "Oficial MCT".to_string(),
                department: "OPERACIONES".to_string(),
                hierarchy_rank: 30,
                can_view_security_module: false,
                can_manage_roles: false,
                can_manage_users: false,
                can_assign_bases: false,
                all_bases: true,
                allowed_base_ids: Vec::new(),
                all_systems: true,
                allowed_system_ids: Vec::new(),
                allowed_system_codes: Vec::new(),
                must_change_password: false,
                permissions: serde_json::json!({
                    "can_view_dashboard": true,
                    "can_view_dashboard_technicians": true,
                    "can_view_dashboard_recurrence": true,
                    "can_view_dashboard_warranties": true
                }),
                resolved_flags: None,
            };

            let q_params = DashboardQueryParams {
                base: None,
                bases: Some(b_name.clone()),
                base_mode: Some("include".to_string()),
                limit: None,
                category: None,
                date_from: None,
                date_to: None,
                month: Some("2026-11".to_string()),
            };

            let denied = export_dashboard_excel(
                State(Some(pool.clone())),
                Extension(official_user.clone()),
                Query(q_params),
            )
            .await;
            assert_eq!(denied.err().map(|(s, _)| s), Some(StatusCode::FORBIDDEN));

            let mut supervisor_revoked_export = official_user.clone();
            supervisor_revoked_export.hierarchy_rank = 50;
            supervisor_revoked_export.role_code = "SUPERVISOR_MCT".to_string();
            supervisor_revoked_export.permissions = serde_json::json!({
                "can_view_dashboard": true,
                "can_export_dashboard_excel": false,
                "can_view_dashboard_technicians": true,
                "can_view_dashboard_recurrence": true,
                "can_view_dashboard_warranties": true
            });
            let denied_revoked = export_dashboard_excel(
                State(Some(pool.clone())),
                Extension(supervisor_revoked_export),
                Query(DashboardQueryParams {
                    base: None,
                    bases: Some(b_name.clone()),
                    base_mode: Some("include".to_string()),
                    limit: None,
                    category: None,
                    date_from: None,
                    date_to: None,
                    month: Some("2026-11".to_string()),
                }),
            )
            .await;
            assert_eq!(
                denied_revoked.err().map(|(s, _)| s),
                Some(StatusCode::FORBIDDEN)
            );

            let supervisor_user = AuthenticatedUser {
                hierarchy_rank: 50,
                role_code: "SUPERVISOR_MCT".to_string(),
                ..official_user
            };
            let q_params_ok = DashboardQueryParams {
                base: None,
                bases: Some(b_name.clone()),
                base_mode: Some("include".to_string()),
                limit: None,
                category: None,
                date_from: None,
                date_to: None,
                month: Some("2026-11".to_string()),
            };

            let resp = export_dashboard_excel(
                State(Some(pool.clone())),
                Extension(supervisor_user),
                Query(q_params_ok),
            )
            .await
            .map_err(|(s, m)| format!("supervisor export failed: {s} {m}"))?;

            assert_eq!(resp.status(), StatusCode::OK);
            let ct = resp
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            assert!(ct.contains("spreadsheetml.sheet"));

            let bytes = axum::body::to_bytes(resp.into_body(), 16 * 1024 * 1024)
                .await
                .map_err(|e| format!("read response body: {e}"))?;
            let bytes_vec = bytes.to_vec();
            let media_cnt = {
                let archive = zip::ZipArchive::new(Cursor::new(&bytes_vec))
                    .map_err(|e| format!("zip inspect: {e}"))?;
                archive
                    .file_names()
                    .flatten()
                    .filter(|n| n.starts_with("xl/media/") && n.ends_with(".png"))
                    .count()
            };
            assert_eq!(media_cnt, 1, "expected 1 SQL-driven PNG heatmap for Instalaciones only");

            let mut xl: Xlsx<Cursor<Vec<u8>>> = open_workbook_from_rs(Cursor::new(bytes_vec))
                .map_err(|e| format!("calamine parse: {e}"))?;

            let inst_range = xl
                .worksheet_range("Instalaciones")
                .map_err(|e| format!("sheet Instalaciones: {e}"))?;
            let mut found_in_month = false;
            let mut found_out_month = false;
            for row in inst_range.rows() {
                for cell in row {
                    let v = cell_as_text(Some(cell));
                    if v == cust_in_month {
                        found_in_month = true;
                    }
                    if v == cust_out_month {
                        found_out_month = true;
                    }
                }
            }
            assert!(found_in_month, "expected 2026-11 6-day delayed order in Instalaciones");
            assert!(!found_out_month, "did not expect 2026-10 order under 2026-11 filter");

            let canc_range = xl
                .worksheet_range("Anuladas y Rechazadas")
                .map_err(|e| format!("sheet Anuladas y Rechazadas: {e}"))?;
            let mut found_canc = false;
            for row in canc_range.rows() {
                for cell in row {
                    if cell_as_text(Some(cell)) == cust_canc_month {
                        found_canc = true;
                    }
                }
            }
            assert!(found_canc, "expected 2026-11 canceled/rejected order in Anuladas y Rechazadas");

            let mut found_unassigned_label = false;
            let mut found_unlinked_label = false;
            for row in inst_range.rows() {
                for cell in row {
                    let t = cell_as_text(Some(cell));
                    assert!(
                        !t.contains("Sin Empresa / Interno"),
                        "SQL export must never emit 'Sin Empresa / Interno'"
                    );
                    if t == "Sin Técnico / Sin Asignar" {
                        found_unassigned_label = true;
                    }
                    if t == "Sin Empresa (Técnico sin vincular)" {
                        found_unlinked_label = true;
                    }
                }
            }
            assert!(found_unassigned_label, "expected 'Sin Técnico / Sin Asignar' in Instalaciones");
            assert!(found_unlinked_label, "expected 'Sin Empresa (Técnico sin vincular)' in Instalaciones");

            let rec_range = xl
                .worksheet_range("Reincidencias")
                .map_err(|e| format!("sheet Reincidencias: {e}"))?;
            let mut found_sql_rec = false;
            for row in rec_range.rows() {
                for cell in row {
                    if cell_as_text(Some(cell)) == cust_in_month {
                        found_sql_rec = true;
                    }
                }
            }
            assert!(found_sql_rec, "expected 2-OT recurring customer {cust_in_month} in SQL Reincidencias");
            Ok(())
        }
        .await;

        // Limpieza garantizada de registros sintéticos en base aislada
        for wid in inserted_wos {
            let _ = sqlx::query("DELETE FROM work_orders WHERE id = $1")
                .bind(wid)
                .execute(pool.as_ref())
                .await;
        }
        let _ = sqlx::query("DELETE FROM colonia_locations WHERE colonia_name = $1")
            .bind(&col_name)
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM jireh_colonia_sectors WHERE colonia_name = $1")
            .bind(&col_name)
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM order_type_configs WHERE name = $1 OR name = $2")
            .bind(&ot_inst)
            .bind(&ot_rep)
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM sectors WHERE id = $1")
            .bind(sec_id)
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM technicians WHERE id = $1")
            .bind(t_id)
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM contractors WHERE id = $1")
            .bind(c_id)
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM bases WHERE id = $1")
            .bind(b_id)
            .execute(pool.as_ref())
            .await;

        setup_and_assert.expect("export excel integration test failed");
    }

    #[tokio::test]
    async fn wave7_blk3_excel_pool_batching_semaphore_and_cancel_guarantees() {
        dotenvy::dotenv().ok();
        let url = std::env::var("TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .expect("TEST_DATABASE_URL or DATABASE_URL must be set");
        let admin_pool = Arc::new(
            sqlx::postgres::PgPoolOptions::new()
                .max_connections(10)
                .connect(&url)
                .await
                .expect("connect admin pool"),
        );
        crate::db::run_migrations(admin_pool.as_ref())
            .await
            .expect("migrations ok");

        let tag = Uuid::new_v4().simple().to_string()[..8].to_uppercase();
        let b_id = Uuid::new_v4();
        let c_id = Uuid::new_v4();
        let t_id = Uuid::new_v4();
        let sec_id = Uuid::new_v4();
        let b_code = format!("BNB{}", &tag[..4]);
        let b_name = format!("Base Bench {}", tag);
        let c_name = format!("Empresa Bench {}", tag);
        let t_name = format!("Tech Bench {}", tag);
        let col_name = format!("Colonia Bench {}", tag);
        let ot_inst = format!("OT_BN_INST_{}", tag);
        let ot_rep = format!("OT_BN_REP_{}", tag);
        let ot_gar = format!("OT_BN_GAR_{}", tag);

        let setup_res: Result<(), String> = async {
            sqlx::query("INSERT INTO bases (id, code, name, is_active) VALUES ($1, $2, $3, TRUE)")
                .bind(b_id).bind(&b_code).bind(&b_name)
                .execute(admin_pool.as_ref()).await.map_err(|e| e.to_string())?;
            sqlx::query("INSERT INTO contractors (id, name, is_active, default_daily_limit, warranty_category_codes) VALUES ($1, $2, TRUE, 50, ARRAY['GARANTIA_DE_SERVICIOS']::text[])")
                .bind(c_id).bind(&c_name)
                .execute(admin_pool.as_ref()).await.map_err(|e| e.to_string())?;
            sqlx::query("INSERT INTO technicians (id, code, full_name, base_id, contractor_id, is_active) VALUES ($1, $2, $3, $4, $5, TRUE)")
                .bind(t_id).bind(format!("BNT{}", &tag[..4])).bind(&t_name).bind(b_id).bind(c_id)
                .execute(admin_pool.as_ref()).await.map_err(|e| e.to_string())?;
            let poly_json = serde_json::json!({
                "type": "Polygon",
                "coordinates": [[[-88.06, 15.48], [-87.98, 15.48], [-87.98, 15.55], [-88.06, 15.55], [-88.06, 15.48]]]
            });
            sqlx::query("INSERT INTO sectors (id, name, code, base_id, is_active, polygon_geojson) VALUES ($1, $2, $3, $4, TRUE, $5)")
                .bind(sec_id).bind(format!("SECTOR_BN_{}", tag)).bind(format!("SB{}", &tag[..4])).bind(b_id).bind(&poly_json)
                .execute(admin_pool.as_ref()).await.map_err(|e| e.to_string())?;
            sqlx::query("INSERT INTO jireh_colonia_sectors (colonia_name, sector_id) VALUES ($1, $2)")
                .bind(&col_name).bind(sec_id)
                .execute(admin_pool.as_ref()).await.map_err(|e| e.to_string())?;
            sqlx::query("INSERT INTO colonia_locations (colonia_name, base_id, latitude, longitude, source) VALUES ($1, $2, 15.512, -88.021, 'MANUAL')")
                .bind(&col_name).bind(b_id)
                .execute(admin_pool.as_ref()).await.map_err(|e| e.to_string())?;
            sqlx::query(
                "INSERT INTO order_type_configs (name, is_ense_applicable, operation_category, unified_type_name) VALUES \
                 ($1, TRUE, 'INSTALACION', 'Instalación GPON'), \
                 ($2, TRUE, 'REPARACION', 'Sin Internet'), \
                 ($3, TRUE, 'GARANTIA_DE_SERVICIOS', 'Garantía Servicio')"
            )
            .bind(&ot_inst).bind(&ot_rep).bind(&ot_gar)
            .execute(admin_pool.as_ref()).await.map_err(|e| e.to_string())?;

            // 3,200 órdenes sintéticas (incluyendo 2,700 ABIERTA programadas para comprobar eliminación del LIMIT 2500)
            sqlx::query(
                r#"
                INSERT INTO work_orders (
                    id, customer_code, customer_name, sequential, order_type,
                    resolved_category, resolved_tab, jireh_official_status, base_id, colonia, address_detail,
                    order_date, origin_registered_at, scheduled_date, jireh_completed_at, jireh_official_tech,
                    scheduled_technician_id, resolved_jireh_tech_id, is_excluded_from_ense, created_at, updated_at
                )
                SELECT
                    gen_random_uuid(),
                    CASE WHEN g <= 500 THEN 'BNC_' || $1 || '_' || ((g - 1) % 250 + 1)::text
                         ELSE 'BNC_' || $1 || '_' || (250 + g)::text END,
                    'Cliente Bench ' || g::text,
                    'BN' || $1 || LPAD(g::text, 5, '0'),
                    CASE WHEN g % 10 = 0 THEN $4
                         WHEN g % 3 = 0 THEN $3
                         ELSE $2 END,
                    CASE WHEN g % 10 = 0 THEN 'GARANTIA_DE_SERVICIOS'
                         WHEN g % 3 = 0 THEN 'REPARACION'
                         ELSE 'INSTALACION' END,
                    CASE WHEN g <= 2700 THEN 'ABIERTA'
                         WHEN g <= 3050 THEN 'EJECUTADA'
                         ELSE 'ANULADA' END,
                    CASE WHEN g <= 2700 THEN 'Pendiente'
                         WHEN g <= 3050 THEN 'Terminado'
                         ELSE 'Anulada' END,
                    $5,
                    $6,
                    'Calle Bench #' || g::text,
                    DATE '2026-11-01' + ((g % 25) * INTERVAL '1 day'),
                    (DATE '2026-11-01' + ((g % 25) * INTERVAL '1 day'))::timestamptz + INTERVAL '9 hours',
                    CASE WHEN g <= 2700 THEN DATE '2026-11-28' ELSE NULL END,
                    CASE WHEN g > 2700 THEN (DATE '2026-11-01' + (((g % 25) + (g % 7)) * INTERVAL '1 day'))::timestamptz + INTERVAL '16 hours' ELSE NULL END,
                    NULL,
                    $7,
                    $7,
                    FALSE,
                    (DATE '2026-11-01' + ((g % 25) * INTERVAL '1 day'))::timestamptz + ((g % 600) * INTERVAL '1 second'),
                    NOW()
                FROM generate_series(1, 3200) AS g
                "#,
            )
            .bind(&tag)
            .bind(&ot_inst)
            .bind(&ot_rep)
            .bind(&ot_gar)
            .bind(b_id)
            .bind(&col_name)
            .bind(t_id)
            .execute(admin_pool.as_ref())
            .await
            .map_err(|e| format!("insert bench wos: {e}"))?;

            let user = AuthenticatedUser {
                session_id: Uuid::new_v4(),
                user_id: Uuid::new_v4(),
                username: "bench_ger".to_string(),
                full_name: "Bench Gerente".to_string(),
                role_id: Uuid::new_v4(),
                role_code: "GERENTE".to_string(),
                role_name: "Gerente".to_string(),
                department: "GERENCIA".to_string(),
                hierarchy_rank: 90,
                can_view_security_module: true,
                can_manage_roles: true,
                can_manage_users: true,
                can_assign_bases: true,
                all_bases: false,
                allowed_base_ids: vec![b_id],
                all_systems: true,
                allowed_system_ids: vec![],
                allowed_system_codes: vec![],
                must_change_password: false,
                permissions: serde_json::json!({
                    "can_view_dashboard": true,
                    "can_export_dashboard_excel": true,
                    "can_view_dashboard_technicians": true,
                    "can_view_dashboard_recurrence": true,
                    "can_view_dashboard_warranties": true,
                    "can_view_field_visibility": true,
                    "can_export_field_visibility": true
                }),
                resolved_flags: None,
            };
            let mk_params = || DashboardQueryParams {
                base: None,
                bases: Some(b_name.clone()),
                base_mode: Some("include".to_string()),
                limit: None,
                category: None,
                date_from: None,
                date_to: None,
                month: Some("2026-11".to_string()),
            };

            println!(
                "AFTER_STRUCT_SIZES ExportWorkOrderSqlRow={}B ExportOrderRecord={}B ExportWarrantyRecord={}B",
                std::mem::size_of::<ExportWorkOrderSqlRow>(),
                std::mem::size_of::<ExportOrderRecord>(),
                std::mem::size_of::<ExportWarrantyRecord>(),
            );

            // 1) Pool con 1 sola conexión: ANTES fallaba con 503; AHORA debe completar 200 OK
            //    tanto Dashboard Excel (incl. Reincidencia/Garantías) como Visibilidad en Campo.
            let pool_1 = Arc::new(
                sqlx::postgres::PgPoolOptions::new()
                    .max_connections(1)
                    .acquire_timeout(std::time::Duration::from_millis(1200))
                    .connect(&url)
                    .await
                    .expect("connect pool_1"),
            );
            let t1 = std::time::Instant::now();
            let res_1 = export_dashboard_excel(
                State(Some(pool_1.clone())),
                Extension(user.clone()),
                Query(mk_params()),
            )
            .await
            .expect("export_dashboard_excel MUST succeed with max_connections = 1");
            assert_eq!(res_1.status(), StatusCode::OK);
            let xlsx_1_bytes = axum::body::to_bytes(res_1.into_body(), 20 * 1024 * 1024)
                .await
                .map_err(|e| e.to_string())?;
            println!(
                "AFTER_MAX_CONN_1 status=OK(200) elapsed_ms={} xlsx_bytes={}",
                t1.elapsed().as_millis(),
                xlsx_1_bytes.len()
            );

            // Verificar exactitud de números y fórmulas en Resumen del libro generado con max_connections = 1
            let mut wb1: calamine::Xlsx<_> = calamine::open_workbook_from_rs(
                Cursor::new(xlsx_1_bytes.as_ref()),
            )
            .map_err(|e: calamine::XlsxError| e.to_string())?;
            let sum_range = calamine::Reader::worksheet_range(&mut wb1, "Resumen")
                .map_err(|e| e.to_string())?;
            let sum_formulas = calamine::Reader::worksheet_formula(&mut wb1, "Resumen")
                .map_err(|e| e.to_string())?;
            let mut found_total_3200 = false;
            for r in sum_range.rows() {
                let c0 = cell_as_text(r.first());
                let c2 = cell_as_text(r.get(2));
                let c3 = cell_as_text(r.get(3));
                let c4 = cell_as_text(r.get(4));
                if c0 == "Total Consolidado" && c2 == "2700" && c3 == "350" && c4 == "150" {
                    found_total_3200 = true;
                    break;
                }
            }
            let has_sum_formula = sum_formulas
                .rows()
                .any(|fr| fr.iter().any(|f| f.contains("SUM(") || f.contains('+')));
            if !found_total_3200 || !has_sum_formula {
                return Err(format!(
                    "expected exact batch-aggregated KPIs (2700/350/150) and formulas in Resumen: found={found_total_3200} formulas={has_sum_formula}"
                ));
            }

            // Visibilidad en Campo con max_connections = 1 y 2,700 filas (sin LIMIT 2500 silencioso)
            let fv_params = crate::models::FieldVisibilityQueryParams {
                bases: Some(b_name.clone()),
                base_mode: Some("include".to_string()),
                ..Default::default()
            };
            let t_fv = std::time::Instant::now();
            let fv_resp = crate::routes::orders::export_field_visibility_excel(
                State(Some(pool_1.clone())),
                Extension(user.clone()),
                Query(fv_params),
            )
            .await
            .map_err(|(_, m)| m)?;
            let fv_bytes = axum::body::to_bytes(fv_resp.into_body(), 20 * 1024 * 1024)
                .await
                .map_err(|e| e.to_string())?;
            let mut fv_wb: calamine::Xlsx<_> = calamine::open_workbook_from_rs(
                Cursor::new(fv_bytes.as_ref()),
            )
            .map_err(|e: calamine::XlsxError| e.to_string())?;
            let detail_range = calamine::Reader::worksheet_range(&mut fv_wb, "Asignaciones en Campo")
                .map_err(|e| e.to_string())?;
            let mut data_rows = 0usize;
            for r in detail_range.rows() {
                for c in r {
                    if cell_as_text(Some(c)).starts_with(&format!("BNC_{}_", tag)) {
                        data_rows += 1;
                        break;
                    }
                }
            }
            println!(
                "AFTER_FIELD_VIS_2700_ORDERS exported_detail_rows={} elapsed_ms={} xlsx_bytes={}",
                data_rows,
                t_fv.elapsed().as_millis(),
                fv_bytes.len()
            );
            if data_rows != 2700 {
                return Err(format!(
                    "Field Visibility Excel must export all 2700 matching rows without LIMIT 2500, got {data_rows}"
                ));
            }
            pool_1.close().await;

            // 2) Tiempos desglosados en pool normal + consumo de input por valor
            let pool_20 = Arc::new(
                sqlx::postgres::PgPoolOptions::new()
                    .max_connections(20)
                    .connect(&url)
                    .await
                    .expect("connect pool_20"),
            );
            let cancel_none = AtomicBool::new(false);
            let t_load = std::time::Instant::now();
            let loaded_input = load_dashboard_workbook_input(
                pool_20.as_ref(),
                &user,
                &mk_params(),
                &cancel_none,
            )
            .await
            .map_err(|(_, m)| m)?;
            let load_ms = t_load.elapsed().as_millis();
            let ord_len = loaded_input.orders.len();
            let war_len = loaded_input.warranties.len();
            let sec_len = loaded_input.sectors_geo.len();
            assert_eq!(ord_len, 3200);
            let t_render = std::time::Instant::now();
            let rendered = render_dashboard_workbook_owned(loaded_input, &cancel_none)?;
            let render_ms = t_render.elapsed().as_millis();
            println!(
                "AFTER_SINGLE orders={} warranties={} sectors={} load_ms={} render_ms={} total_ms={} xlsx_bytes={}",
                ord_len,
                war_len,
                sec_len,
                load_ms,
                render_ms,
                load_ms + render_ms,
                rendered.len()
            );
            drop(rendered);
            pool_20.close().await;

            // 3) 6 exportaciones simultáneas en pool restringido (max_connections = 4):
            //    ANTES fallaban 3/6 con 503; AHORA semáforo (3) + 1 conexión/export -> 6/6 OK
            let pool_4 = Arc::new(
                sqlx::postgres::PgPoolOptions::new()
                    .max_connections(4)
                    .acquire_timeout(std::time::Duration::from_secs(3))
                    .connect(&url)
                    .await
                    .expect("connect pool_4"),
            );
            let t_conc = std::time::Instant::now();
            let mut handles = Vec::new();
            for _ in 0..6 {
                let p = pool_4.clone();
                let u = user.clone();
                let qp = mk_params();
                handles.push(tokio::spawn(async move {
                    let s = std::time::Instant::now();
                    let r = export_dashboard_excel(State(Some(p)), Extension(u), Query(qp)).await;
                    (r.map(|resp| resp.status()), s.elapsed().as_millis())
                }));
            }
            let mut ok_cnt = 0usize;
            let mut err_cnt = 0usize;
            let mut max_lat = 0u128;
            for h in handles {
                match h.await.unwrap() {
                    (Ok(_), ms) => {
                        ok_cnt += 1;
                        max_lat = max_lat.max(ms);
                    }
                    (Err((st, msg)), ms) => {
                        err_cnt += 1;
                        max_lat = max_lat.max(ms);
                        println!("AFTER_CONC_ERR status={} ms={} msg={}", st, ms, msg);
                    }
                }
            }
            println!(
                "AFTER_6_CONCURRENT_MAX_CONN_4 ok={} err={} wall_ms={} max_req_ms={}",
                ok_cnt,
                err_cnt,
                t_conc.elapsed().as_millis(),
                max_lat
            );
            assert_eq!(ok_cnt, 6, "all 6 concurrent exports must succeed without pool exhaustion");
            assert_eq!(err_cnt, 0);

            // 4) Saturación explícita del semáforo -> HTTP 429 comprensible (sin bloquear ni tumbar pool)
            let held = DASHBOARD_EXCEL_EXPORT_SEMAPHORE
                .clone()
                .acquire_many_owned(DASHBOARD_EXPORT_MAX_PERMITS as u32)
                .await
                .expect("acquire all dashboard export permits");
            let rejected = export_dashboard_excel_with_semaphore(
                Some(pool_4.clone()),
                user.clone(),
                mk_params(),
                &DASHBOARD_EXCEL_EXPORT_SEMAPHORE,
                std::time::Duration::from_millis(60),
            )
            .await;
            drop(held);
            let (rej_status, rej_msg) = rejected.expect_err("saturated semaphore must return 429");
            assert_eq!(rej_status, StatusCode::TOO_MANY_REQUESTS);
            assert!(rej_msg.contains("demasiadas exportaciones"));

            // 5) Cancelación segura ante interrupción de cliente (Drop de ExportCancelGuard)
            let (guard, cancel_flag) = ExportCancelGuard::new();
            assert!(!cancel_flag.load(std::sync::atomic::Ordering::Acquire));
            drop(guard);
            assert!(cancel_flag.load(std::sync::atomic::Ordering::Acquire));
            let cancelled_load = load_dashboard_workbook_input(
                pool_4.as_ref(),
                &user,
                &mk_params(),
                &cancel_flag,
            )
            .await;
            assert_eq!(cancelled_load.err().map(|(s, _)| s), Some(StatusCode::REQUEST_TIMEOUT));

            pool_4.close().await;
            Ok(())
        }
        .await;

        let _ = sqlx::query("DELETE FROM work_orders WHERE base_id = $1")
            .bind(b_id).execute(admin_pool.as_ref()).await;
        let _ = sqlx::query("DELETE FROM colonia_locations WHERE colonia_name = $1")
            .bind(&col_name).execute(admin_pool.as_ref()).await;
        let _ = sqlx::query("DELETE FROM jireh_colonia_sectors WHERE colonia_name = $1")
            .bind(&col_name).execute(admin_pool.as_ref()).await;
        let _ = sqlx::query("DELETE FROM order_type_configs WHERE name IN ($1, $2, $3)")
            .bind(&ot_inst).bind(&ot_rep).bind(&ot_gar).execute(admin_pool.as_ref()).await;
        let _ = sqlx::query("DELETE FROM sectors WHERE id = $1")
            .bind(sec_id).execute(admin_pool.as_ref()).await;
        let _ = sqlx::query("DELETE FROM technicians WHERE id = $1")
            .bind(t_id).execute(admin_pool.as_ref()).await;
        let _ = sqlx::query("DELETE FROM contractors WHERE id = $1")
            .bind(c_id).execute(admin_pool.as_ref()).await;
        let _ = sqlx::query("DELETE FROM bases WHERE id = $1")
            .bind(b_id).execute(admin_pool.as_ref()).await;

        setup_res.expect("wave7_blk3_excel_pool_batching_semaphore_and_cancel_guarantees failed");
    }
}
