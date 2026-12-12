use calamine::{open_workbook_auto_from_rs, Data, Range, Reader};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Cursor;
use crate::models::{ExternalSystem, SystemColumnMapping};

pub const MAX_EXCEL_FILE_BYTES: usize = 50 * 1024 * 1024;
pub const MAX_EXCEL_SHEETS: usize = 40;
pub const MAX_EXCEL_ROWS: usize = 100_000;
pub const MAX_EXCEL_COLS: usize = 200;
pub const MAX_EXCEL_CELLS: usize = 5_000_000;

/// Valida extensión, tamaño y firma mágica antes de abrir archivos Excel con calamine.
pub fn validate_excel_upload(file_name: Option<&str>, bytes: &[u8]) -> Result<(), String> {
    if bytes.is_empty() {
        return Err("El archivo Excel está vacío.".to_string());
    }
    if bytes.len() > MAX_EXCEL_FILE_BYTES {
        return Err("El archivo Excel excede el límite máximo permitido de 50 MB.".to_string());
    }
    if let Some(name) = file_name {
        let clean = name.trim().to_ascii_lowercase();
        let allowed_ext = clean.ends_with(".xlsx")
            || clean.ends_with(".xls")
            || clean.ends_with(".xlsm")
            || clean.ends_with(".xlsb")
            || clean.ends_with(".ods");
        if !allowed_ext {
            return Err(
                "Formato no soportado. Solo se admiten hojas de cálculo .xlsx, .xls, .xlsm, .xlsb u .ods."
                    .to_string(),
            );
        }
    }
    let is_zip_container = bytes.starts_with(b"PK\x03\x04")
        || bytes.starts_with(b"PK\x05\x06")
        || bytes.starts_with(b"PK\x07\x08");
    let is_ole2_xls = bytes.starts_with(b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1");
    if !is_zip_container && !is_ole2_xls {
        return Err(
            "El archivo no tiene una firma binaria válida de libro Excel (.xlsx/.xls)."
                .to_string(),
        );
    }
    Ok(())
}

pub fn validate_excel_worksheet_dimensions(sheet_count: usize, range: &Range<Data>) -> Result<(), String> {
    if sheet_count == 0 {
        return Err("El archivo Excel no contiene hojas de cálculo.".to_string());
    }
    if sheet_count > MAX_EXCEL_SHEETS {
        return Err(format!(
            "El archivo Excel contiene demasiadas hojas ({}; máximo {}).",
            sheet_count, MAX_EXCEL_SHEETS
        ));
    }
    let (height, width) = range.get_size();
    if height > MAX_EXCEL_ROWS || width > MAX_EXCEL_COLS {
        return Err(format!(
            "Las dimensiones de la hoja ({} filas × {} columnas) superan los límites seguros ({} × {}).",
            height, width, MAX_EXCEL_ROWS, MAX_EXCEL_COLS
        ));
    }
    if height.saturating_mul(width) > MAX_EXCEL_CELLS {
        return Err("La hoja de cálculo supera el límite máximo de celdas procesables.".to_string());
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedJirehOrder {
    pub customer_code: String,
    pub sucursal: String,
    pub customer_name: String,
    pub sector: Option<String>,
    pub barrio: Option<String>,
    pub direccion: Option<String>,
    pub order_type: String,
    pub plan_name: Option<String>,
    pub fecha_registro: Option<String>,
    pub fecha_visita: Option<String>,
    pub fecha_fin: Option<String>,
    pub sequential: Option<String>,
    pub estado: Option<String>,
    pub tecnico: Option<String>,
    pub identification: Option<String>,
    pub phone_primary: Option<String>,
    pub phone_secondary: Option<String>,
    pub equipment_details: Option<String>,
    pub nap: Option<String>,
    pub poste: Option<String>,
    pub order_reason: Option<String>,
    pub origin_notes: Option<String>,
    #[serde(default)]
    pub source_system: Option<String>,
}

fn normalize_header(s: &str) -> String {
    s.trim()
        .to_lowercase()
        .replace('á', "a")
        .replace('é', "e")
        .replace('í', "i")
        .replace('ó', "o")
        .replace('ú', "u")
        .replace('ñ', "n")
}

fn excel_date_to_datetime(serial: f64) -> Option<chrono::NaiveDateTime> {
    if serial <= 0.0 {
        return None;
    }
    let days = serial.floor() as i64;
    let fraction = serial - serial.floor();
    let seconds_in_day = (fraction * 86400.0).round() as u32;

    let base_date = chrono::NaiveDate::from_ymd_opt(1899, 12, 30)?;
    let target_date = base_date.checked_add_signed(chrono::Duration::days(days))?;
    let target_time = chrono::NaiveTime::from_num_seconds_from_midnight_opt(seconds_in_day.min(86399), 0)?;
    Some(target_date.and_time(target_time))
}

fn cell_to_string(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(s) => s.trim().to_string(),
        Data::Float(f) => {
            if f.fract() == 0.0 {
                format!("{:.0}", f)
            } else {
                format!("{}", f)
            }
        }
        Data::Int(i) => format!("{}", i),
        Data::Bool(b) => format!("{}", b),
        Data::DateTime(dt) => {
            if let Some(ndt) = excel_date_to_datetime(dt.as_f64()) {
                ndt.format("%Y-%m-%d %H:%M:%S").to_string()
            } else {
                format!("{}", dt)
            }
        }
        Data::DateTimeIso(s) => s.clone(),
        Data::DurationIso(s) => s.clone(),
        Data::Error(e) => format!("{:?}", e),
    }
}

const REQUIRED_CANONICAL_FIELDS: &[(&str, &str)] = &[
    ("customer_code", "Código / Secuencial OT"),
    ("customer_name", "Nombre del Cliente / Titular"),
    ("order_type", "Tipo de Orden / Labor"),
    ("fecha_registro", "Fecha de Registro en Origen"),
];

fn validate_required_mappings(
    system_code: &str,
    system_name: &str,
    mappings: &[SystemColumnMapping],
) -> Result<(), String> {
    let mut missing_mappings = Vec::new();
    for &(key, label) in REQUIRED_CANONICAL_FIELDS {
        let is_mapped = mappings
            .iter()
            .any(|m| m.target_field_key == key && !m.source_column_name.trim().is_empty());
        if !is_mapped {
            missing_mappings.push(format!("'{}' ({})", label, key));
        }
    }

    if !missing_mappings.is_empty() {
        return Err(format!(
            "No se puede importar con el sistema '{}' ({}): Tiene campos obligatorios sin mapear: {}. Por favor vincúlelos en 'Catálogos y Admin > Sistemas de Origen' antes de importar.",
            system_name,
            system_code,
            missing_mappings.join(", ")
        ));
    }
    Ok(())
}

/// Abre el libro Excel desde memoria, valida límites estructurales y extrae el rango de la primera hoja.
fn open_first_worksheet_range(bytes: &[u8]) -> Result<calamine::Range<Data>, String> {
    validate_excel_upload(None, bytes)?;
    let cursor = Cursor::new(bytes);
    let mut workbook = open_workbook_auto_from_rs(cursor)
        .map_err(|e| format!("Error al abrir archivo Excel: {}", e))?;

    let sheet_names = workbook.sheet_names();
    if sheet_names.is_empty() {
        return Err("El archivo Excel no contiene hojas de cálculo".to_string());
    }

    let first_sheet = sheet_names[0].clone();
    let range = workbook
        .worksheet_range(&first_sheet)
        .map_err(|e| format!("Error al leer hoja '{}': {}", first_sheet, e))?;
    validate_excel_worksheet_dimensions(sheet_names.len(), &range)?;
    Ok(range)
}

/// Parsea un archivo Excel dinámicamente guiado por la plantilla de mapeo de un sistema externo.
/// Valida que las columnas obligatorias del sistema estén mapeadas y presentes en el archivo.
pub fn parse_excel_with_mappings(
    bytes: &[u8],
    system_code: &str,
    system_name: &str,
    mappings: &[SystemColumnMapping],
) -> Result<Vec<ParsedJirehOrder>, String> {
    validate_required_mappings(system_code, system_name, mappings)?;
    let range = open_first_worksheet_range(bytes)?;
    parse_range_with_mappings(&range, system_code, system_name, mappings)
}

fn parse_range_with_mappings(
    range: &calamine::Range<Data>,
    system_code: &str,
    system_name: &str,
    mappings: &[SystemColumnMapping],
) -> Result<Vec<ParsedJirehOrder>, String> {

    // 2. Normalizar nombres de columnas mapeadas para este sistema
    let mut target_to_norm_source: HashMap<String, String> = HashMap::new();
    for m in mappings {
        let norm_source = normalize_header(&m.source_column_name);
        if !norm_source.is_empty() {
            target_to_norm_source.insert(m.target_field_key.clone(), norm_source);
        }
    }

    // 3. Buscar la fila de cabecera en las primeras 15 filas
    let mut header_map: HashMap<String, usize> = HashMap::new();
    let mut header_row_index: Option<usize> = None;
    let mut best_match_count = 0;

    for (row_idx, row) in range.rows().enumerate().take(15) {
        let normalized_row: Vec<String> = row
            .iter()
            .map(cell_to_string)
            .map(|s| normalize_header(&s))
            .collect();

        let mut match_count = 0;
        for target_norm_source in target_to_norm_source.values() {
            if normalized_row.iter().any(|h| h == target_norm_source) {
                match_count += 1;
            }
        }

        if match_count >= 2 && match_count > best_match_count {
            best_match_count = match_count;
            header_row_index = Some(row_idx);
            header_map.clear();
            for (col_idx, h) in normalized_row.iter().enumerate() {
                if !h.is_empty() {
                    header_map.insert(h.clone(), col_idx);
                }
            }
        }
    }

    let header_idx = header_row_index.ok_or_else(|| {
        format!(
            "El archivo Excel no contiene los encabezados esperados para el sistema '{}' ({}). Verifique que el archivo corresponda a este sistema o actualice el mapeo de columnas.",
            system_name, system_code
        )
    })?;

    // 4. Validar que las columnas obligatorias existan efectivamente en el archivo Excel
    let mut missing_file_columns = Vec::new();
    for &(key, label) in REQUIRED_CANONICAL_FIELDS {
        if let Some(norm_source) = target_to_norm_source.get(key)
            && !header_map.contains_key(norm_source) {
                let orig_name = mappings
                    .iter()
                    .find(|m| m.target_field_key == key)
                    .map(|m| m.source_column_name.as_str())
                    .unwrap_or(norm_source);
                missing_file_columns.push(format!("'{}' (esperada para {})", orig_name, label));
            }
    }

    if !missing_file_columns.is_empty() {
        return Err(format!(
            "El archivo Excel no coincide con la plantilla del sistema '{}': Faltan las siguientes columnas requeridas en el archivo: {}.",
            system_name,
            missing_file_columns.join(", ")
        ));
    }

    // 5. Extracción de valores
    let get_field = |row: &[Data], target_key: &str| -> Option<String> {
        let norm_source = target_to_norm_source.get(target_key)?;
        let &col_idx = header_map.get(norm_source)?;
        if col_idx < row.len() {
            let s = cell_to_string(&row[col_idx]);
            if s.is_empty() {
                None
            } else {
                Some(s)
            }
        } else {
            None
        }
    };

    let mut orders = Vec::new();

    for row in range.rows().skip(header_idx + 1) {
        let customer_code = get_field(row, "customer_code").unwrap_or_default();
        let customer_name = get_field(row, "customer_name").unwrap_or_default();

        if customer_code.is_empty() && customer_name.is_empty() {
            continue;
        }

        let code_lower = customer_code.to_lowercase();
        let name_lower = customer_name.to_lowercase();
        if code_lower.starts_with("reporte generado")
            || code_lower.starts_with("total")
            || code_lower.contains("generado por")
            || name_lower.starts_with("reporte generado")
            || name_lower.starts_with("total")
        {
            continue;
        }

        let sucursal = get_field(row, "sucursal").unwrap_or_else(|| "SAN PEDRO SULA".to_string());
        let sector = get_field(row, "sector");
        let barrio = get_field(row, "colonia").or_else(|| get_field(row, "barrio"));
        let direccion = get_field(row, "direccion");
        let order_type = get_field(row, "order_type").unwrap_or_else(|| "GENERAL".to_string());
        let plan_name = get_field(row, "plan_name");
        let fecha_registro = get_field(row, "fecha_registro");
        let fecha_visita = get_field(row, "fecha_visita");
        let fecha_fin = get_field(row, "fecha_fin");
        let sequential = get_field(row, "sequential").or_else(|| Some("000000000".to_string()));
        let estado = get_field(row, "estado").or_else(|| Some("PENDIENTE".to_string()));
        let tecnico = get_field(row, "tecnico");
        let identification = get_field(row, "identification");
        let phone_primary = get_field(row, "phone_primary");
        let phone_secondary = get_field(row, "phone_secondary");
        let equipment_details = get_field(row, "equipment_details");
        let nap = get_field(row, "nap");
        let poste = get_field(row, "poste");
        let order_reason = get_field(row, "order_reason");
        let origin_notes = get_field(row, "origin_notes");

        orders.push(ParsedJirehOrder {
            customer_code,
            sucursal,
            customer_name,
            sector,
            barrio,
            direccion,
            order_type,
            plan_name,
            fecha_registro,
            fecha_visita,
            fecha_fin,
            sequential,
            estado,
            tecnico,
            identification,
            phone_primary,
            phone_secondary,
            equipment_details,
            nap,
            poste,
            order_reason,
            origin_notes,
            source_system: Some(system_code.to_string()),
        });
    }

    if orders.is_empty() {
        return Err(format!(
            "El archivo Excel no contiene filas válidas de órdenes para el sistema '{}'.",
            system_name
        ));
    }

    Ok(orders)
}

fn detect_best_system_in_range<'a>(
    range: &calamine::Range<Data>,
    systems_with_mappings: &'a [(ExternalSystem, Vec<SystemColumnMapping>)],
) -> Result<(&'a ExternalSystem, &'a [SystemColumnMapping]), String> {
    if systems_with_mappings.is_empty() {
        return Err("No hay sistemas de origen configurados en la base de datos.".to_string());
    }

    // Extraer las cabeceras candidatas de las primeras 15 filas
    let mut all_row_headers: Vec<Vec<String>> = Vec::new();
    for row in range.rows().take(15) {
        let normalized_row: Vec<String> = row
            .iter()
            .map(cell_to_string)
            .map(|s| normalize_header(&s))
            .collect();
        if !normalized_row.is_empty() {
            all_row_headers.push(normalized_row);
        }
    }

    let required_canonical_fields = ["customer_code", "customer_name", "order_type", "fecha_registro"];

    let mut best_score = 0;
    let mut best_system_idx: Option<usize> = None;

    for (sys_idx, (_sys, mappings)) in systems_with_mappings.iter().enumerate() {
        if mappings.is_empty() {
            continue;
        }

        let req_sources: Vec<String> = mappings
            .iter()
            .filter(|m| {
                required_canonical_fields.contains(&m.target_field_key.as_str())
                    && !m.source_column_name.trim().is_empty()
            })
            .map(|m| normalize_header(&m.source_column_name))
            .collect();

        let all_sources: Vec<String> = mappings
            .iter()
            .filter(|m| !m.source_column_name.trim().is_empty())
            .map(|m| normalize_header(&m.source_column_name))
            .collect();

        for row in &all_row_headers {
            let matched_count = all_sources.iter().filter(|src| row.contains(src)).count();
            let req_matched_count = req_sources.iter().filter(|src| row.contains(src)).count();

            let mut score = matched_count * 10;
            if !req_sources.is_empty() && req_matched_count == req_sources.len() {
                score += 100;
            }

            if score > best_score && matched_count >= 2 {
                best_score = score;
                best_system_idx = Some(sys_idx);
            }
        }
    }

    let idx = best_system_idx.ok_or_else(|| {
        "No se pudo identificar a qué sistema de origen corresponde este archivo Excel. Por favor verifique las columnas en 'Catálogos y Admin > Sistemas de Origen' o seleccione el sistema manualmente.".to_string()
    })?;

    let (sys, mappings) = &systems_with_mappings[idx];
    Ok((sys, mappings.as_slice()))
}

/// Identifica automáticamente cuál de los sistemas configurados coincide mejor con los encabezados del archivo Excel.
#[cfg(test)]
pub fn detect_best_system<'a>(
    bytes: &[u8],
    systems_with_mappings: &'a [(ExternalSystem, Vec<SystemColumnMapping>)],
) -> Result<(&'a ExternalSystem, &'a [SystemColumnMapping]), String> {
    if systems_with_mappings.is_empty() {
        return Err("No hay sistemas de origen configurados en la base de datos.".to_string());
    }
    let range = open_first_worksheet_range(bytes)?;
    detect_best_system_in_range(&range, systems_with_mappings)
}

/// Detecta el sistema de origen y parsea las órdenes del archivo Excel en una **única pasada**
/// (abriendo y descomprimiendo el libro ZIP/XML una sola vez).
pub fn detect_and_parse_auto(
    bytes: &[u8],
    systems_with_mappings: &[(ExternalSystem, Vec<SystemColumnMapping>)],
) -> Result<(ExternalSystem, Vec<ParsedJirehOrder>), String> {
    if systems_with_mappings.is_empty() {
        return Err("No hay sistemas de origen configurados en la base de datos.".to_string());
    }
    let range = open_first_worksheet_range(bytes)?;
    let (matched_sys, matched_mappings) =
        detect_best_system_in_range(&range, systems_with_mappings)?;
    validate_required_mappings(&matched_sys.code, &matched_sys.name, matched_mappings)?;
    let orders = parse_range_with_mappings(
        &range,
        &matched_sys.code,
        &matched_sys.name,
        matched_mappings,
    )?;
    Ok((matched_sys.clone(), orders))
}

/// Semáforo acotado para parseo concurrente de archivos Excel/CSV (protege CPU y memoria bajo carga).
pub fn excel_parse_semaphore() -> &'static std::sync::Arc<tokio::sync::Semaphore> {
    static SEM: std::sync::OnceLock<std::sync::Arc<tokio::sync::Semaphore>> =
        std::sync::OnceLock::new();
    SEM.get_or_init(|| {
        let permits = std::thread::available_parallelism()
            .map(|n| n.get().clamp(2, 6))
            .unwrap_or(3);
        std::sync::Arc::new(tokio::sync::Semaphore::new(permits))
    })
}

pub async fn acquire_excel_parse_permit(
) -> Result<tokio::sync::OwnedSemaphorePermit, (axum::http::StatusCode, String)> {
    match tokio::time::timeout(
        std::time::Duration::from_secs(20),
        excel_parse_semaphore().clone().acquire_owned(),
    )
    .await
    {
        Ok(Ok(permit)) => Ok(permit),
        _ => Err((
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "El servidor está procesando múltiples archivos Excel simultáneamente. Intenta nuevamente en unos segundos.".to_string(),
        )),
    }
}

/// Ejecuta detección automática + parseo en una única pasada sobre un hilo bloqueante acotado.
pub async fn detect_and_parse_auto_blocking(
    bytes: Vec<u8>,
    systems_with_mappings: Vec<(ExternalSystem, Vec<SystemColumnMapping>)>,
) -> Result<(ExternalSystem, Vec<ParsedJirehOrder>), (axum::http::StatusCode, String)> {
    let permit = acquire_excel_parse_permit().await?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        detect_and_parse_auto(&bytes, &systems_with_mappings)
            .map_err(|e| (axum::http::StatusCode::UNPROCESSABLE_ENTITY, e))
    })
    .await
    .map_err(|e| crate::errors::internal_err("excel_auto_parse_spawn", e))?
}

/// Ejecuta parseo dirigido por mapeos sobre un hilo bloqueante acotado.
pub async fn parse_excel_with_mappings_blocking(
    bytes: Vec<u8>,
    system_code: String,
    system_name: String,
    mappings: Vec<SystemColumnMapping>,
) -> Result<Vec<ParsedJirehOrder>, (axum::http::StatusCode, String)> {
    let permit = acquire_excel_parse_permit().await?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        parse_excel_with_mappings(&bytes, &system_code, &system_name, &mappings)
            .map_err(|e| (axum::http::StatusCode::UNPROCESSABLE_ENTITY, e))
    })
    .await
    .map_err(|e| crate::errors::internal_err("excel_parse_spawn", e))?
}

/// Parser histórico / fallback predeterminado para JIREH (usado en pruebas unitarias)
#[cfg(test)]
pub fn parse_jireh_excel(bytes: &[u8]) -> Result<Vec<ParsedJirehOrder>, String> {
    validate_excel_upload(None, bytes)?;
    let cursor = Cursor::new(bytes);
    let mut workbook = open_workbook_auto_from_rs(cursor)
        .map_err(|e| format!("Error al abrir archivo Excel: {}", e))?;

    let sheet_names = workbook.sheet_names();
    if sheet_names.is_empty() {
        return Err("El archivo Excel no contiene hojas de cálculo".to_string());
    }

    let first_sheet = sheet_names[0].clone();
    let range = workbook
        .worksheet_range(&first_sheet)
        .map_err(|e| format!("Error al leer hoja '{}': {}", first_sheet, e))?;
    validate_excel_worksheet_dimensions(sheet_names.len(), &range)?;

    let mut header_map: HashMap<String, usize> = HashMap::new();
    let mut header_row_index: Option<usize> = None;

    for (row_idx, row) in range.rows().enumerate().take(10) {
        let normalized_row: Vec<String> = row.iter().map(cell_to_string).map(|s| normalize_header(&s)).collect();
        if normalized_row.iter().any(|h| h == "codigo" || h == "cliente" || h == "sucursal") {
            header_row_index = Some(row_idx);
            for (col_idx, h) in normalized_row.iter().enumerate() {
                if !h.is_empty() {
                    header_map.insert(h.clone(), col_idx);
                }
            }
            break;
        }
    }

    let header_idx = header_row_index.ok_or_else(|| {
        "El archivo no corresponde a un formato reconocido de JIREH (no se encontró la fila con encabezados como 'Código', 'Cliente', 'Sucursal').".to_string()
    })?;

    let get_val = |row: &[Data], key: &str| -> Option<String> {
        let norm_key = normalize_header(key);
        header_map.get(&norm_key).and_then(|&col_idx| {
            if col_idx < row.len() {
                let s = cell_to_string(&row[col_idx]);
                if s.is_empty() {
                    None
                } else {
                    Some(s)
                }
            } else {
                None
            }
        })
    };

    let mut orders = Vec::new();

    for row in range.rows().skip(header_idx + 1) {
        let customer_code = get_val(row, "codigo").or_else(|| get_val(row, "cod")).unwrap_or_default();
        let customer_name = get_val(row, "cliente").unwrap_or_default();

        if customer_code.is_empty() && customer_name.is_empty() {
            continue;
        }

        let code_lower = customer_code.to_lowercase();
        let name_lower = customer_name.to_lowercase();
        if code_lower.starts_with("reporte generado")
            || code_lower.starts_with("total")
            || code_lower.contains("generado por")
            || name_lower.starts_with("reporte generado")
            || name_lower.starts_with("total")
        {
            continue;
        }

        let sucursal = get_val(row, "sucursal").unwrap_or_else(|| "SAN PEDRO SULA".to_string());
        let sector = get_val(row, "sector");
        let barrio = get_val(row, "barrio");
        let direccion = get_val(row, "direccion");
        let order_type = get_val(row, "tipo orden").unwrap_or_else(|| "GENERAL".to_string());
        let plan_name = get_val(row, "plan(es)").or_else(|| get_val(row, "planes"));
        let fecha_registro = get_val(row, "fecha registro");
        let fecha_visita = get_val(row, "fecha visita");
        let fecha_fin = get_val(row, "fecha fin");
        let sequential = get_val(row, "secuencial");
        let estado = get_val(row, "estado");
        let tecnico = get_val(row, "tecnico");
        let identification = get_val(row, "identificacion");
        let phone_primary = get_val(row, "contactos").or_else(|| get_val(row, "telefono"));
        let equipment_details = get_val(row, "datos equipo").or_else(|| get_val(row, "equipo"));
        let nap = get_val(row, "nap");
        let poste = get_val(row, "poste");
        let order_reason = get_val(row, "motivo");
        let origin_notes = get_val(row, "observaciones");

        orders.push(ParsedJirehOrder {
            customer_code,
            sucursal,
            customer_name,
            sector,
            barrio,
            direccion,
            order_type,
            plan_name,
            fecha_registro,
            fecha_visita,
            fecha_fin,
            sequential,
            estado,
            tecnico,
            identification,
            phone_primary,
            phone_secondary: None,
            equipment_details,
            nap,
            poste,
            order_reason,
            origin_notes,
            source_system: Some("JIREH".to_string()),
        });
    }

    if orders.is_empty() {
        return Err("El archivo no contiene filas válidas de órdenes de trabajo para importar.".to_string());
    }

    Ok(orders)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    #[ignore = "Requiere archivo local ../docs/muestra_jireh.xlsx (omitido del repositorio)"]
    fn test_parse_real_jireh_file() {
        let bytes = std::fs::read("../docs/muestra_jireh.xlsx").expect("File must exist");
        let orders = parse_jireh_excel(&bytes).expect("Should parse real file");
        assert_eq!(orders.len(), 184);
    }

    #[test]
    fn test_reject_invalid_bytes() {
        let res = parse_jireh_excel(b"archivo_invalido_de_prueba");
        assert!(res.is_err());
        let msg = res.unwrap_err();
        assert!(
            msg.contains("firma binaria válida") || msg.contains("Error al abrir archivo Excel"),
            "Mensaje inesperado: {}",
            msg
        );

        assert!(validate_excel_upload(Some("malware.exe"), b"PK\x03\x04test").is_err());
        assert!(validate_excel_upload(Some("vacio.xlsx"), b"").is_err());
        assert!(validate_excel_upload(Some("valido.xlsx"), b"PK\x03\x04dummy").is_ok());
    }

    fn xml_escape(input: &str) -> String {
        input
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;")
    }

    fn col_index_to_letter(mut col_idx: usize) -> String {
        let mut s = String::new();
        loop {
            let rem = col_idx % 26;
            s.insert(0, (b'A' + rem as u8) as char);
            if col_idx < 26 {
                break;
            }
            col_idx = col_idx / 26 - 1;
        }
        s
    }

    /// Genera un archivo `.xlsx` OOXML válido en memoria (sin dependencias adicionales) para pruebas y benchmarks.
    pub fn build_synthetic_xlsx(rows: &[Vec<String>]) -> Vec<u8> {
        use std::io::Write;
        use zip::write::SimpleFileOptions;

        let buf = std::io::Cursor::new(Vec::new());
        let mut zw = zip::ZipWriter::new(buf);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>"#;

        let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#;

        let workbook_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets>
    <sheet name="Ordenes" sheetId="1" r:id="rId1"/>
  </sheets>
</workbook>"#;

        let workbook_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"#;

        let mut sheet_xml = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
"#,
        );
        for (r_idx, row) in rows.iter().enumerate() {
            let row_num = r_idx + 1;
            sheet_xml.push_str(&format!("    <row r=\"{}\">\n", row_num));
            for (c_idx, val) in row.iter().enumerate() {
                let cell_ref = format!("{}{}", col_index_to_letter(c_idx), row_num);
                sheet_xml.push_str(&format!(
                    "      <c r=\"{}\" t=\"inlineStr\"><is><t>{}</t></is></c>\n",
                    cell_ref,
                    xml_escape(val)
                ));
            }
            sheet_xml.push_str("    </row>\n");
        }
        sheet_xml.push_str("  </sheetData>\n</worksheet>");

        zw.start_file("[Content_Types].xml", opts).unwrap();
        zw.write_all(content_types.as_bytes()).unwrap();
        zw.start_file("_rels/.rels", opts).unwrap();
        zw.write_all(rels.as_bytes()).unwrap();
        zw.start_file("xl/workbook.xml", opts).unwrap();
        zw.write_all(workbook_xml.as_bytes()).unwrap();
        zw.start_file("xl/_rels/workbook.xml.rels", opts).unwrap();
        zw.write_all(workbook_rels.as_bytes()).unwrap();
        zw.start_file("xl/worksheets/sheet1.xml", opts).unwrap();
        zw.write_all(sheet_xml.as_bytes()).unwrap();

        zw.finish().unwrap().into_inner()
    }

    pub fn sample_jireh_fixture_rows(count: usize, prefix: &str) -> Vec<Vec<String>> {
        let mut rows = vec![vec![
            "Codigo".into(),
            "Secuencial".into(),
            "Cliente".into(),
            "Tipo Orden".into(),
            "Sucursal".into(),
            "Barrio".into(),
            "Sector".into(),
            "Estado".into(),
            "Fecha Registro".into(),
            "Tecnico".into(),
            "Observaciones".into(),
        ]];
        for i in 0..count {
            let otype = match i % 3 {
                0 => "REPARACION FO",
                1 => "INSTALACION INTERNET",
                _ => "CORTE SERVICIO NO_ENSE",
            };
            rows.push(vec![
                format!("{}{:05}", prefix, 100 + i),
                format!("{}", (i % 5) + 1),
                format!("Cliente Sintético {} #{}", prefix, i),
                otype.into(),
                if i % 2 == 0 { "SPS".into() } else { "TGU".into() },
                format!("Colonia Centro {}", i % 10),
                format!("SEC-{}", (i % 4) + 1),
                if i % 4 == 0 { "TERMINADO".into() } else { "PENDIENTE".into() },
                "2026-12-01 09:30:00".into(),
                "TECNICO PRUEBA".into(),
                format!("=Nota controlada #{}", i),
            ]);
        }
        rows
    }

    #[test]
    fn benchmark_and_validate_single_pass_auto_vs_double_pass_xlsx() {
        let now = chrono::Utc::now();
        let make_map = |sys_id: uuid::Uuid, cols: &[(&str, &str)]| -> Vec<SystemColumnMapping> {
            cols.iter()
                .map(|&(src, dst)| SystemColumnMapping {
                    id: uuid::Uuid::new_v4(),
                    system_id: sys_id,
                    source_column_name: src.to_string(),
                    target_field_key: dst.to_string(),
                    is_required: matches!(
                        dst,
                        "customer_code" | "customer_name" | "order_type" | "fecha_registro"
                    ),
                    created_at: now,
                    updated_at: now,
                })
                .collect()
        };

        let other_id = uuid::Uuid::new_v4();
        let jireh_id = uuid::Uuid::new_v4();
        let systems_with_mappings = vec![
            (
                ExternalSystem {
                    id: other_id,
                    code: "OTRO_ERP".into(),
                    name: "Otro ERP".into(),
                    description: None,
                    is_default: false,
                    is_active: true,
                    mapped_columns_count: None,
                    orders_count: None,
                    detected_headers: None,
                    created_at: now,
                    updated_at: now,
                },
                make_map(
                    other_id,
                    &[
                        ("ACCOUNT_NO", "customer_code"),
                        ("SUBSCRIBER_NAME", "customer_name"),
                        ("WORK_KIND", "order_type"),
                        ("CREATED_ON", "fecha_registro"),
                    ],
                ),
            ),
            (
                ExternalSystem {
                    id: jireh_id,
                    code: "JIREH_SYN".into(),
                    name: "Jireh Sintético".into(),
                    description: None,
                    is_default: true,
                    is_active: true,
                    mapped_columns_count: None,
                    orders_count: None,
                    detected_headers: None,
                    created_at: now,
                    updated_at: now,
                },
                make_map(
                    jireh_id,
                    &[
                        ("Codigo", "customer_code"),
                        ("Secuencial", "sequential"),
                        ("Cliente", "customer_name"),
                        ("Tipo Orden", "order_type"),
                        ("Sucursal", "sucursal"),
                        ("Barrio", "colonia"),
                        ("Sector", "sector"),
                        ("Estado", "estado"),
                        ("Fecha Registro", "fecha_registro"),
                        ("Tecnico", "tecnico"),
                        ("Observaciones", "origin_notes"),
                    ],
                ),
            ),
        ];

        let rows = sample_jireh_fixture_rows(300, "SYN");
        let bytes = build_synthetic_xlsx(&rows);

        let iters = 10;
        let t_double_start = std::time::Instant::now();
        let mut double_orders = Vec::new();
        for _ in 0..iters {
            let (sys, maps) = detect_best_system(&bytes, &systems_with_mappings).unwrap();
            double_orders = parse_excel_with_mappings(&bytes, &sys.code, &sys.name, maps).unwrap();
        }
        let double_elapsed = t_double_start.elapsed();

        let t_single_start = std::time::Instant::now();
        let mut single_sys_code = String::new();
        let mut single_orders = Vec::new();
        for _ in 0..iters {
            let (sys, orders) = detect_and_parse_auto(&bytes, &systems_with_mappings).unwrap();
            single_sys_code = sys.code;
            single_orders = orders;
        }
        let single_elapsed = t_single_start.elapsed();

        println!(
            "BENCH_XLSX_AUTO: rows=300 iters={} double_pass_ms={:.2} single_pass_ms={:.2} speedup_pct={:.1}%",
            iters,
            double_elapsed.as_secs_f64() * 1000.0,
            single_elapsed.as_secs_f64() * 1000.0,
            ((double_elapsed.as_secs_f64() - single_elapsed.as_secs_f64()) / double_elapsed.as_secs_f64().max(1e-9)) * 100.0,
        );

        assert_eq!(single_sys_code, "JIREH_SYN");
        assert_eq!(single_orders.len(), 300);
        assert_eq!(single_orders.len(), double_orders.len());
        assert_eq!(single_orders[0].customer_code, "SYN00100");
        assert_eq!(single_orders[0].sequential.as_deref(), Some("1"));
        assert!(single_elapsed < double_elapsed, "Single-pass debe ser estrictamente más rápido que double-pass");
    }

    fn build_rich_synthetic_ooxml() -> Vec<u8> {
        use std::io::Write;
        use zip::write::SimpleFileOptions;

        let buf = std::io::Cursor::new(Vec::new());
        let mut zw = zip::ZipWriter::new(buf);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-officedocument.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
  <Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>"#;
        let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#;
        let workbook_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets>
    <sheet name="Ordenes" sheetId="1" r:id="rId1"/>
    <sheet name="Resumen" sheetId="2" r:id="rId2"/>
  </sheets>
</workbook>"#;
        let workbook_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/>
</Relationships>"#;

        // Fila 1: banner; Fila 2: vacía; Fila 3: cabeceras; Fila 4: datos c/ ceros, fórmula y fecha serial (46000.5 => 2025-12-09 12:00:00);
        // Fila 5: vacía; Fila 6: caracteres especiales; Fila 7: Total (debe omitirse)
        let sheet1_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1"><c r="A1" t="inlineStr"><is><t>REPORTE DIARIO JIREH</t></is></c></row>
    <row r="3">
      <c r="A3" t="inlineStr"><is><t>Codigo</t></is></c>
      <c r="B3" t="inlineStr"><is><t>Secuencial</t></is></c>
      <c r="C3" t="inlineStr"><is><t>Cliente</t></is></c>
      <c r="D3" t="inlineStr"><is><t>Tipo Orden</t></is></c>
      <c r="E3" t="inlineStr"><is><t>Sucursal</t></is></c>
      <c r="F3" t="inlineStr"><is><t>Barrio</t></is></c>
      <c r="G3" t="inlineStr"><is><t>Fecha Registro</t></is></c>
      <c r="H3" t="inlineStr"><is><t>Observaciones</t></is></c>
    </row>
    <row r="4">
      <c r="A4" t="inlineStr"><is><t>000456</t></is></c>
      <c r="B4"><f>10+2</f><v>12</v></c>
      <c r="C4" t="inlineStr"><is><t>José María Nuñez</t></is></c>
      <c r="D4" t="inlineStr"><is><t>REPARACION FO</t></is></c>
      <c r="E4" t="inlineStr"><is><t>SPS</t></is></c>
      <c r="F4" t="inlineStr"><is><t>Colonia Cabañas</t></is></c>
      <c r="G4" t="inlineStr"><is><t>2026-12-01 09:30:00</t></is></c>
      <c r="H4" t="inlineStr"><is><t>=SUM(A1:A2) Nota técnica</t></is></c>
    </row>
    <row r="6">
      <c r="A6" t="inlineStr"><is><t>000999</t></is></c>
      <c r="B6" t="inlineStr"><is><t>00007</t></is></c>
      <c r="C6" t="inlineStr"><is><t>Ana Ávila Peña</t></is></c>
      <c r="D6" t="inlineStr"><is><t>INSTALACION</t></is></c>
      <c r="G6" t="inlineStr"><is><t>01/12/2026</t></is></c>
    </row>
    <row r="7">
      <c r="A7" t="inlineStr"><is><t>Total general</t></is></c>
      <c r="C7" t="inlineStr"><is><t>2 registros</t></is></c>
    </row>
  </sheetData>
</worksheet>"#;
        let sheet2_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>IGNORAR</t></is></c></row></sheetData></worksheet>"#;

        zw.start_file("[Content_Types].xml", opts).unwrap();
        zw.write_all(content_types.as_bytes()).unwrap();
        zw.start_file("_rels/.rels", opts).unwrap();
        zw.write_all(rels.as_bytes()).unwrap();
        zw.start_file("xl/workbook.xml", opts).unwrap();
        zw.write_all(workbook_xml.as_bytes()).unwrap();
        zw.start_file("xl/_rels/workbook.xml.rels", opts).unwrap();
        zw.write_all(workbook_rels.as_bytes()).unwrap();
        zw.start_file("xl/worksheets/sheet1.xml", opts).unwrap();
        zw.write_all(sheet1_xml.as_bytes()).unwrap();
        zw.start_file("xl/worksheets/sheet2.xml", opts).unwrap();
        zw.write_all(sheet2_xml.as_bytes()).unwrap();
        zw.finish().unwrap().into_inner()
    }

    fn build_synthetic_ods() -> Vec<u8> {
        use std::io::Write;
        use zip::write::SimpleFileOptions;

        let buf = std::io::Cursor::new(Vec::new());
        let mut zw = zip::ZipWriter::new(buf);
        let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let deflated = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        zw.start_file("mimetype", stored).unwrap();
        zw.write_all(b"application/vnd.oasis.opendocument.spreadsheet").unwrap();

        let manifest = r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.2">
  <manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/>
  <manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
</manifest:manifest>"#;
        let content = concat!(
            r#"<?xml version="1.0" encoding="UTF-8"?>"#,
            r#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" office:version="1.2">"#,
            r#"<office:body><office:spreadsheet><table:table table:name="Ordenes">"#,
            r#"<table:table-row>"#,
            r#"<table:table-cell office:value-type="string"><text:p>Codigo</text:p></table:table-cell>"#,
            r#"<table:table-cell office:value-type="string"><text:p>Secuencial</text:p></table:table-cell>"#,
            r#"<table:table-cell office:value-type="string"><text:p>Cliente</text:p></table:table-cell>"#,
            r#"<table:table-cell office:value-type="string"><text:p>Tipo Orden</text:p></table:table-cell>"#,
            r#"<table:table-cell office:value-type="string"><text:p>Fecha Registro</text:p></table:table-cell>"#,
            r#"</table:table-row>"#,
            r#"<table:table-row>"#,
            r#"<table:table-cell office:value-type="string"><text:p>000777</text:p></table:table-cell>"#,
            r#"<table:table-cell office:value-type="string"><text:p>00009</text:p></table:table-cell>"#,
            r#"<table:table-cell office:value-type="string"><text:p>Cliente ODS Ñandú</text:p></table:table-cell>"#,
            r#"<table:table-cell office:value-type="string"><text:p>REPARACION</text:p></table:table-cell>"#,
            r#"<table:table-cell office:value-type="string"><text:p>2026-12-02 10:15:00</text:p></table:table-cell>"#,
            r#"</table:table-row>"#,
            r#"</table:table></office:spreadsheet></office:body></office:document-content>"#,
        );

        zw.start_file("META-INF/manifest.xml", deflated).unwrap();
        zw.write_all(manifest.as_bytes()).unwrap();
        zw.start_file("content.xml", deflated).unwrap();
        zw.write_all(content.as_bytes()).unwrap();
        zw.finish().unwrap().into_inner()
    }

    #[test]
    fn parses_xlsx_xlsm_ods_leading_zeros_formulas_special_chars_and_rejects_corrupt_ole2() {
        let now = chrono::Utc::now();
        let sys_id = uuid::Uuid::new_v4();
        let sys = ExternalSystem {
            id: sys_id,
            code: "JIREH_SPS".into(),
            name: "Jireh SPS".into(),
            description: None,
            is_default: true,
            is_active: true,
            mapped_columns_count: None,
            orders_count: None,
            detected_headers: None,
            created_at: now,
            updated_at: now,
        };
        let maps: Vec<SystemColumnMapping> = [
            ("Codigo", "customer_code"),
            ("Secuencial", "sequential"),
            ("Cliente", "customer_name"),
            ("Tipo Orden", "order_type"),
            ("Sucursal", "sucursal"),
            ("Barrio", "barrio"),
            ("Fecha Registro", "fecha_registro"),
            ("Observaciones", "origin_notes"),
        ]
        .iter()
        .map(|&(src, dst)| SystemColumnMapping {
            id: uuid::Uuid::new_v4(),
            system_id: sys_id,
            source_column_name: src.to_string(),
            target_field_key: dst.to_string(),
            is_required: matches!(
                dst,
                "customer_code" | "customer_name" | "order_type" | "fecha_registro"
            ),
            created_at: now,
            updated_at: now,
        })
        .collect();

        // 1) OOXML multi-hoja (.xlsx / .xlsm): cabecera desplazada, ceros iniciales, fórmula, vacías, UTF-8
        let xlsx_bytes = build_rich_synthetic_ooxml();
        assert!(validate_excel_upload(Some("carga.xlsx"), &xlsx_bytes).is_ok());
        assert!(validate_excel_upload(Some("carga.xlsm"), &xlsx_bytes).is_ok());
        assert!(validate_excel_upload(Some("carga.xlsb"), b"PK\x03\x04test").is_ok());
        let (det_sys, orders) =
            detect_and_parse_auto(&xlsx_bytes, &[(sys.clone(), maps.clone())])
                .expect("OOXML sintético debe parsearse");
        assert_eq!(det_sys.code, "JIREH_SPS");
        assert_eq!(orders.len(), 2, "Debe omitir banner, fila vacía y Total general");
        assert_eq!(orders[0].customer_code, "000456");
        assert_eq!(orders[0].sequential.as_deref(), Some("12"));
        assert_eq!(orders[0].customer_name, "José María Nuñez");
        assert_eq!(orders[0].barrio.as_deref(), Some("Colonia Cabañas"));
        assert_eq!(orders[0].origin_notes.as_deref(), Some("=SUM(A1:A2) Nota técnica"));
        assert_eq!(orders[1].customer_code, "000999");
        assert_eq!(orders[1].sequential.as_deref(), Some("00007"));
        assert_eq!(orders[1].sucursal, "SAN PEDRO SULA");

        // 2) ODS (OpenDocument Spreadsheet)
        let ods_bytes = build_synthetic_ods();
        assert!(validate_excel_upload(Some("hoja.ods"), &ods_bytes).is_ok());
        let (_det_ods, ods_orders) =
            detect_and_parse_auto(&ods_bytes, &[(sys, maps)])
                .expect("ODS sintético debe parsearse");
        assert_eq!(ods_orders.len(), 1);
        assert_eq!(ods_orders[0].customer_code, "000777");
        assert_eq!(ods_orders[0].sequential.as_deref(), Some("00009"));
        assert_eq!(ods_orders[0].customer_name, "Cliente ODS Ñandú");

        // 3) Contenedor CFB/OLE2 (.xls) corrupto / truncado: debe fallar controlado sin panic
        let mut corrupt_ole2 = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
        corrupt_ole2.extend_from_slice(&[0xFF; 64]);
        assert!(validate_excel_upload(Some("danado.xls"), &corrupt_ole2).is_ok());
        assert!(open_first_worksheet_range(&corrupt_ole2).is_err());

        // 4) ZIP truncado / corrupto (.xlsx/.xlsb) sin panic
        let corrupt_zip = b"PK\x03\x04corrupt_zip_payload_without_central_dir";
        assert!(open_first_worksheet_range(corrupt_zip).is_err());

        println!(
            "PARITY_SNAPSHOT: xlsx_count={} first={}|{}|{} second={}|{} ods_count={} ods={}|{}",
            orders.len(),
            orders[0].customer_code,
            orders[0].sequential.as_deref().unwrap_or(""),
            orders[0].origin_notes.as_deref().unwrap_or(""),
            orders[1].customer_code,
            orders[1].sequential.as_deref().unwrap_or(""),
            ods_orders.len(),
            ods_orders[0].customer_code,
            ods_orders[0].customer_name,
        );
    }

    #[test]
    fn parses_excel_serial_date_styles_xml_and_rejects_excessive_sheets() {
        use std::io::Write;
        use zip::write::SimpleFileOptions;

        let buf = std::io::Cursor::new(Vec::new());
        let mut zw = zip::ZipWriter::new(buf);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-officedocument.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>"#;
        let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#;
        let workbook_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets><sheet name="Ordenes" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#;
        let workbook_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>"#;
        let styles_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <cellXfs count="2">
    <xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>
    <xf numFmtId="22" fontId="0" fillId="0" borderId="0" applyNumberFormat="1"/>
  </cellXfs>
</styleSheet>"#;
        let sheet1_xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetData>
    <row r="1">
      <c r="A1" t="inlineStr"><is><t>Codigo</t></is></c>
      <c r="B1" t="inlineStr"><is><t>Cliente</t></is></c>
      <c r="C1" t="inlineStr"><is><t>Tipo Orden</t></is></c>
      <c r="D1" t="inlineStr"><is><t>Fecha Registro</t></is></c>
    </row>
    <row r="2">
      <c r="A2" t="inlineStr"><is><t>001234</t></is></c>
      <c r="B2" t="inlineStr"><is><t>Cliente Fecha Serial</t></is></c>
      <c r="C2" t="inlineStr"><is><t>REPARACION</t></is></c>
      <c r="D2" s="1"><v>46000.5</v></c>
    </row>
  </sheetData>
</worksheet>"#;

        zw.start_file("[Content_Types].xml", opts).unwrap();
        zw.write_all(content_types.as_bytes()).unwrap();
        zw.start_file("_rels/.rels", opts).unwrap();
        zw.write_all(rels.as_bytes()).unwrap();
        zw.start_file("xl/workbook.xml", opts).unwrap();
        zw.write_all(workbook_xml.as_bytes()).unwrap();
        zw.start_file("xl/_rels/workbook.xml.rels", opts).unwrap();
        zw.write_all(workbook_rels.as_bytes()).unwrap();
        zw.start_file("xl/styles.xml", opts).unwrap();
        zw.write_all(styles_xml.as_bytes()).unwrap();
        zw.start_file("xl/worksheets/sheet1.xml", opts).unwrap();
        zw.write_all(sheet1_xml.as_bytes()).unwrap();
        let bytes = zw.finish().unwrap().into_inner();

        let range = open_first_worksheet_range(&bytes).expect("debe abrir xlsx con styles.xml");
        assert!(validate_excel_worksheet_dimensions(99, &range).is_err());
        let dt = excel_date_to_datetime(46000.5).expect("fecha serial valida");
        assert_eq!(dt.format("%Y-%m-%d %H:%M:%S").to_string(), "2025-12-09 12:00:00");
        let orders = parse_jireh_excel(&bytes).expect("parse_jireh_excel con fecha serial");
        assert_eq!(orders.len(), 1);
        assert_eq!(orders[0].customer_code, "001234");
        assert!(
            orders[0].fecha_registro.as_deref().unwrap_or("").starts_with("2025-12-09"),
            "fecha_registro parseada inesperada: {:?}",
            orders[0].fecha_registro
        );
    }

    fn build_synthetic_xls_biff8() -> Vec<u8> {
        fn push_rec(out: &mut Vec<u8>, typ: u16, data: &[u8]) {
            out.extend_from_slice(&typ.to_le_bytes());
            out.extend_from_slice(&(data.len() as u16).to_le_bytes());
            out.extend_from_slice(data);
        }
        fn bof(dt: u16) -> Vec<u8> {
            let mut b = vec![0u8; 16];
            b[0..2].copy_from_slice(&0x0600u16.to_le_bytes());
            b[2..4].copy_from_slice(&dt.to_le_bytes());
            b
        }
        fn push_short_utf16(out: &mut Vec<u8>, s: &str) {
            let units: Vec<u16> = s.encode_utf16().collect();
            out.push(units.len() as u8);
            out.push(0x01); // fHighByte = 1 (UTF-16LE)
            for u in units {
                out.extend_from_slice(&u.to_le_bytes());
            }
        }
        fn label_cell(row: u16, col: u16, s: &str) -> Vec<u8> {
            let units: Vec<u16> = s.encode_utf16().collect();
            let mut b = Vec::with_capacity(9 + units.len() * 2);
            b.extend_from_slice(&row.to_le_bytes());
            b.extend_from_slice(&col.to_le_bytes());
            b.extend_from_slice(&0u16.to_le_bytes()); // ixfe = 0
            b.extend_from_slice(&(units.len() as u16).to_le_bytes());
            b.push(0x01); // fHighByte = 1 (UTF-16LE)
            for u in units {
                b.extend_from_slice(&u.to_le_bytes());
            }
            b
        }
        fn number_cell(row: u16, col: u16, ixfe: u16, val: f64) -> Vec<u8> {
            let mut b = Vec::with_capacity(14);
            b.extend_from_slice(&row.to_le_bytes());
            b.extend_from_slice(&col.to_le_bytes());
            b.extend_from_slice(&ixfe.to_le_bytes());
            b.extend_from_slice(&val.to_le_bytes());
            b
        }

        let mut wb = Vec::new();
        push_rec(&mut wb, 0x0809, &bof(0x0005));
        push_rec(&mut wb, 0x0042, &1200u16.to_le_bytes()); // CodePage UTF-16LE

        let mut xf0 = vec![0u8; 20];
        xf0[2..4].copy_from_slice(&0u16.to_le_bytes());
        push_rec(&mut wb, 0x00E0, &xf0);
        let mut xf1 = vec![0u8; 20];
        xf1[2..4].copy_from_slice(&22u16.to_le_bytes()); // Built-in date format 22
        push_rec(&mut wb, 0x00E0, &xf1);

        let mut bs1 = Vec::new();
        bs1.extend_from_slice(&0u32.to_le_bytes());
        bs1.push(0x00); // visible
        bs1.push(0x00); // worksheet
        push_short_utf16(&mut bs1, "Ordenes");
        let bs1_pos_offset = wb.len() + 4;
        push_rec(&mut wb, 0x0085, &bs1);
        push_rec(&mut wb, 0x000A, &[]); // EOF globals

        let sheet_offset = wb.len() as u32;
        wb[bs1_pos_offset..bs1_pos_offset + 4].copy_from_slice(&sheet_offset.to_le_bytes());

        // Sheet 1 substream (offset row 1 to exercise header detection across blank top row)
        push_rec(&mut wb, 0x0809, &bof(0x0010));
        let mut dims = Vec::with_capacity(14);
        dims.extend_from_slice(&1u32.to_le_bytes());
        dims.extend_from_slice(&4u32.to_le_bytes());
        dims.extend_from_slice(&0u16.to_le_bytes());
        dims.extend_from_slice(&6u16.to_le_bytes());
        dims.extend_from_slice(&0u16.to_le_bytes());
        push_rec(&mut wb, 0x0200, &dims);

        for (col, h) in [
            "Código",
            "Cliente",
            "Tipo Orden",
            "Fecha Registro",
            "Observaciones",
            "Telefono",
        ]
        .iter()
        .enumerate()
        {
            push_rec(&mut wb, 0x0204, &label_cell(1, col as u16, h));
        }
        // Row 2: valid row with leading zeros, UTF-8 accents, serial datetime, numeric text
        push_rec(&mut wb, 0x0204, &label_cell(2, 0, "000412"));
        push_rec(&mut wb, 0x0204, &label_cell(2, 1, "Cliente BIFF8 Niño Ñandú"));
        push_rec(&mut wb, 0x0204, &label_cell(2, 2, "REPARACION"));
        push_rec(&mut wb, 0x0203, &number_cell(2, 3, 1, 46000.5));
        push_rec(&mut wb, 0x0204, &label_cell(2, 4, "Área Norte — Revisión"));
        push_rec(&mut wb, 0x0203, &number_cell(2, 5, 0, 99112233.0));
        // Row 3: partial row (empty Tipo Orden / Observaciones) to test graceful empty cells
        push_rec(&mut wb, 0x0204, &label_cell(3, 0, "000413"));
        push_rec(&mut wb, 0x0204, &label_cell(3, 1, "Segundo Registro"));
        push_rec(&mut wb, 0x0204, &label_cell(3, 2, "INSTALACION"));
        push_rec(&mut wb, 0x0204, &label_cell(3, 3, "2025-12-10 08:30:00"));
        push_rec(&mut wb, 0x000A, &[]); // EOF sheet

        // Pad stream >= 4096 bytes so standard FAT sectors apply cleanly without mini-stream
        let padded_len = wb.len().max(4096).div_ceil(512) * 512;
        wb.resize(padded_len, 0);
        let stream_sectors = padded_len / 512;

        // Build MS-CFB v3 container: Header | FAT(0) | Dir(1) | Workbook(2..2+stream_sectors)
        let mut cfb = vec![0u8; 512 * (3 + stream_sectors)];
        cfb[0..8].copy_from_slice(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
        cfb[24..26].copy_from_slice(&0x003Eu16.to_le_bytes());
        cfb[26..28].copy_from_slice(&0x0003u16.to_le_bytes());
        cfb[28..30].copy_from_slice(&0xFFFEu16.to_le_bytes());
        cfb[30..32].copy_from_slice(&9u16.to_le_bytes()); // 512B sector
        cfb[32..34].copy_from_slice(&6u16.to_le_bytes()); // 64B mini sector
        cfb[44..48].copy_from_slice(&1u32.to_le_bytes()); // num_fat_sectors = 1
        cfb[48..52].copy_from_slice(&1u32.to_le_bytes()); // first_dir_sector = 1
        cfb[56..60].copy_from_slice(&4096u32.to_le_bytes()); // mini_cutoff = 4096
        cfb[60..64].copy_from_slice(&0xFFFFFFFEu32.to_le_bytes());
        cfb[68..72].copy_from_slice(&0xFFFFFFFEu32.to_le_bytes());
        cfb[76..80].copy_from_slice(&0u32.to_le_bytes()); // DIFAT[0] = sector 0 (FAT)
        for i in 1..109 {
            let off = 76 + i * 4;
            cfb[off..off + 4].copy_from_slice(&0xFFFFFFFFu32.to_le_bytes());
        }

        // Sector 0: FAT
        let fat = &mut cfb[512..1024];
        fat[0..4].copy_from_slice(&0xFFFFFFFDu32.to_le_bytes()); // FATSECT
        fat[4..8].copy_from_slice(&0xFFFFFFFEu32.to_le_bytes()); // ENDOFCHAIN (Dir)
        for idx in 0..stream_sectors {
            let sec = 2 + idx;
            let next = if idx + 1 < stream_sectors {
                (sec + 1) as u32
            } else {
                0xFFFFFFFEu32
            };
            fat[sec * 4..sec * 4 + 4].copy_from_slice(&next.to_le_bytes());
        }
        for idx in (2 + stream_sectors)..128 {
            fat[idx * 4..idx * 4 + 4].copy_from_slice(&0xFFFFFFFFu32.to_le_bytes());
        }

        // Sector 1: Directory entries (0 = Root Entry, 1 = Workbook, 2..3 = unused)
        let write_dir_entry = |slot: &mut [u8], name: &str, typ: u8, child: u32, start: u32, len: u64| {
            let units: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            for (i, u) in units.iter().enumerate() {
                slot[i * 2..i * 2 + 2].copy_from_slice(&u.to_le_bytes());
            }
            slot[64..66].copy_from_slice(&((units.len() * 2) as u16).to_le_bytes());
            slot[66] = typ;
            slot[67] = 1; // black node
            slot[68..72].copy_from_slice(&0xFFFFFFFFu32.to_le_bytes());
            slot[72..76].copy_from_slice(&0xFFFFFFFFu32.to_le_bytes());
            slot[76..80].copy_from_slice(&child.to_le_bytes());
            slot[116..120].copy_from_slice(&start.to_le_bytes());
            slot[120..128].copy_from_slice(&len.to_le_bytes());
        };
        write_dir_entry(&mut cfb[1024..1152], "Root Entry", 5, 1, 0xFFFFFFFE, 0);
        write_dir_entry(&mut cfb[1152..1280], "Workbook", 2, 0xFFFFFFFF, 2, padded_len as u64);
        for empty_idx in 2..4 {
            let base = 1024 + empty_idx * 128;
            cfb[base + 68..base + 72].copy_from_slice(&0xFFFFFFFFu32.to_le_bytes());
            cfb[base + 72..base + 76].copy_from_slice(&0xFFFFFFFFu32.to_le_bytes());
            cfb[base + 76..base + 80].copy_from_slice(&0xFFFFFFFFu32.to_le_bytes());
        }

        cfb[1536..1536 + padded_len].copy_from_slice(&wb);
        cfb
    }

    fn build_synthetic_xlsb_biff12() -> Vec<u8> {
        use std::io::Write;
        fn write_var_type(out: &mut Vec<u8>, typ: u16) {
            if typ < 0x80 {
                out.push(typ as u8);
            } else {
                out.push(((typ & 0x7F) as u8) | 0x80);
                out.push(((typ >> 7) & 0x7F) as u8);
            }
        }
        fn write_var_len(out: &mut Vec<u8>, mut len: usize) {
            loop {
                let byte = (len & 0x7F) as u8;
                len >>= 7;
                if len == 0 {
                    out.push(byte);
                    break;
                } else {
                    out.push(byte | 0x80);
                }
            }
        }
        fn push_rec(out: &mut Vec<u8>, typ: u16, payload: &[u8]) {
            write_var_type(out, typ);
            write_var_len(out, payload.len());
            out.extend_from_slice(payload);
        }
        fn push_wide_str(out: &mut Vec<u8>, s: &str) {
            let units: Vec<u16> = s.encode_utf16().collect();
            out.extend_from_slice(&(units.len() as u32).to_le_bytes());
            for u in units {
                out.extend_from_slice(&u.to_le_bytes());
            }
        }
        fn cell_str(col: u32, s: &str) -> Vec<u8> {
            let mut b = Vec::new();
            b.extend_from_slice(&col.to_le_bytes());
            b.extend_from_slice(&0u32.to_le_bytes()); // iStyleRef = 0
            push_wide_str(&mut b, s);
            b
        }
        fn cell_real(col: u32, style: u32, v: f64) -> Vec<u8> {
            let mut b = Vec::with_capacity(16);
            b.extend_from_slice(&col.to_le_bytes());
            b.extend_from_slice(&style.to_le_bytes());
            b.extend_from_slice(&v.to_le_bytes());
            b
        }

        let mut styles_bin = Vec::new();
        push_rec(&mut styles_bin, 0x0267, &0u32.to_le_bytes()); // BrtBeginFmts (0)
        push_rec(&mut styles_bin, 0x0269, &2u32.to_le_bytes()); // BrtBeginCellXFs (2)
        let xf0 = vec![0u8; 16];
        push_rec(&mut styles_bin, 0x002F, &xf0);
        let mut xf1 = vec![0u8; 16];
        xf1[2..4].copy_from_slice(&22u16.to_le_bytes()); // Builtin date fmt 22
        push_rec(&mut styles_bin, 0x002F, &xf1);

        let mut workbook_bin = Vec::new();
        push_rec(&mut workbook_bin, 0x0099, &[0u8; 24]); // BrtWbProp
        let mut sh1 = Vec::new();
        sh1.extend_from_slice(&0u32.to_le_bytes()); // visible
        sh1.extend_from_slice(&1u32.to_le_bytes()); // sheetId
        push_wide_str(&mut sh1, "rId1");
        push_wide_str(&mut sh1, "Ordenes");
        push_rec(&mut workbook_bin, 0x009C, &sh1);
        let mut sh2 = Vec::new();
        sh2.extend_from_slice(&0u32.to_le_bytes());
        sh2.extend_from_slice(&2u32.to_le_bytes());
        push_wide_str(&mut sh2, "rId3");
        push_wide_str(&mut sh2, "Resumen");
        push_rec(&mut workbook_bin, 0x009C, &sh2);
        push_rec(&mut workbook_bin, 0x0090, &[]); // BrtEndBundleShs
        push_rec(&mut workbook_bin, 0x0084, &[]); // BrtEndBook

        let mut sheet1_bin = Vec::new();
        push_rec(&mut sheet1_bin, 0x0081, &[]); // BrtBeginSheet
        let mut dim1 = Vec::with_capacity(16);
        dim1.extend_from_slice(&0u32.to_le_bytes());
        dim1.extend_from_slice(&2u32.to_le_bytes());
        dim1.extend_from_slice(&0u32.to_le_bytes());
        dim1.extend_from_slice(&4u32.to_le_bytes());
        push_rec(&mut sheet1_bin, 0x0094, &dim1);
        push_rec(&mut sheet1_bin, 0x0091, &[]); // BrtBeginSheetData

        // Row 0 headers
        push_rec(&mut sheet1_bin, 0x0000, &[0u8; 8]);
        for (col, h) in ["Codigo", "Cliente", "Tipo Orden", "Fecha Registro", "Sector"]
            .iter()
            .enumerate()
        {
            push_rec(&mut sheet1_bin, 0x0006, &cell_str(col as u32, h));
        }

        // Row 1 valid row with leading zeros, accents, serial datetime
        let mut r1 = vec![0u8; 8];
        r1[0..4].copy_from_slice(&1u32.to_le_bytes());
        push_rec(&mut sheet1_bin, 0x0000, &r1);
        push_rec(&mut sheet1_bin, 0x0006, &cell_str(0, "009876"));
        push_rec(&mut sheet1_bin, 0x0006, &cell_str(1, "María José Cañón"));
        push_rec(&mut sheet1_bin, 0x0006, &cell_str(2, "INSTALACION"));
        push_rec(&mut sheet1_bin, 0x0005, &cell_real(3, 1, 46000.5));
        push_rec(&mut sheet1_bin, 0x0006, &cell_str(4, "Zona Céntrica — Sector 01"));

        // Row 2 empty cell / fallback row
        let mut r2 = vec![0u8; 8];
        r2[0..4].copy_from_slice(&2u32.to_le_bytes());
        push_rec(&mut sheet1_bin, 0x0000, &r2);
        push_rec(&mut sheet1_bin, 0x0006, &cell_str(0, "009877"));
        push_rec(&mut sheet1_bin, 0x0006, &cell_str(1, "Sin Barrio Definido"));
        push_rec(&mut sheet1_bin, 0x0006, &cell_str(2, "REPARACION"));
        push_rec(&mut sheet1_bin, 0x0006, &cell_str(3, "2025-12-11 09:15:00"));

        push_rec(&mut sheet1_bin, 0x0092, &[]); // BrtEndSheetData
        push_rec(&mut sheet1_bin, 0x0082, &[]); // BrtEndSheet

        // Second sheet (ensuring multi-sheet XLSB reads primary Ordenes cleanly)
        let mut sheet2_bin = Vec::new();
        push_rec(&mut sheet2_bin, 0x0081, &[]);
        push_rec(&mut sheet2_bin, 0x0094, &[0u8; 16]);
        push_rec(&mut sheet2_bin, 0x0091, &[]);
        push_rec(&mut sheet2_bin, 0x0092, &[]);
        push_rec(&mut sheet2_bin, 0x0082, &[]);

        let buf = Cursor::new(Vec::new());
        let mut zw = zip::ZipWriter::new(buf);
        let opts = zip::write::SimpleFileOptions::default();

        let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="bin" ContentType="application/vnd.ms-excel.sheet.binary.macroEnabled.main"/>
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
</Types>"#;
        let root_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.bin"/>
</Relationships>"#;
        let wb_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.bin"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.bin"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.bin"/>
</Relationships>"#;

        zw.start_file("[Content_Types].xml", opts).unwrap();
        zw.write_all(content_types.as_bytes()).unwrap();
        zw.start_file("_rels/.rels", opts).unwrap();
        zw.write_all(root_rels.as_bytes()).unwrap();
        zw.start_file("xl/_rels/workbook.bin.rels", opts).unwrap();
        zw.write_all(wb_rels.as_bytes()).unwrap();
        zw.start_file("xl/styles.bin", opts).unwrap();
        zw.write_all(&styles_bin).unwrap();
        zw.start_file("xl/workbook.bin", opts).unwrap();
        zw.write_all(&workbook_bin).unwrap();
        zw.start_file("xl/worksheets/sheet1.bin", opts).unwrap();
        zw.write_all(&sheet1_bin).unwrap();
        zw.start_file("xl/worksheets/sheet2.bin", opts).unwrap();
        zw.write_all(&sheet2_bin).unwrap();
        zw.finish().unwrap().into_inner()
    }

    #[test]
    fn parses_valid_synthetic_xls_biff8_and_xlsb_biff12_with_leading_zeros_dates_and_utf8() {
        let now = chrono::Utc::now();
        let sys_id = uuid::Uuid::new_v4();
        let sys = ExternalSystem {
            id: sys_id,
            code: "JIREH_SPS".to_string(),
            name: "JIREH SPS".to_string(),
            description: None,
            is_default: true,
            is_active: true,
            mapped_columns_count: None,
            orders_count: None,
            detected_headers: None,
            created_at: now,
            updated_at: now,
        };
        let map = |src: &str, tgt: &str| SystemColumnMapping {
            id: uuid::Uuid::new_v4(),
            system_id: sys_id,
            source_column_name: src.to_string(),
            target_field_key: tgt.to_string(),
            is_required: matches!(
                tgt,
                "customer_code" | "customer_name" | "order_type" | "fecha_registro"
            ),
            created_at: now,
            updated_at: now,
        };
        let mappings = vec![
            map("Código", "customer_code"),
            map("Cliente", "customer_name"),
            map("Tipo Orden", "order_type"),
            map("Fecha Registro", "fecha_registro"),
            map("Observaciones", "origin_notes"),
            map("Telefono", "phone_primary"),
            map("Sector", "sector"),
        ];

        // 1) BIFF8 .xls (OLE2/CFB) válido sintético
        let xls_bytes = build_synthetic_xls_biff8();
        assert!(validate_excel_upload(Some("jireh_legacy.xls"), &xls_bytes).is_ok());
        assert!(validate_excel_upload(Some("malicioso.csv"), &xls_bytes).is_err());

        let (det_xls, xls_orders) =
            detect_and_parse_auto(&xls_bytes, &[(sys.clone(), mappings.clone())])
                .expect("BIFF8 .xls sintético debe detectarse y parsearse con calamine 0.40");
        assert_eq!(det_xls.code, "JIREH_SPS");
        assert_eq!(xls_orders.len(), 2);
        assert_eq!(xls_orders[0].customer_code, "000412");
        assert_eq!(xls_orders[0].customer_name, "Cliente BIFF8 Niño Ñandú");
        assert!(xls_orders[0]
            .fecha_registro
            .as_deref()
            .unwrap_or("")
            .starts_with("2025-12-09 12:00:00"));
        assert_eq!(xls_orders[0].origin_notes.as_deref(), Some("Área Norte — Revisión"));
        assert_eq!(xls_orders[0].phone_primary.as_deref(), Some("99112233"));
        assert_eq!(xls_orders[1].customer_code, "000413");
        assert!(xls_orders[1].origin_notes.is_none());

        // 2) BIFF12 .xlsb (ZIP binario) válido sintético multi-hoja
        let xlsb_bytes = build_synthetic_xlsb_biff12();
        assert!(validate_excel_upload(Some("jireh_binario.xlsb"), &xlsb_bytes).is_ok());
        let (det_xlsb, xlsb_orders) =
            detect_and_parse_auto(&xlsb_bytes, &[(sys, mappings)])
                .expect("BIFF12 .xlsb sintético debe detectarse y parsearse con calamine 0.40");
        assert_eq!(det_xlsb.code, "JIREH_SPS");
        assert_eq!(xlsb_orders.len(), 2);
        assert_eq!(xlsb_orders[0].customer_code, "009876");
        assert_eq!(xlsb_orders[0].customer_name, "María José Cañón");
        assert!(xlsb_orders[0]
            .fecha_registro
            .as_deref()
            .unwrap_or("")
            .starts_with("2025-12-09 12:00:00"));
        assert_eq!(xlsb_orders[0].sector.as_deref(), Some("Zona Céntrica — Sector 01"));
        assert_eq!(xlsb_orders[1].customer_code, "009877");
        assert!(xlsb_orders[1].sector.is_none());

        // 3) Truncamiento/corrupción de .xls y .xlsb falla de forma controlada sin panic
        let truncated_xls = &xls_bytes[..xls_bytes.len() / 2];
        assert!(open_first_worksheet_range(truncated_xls).is_err());
        let truncated_xlsb = &xlsb_bytes[..xlsb_bytes.len() / 2];
        assert!(open_first_worksheet_range(truncated_xlsb).is_err());
    }
}
