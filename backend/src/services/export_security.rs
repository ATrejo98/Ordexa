use axum::http::StatusCode;
use rust_xlsxwriter::{Format, Worksheet};
use std::borrow::Cow;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Prefijo interno para distinguir cancelaciones por desconexión del cliente de errores reales.
pub const EXCEL_CANCEL_ERR_PREFIX: &str = "ORDEXA_EXPORT_CANCELLED";

/// Guardia RAII que marca automáticamente la bandera de cancelación si la petición HTTP
/// asociada se interrumpe (cliente desconectado / timeout) antes de finalizar el renderizado.
pub struct ExportCancelGuard {
    flag: Arc<AtomicBool>,
    completed: bool,
}

impl ExportCancelGuard {
    pub fn new() -> (Self, Arc<AtomicBool>) {
        let flag = Arc::new(AtomicBool::new(false));
        (
            Self {
                flag: flag.clone(),
                completed: false,
            },
            flag,
        )
    }

    pub fn mark_completed(&mut self) {
        self.completed = true;
    }
}

impl Drop for ExportCancelGuard {
    fn drop(&mut self) {
        if !self.completed {
            self.flag.store(true, Ordering::Release);
        }
    }
}

/// Adquiere un permiso acotado del semáforo de exportación con tiempo de espera controlado,
/// rechazando explícitamente sobrecargas con HTTP 429 en lugar de saturar CPU, RAM o el pool PostgreSQL.
pub async fn acquire_export_permit(
    semaphore: &'static Arc<Semaphore>,
    max_wait: Duration,
    module_label: &str,
) -> Result<OwnedSemaphorePermit, (StatusCode, String)> {
    match tokio::time::timeout(max_wait, semaphore.clone().acquire_owned()).await {
        Ok(Ok(permit)) => Ok(permit),
        Ok(Err(_)) | Err(_) => Err((
            StatusCode::TOO_MANY_REQUESTS,
            format!(
                "Hay demasiadas exportaciones Excel de {module_label} en curso en este momento. Espera unos segundos e intenta de nuevo."
            ),
        )),
    }
}

/// Verifica de forma ligera si la tarea de exportación fue cancelada en hilo bloqueante.
#[inline]
pub fn check_export_not_cancelled(flag: &AtomicBool) -> Result<(), String> {
    if flag.load(Ordering::Acquire) {
        Err(format!("{EXCEL_CANCEL_ERR_PREFIX}: exportación cancelada por el cliente."))
    } else {
        Ok(())
    }
}

/// Verifica cancelación en fase async devolviendo error HTTP semántico.
#[inline]
pub fn check_export_not_cancelled_http(flag: &AtomicBool) -> Result<(), (StatusCode, String)> {
    if flag.load(Ordering::Acquire) {
        Err((
            StatusCode::REQUEST_TIMEOUT,
            "La exportación Excel fue cancelada antes de completarse.".to_string(),
        ))
    } else {
        Ok(())
    }
}

/// Normaliza el resultado de `tokio::task::spawn_blocking` para exportaciones Excel.
pub fn map_blocking_export_result(
    join_res: Result<Result<Vec<u8>, String>, tokio::task::JoinError>,
    failure_prefix: &str,
) -> Result<Vec<u8>, (StatusCode, String)> {
    match join_res {
        Ok(Ok(bytes)) => Ok(bytes),
        Ok(Err(err)) if err.starts_with(EXCEL_CANCEL_ERR_PREFIX) => Err((
            StatusCode::REQUEST_TIMEOUT,
            "La exportación Excel fue cancelada al interrumpirse la solicitud.".to_string(),
        )),
        Ok(Err(err)) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("{failure_prefix}: {err}"),
        )),
        Err(join_err) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Error interno al ejecutar hilo de exportación Excel: {join_err}"),
        )),
    }
}

/// Caracteres que Excel, LibreOffice Calc y Google Sheets pueden interpretar como inicio de fórmula
/// o comando DDE si aparecen al principio de una celda (incluso precedidos por caracteres de control
/// o espacios en blanco).
const FORMULA_LEADING_TRIGGERS: &[char] = &['=', '+', '@', '\t', '\r'];

/// Devuelve `true` si la cadena recortada representa exactamente un número decimal negativo
/// simple (por ejemplo `"-42"`, `"-12.50"`), sin operadores ni sintaxis de fórmula (`-1+1`, `-cmd|...`).
fn is_strict_negative_decimal(trimmed: &str) -> bool {
    let Some(rest) = trimmed.strip_prefix('-') else {
        return false;
    };
    if rest.is_empty() {
        return false;
    }
    let mut parts = rest.split('.');
    let Some(int_part) = parts.next() else {
        return false;
    };
    if int_part.is_empty() || !int_part.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    match parts.next() {
        None => true,
        Some(frac_part) => {
            !frac_part.is_empty()
                && frac_part.bytes().all(|b| b.is_ascii_digit())
                && parts.next().is_none()
        }
    }
}

/// Neutraliza una celda textual para exportación tabular (CSV / XLSX / TSV) evitando ejecución de
/// fórmulas (`=`, `+`, `-`, `@`, `\t`, `\r` y variantes con caracteres de control/espacios iniciales).
///
/// Conserva intactos:
/// - Valores en la base de datos (no muta almacenamiento).
/// - Números negativos puros (`-12.50`, `-42`).
/// - Identificadores con ceros a la izquierda (`00123`) y fechas ISO (`2026-12-01`).
pub fn sanitize_spreadsheet_cell<'a>(value: &'a str) -> Cow<'a, str> {
    if value.is_empty() {
        return Cow::Borrowed(value);
    }

    // Bloquear prefijos de control inmediatos (tabulación, retorno de carro, NUL o control C0)
    if let Some(first_char) = value.chars().next() {
        if first_char == '\t' || first_char == '\r' {
            return Cow::Owned(format!("'{}", value));
        }
        if first_char.is_control() && first_char != '\n' {
            return Cow::Owned(format!("'{}", value));
        }
    }

    let trimmed_start = value.trim_start_matches(|c: char| c.is_whitespace() || c.is_control());
    if let Some(first_meaningful) = trimmed_start.chars().next() {
        if FORMULA_LEADING_TRIGGERS.contains(&first_meaningful) {
            return Cow::Owned(format!("'{}", value));
        }
        if first_meaningful == '-' && !is_strict_negative_decimal(trimmed_start.trim_end()) {
            return Cow::Owned(format!("'{}", value));
        }
    }

    Cow::Borrowed(value)
}

/// Sanitiza contra inyección de fórmulas y aplica comillado RFC-4180 para escritura segura de celdas CSV.
#[cfg(test)]
pub fn escape_csv_cell(value: &str) -> String {
    let safe = sanitize_spreadsheet_cell(value);
    if safe.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe.into_owned()
    }
}

/// Sanitiza una celda de texto contra inyección de fórmulas y la escribe en una hoja XLSX.
pub fn write_safe_excel_text(
    sheet: &mut Worksheet,
    row: u32,
    col: u16,
    val: &str,
    fmt: &Format,
) -> Result<(), String> {
    let safe = sanitize_spreadsheet_cell(val);
    sheet
        .write_string_with_format(row, col, safe.as_ref(), fmt)
        .map_err(|e| format!("excel write_string: {e}"))?;
    Ok(())
}

/// Sanitiza una fila completa de celdas antes de serializar un reporte tabular.
#[cfg(test)]
pub fn sanitize_export_row<'a, I, S>(cells: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str> + 'a,
{
    cells
        .into_iter()
        .map(|cell| sanitize_spreadsheet_cell(cell.as_ref()).into_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutralizes_formula_injection_triggers_and_whitespace_evasions() {
        assert_eq!(sanitize_spreadsheet_cell("=CMD|' /C calc'!A0"), "'=CMD|' /C calc'!A0");
        assert_eq!(sanitize_spreadsheet_cell("+SUM(A1:A5)"), "'+SUM(A1:A5)");
        assert_eq!(sanitize_spreadsheet_cell("-1+1"), "'-1+1");
        assert_eq!(sanitize_spreadsheet_cell("-cmd|' /C calc'!A0"), "'-cmd|' /C calc'!A0");
        assert_eq!(sanitize_spreadsheet_cell("@SUM(1,2)"), "'@SUM(1,2)");
        assert_eq!(sanitize_spreadsheet_cell("\t=1+1"), "'\t=1+1");
        assert_eq!(sanitize_spreadsheet_cell("\r+1"), "'\r+1");
        assert_eq!(sanitize_spreadsheet_cell("   =HYPERLINK(\"http://evil\")"), "'   =HYPERLINK(\"http://evil\")");
        assert_eq!(sanitize_spreadsheet_cell("\u{00A0}=1+1"), "'\u{00A0}=1+1");
        assert_eq!(sanitize_spreadsheet_cell("\n=2+2"), "'\n=2+2");
        assert_eq!(sanitize_spreadsheet_cell("\0=1+1"), "'\0=1+1");
        // Números telefónicos con + inicial también se neutralizan porque Calc/Excel interpretan '+' inicial
        assert_eq!(sanitize_spreadsheet_cell("+504 9988-7766"), "'+504 9988-7766");
    }

    #[test]
    fn preserves_legitimate_ids_leading_zeros_dates_and_negative_numbers() {
        assert_eq!(sanitize_spreadsheet_cell("00123"), "00123");
        assert_eq!(sanitize_spreadsheet_cell("0000456789"), "0000456789");
        assert_eq!(sanitize_spreadsheet_cell("2026-12-01"), "2026-12-01");
        assert_eq!(sanitize_spreadsheet_cell("2026-12-01T14:30:00Z"), "2026-12-01T14:30:00Z");
        assert_eq!(sanitize_spreadsheet_cell("-12.50"), "-12.50");
        assert_eq!(sanitize_spreadsheet_cell("-42"), "-42");
        assert_eq!(sanitize_spreadsheet_cell("  -0.75 "), "  -0.75 ");
        assert_eq!(sanitize_spreadsheet_cell("Juan Pérez"), "Juan Pérez");
        assert_eq!(sanitize_spreadsheet_cell(""), "");
    }

    #[test]
    fn escapes_csv_cells_safely_with_rfc4180() {
        assert_eq!(escape_csv_cell("=1+1,2"), "\"'=1+1,2\"");
        assert_eq!(escape_csv_cell("Hola \"Mundo\""), "\"Hola \"\"Mundo\"\"\"");
        assert_eq!(escape_csv_cell("00123"), "00123");
        assert_eq!(escape_csv_cell("-25.5"), "-25.5");
        assert_eq!(
            sanitize_export_row(["00123", "=SUM(A1)", "-9.5", "SPS"]),
            vec!["00123", "'=SUM(A1)", "-9.5", "SPS"]
        );
    }
}
