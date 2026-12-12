use axum::{
    body::{to_bytes, Body},
    http::{header, Request, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use tracing::{error, warn};
use uuid::Uuid;

const ERROR_BODY_INSPECT_LIMIT: usize = 64 * 1024;

pub fn new_correlation_id() -> String {
    let hex = Uuid::new_v4().simple().to_string();
    hex[..12].to_string()
}

pub fn internal_err(context: &str, err: impl std::fmt::Debug) -> (StatusCode, String) {
    let cid = new_correlation_id();
    error!(
        correlation_id = %cid,
        context = %context,
        error = ?err,
        "Error interno del servidor"
    );
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        format!("Error interno al procesar la solicitud (Ref: {}).", cid),
    )
}

pub fn internal_msg(
    context: &str,
    user_msg: &str,
    err: impl std::fmt::Debug,
) -> (StatusCode, String) {
    let cid = new_correlation_id();
    error!(
        correlation_id = %cid,
        context = %context,
        error = ?err,
        "Error interno del servidor"
    );
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        format!("{} (Ref: {}).", user_msg, cid),
    )
}

pub fn bad_request_err(
    context: &str,
    user_msg: &str,
    err: impl std::fmt::Debug,
) -> (StatusCode, String) {
    let cid = new_correlation_id();
    warn!(
        correlation_id = %cid,
        context = %context,
        error = ?err,
        "Solicitud rechazada por formato o validación"
    );
    (
        StatusCode::BAD_REQUEST,
        format!("{} (Ref: {}).", user_msg, cid),
    )
}

pub fn db_err(context: &str, err: sqlx::Error) -> (StatusCode, String) {
    let cid = new_correlation_id();
    error!(
        correlation_id = %cid,
        context = %context,
        error = ?err,
        "Fallo en operación de base de datos"
    );
    classify_sqlx_error(&cid, None, err)
}

pub fn db_err_with_conflict(
    context: &str,
    unique_msg: &str,
    err: sqlx::Error,
) -> (StatusCode, String) {
    let cid = new_correlation_id();
    error!(
        correlation_id = %cid,
        context = %context,
        error = ?err,
        "Fallo en operación de base de datos"
    );
    classify_sqlx_error(&cid, Some(unique_msg), err)
}

fn classify_sqlx_error(
    cid: &str,
    unique_msg: Option<&str>,
    err: sqlx::Error,
) -> (StatusCode, String) {
    match err {
        sqlx::Error::RowNotFound => (
            StatusCode::NOT_FOUND,
            "El recurso solicitado no existe o ya no está disponible.".to_string(),
        ),
        sqlx::Error::PoolTimedOut => (
            StatusCode::SERVICE_UNAVAILABLE,
            format!(
                "El servicio de base de datos está ocupado temporalmente. Intenta nuevamente (Ref: {}).",
                cid
            ),
        ),
        sqlx::Error::Database(db_err) => match db_err.code().as_deref() {
            Some("23505") => (
                StatusCode::CONFLICT,
                unique_msg
                    .map(|m| m.to_string())
                    .unwrap_or_else(|| {
                        format!("Ya existe un registro con esos datos clave (Ref: {}).", cid)
                    }),
            ),
            Some("23503") => (
                StatusCode::CONFLICT,
                format!(
                    "No se puede completar la operación porque existen registros vinculados activos (Ref: {}).",
                    cid
                ),
            ),
            Some("23502" | "23514" | "22P02" | "22001" | "22003" | "22007" | "22008") => (
                StatusCode::BAD_REQUEST,
                format!(
                    "Los datos enviados no cumplen el formato o las restricciones válidas (Ref: {}).",
                    cid
                ),
            ),
            Some("40001" | "40P01") => (
                StatusCode::CONFLICT,
                format!(
                    "Conflicto de concurrencia al procesar la solicitud. Intenta nuevamente (Ref: {}).",
                    cid
                ),
            ),
            Some("57014") => (
                StatusCode::GATEWAY_TIMEOUT,
                format!(
                    "La consulta superó el tiempo límite permitido (Ref: {}).",
                    cid
                ),
            ),
            _ => (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!(
                    "Error interno al procesar la operación en base de datos (Ref: {}).",
                    cid
                ),
            ),
        },
        _ => (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!(
                "Error interno al procesar la operación en base de datos (Ref: {}).",
                cid
            ),
        ),
    }
}

pub fn db_err_resp(context: &str, err: sqlx::Error) -> Response {
    db_err(context, err).into_response()
}

fn contains_internal_leak(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    const MARKERS: &[&str] = &[
        "error returned from database",
        "sqlx::",
        "sqlstate",
        "relation \"",
        "column \"",
        "duplicate key value violates",
        "violates foreign key constraint",
        "violates unique constraint",
        "violates check constraint",
        "violates not-null constraint",
        "syntax error at or near",
        "postgres://",
        "postgresql://",
        "failed to deserialize the json body",
        "failed to deserialize the query",
        "failed to deserialize the path",
        "json deserialize error",
        "failed to parse ",
        "missing a required field",
        "expected value at line",
        "eof while parsing",
        "trailing comma",
        "invalid type:",
        "missing request header",
        "invalid input syntax for type",
        "permission denied for table",
        "pg_catalog",
        "panicked at",
        "calamine",
        "multipart error",
        "c:\\",
        "\\src\\",
        "/src/",
        "/home/",
        "argon2",
    ];
    MARKERS.iter().any(|m| lower.contains(m))
}

/// Defensa en profundidad global (AUD-SEC-13):
/// Intercepta respuestas HTTP de error (`4xx`/`5xx`) para impedir la filtración accidental
/// de trazas SQLx, estructura de tablas/columnas, rutas del sistema o errores de deserialización
/// de Axum hacia clientes externos.
pub async fn sanitize_error_responses_middleware(
    request: Request<Body>,
    next: Next,
) -> Response {
    let response = next.run(request).await;
    let status = response.status();
    if !status.is_client_error() && !status.is_server_error() {
        return response;
    }

    let (mut parts, body) = response.into_parts();
    let bytes = match to_bytes(body, ERROR_BODY_INSPECT_LIMIT).await {
        Ok(b) => b,
        Err(_) => {
            let cid = new_correlation_id();
            error!(correlation_id = %cid, status = %status, "No se pudo inspeccionar cuerpo de error saliente");
            parts.headers.remove(header::CONTENT_LENGTH);
            return Response::from_parts(
                parts,
                Body::from(format!("Error procesando la solicitud (Ref: {}).", cid)),
            );
        }
    };

    let body_text = String::from_utf8_lossy(&bytes);
    let needs_scrub = contains_internal_leak(&body_text)
        || (status == StatusCode::INTERNAL_SERVER_ERROR && !body_text.contains("(Ref:"));

    if !needs_scrub {
        return Response::from_parts(parts, Body::from(bytes));
    }

    let cid = new_correlation_id();
    error!(
        correlation_id = %cid,
        status = %status,
        raw_error = %body_text.chars().take(1024).collect::<String>(),
        "Detalle técnico redactado en respuesta HTTP"
    );

    let safe_msg = match status {
        StatusCode::BAD_REQUEST => format!(
            "La solicitud contiene parámetros o formato inválido (Ref: {}).",
            cid
        ),
        StatusCode::UNPROCESSABLE_ENTITY => format!(
            "Los datos enviados no cumplen la estructura esperada (Ref: {}).",
            cid
        ),
        StatusCode::CONFLICT => format!(
            "Conflicto de estado o unicidad al procesar la solicitud (Ref: {}).",
            cid
        ),
        StatusCode::TOO_MANY_REQUESTS => format!(
            "Demasiadas solicitudes consecutivas. Intenta más tarde (Ref: {}).",
            cid
        ),
        StatusCode::SERVICE_UNAVAILABLE => {
            "Servicio temporalmente no disponible.".to_string()
        }
        _ => format!("Error interno al procesar la solicitud (Ref: {}).", cid),
    };

    parts.headers.remove(header::CONTENT_LENGTH);
    parts.headers.insert(
        header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    Response::from_parts(parts, Body::from(safe_msg))
}
