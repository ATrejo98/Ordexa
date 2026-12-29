use std::collections::{BTreeMap, HashMap};
use std::io::Cursor;
use std::sync::atomic::AtomicBool;

use chrono::{DateTime, Utc};
use image::codecs::jpeg::JpegEncoder;
use image::{ImageFormat, ImageReader, Limits};
use rust_xlsxwriter::{
    Color, Format, FormatAlign, FormatBorder, Image, Workbook, Worksheet,
};
use uuid::Uuid;

use crate::models::{ChecklistInspectionAnswerView, ChecklistInspectionDetail};
use crate::services::export_security::{check_export_not_cancelled, sanitize_spreadsheet_cell};

const COMPANY_BANNER_PNG: &[u8] = include_bytes!("../../assets/checklist-company-banner.png");

#[derive(Debug, Clone)]
pub struct ChecklistExcelAttachment {
    pub item_id: Option<Uuid>,
    pub caption: Option<String>,
    pub mime_type: String,
    pub created_at: DateTime<Utc>,
    pub image_data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct ConsolidatedChecklistPhoto {
    pub inspection_date: chrono::NaiveDate,
    pub technician_name: String,
    pub template_name: String,
    pub item_label: Option<String>,
    pub caption: Option<String>,
    pub mime_type: String,
    pub image_data: Vec<u8>,
}

pub struct IndividualChecklistExcelInput {
    pub detail: ChecklistInspectionDetail,
    pub technician_code: Option<String>,
    pub assistant_codes: HashMap<Uuid, String>,
    pub attachments: Vec<ChecklistExcelAttachment>,
}

fn excel_image_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(32 * 1024 * 1024);
    limits
}

/// Convierte cualquier imagen válida de checklist (especialmente WebP) a JPEG/PNG soportado
/// nativamente por Microsoft Excel y `rust_xlsxwriter`.
pub fn normalize_image_for_xlsx(bytes: &[u8], mime_type: &str) -> Result<Vec<u8>, String> {
    if bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
        return Ok(bytes.to_vec());
    }
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Ok(bytes.to_vec());
    }

    let guessed_fmt = match mime_type {
        "image/webp" => Some(ImageFormat::WebP),
        "image/png" => Some(ImageFormat::Png),
        "image/jpeg" | "image/jpg" => Some(ImageFormat::Jpeg),
        _ => None,
    };

    let decode_with_limits = |fmt_opt: Option<ImageFormat>| -> Result<image::DynamicImage, String> {
        let cursor = Cursor::new(bytes);
        let mut reader = match fmt_opt {
            Some(fmt) => ImageReader::with_format(cursor, fmt),
            None => ImageReader::new(cursor)
                .with_guessed_format()
                .map_err(|e| format!("No se pudo detectar formato de imagen {}: {}", mime_type, e))?,
        };
        reader.limits(excel_image_limits());
        reader
            .decode()
            .map_err(|e| format!("No se pudo decodificar imagen {}: {}", mime_type, e))
    };

    let decoded = match guessed_fmt {
        Some(fmt) => decode_with_limits(Some(fmt)).or_else(|_| decode_with_limits(None))?,
        None => decode_with_limits(None)?,
    };

    let rgb = decoded.to_rgb8();
    let mut out = Vec::with_capacity((rgb.width() * rgb.height() / 4).max(16_384) as usize);
    let mut cursor = Cursor::new(&mut out);
    let encoder = JpegEncoder::new_with_quality(&mut cursor, 86);
    rgb.write_with_encoder(encoder)
        .map_err(|e| format!("Error codificando fotografía JPEG para Excel: {}", e))?;
    Ok(out)
}

fn clean_text(raw: &str) -> String {
    sanitize_spreadsheet_cell(raw).into_owned()
}

fn write_or_merge(
    ws: &mut Worksheet,
    r1: u32,
    c1: u16,
    r2: u32,
    c2: u16,
    text: &str,
    fmt: &Format,
) -> Result<(), String> {
    if r1 == r2 && c1 == c2 {
        ws.write_string_with_format(r1, c1, text, fmt)
            .map_err(|e| e.to_string())?;
    } else {
        ws.merge_range(r1, c1, r2, c2, text, fmt)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn estimate_wrapped_height(segments: &[(&str, usize)], min_pt: f64, max_pt: f64) -> f64 {
    let mut max_lines = 1usize;
    for &(txt, col_chars) in segments {
        let chars_per_line = col_chars.max(8);
        let mut lines = 0usize;
        for part in txt.split('\n') {
            let count = part.chars().count();
            lines += count.max(1).div_ceil(chars_per_line);
        }
        max_lines = max_lines.max(lines.max(1));
    }
    ((max_lines as f64) * 13.5 + 8.0).clamp(min_pt, max_pt)
}

fn result_dictamen_label(status: &str) -> &'static str {
    match status {
        "APROBADO" => "APROBADO",
        "APROBADO_OBS" => "APROBADO CON OBSERVACIONES",
        "BAJO_META" => "BAJO META REQUERIDA",
        "REPROBADO_CRITICO" => "NO CONFORME (FALLA CRÍTICA)",
        "AUSENTE" => "AUSENTE (0%)",
        _ => "EVALUADO",
    }
}

fn state_label_short(state: &str) -> &'static str {
    match state {
        "pass" => "Cumple",
        "minor" => "Obs. leve",
        "obs" => "Parcial",
        "fail" => "No cumple",
        "na" => "N/A",
        "absent" => "Ausente",
        _ => "Evaluado",
    }
}

fn role_label_short(role: &str) -> &'static str {
    if role.eq_ignore_ascii_case("AUXILIAR") {
        "Aux."
    } else {
        "Líder"
    }
}

fn role_label_full(role: &str) -> &'static str {
    if role.eq_ignore_ascii_case("AUXILIAR") {
        "Auxiliar"
    } else {
        "Técnico Líder"
    }
}

struct SheetStyles {
    logo_box: Format,
    banner_title: Format,
    banner_subtitle: Format,
    section_hdr: Format,
    label_cell: Format,
    value_cell: Format,
    value_center: Format,
    writable_box: Format,
    table_hdr: Format,
    table_hdr_center: Format,
    cat_hdr_left: Format,
    cat_hdr_right: Format,
    cell_left: Format,
    cell_center: Format,
    cell_bold_center: Format,
    cell_crit_yes: Format,
    state_pass: Format,
    state_minor: Format,
    state_obs: Format,
    state_fail: Format,
    state_na: Format,
    badge_approved: Format,
    badge_obs: Format,
    badge_warn: Format,
    badge_fail: Format,
    notes_box: Format,
    sig_space: Format,
    sig_caption: Format,
    photo_hdr_left: Format,
    photo_hdr_right: Format,
    photo_frame: Format,
    photo_meta: Format,
}

impl SheetStyles {
    fn new() -> Self {
        let navy_dark = Color::RGB(0x0B2D4D);
        let navy_corp = Color::RGB(0x1F497D);
        let cat_bg = Color::RGB(0xE8EEF5);
        let lbl_bg = Color::RGB(0xF1F5F9);
        let border_clr = Color::RGB(0xCBD5E1);

        let base_border = |f: Format| {
            f.set_border(FormatBorder::Thin)
                .set_border_color(border_clr)
        };

        Self {
            logo_box: Format::new()
                .set_background_color(Color::White)
                .set_border(FormatBorder::Thin)
                .set_border_color(border_clr)
                .set_align(FormatAlign::Center)
                .set_align(FormatAlign::VerticalCenter),
            banner_title: Format::new()
                .set_bold()
                .set_font_size(14)
                .set_font_color(Color::White)
                .set_background_color(navy_corp)
                .set_border(FormatBorder::Thin)
                .set_border_color(navy_dark)
                .set_align(FormatAlign::Center)
                .set_align(FormatAlign::VerticalCenter)
                .set_text_wrap(),
            banner_subtitle: Format::new()
                .set_font_size(9.5)
                .set_font_color(Color::RGB(0xE2E8F0))
                .set_background_color(navy_dark)
                .set_border(FormatBorder::Thin)
                .set_border_color(navy_dark)
                .set_align(FormatAlign::Center)
                .set_align(FormatAlign::VerticalCenter)
                .set_text_wrap(),
            section_hdr: Format::new()
                .set_bold()
                .set_font_size(9.5)
                .set_font_color(Color::White)
                .set_background_color(navy_corp)
                .set_border(FormatBorder::Thin)
                .set_border_color(navy_dark)
                .set_align(FormatAlign::Left)
                .set_align(FormatAlign::VerticalCenter),
            label_cell: base_border(
                Format::new()
                    .set_bold()
                    .set_font_size(9)
                    .set_font_color(Color::RGB(0x1E293B))
                    .set_background_color(lbl_bg)
                    .set_align(FormatAlign::Left)
                    .set_align(FormatAlign::VerticalCenter)
                    .set_text_wrap(),
            ),
            value_cell: base_border(
                Format::new()
                    .set_font_size(9.5)
                    .set_font_color(Color::RGB(0x0F172A))
                    .set_align(FormatAlign::Left)
                    .set_align(FormatAlign::VerticalCenter)
                    .set_text_wrap(),
            ),
            value_center: base_border(
                Format::new()
                    .set_font_size(9.5)
                    .set_font_color(Color::RGB(0x0F172A))
                    .set_align(FormatAlign::Center)
                    .set_align(FormatAlign::VerticalCenter)
                    .set_text_wrap(),
            ),
            writable_box: base_border(
                Format::new()
                    .set_font_size(9)
                    .set_font_color(Color::RGB(0x64748B))
                    .set_background_color(Color::White)
                    .set_align(FormatAlign::Left)
                    .set_align(FormatAlign::VerticalCenter)
                    .set_text_wrap(),
            ),
            table_hdr: base_border(
                Format::new()
                    .set_bold()
                    .set_font_size(9)
                    .set_font_color(Color::RGB(0x0F172A))
                    .set_background_color(Color::RGB(0xE2E8F0))
                    .set_align(FormatAlign::Left)
                    .set_align(FormatAlign::VerticalCenter)
                    .set_text_wrap(),
            ),
            table_hdr_center: base_border(
                Format::new()
                    .set_bold()
                    .set_font_size(9)
                    .set_font_color(Color::RGB(0x0F172A))
                    .set_background_color(Color::RGB(0xE2E8F0))
                    .set_align(FormatAlign::Center)
                    .set_align(FormatAlign::VerticalCenter)
                    .set_text_wrap(),
            ),
            cat_hdr_left: base_border(
                Format::new()
                    .set_bold()
                    .set_font_size(9.5)
                    .set_font_color(navy_dark)
                    .set_background_color(cat_bg)
                    .set_align(FormatAlign::Left)
                    .set_align(FormatAlign::VerticalCenter)
                    .set_text_wrap(),
            ),
            cat_hdr_right: base_border(
                Format::new()
                    .set_bold()
                    .set_font_size(9.5)
                    .set_font_color(navy_corp)
                    .set_background_color(cat_bg)
                    .set_align(FormatAlign::Right)
                    .set_align(FormatAlign::VerticalCenter),
            ),
            cell_left: base_border(
                Format::new()
                    .set_font_size(9)
                    .set_font_color(Color::RGB(0x0F172A))
                    .set_align(FormatAlign::Left)
                    .set_align(FormatAlign::VerticalCenter)
                    .set_text_wrap(),
            ),
            cell_center: base_border(
                Format::new()
                    .set_font_size(9)
                    .set_font_color(Color::RGB(0x0F172A))
                    .set_align(FormatAlign::Center)
                    .set_align(FormatAlign::VerticalCenter)
                    .set_text_wrap(),
            ),
            cell_bold_center: base_border(
                Format::new()
                    .set_bold()
                    .set_font_size(9)
                    .set_font_color(Color::RGB(0x0F172A))
                    .set_align(FormatAlign::Center)
                    .set_align(FormatAlign::VerticalCenter)
                    .set_text_wrap(),
            ),
            cell_crit_yes: base_border(
                Format::new()
                    .set_bold()
                    .set_font_size(8.5)
                    .set_font_color(Color::RGB(0x991B1B))
                    .set_background_color(Color::RGB(0xFEE2E2))
                    .set_align(FormatAlign::Center)
                    .set_align(FormatAlign::VerticalCenter),
            ),
            state_pass: base_border(
                Format::new()
                    .set_bold()
                    .set_font_size(8.5)
                    .set_font_color(Color::RGB(0x166534))
                    .set_background_color(Color::RGB(0xDCFCE7))
                    .set_align(FormatAlign::Center)
                    .set_align(FormatAlign::VerticalCenter),
            ),
            state_minor: base_border(
                Format::new()
                    .set_bold()
                    .set_font_size(8.5)
                    .set_font_color(Color::RGB(0x0369A1))
                    .set_background_color(Color::RGB(0xE0F2FE))
                    .set_align(FormatAlign::Center)
                    .set_align(FormatAlign::VerticalCenter),
            ),
            state_obs: base_border(
                Format::new()
                    .set_bold()
                    .set_font_size(8.5)
                    .set_font_color(Color::RGB(0x92400E))
                    .set_background_color(Color::RGB(0xFEF3C7))
                    .set_align(FormatAlign::Center)
                    .set_align(FormatAlign::VerticalCenter),
            ),
            state_fail: base_border(
                Format::new()
                    .set_bold()
                    .set_font_size(8.5)
                    .set_font_color(Color::RGB(0x991B1B))
                    .set_background_color(Color::RGB(0xFEE2E2))
                    .set_align(FormatAlign::Center)
                    .set_align(FormatAlign::VerticalCenter),
            ),
            state_na: base_border(
                Format::new()
                    .set_font_size(8.5)
                    .set_font_color(Color::RGB(0x475569))
                    .set_background_color(Color::RGB(0xF1F5F9))
                    .set_align(FormatAlign::Center)
                    .set_align(FormatAlign::VerticalCenter),
            ),
            badge_approved: base_border(
                Format::new()
                    .set_bold()
                    .set_font_size(10)
                    .set_font_color(Color::RGB(0x166534))
                    .set_background_color(Color::RGB(0xDCFCE7))
                    .set_align(FormatAlign::Center)
                    .set_align(FormatAlign::VerticalCenter)
                    .set_text_wrap(),
            ),
            badge_obs: base_border(
                Format::new()
                    .set_bold()
                    .set_font_size(10)
                    .set_font_color(Color::RGB(0x0369A1))
                    .set_background_color(Color::RGB(0xE0F2FE))
                    .set_align(FormatAlign::Center)
                    .set_align(FormatAlign::VerticalCenter)
                    .set_text_wrap(),
            ),
            badge_warn: base_border(
                Format::new()
                    .set_bold()
                    .set_font_size(10)
                    .set_font_color(Color::RGB(0x92400E))
                    .set_background_color(Color::RGB(0xFEF3C7))
                    .set_align(FormatAlign::Center)
                    .set_align(FormatAlign::VerticalCenter)
                    .set_text_wrap(),
            ),
            badge_fail: base_border(
                Format::new()
                    .set_bold()
                    .set_font_size(10)
                    .set_font_color(Color::RGB(0x991B1B))
                    .set_background_color(Color::RGB(0xFEE2E2))
                    .set_align(FormatAlign::Center)
                    .set_align(FormatAlign::VerticalCenter)
                    .set_text_wrap(),
            ),
            notes_box: base_border(
                Format::new()
                    .set_font_size(9.5)
                    .set_font_color(Color::RGB(0x0F172A))
                    .set_background_color(Color::White)
                    .set_align(FormatAlign::Left)
                    .set_align(FormatAlign::Top)
                    .set_text_wrap(),
            ),
            sig_space: Format::new()
                .set_background_color(Color::White)
                .set_border_top(FormatBorder::Thin)
                .set_border_left(FormatBorder::Thin)
                .set_border_right(FormatBorder::Thin)
                .set_border_bottom(FormatBorder::Thin)
                .set_border_color(border_clr)
                .set_font_size(10)
                .set_font_color(Color::RGB(0x475569))
                .set_align(FormatAlign::Center)
                .set_align(FormatAlign::Bottom),
            sig_caption: base_border(
                Format::new()
                    .set_bold()
                    .set_font_size(9)
                    .set_font_color(Color::RGB(0x0F172A))
                    .set_background_color(lbl_bg)
                    .set_align(FormatAlign::Center)
                    .set_align(FormatAlign::VerticalCenter)
                    .set_text_wrap(),
            ),
            photo_hdr_left: base_border(
                Format::new()
                    .set_bold()
                    .set_font_size(9.5)
                    .set_font_color(navy_dark)
                    .set_background_color(cat_bg)
                    .set_align(FormatAlign::Left)
                    .set_align(FormatAlign::VerticalCenter)
                    .set_text_wrap(),
            ),
            photo_hdr_right: base_border(
                Format::new()
                    .set_bold()
                    .set_font_size(9)
                    .set_font_color(navy_corp)
                    .set_background_color(cat_bg)
                    .set_align(FormatAlign::Right)
                    .set_align(FormatAlign::VerticalCenter),
            ),
            photo_frame: base_border(
                Format::new()
                    .set_background_color(Color::White)
                    .set_align(FormatAlign::Center)
                    .set_align(FormatAlign::VerticalCenter),
            ),
            photo_meta: base_border(
                Format::new()
                    .set_font_size(8.5)
                    .set_font_color(Color::RGB(0x334155))
                    .set_background_color(Color::RGB(0xF8FAFC))
                    .set_align(FormatAlign::Left)
                    .set_align(FormatAlign::VerticalCenter)
                    .set_text_wrap(),
            ),
        }
    }

    fn state_fmt(&self, state: &str) -> &Format {
        match state {
            "pass" => &self.state_pass,
            "minor" => &self.state_minor,
            "obs" => &self.state_obs,
            "fail" | "absent" => &self.state_fail,
            _ => &self.state_na,
        }
    }

    fn dictamen_fmt(&self, status: &str) -> &Format {
        match status {
            "APROBADO" => &self.badge_approved,
            "APROBADO_OBS" => &self.badge_obs,
            "BAJO_META" => &self.badge_warn,
            "REPROBADO_CRITICO" | "AUSENTE" => &self.badge_fail,
            _ => &self.value_center,
        }
    }
}

fn configure_printable_sheet(ws: &mut Worksheet, landscape: bool) {
    ws.set_paper_size(1); // US Letter (Carta)
    if landscape {
        ws.set_landscape();
    } else {
        ws.set_portrait();
    }
    ws.set_margins(0.35, 0.35, 0.4, 0.4, 0.2, 0.2);
    ws.set_print_fit_to_pages(1, 0);
    ws.set_print_center_horizontally(true);
    ws.set_screen_gridlines(true);
}

fn build_header_banner(
    ws: &mut Worksheet,
    last_col: u16,
    title: &str,
    subtitle: &str,
    styles: &SheetStyles,
) -> Result<(), String> {
    ws.set_row_height(0, 28.0).map_err(|e| e.to_string())?;
    ws.set_row_height(1, 20.0).map_err(|e| e.to_string())?;

    write_or_merge(ws, 0, 0, 1, 1, "", &styles.logo_box)?;

    if let Ok(img) = Image::new_from_buffer(COMPANY_BANNER_PNG) {
        let w = img.width().max(1.0);
        let h = img.height().max(1.0);
        let scale = (220.0 / w).min(52.0 / h);
        let disp_w = (w * scale).round() as u32;
        let disp_h = (h * scale).round() as u32;
        let scaled = img.set_scale_to_size(220, 52, true);
        let x_off = 285u32.saturating_sub(disp_w) / 2;
        let y_off = 64u32.saturating_sub(disp_h) / 2;
        ws.insert_image_with_offset(0, 0, &scaled, x_off, y_off)
            .map_err(|e| e.to_string())?;
    }

    write_or_merge(ws, 0, 2, 0, last_col, &clean_text(title), &styles.banner_title)?;
    write_or_merge(
        ws,
        1,
        2,
        1,
        last_col,
        &clean_text(subtitle),
        &styles.banner_subtitle,
    )?;

    Ok(())
}

/// Construye el libro Excel corporativo (Hoja 1: Ficha Imprimible + Hoja 2: Evidencias Fotográficas)
/// adaptado dinámicamente a cualquier plantilla de checklist.
#[cfg(test)]
pub fn build_individual_checklist_xlsx(
    input: &IndividualChecklistExcelInput,
) -> Result<Vec<u8>, String> {
    build_individual_checklist_xlsx_impl(input, None, None)
}

/// Variante de exportación productiva con soporte de cancelación segura y liberación temprana de anexos
/// antes de comprimir/serializar el libro XLSX en memoria.
pub fn build_individual_checklist_xlsx_with_cancel(
    mut input: IndividualChecklistExcelInput,
    cancel_flag: &AtomicBool,
) -> Result<Vec<u8>, String> {
    let drained_attachments = std::mem::take(&mut input.attachments);
    build_individual_checklist_xlsx_impl(&input, Some(drained_attachments), Some(cancel_flag))
}

fn build_individual_checklist_xlsx_impl(
    input: &IndividualChecklistExcelInput,
    mut owned_attachments: Option<Vec<ChecklistExcelAttachment>>,
    cancel_flag: Option<&AtomicBool>,
) -> Result<Vec<u8>, String> {
    if let Some(flag) = cancel_flag {
        check_export_not_cancelled(flag)?;
    }
    let styles = SheetStyles::new();
    let insp = &input.detail.inspection;
    let answers = &input.detail.answers;
    let track_qty = insp.track_quantities;

    let mut workbook = Workbook::new();

    // =========================================================================
    // HOJA 1: FICHA FORMAL DE AUDITORÍA (LISTA PARA IMPRIMIR Y FIRMAR)
    // =========================================================================
    let ws1 = workbook.add_worksheet();
    ws1.set_name("Ficha Auditoría")
        .map_err(|e| e.to_string())?;
    configure_printable_sheet(ws1, false);

    // Con cantidades: 8 cols (N.º, Ítem, Req., Real, Estado, Puntaje, Crít., Observación)
    // Sin cantidades: 6 cols (N.º, Ítem, Estado, Puntaje, Crít., Observación)
    let last_col: u16 = if track_qty { 7 } else { 5 };
    let col_widths: Vec<f64> = if track_qty {
        vec![6.0, 36.0, 7.5, 7.5, 12.5, 11.0, 7.0, 29.5]
    } else {
        vec![6.0, 43.0, 14.5, 11.0, 7.5, 34.5]
    };
    for (c, w) in col_widths.iter().enumerate() {
        ws1.set_column_width(c as u16, *w)
            .map_err(|e| e.to_string())?;
    }

    let title_banner = insp.template_name.to_uppercase();
    let subtitle_banner = insp.template_category_tag.clone();
    build_header_banner(ws1, last_col, &title_banner, &subtitle_banner, &styles)?;

    let mut row: u32 = 3;
    ws1.set_row_height(2, 8.0).map_err(|e| e.to_string())?;

    // Bloque DATOS GENERALES
    ws1.set_row_height(row, 20.0).map_err(|e| e.to_string())?;
    write_or_merge(ws1, row, 0, row, last_col, "DATOS GENERALES", &styles.section_hdr)?;
    row += 1;

    let left_val_end: u16 = if track_qty { 4 } else { 2 };
    let right_lbl_col: u16 = left_val_end + 1;
    let right_val_start: u16 = right_lbl_col + 1;

    let folio_short: String = insp.id.to_string().chars().take(8).collect();
    let date_str = insp.inspection_date.format("%d/%m/%Y").to_string();
    let base_lbl = insp.base_name.as_deref().unwrap_or("Sin base asignada");
    let company_lbl = insp.contractor_name.as_deref().unwrap_or("Interno");
    let plate_lbl = insp.vehicle_plate.as_deref().unwrap_or("");
    let meta_folio = format!(
        "#{} — Mínimo {}% de 100% para aprobar",
        folio_short.to_uppercase(),
        insp.pass_score_snapshot
    );

    let meta_rows: [(&str, String, &str, String); 3] = [
        ("Base:", clean_text(base_lbl), "Fecha:", date_str.clone()),
        ("Empresa:", clean_text(company_lbl), "Auditor:", clean_text(&insp.inspector_name)),
        ("Vehículo / Placa:", clean_text(plate_lbl), "Folio / Meta:", meta_folio),
    ];

    for (l_lbl, l_val, r_lbl, r_val) in &meta_rows {
        let h = estimate_wrapped_height(&[(l_val, 28), (r_val, 28)], 21.0, 42.0);
        ws1.set_row_height(row, h).map_err(|e| e.to_string())?;
        write_or_merge(ws1, row, 0, row, 1, l_lbl, &styles.label_cell)?;
        let val_fmt = if l_val.is_empty() {
            &styles.writable_box
        } else {
            &styles.value_cell
        };
        write_or_merge(ws1, row, 2, row, left_val_end, l_val, val_fmt)?;
        write_or_merge(ws1, row, right_lbl_col, row, right_lbl_col, r_lbl, &styles.label_cell)?;
        write_or_merge(ws1, row, right_val_start, row, last_col, r_val, &styles.value_cell)?;
        row += 1;
    }

    // Subtabla de Personal Evaluado (Líder + Auxiliares; DNI tomado del código del técnico)
    ws1.set_row_height(row, 19.0).map_err(|e| e.to_string())?;
    let (name_c1, name_c2, dni_c1, dni_c2, obs_c1, obs_c2): (u16, u16, u16, u16, u16, u16) =
        if track_qty {
            (1, 3, 4, 5, 6, 7)
        } else {
            (1, 1, 2, 3, 4, 5)
        };

    write_or_merge(ws1, row, 0, row, 0, "Rol", &styles.table_hdr_center)?;
    write_or_merge(ws1, row, name_c1, row, name_c2, "Nombre Completo", &styles.table_hdr)?;
    write_or_merge(ws1, row, dni_c1, row, dni_c2, "DNI", &styles.table_hdr_center)?;
    write_or_merge(ws1, row, obs_c1, row, obs_c2, "Observación", &styles.table_hdr)?;
    row += 1;

    let main_obs = if insp.is_absent || insp.result_status == "AUSENTE" {
        "Evaluado principal · AUSENTE".to_string()
    } else {
        "Evaluado principal".to_string()
    };
    let mut crew_rows: Vec<(&str, String, String, String)> = vec![(
        role_label_short(&insp.technician_crew_role),
        clean_text(&insp.technician_name),
        clean_text(input.technician_code.as_deref().unwrap_or("")),
        main_obs,
    )];
    for asst in &input.detail.assistants {
        let code = asst
            .technician_id
            .and_then(|tid| input.assistant_codes.get(&tid))
            .map(|s| s.as_str())
            .unwrap_or("");
        let asst_obs = if asst.attendance_status.eq_ignore_ascii_case("AUSENTE") {
            match asst
                .absence_note
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(note) => format!("Ausente — {}", clean_text(note)),
                None => "Ausente en cuadrilla".to_string(),
            }
        } else {
            "Integrante de cuadrilla".to_string()
        };
        crew_rows.push((
            role_label_short(&asst.crew_role),
            clean_text(&asst.technician_name),
            clean_text(code),
            asst_obs,
        ));
    }

    for (rol, full_name, dni, obs) in &crew_rows {
        let h = estimate_wrapped_height(&[(full_name, 36), (dni, 18), (obs, 28)], 20.0, 42.0);
        ws1.set_row_height(row, h).map_err(|e| e.to_string())?;
        write_or_merge(ws1, row, 0, row, 0, rol, &styles.cell_bold_center)?;
        write_or_merge(ws1, row, name_c1, row, name_c2, full_name, &styles.value_cell)?;
        write_or_merge(
            ws1,
            row,
            dni_c1,
            row,
            dni_c2,
            dni,
            if dni.is_empty() {
                &styles.writable_box
            } else {
                &styles.value_center
            },
        )?;
        write_or_merge(ws1, row, obs_c1, row, obs_c2, obs, &styles.cell_left)?;
        row += 1;
    }

    ws1.set_row_height(row, 8.0).map_err(|e| e.to_string())?;
    row += 1;

    // Bloque EVALUACIÓN DE ÍTEMS
    ws1.set_row_height(row, 20.0).map_err(|e| e.to_string())?;
    write_or_merge(ws1, row, 0, row, last_col, "EVALUACIÓN DE ÍTEMS", &styles.section_hdr)?;
    row += 1;

    ws1.set_row_height(row, 21.0).map_err(|e| e.to_string())?;
    let mut col_idx = 0u16;
    ws1.write_string_with_format(row, col_idx, "N.º", &styles.table_hdr_center)
        .map_err(|e| e.to_string())?;
    col_idx += 1;
    ws1.write_string_with_format(row, col_idx, "Ítem Evaluado", &styles.table_hdr)
        .map_err(|e| e.to_string())?;
    col_idx += 1;
    if track_qty {
        ws1.write_string_with_format(row, col_idx, "Req.", &styles.table_hdr_center)
            .map_err(|e| e.to_string())?;
        col_idx += 1;
        ws1.write_string_with_format(row, col_idx, "Real", &styles.table_hdr_center)
            .map_err(|e| e.to_string())?;
        col_idx += 1;
    }
    ws1.write_string_with_format(row, col_idx, "Estado", &styles.table_hdr_center)
        .map_err(|e| e.to_string())?;
    col_idx += 1;
    ws1.write_string_with_format(row, col_idx, "Puntaje", &styles.table_hdr_center)
        .map_err(|e| e.to_string())?;
    col_idx += 1;
    ws1.write_string_with_format(row, col_idx, "Crít.", &styles.table_hdr_center)
        .map_err(|e| e.to_string())?;
    col_idx += 1;
    ws1.write_string_with_format(row, col_idx, "Observación", &styles.table_hdr)
        .map_err(|e| e.to_string())?;
    row += 1;

    let cat_score_map: HashMap<&str, (i32, i32, f64)> = input
        .detail
        .category_scores
        .iter()
        .map(|cs| (cs.category_name.as_str(), (cs.earned_points, cs.max_points, cs.score_pct)))
        .collect();

    let mut grouped_cats: Vec<(&str, Vec<&ChecklistInspectionAnswerView>)> = Vec::new();
    for ans in answers {
        if let Some(last) = grouped_cats.last_mut().filter(|(n, _)| *n == ans.category_name) {
            last.1.push(ans);
        } else {
            grouped_cats.push((ans.category_name.as_str(), vec![ans]));
        }
    }

    let mut item_num = 1usize;
    let mut missing_units_total = 0i32;
    let mut missing_qty_items = 0i32;

    for (cat_name, cat_items) in &grouped_cats {
        let cat_badge = match cat_score_map.get(cat_name) {
            Some((earned, max_pts, pct)) => format!("{pct:.0}% ({earned}/{max_pts} pts)"),
            None => "N/A".to_string(),
        };
        let cat_split_end = last_col.saturating_sub(2).max(1);
        ws1.set_row_height(row, 20.0).map_err(|e| e.to_string())?;
        write_or_merge(
            ws1,
            row,
            0,
            row,
            cat_split_end,
            &clean_text(&cat_name.to_uppercase()),
            &styles.cat_hdr_left,
        )?;
        write_or_merge(
            ws1,
            row,
            cat_split_end + 1,
            row,
            last_col,
            &cat_badge,
            &styles.cat_hdr_right,
        )?;
        row += 1;

        for ans in cat_items {
            let mut note_parts: Vec<String> = Vec::new();
            if track_qty && let Some(diff) = ans.quantity_diff {
                if diff < 0 {
                    missing_qty_items += 1;
                    missing_units_total += -diff;
                    note_parts.push(format!("Faltan {}", -diff));
                } else if diff > 0 {
                    note_parts.push(format!("+{} u.", diff));
                }
            }
            if let Some(n) = ans.note.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                note_parts.push(n.to_string());
            }
            let obs_text = clean_text(&note_parts.join(" — "));

            let label_clean = clean_text(&ans.item_label);
            let h = estimate_wrapped_height(
                &[
                    (&label_clean, if track_qty { 34 } else { 40 }),
                    (&obs_text, if track_qty { 27 } else { 32 }),
                ],
                18.5,
                64.0,
            );
            ws1.set_row_height(row, h).map_err(|e| e.to_string())?;

            let mut c = 0u16;
            ws1.write_number_with_format(row, c, item_num as f64, &styles.cell_center)
                .map_err(|e| e.to_string())?;
            c += 1;

            ws1.write_string_with_format(row, c, &label_clean, &styles.cell_left)
                .map_err(|e| e.to_string())?;
            c += 1;

            if track_qty {
                let req_str = ans
                    .expected_quantity
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "—".to_string());
                let real_str = if ans.state == "na" || ans.state == "absent" {
                    "—".to_string()
                } else {
                    ans.actual_quantity
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "—".to_string())
                };
                ws1.write_string_with_format(row, c, &req_str, &styles.cell_center)
                    .map_err(|e| e.to_string())?;
                c += 1;
                ws1.write_string_with_format(row, c, &real_str, &styles.cell_center)
                    .map_err(|e| e.to_string())?;
                c += 1;
            }

            ws1.write_string_with_format(
                row,
                c,
                state_label_short(&ans.state),
                styles.state_fmt(&ans.state),
            )
            .map_err(|e| e.to_string())?;
            c += 1;

            let pts_str = if ans.state == "na" {
                "—".to_string()
            } else {
                format!("{:.0}/{}", ans.points_earned, ans.points_possible)
            };
            ws1.write_string_with_format(row, c, &pts_str, &styles.cell_center)
                .map_err(|e| e.to_string())?;
            c += 1;

            if ans.is_critical {
                ws1.write_string_with_format(
                    row,
                    c,
                    "Sí",
                    if ans.state == "fail" {
                        &styles.cell_crit_yes
                    } else {
                        &styles.cell_center
                    },
                )
                .map_err(|e| e.to_string())?;
            } else {
                ws1.write_string_with_format(row, c, "—", &styles.cell_center)
                    .map_err(|e| e.to_string())?;
            }
            c += 1;

            ws1.write_string_with_format(row, c, &obs_text, &styles.cell_left)
                .map_err(|e| e.to_string())?;

            item_num += 1;
            row += 1;
        }
    }

    ws1.set_row_height(row, 8.0).map_err(|e| e.to_string())?;
    row += 1;

    // Bloque RESULTADO DE AUDITORÍA (compacto y directo, sin lista redundante de hallazgos)
    ws1.set_row_height(row, 20.0).map_err(|e| e.to_string())?;
    write_or_merge(
        ws1,
        row,
        0,
        row,
        last_col,
        "RESULTADO DE AUDITORÍA",
        &styles.section_hdr,
    )?;
    row += 1;

    let res_val_end = if track_qty { 4 } else { 2 };
    let res_mid_col = res_val_end + 1;
    let res_dict_start = res_mid_col + 1;

    let score_summary = format!(
        "{:.1}%  ({}/{} pts)",
        insp.score_pct, insp.earned_points, insp.max_points
    );
    ws1.set_row_height(row, 23.0).map_err(|e| e.to_string())?;
    write_or_merge(ws1, row, 0, row, 1, "Puntaje Obtenido:", &styles.label_cell)?;
    write_or_merge(ws1, row, 2, row, res_val_end, &score_summary, &styles.value_cell)?;
    write_or_merge(
        ws1,
        row,
        res_mid_col,
        row,
        res_mid_col,
        "Dictamen:",
        &styles.label_cell,
    )?;
    write_or_merge(
        ws1,
        row,
        res_dict_start,
        row,
        last_col,
        result_dictamen_label(&insp.result_status),
        styles.dictamen_fmt(&insp.result_status),
    )?;
    row += 1;

    let requires_action = insp.is_absent
        || insp.result_status == "AUSENTE"
        || insp.fail_count > 0
        || insp.minor_count > 0
        || insp.obs_count > 0
        || insp.critical_failed_count > 0
        || missing_qty_items > 0;
    let action_lbl = if requires_action {
        "☑ Requiere seguimiento"
    } else {
        "☐ Requiere seguimiento"
    };
    let summary_counts = if insp.is_absent || insp.result_status == "AUSENTE" {
        "Técnico ausente en la jornada · Evaluación cerrada automáticamente en 0%".to_string()
    } else if track_qty && missing_units_total > 0 {
        format!(
            "Cumple: {}   Obs. leve: {}   Parcial: {}   No cumple: {}   N/A: {}   Críticas: {}   Faltantes: {} u.",
            insp.pass_count,
            insp.minor_count,
            insp.obs_count,
            insp.fail_count,
            insp.na_count,
            insp.critical_failed_count,
            missing_units_total
        )
    } else {
        format!(
            "Cumple: {}   Obs. leve: {}   Parcial: {}   No cumple: {}   N/A: {}   Críticas: {}",
            insp.pass_count,
            insp.minor_count,
            insp.obs_count,
            insp.fail_count,
            insp.na_count,
            insp.critical_failed_count
        )
    };
    let counts_h = estimate_wrapped_height(&[(&summary_counts, 36)], 24.0, 52.0);
    ws1.set_row_height(row, counts_h).map_err(|e| e.to_string())?;
    write_or_merge(ws1, row, 0, row, 1, "Resumen:", &styles.label_cell)?;
    write_or_merge(ws1, row, 2, row, res_val_end, &summary_counts, &styles.value_cell)?;
    write_or_merge(
        ws1,
        row,
        res_mid_col,
        row,
        res_mid_col,
        "Acción:",
        &styles.label_cell,
    )?;
    write_or_merge(
        ws1,
        row,
        res_dict_start,
        row,
        last_col,
        action_lbl,
        &styles.value_center,
    )?;
    row += 1;

    // Bloque OBSERVACIONES GENERALES DEL AUDITOR (+ una línea limpia para seguimiento manual al imprimir)
    ws1.set_row_height(row, 19.0).map_err(|e| e.to_string())?;
    write_or_merge(
        ws1,
        row,
        0,
        row,
        last_col,
        "OBSERVACIONES GENERALES DEL AUDITOR",
        &styles.table_hdr,
    )?;
    row += 1;

    let gen_notes_clean = clean_text(insp.general_notes.as_deref().unwrap_or(""));
    let notes_h = estimate_wrapped_height(&[(&gen_notes_clean, 95)], 44.0, 120.0);
    ws1.set_row_height(row, notes_h).map_err(|e| e.to_string())?;
    write_or_merge(ws1, row, 0, row, last_col, &gen_notes_clean, &styles.notes_box)?;
    row += 1;

    ws1.set_row_height(row, 21.0).map_err(|e| e.to_string())?;
    write_or_merge(
        ws1,
        row,
        0,
        row,
        1,
        "Responsable corrección:",
        &styles.label_cell,
    )?;
    write_or_merge(ws1, row, 2, row, res_val_end, "", &styles.writable_box)?;
    write_or_merge(
        ws1,
        row,
        res_mid_col,
        row,
        res_mid_col,
        "Fecha límite:",
        &styles.label_cell,
    )?;
    write_or_merge(ws1, row, res_dict_start, row, last_col, "", &styles.writable_box)?;
    row += 1;

    ws1.set_row_height(row, 8.0).map_err(|e| e.to_string())?;
    row += 1;

    // Bloque FIRMAS DE CONFORMIDAD
    ws1.set_row_height(row, 20.0).map_err(|e| e.to_string())?;
    write_or_merge(
        ws1,
        row,
        0,
        row,
        last_col,
        "FIRMAS DE CONFORMIDAD",
        &styles.section_hdr,
    )?;
    row += 1;

    let mut sig_slots: Vec<(String, String)> = vec![(
        format!(
            "{} — {}",
            role_label_full(&insp.technician_crew_role),
            clean_text(&insp.technician_name)
        ),
        format!("Firma / DNI · {}", clean_text(base_lbl)),
    )];
    for asst in &input.detail.assistants {
        sig_slots.push((
            format!(
                "{} — {}",
                role_label_full(&asst.crew_role),
                clean_text(&asst.technician_name)
            ),
            "Firma / DNI".to_string(),
        ));
    }
    sig_slots.push((
        format!("Supervisor / Auditor — {}", clean_text(&insp.inspector_name)),
        format!("Firma Auditor · Fecha: {}", date_str),
    ));

    let split_col: u16 = if track_qty { 3 } else { 2 };
    for pair in sig_slots.chunks(2) {
        if pair.len() == 2 {
            ws1.set_row_height(row, 42.0).map_err(|e| e.to_string())?;
            write_or_merge(
                ws1,
                row,
                0,
                row,
                split_col,
                "________________________________",
                &styles.sig_space,
            )?;
            write_or_merge(
                ws1,
                row,
                split_col + 1,
                row,
                last_col,
                "________________________________",
                &styles.sig_space,
            )?;
            row += 1;

            let left_cap = format!("{}\n{}", pair[0].0, pair[0].1);
            let right_cap = format!("{}\n{}", pair[1].0, pair[1].1);
            let cap_h = estimate_wrapped_height(&[(&left_cap, 38), (&right_cap, 42)], 28.0, 46.0);
            ws1.set_row_height(row, cap_h).map_err(|e| e.to_string())?;
            write_or_merge(ws1, row, 0, row, split_col, &left_cap, &styles.sig_caption)?;
            write_or_merge(
                ws1,
                row,
                split_col + 1,
                row,
                last_col,
                &right_cap,
                &styles.sig_caption,
            )?;
            row += 1;
        } else {
            ws1.set_row_height(row, 42.0).map_err(|e| e.to_string())?;
            write_or_merge(
                ws1,
                row,
                0,
                row,
                last_col,
                "________________________________________",
                &styles.sig_space,
            )?;
            row += 1;

            let cap = format!("{}\n{}", pair[0].0, pair[0].1);
            ws1.set_row_height(row, 28.0).map_err(|e| e.to_string())?;
            write_or_merge(ws1, row, 0, row, last_col, &cap, &styles.sig_caption)?;
            row += 1;
        }
    }

    if let Some(flag) = cancel_flag {
        check_export_not_cancelled(flag)?;
    }

    // =========================================================================
    // HOJA 2: EVIDENCIAS FOTOGRÁFICAS INCRUSTADAS (GRILLA 2 POR FILA)
    // =========================================================================
    let attachments_slice: &[ChecklistExcelAttachment] = owned_attachments
        .as_deref()
        .unwrap_or(&input.attachments);
    let ws2 = workbook.add_worksheet();
    ws2.set_name("Evidencias Fotográficas")
        .map_err(|e| e.to_string())?;
    configure_printable_sheet(ws2, false);
    ws2.set_column_width(0, 46.0).map_err(|e| e.to_string())?;
    ws2.set_column_width(1, 3.0).map_err(|e| e.to_string())?;
    ws2.set_column_width(2, 46.0).map_err(|e| e.to_string())?;

    ws2.set_row_height(0, 26.0).map_err(|e| e.to_string())?;
    ws2.set_row_height(1, 19.0).map_err(|e| e.to_string())?;
    ws2.merge_range(
        0,
        0,
        0,
        2,
        &clean_text(&format!("EVIDENCIAS FOTOGRÁFICAS — {}", insp.template_name)),
        &styles.banner_title,
    )
    .map_err(|e| e.to_string())?;
    ws2.merge_range(
        1,
        0,
        1,
        2,
        &clean_text(&format!(
            "{} · {} · {}",
            insp.technician_name, base_lbl, date_str
        )),
        &styles.banner_subtitle,
    )
    .map_err(|e| e.to_string())?;

    if attachments_slice.is_empty() {
        ws2.set_row_height(3, 28.0).map_err(|e| e.to_string())?;
        ws2.merge_range(
            3,
            0,
            3,
            2,
            "No se adjuntaron fotografías en esta inspección.",
            &styles.cell_center,
        )
        .map_err(|e| e.to_string())?;
    } else {
        let answer_by_item: BTreeMap<Uuid, &ChecklistInspectionAnswerView> = answers
            .iter()
            .filter_map(|a| a.item_id.map(|iid| (iid, a)))
            .collect();

        let mut p_row: u32 = 3;
        for (chunk_idx, pair) in attachments_slice.chunks(2).enumerate() {
            if let Some(flag) = cancel_flag {
                check_export_not_cancelled(flag)?;
            }
            let hdr_row = p_row;
            let img_row = p_row + 1;
            let meta_row = p_row + 2;

            ws2.set_row_height(hdr_row, 22.0).map_err(|e| e.to_string())?;
            ws2.set_row_height(img_row, 195.0).map_err(|e| e.to_string())?;

            let mut max_meta_h = 26.0f64;
            for (slot_idx, att) in pair.iter().enumerate() {
                let col: u16 = if slot_idx == 0 { 0 } else { 2 };
                let photo_num = chunk_idx * 2 + slot_idx + 1;
                let linked_ans = att.item_id.and_then(|id| answer_by_item.get(&id).copied());

                let hdr_title = match linked_ans {
                    Some(a) => format!(
                        "Foto #{} — {} ({})",
                        photo_num,
                        clean_text(&a.item_label),
                        state_label_short(&a.state)
                    ),
                    None => format!("Foto #{} — Evidencia general", photo_num),
                };
                ws2.write_string_with_format(hdr_row, col, &hdr_title, &styles.photo_hdr_left)
                    .map_err(|e| e.to_string())?;

                ws2.write_string_with_format(img_row, col, "", &styles.photo_frame)
                    .map_err(|e| e.to_string())?;

                match normalize_image_for_xlsx(&att.image_data, &att.mime_type)
                    .and_then(|buf| Image::new_from_buffer(&buf).map_err(|e| e.to_string()))
                {
                    Ok(img) => {
                        let scaled = img
                            .set_scale_to_size(308, 240, true)
                            .set_alt_text(&hdr_title);
                        ws2.insert_image_fit_to_cell_centered(img_row, col, &scaled)
                            .map_err(|e| e.to_string())?;
                    }
                    Err(err_msg) => {
                        ws2.write_string_with_format(
                            img_row,
                            col,
                            format!("[No se pudo incrustar imagen: {}]", err_msg),
                            &styles.cell_center,
                        )
                        .map_err(|e| e.to_string())?;
                    }
                }

                let mut meta_lines = Vec::new();
                if let Some(cap) = att.caption.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    let item_name = linked_ans.map(|a| a.item_label.trim()).unwrap_or("");
                    if !cap.eq_ignore_ascii_case(item_name) {
                        meta_lines.push(clean_text(cap));
                    }
                }
                if let Some(note) = linked_ans
                    .and_then(|a| a.note.as_deref())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    meta_lines.push(format!("Observación: {}", clean_text(note)));
                }
                let local_ts = att
                    .created_at
                    .with_timezone(&chrono::Local)
                    .format("%d/%m/%Y %H:%M");
                meta_lines.push(format!("Tomada el {}", local_ts));
                let meta_text = meta_lines.join("\n");
                max_meta_h = max_meta_h.max(estimate_wrapped_height(&[(&meta_text, 44)], 26.0, 64.0));
                ws2.write_string_with_format(meta_row, col, &meta_text, &styles.photo_meta)
                    .map_err(|e| e.to_string())?;
            }

            if pair.len() == 1 {
                ws2.write_string_with_format(hdr_row, 2, "", &styles.photo_hdr_right)
                    .map_err(|e| e.to_string())?;
            }
            ws2.set_row_height(meta_row, max_meta_h)
                .map_err(|e| e.to_string())?;
            ws2.set_row_height(meta_row + 1, 10.0)
                .map_err(|e| e.to_string())?;
            p_row += 4;
        }
    }

    if let Some(mut atts) = owned_attachments.take() {
        atts.clear();
        atts.shrink_to_fit();
    }
    if let Some(flag) = cancel_flag {
        check_export_not_cancelled(flag)?;
    }
    let _ = (&input.detail.attachments, &input.detail.logs);
    workbook.save_to_buffer().map_err(|e| e.to_string())
}

/// Agrega la pestaña de Evidencias Fotográficas al reporte Excel consolidado con soporte opcional de cancelación.
pub fn append_consolidated_photos_sheet_with_cancel(
    workbook: &mut Workbook,
    photos: &[ConsolidatedChecklistPhoto],
    total_photos_in_filter: i64,
    cancel_flag: Option<&AtomicBool>,
) -> Result<(), String> {
    if let Some(flag) = cancel_flag {
        check_export_not_cancelled(flag)?;
    }
    let styles = SheetStyles::new();
    let ws = workbook.add_worksheet();
    ws.set_name("Evidencias Fotográficas")
        .map_err(|e| e.to_string())?;
    configure_printable_sheet(ws, false);
    ws.set_column_width(0, 46.0).map_err(|e| e.to_string())?;
    ws.set_column_width(1, 3.0).map_err(|e| e.to_string())?;
    ws.set_column_width(2, 46.0).map_err(|e| e.to_string())?;

    ws.set_row_height(0, 26.0).map_err(|e| e.to_string())?;
    ws.set_row_height(1, 19.0).map_err(|e| e.to_string())?;
    ws.merge_range(
        0,
        0,
        0,
        2,
        "EVIDENCIAS FOTOGRÁFICAS CONSOLIDADAS",
        &styles.banner_title,
    )
    .map_err(|e| e.to_string())?;
    let subtitle = if total_photos_in_filter > photos.len() as i64 {
        format!(
            "Mostrando {} de {} fotografías (descarga la Ficha Individual para ver todas)",
            photos.len(),
            total_photos_in_filter
        )
    } else {
        format!("Total de fotografías: {}", photos.len())
    };
    ws.merge_range(1, 0, 1, 2, &clean_text(&subtitle), &styles.banner_subtitle)
        .map_err(|e| e.to_string())?;

    if photos.is_empty() {
        ws.set_row_height(3, 26.0).map_err(|e| e.to_string())?;
        ws.merge_range(
            3,
            0,
            3,
            2,
            "No hay fotografías adjuntas para los filtros actuales.",
            &styles.cell_center,
        )
        .map_err(|e| e.to_string())?;
        return Ok(());
    }

    let mut p_row: u32 = 3;
    for (chunk_idx, pair) in photos.chunks(2).enumerate() {
        if let Some(flag) = cancel_flag {
            check_export_not_cancelled(flag)?;
        }
        let hdr_row = p_row;
        let img_row = p_row + 1;
        let meta_row = p_row + 2;

        ws.set_row_height(hdr_row, 22.0).map_err(|e| e.to_string())?;
        ws.set_row_height(img_row, 185.0).map_err(|e| e.to_string())?;

        let mut max_meta_h = 28.0f64;
        for (slot_idx, p) in pair.iter().enumerate() {
            let col: u16 = if slot_idx == 0 { 0 } else { 2 };
            let photo_num = chunk_idx * 2 + slot_idx + 1;
            let hdr_title = format!(
                "#{} — {} · {}",
                photo_num,
                p.inspection_date.format("%d/%m/%Y"),
                clean_text(&p.technician_name)
            );
            ws.write_string_with_format(hdr_row, col, &hdr_title, &styles.photo_hdr_left)
                .map_err(|e| e.to_string())?;
            ws.write_string_with_format(img_row, col, "", &styles.photo_frame)
                .map_err(|e| e.to_string())?;

            if let Ok(img) = normalize_image_for_xlsx(&p.image_data, &p.mime_type)
                .and_then(|buf| Image::new_from_buffer(&buf).map_err(|e| e.to_string()))
            {
                let scaled = img.set_scale_to_size(308, 228, true).set_alt_text(&hdr_title);
                ws.insert_image_fit_to_cell_centered(img_row, col, &scaled)
                    .map_err(|e| e.to_string())?;
            }

            let mut lines = vec![clean_text(&p.template_name)];
            if let Some(lbl) = p.item_label.as_deref() {
                lines.push(format!("Ítem: {}", clean_text(lbl)));
            }
            if let Some(cap) = p.caption.as_deref().filter(|s| !s.trim().is_empty()) {
                let item_name = p.item_label.as_deref().unwrap_or("").trim();
                if !cap.trim().eq_ignore_ascii_case(item_name) {
                    lines.push(clean_text(cap));
                }
            }
            let meta_text = lines.join("\n");
            max_meta_h = max_meta_h.max(estimate_wrapped_height(&[(&meta_text, 44)], 28.0, 64.0));
            ws.write_string_with_format(meta_row, col, &meta_text, &styles.photo_meta)
                .map_err(|e| e.to_string())?;
        }
        ws.set_row_height(meta_row, max_meta_h)
            .map_err(|e| e.to_string())?;
        ws.set_row_height(meta_row + 1, 10.0)
            .map_err(|e| e.to_string())?;
        p_row += 4;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        ChecklistCategoryScoreView, ChecklistInspectionAssistantView, ChecklistInspectionSummary,
    };
    use chrono::NaiveDate;

    fn sample_png_bytes() -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(40, 24, image::Rgba([0, 128, 255, 255]));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
            .unwrap();
        buf
    }

    fn sample_webp_bytes() -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(48, 32, image::Rgba([16, 185, 129, 255]));
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut buf), ImageFormat::WebP)
            .unwrap();
        buf
    }

    #[test]
    fn converts_webp_to_valid_jpeg_and_preserves_png() {
        let png = sample_png_bytes();
        let norm_png = normalize_image_for_xlsx(&png, "image/png").unwrap();
        assert_eq!(&norm_png[..8], b"\x89PNG\r\n\x1a\n");

        let webp = sample_webp_bytes();
        let norm_jpg = normalize_image_for_xlsx(&webp, "image/webp").unwrap();
        assert_eq!(&norm_jpg[..3], &[0xFF, 0xD8, 0xFF]);
        assert!(Image::new_from_buffer(&norm_jpg).is_ok());
    }

    #[test]
    fn generates_dynamic_individual_xlsx_with_photos_and_signatures() {
        let item_id = Uuid::new_v4();
        let asst_id = Uuid::new_v4();
        let insp_id = Uuid::new_v4();
        let insp = ChecklistInspectionSummary {
            id: insp_id,
            template_id: Some(Uuid::new_v4()),
            template_name: "Inventario de Herramientas y Equipos".to_string(),
            template_category_tag: "Auditoría de Herramientas".to_string(),
            audit_type_id: None,
            audit_type_color: Some("#0080FF".to_string()),
            track_quantities: true,
            allow_assistants: true,
            allow_absent_zero: false,
            is_absent: false,
            pass_score_snapshot: 85,
            technician_id: Uuid::new_v4(),
            technician_name: "JUAN CARLOS PEREZ".to_string(),
            technician_crew_role: "LIDER".to_string(),
            assistants_count: 1,
            absent_assistants_count: 0,
            assistants_summary: Some("CARLOS LOPEZ".to_string()),
            base_id: None,
            base_name: Some("SAN PEDRO SULA".to_string()),
            contractor_id: None,
            contractor_name: Some("ENSE".to_string()),
            inspector_user_id: None,
            inspector_name: "Supervisión Campo".to_string(),
            vehicle_plate: Some("Pick-up HAA-1234".to_string()),
            inspection_date: NaiveDate::from_ymd_opt(2026, 12, 23).unwrap(),
            earned_points: 75,
            max_points: 100,
            score_pct: 75.0,
            result_status: "BAJO_META".to_string(),
            workflow_status: "FINALIZADA".to_string(),
            started_at: Utc::now(),
            concluded_at: Some(Utc::now()),
            concluded_by_name: Some("Supervisión Campo".to_string()),
            reopen_request_status: None,
            reopen_requested_by_name: None,
            reopen_requested_at: None,
            reopen_request_reason: None,
            reopen_reviewed_by_name: None,
            reopen_reviewed_at: None,
            reopen_review_note: None,
            critical_failed_count: 0,
            minor_count: 0,
            obs_count: 1,
            fail_count: 0,
            pass_count: 1,
            na_count: 0,
            attachments_count: 1,
            general_notes: Some("Falta calibración de equipo secundario.".to_string()),
            version: 1,
            created_at: Utc::now(),
        };

        let detail = ChecklistInspectionDetail {
            inspection: insp,
            answers: vec![
                ChecklistInspectionAnswerView {
                    id: Uuid::new_v4(),
                    category_name: "Medición".to_string(),
                    item_id: Some(item_id),
                    item_label: "PON Power Meter".to_string(),
                    points_possible: 50,
                    points_earned: 50.0,
                    expected_quantity: Some(1),
                    actual_quantity: Some(1),
                    quantity_diff: Some(0),
                    is_critical: true,
                    require_photo: true,
                    state: "pass".to_string(),
                    note: None,
                    sort_order: 1,
                },
                ChecklistInspectionAnswerView {
                    id: Uuid::new_v4(),
                    category_name: "Medición".to_string(),
                    item_id: Some(Uuid::new_v4()),
                    item_label: "Localizador visual (VFL)".to_string(),
                    points_possible: 50,
                    points_earned: 25.0,
                    expected_quantity: Some(2),
                    actual_quantity: Some(1),
                    quantity_diff: Some(-1),
                    is_critical: false,
                    require_photo: false,
                    state: "obs".to_string(),
                    note: Some("Batería baja y solo 1 unidad".to_string()),
                    sort_order: 2,
                },
            ],
            attachments: vec![],
            assistants: vec![ChecklistInspectionAssistantView {
                id: Uuid::new_v4(),
                technician_id: Some(asst_id),
                technician_name: "CARLOS LOPEZ".to_string(),
                crew_role: "AUXILIAR".to_string(),
                attendance_status: "PRESENTE".to_string(),
                absence_note: None,
            }],
            category_scores: vec![ChecklistCategoryScoreView {
                category_name: "Medición".to_string(),
                earned_points: 75,
                max_points: 100,
                score_pct: 75.0,
            }],
            logs: vec![],
        };

        let mut assistant_codes = HashMap::new();
        assistant_codes.insert(asst_id, "AUX-044".to_string());

        let bytes = build_individual_checklist_xlsx(&IndividualChecklistExcelInput {
            detail,
            technician_code: Some("LID-012".to_string()),
            assistant_codes,
            attachments: vec![ChecklistExcelAttachment {
                item_id: Some(item_id),
                caption: Some("Foto PON".to_string()),
                mime_type: "image/webp".to_string(),
                created_at: Utc::now(),
                image_data: sample_webp_bytes(),
            }],
        })
        .unwrap();

        assert!(bytes.len() > 5_000);
        assert_eq!(&bytes[..4], b"PK\x03\x04");
    }

    #[test]
    fn generates_dynamic_xlsx_without_quantities_or_photos_cleanly() {
        let item_id = Uuid::new_v4();
        let insp = ChecklistInspectionSummary {
            id: Uuid::new_v4(),
            template_id: Some(Uuid::new_v4()),
            template_name: "Limpieza y Orden Vehicular".to_string(),
            template_category_tag: "Vehículo".to_string(),
            audit_type_id: None,
            audit_type_color: None,
            track_quantities: false,
            allow_assistants: false,
            allow_absent_zero: false,
            is_absent: false,
            pass_score_snapshot: 80,
            technician_id: Uuid::new_v4(),
            technician_name: "USUARIO DE PRUEBA".to_string(),
            technician_crew_role: "AUXILIAR".to_string(),
            assistants_count: 0,
            absent_assistants_count: 0,
            assistants_summary: None,
            base_id: None,
            base_name: Some("SAN PEDRO SULA".to_string()),
            contractor_id: None,
            contractor_name: Some("Cablenet".to_string()),
            inspector_user_id: None,
            inspector_name: "Inspector".to_string(),
            vehicle_plate: Some("FGH 4343".to_string()),
            inspection_date: NaiveDate::from_ymd_opt(2026, 12, 23).unwrap(),
            earned_points: 52,
            max_points: 100,
            score_pct: 52.0,
            result_status: "BAJO_META".to_string(),
            workflow_status: "FINALIZADA".to_string(),
            started_at: Utc::now(),
            concluded_at: Some(Utc::now()),
            concluded_by_name: Some("Inspector".to_string()),
            reopen_request_status: None,
            reopen_requested_by_name: None,
            reopen_requested_at: None,
            reopen_request_reason: None,
            reopen_reviewed_by_name: None,
            reopen_reviewed_at: None,
            reopen_review_note: None,
            critical_failed_count: 0,
            minor_count: 0,
            obs_count: 2,
            fail_count: 0,
            pass_count: 0,
            na_count: 0,
            attachments_count: 0,
            general_notes: None,
            version: 1,
            created_at: Utc::now(),
        };

        let detail = ChecklistInspectionDetail {
            inspection: insp,
            answers: vec![ChecklistInspectionAnswerView {
                id: Uuid::new_v4(),
                category_name: "Condiciones generales de Limpieza Vehicular".to_string(),
                item_id: Some(item_id),
                item_label: "Orden dentro de la cabina".to_string(),
                points_possible: 50,
                points_earned: 26.0,
                expected_quantity: None,
                actual_quantity: None,
                quantity_diff: None,
                is_critical: false,
                require_photo: true,
                state: "obs".to_string(),
                note: Some("Cabina desordenada".to_string()),
                sort_order: 1,
            }],
            attachments: vec![],
            assistants: vec![],
            category_scores: vec![ChecklistCategoryScoreView {
                category_name: "Condiciones generales de Limpieza Vehicular".to_string(),
                earned_points: 52,
                max_points: 100,
                score_pct: 52.0,
            }],
            logs: vec![],
        };

        let bytes = build_individual_checklist_xlsx(&IndividualChecklistExcelInput {
            detail,
            technician_code: None,
            assistant_codes: HashMap::new(),
            attachments: vec![],
        })
        .unwrap();

        assert!(bytes.len() > 4_000);
        assert_eq!(&bytes[..4], b"PK\x03\x04");
    }

    #[test]
    fn generates_dynamic_xlsx_with_minor_observation_state() {
        let insp = ChecklistInspectionSummary {
            id: Uuid::new_v4(),
            template_id: Some(Uuid::new_v4()),
            template_name: "Herramientas Fibra".to_string(),
            template_category_tag: "Herramientas".to_string(),
            audit_type_id: None,
            audit_type_color: None,
            track_quantities: false,
            allow_assistants: false,
            allow_absent_zero: false,
            is_absent: false,
            pass_score_snapshot: 85,
            technician_id: Uuid::new_v4(),
            technician_name: "TECNICO PRUEBA".to_string(),
            technician_crew_role: "LIDER".to_string(),
            assistants_count: 0,
            absent_assistants_count: 0,
            assistants_summary: None,
            base_id: None,
            base_name: Some("SAN PEDRO SULA".to_string()),
            contractor_id: None,
            contractor_name: Some("ENSE".to_string()),
            inspector_user_id: None,
            inspector_name: "Inspector".to_string(),
            vehicle_plate: None,
            inspection_date: NaiveDate::from_ymd_opt(2026, 12, 23).unwrap(),
            earned_points: 80,
            max_points: 100,
            score_pct: 80.0,
            result_status: "APROBADO_OBS".to_string(),
            workflow_status: "FINALIZADA".to_string(),
            started_at: Utc::now(),
            concluded_at: Some(Utc::now()),
            concluded_by_name: Some("Inspector".to_string()),
            reopen_request_status: None,
            reopen_requested_by_name: None,
            reopen_requested_at: None,
            reopen_request_reason: None,
            reopen_reviewed_by_name: None,
            reopen_reviewed_at: None,
            reopen_review_note: None,
            critical_failed_count: 0,
            minor_count: 1,
            obs_count: 0,
            fail_count: 0,
            pass_count: 0,
            na_count: 0,
            attachments_count: 0,
            general_notes: None,
            version: 1,
            created_at: Utc::now(),
        };

        let detail = ChecklistInspectionDetail {
            inspection: insp,
            answers: vec![ChecklistInspectionAnswerView {
                id: Uuid::new_v4(),
                category_name: "Medición".to_string(),
                item_id: Some(Uuid::new_v4()),
                item_label: "PON Power Meter".to_string(),
                points_possible: 100,
                points_earned: 80.0,
                expected_quantity: None,
                actual_quantity: None,
                quantity_diff: None,
                is_critical: true,
                require_photo: false,
                state: "minor".to_string(),
                note: Some("Sin tapones ni bolsa".to_string()),
                sort_order: 1,
            }],
            attachments: vec![],
            assistants: vec![],
            category_scores: vec![ChecklistCategoryScoreView {
                category_name: "Medición".to_string(),
                earned_points: 80,
                max_points: 100,
                score_pct: 80.0,
            }],
            logs: vec![],
        };

        let bytes = build_individual_checklist_xlsx(&IndividualChecklistExcelInput {
            detail,
            technician_code: None,
            assistant_codes: HashMap::new(),
            attachments: vec![],
        })
        .unwrap();

        assert_eq!(state_label_short("minor"), "Obs. leve");
        assert!(bytes.len() > 4_000);
        assert_eq!(&bytes[..4], b"PK\x03\x04");
    }

    #[test]
    fn generates_dynamic_xlsx_for_absent_inspection_and_absent_assistant() {
        let asst_id = Uuid::new_v4();
        let insp = ChecklistInspectionSummary {
            id: Uuid::new_v4(),
            template_id: Some(Uuid::new_v4()),
            template_name: "Presentación Personal".to_string(),
            template_category_tag: "Presentación".to_string(),
            audit_type_id: None,
            audit_type_color: Some("#EF4444".to_string()),
            track_quantities: false,
            allow_assistants: true,
            allow_absent_zero: true,
            is_absent: true,
            pass_score_snapshot: 85,
            technician_id: Uuid::new_v4(),
            technician_name: "TECNICO AUSENTE PRUEBA".to_string(),
            technician_crew_role: "LIDER".to_string(),
            assistants_count: 1,
            absent_assistants_count: 1,
            assistants_summary: Some("AUXILIAR AUSENTE [Ausente: Incapacidad]".to_string()),
            base_id: None,
            base_name: Some("SAN PEDRO SULA".to_string()),
            contractor_id: None,
            contractor_name: Some("ENSE".to_string()),
            inspector_user_id: None,
            inspector_name: "Inspector".to_string(),
            vehicle_plate: None,
            inspection_date: NaiveDate::from_ymd_opt(2026, 12, 28).unwrap(),
            earned_points: 0,
            max_points: 100,
            score_pct: 0.0,
            result_status: "AUSENTE".to_string(),
            workflow_status: "FINALIZADA".to_string(),
            started_at: Utc::now(),
            concluded_at: Some(Utc::now()),
            concluded_by_name: Some("Inspector".to_string()),
            reopen_request_status: None,
            reopen_requested_by_name: None,
            reopen_requested_at: None,
            reopen_request_reason: None,
            reopen_reviewed_by_name: None,
            reopen_reviewed_at: None,
            reopen_review_note: None,
            critical_failed_count: 0,
            minor_count: 0,
            obs_count: 0,
            fail_count: 0,
            pass_count: 0,
            na_count: 0,
            attachments_count: 0,
            general_notes: Some("No se presentó a formación.".to_string()),
            version: 1,
            created_at: Utc::now(),
        };

        let detail = ChecklistInspectionDetail {
            inspection: insp,
            answers: vec![ChecklistInspectionAnswerView {
                id: Uuid::new_v4(),
                category_name: "Uniforme y EPP".to_string(),
                item_id: Some(Uuid::new_v4()),
                item_label: "Uniforme completo".to_string(),
                points_possible: 100,
                points_earned: 0.0,
                expected_quantity: None,
                actual_quantity: None,
                quantity_diff: None,
                is_critical: false,
                require_photo: true,
                state: "absent".to_string(),
                note: None,
                sort_order: 1,
            }],
            attachments: vec![],
            assistants: vec![ChecklistInspectionAssistantView {
                id: Uuid::new_v4(),
                technician_id: Some(asst_id),
                technician_name: "AUXILIAR AUSENTE".to_string(),
                crew_role: "AUXILIAR".to_string(),
                attendance_status: "AUSENTE".to_string(),
                absence_note: Some("Incapacidad".to_string()),
            }],
            category_scores: vec![ChecklistCategoryScoreView {
                category_name: "Uniforme y EPP".to_string(),
                earned_points: 0,
                max_points: 100,
                score_pct: 0.0,
            }],
            logs: vec![],
        };

        let bytes = build_individual_checklist_xlsx(&IndividualChecklistExcelInput {
            detail,
            technician_code: Some("0501199801234".to_string()),
            assistant_codes: HashMap::from([(asst_id, "0501199905678".to_string())]),
            attachments: vec![],
        })
        .unwrap();

        assert_eq!(state_label_short("absent"), "Ausente");
        assert_eq!(result_dictamen_label("AUSENTE"), "AUSENTE (0%)");
        let mut wb: calamine::Xlsx<_> = calamine::open_workbook_from_rs(Cursor::new(bytes.as_slice())).unwrap();
        let range = calamine::Reader::worksheet_range(&mut wb, "Ficha Auditoría").unwrap();
        let joined: String = range
            .rows()
            .flat_map(|r| r.iter().map(|c| c.to_string()))
            .collect::<Vec<_>>()
            .join(" | ");
        assert!(joined.contains("Evaluado principal · AUSENTE"));
        assert!(joined.contains("Ausente — Incapacidad"));
        assert!(joined.contains("AUSENTE (0%)"));
    }
}
