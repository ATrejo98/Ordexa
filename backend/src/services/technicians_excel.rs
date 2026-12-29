use chrono::{DateTime, FixedOffset, Utc};
use rust_xlsxwriter::{
    Color, Format, FormatAlign, FormatBorder, Table, TableColumn, TableStyle, Workbook, Worksheet,
};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::AtomicBool;

use crate::models::Technician;
use crate::services::export_security::{check_export_not_cancelled, write_safe_excel_text};

fn format_timestamp_with_offset(dt: DateTime<Utc>, tz_offset_minutes: Option<i32>) -> (String, String) {
    let clamped = tz_offset_minutes.filter(|m| (-840..=840).contains(m));
    if let Some(offset_min) = clamped
        && let Some(tz) = FixedOffset::east_opt(offset_min.saturating_mul(60))
    {
        let local_dt = dt.with_timezone(&tz);
        let sign = if offset_min >= 0 { "+" } else { "-" };
        let abs_m = offset_min.abs();
        let tz_label = if abs_m % 60 == 0 {
            format!("UTC{}{}", sign, abs_m / 60)
        } else {
            format!("UTC{}{}:{:02}", sign, abs_m / 60, abs_m % 60)
        };
        return (
            format!("{} ({tz_label})", local_dt.format("%d/%m/%Y %H:%M")),
            local_dt.format("%Y%m%d_%H%M").to_string(),
        );
    }
    (
        format!("{} UTC", dt.format("%d/%m/%Y %H:%M")),
        dt.format("%Y%m%d_%H%M").to_string(),
    )
}

pub fn current_export_date_slug(tz_offset_minutes: Option<i32>) -> String {
    format_timestamp_with_offset(Utc::now(), tz_offset_minutes).1
}

fn add_excel_table(
    sheet: &mut Worksheet,
    table_name: &str,
    hdr_row: u32,
    start_col: u16,
    last_row: u32,
    headers: &[&str],
) -> Result<(), String> {
    let end_col = start_col + (headers.len().saturating_sub(1) as u16);
    let cols: Vec<TableColumn> = headers
        .iter()
        .map(|h| TableColumn::new().set_header(*h))
        .collect();
    let table = Table::new()
        .set_style(TableStyle::Medium2)
        .set_name(table_name)
        .set_columns(&cols);
    let effective_last_row = last_row.max(hdr_row + 1);
    sheet
        .add_table(hdr_row, start_col, effective_last_row, end_col, &table)
        .map_err(|e| format!("excel add_table({table_name}): {e}"))?;
    Ok(())
}

struct GroupSummary {
    total: u32,
    active: u32,
    inactive: u32,
    leaders: u32,
    auxiliaries: u32,
}

impl GroupSummary {
    fn record(&mut self, t: &Technician) {
        self.total += 1;
        if t.is_active {
            self.active += 1;
        } else {
            self.inactive += 1;
        }
        if t.crew_role.eq_ignore_ascii_case("AUXILIAR") {
            self.auxiliaries += 1;
        } else {
            self.leaders += 1;
        }
    }
}

pub fn render_technicians_catalog_workbook(
    rows: &[Technician],
    subcat_names: &HashMap<String, String>,
    filters_label: &str,
    tz_offset_minutes: Option<i32>,
    cancel_flag: &AtomicBool,
) -> Result<Vec<u8>, String> {
    check_export_not_cancelled(cancel_flag)?;
    let mut wb = Workbook::new();

    let navy = Color::RGB(0x0F2942);
    let banner_bg = Color::RGB(0x163A5F);
    let subhdr_bg = Color::RGB(0xEFF6FF);
    let slate_border = Color::RGB(0xCBD5E1);
    let slate_mid = Color::RGB(0x475569);
    let active_fg = Color::RGB(0x047857);
    let active_bg = Color::RGB(0xECFDF5);
    let inactive_fg = Color::RGB(0xBE123C);
    let inactive_bg = Color::RGB(0xFFF1F2);

    let font = "Calibri";

    let banner_title = Format::new()
        .set_font_name(font)
        .set_font_size(13.5)
        .set_bold()
        .set_font_color(Color::White)
        .set_background_color(navy)
        .set_align(FormatAlign::Left)
        .set_align(FormatAlign::VerticalCenter);
    let meta_val = Format::new()
        .set_font_name(font)
        .set_font_size(9.5)
        .set_font_color(Color::RGB(0xE2E8F0))
        .set_background_color(banner_bg)
        .set_align(FormatAlign::Left)
        .set_align(FormatAlign::VerticalCenter);
    let section_title = Format::new()
        .set_font_name(font)
        .set_font_size(10.5)
        .set_bold()
        .set_font_color(navy)
        .set_background_color(subhdr_bg)
        .set_border(FormatBorder::Thin)
        .set_border_color(slate_border)
        .set_align(FormatAlign::Left)
        .set_align(FormatAlign::VerticalCenter);
    let cell_text = Format::new()
        .set_font_name(font)
        .set_font_size(9.5)
        .set_border(FormatBorder::Thin)
        .set_border_color(slate_border)
        .set_align(FormatAlign::Left)
        .set_align(FormatAlign::VerticalCenter);
    let cell_center = Format::new()
        .set_font_name(font)
        .set_font_size(9.5)
        .set_border(FormatBorder::Thin)
        .set_border_color(slate_border)
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter);
    let cell_int = Format::new()
        .set_font_name(font)
        .set_font_size(9.5)
        .set_num_format("#,##0")
        .set_border(FormatBorder::Thin)
        .set_border_color(slate_border)
        .set_align(FormatAlign::Right)
        .set_align(FormatAlign::VerticalCenter);
    let cell_active = Format::new()
        .set_font_name(font)
        .set_font_size(9.5)
        .set_bold()
        .set_font_color(active_fg)
        .set_background_color(active_bg)
        .set_border(FormatBorder::Thin)
        .set_border_color(slate_border)
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter);
    let cell_inactive = Format::new()
        .set_font_name(font)
        .set_font_size(9.5)
        .set_bold()
        .set_font_color(inactive_fg)
        .set_background_color(inactive_bg)
        .set_border(FormatBorder::Thin)
        .set_border_color(slate_border)
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter);
    let cell_placeholder = Format::new()
        .set_font_name(font)
        .set_font_size(9.5)
        .set_italic()
        .set_font_color(slate_mid)
        .set_border(FormatBorder::Thin)
        .set_border_color(slate_border)
        .set_align(FormatAlign::VerticalCenter);

    let now = Utc::now();
    let (generated_label, _) = format_timestamp_with_offset(now, tz_offset_minutes);
    let active_total = rows.iter().filter(|t| t.is_active).count();
    let inactive_total = rows.len().saturating_sub(active_total);

    let mut by_company: BTreeMap<String, GroupSummary> = BTreeMap::new();
    let mut by_base: BTreeMap<String, GroupSummary> = BTreeMap::new();
    for t in rows {
        let comp_name = t
            .contractor_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Sin Empresa")
            .to_string();
        let base_name = t
            .base_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Sin Base Asignada")
            .to_string();
        by_company
            .entry(comp_name)
            .or_insert_with(|| GroupSummary {
                total: 0,
                active: 0,
                inactive: 0,
                leaders: 0,
                auxiliaries: 0,
            })
            .record(t);
        by_base
            .entry(base_name)
            .or_insert_with(|| GroupSummary {
                total: 0,
                active: 0,
                inactive: 0,
                leaders: 0,
                auxiliaries: 0,
            })
            .record(t);
    }

    // HOJA 1: CATÁLOGO DE TÉCNICOS
    {
        let sheet = wb.add_worksheet();
        sheet
            .set_name("Catálogo de Técnicos")
            .map_err(|e| format!("sheet1 name: {e}"))?;
        sheet.set_screen_gridlines(false);
        sheet.set_landscape();
        sheet.set_print_fit_to_pages(1, 0);
        let _ = sheet.set_row_height(0, 24);
        let _ = sheet.set_row_height(1, 18);
        let _ = sheet.set_row_height(2, 6);

        let last_col = 14u16;
        for c in 0..=last_col {
            sheet.write_blank(0, c, &banner_title).map_err(|e| format!("{e}"))?;
            sheet.write_blank(1, c, &meta_val).map_err(|e| format!("{e}"))?;
        }
        write_safe_excel_text(
            sheet,
            0,
            0,
            "Catálogo de Técnicos de Campo — ORDEXA",
            &banner_title,
        )?;
        write_safe_excel_text(
            sheet,
            1,
            0,
            &format!(
                "Generado: {generated_label}  |  Filtros: {filters_label}  |  Registros: {} ({active_total} activos · {inactive_total} inactivos)",
                rows.len()
            ),
            &meta_val,
        )?;

        let hdr_row = 3u32;
        let _ = sheet.set_row_height(hdr_row, 20);
        let _ = sheet.set_freeze_panes(hdr_row + 1, 0);
        let mut cur = hdr_row + 1;

        if rows.is_empty() {
            let _ = sheet.set_row_height(cur, 18);
            write_safe_excel_text(
                sheet,
                cur,
                0,
                "Sin técnicos que coincidan con los filtros seleccionados",
                &cell_placeholder,
            )?;
            for c in 1..=last_col {
                sheet
                    .write_blank(cur, c, &cell_placeholder)
                    .map_err(|e| format!("{e}"))?;
            }
            cur += 1;
        } else {
            for (idx, t) in rows.iter().enumerate() {
                if idx & 127 == 0 {
                    check_export_not_cancelled(cancel_flag)?;
                }
                let _ = sheet.set_row_height(cur, 18);
                sheet
                    .write_number_with_format(cur, 0, (idx + 1) as f64, &cell_center)
                    .map_err(|e| format!("{e}"))?;
                write_safe_excel_text(sheet, cur, 1, &t.full_name, &cell_text)?;
                write_safe_excel_text(
                    sheet,
                    cur,
                    2,
                    t.code.as_deref().unwrap_or("SIN DNI"),
                    &cell_center,
                )?;
                let role_label = if t.crew_role.eq_ignore_ascii_case("AUXILIAR") {
                    "Auxiliar (Solo Checklists)"
                } else {
                    "Líder"
                };
                write_safe_excel_text(sheet, cur, 3, role_label, &cell_center)?;
                write_safe_excel_text(
                    sheet,
                    cur,
                    4,
                    t.contractor_name.as_deref().unwrap_or("Sin Empresa"),
                    &cell_text,
                )?;
                write_safe_excel_text(
                    sheet,
                    cur,
                    5,
                    t.base_name.as_deref().unwrap_or("Sin Base Asignada"),
                    &cell_text,
                )?;
                let spec_label = if t.crew_role.eq_ignore_ascii_case("AUXILIAR") {
                    "No aplica".to_string()
                } else if let Some(code) = t.default_category_code.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    let key = code.to_uppercase();
                    subcat_names.get(&key).cloned().unwrap_or(key)
                } else {
                    "Flexible".to_string()
                };
                write_safe_excel_text(sheet, cur, 6, &spec_label, &cell_text)?;
                write_safe_excel_text(
                    sheet,
                    cur,
                    7,
                    t.phone.as_deref().unwrap_or(""),
                    &cell_center,
                )?;
                let (state_label, state_fmt) = if t.is_active {
                    ("Activo", &cell_active)
                } else {
                    ("Inactivo", &cell_inactive)
                };
                write_safe_excel_text(sheet, cur, 8, state_label, state_fmt)?;
                write_safe_excel_text(
                    sheet,
                    cur,
                    9,
                    t.status_note.as_deref().unwrap_or(""),
                    &cell_text,
                )?;
                let status_change_meta = match (t.status_changed_at, t.status_changed_by_name.as_deref()) {
                    (Some(dt), Some(actor)) if !actor.trim().is_empty() => {
                        let (ts_lbl, _) = format_timestamp_with_offset(dt, tz_offset_minutes);
                        format!("{ts_lbl} · {actor}")
                    }
                    (Some(dt), _) => format_timestamp_with_offset(dt, tz_offset_minutes).0,
                    _ => String::new(),
                };
                write_safe_excel_text(sheet, cur, 10, &status_change_meta, &cell_text)?;
                sheet
                    .write_number_with_format(cur, 11, t.active_orders_count as f64, &cell_int)
                    .map_err(|e| format!("{e}"))?;
                sheet
                    .write_number_with_format(cur, 12, t.completed_orders_count as f64, &cell_int)
                    .map_err(|e| format!("{e}"))?;
                sheet
                    .write_number_with_format(cur, 13, t.total_orders_count as f64, &cell_int)
                    .map_err(|e| format!("{e}"))?;
                let reg_label = format_timestamp_with_offset(t.created_at, tz_offset_minutes).0;
                write_safe_excel_text(sheet, cur, 14, &reg_label, &cell_center)?;
                cur += 1;
            }
        }

        add_excel_table(
            sheet,
            "tbl_catalogo_tecnicos",
            hdr_row,
            0,
            cur - 1,
            &[
                "#",
                "Nombre Completo",
                "DNI",
                "Rol",
                "Empresa / Proveedor",
                "Base Operativa",
                "Especialidad",
                "Teléfono",
                "Estado",
                "Observación Estado",
                "Últ. Cambio Estado",
                "OTs Activas",
                "OTs Finalizadas",
                "OTs Totales",
                "Fecha Registro",
            ],
        )?;

        let widths: [(u16, f64); 15] = [
            (0, 5.0),
            (1, 30.0),
            (2, 16.5),
            (3, 18.0),
            (4, 28.0),
            (5, 20.0),
            (6, 18.0),
            (7, 14.0),
            (8, 11.0),
            (9, 32.0),
            (10, 28.0),
            (11, 11.5),
            (12, 13.5),
            (13, 11.5),
            (14, 22.0),
        ];
        for (col, w) in widths {
            let _ = sheet.set_column_width(col, w);
        }
    }

    // HOJA 2: RESUMEN POR EMPRESA Y BASE
    {
        let sheet = wb.add_worksheet();
        sheet
            .set_name("Resumen Empresa-Base")
            .map_err(|e| format!("sheet2 name: {e}"))?;
        sheet.set_screen_gridlines(false);
        sheet.set_landscape();
        sheet.set_print_fit_to_pages(1, 0);
        let _ = sheet.set_row_height(0, 24);
        let _ = sheet.set_row_height(1, 18);
        let _ = sheet.set_row_height(2, 8);

        for c in 0..=5u16 {
            sheet.write_blank(0, c, &banner_title).map_err(|e| format!("{e}"))?;
            sheet.write_blank(1, c, &meta_val).map_err(|e| format!("{e}"))?;
        }
        write_safe_excel_text(
            sheet,
            0,
            0,
            "Resumen de Personal Técnico por Empresa y Base",
            &banner_title,
        )?;
        write_safe_excel_text(
            sheet,
            1,
            0,
            &format!("Generado: {generated_label}  |  Filtros: {filters_label}"),
            &meta_val,
        )?;

        let mut row = 3u32;
        let _ = sheet.set_row_height(row, 20);
        for c in 0..=5u16 {
            sheet.write_blank(row, c, &section_title).map_err(|e| format!("{e}"))?;
        }
        write_safe_excel_text(sheet, row, 0, "Distribución por Empresa / Proveedor", &section_title)?;
        row += 1;
        let comp_hdr = row;
        let _ = sheet.set_row_height(comp_hdr, 19);
        let mut cur = comp_hdr + 1;

        if by_company.is_empty() {
            let _ = sheet.set_row_height(cur, 17);
            write_safe_excel_text(sheet, cur, 0, "Sin registros", &cell_placeholder)?;
            for c in 1..=5u16 {
                sheet.write_blank(cur, c, &cell_placeholder).map_err(|e| format!("{e}"))?;
            }
            cur += 1;
        } else {
            for (name, stats) in &by_company {
                let _ = sheet.set_row_height(cur, 17);
                write_safe_excel_text(sheet, cur, 0, name, &cell_text)?;
                sheet.write_number_with_format(cur, 1, stats.total as f64, &cell_int).map_err(|e| format!("{e}"))?;
                sheet.write_number_with_format(cur, 2, stats.active as f64, &cell_int).map_err(|e| format!("{e}"))?;
                sheet.write_number_with_format(cur, 3, stats.inactive as f64, &cell_int).map_err(|e| format!("{e}"))?;
                sheet.write_number_with_format(cur, 4, stats.leaders as f64, &cell_int).map_err(|e| format!("{e}"))?;
                sheet.write_number_with_format(cur, 5, stats.auxiliaries as f64, &cell_int).map_err(|e| format!("{e}"))?;
                cur += 1;
            }
        }
        add_excel_table(
            sheet,
            "tbl_resumen_empresas_tec",
            comp_hdr,
            0,
            cur - 1,
            &["Empresa / Proveedor", "Total", "Activos", "Inactivos", "Líderes", "Auxiliares"],
        )?;

        row = cur + 2;
        let _ = sheet.set_row_height(row, 20);
        for c in 0..=5u16 {
            sheet.write_blank(row, c, &section_title).map_err(|e| format!("{e}"))?;
        }
        write_safe_excel_text(sheet, row, 0, "Distribución por Base Operativa", &section_title)?;
        row += 1;
        let base_hdr = row;
        let _ = sheet.set_row_height(base_hdr, 19);
        cur = base_hdr + 1;

        if by_base.is_empty() {
            let _ = sheet.set_row_height(cur, 17);
            write_safe_excel_text(sheet, cur, 0, "Sin registros", &cell_placeholder)?;
            for c in 1..=5u16 {
                sheet.write_blank(cur, c, &cell_placeholder).map_err(|e| format!("{e}"))?;
            }
            cur += 1;
        } else {
            for (name, stats) in &by_base {
                let _ = sheet.set_row_height(cur, 17);
                write_safe_excel_text(sheet, cur, 0, name, &cell_text)?;
                sheet.write_number_with_format(cur, 1, stats.total as f64, &cell_int).map_err(|e| format!("{e}"))?;
                sheet.write_number_with_format(cur, 2, stats.active as f64, &cell_int).map_err(|e| format!("{e}"))?;
                sheet.write_number_with_format(cur, 3, stats.inactive as f64, &cell_int).map_err(|e| format!("{e}"))?;
                sheet.write_number_with_format(cur, 4, stats.leaders as f64, &cell_int).map_err(|e| format!("{e}"))?;
                sheet.write_number_with_format(cur, 5, stats.auxiliaries as f64, &cell_int).map_err(|e| format!("{e}"))?;
                cur += 1;
            }
        }
        add_excel_table(
            sheet,
            "tbl_resumen_bases_tec",
            base_hdr,
            0,
            cur - 1,
            &["Base Operativa", "Total", "Activos", "Inactivos", "Líderes", "Auxiliares"],
        )?;

        for (col, w) in [(0u16, 32.0), (1, 11.0), (2, 11.0), (3, 11.0), (4, 11.0), (5, 11.0)] {
            let _ = sheet.set_column_width(col, w);
        }
    }

    check_export_not_cancelled(cancel_flag)?;
    wb.save_to_buffer()
        .map_err(|e| format!("excel save_to_buffer: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use calamine::{open_workbook_from_rs, Data, Reader, Xlsx};
    use std::io::Cursor;
    use uuid::Uuid;

    #[test]
    fn renders_sanitized_technicians_catalog_workbook_with_status_notes() {
        let now = Utc::now();
        let rows = vec![
            Technician {
                id: Uuid::from_u128(1),
                code: Some("0501199012345".to_string()),
                full_name: "CARLOS MENDEZ".to_string(),
                base_id: Some(Uuid::from_u128(10)),
                base_name: Some("SAN PEDRO SULA".to_string()),
                contractor_id: Some(Uuid::from_u128(20)),
                contractor_name: Some("Cable Net".to_string()),
                phone: Some("99887766".to_string()),
                is_active: true,
                crew_role: "LIDER".to_string(),
                default_category_code: Some("INSTALACION".to_string()),
                status_note: None,
                status_changed_at: None,
                status_changed_by_name: None,
                active_orders_count: 4,
                scheduled_active_orders_count: 3,
                completed_orders_count: 25,
                total_orders_count: 29,
                created_at: now,
                updated_at: now,
            },
            Technician {
                id: Uuid::from_u128(2),
                code: Some("0501199500001".to_string()),
                full_name: "AUXILIAR BAJA".to_string(),
                base_id: None,
                base_name: None,
                contractor_id: Some(Uuid::from_u128(20)),
                contractor_name: Some("Cable Net".to_string()),
                phone: None,
                is_active: false,
                crew_role: "AUXILIAR".to_string(),
                default_category_code: None,
                status_note: Some("=CMD|'/C calc'!A0 Renuncia voluntaria".to_string()),
                status_changed_at: Some(now),
                status_changed_by_name: Some("ADMIN".to_string()),
                active_orders_count: 0,
                scheduled_active_orders_count: 0,
                completed_orders_count: 0,
                total_orders_count: 0,
                created_at: now,
                updated_at: now,
            },
        ];

        let mut subcats = HashMap::new();
        subcats.insert("INSTALACION".to_string(), "Instalaciones".to_string());

        let cancel_flag = AtomicBool::new(false);
        let bytes = render_technicians_catalog_workbook(
            &rows,
            &subcats,
            "Todos",
            Some(-360),
            &cancel_flag,
        )
        .expect("workbook should build cleanly");

        let mut book: Xlsx<_> =
            open_workbook_from_rs(Cursor::new(bytes)).expect("generated xlsx parses");
        assert_eq!(
            book.sheet_names(),
            vec![
                "Catálogo de Técnicos".to_string(),
                "Resumen Empresa-Base".to_string()
            ]
        );

        let range = book
            .worksheet_range("Catálogo de Técnicos")
            .expect("sheet1 exists");
        assert_eq!(
            range.get_value((3, 9)),
            Some(&Data::String("Observación Estado".to_string()))
        );
        assert_eq!(
            range.get_value((4, 8)),
            Some(&Data::String("Activo".to_string()))
        );
        assert_eq!(
            range.get_value((5, 8)),
            Some(&Data::String("Inactivo".to_string()))
        );
        match range.get_value((5, 9)) {
            Some(Data::String(s)) => assert!(
                s.starts_with("'="),
                "status note formula payload must be sanitized, got {s}"
            ),
            other => panic!("expected sanitized note string, got {other:?}"),
        }
    }
}
