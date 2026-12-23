use crate::auth::{
    create_user_session, derive_csrf_token, hash_password, resolve_client_ip,
    validate_password_policy, LoginRateLimiter, CSRF_COOKIE_NAME, SESSION_COOKIE_NAME,
};
use crate::config::Config;
use crate::db::{create_pool, run_migrations};
use crate::routes::create_router_with_config;
use crate::{build_cors_layer, security_headers_middleware};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use chrono::Utc;
use serde_json::{json, Value};
use sqlx::PgPool;
use std::collections::HashMap;
use std::io::{Cursor, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use uuid::Uuid;

fn alpha_tag() -> String {
    let b = Uuid::new_v4().as_bytes()[..5].to_vec();
    let mut s = String::with_capacity(10);
    for byte in b {
        s.push(((byte >> 4) + b'A') as char);
        s.push(((byte & 0x0f) + b'A') as char);
    }
    s
}

async fn connect_test_pool() -> PgPool {
    dotenvy::dotenv().ok();
    let url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL o DATABASE_URL debe estar definida para pruebas de integración");
    let pool = create_pool(&url).await.expect("Conexión a PostgreSQL");
    run_migrations(&pool).await.expect("Migraciones al día");
    pool
}

async fn spawn_test_server_opt(pool: Option<Arc<PgPool>>, config: Config) -> SocketAddr {
    let cors = build_cors_layer(&config.cors_allowed_origins);
    let app = create_router_with_config(pool, config)
        .layer(axum::middleware::from_fn(crate::errors::sanitize_error_responses_middleware))
        .layer(axum::middleware::from_fn(security_headers_middleware))
        .layer(cors);
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("Bind puerto efímero de prueba");
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .ok();
    });
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    addr
}

async fn spawn_test_server(pool: PgPool, config: Config) -> SocketAddr {
    spawn_test_server_opt(Some(Arc::new(pool)), config).await
}

fn decode_chunked(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < raw.len() {
        let Some(rel_end) = raw[pos..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let size_line = String::from_utf8_lossy(&raw[pos..pos + rel_end]);
        let hex_part = size_line.split(';').next().unwrap_or("").trim();
        let Ok(chunk_len) = usize::from_str_radix(hex_part, 16) else {
            break;
        };
        pos += rel_end + 2;
        if chunk_len == 0 {
            break;
        }
        let end = (pos + chunk_len).min(raw.len());
        out.extend_from_slice(&raw[pos..end]);
        pos = (end + 2).min(raw.len());
    }
    out
}

struct RawHttpResponse {
    status: StatusCode,
    headers: HashMap<String, String>,
    set_cookies: Vec<String>,
    body: String,
}

fn extract_cookie_from_set_cookies(set_cookies: &[String], name: &str) -> Option<String> {
    let prefix = format!("{}=", name);
    for sc in set_cookies {
        let first_seg = sc.split(';').next().unwrap_or("").trim();
        if let Some(val) = first_seg.strip_prefix(&prefix) {
            return Some(val.to_string());
        }
    }
    None
}

fn extract_set_cookie_line<'a>(set_cookies: &'a [String], name: &str) -> Option<&'a str> {
    let prefix = format!("{}=", name);
    set_cookies
        .iter()
        .map(String::as_str)
        .find(|sc| sc.trim_start().starts_with(&prefix))
}

fn assert_cookie_login_response(resp: &RawHttpResponse, ctx: &str) -> Result<String, String> {
    let json_val: Value = serde_json::from_str(&resp.body)
        .map_err(|e| format!("{}: JSON inválido: {}", ctx, e))?;
    if json_val
        .as_object()
        .map(|obj| obj.contains_key("token"))
        .unwrap_or(false)
    {
        return Err(format!("{}: JSON no debe exponer token en el cuerpo", ctx));
    }
    let session_tok = extract_cookie_from_set_cookies(&resp.set_cookies, SESSION_COOKIE_NAME)
        .ok_or_else(|| format!("{}: falta cookie {}", ctx, SESSION_COOKIE_NAME))?;
    let csrf_tok = extract_cookie_from_set_cookies(&resp.set_cookies, CSRF_COOKIE_NAME)
        .ok_or_else(|| format!("{}: falta cookie {}", ctx, CSRF_COOKIE_NAME))?;
    if csrf_tok != derive_csrf_token(&session_tok) {
        return Err(format!("{}: cookie CSRF inconsistente con sesión", ctx));
    }
    let sess_line = extract_set_cookie_line(&resp.set_cookies, SESSION_COOKIE_NAME)
        .ok_or_else(|| format!("{}: falta cabecera Set-Cookie sesión", ctx))?;
    if !sess_line.contains("HttpOnly") || !sess_line.contains("SameSite=Lax") {
        return Err(format!("{}: cookie sesión sin atributos seguros: {}", ctx, sess_line));
    }
    Ok(session_tok)
}

async fn http_req_raw(
    addr: SocketAddr,
    method: &str,
    path: &str,
    token: Option<&str>,
    extra_headers: &[(&str, &str)],
    body: Option<&[u8]>,
) -> RawHttpResponse {
    let mut stream = TcpStream::connect(addr)
        .await
        .expect("Conexión TCP al servidor de prueba");
    let body_bytes = body.unwrap_or(&[]);
    let mut req = format!(
        "{} {} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\nContent-Length: {}\r\n",
        method,
        path,
        addr.port(),
        body_bytes.len()
    );
    if let Some(tok) = token {
        let has_custom_cookie = extra_headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("cookie"));
        let has_custom_csrf = extra_headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("x-csrf-token"));
        if !has_custom_cookie {
            let csrf = derive_csrf_token(tok);
            req.push_str(&format!(
                "Cookie: {}={}; {}={}\r\n",
                SESSION_COOKIE_NAME, tok, CSRF_COOKIE_NAME, csrf
            ));
        }
        let is_mutating = !matches!(method, "GET" | "HEAD" | "OPTIONS");
        if is_mutating && !has_custom_csrf {
            req.push_str(&format!("X-CSRF-Token: {}\r\n", derive_csrf_token(tok)));
        }
    }
    let mut has_ct = false;
    for (k, v) in extra_headers {
        if k.eq_ignore_ascii_case("content-type") {
            has_ct = true;
        }
        req.push_str(&format!("{}: {}\r\n", k, v));
    }
    if body.is_some() && !has_ct {
        req.push_str("Content-Type: application/json\r\n");
    }
    req.push_str("\r\n");

    let (mut rh, mut wh) = stream.split();
    wh.write_all(req.as_bytes())
        .await
        .expect("Error escribiendo cabeceras HTTP de prueba");
    let _ = wh.flush().await;

    let mut raw = Vec::new();
    let mut body_pos: usize = 0;
    let mut write_done = body_bytes.is_empty();
    let mut buf = [0u8; 8192];

    loop {
        if write_done {
            match rh.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => raw.extend_from_slice(&buf[..n]),
                Err(e)
                    if !raw.is_empty()
                        && matches!(
                            e.kind(),
                            std::io::ErrorKind::ConnectionAborted
                                | std::io::ErrorKind::ConnectionReset
                                | std::io::ErrorKind::BrokenPipe
                        ) =>
                {
                    break;
                }
                Err(e) => panic!("Error leyendo respuesta HTTP de prueba: {}", e),
            }
        } else {
            let next_end = (body_pos + 8192).min(body_bytes.len());
            tokio::select! {
                biased;
                r_res = rh.read(&mut buf) => {
                    match r_res {
                        Ok(0) => break,
                        Ok(n) => {
                            raw.extend_from_slice(&buf[..n]);
                            // Si el servidor ya comenzó a responder (ej. 413), detener envío de cuerpo restante
                            write_done = true;
                        }
                        Err(e)
                            if !raw.is_empty()
                                && matches!(
                                    e.kind(),
                                    std::io::ErrorKind::ConnectionAborted
                                        | std::io::ErrorKind::ConnectionReset
                                        | std::io::ErrorKind::BrokenPipe
                                ) =>
                        {
                            break;
                        }
                        Err(e) => panic!("Error leyendo respuesta HTTP de prueba: {}", e),
                    }
                }
                w_res = async {
                    if body_pos > 0 && body_bytes.len() > 262_144 {
                        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                    }
                    wh.write_all(&body_bytes[body_pos..next_end]).await
                } => {
                    match w_res {
                        Ok(()) => {
                            let _ = wh.flush().await;
                            body_pos = next_end;
                            if body_pos >= body_bytes.len() {
                                write_done = true;
                            }
                        }
                        Err(e)
                            if matches!(
                                e.kind(),
                                std::io::ErrorKind::ConnectionAborted
                                    | std::io::ErrorKind::ConnectionReset
                                    | std::io::ErrorKind::BrokenPipe
                            ) =>
                        {
                            write_done = true;
                        }
                        Err(e) => panic!("Error escribiendo cuerpo HTTP de prueba: {}", e),
                    }
                }
            }
        }
    }

    let hdr_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .unwrap_or_else(|| {
            panic!(
                "Respuesta HTTP válida con cabecera (bytes={}: {:?})",
                raw.len(),
                String::from_utf8_lossy(&raw[..raw.len().min(200)])
            )
        });
    let hdr_str = String::from_utf8_lossy(&raw[..hdr_end]);
    let mut lines = hdr_str.lines();
    let status_line = lines.next().unwrap_or("HTTP/1.1 500");
    let code_u16: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(500);
    let status = StatusCode::from_u16(code_u16).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);

    let mut headers_map = HashMap::new();
    let mut set_cookies = Vec::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key_low = k.trim().to_ascii_lowercase();
            let val_trim = v.trim().to_string();
            if key_low == "set-cookie" {
                set_cookies.push(val_trim.clone());
            }
            headers_map.insert(key_low, val_trim);
        }
    }

    let raw_body = &raw[hdr_end + 4..];
    let decoded_body = if headers_map
        .get("transfer-encoding")
        .map(|v| v.to_ascii_lowercase().contains("chunked"))
        .unwrap_or(false)
    {
        decode_chunked(raw_body)
    } else {
        raw_body.to_vec()
    };

    RawHttpResponse {
        status,
        headers: headers_map,
        set_cookies,
        body: String::from_utf8_lossy(&decoded_body).to_string(),
    }
}

async fn http_req(
    addr: SocketAddr,
    method: &str,
    path: &str,
    token: Option<&str>,
    extra_headers: &[(&str, &str)],
    body: Option<&[u8]>,
) -> (StatusCode, HashMap<String, String>, String) {
    let resp = http_req_raw(addr, method, path, token, extra_headers, body).await;
    (resp.status, resp.headers, resp.body)
}

fn build_minimal_xlsx(rows: &[Vec<&str>]) -> Vec<u8> {
    let buf = Vec::new();
    let mut zw = zip::ZipWriter::new(Cursor::new(buf));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    zw.start_file("[Content_Types].xml", opts).unwrap();
    zw.write_all(
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>"#,
    )
    .unwrap();

    zw.start_file("_rels/.rels", opts).unwrap();
    zw.write_all(
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#,
    )
    .unwrap();

    zw.start_file("xl/workbook.xml", opts).unwrap();
    zw.write_all(
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#,
    )
    .unwrap();

    zw.start_file("xl/_rels/workbook.xml.rels", opts).unwrap();
    zw.write_all(
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"#,
    )
    .unwrap();

    let mut sheet = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
    );
    for (r_idx, row) in rows.iter().enumerate() {
        sheet.push_str(&format!("<row r=\"{}\">", r_idx + 1));
        for (c_idx, val) in row.iter().enumerate() {
            let col_letter = (b'A' + (c_idx as u8)) as char;
            let escaped = val
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            sheet.push_str(&format!(
                "<c r=\"{}{}\" t=\"inlineStr\"><is><t>{}</t></is></c>",
                col_letter,
                r_idx + 1,
                escaped
            ));
        }
        sheet.push_str("</row>");
    }
    sheet.push_str("</sheetData></worksheet>");

    zw.start_file("xl/worksheets/sheet1.xml", opts).unwrap();
    zw.write_all(sheet.as_bytes()).unwrap();
    zw.finish().unwrap().into_inner()
}

fn build_multipart_excel(field_name: &str, filename: &str, bytes: &[u8], sys_code: Option<&str>) -> (String, Vec<u8>) {
    let boundary = format!("----JantrarTestBoundary{}", alpha_tag());
    let mut body = Vec::new();
    if let Some(sc) = sys_code {
        body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
        body.extend_from_slice(b"Content-Disposition: form-data; name=\"system_code\"\r\n\r\n");
        body.extend_from_slice(sc.as_bytes());
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: application/vnd.openxmlformats-officedocument.spreadsheetml.sheet\r\n\r\n",
            field_name, filename
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{}--\r\n", boundary).as_bytes());
    (format!("multipart/form-data; boundary={}", boundary), body)
}

#[derive(Default)]
struct CleanupTracker {
    user_ids: Vec<Uuid>,
    usernames: Vec<String>,
    role_ids: Vec<Uuid>,
    base_ids: Vec<Uuid>,
    system_ids: Vec<Uuid>,
    system_codes: Vec<String>,
    sector_ids: Vec<Uuid>,
    tech_ids: Vec<Uuid>,
    contractor_ids: Vec<Uuid>,
    wo_ids: Vec<Uuid>,
    cust_prefix: String,
    colonia_names: Vec<String>,
    branch_names: Vec<String>,
    file_prefix: String,
}

impl CleanupTracker {
    async fn cleanup(&self, pool: &PgPool) {
        if !self.cust_prefix.is_empty() {
            let pat = format!("{}%", self.cust_prefix);
            let _ = sqlx::query("DELETE FROM outside_ense_requests WHERE work_order_id IN (SELECT id FROM work_orders WHERE customer_code LIKE $1)").bind(&pat).execute(pool).await;
            let _ = sqlx::query("DELETE FROM technician_route_history WHERE work_order_id IN (SELECT id FROM work_orders WHERE customer_code LIKE $1)").bind(&pat).execute(pool).await;
            let _ = sqlx::query("DELETE FROM work_order_logs WHERE work_order_id IN (SELECT id FROM work_orders WHERE customer_code LIKE $1)").bind(&pat).execute(pool).await;
            let _ = sqlx::query("DELETE FROM work_orders WHERE customer_code LIKE $1").bind(&pat).execute(pool).await;
        }
        if !self.wo_ids.is_empty() {
            let _ = sqlx::query("DELETE FROM outside_ense_requests WHERE work_order_id = ANY($1)").bind(&self.wo_ids).execute(pool).await;
            let _ = sqlx::query("DELETE FROM technician_route_history WHERE work_order_id = ANY($1)").bind(&self.wo_ids).execute(pool).await;
            let _ = sqlx::query("DELETE FROM work_order_logs WHERE work_order_id = ANY($1)").bind(&self.wo_ids).execute(pool).await;
            let _ = sqlx::query("DELETE FROM work_orders WHERE id = ANY($1)").bind(&self.wo_ids).execute(pool).await;
        }
        if !self.file_prefix.is_empty() {
            let _ = sqlx::query("DELETE FROM import_batches WHERE file_name LIKE $1").bind(format!("{}%", self.file_prefix)).execute(pool).await;
        }
        if !self.colonia_names.is_empty() {
            let _ = sqlx::query("DELETE FROM jireh_colonia_sectors WHERE colonia_name = ANY($1)").bind(&self.colonia_names).execute(pool).await;
            let _ = sqlx::query("DELETE FROM colonia_locations WHERE colonia_name = ANY($1)").bind(&self.colonia_names).execute(pool).await;
        }
        if !self.sector_ids.is_empty() {
            let _ = sqlx::query("DELETE FROM jireh_colonia_sectors WHERE sector_id = ANY($1)").bind(&self.sector_ids).execute(pool).await;
            let _ = sqlx::query("DELETE FROM sectors WHERE id = ANY($1)").bind(&self.sector_ids).execute(pool).await;
        }
        if !self.tech_ids.is_empty() {
            let _ = sqlx::query("DELETE FROM jireh_technician_mappings WHERE technician_id = ANY($1)").bind(&self.tech_ids).execute(pool).await;
            let _ = sqlx::query("DELETE FROM technician_route_history WHERE technician_id = ANY($1)").bind(&self.tech_ids).execute(pool).await;
            let _ = sqlx::query("DELETE FROM technician_daily_assignments WHERE technician_id = ANY($1)").bind(&self.tech_ids).execute(pool).await;
            let _ = sqlx::query("DELETE FROM technicians WHERE id = ANY($1)").bind(&self.tech_ids).execute(pool).await;
        }
        if !self.contractor_ids.is_empty() {
            let _ = sqlx::query("DELETE FROM contractor_category_limits WHERE contractor_id = ANY($1)").bind(&self.contractor_ids).execute(pool).await;
            let _ = sqlx::query("DELETE FROM contractor_quota_groups WHERE contractor_id = ANY($1)").bind(&self.contractor_ids).execute(pool).await;
            let _ = sqlx::query("DELETE FROM contractors WHERE id = ANY($1)").bind(&self.contractor_ids).execute(pool).await;
        }
        if !self.branch_names.is_empty() {
            let _ = sqlx::query("DELETE FROM jireh_base_mappings WHERE jireh_branch_name = ANY($1)").bind(&self.branch_names).execute(pool).await;
        }
        if !self.base_ids.is_empty() {
            let _ = sqlx::query("DELETE FROM jireh_base_mappings WHERE base_id = ANY($1)").bind(&self.base_ids).execute(pool).await;
        }
        if !self.system_codes.is_empty() {
            let _ = sqlx::query("DELETE FROM external_status_mappings WHERE source_system = ANY($1)").bind(&self.system_codes).execute(pool).await;
            let _ = sqlx::query("DELETE FROM import_batches WHERE source_system = ANY($1)").bind(&self.system_codes).execute(pool).await;
        }
        if !self.system_ids.is_empty() {
            let _ = sqlx::query("DELETE FROM system_column_mappings WHERE system_id = ANY($1)").bind(&self.system_ids).execute(pool).await;
            let _ = sqlx::query("DELETE FROM user_systems WHERE system_id = ANY($1)").bind(&self.system_ids).execute(pool).await;
            let _ = sqlx::query("DELETE FROM external_systems WHERE id = ANY($1)").bind(&self.system_ids).execute(pool).await;
        }
        if !self.user_ids.is_empty() {
            let _ = sqlx::query("DELETE FROM user_sessions WHERE user_id = ANY($1)").bind(&self.user_ids).execute(pool).await;
            let _ = sqlx::query("DELETE FROM user_bases WHERE user_id = ANY($1)").bind(&self.user_ids).execute(pool).await;
            let _ = sqlx::query("DELETE FROM user_systems WHERE user_id = ANY($1)").bind(&self.user_ids).execute(pool).await;
            let _ = sqlx::query("DELETE FROM system_activity_logs WHERE user_id = ANY($1)").bind(&self.user_ids).execute(pool).await;
            let _ = sqlx::query("DELETE FROM users WHERE id = ANY($1)").bind(&self.user_ids).execute(pool).await;
        }
        if !self.usernames.is_empty() {
            let _ = sqlx::query("DELETE FROM system_activity_logs WHERE actor_username = ANY($1)").bind(&self.usernames).execute(pool).await;
        }
        if !self.role_ids.is_empty() {
            let _ = sqlx::query("DELETE FROM roles WHERE id = ANY($1)").bind(&self.role_ids).execute(pool).await;
        }
        if !self.base_ids.is_empty() {
            let _ = sqlx::query("DELETE FROM bases WHERE id = ANY($1)").bind(&self.base_ids).execute(pool).await;
        }
    }
}

#[test]
fn validates_password_policy_nist_owasp_and_proxy_ip_trust() {
    // Mínimo 8 caracteres sin recorte de espacios
    assert!(validate_password_policy("corta12", None).is_err());
    assert!(validate_password_policy("        ", None).is_err());
    assert!(validate_password_policy("aaaaaaaa", None).is_err());
    assert!(validate_password_policy("12345678", None).is_err());
    assert!(validate_password_policy("password", None).is_err());
    assert!(validate_password_policy("qwerty12", None).is_err());
    assert!(validate_password_policy("MiClaveJTREJO2026!", Some("JTREJO")).is_err());

    // Acepta contraseñas de >= 8 caracteres, espacios y frases Unicode >= 64 caracteres
    assert!(validate_password_policy("Segura#8", Some("OTROUSER")).is_ok());
    assert!(validate_password_policy("  Frase segura con espacios ñáéíóú!  ", None).is_ok());
    let long_phrase = "Esta es una frase de contraseña muy larga y segura de más de sesenta y cuatro caracteres ñáéíóú 2026!";
    assert!(long_phrase.chars().count() >= 64);
    assert!(validate_password_policy(long_phrase, Some("JTREJO")).is_ok());

    // Validación de límite de longitud excesiva (sin truncado silencioso)
    let too_long = "A".repeat(129);
    assert!(validate_password_policy(&too_long, None).is_err());

    // Proxy IP: por defecto ignora X-Forwarded-For falso
    let mut cfg = Config::from_env();
    cfg.trust_proxy_headers = false;
    cfg.trusted_proxy_ips = vec![];
    let mut hdrs = HeaderMap::new();
    hdrs.insert(
        HeaderName::from_static("x-forwarded-for"),
        HeaderValue::from_static("8.8.8.8"),
    );
    let peer_ip = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 50));
    let peer = Some(peer_ip);
    assert_eq!(resolve_client_ip(&hdrs, peer, &cfg), peer_ip);

    // Proxy confiable habilitado: acepta X-Forwarded-For solo cuando peer está en la lista confiable
    cfg.trust_proxy_headers = true;
    cfg.trusted_proxy_ips = vec![IpAddr::V4(Ipv4Addr::new(10, 0, 0, 10))];
    assert_eq!(resolve_client_ip(&hdrs, peer, &cfg), peer_ip);
    let trusted_peer = Some(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 10)));
    assert_eq!(
        resolve_client_ip(&hdrs, trusted_peer, &cfg),
        IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8))
    );

    // Limitador de fuerza bruta: umbral por cuenta vs NAT compartido, memoria acotada, bloqueo temporal
    let limiter = LoginRateLimiter::new();
    let nat_ip = IpAddr::V4(Ipv4Addr::new(190, 5, 10, 1));
    for _ in 0..5 {
        assert!(limiter.check_allowed(nat_ip, "CUENTA_UNO").is_ok());
        limiter.record_failure(nat_ip, "CUENTA_UNO");
    }
    let blocked = limiter.check_allowed(nat_ip, "CUENTA_UNO");
    assert!(blocked.is_err());
    assert!(blocked.unwrap_err() <= 900);
    // Otra cuenta desde la misma IP NAT corporativa sigue permitida
    assert!(limiter.check_allowed(nat_ip, "COLEGA_MISMO_NAT").is_ok());
}

#[tokio::test]
async fn db_0050_blocks_unnormalized_wo_identity_bypass() {
    let pool = connect_test_pool().await;
    let mut tracker = CleanupTracker {
        cust_prefix: format!("UNIT0050_{}_", alpha_tag()),
        ..Default::default()
    };

    let outcome: Result<(), String> = async {
        // Verificar que los 3 CHECK constraints existen tras 0050
        let chk_cnt: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM pg_constraint WHERE conrelid = 'work_orders'::regclass AND conname IN ('chk_work_orders_source_system_normalized', 'chk_work_orders_customer_code_normalized', 'chk_work_orders_sequential_normalized')",
        )
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        if chk_cnt != 3 {
            return Err(format!("Se esperaban 3 CHECK constraints de normalización, encontrados: {}", chk_cnt));
        }

        let clean_code = format!("{}OK", tracker.cust_prefix);
        // 1. Espacios en customer_code rechazados por BD
        let r1 = sqlx::query("INSERT INTO work_orders (customer_code, sequential, order_type, source_system) VALUES ($1, '000000001', 'INSTALACION', 'JIREH_SPS')")
            .bind(format!(" {} ", clean_code))
            .execute(&pool)
            .await;
        if r1.is_ok() {
            return Err("BD permitió customer_code con espacios sin recortar".to_string());
        }

        // 2. sequential vacío o solo espacios rechazado por BD
        let r2 = sqlx::query("INSERT INTO work_orders (customer_code, sequential, order_type, source_system) VALUES ($1, '   ', 'INSTALACION', 'JIREH_SPS')")
            .bind(&clean_code)
            .execute(&pool)
            .await;
        if r2.is_ok() {
            return Err("BD permitió sequential compuesto solo por espacios".to_string());
        }

        // 3. source_system en minúsculas o vacío rechazado por BD
        let r3 = sqlx::query("INSERT INTO work_orders (customer_code, sequential, order_type, source_system) VALUES ($1, '000000001', 'INSTALACION', 'isp')")
            .bind(&clean_code)
            .execute(&pool)
            .await;
        if r3.is_ok() {
            return Err("BD permitió source_system en minúsculas inconsistente".to_string());
        }

        // 4. Fila válida normalizada sí se inserta limpiamente
        let id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO work_orders (customer_code, sequential, order_type, source_system) VALUES ($1, '000000001', 'INSTALACION', 'ISP') RETURNING id",
        )
        .bind(&clean_code)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.wo_ids.push(id);

        Ok(())
    }
    .await;

    tracker.cleanup(&pool).await;
    if let Err(e) = outcome {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn oleada2_auth_session_revocation_must_change_password_bruteforce_and_role_cap() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let mut cfg = Config::from_env();
    cfg.cors_allowed_origins = vec!["http://localhost:5173".to_string()];
    let addr = spawn_test_server(pool.clone(), cfg).await;

    let mut tracker = CleanupTracker {
        usernames: vec![
            format!("SECAUDITADM{}", tag),
            format!("SECAUDITTGT{}", tag),
            format!("SECAUDITTMP{}", tag),
            format!("SECAUDITNOEXIST{}", tag),
        ],
        ..Default::default()
    };

    let outcome: Result<(), String> = async {
        // Obtener role GERENCIA_ENSE y OFICIAL_MCT reales (solo ID de lectura)
        let gerencia_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let oficial_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'OFICIAL_MCT' LIMIT 1")
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;

        // Crear bases sintéticas para probar cambio individual de alcance y revocación
        let b1 = sqlx::query_scalar::<_, Uuid>("INSERT INTO bases (code, name) VALUES ($1, $2) RETURNING id")
            .bind(format!("SA{}", tag))
            .bind(format!("SEC BASE A {}", tag))
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let b2 = sqlx::query_scalar::<_, Uuid>("INSERT INTO bases (code, name) VALUES ($1, $2) RETURNING id")
            .bind(format!("SB{}", tag))
            .bind(format!("SEC BASE B {}", tag))
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        tracker.base_ids.extend([b1, b2]);

        let sys1: Uuid = sqlx::query_scalar(
            "INSERT INTO external_systems (code, name, description, is_default, is_active) VALUES ($1, $2, 'Sistema Sintético Matriz RBAC', FALSE, TRUE) RETURNING id",
        )
        .bind(format!("SYSRBAC{}", tag))
        .bind(format!("Sistema RBAC {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.system_ids.push(sys1);

        // Rol admin intermedio (rank 60, can_manage_roles=t, can_manage_users=t, can_assign_bases=t, SIN can_delete_orders ni can_view_governance)
        let mid_perms = json!({
            "can_view_dashboard": true,
            "can_view_import": true,
            "can_view_technicians_monitor": true,
            "can_view_coverage_map": true,
            "can_delete_orders": false,
            "can_view_governance": false,
            "can_manage_governance": false
        });
        let mid_role_id = sqlx::query_scalar::<_, Uuid>(
            r#"
            INSERT INTO roles (code, name, department, hierarchy_rank, can_view_security_module, can_manage_roles, can_manage_users, can_assign_bases, permissions, is_active)
            VALUES ($1, $2, 'ENSE', 60, TRUE, TRUE, TRUE, TRUE, $3, TRUE)
            RETURNING id
            "#,
        )
        .bind(format!("SECMID{}", tag))
        .bind(format!("SEC MID ADMIN {}", tag))
        .bind(&mid_perms)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.role_ids.push(mid_role_id);

        let adm_pw = "  FraseAdminConEspacios!2026  ";
        let adm_hash = hash_password(adm_pw).map_err(|e| e.to_string())?;
        let adm_uname = format!("SECAUDITADM{}", tag);
        let adm_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Sec Admin', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&adm_uname)
        .bind(&adm_hash)
        .bind(mid_role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(adm_id);

        // Login con contraseña con espacios iniciales/finales -> debe respetarse sin .trim()
        let (st_trim_fail, _, _) = http_req(
            addr,
            "POST",
            "/api/auth/login",
            None,
            &[],
            Some(json!({ "username": adm_uname, "password": adm_pw.trim() }).to_string().as_bytes()),
        )
        .await;
        if st_trim_fail != StatusCode::UNAUTHORIZED {
            return Err(format!("Login recortado debía fallar 401, obtuvo {}", st_trim_fail));
        }
        let adm_resp = http_req_raw(
            addr,
            "POST",
            "/api/auth/login",
            None,
            &[],
            Some(json!({ "username": adm_uname, "password": adm_pw }).to_string().as_bytes()),
        )
        .await;
        if adm_resp.status != StatusCode::OK {
            return Err(format!("Login frase larga admin falló: {} {}", adm_resp.status, adm_resp.body));
        }
        let adm_tok = assert_cookie_login_response(&adm_resp, "login frase larga admin")?;

        // Obs 1.4: Mid admin no puede crear roles de rango >= 60 ni conceder permisos superiores
        let (st_role_hi, _, _) = http_req(
            addr,
            "POST",
            "/api/roles",
            Some(&adm_tok),
            &[],
            Some(json!({ "name": format!("EscalatedRank{}", tag), "hierarchy_rank": 60 }).to_string().as_bytes()),
        )
        .await;
        if st_role_hi != StatusCode::FORBIDDEN {
            return Err(format!("Debió bloquear creación de rol rank>=propio: {}", st_role_hi));
        }
        let (st_role_perm, _, _) = http_req(
            addr,
            "POST",
            "/api/roles",
            Some(&adm_tok),
            &[],
            Some(
                json!({
                    "name": format!("EscalatedPerm{}", tag),
                    "hierarchy_rank": 30,
                    "permissions": { "can_delete_orders": true, "can_view_governance": true, "can_manage_governance": true }
                })
                .to_string()
                .as_bytes(),
            ),
        )
        .await;
        if st_role_perm != StatusCode::FORBIDDEN {
            return Err(format!("Debió bloquear otorgar permisos no poseídos: {}", st_role_perm));
        }
        let (st_edit_ger, _, _) = http_req(
            addr,
            "PUT",
            &format!("/api/roles/{}", gerencia_id),
            Some(&adm_tok),
            &[],
            Some(json!({ "name": "GERENCIA MOD", "hierarchy_rank": 100 }).to_string().as_bytes()),
        )
        .await;
        if st_edit_ger != StatusCode::FORBIDDEN {
            return Err(format!("Debió bloquear modificación de rol superior: {}", st_edit_ger));
        }

        // Política mínimo 8 caracteres al crear usuario
        let tgt_uname = format!("SECAUDITTGT{}", tag);
        let (st_short, _, _) = http_req(
            addr,
            "POST",
            "/api/users",
            Some(&adm_tok),
            &[],
            Some(
                json!({
                    "username": tgt_uname,
                    "full_name": "Target User",
                    "password": "Clave7!",
                    "role_id": oficial_id,
                    "all_bases": false,
                    "base_ids": [b1],
                    "all_systems": false,
                    "system_ids": [sys1]
                })
                .to_string()
                .as_bytes(),
            ),
        )
        .await;
        if st_short != StatusCode::BAD_REQUEST {
            return Err(format!("Debió rechazar clave de 7 chars: {}", st_short));
        }
        let (st_common, _, _) = http_req(
            addr,
            "POST",
            "/api/users",
            Some(&adm_tok),
            &[],
            Some(
                json!({
                    "username": tgt_uname,
                    "full_name": "Target User",
                    "password": "admin123",
                    "role_id": oficial_id,
                    "all_bases": false,
                    "base_ids": [b1],
                    "all_systems": false,
                    "system_ids": [sys1]
                })
                .to_string()
                .as_bytes(),
            ),
        )
        .await;
        if st_common != StatusCode::BAD_REQUEST {
            return Err(format!("Debió rechazar clave común filtrada: {}", st_common));
        }

        // Crear usuario objetivo válido con >=64 chars / passphrase
        let tgt_pw = "UnaFraseLargaYRobustaParaElUsuarioObjetivoDeAuditoriaSegura#2026!";
        let (st_cr, _, cr_body) = http_req(
            addr,
            "POST",
            "/api/users",
            Some(&adm_tok),
            &[],
            Some(
                json!({
                    "username": tgt_uname,
                    "full_name": "Target User",
                    "password": tgt_pw,
                    "role_id": oficial_id,
                    "all_bases": false,
                    "base_ids": [b1],
                    "all_systems": false,
                    "system_ids": [sys1]
                })
                .to_string()
                .as_bytes(),
            ),
        )
        .await;
        if !st_cr.is_success() {
            return Err(format!("Creación usuario válido falló: {} {}", st_cr, cr_body));
        }
        let tgt_val: Value = serde_json::from_str(&cr_body).unwrap();
        let tgt_id = Uuid::parse_str(tgt_val["id"].as_str().unwrap()).unwrap();
        tracker.user_ids.push(tgt_id);

        // Obs 1.3: Revocación inmediata ante cada cambio individual (rol, bases, sistemas, is_active)
        let login_as = |pw: &str| {
            let uname_c = tgt_uname.clone();
            let pw_c = pw.to_string();
            async move {
                let resp = http_req_raw(
                    addr,
                    "POST",
                    "/api/auth/login",
                    None,
                    &[],
                    Some(json!({ "username": uname_c, "password": pw_c }).to_string().as_bytes()),
                )
                .await;
                if resp.status != StatusCode::OK {
                    return Err(format!("Login {} falló: {} {}", uname_c, resp.status, resp.body));
                }
                assert_cookie_login_response(&resp, "login_as")
            }
        };

        let sub_role_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO roles (code, name, department, hierarchy_rank, permissions, is_active) VALUES ($1, $2, 'MCT', 25, $3, TRUE) RETURNING id",
        )
        .bind(format!("SECSUB{}", tag))
        .bind(format!("SEC SUB {}", tag))
        .bind(json!({"can_view_import": true, "can_view_dashboard": true}))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.role_ids.push(sub_role_id);

        let tok_1 = login_as(tgt_pw).await?;
        let (st_ok, _, _) = http_req(addr, "GET", "/api/orders", Some(&tok_1), &[], None).await;
        if st_ok != StatusCode::OK {
            return Err(format!("Sesión válida falló: {}", st_ok));
        }
        // Cambio 1: role_id
        http_req(addr, "PUT", &format!("/api/users/{}", tgt_id), Some(&adm_tok), &[], Some(json!({ "full_name": "Target User", "username": tgt_uname, "role_id": sub_role_id }).to_string().as_bytes())).await;
        let (st_rev1, _, _) = http_req(addr, "GET", "/api/orders", Some(&tok_1), &[], None).await;
        if st_rev1 != StatusCode::UNAUTHORIZED {
            return Err(format!("Debió revocar sesión al cambiar role_id: {}", st_rev1));
        }

        // Cambio 2: bases
        let tok_2 = login_as(tgt_pw).await?;
        http_req(addr, "PUT", &format!("/api/users/{}", tgt_id), Some(&adm_tok), &[], Some(json!({ "full_name": "Target User", "username": tgt_uname, "role_id": sub_role_id, "all_bases": false, "base_ids": [b2] }).to_string().as_bytes())).await;
        let (st_rev2, _, _) = http_req(addr, "GET", "/api/orders", Some(&tok_2), &[], None).await;
        if st_rev2 != StatusCode::UNAUTHORIZED {
            return Err(format!("Debió revocar sesión al cambiar bases: {}", st_rev2));
        }

        // Cambio 3: systems
        let tok_3 = login_as(tgt_pw).await?;
        http_req(addr, "PUT", &format!("/api/users/{}", tgt_id), Some(&adm_tok), &[], Some(json!({ "full_name": "Target User", "username": tgt_uname, "role_id": sub_role_id, "all_systems": true }).to_string().as_bytes())).await;
        let (st_rev3, _, _) = http_req(addr, "GET", "/api/orders", Some(&tok_3), &[], None).await;
        if st_rev3 != StatusCode::UNAUTHORIZED {
            return Err(format!("Debió revocar sesión al cambiar sistemas: {}", st_rev3));
        }

        // Cambio 4: is_active = false
        let tok_4 = login_as(tgt_pw).await?;
        http_req(addr, "PUT", &format!("/api/users/{}", tgt_id), Some(&adm_tok), &[], Some(json!({ "full_name": "Target User", "username": tgt_uname, "role_id": sub_role_id, "is_active": false }).to_string().as_bytes())).await;
        let (st_rev4, _, _) = http_req(addr, "GET", "/api/orders", Some(&tok_4), &[], None).await;
        if st_rev4 != StatusCode::UNAUTHORIZED {
            return Err(format!("Debió revocar sesión al desactivar usuario: {}", st_rev4));
        }
        // Usuario desactivado no puede loguearse
        let (st_inact_login, _, _) = http_req(addr, "POST", "/api/auth/login", None, &[], Some(json!({ "username": tgt_uname, "password": tgt_pw }).to_string().as_bytes())).await;
        if st_inact_login != StatusCode::FORBIDDEN {
            return Err(format!("Usuario desactivado debió obtener 403 al presentar clave válida, obtuvo {}", st_inact_login));
        }
        // Reactivar para pruebas siguientes
        http_req(addr, "PUT", &format!("/api/users/{}", tgt_id), Some(&adm_tok), &[], Some(json!({ "full_name": "Target User", "username": tgt_uname, "role_id": sub_role_id, "is_active": true }).to_string().as_bytes())).await;

        // Sección 7: Usuario con must_change_password = true
        let tmp_uname = format!("SECAUDITTMP{}", tag);
        let tmp_pw_init = "TemporalInicial#2026Segura";
        let (st_tmp_cr, _, tmp_cr_b) = http_req(
            addr,
            "POST",
            "/api/users",
            Some(&adm_tok),
            &[],
            Some(
                json!({
                    "username": tmp_uname,
                    "full_name": "Temp User",
                    "password": tmp_pw_init,
                    "role_id": oficial_id,
                    "base_ids": [],
                    "all_bases": true,
                    "system_ids": [],
                    "all_systems": true,
                    "must_change_password": true
                })
                .to_string()
                .as_bytes(),
            ),
        )
        .await;
        if !st_tmp_cr.is_success() {
            return Err(format!("Fallo creando usuario temp: {} {}", st_tmp_cr, tmp_cr_b));
        }
        let tmp_val: Value = serde_json::from_str(&tmp_cr_b).unwrap();
        let tmp_id = Uuid::parse_str(tmp_val["id"].as_str().unwrap()).unwrap();
        tracker.user_ids.push(tmp_id);

        let tmp_in_resp = http_req_raw(
            addr,
            "POST",
            "/api/auth/login",
            None,
            &[],
            Some(json!({ "username": tmp_uname, "password": tmp_pw_init }).to_string().as_bytes()),
        )
        .await;
        if tmp_in_resp.status != StatusCode::OK {
            return Err(format!("Login temp falló: {} {}", tmp_in_resp.status, tmp_in_resp.body));
        }
        let tmp_tok1 = assert_cookie_login_response(&tmp_in_resp, "login temp")?;

        // Bloqueado en endpoints operativos/dashboard/preferencias
        for ep in ["/api/orders", "/api/dashboard/kpis", "/api/bases"] {
            let (st_blk, _, blk_body) = http_req(addr, "GET", ep, Some(&tmp_tok1), &[], None).await;
            if st_blk != StatusCode::FORBIDDEN || !blk_body.contains("PASSWORD_CHANGE_REQUIRED") {
                return Err(format!("Endpoint {} no bloqueó must_change_password correctamente: {} {}", ep, st_blk, blk_body));
            }
        }
        let (st_me, _, me_b) = http_req(addr, "GET", "/api/auth/me", Some(&tmp_tok1), &[], None).await;
        if st_me != StatusCode::OK {
            return Err(format!("/api/auth/me debe permitirse con must_change_password: {}", st_me));
        }
        let me_v: Value = serde_json::from_str(&me_b).unwrap();
        if me_v["must_change_password"].as_bool() != Some(true) {
            return Err("Perfil debe reportar must_change_password=true".to_string());
        }

        // Intentar cambiar a contraseña inválida < 8 chars -> 400
        let (st_bad_cp, _, _) = http_req(
            addr,
            "PUT",
            "/api/auth/change-password",
            Some(&tmp_tok1),
            &[],
            Some(json!({ "current_password": tmp_pw_init, "new_password": "corta12" }).to_string().as_bytes()),
        )
        .await;
        if st_bad_cp != StatusCode::BAD_REQUEST {
            return Err(format!("Cambio contraseña corta debió dar 400: {}", st_bad_cp));
        }

        // Cambio obligatorio válido (8 chars exactos) -> 200 con rotación de sesión en cookie y desbloqueo
        let tmp_pw_new = "Jantr#8!";
        let cp_resp = http_req_raw(
            addr,
            "PUT",
            "/api/auth/change-password",
            Some(&tmp_tok1),
            &[],
            Some(json!({ "current_password": tmp_pw_init, "new_password": tmp_pw_new }).to_string().as_bytes()),
        )
        .await;
        if cp_resp.status != StatusCode::OK {
            return Err(format!("Cambio contraseña obligatorio válido falló: {} {}", cp_resp.status, cp_resp.body));
        }
        let tmp_tok2 = assert_cookie_login_response(&cp_resp, "change-password")?;

        // Token viejo invalidado (401), token nuevo opera normalmente (200)
        let (st_old, _, _) = http_req(addr, "GET", "/api/orders", Some(&tmp_tok1), &[], None).await;
        if st_old != StatusCode::UNAUTHORIZED {
            return Err(format!("Token previo a rotación debía quedar invalidado (401): {}", st_old));
        }
        let (st_new, _, _) = http_req(addr, "GET", "/api/orders", Some(&tmp_tok2), &[], None).await;
        if st_new != StatusCode::OK {
            return Err(format!("Nuevo token rotado debió operar /api/orders (200): {}", st_new));
        }

        // Sección 6: Fuerza bruta y no enumeración en login
        let non_exist_u = format!("SECAUDITNOEXIST{}", tag);
        let (st_no1, _, b_no1) = http_req(addr, "POST", "/api/auth/login", None, &[], Some(json!({ "username": non_exist_u, "password": "BadPassword!12345" }).to_string().as_bytes())).await;
        let (st_bad1, _, b_bad1) = http_req(addr, "POST", "/api/auth/login", None, &[], Some(json!({ "username": tgt_uname, "password": "BadPassword!12345" }).to_string().as_bytes())).await;
        if st_no1 != StatusCode::UNAUTHORIZED || st_bad1 != StatusCode::UNAUTHORIZED || b_no1 != b_bad1 {
            return Err(format!("Respuestas inconsistentes anti-enumeración: ({}, {}) vs ({}, {})", st_no1, b_no1, st_bad1, b_bad1));
        }

        // Agotar 4 fallos más sobre tgt_uname (ya van 1 + 4 = 5 permitidos), el 6to intento dispara 429
        let secret_attempt = "SecretoSuperPrivadoQueNoDebeLoguearse!99";
        for _ in 0..4 {
            let (s, _, _) = http_req(addr, "POST", "/api/auth/login", None, &[], Some(json!({ "username": tgt_uname, "password": secret_attempt }).to_string().as_bytes())).await;
            if s != StatusCode::UNAUTHORIZED {
                return Err(format!("Intento dentro de ventana debía dar 401: {}", s));
            }
        }
        let (st_429, hdr_429, _) = http_req(addr, "POST", "/api/auth/login", None, &[], Some(json!({ "username": tgt_uname, "password": secret_attempt }).to_string().as_bytes())).await;
        if st_429 != StatusCode::TOO_MANY_REQUESTS || !hdr_429.contains_key("retry-after") {
            return Err(format!("Debió responder 429 + Retry-After, obtuvo {} headers={:?}", st_429, hdr_429));
        }

        // Otro usuario desde la MISMA IP NAT sigue autenticándose normalmente
        let (st_other_nat, _, _) = http_req(addr, "POST", "/api/auth/login", None, &[], Some(json!({ "username": adm_uname, "password": adm_pw }).to_string().as_bytes())).await;
        if st_other_nat != StatusCode::OK {
            return Err(format!("Usuario distinto en misma IP NAT fue bloqueado indebidamente: {}", st_other_nat));
        }

        // Verificar auditoría sin exposición de contraseñas
        let leaked_pw_cnt: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM system_activity_logs WHERE actor_username = $1 AND details LIKE $2",
        )
        .bind(&tgt_uname)
        .bind(format!("%{}%", secret_attempt))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        if leaked_pw_cnt > 0 {
            return Err("Contraseña en texto claro apareció en system_activity_logs".to_string());
        }
        let logged_fails: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM system_activity_logs WHERE actor_username = $1 AND action_type IN ('AUTH_LOGIN_FALLIDO', 'AUTH_LOGIN_BLOQUEADO')",
        )
        .bind(&tgt_uname)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        if logged_fails < 6 {
            return Err(format!("Se esperaban >=6 eventos de fallo/bloqueo en auditoría, encontrados {}", logged_fails));
        }

        Ok(())
    }
    .await;

    tracker.cleanup(&pool).await;
    if let Err(e) = outcome {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn oleada2_rbac_matrix_isolation_imports_and_catalogs() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let cfg = Config::from_env();
    let addr = spawn_test_server(pool.clone(), cfg).await;

    let cust_prefix = format!("MAT_{}_", tag);
    let file_prefix = format!("SECFILE_{}_", tag);
    let mut tracker = CleanupTracker {
        cust_prefix: cust_prefix.clone(),
        file_prefix: file_prefix.clone(),
        ..Default::default()
    };

    let outcome: Result<(), String> = async {
        // Roles canónicos existentes en el sistema
        let roles: Vec<(String, Uuid)> = sqlx::query_as("SELECT code, id FROM roles WHERE code IN ('GERENCIA_ENSE', 'JEFATURA_ENSE', 'SUPERVISOR_MCT', 'OFICIAL_MCT')")
            .fetch_all(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let role_map: HashMap<String, Uuid> = roles.into_iter().collect();
        for needed in ["GERENCIA_ENSE", "JEFATURA_ENSE", "SUPERVISOR_MCT", "OFICIAL_MCT"] {
            if !role_map.contains_key(needed) {
                return Err(format!("Falta rol canónico '{}' en BD", needed));
            }
        }

        // Crear infraestructura sintética aislada: 2 bases, 2 sistemas, 2 sucursales homónimas cruzadas, 2 técnicos, 2 sectores, colonias, órdenes, solicitud fuera de ENSE
        let base_a = sqlx::query_scalar::<_, Uuid>("INSERT INTO bases (code, name) VALUES ($1, $2) RETURNING id")
            .bind(format!("MA{}", tag))
            .bind(format!("MATRIZ BASE A {}", tag))
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let base_b = sqlx::query_scalar::<_, Uuid>("INSERT INTO bases (code, name) VALUES ($1, $2) RETURNING id")
            .bind(format!("MB{}", tag))
            .bind(format!("MATRIZ BASE B {}", tag))
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        tracker.base_ids.extend([base_a, base_b]);

        let sys_a_code = format!("SYSA{}", tag);
        let sys_b_code = format!("SYSB{}", tag);
        let sys_a = sqlx::query_scalar::<_, Uuid>("INSERT INTO external_systems (code, name, is_active) VALUES ($1, $2, TRUE) RETURNING id")
            .bind(&sys_a_code)
            .bind(format!("System A {}", tag))
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let sys_b = sqlx::query_scalar::<_, Uuid>("INSERT INTO external_systems (code, name, is_active) VALUES ($1, $2, TRUE) RETURNING id")
            .bind(&sys_b_code)
            .bind(format!("System B {}", tag))
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        tracker.system_ids.extend([sys_a, sys_b]);
        tracker.system_codes.extend([sys_a_code.clone(), sys_b_code.clone()]);

        // Mapeos de columnas para sys_a (usado en preview Excel)
        for (src, tgt, req) in [
            ("CLIENTE", "customer_code", true),
            ("NOMBRE", "customer_name", true),
            ("TIPO", "order_type", true),
            ("FECHA", "fecha_registro", true),
            ("SUCURSAL", "sucursal", false),
            ("ESTADO", "estado", false),
        ] {
            sqlx::query("INSERT INTO system_column_mappings (system_id, source_column_name, target_field_key, is_required) VALUES ($1, $2, $3, $4)")
                .bind(sys_a)
                .bind(src)
                .bind(tgt)
                .bind(req)
                .execute(&pool)
                .await
                .map_err(|e| e.to_string())?;
        }

        // Mapeos sucursal por sistema (sucursal homónima SAME_BR apunta a base_a en SYS_A y a base_b en SYS_B para probar AUD-QA-01!)
        let br_a = format!("BR_A_{}", tag);
        let br_b = format!("BR_B_{}", tag);
        let br_shared = format!("BR_SHARED_{}", tag);
        tracker.branch_names.extend([br_a.clone(), br_b.clone(), br_shared.clone()]);
        for (sc, br, bid) in [
            (&sys_a_code, &br_a, base_a),
            (&sys_b_code, &br_a, base_a),
            (&sys_a_code, &br_b, base_b),
            (&sys_b_code, &br_b, base_b),
            (&sys_a_code, &br_shared, base_a),
            (&sys_b_code, &br_shared, base_b),
        ] {
            sqlx::query("INSERT INTO jireh_base_mappings (source_system, jireh_branch_name, base_id) VALUES ($1, $2, $3)")
                .bind(sc)
                .bind(br)
                .bind(bid)
                .execute(&pool)
                .await
                .map_err(|e| e.to_string())?;
        }

        let cont_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO contractors (name, allow_mixed_categories, allow_mct_exceptions, default_daily_limit) VALUES ($1, TRUE, FALSE, 5) RETURNING id",
        )
        .bind(format!("CONT_MAT_{}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.contractor_ids.push(cont_id);

        let tech_a = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO technicians (code, full_name, base_id, contractor_id, is_active) VALUES ($1, $2, $3, $4, TRUE) RETURNING id",
        )
        .bind(format!("TA{}", tag))
        .bind(format!("TECH A {}", tag))
        .bind(base_a)
        .bind(cont_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        let tech_b = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO technicians (code, full_name, base_id, contractor_id, is_active) VALUES ($1, $2, $3, $4, TRUE) RETURNING id",
        )
        .bind(format!("TB{}", tag))
        .bind(format!("TECH B {}", tag))
        .bind(base_b)
        .bind(cont_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.tech_ids.extend([tech_a, tech_b]);

        let sec_a = sqlx::query_scalar::<_, Uuid>("INSERT INTO sectors (name, code, base_id, is_active) VALUES ($1, $2, $3, TRUE) RETURNING id")
            .bind(format!("SECA_{}", tag))
            .bind(format!("SA_{}", tag))
            .bind(base_a)
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let sec_b = sqlx::query_scalar::<_, Uuid>("INSERT INTO sectors (name, code, base_id, is_active) VALUES ($1, $2, $3, TRUE) RETURNING id")
            .bind(format!("SECB_{}", tag))
            .bind(format!("SB_{}", tag))
            .bind(base_b)
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        tracker.sector_ids.extend([sec_a, sec_b]);

        let col_a = format!("COLONIA_A_{}", tag);
        let col_b = format!("COLONIA_B_{}", tag);
        tracker.colonia_names.extend([col_a.clone(), col_b.clone()]);
        sqlx::query("INSERT INTO colonia_locations (colonia_name, base_id, latitude, longitude, source) VALUES ($1, $2, 15.5, -88.0, 'MANUAL'), ($3, $4, 15.6, -88.1, 'MANUAL')")
            .bind(&col_a)
            .bind(base_a)
            .bind(&col_b)
            .bind(base_b)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO jireh_colonia_sectors (colonia_name, sector_id) VALUES ($1, $2), ($3, $4)")
            .bind(&col_a)
            .bind(sec_a)
            .bind(&col_b)
            .bind(sec_b)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        // 4 OTs de la matriz (Base A/B × Sys A/B) + registro de ruta en Base B
        let ord_a = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, colonia, order_type, jireh_official_status, jireh_sucursal, source_system, resolved_tab, priority_level, origin_registered_at) VALUES ($1, '000000001', 'Cliente AA', $2, $3, 'INSTALACION', 'PENDIENTE', $4, $5, 'ABIERTA', 3, NOW()) RETURNING id",
        )
        .bind(format!("{}AA", cust_prefix))
        .bind(base_a)
        .bind(&col_a)
        .bind(&br_shared)
        .bind(&sys_a_code)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        let ord_ab = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, colonia, order_type, jireh_official_status, jireh_sucursal, source_system, resolved_tab, priority_level, origin_registered_at) VALUES ($1, '000000001', 'Cliente AB', $2, $3, 'INSTALACION', 'PENDIENTE', $4, $5, 'ABIERTA', 3, NOW()) RETURNING id",
        )
        .bind(format!("{}AB", cust_prefix))
        .bind(base_a)
        .bind(&col_a)
        .bind(&br_a)
        .bind(&sys_b_code)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        let ord_b = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, colonia, order_type, jireh_official_status, jireh_sucursal, source_system, resolved_tab, priority_level, origin_registered_at) VALUES ($1, '000000001', 'Cliente BA', $2, $3, 'INSTALACION', 'PENDIENTE', $4, $5, 'ABIERTA', 3, NOW()) RETURNING id",
        )
        .bind(format!("{}BA", cust_prefix))
        .bind(base_b)
        .bind(&col_b)
        .bind(&br_b)
        .bind(&sys_a_code)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        let ord_bb = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, colonia, order_type, jireh_official_status, jireh_sucursal, source_system, resolved_tab, priority_level, origin_registered_at) VALUES ($1, '000000001', 'Cliente BB', $2, $3, 'INSTALACION', 'PENDIENTE', $4, $5, 'ABIERTA', 3, NOW()) RETURNING id",
        )
        .bind(format!("{}BB", cust_prefix))
        .bind(base_b)
        .bind(&col_b)
        .bind(&br_shared)
        .bind(&sys_b_code)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.wo_ids.extend([ord_a, ord_ab, ord_b, ord_bb]);

        // Crear registro de ruta en Base B para probar discard_technician_route_history cross-base
        let route_b_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO technician_route_history (work_order_id, technician_id, route_date, outcome, is_valid) VALUES ($1, $2, CURRENT_DATE, 'UNASSIGNED_ROUTE', TRUE) RETURNING id",
        )
        .bind(ord_bb)
        .bind(tech_b)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;

        // Helper local para crear usuario sintético con un alcance arbitrario y emitir sesión real
        let dummy_pw_hash = hash_password("MatrizTestPassword#2026!").map_err(|e| e.to_string())?;
        let mk_user = |uname_suffix: &str, role_code: &str, all_b: bool, bases: &[Uuid], all_s: bool, syss: &[Uuid], is_act: bool| {
            let pool_c = pool.clone();
            let r_id = *role_map.get(role_code).unwrap();
            let h = dummy_pw_hash.clone();
            let uname = format!("MAT{}{}", alpha_tag(), uname_suffix);
            let b_vec = bases.to_vec();
            let s_vec = syss.to_vec();
            async move {
                let uid = sqlx::query_scalar::<_, Uuid>(
                    "INSERT INTO users (username, full_name, password_hash, role_id, base_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, $1, $2, $3, $4, $5, $6, $7, FALSE) RETURNING id",
                )
                .bind(&uname)
                .bind(&h)
                .bind(r_id)
                .bind(b_vec.first().copied())
                .bind(all_b)
                .bind(all_s)
                .bind(is_act)
                .fetch_one(&pool_c)
                .await
                .map_err(|e| e.to_string())?;
                if !all_b {
                    for bid in &b_vec {
                        sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2)")
                            .bind(uid)
                            .bind(bid)
                            .execute(&pool_c)
                            .await
                            .map_err(|e| e.to_string())?;
                    }
                }
                if !all_s {
                    for sid in &s_vec {
                        sqlx::query("INSERT INTO user_systems (user_id, system_id) VALUES ($1, $2)")
                            .bind(uid)
                            .bind(sid)
                            .execute(&pool_c)
                            .await
                            .map_err(|e| e.to_string())?;
                    }
                }
                let (tok, _) = create_user_session(&pool_c, uid, Some("MatrixHarness"))
                    .await
                    .map_err(|e| e.to_string())?;
                Ok::<(Uuid, String, String), String>((uid, uname, tok))
            }
        };

        // Definir los 11 estados y correr aserciones para los 4 roles
        struct Scenario {
            label: &'static str,
            role: &'static str,
            all_b: bool,
            bases: Vec<Uuid>,
            all_s: bool,
            syss: Vec<Uuid>,
            active: bool,
            revoke: bool,
            expected_orders: Vec<Uuid>,
            can_global_catalog: bool,
        }

        let scenarios = vec![
            Scenario {
                label: "1_gerencia_global",
                role: "GERENCIA_ENSE",
                all_b: true,
                bases: vec![],
                all_s: true,
                syss: vec![],
                active: true,
                revoke: false,
                expected_orders: vec![ord_a, ord_ab, ord_b, ord_bb],
                can_global_catalog: true,
            },
            Scenario {
                label: "2_jefatura_1base_globalsys",
                role: "JEFATURA_ENSE",
                all_b: false,
                bases: vec![base_a],
                all_s: true,
                syss: vec![],
                active: true,
                revoke: false,
                expected_orders: vec![ord_a, ord_ab],
                can_global_catalog: false, // AUD-SEC-17: Jefatura con alcance parcial NO muta catálogos globales
            },
            Scenario {
                label: "3_supervisor_Nbases_globalsys",
                role: "SUPERVISOR_MCT",
                all_b: false,
                bases: vec![base_a, base_b],
                all_s: true,
                syss: vec![],
                active: true,
                revoke: false,
                expected_orders: vec![ord_a, ord_ab, ord_b, ord_bb],
                can_global_catalog: false,
            },
            Scenario {
                label: "4_oficial_1base_1sys",
                role: "OFICIAL_MCT",
                all_b: false,
                bases: vec![base_a],
                all_s: false,
                syss: vec![sys_a],
                active: true,
                revoke: false,
                expected_orders: vec![ord_a],
                can_global_catalog: false,
            },
            Scenario {
                label: "5_supervisor_Nsys_1base",
                role: "SUPERVISOR_MCT",
                all_b: false,
                bases: vec![base_a],
                all_s: false,
                syss: vec![sys_a, sys_b],
                active: true,
                revoke: false,
                expected_orders: vec![ord_a, ord_ab],
                can_global_catalog: false,
            },
            Scenario {
                label: "6_gerencia_globalbase_partialsys",
                role: "GERENCIA_ENSE",
                all_b: true,
                bases: vec![],
                all_s: false,
                syss: vec![sys_a],
                active: true,
                revoke: false,
                expected_orders: vec![ord_a, ord_b],
                can_global_catalog: false, // alcance de sistema parcial bloquea CUD global
            },
            Scenario {
                label: "7_oficial_partialbase_globalsys",
                role: "OFICIAL_MCT",
                all_b: false,
                bases: vec![base_b],
                all_s: true,
                syss: vec![],
                active: true,
                revoke: false,
                expected_orders: vec![ord_b, ord_bb],
                can_global_catalog: false,
            },
            Scenario {
                label: "8_supervisor_empty_scope",
                role: "SUPERVISOR_MCT",
                all_b: false,
                bases: vec![],
                all_s: false,
                syss: vec![],
                active: true,
                revoke: false,
                expected_orders: vec![],
                can_global_catalog: false,
            },
            Scenario {
                label: "9_oficial_global_insufficient_perms",
                role: "OFICIAL_MCT",
                all_b: true,
                bases: vec![],
                all_s: true,
                syss: vec![],
                active: true,
                revoke: false,
                expected_orders: vec![ord_a, ord_ab, ord_b, ord_bb],
                can_global_catalog: false,
            },
            Scenario {
                label: "10_jefatura_revoked_session",
                role: "JEFATURA_ENSE",
                all_b: true,
                bases: vec![],
                all_s: true,
                syss: vec![],
                active: true,
                revoke: true,
                expected_orders: vec![],
                can_global_catalog: false,
            },
            Scenario {
                label: "11_gerencia_deactivated_user",
                role: "GERENCIA_ENSE",
                all_b: true,
                bases: vec![],
                all_s: true,
                syss: vec![],
                active: false,
                revoke: false,
                expected_orders: vec![],
                can_global_catalog: false,
            },
        ];

        for sc in &scenarios {
            let (uid, uname, tok) = mk_user(
                "SCN",
                sc.role,
                sc.all_b,
                &sc.bases,
                sc.all_s,
                &sc.syss,
                sc.active,
            )
            .await?;
            tracker.user_ids.push(uid);
            tracker.usernames.push(uname);

            if sc.revoke {
                sqlx::query("DELETE FROM user_sessions WHERE user_id = $1")
                    .bind(uid)
                    .execute(&pool)
                    .await
                    .map_err(|e| e.to_string())?;
            }

            // A) Verificar listado filtrado sin fuga
            let (st_list, _, list_b) = http_req(
                addr,
                "GET",
                &format!("/api/orders?search={}&limit=100", cust_prefix),
                Some(&tok),
                &[],
                None,
            )
            .await;

            if !sc.active || sc.revoke {
                if st_list != StatusCode::UNAUTHORIZED {
                    return Err(format!("[{}] Debió devolver 401, obtuvo {}", sc.label, st_list));
                }
                continue;
            }
            if st_list != StatusCode::OK {
                return Err(format!("[{}] Listado OTs falló: {} {}", sc.label, st_list, list_b));
            }
            let list_v: Value = serde_json::from_str(&list_b).map_err(|e| e.to_string())?;
            let got_ids: Vec<Uuid> = list_v["orders"]
                .as_array()
                .unwrap()
                .iter()
                .map(|o| Uuid::parse_str(o["id"].as_str().unwrap()).unwrap())
                .collect();
            if got_ids.len() != sc.expected_orders.len()
                || !sc.expected_orders.iter().all(|id| got_ids.contains(id))
            {
                return Err(format!(
                    "[{}] Fuga o discrepancia en órdenes visibles: esperado {:?}, obtenido {:?}",
                    sc.label, sc.expected_orders, got_ids
                ));
            }

            // B) Verificar inmutabilidad en orden fuera de alcance (si ord_bb no está esperado)
            if !sc.expected_orders.contains(&ord_bb) {
                let (st_get_out, _, _) = http_req(addr, "GET", &format!("/api/orders/{}", ord_bb), Some(&tok), &[], None).await;
                let (st_del_out, _, _) = http_req(addr, "DELETE", &format!("/api/orders/{}", ord_bb), Some(&tok), &[], None).await;
                if st_get_out != StatusCode::FORBIDDEN || st_del_out != StatusCode::FORBIDDEN {
                    return Err(format!("[{}] Debió bloquear 403 sobre orden fuera de alcance: get={} del={}", sc.label, st_get_out, st_del_out));
                }
                let (st_route_out, _, _) = http_req(addr, "DELETE", &format!("/api/dashboard/technician-route-history/{}", route_b_id), Some(&tok), &[], None).await;
                if st_route_out != StatusCode::FORBIDDEN {
                    return Err(format!("[{}] Debió bloquear 403 al descartar ruta de otra base/sistema: {}", sc.label, st_route_out));
                }
                let still_valid: bool = sqlx::query_scalar("SELECT is_valid FROM technician_route_history WHERE id = $1")
                    .bind(route_b_id)
                    .fetch_one(&pool)
                    .await
                    .map_err(|e| e.to_string())?;
                if !still_valid {
                    return Err(format!("[{}] Ruta fuera de alcance fue mutada!", sc.label));
                }
            }

            // C) Verificar cruce recurso relacionado: orden en Base A asignada a técnico en Base B (403)
            if sc.expected_orders.contains(&ord_a) && !sc.all_b && !sc.bases.contains(&base_b) {
                let (st_sch_x, _, _) = http_req(
                    addr,
                    "POST",
                    "/api/orders/batch-schedule",
                    Some(&tok),
                    &[],
                    Some(json!({
                        "order_ids": [ord_a],
                        "scheduled_date": Utc::now().date_naive(),
                        "scheduled_technician_id": tech_b,
                        "notes": "Intento cruce base"
                    }).to_string().as_bytes()),
                )
                .await;
                let (st_log_x, _, _) = http_req(
                    addr,
                    "POST",
                    &format!("/api/orders/{}/logs", ord_a),
                    Some(&tok),
                    &[],
                    Some(json!({
                        "notes": "Intento log cruce base",
                        "scheduled_date": Utc::now().date_naive(),
                        "scheduled_technician_id": tech_b
                    }).to_string().as_bytes()),
                )
                .await;
                if st_sch_x != StatusCode::FORBIDDEN || st_log_x != StatusCode::FORBIDDEN {
                    return Err(format!("[{}] Permitió asignar técnico de base no autorizada a OT autorizada: sch={} log={}", sc.label, st_sch_x, st_log_x));
                }
            }

            // D) Catálogos globales: solo global scope + perm puede mutar
            let orig_top_limit: Option<i32> = sqlx::query_scalar(
                "SELECT default_top_limit FROM dashboard_settings WHERE id = 'b0000000-0000-0000-0000-000000000001'",
            )
            .fetch_optional(&pool)
            .await
            .map_err(|e| e.to_string())?;
            let (st_cat_comp, _, comp_b) = http_req(
                addr,
                "POST",
                "/api/companies",
                Some(&tok),
                &[],
                Some(json!({ "name": format!("ILLEGAL_COMP_{}", tag) }).to_string().as_bytes()),
            )
            .await;
            if st_cat_comp.is_success()
                && let Ok(v) = serde_json::from_str::<Value>(&comp_b)
                    && let Some(cid) = v["id"].as_str().and_then(|s| Uuid::parse_str(s).ok()) {
                        tracker.contractor_ids.push(cid);
                    }
            let (st_cat_set, _, _) = http_req(
                addr,
                "PUT",
                "/api/settings/dashboard",
                Some(&tok),
                &[],
                Some(json!({ "default_top_limit": orig_top_limit.unwrap_or(10) }).to_string().as_bytes()),
            )
            .await;
            if sc.can_global_catalog {
                if !st_cat_comp.is_success() || !st_cat_set.is_success() {
                    return Err(format!("[{}] Debió permitir CUD en catálogos globales: comp={} set={}", sc.label, st_cat_comp, st_cat_set));
                }
                if let Some(prev_limit) = orig_top_limit {
                    let _ = sqlx::query("UPDATE dashboard_settings SET default_top_limit = $1 WHERE id = 'b0000000-0000-0000-0000-000000000001'")
                        .bind(prev_limit)
                        .execute(&pool)
                        .await;
                }
            } else if st_cat_comp != StatusCode::FORBIDDEN || st_cat_set != StatusCode::FORBIDDEN {
                return Err(format!("[{}] Debió bloquear CUD en catálogos globales: comp={} set={}", sc.label, st_cat_comp, st_cat_set));
            }
        }

        // Pruebas específicas de Mapas/Sectores/Importación/KPIs con usuario Base A + Sys A (SUPERVISOR_MCT)
        let (u_a, un_a, tok_a) = mk_user("SUPA", "SUPERVISOR_MCT", false, &[base_a], false, &[sys_a], true).await?;
        tracker.user_ids.push(u_a);
        tracker.usernames.push(un_a);

        // E1) No puede vincular colonia de otra base ni modificar/borrar sector B ni borrar pin B
        let (st_link_b, _, _) = http_req(addr, "POST", "/api/sectors/jireh-mappings", Some(&tok_a), &[], Some(json!({ "colonia_name": col_a, "sector_id": sec_b }).to_string().as_bytes())).await;
        let (st_pin_b, _, _) = http_req(addr, "DELETE", &format!("/api/map/colonias/pin/{}", col_b), Some(&tok_a), &[], None).await;
        let (st_sec_del, _, _) = http_req(addr, "DELETE", &format!("/api/sectors/{}", sec_b), Some(&tok_a), &[], None).await;
        if st_link_b != StatusCode::FORBIDDEN || st_pin_b != StatusCode::FORBIDDEN || st_sec_del != StatusCode::FORBIDDEN {
            return Err(format!("Debió bloquear acciones mapa en Base B: link={} pin={} sec={}", st_link_b, st_pin_b, st_sec_del));
        }

        // E2) Agregados Dashboard KPIs filtran únicamente [Base A, Sys A] (exactamente 1 orden sintética cuando filtramos base_a)
        let (st_kpi, _, kpi_b) = http_req(addr, "GET", &format!("/api/dashboard/kpis?bases=MA{}", tag), Some(&tok_a), &[], None).await;
        if st_kpi != StatusCode::OK {
            return Err(format!("Dashboard KPIs falló: {}", st_kpi));
        }
        let kpi_v: Value = serde_json::from_str(&kpi_b).unwrap();
        if kpi_v["total"].as_i64() != Some(1) {
            return Err(format!("Dashboard KPIs fugó órdenes de otro sistema (ord_ab) o base: {}", kpi_b));
        }

        // E3) AUD-QA-01: sucursal homónima BR_SHARED debe mapear ord_a a Base A y ord_bb a Base B sin colisión ni 500
        let (st_det_a, _, det_a_b) = http_req(addr, "GET", &format!("/api/orders/{}", ord_a), Some(&tok_a), &[], None).await;
        if st_det_a != StatusCode::OK {
            return Err(format!("Detalle OT homónima falló: {}", st_det_a));
        }
        let det_v: Value = serde_json::from_str(&det_a_b).unwrap();
        if det_v["base_id"].as_str() != Some(&base_a.to_string()) {
            return Err(format!("AUD-QA-01 base incorrecta: {}", det_a_b));
        }

        // E4) Seguridad de Importaciones (Preview filtrado, Commit mixto atómico rechazado, contrabando CORTE 422, conteo de batch servidor)
        let test_inst_type = format!("INST_{}", tag);
        sqlx::query(
            "INSERT INTO order_type_configs (name, is_ense_applicable, operation_category) VALUES ($1, TRUE, 'INSTALACION') ON CONFLICT (name) DO NOTHING",
        )
        .bind(&test_inst_type)
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

        let xlsx_bytes = build_minimal_xlsx(&[
            vec!["CLIENTE", "NOMBRE", "TIPO", "FECHA", "SUCURSAL", "ESTADO"],
            vec![&format!("{}P1", cust_prefix), "Preview Ok", &test_inst_type, "2026-12-01 08:00:00", &br_a, "PENDIENTE"],
            vec![&format!("{}P2", cust_prefix), "Preview Base B", &test_inst_type, "2026-12-01 08:00:00", &br_b, "PENDIENTE"],
        ]);
        let (ct_mp, mp_body) = build_multipart_excel("file", &format!("{}preview.xlsx", file_prefix), &xlsx_bytes, Some(&sys_a_code));
        let (st_prev, _, prev_b) = http_req(addr, "POST", "/api/orders/preview-import", Some(&tok_a), &[("Content-Type", &ct_mp)], Some(&mp_body)).await;
        if st_prev != StatusCode::OK {
            return Err(format!("Preview import válido falló: {} {}", st_prev, prev_b));
        }
        let prev_v: Value = serde_json::from_str(&prev_b).unwrap();
        let prev_new = prev_v["new_orders"].as_array().unwrap();
        if prev_new.len() != 1 || prev_new[0]["customer_code"].as_str() != Some(&format!("{}P1", cust_prefix)) {
            return Err(format!("Preview import fugó fila de Base B: {}", prev_b));
        }

        // Commit mixto (1 autorizada Base A + 1 no autorizada Base B) -> 403 atómico, 0 filas creadas!
        let mix_payload = json!({
            "file_name": format!("{}mix.xlsx", file_prefix),
            "orders": [
                {
                    "customer_code": format!("{}MIX1", cust_prefix),
                    "sucursal": br_a,
                    "customer_name": "Mix One",
                    "order_type": test_inst_type,
                    "source_system": sys_a_code,
                    "sequential": "000000001"
                },
                {
                    "customer_code": format!("{}MIX2", cust_prefix),
                    "sucursal": br_b,
                    "customer_name": "Mix Two",
                    "order_type": test_inst_type,
                    "source_system": sys_a_code,
                    "sequential": "000000001"
                }
            ]
        });
        let (st_mix, _, _) = http_req(addr, "POST", "/api/orders/commit-import", Some(&tok_a), &[], Some(mix_payload.to_string().as_bytes())).await;
        if st_mix != StatusCode::FORBIDDEN {
            return Err(format!("Commit mixto debió rechazarse 403: {}", st_mix));
        }
        let mix_created: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM work_orders WHERE customer_code LIKE $1")
            .bind(format!("{}MIX%", cust_prefix))
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        if mix_created != 0 {
            return Err(format!("Commit mixto dejó escritura parcial de {} OTs", mix_created));
        }

        // Contrabando de tipo no-ENSE ('CORTE') o no catalogado -> 422, catálogo intacto
        let smuggle_payload = json!({
            "file_name": format!("{}corte.xlsx", file_prefix),
            "orders": [{
                "customer_code": format!("{}SMUG", cust_prefix),
                "sucursal": br_a,
                "customer_name": "Smuggle Test",
                "order_type": "CORTE",
                "source_system": sys_a_code,
                "sequential": "000000001"
            }]
        });
        let (st_smug, _, _) = http_req(addr, "POST", "/api/orders/commit-import", Some(&tok_a), &[], Some(smuggle_payload.to_string().as_bytes())).await;
        if st_smug != StatusCode::UNPROCESSABLE_ENTITY {
            return Err(format!("Contrabando tipo CORTE debió fallar 422: {}", st_smug));
        }

        // Commit válido ignorando métricas falsificadas enviadas por cliente
        let good_payload = json!({
            "file_name": format!("{}good.xlsx", file_prefix),
            "orders": [{
                "customer_code": format!("{}GOOD1", cust_prefix),
                "sucursal": br_a,
                "customer_name": "Good One",
                "order_type": test_inst_type,
                "source_system": sys_a_code,
                "sequential": "000000001"
            }],
            "record_batch": true,
            "batch_new_records": 99999,
            "batch_total_records": 99999
        });
        let (st_good, _, good_b) = http_req(addr, "POST", "/api/orders/commit-import", Some(&tok_a), &[], Some(good_payload.to_string().as_bytes())).await;
        if st_good != StatusCode::OK {
            return Err(format!("Commit válido falló: {} {}", st_good, good_b));
        }
        let (rec_tot, rec_new): (i32, i32) = sqlx::query_as(
            "SELECT total_records, new_records FROM import_batches WHERE file_name = $1 ORDER BY created_at DESC LIMIT 1",
        )
        .bind(format!("{}good.xlsx", file_prefix))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        if rec_tot != 1 || rec_new != 1 {
            return Err(format!("import_batches aceptó métricas manipuladas del cliente: total={} new={}", rec_tot, rec_new));
        }

        let _ = sqlx::query("DELETE FROM order_type_configs WHERE name = $1")
            .bind(&test_inst_type)
            .execute(&pool)
            .await;

        Ok(())
    }
    .await;

    tracker.cleanup(&pool).await;
    if let Err(e) = outcome {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn oleada2_cors_security_headers_body_limits_and_concurrency() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let mut cfg = Config::from_env();
    cfg.cors_allowed_origins = vec!["http://localhost:5173".to_string()];
    let addr = spawn_test_server(pool.clone(), cfg).await;

    let cust_prefix = format!("CONC_{}_", tag);
    let mut tracker = CleanupTracker {
        cust_prefix: cust_prefix.clone(),
        ..Default::default()
    };

    let outcome: Result<(), String> = async {
        // 1. CORS allowlist y encabezados HTTP de seguridad
        let (st_ok, hdrs_ok, _) = http_req(
            addr,
            "GET",
            "/api/health",
            None,
            &[("Origin", "http://localhost:5173")],
            None,
        )
        .await;
        if st_ok != StatusCode::OK
            || hdrs_ok.get("access-control-allow-origin").map(String::as_str) != Some("http://localhost:5173")
            || hdrs_ok.get("x-content-type-options").map(String::as_str) != Some("nosniff")
            || hdrs_ok.get("x-frame-options").map(String::as_str) != Some("DENY")
            || hdrs_ok.get("referrer-policy").map(String::as_str) != Some("no-referrer")
            || hdrs_ok.get("cache-control").map(String::as_str) != Some("no-store")
            || !hdrs_ok.contains_key("content-security-policy")
            || !hdrs_ok.contains_key("permissions-policy")
        {
            return Err(format!("Encabezados CORS o seguridad incompletos: {} {:?}", st_ok, hdrs_ok));
        }

        let (_, hdrs_evil, _) = http_req(
            addr,
            "GET",
            "/api/health",
            None,
            &[("Origin", "https://evil.example")],
            None,
        )
        .await;
        if hdrs_evil.contains_key("access-control-allow-origin") {
            return Err(format!("CORS emitió origen malicioso: {:?}", hdrs_evil));
        }

        // 2. Límite de cuerpo JSON global (4 MiB)
        let role_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let uname = format!("SECCONC{}", tag);
        let h = hash_password("ClaveConcurrenciaSegura!2026").map_err(|e| e.to_string())?;
        let uid = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Conc User', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&uname)
        .bind(&h)
        .bind(role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(uid);
        tracker.usernames.push(uname);
        let (tok, _) = create_user_session(&pool, uid, None).await.map_err(|e| e.to_string())?;

        let huge_payload = vec![b'a'; 5 * 1024 * 1024]; // 5 MiB > 4 MiB global limit
        let (st_limit, _, _) = http_req(
            addr,
            "PUT",
            "/api/auth/preferences",
            Some(&tok),
            &[],
            Some(&huge_payload),
        )
        .await;
        if st_limit != StatusCode::PAYLOAD_TOO_LARGE {
            return Err(format!("Body >4MiB debió retornar 413 PAYLOAD_TOO_LARGE, obtuvo {}", st_limit));
        }

        // 3. Carrera de concurrencia AUD-CONC-01: dos asignaciones simultáneas contra técnico con cupo diario = 1
        let base_c = sqlx::query_scalar::<_, Uuid>("INSERT INTO bases (code, name) VALUES ($1, $2) RETURNING id")
            .bind(format!("CC{}", tag))
            .bind(format!("CONC BASE {}", tag))
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        tracker.base_ids.push(base_c);

        let cont_c = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO contractors (name, allow_mixed_categories, allow_mct_exceptions, default_daily_limit) VALUES ($1, FALSE, FALSE, 1) RETURNING id",
        )
        .bind(format!("CONT_CONC_{}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.contractor_ids.push(cont_c);

        let tech_c = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO technicians (code, full_name, base_id, contractor_id, is_active) VALUES ($1, $2, $3, $4, TRUE) RETURNING id",
        )
        .bind(format!("TC{}", tag))
        .bind(format!("TECH CONC {}", tag))
        .bind(base_c)
        .bind(cont_c)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.tech_ids.push(tech_c);

        let o1 = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, order_type, source_system, resolved_tab, priority_level, origin_registered_at) VALUES ($1, '000000001', 'Conc 1', $2, 'INSTALACION', 'JIREH_SPS', 'ABIERTA', 3, NOW()) RETURNING id",
        )
        .bind(format!("{}1", cust_prefix))
        .bind(base_c)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        let o2 = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, order_type, source_system, resolved_tab, priority_level, origin_registered_at) VALUES ($1, '000000001', 'Conc 2', $2, 'INSTALACION', 'JIREH_SPS', 'ABIERTA', 3, NOW()) RETURNING id",
        )
        .bind(format!("{}2", cust_prefix))
        .bind(base_c)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.wo_ids.extend([o1, o2]);

        let today = Utc::now().date_naive();
        let b1 = json!({ "order_ids": [o1], "scheduled_date": today, "scheduled_technician_id": tech_c, "notes": "Race 1", "expected_versions": { o1.to_string(): 1 } }).to_string();
        let b2 = json!({ "order_ids": [o2], "scheduled_date": today, "scheduled_technician_id": tech_c, "notes": "Race 2", "expected_versions": { o2.to_string(): 1 } }).to_string();

        let ((s1, _, r1), (s2, _, r2)) = tokio::join!(
            http_req(addr, "POST", "/api/orders/batch-schedule", Some(&tok), &[], Some(b1.as_bytes())),
            http_req(addr, "POST", "/api/orders/batch-schedule", Some(&tok), &[], Some(b2.as_bytes())),
        );
        let ok_count = [s1.is_success(), s2.is_success()].into_iter().filter(|x| *x).count();
        if ok_count != 1 {
            return Err(format!("AUD-CONC-01 carrera simultánea debió permitir exactamente 1 asignación (cupo 1): s1={} ({}) s2={} ({})", s1, r1, s2, r2));
        }

        let db_assigned: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM work_orders WHERE scheduled_technician_id = $1 AND scheduled_date = $2",
        )
        .bind(tech_c)
        .bind(today)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        if db_assigned != 1 {
            return Err(format!("Cupo máximo 1 superado por condición de carrera: db_assigned={}", db_assigned));
        }

        Ok(())
    }
    .await;

    tracker.cleanup(&pool).await;
    if let Err(e) = outcome {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn oleada3_governance_split_rbac_delegation_and_session_revocation() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let mut cfg = Config::from_env();
    cfg.cors_allowed_origins = vec!["http://localhost:5173".to_string()];
    let addr = spawn_test_server(pool.clone(), cfg).await;

    let mut tracker = CleanupTracker::default();

    let outcome: Result<(), String> = async {
        // 1) Verificar migración 0051: solo GERENCIA_ENSE conserva can_manage_governance = true; roles no-Gerencia no reciben privilegios nuevos
        let (ger_id, ger_perms): (Uuid, Value) = sqlx::query_as(
            "SELECT id, permissions FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1",
        )
        .fetch_one(&pool)
        .await
        .map_err(|e| format!("Leer GERENCIA_ENSE: {}", e))?;
        if ger_perms.get("can_view_governance").and_then(|v| v.as_bool()) != Some(true)
            || ger_perms.get("can_manage_governance").and_then(|v| v.as_bool()) != Some(true)
        {
            return Err(format!("GERENCIA_ENSE debió preservar ambos permisos de Gobernanza: {}", ger_perms));
        }
        let non_ger_manage_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM roles WHERE hierarchy_rank < 100 AND COALESCE((permissions->>'can_manage_governance')::boolean, FALSE) = TRUE",
        )
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        if non_ger_manage_count != 0 {
            return Err(format!("Ningún rol <100 debe tener can_manage_governance=true tras migración 0051 (encontrados={})", non_ger_manage_count));
        }

        let pw = "Governance#Test2026";
        let pw_hash = hash_password(pw).map_err(|e| e.to_string())?;

        // 2) Rol de consulta solo lectura (rank 75, can_view_governance=true, can_manage_governance=false)
        let ro_role_id: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, department, hierarchy_rank, can_view_security_module, can_manage_roles, permissions, is_active) VALUES ($1, $2, 'AUDITORIA', 75, TRUE, TRUE, $3, TRUE) RETURNING id",
        )
        .bind(format!("GOVRO{}", tag))
        .bind(format!("GOV READONLY {}", tag))
        .bind(json!({
            "can_view_governance": true,
            "can_manage_governance": false,
            "can_edit_coverage_map": false
        }))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.role_ids.push(ro_role_id);

        let ro_uname = format!("GOVROUSER{}", tag);
        tracker.usernames.push(ro_uname.clone());
        let ro_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Gov ReadOnly', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&ro_uname)
        .bind(&pw_hash)
        .bind(ro_role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(ro_uid);

        let r_l1 = http_req_raw(
            addr,
            "POST",
            "/api/auth/login",
            None,
            &[],
            Some(json!({ "username": ro_uname, "password": pw }).to_string().as_bytes()),
        )
        .await;
        if r_l1.status != StatusCode::OK {
            return Err(format!("Login GOVRO falló: {} {}", r_l1.status, r_l1.body));
        }
        let ro_tok = assert_cookie_login_response(&r_l1, "Login GOVRO")?;

        // Consulta autorizada en Gobernanza debe devolver 200 OK
        for read_path in [
            "/api/settings/warranty-rules",
            "/api/bases/jireh-mappings",
            "/api/technicians/jireh-mappings",
            "/api/sectors/jireh-mappings",
        ] {
            let (st_r, _, body_r) = http_req(addr, "GET", read_path, Some(&ro_tok), &[], None).await;
            if st_r != StatusCode::OK {
                return Err(format!("Consulta autorizada GET {} falló para can_view_governance: {} {}", read_path, st_r, body_r));
            }
        }

        // Modificación directa vía API con usuario solo lectura debe devolver 403 Forbidden
        let write_attempts = [
            ("POST", "/api/bases", json!({ "code": format!("B{}", &tag[..4]), "name": "BLOCKED BASE" })),
            ("POST", "/api/systems", json!({ "code": format!("S{}", &tag[..4]), "name": "Blocked Sys" })),
            ("POST", "/api/jantrar-statuses", json!({ "name": format!("BlockedStatus{}", tag), "color_hex": "#112233", "target_tab": "ABIERTA" })),
            ("PUT", "/api/settings/dashboard", json!({ "default_top_limit": 25 })),
            ("PUT", "/api/settings/warranty-rules/policy", json!({ "default_warranty_days": 45, "use_execution_date_anchor": true })),
            ("POST", "/api/technicians/jireh-mappings", json!({ "jireh_tech_name": "NOPE", "technician_id": Uuid::new_v4() })),
            ("POST", "/api/sectors/jireh-mappings", json!({ "colonia_name": "NOPE", "sector_id": Uuid::new_v4() })),
        ];
        for (m, p, body) in &write_attempts {
            let (st_w, _, body_w) = http_req(addr, m, p, Some(&ro_tok), &[], Some(body.to_string().as_bytes())).await;
            if st_w != StatusCode::FORBIDDEN {
                return Err(format!("Usuario solo lectura debió recibir 403 en {} {}, obtuvo {} ({})", m, p, st_w, body_w));
            }
        }

        // Delegación indebida: usuario rank 75 con can_view_governance=true NO puede otorgar can_manage_governance
        let (st_del_ro, _, b_del_ro) = http_req(
            addr,
            "POST",
            "/api/roles",
            Some(&ro_tok),
            &[],
            Some(json!({
                "name": format!("EscGovRo{}", tag),
                "hierarchy_rank": 70,
                "permissions": { "can_view_governance": true, "can_manage_governance": true }
            }).to_string().as_bytes()),
        )
        .await;
        if st_del_ro != StatusCode::FORBIDDEN {
            return Err(format!("Debió bloquear delegación indebida de can_manage_governance: {} {}", st_del_ro, b_del_ro));
        }

        // 3) Rol rank 100 CON can_manage_governance=true, pero usuario CON all_bases=false -> bloqueado en Gobernanza y delegación
        let mgr_role_id: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, department, hierarchy_rank, can_view_security_module, can_manage_roles, can_manage_users, can_assign_bases, permissions, is_active) VALUES ($1, $2, 'ENSE', 100, TRUE, TRUE, TRUE, TRUE, $3, TRUE) RETURNING id",
        )
        .bind(format!("GOVMGR{}", tag))
        .bind(format!("GOV MGR TEST {}", tag))
        .bind(json!({
            "can_view_governance": true,
            "can_manage_governance": true,
            "can_view_security_module": true,
            "can_manage_roles": true
        }))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.role_ids.push(mgr_role_id);

        let partial_uname = format!("GOVPAR{}", tag);
        tracker.usernames.push(partial_uname.clone());
        let partial_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Partial Global', $2, $3, FALSE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&partial_uname)
        .bind(&pw_hash)
        .bind(mgr_role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(partial_uid);

        let r_lp = http_req_raw(
            addr,
            "POST",
            "/api/auth/login",
            None,
            &[],
            Some(json!({ "username": partial_uname, "password": pw }).to_string().as_bytes()),
        )
        .await;
        if r_lp.status != StatusCode::OK {
            return Err(format!("Login GOVPAR falló: {} {}", r_lp.status, r_lp.body));
        }
        let partial_tok = assert_cookie_login_response(&r_lp, "Login GOVPAR")?;

        let (st_par_w, _, b_par_w) = http_req(
            addr,
            "PUT",
            "/api/settings/dashboard",
            Some(&partial_tok),
            &[],
            Some(json!({ "default_top_limit": 15 }).to_string().as_bytes()),
        )
        .await;
        if st_par_w != StatusCode::FORBIDDEN {
            return Err(format!("Usuario rank 100 sin all_bases=true debió recibir 403 en Gobernanza: {} {}", st_par_w, b_par_w));
        }
        let (st_par_del, _, b_par_del) = http_req(
            addr,
            "POST",
            "/api/roles",
            Some(&partial_tok),
            &[],
            Some(json!({
                "name": format!("ParEscGov{}", tag),
                "hierarchy_rank": 100,
                "permissions": { "can_view_governance": true, "can_manage_governance": true }
            }).to_string().as_bytes()),
        )
        .await;
        if st_par_del != StatusCode::FORBIDDEN {
            return Err(format!("Usuario sin alcance global all_bases&&all_systems debió recibir 403 al otorgar can_manage_governance: {} {}", st_par_del, b_par_del));
        }

        // 4) Usuario Gerencia autorizado (GERENCIA_ENSE + all_bases=true + all_systems=true): modificación autorizada
        let admin_uname = format!("GOVADM{}", tag);
        tracker.usernames.push(admin_uname.clone());
        let admin_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Gerencia Test', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&admin_uname)
        .bind(&pw_hash)
        .bind(ger_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(admin_uid);

        let r_la = http_req_raw(
            addr,
            "POST",
            "/api/auth/login",
            None,
            &[],
            Some(json!({ "username": admin_uname, "password": pw }).to_string().as_bytes()),
        )
        .await;
        if r_la.status != StatusCode::OK {
            return Err(format!("Login GOVADM falló: {} {}", r_la.status, r_la.body));
        }
        let admin_tok = assert_cookie_login_response(&r_la, "Login GOVADM")?;

        let (st_ok_base, _, b_ok_base) = http_req(
            addr,
            "POST",
            "/api/bases",
            Some(&admin_tok),
            &[],
            Some(json!({ "code": format!("GV{}", &tag[..4]), "name": format!("GOV BASE {}", tag) }).to_string().as_bytes()),
        )
        .await;
        if st_ok_base != StatusCode::OK {
            return Err(format!("Gerencia autorizada debió poder crear base en Gobernanza: {} {}", st_ok_base, b_ok_base));
        }
        let created_base: Value = serde_json::from_str(&b_ok_base).map_err(|e| e.to_string())?;
        if let Some(bid) = created_base["id"].as_str().and_then(|s| Uuid::parse_str(s).ok()) {
            tracker.base_ids.push(bid);
        }

        let (st_ok_sys, _, b_ok_sys) = http_req(
            addr,
            "POST",
            "/api/systems",
            Some(&admin_tok),
            &[],
            Some(json!({ "code": format!("SY{}", &tag[..4]), "name": format!("GOV SYS {}", tag) }).to_string().as_bytes()),
        )
        .await;
        if st_ok_sys != StatusCode::OK {
            return Err(format!("Gerencia autorizada debió poder crear sistema en Gobernanza: {} {}", st_ok_sys, b_ok_sys));
        }
        let created_sys: Value = serde_json::from_str(&b_ok_sys).map_err(|e| e.to_string())?;
        if let Some(sid) = created_sys["id"].as_str().and_then(|s| Uuid::parse_str(s).ok()) {
            tracker.system_ids.push(sid);
            tracker.system_codes.push(format!("SY{}", &tag[..4]));
        }

        // 5) Revocación inmediata de sesión al modificar permisos de Gobernanza en el rol
        let holder_uname = format!("GOVHLD{}", tag);
        tracker.usernames.push(holder_uname.clone());
        let holder_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Holder', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&holder_uname)
        .bind(&pw_hash)
        .bind(mgr_role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(holder_uid);

        let r_lh = http_req_raw(
            addr,
            "POST",
            "/api/auth/login",
            None,
            &[],
            Some(json!({ "username": holder_uname, "password": pw }).to_string().as_bytes()),
        )
        .await;
        if r_lh.status != StatusCode::OK {
            return Err(format!("Login GOVHLD falló: {} {}", r_lh.status, r_lh.body));
        }
        let holder_tok = assert_cookie_login_response(&r_lh, "Login GOVHLD")?;

        let (st_upd_role, _, b_upd_role) = http_req(
            addr,
            "PUT",
            &format!("/api/roles/{}", mgr_role_id),
            Some(&admin_tok),
            &[],
            Some(json!({
                "name": format!("GOV MGR REVOKED {}", tag),
                "permissions": {
                    "can_view_governance": true,
                    "can_manage_governance": false
                }
            }).to_string().as_bytes()),
        )
        .await;
        if st_upd_role != StatusCode::OK {
            return Err(format!("Actualización de rol por Gerencia falló: {} {}", st_upd_role, b_upd_role));
        }

        let (st_after_rev, _, b_after_rev) = http_req(addr, "GET", "/api/auth/me", Some(&holder_tok), &[], None).await;
        if st_after_rev != StatusCode::UNAUTHORIZED {
            return Err(format!("Sesión activa debió revocarse tras cambio de permisos de Gobernanza (esperado 401): {} {}", st_after_rev, b_after_rev));
        }

        Ok(())
    }
    .await;

    tracker.cleanup(&pool).await;
    if let Err(e) = outcome {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn oleada3_aud_sec_13_error_classification_and_scrubbing() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let mut tracker = CleanupTracker::default();

    let outcome: Result<(), String> = async {
        let addr = spawn_test_server(pool.clone(), Config::from_env()).await;
        let ger_role_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let pw = "JantrarSec13#2026";
        let pw_hash = hash_password(pw).map_err(|e| e.to_string())?;
        let adm_uname = format!("SECERR{}", tag);
        tracker.usernames.push(adm_uname.clone());
        let adm_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Sec Err Admin', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&adm_uname)
        .bind(&pw_hash)
        .bind(ger_role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(adm_id);

        let r_l = http_req_raw(
            addr,
            "POST",
            "/api/auth/login",
            None,
            &[],
            Some(json!({ "username": adm_uname, "password": pw }).to_string().as_bytes()),
        )
        .await;
        if r_l.status != StatusCode::OK {
            return Err(format!("Login SECERR falló: {} {}", r_l.status, r_l.body));
        }
        let tok = assert_cookie_login_response(&r_l, "Login SECERR")?;

        // 1) Sin autenticación -> 401
        let (st_401, _, _) = http_req(addr, "GET", "/api/orders", None, &[], None).await;
        if st_401 != StatusCode::UNAUTHORIZED {
            return Err(format!("Esperado 401 sin token, llegó {}", st_401));
        }

        // 2) JSON malformado -> 4xx sin leaks de deserializador ni rutas internas
        let (st_bad_json, _, body_bad_json) = http_req(
            addr,
            "POST",
            "/api/companies",
            Some(&tok),
            &[("Content-Type", "application/json")],
            Some(b"{bad_json_payload"),
        )
        .await;
        if !st_bad_json.is_client_error() {
            return Err(format!("JSON inválido debió retornar 4xx: {}", st_bad_json));
        }
        let lower_bad = body_bad_json.to_ascii_lowercase();
        for forbidden in ["failed to parse", "deserialize", "src\\", "sqlx", "sqlstate", "work_orders"] {
            if lower_bad.contains(forbidden) {
                return Err(format!("Filtración detectada ('{}') en respuesta JSON inválido: {}", forbidden, body_bad_json));
            }
        }

        // 3) UUID inválido en filtro de contratista y path extractor -> 400 limpio sin leaks Axum/SQL
        let (st_bad_uuid, _, body_bad_uuid) = http_req(
            addr,
            "GET",
            "/api/orders?companies=not-a-valid-uuid",
            Some(&tok),
            &[],
            None,
        )
        .await;
        if st_bad_uuid != StatusCode::BAD_REQUEST {
            return Err(format!("UUID inválido en companies debió dar 400: {} {}", st_bad_uuid, body_bad_uuid));
        }

        let (st_bad_path, _, body_bad_path) = http_req(
            addr,
            "GET",
            "/api/orders/not-a-valid-uuid",
            Some(&tok),
            &[],
            None,
        )
        .await;
        if st_bad_path != StatusCode::BAD_REQUEST {
            return Err(format!("UUID inválido en path debió dar 400: {} {}", st_bad_path, body_bad_path));
        }
        if body_bad_path.to_ascii_lowercase().contains("failed to parse") {
            return Err(format!("Filtración en PathRejection: {}", body_bad_path));
        }

        // 4) Recurso inexistente -> 404
        let (st_404, _, body_404) = http_req(
            addr,
            "PUT",
            "/api/orders/00000000-0000-0000-0000-000000000000/warranty-audit",
            Some(&tok),
            &[("Content-Type", "application/json")],
            Some(json!({ "audit_status": "CONFIRMADA" }).to_string().as_bytes()),
        )
        .await;
        if st_404 != StatusCode::NOT_FOUND {
            return Err(format!("Esperado 404 en orden inexistente: {} {}", st_404, body_404));
        }

        // 5) Violación directa de unicidad clasificada por crate::errors::db_err_with_conflict -> 409 sin SQL/constraint
        let dup_code = format!("DUP{}", &tag[..4]);
        let dup_name = format!("Base Duplicada {}", tag);
        let dup_bid = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO bases (code, name, is_active) VALUES ($1, $2, TRUE) RETURNING id",
        )
        .bind(&dup_code)
        .bind(&dup_name)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.base_ids.push(dup_bid);

        let dup_err = sqlx::query(
            "INSERT INTO bases (code, name, is_active) VALUES ($1, $2, TRUE)",
        )
        .bind(&dup_code)
        .bind(&dup_name)
        .execute(&pool)
        .await
        .expect_err("Debe fallar por código/nombre duplicado");
        let (st_dup, msg_dup) = crate::errors::db_err_with_conflict("test_dup_base", "Base duplicada", dup_err);
        if st_dup != StatusCode::CONFLICT || msg_dup != "Base duplicada" {
            return Err(format!("Esperado 409 'Base duplicada', recibido {} '{}'", st_dup, msg_dup));
        }

        Ok(())
    }
    .await;

    tracker.cleanup(&pool).await;
    if let Err(e) = outcome {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn oleada3_aud_sec_14_parameterization_ilike_and_overflow() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let mut tracker = CleanupTracker {
        cust_prefix: format!("S14_{}_", tag),
        ..Default::default()
    };

    let outcome: Result<(), String> = async {
        let addr = spawn_test_server(pool.clone(), Config::from_env()).await;
        let ger_role_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let pw = "JantrarSec14#2026";
        let pw_hash = hash_password(pw).map_err(|e| e.to_string())?;
        let adm_uname = format!("SECSQL{}", tag);
        tracker.usernames.push(adm_uname.clone());
        let adm_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Sec SQL Admin', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&adm_uname)
        .bind(&pw_hash)
        .bind(ger_role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(adm_id);

        let base_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ($1, $2, TRUE) RETURNING id",
        )
        .bind(format!("B14{}", &tag[..4]))
        .bind(format!("Base Sec14 {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.base_ids.push(base_id);
        let lit_cust = format!("{}PCT%LIT_A", tracker.cust_prefix);
        let norm_cust = format!("{}NORMAL", tracker.cust_prefix);
        sqlx::query(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, order_type, jireh_sucursal, source_system, base_id, is_excluded_from_ense) VALUES ($1, '1', 'Cliente Literal %_Match', 'INSPECCION', 'SPS', 'JIREH_SPS', $2, FALSE), ($3, '2', 'Cliente Normal X', 'INSPECCION', 'SPS', 'JIREH_SPS', $2, FALSE)",
        )
        .bind(&lit_cust)
        .bind(base_id)
        .bind(&norm_cust)
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

        let r_l = http_req_raw(
            addr,
            "POST",
            "/api/auth/login",
            None,
            &[],
            Some(json!({ "username": adm_uname, "password": pw }).to_string().as_bytes()),
        )
        .await;
        if r_l.status != StatusCode::OK {
            return Err(format!("Login SECSQL falló: {} {}", r_l.status, r_l.body));
        }
        let tok = assert_cookie_login_response(&r_l, "Login SECSQL")?;

        // 1) Payloads SQLi en list_orders deben tratarse como valores literales sin error SQL
        let (st_sqli, _, b_sqli) = http_req(
            addr,
            "GET",
            "/api/orders?search=%27%20OR%201%3D1--&order_types=%27%3B%20DROP%20TABLE%20work_orders%3B--&notes_search=x%27%29%20UNION%20SELECT%201--&limit=10",
            Some(&tok),
            &[],
            None,
        )
        .await;
        if st_sqli != StatusCode::OK {
            return Err(format!("list_orders falló ante payload SQLi: {} {}", st_sqli, b_sqli));
        }

        // 2) Escapado ILIKE: literal % y _ deben encontrar solo la orden exacta
        let (st_like, _, b_like) = http_req(
            addr,
            "GET",
            &format!("/api/orders?search={}PCT%25LIT_A&limit=20", tracker.cust_prefix),
            Some(&tok),
            &[],
            None,
        )
        .await;
        if st_like != StatusCode::OK {
            return Err(format!("list_orders ILIKE escape falló: {} {}", st_like, b_like));
        }
        let rows_like: Vec<Value> = serde_json::from_str::<Value>(&b_like).map_err(|e| e.to_string())?["orders"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if rows_like.len() != 1 || rows_like[0]["customer_code"].as_str() != Some(lit_cust.as_str()) {
            return Err(format!("Escapado ILIKE incorrecto: {:?}", rows_like));
        }

        // 3) Integer overflow en paginación (/api/orders y /api/logs)
        for ep in ["/api/orders?page=999999999999&limit=100", "/api/logs?page=999999999999&limit=100"] {
            let (st_ov, _, b_ov) = http_req(addr, "GET", ep, Some(&tok), &[], None).await;
            if st_ov != StatusCode::OK {
                return Err(format!("Paginación grande falló en {}: {} {}", ep, st_ov, b_ov));
            }
        }

        // 4) Parametrización en dashboard drilldown & top-subcategory-types & fecha inválida
        let (st_dd, _, b_dd) = http_req(
            addr,
            "GET",
            "/api/dashboard/orders-drilldown?metric=total&category=%27%20OR%201%3D1--&date_from=2026-01-01%27%20OR%201%3D1--&limit=5",
            Some(&tok),
            &[],
            None,
        )
        .await;
        if st_dd != StatusCode::OK {
            return Err(format!("dashboard/orders drilldown falló ante SQLi: {} {}", st_dd, b_dd));
        }

        let (st_top, _, b_top) = http_req(
            addr,
            "GET",
            "/api/dashboard/top-subcategory-types?category=%27%20UNION%20SELECT%201--&limit=5",
            Some(&tok),
            &[],
            None,
        )
        .await;
        if st_top != StatusCode::OK {
            return Err(format!("dashboard/top-subcategory-types falló ante SQLi: {} {}", st_top, b_top));
        }

        Ok(())
    }
    .await;

    tracker.cleanup(&pool).await;
    if let Err(e) = outcome {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn oleada3_aud_sec_15_audit_logs_coverage_isolation_and_warranty_dedup() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let mut tracker = CleanupTracker {
        cust_prefix: format!("S15_{}_", tag),
        ..Default::default()
    };
    let created_mct_id = Arc::new(tokio::sync::Mutex::new(None::<Uuid>));

    let outcome: Result<(), String> = async {
        let addr = spawn_test_server(pool.clone(), Config::from_env()).await;
        let ger_role_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let coord_role_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'JEFATURA_ENSE' LIMIT 1")
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let pw = "JantrarSec15#2026";
        let pw_hash = hash_password(pw).map_err(|e| e.to_string())?;

        // Base A & Base B + System A & System B
        let base_a_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ($1, $2, TRUE) RETURNING id",
        )
        .bind(format!("BA{}", &tag[..4]))
        .bind(format!("BASE A {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.base_ids.push(base_a_id);

        let base_b_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ($1, $2, TRUE) RETURNING id",
        )
        .bind(format!("BB{}", &tag[..4]))
        .bind(format!("BASE B {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.base_ids.push(base_b_id);

        let sys_a_code = format!("SA_{}", tag);
        let sys_a_id: Uuid = sqlx::query_scalar(
            "INSERT INTO external_systems (code, name, is_default, is_active) VALUES ($1, $2, FALSE, TRUE) RETURNING id",
        )
        .bind(&sys_a_code)
        .bind(format!("Sistema A {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.system_ids.push(sys_a_id);
        tracker.system_codes.push(sys_a_code.clone());

        let sys_b_code = format!("SB_{}", tag);
        let sys_b_id: Uuid = sqlx::query_scalar(
            "INSERT INTO external_systems (code, name, is_default, is_active) VALUES ($1, $2, FALSE, TRUE) RETURNING id",
        )
        .bind(&sys_b_code)
        .bind(format!("Sistema B {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.system_ids.push(sys_b_id);
        tracker.system_codes.push(sys_b_code.clone());

        // Gerencia global + Operador A (solo Base A + Sys A) + Operador B (solo Base B + Sys B)
        let adm_uname = format!("AUDADM{}", tag);
        let opa_uname = format!("AUDOPA{}", tag);
        let opb_uname = format!("AUDOPB{}", tag);
        tracker.usernames.extend([adm_uname.clone(), opa_uname.clone(), opb_uname.clone()]);

        let adm_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Aud Admin', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&adm_uname)
        .bind(&pw_hash)
        .bind(ger_role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(adm_id);

        let opa_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Op A', $2, $3, FALSE, FALSE, TRUE, FALSE) RETURNING id",
        )
        .bind(&opa_uname)
        .bind(&pw_hash)
        .bind(coord_role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(opa_id);
        sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2)").bind(opa_id).bind(base_a_id).execute(&pool).await.map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO user_systems (user_id, system_id) VALUES ($1, $2)").bind(opa_id).bind(sys_a_id).execute(&pool).await.map_err(|e| e.to_string())?;

        let opb_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Op B', $2, $3, FALSE, FALSE, TRUE, FALSE) RETURNING id",
        )
        .bind(&opb_uname)
        .bind(&pw_hash)
        .bind(coord_role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(opb_id);
        sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2)").bind(opb_id).bind(base_b_id).execute(&pool).await.map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO user_systems (user_id, system_id) VALUES ($1, $2)").bind(opb_id).bind(sys_b_id).execute(&pool).await.map_err(|e| e.to_string())?;

        let login = |u: String| async move {
            let r = http_req_raw(
                addr,
                "POST",
                "/api/auth/login",
                None,
                &[],
                Some(json!({ "username": u, "password": pw }).to_string().as_bytes()),
            )
            .await;
            if r.status != StatusCode::OK {
                return Err(format!("Login {} falló: {} {}", u, r.status, r.body));
            }
            assert_cookie_login_response(&r, &format!("Login {}", u))
        };
        let adm_tok = login(adm_uname.clone()).await?;
        let opa_tok = login(opa_uname.clone()).await?;

        // 1) Cobertura de auditoría en empresas y estados MCT
        let (st_co, _, b_co) = http_req(
            addr,
            "POST",
            "/api/companies",
            Some(&adm_tok),
            &[("Content-Type", "application/json")],
            Some(json!({ "name": format!("COMP_AUD_{}", tag) }).to_string().as_bytes()),
        )
        .await;
        if st_co != StatusCode::OK {
            return Err(format!("POST /api/companies falló: {} {}", st_co, b_co));
        }
        let co_id = Uuid::parse_str(serde_json::from_str::<Value>(&b_co).unwrap()["id"].as_str().unwrap()).unwrap();
        tracker.contractor_ids.push(co_id);

        let (st_co_del, _, b_co_del) = http_req(addr, "DELETE", &format!("/api/companies/{}", co_id), Some(&adm_tok), &[], None).await;
        if st_co_del != StatusCode::NO_CONTENT {
            return Err(format!("DELETE /api/companies falló: {} {}", st_co_del, b_co_del));
        }

        let (st_st, _, b_st) = http_req(
            addr,
            "POST",
            "/api/statuses",
            Some(&adm_tok),
            &[("Content-Type", "application/json")],
            Some(json!({ "name": format!("EST_{}", tag), "target_tab": "ABIERTA" }).to_string().as_bytes()),
        )
        .await;
        if st_st != StatusCode::OK {
            return Err(format!("POST /api/statuses falló: {} {}", st_st, b_st));
        }
        let mct_id = Uuid::parse_str(serde_json::from_str::<Value>(&b_st).unwrap()["id"].as_str().unwrap()).unwrap();
        *created_mct_id.lock().await = Some(mct_id);
        let (st_st_del, _, _) = http_req(addr, "DELETE", &format!("/api/statuses/{}", mct_id), Some(&adm_tok), &[], None).await;
        if st_st_del != StatusCode::NO_CONTENT {
            return Err(format!("DELETE /api/statuses falló: {}", st_st_del));
        }

        let cat_logs: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM system_activity_logs WHERE user_id = $1 AND module = 'CATALOGOS' AND action_type IN ('EMPRESA_CREADA', 'EMPRESA_ELIMINADA', 'SITUACION_MCT_CREADA', 'SITUACION_MCT_ELIMINADA')",
        )
        .bind(adm_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        if cat_logs != 4 {
            return Err(format!("Faltan logs de catálogos (esperados 4, hallados {})", cat_logs));
        }

        // 2) Deduplicación de auditoría de garantía (exactamente 1 fila en system_activity_logs)
        let wo_a_id: Uuid = sqlx::query_scalar(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, order_type, jireh_sucursal, source_system, base_id, is_excluded_from_ense) VALUES ($1, '1', 'Cliente Garantía A', 'GARANTIA SERVICIO', 'SPS', $2, $3, FALSE) RETURNING id",
        )
        .bind(format!("{}WAR_A", tracker.cust_prefix))
        .bind(&sys_a_code)
        .bind(base_a_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.wo_ids.push(wo_a_id);

        let (st_w, _, b_w) = http_req(
            addr,
            "PUT",
            &format!("/api/orders/{}/warranty-audit", wo_a_id),
            Some(&opa_tok),
            &[("Content-Type", "application/json")],
            Some(json!({ "audit_status": "CONFIRMADA", "notes": "Validada por test Wave 3", "expected_version": 1 }).to_string().as_bytes()),
        )
        .await;
        if st_w != StatusCode::OK {
            return Err(format!("warranty-audit falló: {} {}", st_w, b_w));
        }
        let war_log_cnt: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM system_activity_logs WHERE work_order_id = $1 AND action_type = 'AUDITORIA_GARANTIA'",
        )
        .bind(wo_a_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        if war_log_cnt != 1 {
            return Err(format!("Deduplicación garantía fallida: esperados 1 log, hallados {}", war_log_cnt));
        }

        // 3) Secreto redactado en sanitize_json_snapshot
        let snap = crate::audit::sanitize_json_snapshot(json!({
            "username": "TESTUSER",
            "password": "SuperSecretValue123",
            "nested": { "token_hash": "abc", "safe": 42 }
        }));
        if snap["password"].as_str() != Some("[REDACTED]")
            || snap["nested"]["token_hash"].as_str() != Some("[REDACTED]")
            || snap["nested"]["safe"].as_i64() != Some(42)
        {
            return Err(format!("Redacción de secretos en snapshot incorrecta: {}", snap));
        }

        // 4) Aislamiento de logs.rs (Operador A NO ve logs ni actores exclusivos de Base B / System B, ni eventos NULL)
        let secret_b_title = format!("EVENTO_SECRETO_B_{}", tag);
        sqlx::query(
            "INSERT INTO system_activity_logs (user_id, actor_username, actor_full_name, module, action_type, title, base_id, source_system) VALUES ($1, $2, 'Op B', 'ORDENES', 'TEST_B', $3, $4, $5)",
        )
        .bind(opb_id)
        .bind(&opb_uname)
        .bind(&secret_b_title)
        .bind(base_b_id)
        .bind(&sys_b_code)
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

        sqlx::query(
            "INSERT INTO system_activity_logs (user_id, actor_username, actor_full_name, module, action_type, title, base_id, source_system) VALUES (NULL, 'SYSTEM', 'Sistema', 'SEGURIDAD', 'TEST_SYS_NULL', $1, NULL, NULL)",
        )
        .bind(format!("SYS_NULL_{}", tag))
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

        let (st_logs_a, _, b_logs_a) = http_req(addr, "GET", "/api/logs?limit=100", Some(&opa_tok), &[], None).await;
        if st_logs_a != StatusCode::OK {
            return Err(format!("GET /api/logs falló: {} {}", st_logs_a, b_logs_a));
        }
        if b_logs_a.contains(&secret_b_title)
            || b_logs_a.contains(&format!("SYS_NULL_{}", tag))
            || b_logs_a.contains(&opb_uname)
        {
            return Err(format!("Fuga de logs o actores entre bases/sistemas para Operador A: {}", b_logs_a));
        }

        // 5) Inmutabilidad API: /api/logs no expone DELETE ni PUT
        let (st_del_logs, _, _) = http_req(addr, "DELETE", "/api/logs", Some(&adm_tok), &[], None).await;
        if st_del_logs != StatusCode::METHOD_NOT_ALLOWED && st_del_logs != StatusCode::NOT_FOUND {
            return Err(format!("DELETE /api/logs debió ser bloqueado (405/404), llegó {}", st_del_logs));
        }

        Ok(())
    }
    .await;

    let _ = sqlx::query("DELETE FROM system_activity_logs WHERE title = $1")
        .bind(format!("SYS_NULL_{}", tag))
        .execute(&pool)
        .await;
    if let Some(m_id) = *created_mct_id.lock().await {
        let _ = sqlx::query("DELETE FROM mct_tracking_statuses WHERE id = $1")
            .bind(m_id)
            .execute(&pool)
            .await;
    }
    tracker.cleanup(&pool).await;
    if let Err(e) = outcome {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn oleada3_synthetic_xlsx_auto_import_and_mixed_ense_workflow() {
    use crate::services::export_security::{escape_csv_cell, sanitize_spreadsheet_cell};
    use crate::services::jireh_parser::tests::build_synthetic_xlsx;

    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let cust_prefix = format!("XSYN{}_", tag);
    let mut tracker = CleanupTracker {
        cust_prefix: cust_prefix.clone(),
        ..Default::default()
    };
    let non_ense_type = format!("CORTE_SYN_{}", tag);
    let rep_ense_type = format!("REP_SYN_{}", tag);
    let inst_ense_type = format!("INST_SYN_{}", tag);
    let non_ense_type_cleanup = non_ense_type.clone();
    let rep_ense_type_cleanup = rep_ense_type.clone();
    let inst_ense_type_cleanup = inst_ense_type.clone();

    let outcome: Result<(), String> = async {
        let addr = spawn_test_server(pool.clone(), Config::from_env()).await;
        let ger_role_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let jef_role_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'JEFATURA_ENSE' LIMIT 1")
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let pw = "JantrarSynXlsx#2026";
        let pw_hash = hash_password(pw).map_err(|e| e.to_string())?;

        // Bases sintéticas + sistema externo sintético con cabecera propia
        let b1_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ($1, $2, TRUE) RETURNING id",
        )
        .bind(format!("X1{}", &tag[..4]))
        .bind(format!("BASE SYN 1 {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.base_ids.push(b1_id);

        let b2_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ($1, $2, TRUE) RETURNING id",
        )
        .bind(format!("X2{}", &tag[..4]))
        .bind(format!("BASE SYN 2 {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.base_ids.push(b2_id);

        let sys_code = format!("XSYS_{}", tag);
        let sys_id: Uuid = sqlx::query_scalar(
            "INSERT INTO external_systems (code, name, is_default, is_active) VALUES ($1, $2, FALSE, TRUE) RETURNING id",
        )
        .bind(&sys_code)
        .bind(format!("Sistema Sintético {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.system_ids.push(sys_id);
        tracker.system_codes.push(sys_code.clone());

        let col_hdr_code = format!("CodSyn_{}", tag);
        let col_hdr_name = format!("TitularSyn_{}", tag);
        let mappings = [
            (col_hdr_code.as_str(), "customer_code", true),
            ("SecuencialSyn", "sequential", false),
            (col_hdr_name.as_str(), "customer_name", true),
            ("TipoLaborSyn", "order_type", true),
            ("SucursalSyn", "sucursal", false),
            ("BarrioSyn", "colonia", false),
            ("SectorSyn", "sector", false),
            ("EstadoSyn", "estado", false),
            ("FechaRegSyn", "fecha_registro", true),
            ("TecnicoSyn", "tecnico", false),
            ("ObsSyn", "origin_notes", false),
        ];
        for (src, dst, req) in mappings {
            sqlx::query(
                "INSERT INTO system_column_mappings (system_id, source_column_name, target_field_key, is_required) VALUES ($1, $2, $3, $4)",
            )
            .bind(sys_id)
            .bind(src)
            .bind(dst)
            .bind(req)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        }

        let br1 = format!("BR1_{}", tag);
        let br2 = format!("BR2_{}", tag);
        sqlx::query(
            "INSERT INTO jireh_base_mappings (source_system, jireh_branch_name, base_id) VALUES ($1, $2, $3), ($1, $4, $5)",
        )
        .bind(&sys_code)
        .bind(&br1)
        .bind(b1_id)
        .bind(&br2)
        .bind(b2_id)
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

        sqlx::query(
            "INSERT INTO order_type_configs (name, is_ense_applicable, operation_category) VALUES ($1, FALSE, 'OTROS_OPERATIVOS'), ($2, TRUE, 'REPARACION'), ($3, TRUE, 'INSTALACION')",
        )
        .bind(&non_ense_type)
        .bind(&rep_ense_type)
        .bind(&inst_ense_type)
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

        let adm_uname = format!("SYNADM{}", tag);
        let op1_uname = format!("SYNOP{}", tag);
        tracker.usernames.extend([adm_uname.clone(), op1_uname.clone()]);

        let adm_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Syn Admin', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&adm_uname)
        .bind(&pw_hash)
        .bind(ger_role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(adm_id);

        let op1_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Syn Op 1', $2, $3, FALSE, FALSE, TRUE, FALSE) RETURNING id",
        )
        .bind(&op1_uname)
        .bind(&pw_hash)
        .bind(jef_role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(op1_id);
        sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2)").bind(op1_id).bind(b1_id).execute(&pool).await.map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO user_systems (user_id, system_id) VALUES ($1, $2)").bind(op1_id).bind(sys_id).execute(&pool).await.map_err(|e| e.to_string())?;

        let login = |u: String| async move {
            let r = http_req_raw(
                addr,
                "POST",
                "/api/auth/login",
                None,
                &[],
                Some(json!({ "username": u, "password": pw }).to_string().as_bytes()),
            )
            .await;
            if r.status != StatusCode::OK {
                return Err(format!("Login {} falló: {} {}", u, r.status, r.body));
            }
            assert_cookie_login_response(&r, &format!("Login {}", u))
        };
        let adm_tok = login(adm_uname).await?;
        let op1_tok = login(op1_uname).await?;

        let header = vec![
            col_hdr_code.clone(),
            "SecuencialSyn".into(),
            col_hdr_name.clone(),
            "TipoLaborSyn".into(),
            "SucursalSyn".into(),
            "BarrioSyn".into(),
            "SectorSyn".into(),
            "EstadoSyn".into(),
            "FechaRegSyn".into(),
            "TecnicoSyn".into(),
            "ObsSyn".into(),
        ];

        // 1) Archivo mixto ENSE + No-ENSE en 2 bases para /api/orders/preview-import (AUTO)
        let mut mixed_rows = vec![header.clone()];
        for i in 0..9 {
            let is_non_ense = i >= 6;
            mixed_rows.push(vec![
                format!("{}M{:03}", cust_prefix, i),
                format!("{}", i + 1),
                format!("Cliente Mixto {}", i),
                if is_non_ense { non_ense_type.clone() } else { rep_ense_type.clone() },
                if i % 2 == 0 { br1.clone() } else { br2.clone() },
                "Colonia Prueba".into(),
                "S1".into(),
                "PENDIENTE".into(),
                "2026-12-01 08:15:00".into(),
                "Tec Prueba".into(),
                "=SUM(1,1)".into(),
            ]);
        }
        let mixed_xlsx = build_synthetic_xlsx(&mixed_rows);

        let (hdr_ct_mix, mp_mix) = build_multipart_excel("file", "muestra_sintetica_mixta.xlsx", &mixed_xlsx, Some("AUTO"));

        // Operador B1 en /preview-import SOLO debe ver las 5 filas de B1 (jamás filas de B2)
        let (st_op_prev, _, b_op_prev) = http_req(
            addr,
            "POST",
            "/api/orders/preview-import",
            Some(&op1_tok),
            &[("Content-Type", hdr_ct_mix.as_str())],
            Some(&mp_mix),
        )
        .await;
        if st_op_prev != StatusCode::OK {
            return Err(format!("Operador B1 preview aislado falló: {} {}", st_op_prev, b_op_prev));
        }
        if b_op_prev.contains(&br2) {
            return Err(format!("Fuga de base B2 hacia Operador B1 en /preview-import: {}", b_op_prev));
        }
        let op_prev_json: Value = serde_json::from_str(&b_op_prev).map_err(|e| e.to_string())?;
        if op_prev_json["total_rows"].as_u64() != Some(5)
            || op_prev_json["new_orders"].as_array().map(|a| a.len()).unwrap_or(0) != 3
            || op_prev_json["skipped_non_ense"].as_u64() != Some(2)
        {
            return Err(format!("Aislamiento de conteos en preview Operador B1 incorrecto: {}", op_prev_json));
        }

        // Operador B1 en /import directa con filas de B2 debe recibir 403 Forbidden
        let (st_op_imp_blk, _, b_op_imp_blk) = http_req(
            addr,
            "POST",
            "/api/orders/import",
            Some(&op1_tok),
            &[("Content-Type", hdr_ct_mix.as_str())],
            Some(&mp_mix),
        )
        .await;
        if st_op_imp_blk != StatusCode::FORBIDDEN {
            return Err(format!("Operador B1 debió recibir 403 al importar Excel con filas B2: {} {}", st_op_imp_blk, b_op_imp_blk));
        }

        // Gerencia global previsualiza AUTO en 1 sola pasada
        let (st_prev, _, b_prev) = http_req(
            addr,
            "POST",
            "/api/orders/preview-import",
            Some(&adm_tok),
            &[("Content-Type", hdr_ct_mix.as_str())],
            Some(&mp_mix),
        )
        .await;
        if st_prev != StatusCode::OK {
            return Err(format!("preview-import AUTO sintético falló: {} {}", st_prev, b_prev));
        }
        let prev_json: Value = serde_json::from_str(&b_prev).map_err(|e| e.to_string())?;
        if prev_json["system_code"].as_str() != Some(sys_code.as_str())
            || prev_json["total_rows"].as_u64() != Some(9)
            || prev_json["skipped_non_ense"].as_u64() != Some(3)
            || prev_json["new_orders"].as_array().map(|a| a.len()).unwrap_or(0) != 6
        {
            return Err(format!("Conteo AUTO sintético inesperado en preview: {}", prev_json));
        }

        // 2) Importación real con operador acotado a B1 + SYS (solo filas B1: 4 ENSE + 2 No-ENSE)
        let mut b1_rows = vec![header];
        for i in 0..6 {
            let is_non_ense = i >= 4;
            b1_rows.push(vec![
                format!("{}00{:03}", cust_prefix, i),
                format!("{}", i + 1),
                format!("Cliente B1 {}", i),
                if is_non_ense { non_ense_type.clone() } else { inst_ense_type.clone() },
                br1.clone(),
                "Colonia B1".into(),
                "S1".into(),
                "PENDIENTE".into(),
                "2026-12-01 10:00:00".into(),
                "Tec B1".into(),
                "=CMD|' /C calc'!A0".into(),
            ]);
        }
        let b1_xlsx = build_synthetic_xlsx(&b1_rows);
        let (hdr_ct_imp, mp_imp) = build_multipart_excel("file", "muestra_b1_sintetica.xlsx", &b1_xlsx, None);

        let (st_imp, _, b_imp) = http_req(
            addr,
            "POST",
            "/api/orders/import",
            Some(&op1_tok),
            &[("Content-Type", hdr_ct_imp.as_str())],
            Some(&mp_imp),
        )
        .await;
        if st_imp != StatusCode::OK {
            return Err(format!("POST /api/orders/import AUTO sintético falló: {} {}", st_imp, b_imp));
        }
        let imp_json: Value = serde_json::from_str(&b_imp).map_err(|e| e.to_string())?;
        if imp_json["imported_new"].as_u64() != Some(4)
            || imp_json["skipped_non_ense"].as_u64() != Some(2)
            || imp_json["errors"].as_array().map(|a| a.len()).unwrap_or(99) != 0
        {
            return Err(format!("Resumen de importación sintética inesperado: {}", imp_json));
        }

        // Verificar conservación literal en PostgreSQL (sin dañar datos) + neutralización solo en exportación
        let stored_note: String = sqlx::query_scalar(
            "SELECT origin_notes FROM work_orders WHERE source_system = $1 AND customer_code LIKE $2 ORDER BY sequential ASC LIMIT 1",
        )
        .bind(&sys_code)
        .bind(format!("{}00%", cust_prefix))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        if stored_note != "=CMD|' /C calc'!A0" {
            return Err(format!("La BD no conservó valor literal crudo: '{}'", stored_note));
        }
        if sanitize_spreadsheet_cell(&stored_note) != "'=CMD|' /C calc'!A0"
            || escape_csv_cell(&stored_note) != "'=CMD|' /C calc'!A0"
            || escape_csv_cell(&format!("{},extra", stored_note)) != "\"'=CMD|' /C calc'!A0,extra\""
        {
            return Err("Falló neutralización AUD-SEC-18 sobre valor almacenado".to_string());
        }

        // Verificar registro de auditoría IMPORTACION_LOTE con alcance correcto
        let batch_logs: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM system_activity_logs WHERE source_system = $1 AND action_type = 'IMPORTACION_LOTE'",
        )
        .bind(&sys_code)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        if batch_logs < 1 {
            return Err("No se registró IMPORTACION_LOTE en system_activity_logs".to_string());
        }

        Ok(())
    }
    .await;

    let _ = sqlx::query("DELETE FROM work_orders WHERE customer_code LIKE $1")
        .bind(format!("{}%", cust_prefix))
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM import_batches WHERE file_name IN ('muestra_b1_sintetica.xlsx', 'muestra_sintetica_mixta.xlsx')")
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM order_type_configs WHERE name IN ($1, $2, $3)")
        .bind(&non_ense_type_cleanup)
        .bind(&rep_ense_type_cleanup)
        .bind(&inst_ense_type_cleanup)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM jireh_base_mappings WHERE source_system = $1")
        .bind(format!("XSYS_{}", tag))
        .execute(&pool)
        .await;
    tracker.cleanup(&pool).await;
    if let Err(e) = outcome {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn oleada3_aud_sec_16_18_and_wave2_invariants_reverify() {
    use crate::services::export_security::{escape_csv_cell, sanitize_spreadsheet_cell};
    use crate::services::jireh_parser::validate_excel_upload;
    use crate::services::kml_parser::extract_kml_text;

    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let mut tracker = CleanupTracker {
        cust_prefix: format!("S16_{}_", tag),
        ..Default::default()
    };

    let outcome: Result<(), String> = async {
        let addr = spawn_test_server(pool.clone(), Config::from_env()).await;
        let ger_role_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let jef_role_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'JEFATURA_ENSE' LIMIT 1")
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let pw = "JantrarSec16#2026";
        let pw_hash = hash_password(pw).map_err(|e| e.to_string())?;

        let ba_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ($1, $2, TRUE) RETURNING id",
        )
        .bind(format!("W1{}", &tag[..4]))
        .bind(format!("W2 BASE A {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.base_ids.push(ba_id);

        let bb_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ($1, $2, TRUE) RETURNING id",
        )
        .bind(format!("W2{}", &tag[..4]))
        .bind(format!("W2 BASE B {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.base_ids.push(bb_id);

        let sa_code = format!("W2SA_{}", tag);
        let sa_id: Uuid = sqlx::query_scalar(
            "INSERT INTO external_systems (code, name, is_default, is_active) VALUES ($1, $2, FALSE, TRUE) RETURNING id",
        )
        .bind(&sa_code)
        .bind(format!("W2 Sys A {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.system_ids.push(sa_id);
        tracker.system_codes.push(sa_code.clone());

        let sb_code = format!("W2SB_{}", tag);
        let sb_id: Uuid = sqlx::query_scalar(
            "INSERT INTO external_systems (code, name, is_default, is_active) VALUES ($1, $2, FALSE, TRUE) RETURNING id",
        )
        .bind(&sb_code)
        .bind(format!("W2 Sys B {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.system_ids.push(sb_id);
        tracker.system_codes.push(sb_code.clone());

        let adm_uname = format!("WTRADM{}", tag);
        let opa_uname = format!("WTROPA{}", tag);
        tracker.usernames.extend([adm_uname.clone(), opa_uname.clone()]);

        let adm_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'W3 Adm', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&adm_uname)
        .bind(&pw_hash)
        .bind(ger_role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(adm_id);

        let opa_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'W3 OpA', $2, $3, FALSE, FALSE, TRUE, FALSE) RETURNING id",
        )
        .bind(&opa_uname)
        .bind(&pw_hash)
        .bind(jef_role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(opa_id);
        sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2)").bind(opa_id).bind(ba_id).execute(&pool).await.map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO user_systems (user_id, system_id) VALUES ($1, $2)").bind(opa_id).bind(sa_id).execute(&pool).await.map_err(|e| e.to_string())?;

        let wo_a: Uuid = sqlx::query_scalar(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, order_type, jireh_sucursal, source_system, base_id, is_excluded_from_ense) VALUES ($1, '1', 'Orden A', 'INSTALACION', 'SPS', $2, $3, FALSE) RETURNING id",
        )
        .bind(format!("{}A", tracker.cust_prefix))
        .bind(&sa_code)
        .bind(ba_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        let wo_b: Uuid = sqlx::query_scalar(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, order_type, jireh_sucursal, source_system, base_id, is_excluded_from_ense) VALUES ($1, '1', 'Orden B', 'INSTALACION', 'SPS', $2, $3, FALSE) RETURNING id",
        )
        .bind(format!("{}B", tracker.cust_prefix))
        .bind(&sb_code)
        .bind(bb_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.wo_ids.extend([wo_a, wo_b]);

        // 1) AUD-PERF-01: logins Argon2id concurrentes NO bloquean /api/health ni runtime asíncrono
        let login_futures = (0..3).map(|i| {
            let uname = if i == 0 { adm_uname.clone() } else { opa_uname.clone() };
            let ip = format!("127.0.0.{}", 10 + i);
            async move {
                http_req_raw(
                    addr,
                    "POST",
                    "/api/auth/login",
                    None,
                    &[("X-Forwarded-For", ip.as_str())],
                    Some(json!({ "username": uname, "password": pw }).to_string().as_bytes()),
                )
                .await
            }
        });
        let health_start = std::time::Instant::now();
        let (login_results, health_res) = tokio::join!(
            futures_util_join_all_3(login_futures),
            http_req(addr, "GET", "/api/health", None, &[], None),
        );
        let health_ms = health_start.elapsed().as_secs_f64() * 1000.0;
        if health_res.0 != StatusCode::OK {
            return Err(format!("/api/health falló durante logins concurrentes: {}", health_res.0));
        }
        let mut adm_tok = String::new();
        let mut opa_tok = String::new();
        for (idx, resp) in login_results.into_iter().enumerate() {
            if resp.status != StatusCode::OK {
                return Err(format!("Login concurrente #{} falló: {} {}", idx, resp.status, resp.body));
            }
            let t = assert_cookie_login_response(&resp, &format!("Login concurrente #{}", idx))?;
            if idx == 0 {
                adm_tok = t;
            } else {
                opa_tok = t;
            }
        }

        // 2) AUD-SEC-16: Acotamiento de paginación + límites de subida + benchmark de endpoints hotpath
        let t_ord = std::time::Instant::now();
        let (st_ord, _, b_ord) = http_req(addr, "GET", "/api/orders?page=1&limit=999999", Some(&adm_tok), &[], None).await;
        let ord_ms = t_ord.elapsed().as_secs_f64() * 1000.0;
        if st_ord != StatusCode::OK {
            return Err(format!("/api/orders limit extremo falló: {} {}", st_ord, b_ord));
        }
        let ord_lim = serde_json::from_str::<Value>(&b_ord).unwrap()["limit"].as_i64().unwrap_or(0);
        if !(1..=500).contains(&ord_lim) {
            return Err(format!("Límite de paginación no acotado en /api/orders: {}", ord_lim));
        }

        let t_logs = std::time::Instant::now();
        let (st_logs, _, b_logs) = http_req(addr, "GET", "/api/logs?page=1&limit=999999", Some(&adm_tok), &[], None).await;
        let logs_ms = t_logs.elapsed().as_secs_f64() * 1000.0;
        if st_logs != StatusCode::OK {
            return Err(format!("/api/logs limit extremo falló: {} {}", st_logs, b_logs));
        }
        let logs_lim = serde_json::from_str::<Value>(&b_logs).unwrap()["limit"].as_i64().unwrap_or(0);
        if !(1..=200).contains(&logs_lim) {
            return Err(format!("Límite de paginación no acotado en /api/logs: {}", logs_lim));
        }
        println!(
            "BENCH_WAVE3_ENDPOINTS: concurrent_health_plus_3logins_ms={:.2} orders_list_ms={:.2} logs_list_ms={:.2}",
            health_ms, ord_ms, logs_ms
        );

        let oversized_excel = vec![0x50u8; 50 * 1024 * 1024 + 8];
        if validate_excel_upload(Some("giant.xlsx"), &oversized_excel).is_ok() {
            return Err("validate_excel_upload debió rechazar archivo > 50MB".to_string());
        }
        if extract_kml_text(&oversized_excel, "giant.kmz").is_ok() {
            return Err("extract_kml_text debió rechazar KMZ inválido/sobredimensionado".to_string());
        }

        // 3) AUD-SEC-18: Cobertura adicional exportación segura sin romper datos numéricos/ceros/fechas
        if sanitize_spreadsheet_cell("  +HYPERLINK(\"x\")") != "'  +HYPERLINK(\"x\")"
            || sanitize_spreadsheet_cell("-12.50") != "-12.50"
            || sanitize_spreadsheet_cell("00123") != "00123"
            || sanitize_spreadsheet_cell("2026-12-01") != "2026-12-01"
            || escape_csv_cell("-cmd|calc,a") != "\"'-cmd|calc,a\""
        {
            return Err("Regresión en export_security".to_string());
        }

        // 4) Re-verificación de invariantes Wave 2 (positivo + negativo por base y sistema)
        let (st_unauth, _, _) = http_req(addr, "GET", &format!("/api/orders/{}", wo_a), None, &[], None).await;
        if st_unauth != StatusCode::UNAUTHORIZED {
            return Err(format!("Sin token debió dar 401: {}", st_unauth));
        }
        let (st_cross, _, b_cross) = http_req(addr, "GET", &format!("/api/orders/{}", wo_b), Some(&opa_tok), &[], None).await;
        if st_cross != StatusCode::FORBIDDEN {
            return Err(format!("Acceso cruzado a base/sistema B debió dar 403: {} {}", st_cross, b_cross));
        }
        let (st_ok, _, b_ok) = http_req(addr, "GET", &format!("/api/orders/{}", wo_a), Some(&opa_tok), &[], None).await;
        if st_ok != StatusCode::OK {
            return Err(format!("Acceso autorizado a propia orden A debió dar 200: {} {}", st_ok, b_ok));
        }

        Ok(())
    }
    .await;

    tracker.cleanup(&pool).await;
    if let Err(e) = outcome {
        panic!("{}", e);
    }
}

async fn futures_util_join_all_3<F, T>(mut it: impl Iterator<Item = F>) -> Vec<T>
where
    F: std::future::Future<Output = T>,
{
    let f0 = it.next().unwrap();
    let f1 = it.next().unwrap();
    let f2 = it.next().unwrap();
    let (r0, r1, r2) = tokio::join!(f0, f1, f2);
    vec![r0, r1, r2]
}

#[tokio::test]
async fn oleada4_aud_db_03_fk_indexes_explain_and_cleanups() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let mut tracker = CleanupTracker {
        cust_prefix: format!("DB03_{}_", tag),
        ..Default::default()
    };

    let outcome: Result<(), String> = async {
        // 1) Verificar 4 FKs endurecidas a ON DELETE RESTRICT
        let restrict_cnt: i64 = sqlx::query_scalar(
            r#"
            SELECT COUNT(*)
            FROM information_schema.referential_constraints
            WHERE constraint_schema = 'public'
              AND delete_rule = 'RESTRICT'
              AND constraint_name IN (
                  'sectors_base_id_fkey',
                  'outside_ense_requests_requested_by_user_id_fkey',
                  'technician_route_history_technician_id_fkey',
                  'technician_daily_assignments_technician_id_fkey'
              )
            "#,
        )
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        if restrict_cnt != 4 {
            return Err(format!("Se esperaban 4 FKs RESTRICT en 0053, encontradas: {}", restrict_cnt));
        }

        // 2) Verificar 5 índices nuevos y eliminación de 6 redundantes
        let added_idx: i64 = sqlx::query_scalar(
            r#"
            SELECT COUNT(*)
            FROM pg_indexes
            WHERE schemaname = 'public'
              AND indexname IN (
                  'idx_wologs_user_id',
                  'idx_wo_customer_code_norm',
                  'idx_trh_tech_date',
                  'idx_outside_ense_req_wo',
                  'idx_technicians_base_active'
              )
            "#,
        )
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        if added_idx != 5 {
            return Err(format!("Se esperaban 5 índices nuevos de 0053, encontrados: {}", added_idx));
        }

        let redundant_idx: i64 = sqlx::query_scalar(
            r#"
            SELECT COUNT(*)
            FROM pg_indexes
            WHERE schemaname = 'public'
              AND indexname IN (
                  'idx_esm_lookup',
                  'idx_esm_source_system',
                  'idx_jbm_source_system',
                  'idx_wo_source_system',
                  'idx_colonia_locations_name',
                  'idx_tech_daily_assign_tech_date'
              )
            "#,
        )
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        if redundant_idx != 0 {
            return Err(format!("Índices redundantes no depurados: {}", redundant_idx));
        }

        // 3) Verificar planes de ejecución (EXPLAIN con enable_seqscan = OFF)
        let mut plan_tx = pool.begin().await.map_err(|e| e.to_string())?;
        sqlx::query("SET LOCAL enable_seqscan = OFF").execute(&mut *plan_tx).await.map_err(|e| e.to_string())?;
        let plan_wo: Vec<String> = sqlx::query_scalar(
            "EXPLAIN (COSTS FALSE) SELECT id FROM work_orders WHERE UPPER(TRIM(customer_code)) = 'TESTCODE'",
        )
        .fetch_all(&mut *plan_tx)
        .await
        .map_err(|e| e.to_string())?;
        if !plan_wo.iter().any(|l| l.contains("idx_wo_customer_code_norm")) {
            return Err(format!("EXPLAIN no usó idx_wo_customer_code_norm: {:?}", plan_wo));
        }
        let plan_wolog: Vec<String> = sqlx::query_scalar(
            "EXPLAIN (COSTS FALSE) SELECT id FROM work_order_logs WHERE user_id = '00000000-0000-0000-0000-000000000001'::uuid",
        )
        .fetch_all(&mut *plan_tx)
        .await
        .map_err(|e| e.to_string())?;
        if !plan_wolog.iter().any(|l| l.contains("idx_wologs_user_id")) {
            return Err(format!("EXPLAIN no usó idx_wologs_user_id: {:?}", plan_wolog));
        }
        plan_tx.rollback().await.map_err(|e| e.to_string())?;

        // 4) Pruebas HTTP de delete_base (usuarios vinculados), delete_technician (historial RESTRICT) y delete_system (limpieza integral)
        let addr = spawn_test_server(pool.clone(), Config::from_env()).await;
        let ger_role_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let jef_role_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'JEFATURA_ENSE' LIMIT 1")
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let pw = "JantrarDb03#2026";
        let pw_hash = hash_password(pw).map_err(|e| e.to_string())?;
        let adm_uname = format!("DBADM{}", &tag[..5]);
        let scoped_uname = format!("DBUSR{}", &tag[..5]);
        tracker.usernames.extend([adm_uname.clone(), scoped_uname.clone()]);

        let adm_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'DB03 Adm', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&adm_uname)
        .bind(&pw_hash)
        .bind(ger_role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(adm_id);

        let base_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ($1, $2, TRUE) RETURNING id",
        )
        .bind(format!("B{}", &tag[..6]))
        .bind(format!("BASE DB03 {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.base_ids.push(base_id);

        let scoped_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, base_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'DB03 Scoped', $2, $3, $4, FALSE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&scoped_uname)
        .bind(&pw_hash)
        .bind(jef_role_id)
        .bind(base_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(scoped_id);
        sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2)")
            .bind(scoped_id)
            .bind(base_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let r_l = http_req_raw(
            addr,
            "POST",
            "/api/auth/login",
            None,
            &[("X-Forwarded-For", "127.0.0.41")],
            Some(json!({ "username": adm_uname, "password": pw }).to_string().as_bytes()),
        )
        .await;
        if r_l.status != StatusCode::OK {
            return Err(format!("Login admin DB03 falló: {} {}", r_l.status, r_l.body));
        }
        let adm_tok = assert_cookie_login_response(&r_l, "Login admin DB03")?;

        // Base con usuario asignado -> 409 CONFLICT (no se elimina)
        let (st_del_base, _, b_del_base) = http_req(
            addr,
            "DELETE",
            &format!("/api/bases/{}", base_id),
            Some(&adm_tok),
            &[],
            None,
        )
        .await;
        if st_del_base != StatusCode::CONFLICT {
            return Err(format!("delete_base con usuarios asignados debió dar 409, dio {}: {}", st_del_base, b_del_base));
        }

        // Técnico con historial de rutas -> 409 CONFLICT y DB RESTRICT
        let tech_id: Uuid = sqlx::query_scalar(
            "INSERT INTO technicians (code, full_name, base_id, is_active) VALUES ($1, $2, $3, TRUE) RETURNING id",
        )
        .bind(format!("T{}", &tag[..6]))
        .bind(format!("Tech DB03 {}", tag))
        .bind(base_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.tech_ids.push(tech_id);

        let wo_id: Uuid = sqlx::query_scalar(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, order_type, jireh_sucursal, source_system, base_id, is_excluded_from_ense) VALUES ($1, '777', 'Cli Hist', 'INSTALACION', 'SPS', 'JIREH_SPS', $2, TRUE) RETURNING id",
        )
        .bind(format!("{}HIST", tracker.cust_prefix))
        .bind(base_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.wo_ids.push(wo_id);

        sqlx::query(
            "INSERT INTO technician_route_history (technician_id, work_order_id, route_date, is_valid) VALUES ($1, $2, CURRENT_DATE, TRUE)",
        )
        .bind(tech_id)
        .bind(wo_id)
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

        let (st_del_tech, _, b_del_tech) = http_req(
            addr,
            "DELETE",
            &format!("/api/technicians/{}", tech_id),
            Some(&adm_tok),
            &[],
            None,
        )
        .await;
        if st_del_tech != StatusCode::CONFLICT {
            return Err(format!("delete_technician con historial debió dar 409, dio {}: {}", st_del_tech, b_del_tech));
        }
        if sqlx::query("DELETE FROM technicians WHERE id = $1").bind(tech_id).execute(&pool).await.is_ok() {
            return Err("BD permitió DELETE FROM technicians con historial RESTRICT".to_string());
        }

        // delete_system limpia external_status_mappings + jireh_base_mappings + import_batches atómicamente
        let sys_code = format!("SYSDEL_{}", &tag[..5]);
        let sys_id: Uuid = sqlx::query_scalar(
            "INSERT INTO external_systems (code, name, is_default, is_active) VALUES ($1, $2, FALSE, TRUE) RETURNING id",
        )
        .bind(&sys_code)
        .bind(format!("Sys Del {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.system_ids.push(sys_id);
        tracker.system_codes.push(sys_code.clone());

        sqlx::query("INSERT INTO external_status_mappings (source_system, external_status_name) VALUES ($1, 'ST_TEMP')")
            .bind(&sys_code)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO jireh_base_mappings (source_system, jireh_branch_name, base_id) VALUES ($1, 'SUC_TEMP', $2)")
            .bind(&sys_code)
            .bind(base_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO import_batches (file_name, user_id, source_system, total_records, new_records, updated_records, error_count, status) VALUES ($1, $2, $3, 1, 1, 0, 0, 'COMPLETADO')")
            .bind(format!("{}sys.xlsx", tracker.file_prefix))
            .bind(adm_id)
            .bind(&sys_code)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let (st_del_sys, _, b_del_sys) = http_req(
            addr,
            "DELETE",
            &format!("/api/systems/{}", sys_id),
            Some(&adm_tok),
            &[],
            None,
        )
        .await;
        if st_del_sys != StatusCode::NO_CONTENT {
            return Err(format!("delete_system debió dar 204, dio {}: {}", st_del_sys, b_del_sys));
        }
        let orphan_esm: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM external_status_mappings WHERE source_system = $1")
            .bind(&sys_code)
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        if orphan_esm != 0 {
            return Err("delete_system dejó external_status_mappings huérfanos".to_string());
        }

        // Eliminar orden excluida con historial debe funcionar (CASCADE hijos operativos, SET NULL bitácora)
        sqlx::query(
            "INSERT INTO work_order_logs (work_order_id, user_id, action_type, title, notes) VALUES ($1, $2, 'EXCLUSION_IMPORT', 'Excluida Test', 'Nota test')",
        )
        .bind(wo_id)
        .bind(adm_id)
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

        let wo_ver: i32 = sqlx::query_scalar("SELECT version FROM work_orders WHERE id = $1")
            .bind(wo_id)
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let (st_del_wo, _, b_del_wo) = http_req(
            addr,
            "DELETE",
            &format!("/api/orders/{}?expected_version={}", wo_id, wo_ver),
            Some(&adm_tok),
            &[],
            None,
        )
        .await;
        if st_del_wo != StatusCode::OK {
            return Err(format!("delete_order excluida debió dar 200, dio {}: {}", st_del_wo, b_del_wo));
        }

        let preserved_audit: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM system_activity_logs WHERE customer_code = $1 AND action_type = 'EXCLUSION_IMPORT' AND work_order_id IS NULL",
        )
        .bind(format!("{}HIST", tracker.cust_prefix))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        if preserved_audit < 1 {
            return Err("El registro espejo en system_activity_logs no se preservó con work_order_id IS NULL tras borrar la OT".to_string());
        }

        Ok(())
    }
    .await;

    tracker.cleanup(&pool).await;
    if let Err(e) = outcome {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn oleada4_audit_immutability_tx_rollback_and_role_separation() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let mut tracker = CleanupTracker {
        cust_prefix: format!("AUD4_{}_", tag),
        ..Default::default()
    };

    let outcome: Result<(), String> = async {
        // 1) Inmutabilidad por trigger sobre system_activity_logs (DELETE / UPDATE payload / cambio FK)
        let wo_id: Uuid = sqlx::query_scalar(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, order_type, source_system, is_excluded_from_ense) VALUES ($1, '901', 'Cli Aud', 'INSTALACION', 'JIREH_SPS', TRUE) RETURNING id",
        )
        .bind(format!("{}AUD", tracker.cust_prefix))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.wo_ids.push(wo_id);

        let log_id: Uuid = sqlx::query_scalar(
            "INSERT INTO system_activity_logs (module, action_type, title, details, work_order_id, customer_code) VALUES ('SEGURIDAD', 'TEST_IMMUTABLE', 'Titulo Original', 'Detalle Original', $1, $2) RETURNING id",
        )
        .bind(wo_id)
        .bind(format!("{}AUD", tracker.cust_prefix))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;

        if sqlx::query("DELETE FROM system_activity_logs WHERE id = $1").bind(log_id).execute(&pool).await.is_ok() {
            return Err("Trigger permitió DELETE directo en system_activity_logs".to_string());
        }
        if sqlx::query("UPDATE system_activity_logs SET details = 'alterado' WHERE id = $1").bind(log_id).execute(&pool).await.is_ok() {
            return Err("Trigger permitió UPDATE de details en system_activity_logs".to_string());
        }
        if sqlx::query("UPDATE system_activity_logs SET work_order_id = $2 WHERE id = $1")
            .bind(log_id)
            .bind(Uuid::new_v4())
            .execute(&pool)
            .await
            .is_ok()
        {
            return Err("Trigger permitió cambiar work_order_id hacia otro UUID".to_string());
        }

        // 2) Atomicidad transaccional: fallo en log_user_event_tx revierte mutación previa de negocio
        let tx_base_code = format!("TX{}", &tag[..5]);
        let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO bases (code, name, is_active) VALUES ($1, $2, TRUE)")
            .bind(&tx_base_code)
            .bind(format!("Base Rollback {}", tag))
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;

        // Provocar fallo FK intencional en system_activity_logs.user_id
        let audit_res = crate::audit::log_user_event_tx(
            &mut tx,
            Some(Uuid::new_v4()),
            Some("BADUSER"),
            Some("Bad User"),
            Some("Test"),
            crate::audit::ActivityEvent {
                module: "GOBERNANZA",
                action_type: "TEST_ROLLBACK",
                title: "Rollback TX",
                ..Default::default()
            },
        )
        .await;
        if audit_res.is_ok() {
            return Err("Se esperaba fallo controlado de log_user_event_tx con user_id inexistente".to_string());
        }
        tx.rollback().await.map_err(|e| e.to_string())?;

        let leaked_base: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bases WHERE code = $1")
            .bind(&tx_base_code)
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        if leaked_base != 0 {
            return Err("La mutación de negocio no se revirtió al fallar la auditoría TX".to_string());
        }

        // 3) Verificación real del modelo de 3 roles (jantrar_owner / jantrar_migrator / jantrar_app) en BD temporal aislada
        let is_super: bool = sqlx::query_scalar("SELECT rolsuper FROM pg_roles WHERE rolname = CURRENT_USER")
            .fetch_one(&pool)
            .await
            .unwrap_or(false);
        if !is_super {
            return Err("La instancia de pruebas aislada debe ejecutar con superusuario para validar harden_pg_roles_and_audit.sql".to_string());
        }

        let base_url = std::env::var("TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .map_err(|e| e.to_string())?;
        let verify_db = format!("jantrar_roles_verify_{}", tag.to_lowercase());
        let slash_idx = base_url.rfind('/').ok_or_else(|| "URL inválida".to_string())?;
        let verify_url = format!("{}/{}", &base_url[..slash_idx], verify_db);

        sqlx::query(&format!("CREATE DATABASE \"{}\"", verify_db))
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let verify_res: Result<(), String> = async {
            let vpool = create_pool(&verify_url).await.map_err(|e| e.to_string())?;
            run_migrations(&vpool).await.map_err(|e| e.to_string())?;
            let script_sql = include_str!("../scripts/harden_pg_roles_and_audit.sql");
            sqlx::raw_sql(script_sql).execute(&vpool).await.map_err(|e| format!("harden_pg_roles_and_audit.sql falló: {}", e))?;

            let owner_name: String = sqlx::query_scalar(
                "SELECT tableowner FROM pg_tables WHERE schemaname = 'public' AND tablename = 'system_activity_logs'",
            )
            .fetch_one(&vpool)
            .await
            .map_err(|e| e.to_string())?;
            if owner_name != "jantrar_owner" {
                return Err(format!("Propietario esperado jantrar_owner, actual: {}", owner_name));
            }

            let mut conn = vpool.acquire().await.map_err(|e| e.to_string())?;
            sqlx::query("SET ROLE jantrar_app").execute(&mut *conn).await.map_err(|e| e.to_string())?;

            let app_wo: Uuid = sqlx::query_scalar(
                "INSERT INTO work_orders (customer_code, sequential, customer_name, order_type, source_system, is_excluded_from_ense) VALUES ('ROLEAPP1', '1', 'Cli Role', 'INSTALACION', 'JIREH_SPS', TRUE) RETURNING id",
            )
            .fetch_one(&mut *conn)
            .await
            .map_err(|e| e.to_string())?;

            let app_log_id: Uuid = sqlx::query_scalar(
                "INSERT INTO system_activity_logs (module, action_type, title, details, work_order_id, customer_code) VALUES ('SEGURIDAD', 'ROLE_TEST', 'App Log', 'Ok', $1, 'ROLEAPP1') RETURNING id",
            )
            .bind(app_wo)
            .fetch_one(&mut *conn)
            .await
            .map_err(|e| e.to_string())?;

            if sqlx::query("UPDATE system_activity_logs SET details = 'tamper' WHERE id = $1").bind(app_log_id).execute(&mut *conn).await.is_ok() {
                return Err("jantrar_app pudo ejecutar UPDATE sobre system_activity_logs".to_string());
            }
            if sqlx::query("DELETE FROM system_activity_logs WHERE id = $1").bind(app_log_id).execute(&mut *conn).await.is_ok() {
                return Err("jantrar_app pudo ejecutar DELETE sobre system_activity_logs".to_string());
            }
            if sqlx::query("TRUNCATE system_activity_logs").execute(&mut *conn).await.is_ok() {
                return Err("jantrar_app pudo ejecutar TRUNCATE sobre system_activity_logs".to_string());
            }
            if sqlx::query("ALTER TABLE system_activity_logs DISABLE TRIGGER trg_guard_system_activity_logs_immutable").execute(&mut *conn).await.is_ok() {
                return Err("jantrar_app pudo deshabilitar trigger (owner bypass)".to_string());
            }

            // jantrar_app sí puede eliminar OT excluida y la FK ON DELETE SET NULL preserva bitácora bajo jantrar_owner
            sqlx::query("DELETE FROM work_orders WHERE id = $1")
                .bind(app_wo)
                .execute(&mut *conn)
                .await
                .map_err(|e| format!("jantrar_app no pudo eliminar OT excluida con ON DELETE SET NULL: {}", e))?;

            let log_still_there: Option<Option<Uuid>> = sqlx::query_scalar(
                "SELECT work_order_id FROM system_activity_logs WHERE id = $1",
            )
            .bind(app_log_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(|e| e.to_string())?;
            if log_still_there != Some(None) {
                return Err(format!("Bitácora esperada con work_order_id=None tras delete OT, estado: {:?}", log_still_there));
            }

            let _ = sqlx::query("RESET ROLE").execute(&mut *conn).await;
            drop(conn);
            vpool.close().await;
            Ok(())
        }
        .await;

        let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", verify_db))
            .execute(&pool)
            .await;

        verify_res?;
        Ok(())
    }
    .await;

    tracker.cleanup(&pool).await;
    if let Err(e) = outcome {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn oleada4_dashboard_sql_parameterization_parity() {
    let pool = connect_test_pool().await;
    let b1_id = Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_4201);
    let b2_id = Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_4202);
    let c1_id = Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_4203);
    let t1_id = Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_4204);
    let s1_id = Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_4205);
    let wo1_id = Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_4211);
    let wo2_id = Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_4212);
    let wo3_id = Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_4213);
    let adm_id = Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_4220);

    let adm_uname = "PARITYADM";
    let tracker = CleanupTracker {
        cust_prefix: "PAR42_".to_string(),
        user_ids: vec![adm_id],
        usernames: vec![adm_uname.to_string()],
        base_ids: vec![b1_id, b2_id],
        branch_names: vec!["O'Connor Branch".to_string(), "Dos Parity Branch".to_string()],
        contractor_ids: vec![c1_id],
        tech_ids: vec![t1_id],
        sector_ids: vec![s1_id],
        colonia_names: vec!["COL PARITY UNO".to_string()],
        wo_ids: vec![wo1_id, wo2_id, wo3_id],
        ..Default::default()
    };
    tracker.cleanup(&pool).await;

    let outcome: Result<(), String> = async {
        let addr = spawn_test_server(pool.clone(), Config::from_env()).await;
        let ger_role_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let pw = "JantrarPar42#2026";
        let pw_hash = hash_password(pw).map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO bases (id, code, name, is_active) VALUES ($1, 'P4B1', 'O''Connor Base', TRUE), ($2, 'P4B2', 'Base Dos Parity', TRUE)")
            .bind(b1_id)
            .bind(b2_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO jireh_base_mappings (source_system, jireh_branch_name, base_id) VALUES ('JIREH_SPS', 'O''CONNOR BRANCH', $1), ('JIREH_SPS', 'DOS PARITY BRANCH', $2) ON CONFLICT (source_system, jireh_branch_name) DO UPDATE SET base_id = EXCLUDED.base_id")
            .bind(b1_id)
            .bind(b2_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO contractors (id, name, is_active, default_daily_limit) VALUES ($1, 'CONTRATISTA PARITY 42', TRUE, 10) ON CONFLICT (name) DO NOTHING")
            .bind(c1_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO technicians (id, code, full_name, base_id, contractor_id, is_active) VALUES ($1, 'TP4201', 'Tecnico Parity 42', $2, $3, TRUE)")
            .bind(t1_id)
            .bind(b1_id)
            .bind(c1_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO sectors (id, name, code, base_id, is_active) VALUES ($1, 'SECTOR PARITY 42', 'SP42', $2, TRUE)")
            .bind(s1_id)
            .bind(b1_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO jireh_colonia_sectors (colonia_name, sector_id) VALUES ('COL PARITY UNO', $1) ON CONFLICT (colonia_name) DO UPDATE SET sector_id = EXCLUDED.sector_id")
            .bind(s1_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO colonia_locations (id, colonia_name, base_id, latitude, longitude, source) VALUES ($1, 'COL PARITY UNO', $2, 15.5, -88.0, 'MANUAL') ON CONFLICT (colonia_name) DO UPDATE SET base_id = EXCLUDED.base_id")
            .bind(Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_4206))
            .bind(b1_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO order_type_configs (name, is_ense_applicable, operation_category) VALUES ('INSTALACION', TRUE, 'INSTALACION'), ('REPARACION', TRUE, 'REPARACION') ON CONFLICT (name) DO UPDATE SET is_ense_applicable = TRUE, operation_category = EXCLUDED.operation_category")
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO users (id, username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, $2, 'Parity Admin', $3, $4, TRUE, TRUE, TRUE, FALSE)")
            .bind(adm_id)
            .bind(adm_uname)
            .bind(&pw_hash)
            .bind(ger_role_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query(
            r#"
            INSERT INTO work_orders (
                id, customer_code, sequential, customer_name, order_type, colonia, sectorization,
                resolved_sector_id, resolved_category, resolved_tab, jireh_sucursal, source_system, base_id,
                origin_registered_at, order_date, scheduled_date, scheduled_technician_id, jireh_official_status, is_excluded_from_ense,
                created_at, updated_at
            ) VALUES
            ($1, 'PAR42_C1', '001', 'Cliente Uno', 'REPARACION', 'COL PARITY UNO', 'SECTOR PARITY 42', $7, 'REPARACION', 'ABIERTA', 'O''CONNOR BRANCH', 'JIREH_SPS', $4, '2098-01-10T12:00:00Z'::timestamptz, '2098-01-10'::date, '2098-01-12'::date, $6, 'PENDIENTE', FALSE, '2098-01-10T12:00:00Z'::timestamptz, '2098-01-10T12:00:00Z'::timestamptz),
            ($2, 'PAR42_C1', '002', 'Cliente Uno', 'INSTALACION', 'COL PARITY UNO', 'SECTOR PARITY 42', $7, 'INSTALACION', 'EJECUTADA', 'O''CONNOR BRANCH', 'JIREH_SPS', $4, '2098-01-20T12:00:00Z'::timestamptz, '2098-01-20'::date, '2098-01-21'::date, $6, 'TERMINADO', FALSE, '2098-01-20T12:00:00Z'::timestamptz, '2098-01-20T12:00:00Z'::timestamptz),
            ($3, 'PAR42_C2', '003', 'Cliente Dos', 'REPARACION', 'COL DOS', NULL, NULL, 'REPARACION', 'ABIERTA', 'DOS PARITY BRANCH', 'JIREH_SPS', $5, '2098-02-05T12:00:00Z'::timestamptz, '2098-02-05'::date, NULL, NULL, 'PENDIENTE', FALSE, '2098-02-05T12:00:00Z'::timestamptz, '2098-02-05T12:00:00Z'::timestamptz)
            "#,
        )
        .bind(wo1_id)
        .bind(wo2_id)
        .bind(wo3_id)
        .bind(b1_id)
        .bind(b2_id)
        .bind(t1_id)
        .bind(s1_id)
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO system_activity_logs (id, user_id, actor_username, actor_full_name, module, action_type, title, base_id, created_at) VALUES ($1, $2, $3, 'Parity Admin', 'SEGURIDAD', 'PARITY_TEST', 'Parity Base Log', $4, '2098-01-10T12:00:00Z'::timestamptz)")
            .bind(Uuid::new_v4())
            .bind(adm_id)
            .bind(adm_uname)
            .bind(b1_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let r_l = http_req_raw(
            addr,
            "POST",
            "/api/auth/login",
            None,
            &[("X-Forwarded-For", "127.0.0.42")],
            Some(json!({ "username": adm_uname, "password": pw }).to_string().as_bytes()),
        )
        .await;
        if r_l.status != StatusCode::OK {
            return Err(format!("Login parity falló: {} {}", r_l.status, r_l.body));
        }
        let adm_tok = assert_cookie_login_response(&r_l, "Login parity")?;

        let queries = [
            ("kpis_inc", "/api/dashboard/kpis?bases=P4B1,P4B2&base_mode=include&date_from=2098-01-01&date_to=2098-02-28".to_string()),
            ("kpis_exc", "/api/dashboard/kpis?bases=P4B2&base_mode=exclude&month=2098-01".to_string()),
            ("kpis_apo", "/api/dashboard/kpis?base=O%27Connor%20Base&date_from=2098-01-01&date_to=2098-02-28".to_string()),
            ("months", "/api/dashboard/available-months?bases=P4B1,P4B2".to_string()),
            ("general", "/api/dashboard/general-stats?bases=P4B1,P4B2&date_from=2098-01-01&date_to=2098-02-28".to_string()),
            ("categories", "/api/dashboard/categories-stats?bases=P4B1,P4B2&date_from=2098-01-01&date_to=2098-02-28".to_string()),
            ("zones", "/api/dashboard/zones-stats?bases=P4B1,P4B2&date_from=2098-01-01&date_to=2098-02-28&zone_mode=colonia".to_string()),
            ("neighborhoods", "/api/dashboard/top-neighborhoods-repairs?bases=P4B1,P4B2&date_from=2098-01-01&date_to=2098-02-28&limit=5".to_string()),
            ("subcat_types", "/api/dashboard/top-subcategory-types?bases=P4B1,P4B2&category=REPARACION&date_from=2098-01-01&date_to=2098-02-28&limit=5".to_string()),
            ("drilldown", "/api/dashboard/orders-drilldown?bases=P4B1&date_from=2098-01-01&date_to=2098-01-31&limit=10".to_string()),
            ("tech_prod", format!("/api/dashboard/technicians-productivity?bases=P4B1&contractors={}&technicians={}&categories=REPARACION&date_from=2098-01-01&date_to=2098-01-31", c1_id, t1_id)),
            ("tech_day_orders", format!("/api/dashboard/technician-day-orders?technician_id={}&bases=P4B1&categories=REPARACION,INSTALACION&date_from=2098-01-01&date_to=2098-01-31", t1_id)),
            ("recurrence", "/api/dashboard/customer-recurrence?bases=P4B1&date_from=2098-01-01&date_to=2098-01-31".to_string()),
            ("orders_cat_summary", "/api/orders/categories-summary?bases=P4B1,P4B2&date_from=2098-01-01&date_to=2098-02-28".to_string()),
            ("orders_list", "/api/orders?tab=todas&bases=P4B1,P4B2&date_from=2098-01-01&date_to=2098-02-28".to_string()),
            ("map_overview", "/api/map/overview?bases=P4B1&date_from=2098-01-01&date_to=2098-02-28".to_string()),
            ("tech_realtime", format!("/api/technicians/realtime-tracking?bases=P4B1&contractors={}&technicians={}", c1_id, t1_id)),
            ("tech_orders", format!("/api/technicians/{}/orders?bases=P4B1", t1_id)),
            ("logs", format!("/api/logs?bases={}&user_ids={}&action_type=PARITY_TEST", b1_id, adm_id)),
        ];

        let mut results = serde_json::Map::new();
        for (name, path) in &queries {
            let (st, _, body) = http_req(addr, "GET", path, Some(&adm_tok), &[], None).await;
            if st != StatusCode::OK {
                return Err(format!("Parity endpoint {} ({}) falló con {}: {}", name, path, st, body));
            }
            let val: Value = serde_json::from_str(&body).map_err(|e| format!("JSON {} err: {}", name, e))?;
            results.insert((*name).to_string(), val);
        }

        if results["kpis_inc"]["total"].as_i64() != Some(3)
            || results["kpis_inc"]["finalizadas"].as_i64() != Some(1)
            || results["kpis_inc"]["programadas"].as_i64() != Some(1)
            || results["kpis_inc"]["pendientes"].as_i64() != Some(1)
        {
            return Err(format!("kpis_inc inesperado: {}", results["kpis_inc"]));
        }
        if results["kpis_exc"]["total"].as_i64() != Some(2)
            || results["kpis_exc"]["finalizadas"].as_i64() != Some(1)
        {
            return Err(format!("kpis_exc inesperado: {}", results["kpis_exc"]));
        }
        if results["kpis_apo"]["total"].as_i64() != Some(2)
            || results["kpis_apo"]["programadas"].as_i64() != Some(1)
        {
            return Err(format!("kpis_apo ('O'Connor Base') inesperado: {}", results["kpis_apo"]));
        }
        if results["months"].as_array().map(|a| a.len()) != Some(2) {
            return Err(format!("months inesperado: {}", results["months"]));
        }
        if results["general"]["total_ense"].as_i64() != Some(3) {
            return Err(format!("general inesperado: {}", results["general"]));
        }
        if results["categories"]["total_ense"].as_i64() != Some(3) {
            return Err(format!("categories inesperado: {}", results["categories"]));
        }
        if results["zones"]["total_ense"].as_i64() != Some(3)
            || results["zones"]["bases"].as_array().map(|a| a.len()) != Some(2)
        {
            return Err(format!("zones inesperado: {}", results["zones"]));
        }
        if results["neighborhoods"].as_array().map(|a| a.len()) != Some(2) {
            return Err(format!("neighborhoods inesperado: {}", results["neighborhoods"]));
        }
        if results["subcat_types"].as_array().and_then(|a| a.first()).and_then(|v| v["total"].as_i64()) != Some(2) {
            return Err(format!("subcat_types inesperado: {}", results["subcat_types"]));
        }
        if results["drilldown"].as_array().map(|a| a.len()) != Some(2)
            || results["drilldown"][0]["base_name"].as_str() != Some("O'Connor Base")
            || results["drilldown"][0]["internal_number"].as_i64().unwrap_or(0) <= 0
            || results["drilldown"][0]["scheduled_technician_id"].as_str() != Some(&t1_id.to_string())
            || results["drilldown"][0]["version"].as_i64() != Some(1)
            || results["drilldown"][0]["priority_level"].as_i64().is_none()
        {
            return Err(format!("drilldown inesperado: {}", results["drilldown"]));
        }
        if results["tech_prod"]["total_route"].as_i64() != Some(1)
            || results["tech_prod"]["technicians"].as_array().map(|a| a.len()) != Some(1)
        {
            return Err(format!("tech_prod inesperado: {}", results["tech_prod"]));
        }
        if results["tech_day_orders"].as_array().map(|a| a.len()) != Some(2) {
            return Err(format!("tech_day_orders inesperado: {}", results["tech_day_orders"]));
        }
        if results["recurrence"]["warranty_audit"]["contractor_impacts"]
            .as_array()
            .and_then(|a| a.first())
            .and_then(|v| v["computable_orders"].as_i64())
            != Some(2)
        {
            return Err(format!("recurrence inesperado: {}", results["recurrence"]));
        }
        if results["orders_cat_summary"].as_array().map(|a| a.len()) != Some(2) {
            return Err(format!("orders_cat_summary inesperado: {}", results["orders_cat_summary"]));
        }
        if results["orders_list"]["count_todas"].as_i64() != Some(3)
            || results["orders_list"]["orders"].as_array().map(|a| a.len()) != Some(3)
        {
            return Err(format!("orders_list inesperado: {}", results["orders_list"]));
        }
        if results["map_overview"]["sectors"].as_array().map(|a| a.len()) != Some(1)
            || results["map_overview"]["colonia_pins"].as_array().map(|a| a.len()) != Some(1)
            || results["map_overview"]["colonia_pins"][0]["total_orders"].as_i64() != Some(2)
        {
            return Err(format!("map_overview inesperado: {}", results["map_overview"]));
        }
        if results["tech_realtime"]["contractors"]
            .as_array()
            .and_then(|a| a.first())
            .and_then(|v| v["completed_orders"].as_i64())
            != Some(1)
        {
            return Err(format!("tech_realtime inesperado: {}", results["tech_realtime"]));
        }
        if results["tech_orders"].as_array().map(|a| a.len()) != Some(2) {
            return Err(format!("tech_orders inesperado: {}", results["tech_orders"]));
        }
        if results["logs"]["total"].as_i64() != Some(1)
            || results["logs"]["logs"].as_array().map(|a| a.len()) != Some(1)
            || results["logs"]["logs"][0]["base_name"].as_str() != Some("O'Connor Base")
        {
            return Err(format!("logs inesperado: {}", results["logs"]));
        }

        // Verificar SQLi inocuo como parámetro literal (tautología debe devolver total = 0)
        for sqli_path in [
            "/api/dashboard/kpis?bases=%27%20OR%20%271%27=%271&date_from=2098-01-01&date_to=2098-02-28",
            "/api/dashboard/kpis?base=%27%20OR%20%271%27=%271&date_from=2098-01-01&date_to=2098-02-28",
        ] {
            let (st_sqli, _, body_sqli) = http_req(addr, "GET", sqli_path, Some(&adm_tok), &[], None).await;
            if st_sqli != StatusCode::OK {
                return Err(format!("Payload SQLi ({}) devolvió {}", sqli_path, st_sqli));
            }
            let sqli_val: Value = serde_json::from_str(&body_sqli).map_err(|e| e.to_string())?;
            if sqli_val["total"].as_i64() != Some(0) {
                return Err(format!("Payload SQLi no debió empatar filas: {}", sqli_val));
            }
        }

        Ok(())
    }
    .await;

    tracker.cleanup(&pool).await;
    if let Err(e) = outcome {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn oleada4_cookie_session_csrf_fixation_and_secure_flags() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();

    let mut cfg_dev = Config::from_env();
    cfg_dev.cors_allowed_origins = vec!["http://localhost:5173".to_string()];
    cfg_dev.cookie_secure = false;
    let addr_dev = spawn_test_server(pool.clone(), cfg_dev).await;

    let mut cfg_prod = Config::from_env();
    cfg_prod.cors_allowed_origins = vec!["https://dispatch.jantrar.local".to_string()];
    cfg_prod.cookie_secure = true;
    let addr_prod = spawn_test_server(pool.clone(), cfg_prod).await;

    let mut tracker = CleanupTracker::default();
    let outcome: Result<(), String> = async {
        let ger_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let pw = "CookieSecurity!2026";
        let pw_hash = hash_password(pw).map_err(|e| e.to_string())?;
        let uname = format!("CKUSER{}", tag);
        let alt_uname = format!("CKALT{}", tag);
        tracker.usernames.extend([uname.clone(), alt_uname.clone()]);

        let uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Cookie Primary', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&uname)
        .bind(&pw_hash)
        .bind(ger_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        let alt_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Cookie Alt', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&alt_uname)
        .bind(&pw_hash)
        .bind(ger_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.extend([uid, alt_uid]);

        // 1) CORS Allow-Credentials = true y preflight con X-CSRF-Token permitido
        let preflight = http_req_raw(
            addr_dev,
            "OPTIONS",
            "/api/auth/preferences",
            None,
            &[
                ("Origin", "http://localhost:5173"),
                ("Access-Control-Request-Method", "PUT"),
                ("Access-Control-Request-Headers", "content-type,x-csrf-token"),
            ],
            None,
        )
        .await;
        if preflight.headers.get("access-control-allow-credentials").map(String::as_str) != Some("true")
            || preflight.headers.get("access-control-allow-origin").map(String::as_str) != Some("http://localhost:5173")
        {
            return Err(format!("Preflight CORS con credenciales incorrecto: {:?}", preflight.headers));
        }

        // 2) Login en entorno dev (cookie_secure=false): Set-Cookie HttpOnly + SameSite=Lax + sin Secure, sin token en JSON
        let login_dev = http_req_raw(
            addr_dev,
            "POST",
            "/api/auth/login",
            None,
            &[("Origin", "http://localhost:5173")],
            Some(json!({ "username": uname, "password": pw }).to_string().as_bytes()),
        )
        .await;
        if login_dev.status != StatusCode::OK {
            return Err(format!("Login dev cookie falló: {} {}", login_dev.status, login_dev.body));
        }
        let sess_tok = assert_cookie_login_response(&login_dev, "login_dev")?;
        let csrf_tok = derive_csrf_token(&sess_tok);
        let sess_sc = extract_set_cookie_line(&login_dev.set_cookies, SESSION_COOKIE_NAME).unwrap();
        let csrf_sc = extract_set_cookie_line(&login_dev.set_cookies, CSRF_COOKIE_NAME).unwrap();
        if !sess_sc.contains("Path=/api") || sess_sc.contains("; Secure") || csrf_sc.contains("HttpOnly") || !csrf_sc.contains("Path=/") {
            return Err(format!("Atributos cookie dev inesperados: sess='{}' csrf='{}'", sess_sc, csrf_sc));
        }

        // 3) En producción (cookie_secure=true), ambas cookies DEBEN incluir atributo Secure
        let login_prod = http_req_raw(
            addr_prod,
            "POST",
            "/api/auth/login",
            None,
            &[("Origin", "https://dispatch.jantrar.local")],
            Some(json!({ "username": alt_uname, "password": pw }).to_string().as_bytes()),
        )
        .await;
        if login_prod.status != StatusCode::OK {
            return Err(format!("Login prod cookie falló: {} {}", login_prod.status, login_prod.body));
        }
        let _alt_prod_tok = assert_cookie_login_response(&login_prod, "login_prod")?;
        let prod_sess_sc = extract_set_cookie_line(&login_prod.set_cookies, SESSION_COOKIE_NAME).unwrap();
        let prod_csrf_sc = extract_set_cookie_line(&login_prod.set_cookies, CSRF_COOKIE_NAME).unwrap();
        if !prod_sess_sc.contains("; Secure") || !prod_csrf_sc.contains("; Secure") {
            return Err(format!("Faltó atributo Secure en producción: sess='{}' csrf='{}'", prod_sess_sc, prod_csrf_sc));
        }

        // 4) Authorization: Bearer sin cookie DEBE rechazarse (401) tras retirar soporte Bearer
        let bearer_hdr = format!("Bearer {}", sess_tok);
        let bearer_only = http_req_raw(
            addr_dev,
            "GET",
            "/api/auth/me",
            None,
            &[("Authorization", bearer_hdr.as_str())],
            None,
        )
        .await;
        if bearer_only.status != StatusCode::UNAUTHORIZED {
            return Err(format!("Bearer sin cookie debió rechazarse con 401, obtuvo {}", bearer_only.status));
        }

        // 5) Login CSRF con Origin malicioso -> 403
        let login_evil_origin = http_req_raw(
            addr_dev,
            "POST",
            "/api/auth/login",
            None,
            &[("Origin", "https://evil.example")],
            Some(json!({ "username": uname, "password": pw }).to_string().as_bytes()),
        )
        .await;
        if login_evil_origin.status != StatusCode::FORBIDDEN {
            return Err(format!("Login con Origin extranjero debió dar 403: {}", login_evil_origin.status));
        }

        // 6) Validación CSRF completa en mutaciones protegidas
        let pref_body = json!({ "theme_mode": "dark" }).to_string();
        let cookie_pair = format!("{}={}; {}={}", SESSION_COOKIE_NAME, sess_tok, CSRF_COOKIE_NAME, csrf_tok);
        let no_csrf_hdr = http_req_raw(
            addr_dev,
            "PUT",
            "/api/auth/preferences",
            None,
            &[("Origin", "http://localhost:5173"), ("Cookie", cookie_pair.as_str())],
            Some(pref_body.as_bytes()),
        )
        .await;
        if no_csrf_hdr.status != StatusCode::FORBIDDEN {
            return Err(format!("Mutación sin X-CSRF-Token debió dar 403: {}", no_csrf_hdr.status));
        }

        let forged_cookie = format!("{}={}; {}=attacker_forged_csrf", SESSION_COOKIE_NAME, sess_tok, CSRF_COOKIE_NAME);
        let forged_resp = http_req_raw(
            addr_dev,
            "PUT",
            "/api/auth/preferences",
            None,
            &[
                ("Origin", "http://localhost:5173"),
                ("Cookie", forged_cookie.as_str()),
                ("X-CSRF-Token", "attacker_forged_csrf"),
            ],
            Some(pref_body.as_bytes()),
        )
        .await;
        if forged_resp.status != StatusCode::FORBIDDEN {
            return Err(format!("Double-submit falsificado debió dar 403: {}", forged_resp.status));
        }

        let cross_site = http_req_raw(
            addr_dev,
            "PUT",
            "/api/auth/preferences",
            Some(&sess_tok),
            &[("Origin", "http://localhost:5173"), ("Sec-Fetch-Site", "cross-site")],
            Some(pref_body.as_bytes()),
        )
        .await;
        if cross_site.status != StatusCode::FORBIDDEN {
            return Err(format!("Sec-Fetch-Site cross-site debió dar 403: {}", cross_site.status));
        }

        let evil_ref = http_req_raw(
            addr_dev,
            "PUT",
            "/api/auth/preferences",
            Some(&sess_tok),
            &[("Referer", "https://evil.example/attack.html")],
            Some(pref_body.as_bytes()),
        )
        .await;
        if evil_ref.status != StatusCode::FORBIDDEN {
            return Err(format!("Referer extranjero debió dar 403: {}", evil_ref.status));
        }

        let ok_pref = http_req_raw(
            addr_dev,
            "PUT",
            "/api/auth/preferences",
            Some(&sess_tok),
            &[("Origin", "http://localhost:5173")],
            Some(pref_body.as_bytes()),
        )
        .await;
        if ok_pref.status != StatusCode::OK {
            return Err(format!("Mutación CSRF legítima falló: {} {}", ok_pref.status, ok_pref.body));
        }

        // 7) Multi-pestaña compartiendo cookie de sesión
        let (r_tab1, r_tab2) = tokio::join!(
            http_req(addr_dev, "GET", "/api/auth/me", Some(&sess_tok), &[], None),
            http_req(addr_dev, "GET", "/api/orders", Some(&sess_tok), &[], None),
        );
        if r_tab1.0 != StatusCode::OK || r_tab2.0 != StatusCode::OK {
            return Err(format!("Compatibilidad multi-pestaña falló: {} / {}", r_tab1.0, r_tab2.0));
        }

        // 8) Session Fixation: pre-cookie enviado al login queda revocado en DB y rota sesión + CSRF
        let pre_cookie = format!("{}={}", SESSION_COOKIE_NAME, sess_tok);
        let relogin = http_req_raw(
            addr_dev,
            "POST",
            "/api/auth/login",
            None,
            &[("Origin", "http://localhost:5173"), ("Cookie", pre_cookie.as_str())],
            Some(json!({ "username": alt_uname, "password": pw }).to_string().as_bytes()),
        )
        .await;
        if relogin.status != StatusCode::OK {
            return Err(format!("Relogin anti-fixation falló: {} {}", relogin.status, relogin.body));
        }
        let new_tok = assert_cookie_login_response(&relogin, "relogin")?;
        if new_tok == sess_tok {
            return Err("Session fixation: identificador de sesión no rotó al iniciar sesión".to_string());
        }
        let (st_old_sess, _, _) = http_req(addr_dev, "GET", "/api/auth/me", Some(&sess_tok), &[], None).await;
        if st_old_sess != StatusCode::UNAUTHORIZED {
            return Err(format!("Sesión previa reemplazada en login debió quedar revocada (401): {}", st_old_sess));
        }

        // 9) Logout con CSRF revoca DB y expira ambas cookies (Max-Age=0)
        let logout_resp = http_req_raw(
            addr_dev,
            "POST",
            "/api/auth/logout",
            Some(&new_tok),
            &[("Origin", "http://localhost:5173")],
            None,
        )
        .await;
        if logout_resp.status != StatusCode::OK {
            return Err(format!("Logout cookie falló: {} {}", logout_resp.status, logout_resp.body));
        }
        let clr_sess = extract_set_cookie_line(&logout_resp.set_cookies, SESSION_COOKIE_NAME)
            .ok_or("Logout debe limpiar cookie de sesión")?;
        let clr_csrf = extract_set_cookie_line(&logout_resp.set_cookies, CSRF_COOKIE_NAME)
            .ok_or("Logout debe limpiar cookie CSRF")?;
        if !clr_sess.contains("Max-Age=0") || !clr_csrf.contains("Max-Age=0") {
            return Err(format!("Cookies no expiradas en logout: '{}' / '{}'", clr_sess, clr_csrf));
        }
        let after_logout = http_req_raw(addr_dev, "GET", "/api/auth/me", Some(&new_tok), &[], None).await;
        if after_logout.status != StatusCode::UNAUTHORIZED {
            return Err(format!("Sesión tras logout debió dar 401: {}", after_logout.status));
        }

        Ok(())
    }
    .await;

    tracker.cleanup(&pool).await;
    if let Err(e) = outcome {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn oleada4_geocode_proxy_cache_rate_limit_ssrf_and_rbac() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();

    // Mock HTTP local simulando Nominatim sin depender de red externa
    let mock_listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("Bind mock Nominatim listener");
    let mock_port = mock_listener.local_addr().unwrap().port();
    let mock_hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mock_times = Arc::new(std::sync::Mutex::new(Vec::<std::time::Instant>::new()));
    let mock_agents = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));

    let mock_hits_c = Arc::clone(&mock_hits);
    let mock_times_c = Arc::clone(&mock_times);
    let mock_agents_c = Arc::clone(&mock_agents);

    let mock_task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = mock_listener.accept().await else {
                break;
            };
            let hits = Arc::clone(&mock_hits_c);
            let times = Arc::clone(&mock_times_c);
            let agents = Arc::clone(&mock_agents_c);
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    return;
                }
                let raw_req = String::from_utf8_lossy(&buf[..n]).to_string();
                let req_line = raw_req.lines().next().unwrap_or("");
                let ua = raw_req
                    .lines()
                    .find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        if k.trim().eq_ignore_ascii_case("user-agent") {
                            Some(v.trim().to_string())
                        } else {
                            None
                        }
                    })
                    .unwrap_or_default();

                hits.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                times.lock().unwrap().push(std::time::Instant::now());
                agents.lock().unwrap().push(ua);

                let (status_line, json_body) = if req_line.contains("FAILCOL") {
                    ("HTTP/1.1 503 Service Unavailable", r#"{"error":"upstream down"}"#)
                } else if req_line.contains("INEXISTENTE") {
                    ("HTTP/1.1 200 OK", "[]")
                } else if req_line.contains("RATE2") {
                    (
                        "HTTP/1.1 200 OK",
                        r#"[{"lat":"15.5201","lon":"-88.0302","display_name":"Rate2, San Pedro Sula, Honduras"}]"#,
                    )
                } else {
                    (
                        "HTTP/1.1 200 OK",
                        r#"[{"lat":"15.5123","lon":"-88.0215","display_name":"Satélite, San Pedro Sula, Cortés, Honduras"}]"#,
                    )
                };

                let resp = format!(
                    "{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    status_line,
                    json_body.len(),
                    json_body
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.flush().await;
            });
        }
    });

    let mut cfg_ok = Config::from_env();
    cfg_ok.cors_allowed_origins = vec!["http://localhost:5173".to_string()];
    cfg_ok.geocode_provider_url = format!("http://127.0.0.1:{}/search", mock_port);
    cfg_ok.geocode_allowed_hosts = vec!["127.0.0.1".to_string()];
    cfg_ok.geocode_user_agent = "JANTRAR-Dispatch-Test/1.0 (+https://jantrar.local)".to_string();
    cfg_ok.geocode_allow_test_http = true;
    let addr_ok = spawn_test_server(pool.clone(), cfg_ok).await;

    let mut cfg_ssrf = Config::from_env();
    cfg_ssrf.cors_allowed_origins = vec!["http://localhost:5173".to_string()];
    cfg_ssrf.geocode_provider_url = format!("http://127.0.0.1:{}/search", mock_port);
    cfg_ssrf.geocode_allowed_hosts = vec!["nominatim.openstreetmap.org".to_string()];
    cfg_ssrf.geocode_allow_test_http = false;
    let addr_ssrf = spawn_test_server(pool.clone(), cfg_ssrf).await;

    let mut tracker = CleanupTracker::default();
    let col_sat = format!("COL. SATELITE {}", tag);
    let col_rate2 = format!("COL. RATE2 {}", tag);
    let col_miss = format!("COL. INEXISTENTE {}", tag);
    let col_fail = format!("COL. FAILCOL {}", tag);

    let outcome: Result<(), String> = async {
        let base_a = sqlx::query_scalar::<_, Uuid>("INSERT INTO bases (code, name) VALUES ($1, $2) RETURNING id")
            .bind(format!("GA{}", tag))
            .bind(format!("Geo Base A {}", tag))
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let base_b = sqlx::query_scalar::<_, Uuid>("INSERT INTO bases (code, name) VALUES ($1, $2) RETURNING id")
            .bind(format!("GB{}", tag))
            .bind(format!("Geo Base B {}", tag))
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        tracker.base_ids.extend([base_a, base_b]);

        let view_only_role = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO roles (code, name, department, hierarchy_rank, permissions, is_active) VALUES ($1, $2, 'ENSE', 40, $3, TRUE) RETURNING id",
        )
        .bind(format!("GEOVIEW{}", tag))
        .bind(format!("Geo View {}", tag))
        .bind(json!({ "can_view_coverage_map": true, "can_edit_coverage_map": false }))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        let edit_role = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO roles (code, name, department, hierarchy_rank, permissions, is_active) VALUES ($1, $2, 'ENSE', 55, $3, TRUE) RETURNING id",
        )
        .bind(format!("GEOEDIT{}", tag))
        .bind(format!("Geo Edit {}", tag))
        .bind(json!({ "can_view_coverage_map": true, "can_edit_coverage_map": true }))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.role_ids.extend([view_only_role, edit_role]);

        let pw_hash = hash_password("GeoTestPass!2026").map_err(|e| e.to_string())?;
        let u_view_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Geo Viewer', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(format!("GEOVW{}", tag))
        .bind(&pw_hash)
        .bind(view_only_role)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        let u_edit_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Geo Editor', $2, $3, FALSE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(format!("GEOED{}", tag))
        .bind(&pw_hash)
        .bind(edit_role)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.extend([u_view_id, u_edit_id]);
        tracker.usernames.extend([format!("GEOVW{}", tag), format!("GEOED{}", tag)]);

        sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2)")
            .bind(u_edit_id)
            .bind(base_a)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let (tok_view, _) = create_user_session(&pool, u_view_id, None).await.map_err(|e| e.to_string())?;
        let (tok_edit, _) = create_user_session(&pool, u_edit_id, None).await.map_err(|e| e.to_string())?;

        // 1) Sin autenticación -> 401; solo vista -> 403; base ajena -> 403
        let (st_unauth, _, _) = http_req(
            addr_ok,
            "POST",
            "/api/map/geocode",
            None,
            &[],
            Some(json!({ "colonia_name": col_sat }).to_string().as_bytes()),
        )
        .await;
        if st_unauth != StatusCode::UNAUTHORIZED {
            return Err(format!("Geocode sin sesión debió dar 401: {}", st_unauth));
        }

        let (st_vw, _, _) = http_req(
            addr_ok,
            "POST",
            "/api/map/geocode",
            Some(&tok_view),
            &[],
            Some(json!({ "colonia_name": col_sat }).to_string().as_bytes()),
        )
        .await;
        if st_vw != StatusCode::FORBIDDEN {
            return Err(format!("Geocode sin permiso can_edit_coverage_map debió dar 403: {}", st_vw));
        }

        let (st_other_base, _, _) = http_req(
            addr_ok,
            "POST",
            "/api/map/geocode",
            Some(&tok_edit),
            &[],
            Some(json!({ "colonia_name": col_sat, "base_id": base_b }).to_string().as_bytes()),
        )
        .await;
        if st_other_base != StatusCode::FORBIDDEN {
            return Err(format!("Geocode hacia base fuera de alcance debió dar 403: {}", st_other_base));
        }

        // 2) Validación anti-PII y reject_unknown_fields -> 4xx sin tocar upstream
        for bad_body in [
            json!({ "colonia_name": "Juan Perez Tel 9988-7766", "base_id": base_a }),
            json!({ "colonia_name": "Casa #4, Bloque 2, Ave 3", "base_id": base_a }),
            json!({ "colonia_name": "correo@cliente.hn", "base_id": base_a }),
            json!({ "colonia_name": "SATELITE", "url": "http://169.254.169.254/latest" }),
        ] {
            let (st_bad, _, _) = http_req(
                addr_ok,
                "POST",
                "/api/map/geocode",
                Some(&tok_edit),
                &[],
                Some(bad_body.to_string().as_bytes()),
            )
            .await;
            if st_bad.as_u16() < 400 || st_bad.as_u16() >= 500 {
                return Err(format!("Payload PII/campo extra debió rechazarse 4xx: {} body={}", st_bad, bad_body));
            }
        }
        if mock_hits.load(std::sync::atomic::Ordering::SeqCst) != 0 {
            return Err("Payloads inválidos no debieron llegar al proveedor upstream".to_string());
        }

        // 3) Protección anti-SSRF cuando geocode_allow_test_http = false -> bloquea loopback/privado antes de conectar
        let (st_ssrf, _, b_ssrf) = http_req(
            addr_ssrf,
            "POST",
            "/api/map/geocode",
            Some(&tok_edit),
            &[],
            Some(json!({ "colonia_name": col_sat, "base_id": base_a }).to_string().as_bytes()),
        )
        .await;
        if st_ssrf != StatusCode::FORBIDDEN {
            return Err(format!("Config SSRF loopback/HTTP debió bloquearse con 403: {} {}", st_ssrf, b_ssrf));
        }
        if mock_hits.load(std::sync::atomic::Ordering::SeqCst) != 0 {
            return Err("SSRF bloqueado no debió efectuar ninguna conexión TCP".to_string());
        }

        // 4) Cache miss + User-Agent identificable + Cache hit subsecuente sin tocar upstream
        let (st_hit1, _, b_hit1) = http_req(
            addr_ok,
            "POST",
            "/api/map/geocode",
            Some(&tok_edit),
            &[],
            Some(json!({ "colonia_name": col_sat, "base_id": base_a }).to_string().as_bytes()),
        )
        .await;
        if st_hit1 != StatusCode::OK {
            return Err(format!("Geocode cache miss falló: {} {}", st_hit1, b_hit1));
        }
        let v_hit1: Value = serde_json::from_str(&b_hit1).map_err(|e| e.to_string())?;
        if v_hit1["found"].as_bool() != Some(true) || v_hit1["cached"].as_bool() != Some(false) {
            return Err(format!("Respuesta miss inesperada: {}", v_hit1));
        }
        if mock_hits.load(std::sync::atomic::Ordering::SeqCst) != 1 {
            return Err("Esperado exactamente 1 hit upstream tras primer lookup".to_string());
        }
        if !mock_agents
            .lock()
            .unwrap()
            .first()
            .map(|ua| ua.contains("JANTRAR-Dispatch-Test"))
            .unwrap_or(false)
        {
            return Err("User-Agent identificable no enviado al proveedor".to_string());
        }

        let (st_hit2, _, b_hit2) = http_req(
            addr_ok,
            "POST",
            "/api/map/geocode",
            Some(&tok_edit),
            &[],
            Some(json!({ "colonia_name": col_sat, "base_id": base_a }).to_string().as_bytes()),
        )
        .await;
        if st_hit2 != StatusCode::OK {
            return Err(format!("Geocode cache hit falló: {} {}", st_hit2, b_hit2));
        }
        let v_hit2: Value = serde_json::from_str(&b_hit2).map_err(|e| e.to_string())?;
        if v_hit2["cached"].as_bool() != Some(true) || mock_hits.load(std::sync::atomic::Ordering::SeqCst) != 1 {
            return Err(format!("Segundo lookup debió servirse de caché sin hit upstream: {}", v_hit2));
        }

        // 5) Single-flight concurrente + Rate limiting global (<= 1 req/s => >= 1000ms entre hit 1 y hit 2)
        let body_r2 = json!({ "colonia_name": col_rate2, "base_id": base_a }).to_string();
        let (r_conc1, r_conc2) = tokio::join!(
            http_req(addr_ok, "POST", "/api/map/geocode", Some(&tok_edit), &[], Some(body_r2.as_bytes())),
            http_req(addr_ok, "POST", "/api/map/geocode", Some(&tok_edit), &[], Some(body_r2.as_bytes())),
        );
        if r_conc1.0 != StatusCode::OK || r_conc2.0 != StatusCode::OK {
            return Err(format!("Single-flight concurrente falló: {} / {}", r_conc1.0, r_conc2.0));
        }
        if mock_hits.load(std::sync::atomic::Ordering::SeqCst) != 2 {
            return Err(format!(
                "Single-flight debió coalescer llamadas concurrentes en 1 hit upstream (total={})",
                mock_hits.load(std::sync::atomic::Ordering::SeqCst)
            ));
        }
        {
            let times = mock_times.lock().unwrap();
            let gap = times[1].duration_since(times[0]);
            if gap.as_millis() < 950 {
                return Err(format!("Rate limiter upstream no respetó intervalo ~1s: {}ms", gap.as_millis()));
            }
        }

        // 6) Caché negativa (found = false)
        let body_miss = json!({ "colonia_name": col_miss, "base_id": base_a }).to_string();
        let (st_m1, _, b_m1) = http_req(addr_ok, "POST", "/api/map/geocode", Some(&tok_edit), &[], Some(body_miss.as_bytes())).await;
        let (st_m2, _, b_m2) = http_req(addr_ok, "POST", "/api/map/geocode", Some(&tok_edit), &[], Some(body_miss.as_bytes())).await;
        if st_m1 != StatusCode::OK || st_m2 != StatusCode::OK {
            return Err(format!("Caché negativa falló: {} / {}", st_m1, st_m2));
        }
        let vm1: Value = serde_json::from_str(&b_m1).unwrap();
        let vm2: Value = serde_json::from_str(&b_m2).unwrap();
        if vm1["found"].as_bool() != Some(false)
            || vm1["cached"].as_bool() != Some(false)
            || vm2["found"].as_bool() != Some(false)
            || vm2["cached"].as_bool() != Some(true)
            || mock_hits.load(std::sync::atomic::Ordering::SeqCst) != 3
        {
            return Err(format!("Caché negativa no reutilizó resultado sin golpear upstream: {} / {}", vm1, vm2));
        }

        // 7) Error upstream NO se cachea ni filtra URL/puerto interno
        let (st_fail, _, b_fail) = http_req(
            addr_ok,
            "POST",
            "/api/map/geocode",
            Some(&tok_edit),
            &[],
            Some(json!({ "colonia_name": col_fail, "base_id": base_a }).to_string().as_bytes()),
        )
        .await;
        if st_fail != StatusCode::BAD_GATEWAY {
            return Err(format!("Falla upstream debió dar 502 Bad Gateway: {} {}", st_fail, b_fail));
        }
        if b_fail.contains("127.0.0.1") || b_fail.contains(&mock_port.to_string()) {
            return Err(format!("Error geocodificador filtró host/puerto interno: {}", b_fail));
        }

        Ok(())
    }
    .await;

    mock_task.abort();
    let _ = sqlx::query("DELETE FROM geocode_cache WHERE colonia_normalized LIKE $1")
        .bind(format!("%{}%", tag))
        .execute(&pool)
        .await;
    tracker.cleanup(&pool).await;
    if let Err(e) = outcome {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn map_order_type_filters_auto_sectorization_and_point_locator() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let mut cfg = Config::from_env();
    cfg.cors_allowed_origins = vec!["http://localhost:5173".to_string()];
    let addr = spawn_test_server(pool.clone(), cfg).await;
    let mut tracker = CleanupTracker::default();

    let col_in_a = format!("COL_MAPA_IN_{}", tag);
    let col_far_a = format!("COL_MAPA_FAR_{}", tag);
    let col_other_b = format!("COL_MAPA_B_{}", tag);
    let col_null_base = format!("COL_MAPA_NULL_{}", tag);
    let ot_rep = format!("AVERIA_MAP_{}", tag);
    let ot_inst = format!("INSTAL_MAP_{}", tag);
    let cust_prefix = format!("MP{}", tag);

    let outcome: Result<(), String> = async {
        let base_a = sqlx::query_scalar::<_, Uuid>("INSERT INTO bases (code, name) VALUES ($1, $2) RETURNING id")
            .bind(format!("MA{}", tag))
            .bind(format!("Map Base A {}", tag))
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let base_b = sqlx::query_scalar::<_, Uuid>("INSERT INTO bases (code, name) VALUES ($1, $2) RETURNING id")
            .bind(format!("MB{}", tag))
            .bind(format!("Map Base B {}", tag))
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        tracker.base_ids.extend([base_a, base_b]);

        let role_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO roles (code, name, department, hierarchy_rank, permissions, is_active) VALUES ($1, $2, 'ENSE', 55, $3, TRUE) RETURNING id",
        )
        .bind(format!("MAPROLE{}", tag))
        .bind(format!("Map Role {}", tag))
        .bind(json!({ "can_view_coverage_map": true, "can_edit_coverage_map": true }))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.role_ids.push(role_id);

        let pw_hash = hash_password("MapTestPass!2026").map_err(|e| e.to_string())?;
        let user_a_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Map User A', $2, $3, FALSE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(format!("MAPUA{}", tag))
        .bind(&pw_hash)
        .bind(role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        let user_b_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Map User B', $2, $3, FALSE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(format!("MAPUB{}", tag))
        .bind(&pw_hash)
        .bind(role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.extend([user_a_id, user_b_id]);
        tracker.usernames.extend([format!("MAPUA{}", tag), format!("MAPUB{}", tag)]);

        sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2), ($3, $4)")
            .bind(user_a_id)
            .bind(base_a)
            .bind(user_b_id)
            .bind(base_b)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query(
            "INSERT INTO order_type_configs (name, is_ense_applicable, operation_category) VALUES ($1, TRUE, 'REPARACION'), ($2, TRUE, 'INSTALACION')",
        )
        .bind(&ot_rep)
        .bind(&ot_inst)
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

        // Pines geolocalizados previos a crear el sector poligonal (incluyendo un pin sin base asignada para validar no-NULL en include_pin)
        sqlx::query(
            "INSERT INTO colonia_locations (colonia_name, base_id, latitude, longitude, source) VALUES ($1, $2, 15.5050, -87.9720, 'MANUAL'), ($3, $2, 15.5250, -87.9720, 'MANUAL'), ($4, $5, 15.5060, -87.9710, 'MANUAL'), ($6, NULL, 15.5350, -87.9750, 'NOMINATIM')",
        )
        .bind(&col_in_a)
        .bind(base_a)
        .bind(&col_far_a)
        .bind(&col_other_b)
        .bind(base_b)
        .bind(&col_null_base)
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

        // Ordenes de prueba (1 reparacion abierta dentro, 1 instalacion dentro, 1 reparacion en colonia B ajena)
        let wo_rep_in = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, colonia, address_detail, order_type, jireh_official_status, source_system, resolved_tab, priority_level, origin_registered_at) VALUES ($1, '000000001', 'Cliente Reparacion', $2, $3, 'Casa Verde', $4, 'PENDIENTE', 'JIREH_SPS', 'ABIERTA', 3, NOW()) RETURNING id",
        )
        .bind(format!("{}R1", cust_prefix))
        .bind(base_a)
        .bind(&col_in_a)
        .bind(&ot_rep)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;

        let _wo_inst_in = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, colonia, address_detail, order_type, jireh_official_status, source_system, resolved_tab, priority_level, origin_registered_at) VALUES ($1, '000000002', 'Cliente Instalacion', $2, $3, 'Casa Azul', $4, 'PENDIENTE', 'JIREH_SPS', 'ABIERTA', 3, NOW()) RETURNING id",
        )
        .bind(format!("{}I1", cust_prefix))
        .bind(base_a)
        .bind(&col_in_a)
        .bind(&ot_inst)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;

        let _wo_b = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, colonia, order_type, jireh_official_status, source_system, resolved_tab, priority_level, origin_registered_at) VALUES ($1, '000000003', 'Cliente Base B', $2, $3, $4, 'PENDIENTE', 'JIREH_SPS', 'ABIERTA', 3, NOW()) RETURNING id",
        )
        .bind(format!("{}B1", cust_prefix))
        .bind(base_b)
        .bind(&col_other_b)
        .bind(&ot_rep)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;

        let (tok_a, _) = create_user_session(&pool, user_a_id, None).await.map_err(|e| e.to_string())?;
        let (tok_b, _) = create_user_session(&pool, user_b_id, None).await.map_err(|e| e.to_string())?;

        // 1) Crear sector poligonal -> debe auto-sectorizar col_in_a y sus OTs en Base A
        let sec_name = format!("SEC_MAP_{}", tag);
        let poly = json!({
            "type": "Polygon",
            "coordinates": [[
                [-87.9800, 15.5000],
                [-87.9650, 15.5000],
                [-87.9650, 15.5120],
                [-87.9800, 15.5120],
                [-87.9800, 15.5000]
            ]]
        });
        let (st_sec, _, b_sec) = http_req(
            addr,
            "POST",
            "/api/sectors",
            Some(&tok_a),
            &[],
            Some(
                json!({
                    "name": sec_name,
                    "base_id": base_a,
                    "polygon_geojson": poly,
                    "auto_assign_pins": true
                })
                .to_string()
                .as_bytes(),
            ),
        )
        .await;
        if st_sec != StatusCode::OK {
            return Err(format!("POST /api/sectors falló: {} {}", st_sec, b_sec));
        }
        let sec_json: Value = serde_json::from_str(&b_sec).map_err(|e| e.to_string())?;
        if sec_json["colonias_count"].as_i64() != Some(1) {
            return Err(format!("create_sector debió auto-sectorizar 1 colonia dentro del polígono: {}", sec_json));
        }

        // 2) GET /api/map/overview filtrado por operation_categories=REPARACION -> solo 1 OT en col_in_a y sector
        let (st_ov, _, b_ov) = http_req(
            addr,
            "GET",
            "/api/map/overview?status_scope=OPEN&operation_categories=REPARACION",
            Some(&tok_a),
            &[],
            None,
        )
        .await;
        if st_ov != StatusCode::OK {
            return Err(format!("GET /api/map/overview falló: {} {}", st_ov, b_ov));
        }
        let ov_json: Value = serde_json::from_str(&b_ov).map_err(|e| e.to_string())?;
        let sec_entry = ov_json["sectors"]
            .as_array()
            .and_then(|arr| arr.iter().find(|s| s["name"].as_str() == Some(sec_name.as_str())))
            .ok_or_else(|| format!("Sector no aparece en map/overview: {}", ov_json))?;
        if sec_entry["total_orders"].as_i64() != Some(1) {
            return Err(format!("Filtro operation_categories=REPARACION debió dejar 1 OT en sector: {}", sec_entry));
        }
        let pins = ov_json["colonia_pins"]
            .as_array()
            .ok_or("colonia_pins faltante en map/overview")?;
        if pins
            .iter()
            .any(|p| p["colonia_name"].as_str() == Some(col_null_base.as_str()))
        {
            return Err(format!(
                "Usuario restringido por base no debe ver pin sin base asignada: {}",
                ov_json
            ));
        }

        // 3) GET /api/map/locate-point -> detecta sector, calcula distancias y aisla por base
        let (st_loc_unauth, _, _) = http_req(addr, "GET", "/api/map/locate-point?lat=15.5050&lng=-87.9720", None, &[], None).await;
        if st_loc_unauth != StatusCode::UNAUTHORIZED {
            return Err(format!("locate-point sin sesión debió dar 401: {}", st_loc_unauth));
        }

        let (st_loc_a, _, b_loc_a) = http_req(
            addr,
            "GET",
            &format!("/api/map/locate-point?lat=15.5050&lng=-87.9720&order_types={}", ot_rep),
            Some(&tok_a),
            &[],
            None,
        )
        .await;
        if st_loc_a != StatusCode::OK {
            return Err(format!("GET /api/map/locate-point A falló: {} {}", st_loc_a, b_loc_a));
        }
        let loc_a: Value = serde_json::from_str(&b_loc_a).map_err(|e| e.to_string())?;
        if loc_a["matched_sector"]["name"].as_str() != Some(sec_name.as_str()) {
            return Err(format!("locate-point debió detectar sector poligonal {}: {}", sec_name, loc_a));
        }
        let orders_a = loc_a["nearby_orders"].as_array().ok_or("nearby_orders faltante")?;
        if orders_a.len() != 1 || orders_a[0]["id"].as_str() != Some(&wo_rep_in.to_string()) {
            return Err(format!("nearby_orders filtrado por {} debió retornar solo wo_rep_in: {}", ot_rep, loc_a));
        }

        // Usuario de Base B no puede ver el sector ni las ordenes de Base A en el mismo punto GPS
        let (st_loc_b, _, b_loc_b) = http_req(
            addr,
            "GET",
            "/api/map/locate-point?lat=15.5050&lng=-87.9720",
            Some(&tok_b),
            &[],
            None,
        )
        .await;
        if st_loc_b != StatusCode::OK {
            return Err(format!("GET /api/map/locate-point B falló: {} {}", st_loc_b, b_loc_b));
        }
        let loc_b: Value = serde_json::from_str(&b_loc_b).map_err(|e| e.to_string())?;
        if !loc_b["matched_sector"].is_null() {
            return Err(format!("Usuario de Base B no debe ver matched_sector de Base A: {}", loc_b));
        }
        let orders_b = loc_b["nearby_orders"].as_array().ok_or("nearby_orders B faltante")?;
        if orders_b.iter().any(|o| o["id"].as_str() == Some(&wo_rep_in.to_string())) {
            return Err(format!("Usuario de Base B no debe ver órdenes de Base A: {}", loc_b));
        }

        Ok(())
    }
    .await;

    let _ = sqlx::query("DELETE FROM work_orders WHERE customer_code LIKE $1")
        .bind(format!("{}%", cust_prefix))
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM jireh_colonia_sectors WHERE UPPER(TRIM(colonia_name)) = ANY($1)")
        .bind(vec![col_in_a.clone(), col_far_a.clone(), col_other_b.clone(), col_null_base.clone()])
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM colonia_locations WHERE UPPER(TRIM(colonia_name)) = ANY($1)")
        .bind(vec![col_in_a, col_far_a, col_other_b, col_null_base])
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM sectors WHERE name = $1")
        .bind(format!("SEC_MAP_{}", tag))
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM order_type_configs WHERE name = ANY($1)")
        .bind(vec![ot_rep, ot_inst])
        .execute(&pool)
        .await;
    tracker.cleanup(&pool).await;
    if let Err(e) = outcome {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn oleada5_blk0_optimistic_concurrency_and_state_locks() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let mut cfg = Config::from_env();
    cfg.cors_allowed_origins = vec!["http://localhost:5173".to_string()];
    let addr = spawn_test_server(pool.clone(), cfg).await;
    let mut tracker = CleanupTracker::default();

    let cust_prefix = format!("C5{}", tag);
    let mct_code = format!("MCT5_{}", tag);
    let branch_code = format!("B5{}", tag);
    let prev_code_a = format!("PRVA_{}", tag);
    let prev_code_b = format!("PRVB_{}", tag);

    let outcome: Result<(), String> = async {
        let base_a = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO bases (code, name) VALUES ($1, $2) RETURNING id",
        )
        .bind(&branch_code)
        .bind(format!("Blk0 Base {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.base_ids.push(base_a);

        sqlx::query(
            "INSERT INTO jireh_base_mappings (source_system, jireh_branch_name, base_id) VALUES ('JIREH_SPS', $1, $2) ON CONFLICT (source_system, jireh_branch_name) DO UPDATE SET base_id = EXCLUDED.base_id",
        )
        .bind(&branch_code)
        .bind(base_a)
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

        let role_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO roles (code, name, department, hierarchy_rank, permissions, is_active) VALUES ($1, $2, 'ENSE', 100, $3, TRUE) RETURNING id",
        )
        .bind(format!("R5{}", tag))
        .bind(format!("Blk0 Role {}", tag))
        .bind(json!({
            "can_view_orders": true,
            "can_manage_schedule": true,
            "can_delete_orders": true,
            "can_move_out_of_ense": true,
            "can_view_dashboard_warranties": true,
            "can_view_import": true,
            "can_import_orders": true
        }))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.role_ids.push(role_id);

        let pw_hash = hash_password("Blk0Conc!2026").map_err(|e| e.to_string())?;
        let u1_name = format!("BLKA{}", tag);
        let u2_name = format!("BLKB{}", tag);
        let u1_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Blk0 User 1', $2, $3, FALSE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&u1_name)
        .bind(&pw_hash)
        .bind(role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        let u2_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Blk0 User 2', $2, $3, FALSE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&u2_name)
        .bind(&pw_hash)
        .bind(role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.extend([u1_id, u2_id]);
        tracker.usernames.extend([u1_name, u2_name]);

        sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2), ($3, $2)")
            .bind(u1_id)
            .bind(base_a)
            .bind(u2_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let tech_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO technicians (code, full_name, base_id, is_active) VALUES ($1, $2, $3, TRUE) RETURNING id",
        )
        .bind(format!("T5{}", tag))
        .bind(format!("Tech Blk0 {}", tag))
        .bind(base_a)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.tech_ids.push(tech_id);

        sqlx::query(
            "INSERT INTO mct_tracking_statuses (code, name, color_hex) VALUES ($1, $2, '#3366FF') ON CONFLICT (code) DO NOTHING",
        )
        .bind(&mct_code)
        .bind(format!("Estado Blk0 {}", tag))
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

        let (tok1, _) = create_user_session(&pool, u1_id, None).await.map_err(|e| e.to_string())?;
        let (tok2, _) = create_user_session(&pool, u2_id, None).await.map_err(|e| e.to_string())?;

        let insert_wo = |suffix: &str, excluded: bool| {
            let pool = pool.clone();
            let code = format!("{}{}", cust_prefix, suffix);
            async move {
                sqlx::query_scalar::<_, Uuid>(
                    "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, order_type, source_system, resolved_tab, priority_level, is_excluded_from_ense, origin_registered_at) VALUES ($1, '000000001', 'Cliente Blk0', $2, 'REPARACION', 'JIREH_SPS', 'ABIERTA', 3, $3, NOW()) RETURNING id",
                )
                .bind(code)
                .bind(base_a)
                .bind(excluded)
                .fetch_one(&pool)
                .await
                .map_err(|e| e.to_string())
            }
        };

        let wo1 = insert_wo("A", false).await?;
        let wo2 = insert_wo("B", false).await?;
        let wo3 = insert_wo("C", false).await?;
        let wo_exc = insert_wo("X", true).await?;
        let today = Utc::now().date_naive();

        // 1) Sin expected_version(s) / expected_count / expected_snapshot_hash -> 428 PRECONDITION_REQUIRED (sin evasión)
        let missing_cases = vec![
            ("POST", "/api/orders/batch-schedule".to_string(), Some(json!({ "order_ids": [wo1], "scheduled_date": today, "scheduled_technician_id": tech_id, "notes": "Sin version" }))),
            ("POST", "/api/orders/batch-unassign".to_string(), Some(json!({ "order_ids": [wo1], "notes": "Sin version" }))),
            ("POST", "/api/orders/batch-exclude-ense".to_string(), Some(json!({ "order_ids": [wo1], "reason": "Sin version", "exclude": true }))),
            ("POST", "/api/orders/batch-priority".to_string(), Some(json!({ "order_ids": [wo1], "priority_level": 2 }))),
            ("POST", format!("/api/orders/{}/logs", wo1), Some(json!({ "notes": "Mutación sin version", "mct_status_code": mct_code }))),
            ("PUT", format!("/api/orders/{}/mct-status", wo1), Some(json!({ "mct_status_code": mct_code, "notes": "Sin version" }))),
            ("PUT", format!("/api/orders/{}/priority", wo1), Some(json!({ "priority_level": 2 }))),
            ("DELETE", format!("/api/orders/{}", wo1), None),
            ("POST", "/api/orders/batch-delete".to_string(), Some(json!({ "order_ids": [wo1] }))),
            ("POST", "/api/orders/delete-all-excluded".to_string(), None),
            ("POST", "/api/orders/delete-all-excluded".to_string(), Some(json!({}))),
            ("POST", "/api/orders/delete-all-excluded".to_string(), Some(json!({ "expected_count": 1 }))),
            ("POST", "/api/orders/delete-all-excluded".to_string(), Some(json!({ "expected_count": 1, "expected_snapshot_hash": "   " }))),
            ("PUT", format!("/api/orders/{}/warranty-audit", wo1), Some(json!({ "audit_status": "CONFIRMADA" }))),
            ("POST", "/api/orders/outside-ense-requests".to_string(), Some(json!({ "order_ids": [wo1], "reason": "Sin version" }))),
        ];

        for (method, path, body_opt) in missing_cases {
            let payload_str = body_opt.map(|b| b.to_string());
            let hdrs: Vec<(&str, &str)> = if payload_str.is_some() {
                vec![("Content-Type", "application/json")]
            } else {
                vec![]
            };
            let (st, _, b) = http_req(
                addr,
                method,
                &path,
                Some(&tok1),
                &hdrs,
                payload_str.as_deref().map(str::as_bytes),
            )
            .await;
            if st != StatusCode::PRECONDITION_REQUIRED {
                return Err(format!("{} {} sin versión debió retornar 428, llegó {}: {}", method, path, st, b));
            }
        }

        let mk_preview_item = |cust: &str| {
            json!({
                "customer_code": cust,
                "sucursal": branch_code,
                "customer_name": "Preview Test",
                "order_type": "OTRO_NO_ENSE",
                "sequential": "000000999",
                "source_system": "JIREH_SPS"
            })
        };
        for preview_path in ["/api/orders/exclude-preview", "/api/orders/request-exclude-preview"] {
            let body = json!({
                "orders": [mk_preview_item(&prev_code_a)],
                "reason": "Sin expected_versions"
            })
            .to_string();
            let (st, _, b) = http_req(
                addr,
                "POST",
                preview_path,
                Some(&tok1),
                &[("Content-Type", "application/json")],
                Some(body.as_bytes()),
            )
            .await;
            if st != StatusCode::PRECONDITION_REQUIRED {
                return Err(format!("{} sin expected_versions debió retornar 428, llegó {}: {}", preview_path, st, b));
            }
        }

        // Comentario puro append-only en /logs sin expected_version SÍ es permitido (200)
        let (st_comm, _, b_comm) = http_req(
            addr,
            "POST",
            &format!("/api/orders/{}/logs", wo1),
            Some(&tok1),
            &[("Content-Type", "application/json")],
            Some(json!({ "notes": "Seguimiento append-only" }).to_string().as_bytes()),
        )
        .await;
        if st_comm != StatusCode::OK {
            return Err(format!("POST /logs comentario append-only falló: {} {}", st_comm, b_comm));
        }

        // 2) Auditoría de garantías: control de versión + incremento en solo-nota + rechazo 409 obsoleto
        let (st_wa1, _, b_wa1) = http_req(
            addr,
            "PUT",
            &format!("/api/orders/{}/warranty-audit", wo1),
            Some(&tok1),
            &[("Content-Type", "application/json")],
            Some(json!({ "audit_status": "CONFIRMADA", "notes": "V1", "expected_version": 1 }).to_string().as_bytes()),
        )
        .await;
        if st_wa1 != StatusCode::OK {
            return Err(format!("warranty-audit V1 falló: {} {}", st_wa1, b_wa1));
        }
        let wa1: Value = serde_json::from_str(&b_wa1).map_err(|e| e.to_string())?;
        if wa1["version"].as_i64() != Some(2) {
            return Err(format!("warranty-audit V1 debió retornar version=2: {}", wa1));
        }

        let (st_wa_stale, _, b_wa_stale) = http_req(
            addr,
            "PUT",
            &format!("/api/orders/{}/warranty-audit", wo1),
            Some(&tok2),
            &[("Content-Type", "application/json")],
            Some(json!({ "audit_status": "NO_APLICA", "expected_version": 1 }).to_string().as_bytes()),
        )
        .await;
        if st_wa_stale != StatusCode::CONFLICT {
            return Err(format!("warranty-audit con versión obsoleta debió dar 409: {} {}", st_wa_stale, b_wa_stale));
        }

        let (st_wa2, _, b_wa2) = http_req(
            addr,
            "PUT",
            &format!("/api/orders/{}/warranty-audit", wo1),
            Some(&tok1),
            &[("Content-Type", "application/json")],
            Some(json!({ "audit_status": "CONFIRMADA", "notes": "V2 solo nota", "expected_version": 2 }).to_string().as_bytes()),
        )
        .await;
        if st_wa2 != StatusCode::OK {
            return Err(format!("warranty-audit solo nota falló: {} {}", st_wa2, b_wa2));
        }
        let wa2: Value = serde_json::from_str(&b_wa2).map_err(|e| e.to_string())?;
        if wa2["version"].as_i64() != Some(3) {
            return Err(format!("warranty-audit solo nota debió retornar version=3: {}", wa2));
        }

        // 3) Delete / Batch delete parcial atómico / Delete-all-excluded con snapshot count
        let (st_del_stale, _, _) = http_req(
            addr,
            "DELETE",
            &format!("/api/orders/{}?expected_version=1", wo1),
            Some(&tok2),
            &[],
            None,
        )
        .await;
        if st_del_stale != StatusCode::CONFLICT {
            return Err(format!("DELETE individual obsoleto debió dar 409: {}", st_del_stale));
        }

        let (st_bdel_part, _, b_bdel_part) = http_req(
            addr,
            "POST",
            "/api/orders/batch-delete",
            Some(&tok1),
            &[("Content-Type", "application/json")],
            Some(
                json!({
                    "order_ids": [wo1, wo2],
                    "expected_versions": {
                        wo1.to_string(): 1,
                        wo2.to_string(): 1
                    }
                })
                .to_string()
                .as_bytes(),
            ),
        )
        .await;
        if st_bdel_part != StatusCode::CONFLICT {
            return Err(format!("batch-delete con conflicto parcial debió dar 409: {} {}", st_bdel_part, b_bdel_part));
        }
        let still_both: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM work_orders WHERE id = ANY($1)",
        )
        .bind(vec![wo1, wo2])
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        if still_both != 2 {
            return Err(format!("batch-delete con conflicto parcial borró {} orden(es) sin rollback!", 2 - still_both));
        }

        // 3b) delete-all-excluded con snapshot hash: rechazar cambio de conteo, swap con MISMO conteo, y versión mutada en sitio
        let (st_exc_list1, _, b_exc_list1) = http_req(
            addr,
            "GET",
            "/api/orders?tab=fuera_ense",
            Some(&tok1),
            &[],
            None,
        )
        .await;
        if st_exc_list1 != StatusCode::OK {
            return Err(format!("GET fuera_ense falló: {} {}", st_exc_list1, b_exc_list1));
        }
        let exc_list1: Value = serde_json::from_str(&b_exc_list1).map_err(|e| e.to_string())?;
        let snap_count1 = exc_list1["excluded_scope_count"].as_i64().unwrap_or(-1);
        let snap_hash1 = exc_list1["excluded_snapshot_hash"].as_str().unwrap_or("").to_string();
        if snap_count1 != 1 || snap_hash1.len() != 64 {
            return Err(format!("Snapshot fuera_ense inicial inesperado: count={} hash={}", snap_count1, snap_hash1));
        }

        let (st_dae_stale, _, _) = http_req(
            addr,
            "POST",
            "/api/orders/delete-all-excluded",
            Some(&tok1),
            &[("Content-Type", "application/json")],
            Some(json!({ "expected_count": 99, "expected_snapshot_hash": snap_hash1 }).to_string().as_bytes()),
        )
        .await;
        if st_dae_stale != StatusCode::CONFLICT {
            return Err(format!("delete-all-excluded con conteo obsoleto debió dar 409: {}", st_dae_stale));
        }

        // Swap concurrente manteniendo exactamente count=1 (reemplazar wo_exc por wo_exc_swap)
        let wo_exc_swap = insert_wo("Y", true).await?;
        sqlx::query("DELETE FROM work_orders WHERE id = $1")
            .bind(wo_exc)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let (st_dae_swap, _, b_dae_swap) = http_req(
            addr,
            "POST",
            "/api/orders/delete-all-excluded",
            Some(&tok1),
            &[("Content-Type", "application/json")],
            Some(json!({ "expected_count": 1, "expected_snapshot_hash": snap_hash1 }).to_string().as_bytes()),
        )
        .await;
        if st_dae_swap != StatusCode::CONFLICT {
            return Err(format!("delete-all-excluded tras swap con mismo conteo (1==1) debió dar 409: {} {}", st_dae_swap, b_dae_swap));
        }
        let swap_still_there: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM work_orders WHERE id = $1")
            .bind(wo_exc_swap)
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        if swap_still_there != 1 {
            return Err("delete-all-excluded borró la orden reemplazada pese a mismatch de hash!".to_string());
        }

        // Obtener snap2 (sobre wo_exc_swap v1) y mutar version en sitio manteniendo mismo ID y mismo conteo=1
        let (_, _, b_exc_list2) = http_req(addr, "GET", "/api/orders?tab=fuera_ense", Some(&tok1), &[], None).await;
        let exc_list2: Value = serde_json::from_str(&b_exc_list2).map_err(|e| e.to_string())?;
        let snap_hash2 = exc_list2["excluded_snapshot_hash"].as_str().unwrap_or("").to_string();
        sqlx::query("UPDATE work_orders SET version = version + 1 WHERE id = $1")
            .bind(wo_exc_swap)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let (st_dae_ver, _, b_dae_ver) = http_req(
            addr,
            "POST",
            "/api/orders/delete-all-excluded",
            Some(&tok1),
            &[("Content-Type", "application/json")],
            Some(json!({ "expected_count": 1, "expected_snapshot_hash": snap_hash2 }).to_string().as_bytes()),
        )
        .await;
        if st_dae_ver != StatusCode::CONFLICT {
            return Err(format!("delete-all-excluded tras bump de versión con mismo ID y conteo debió dar 409: {} {}", st_dae_ver, b_dae_ver));
        }

        // Snapshot fresco exacto sí vacía
        let (_, _, b_exc_list3) = http_req(addr, "GET", "/api/orders?tab=fuera_ense", Some(&tok1), &[], None).await;
        let exc_list3: Value = serde_json::from_str(&b_exc_list3).map_err(|e| e.to_string())?;
        let snap_hash3 = exc_list3["excluded_snapshot_hash"].as_str().unwrap_or("").to_string();
        let (st_dae_ok, _, b_dae_ok) = http_req(
            addr,
            "POST",
            "/api/orders/delete-all-excluded",
            Some(&tok1),
            &[("Content-Type", "application/json")],
            Some(json!({ "expected_count": 1, "expected_snapshot_hash": snap_hash3 }).to_string().as_bytes()),
        )
        .await;
        if st_dae_ok != StatusCode::OK {
            return Err(format!("delete-all-excluded con snapshot fresco exacto falló: {} {}", st_dae_ok, b_dae_ok));
        }

        // 4) Flujo Outside ENSE: carrera creación, revisión con OT obsoleta, y carrera approve vs cancel
        let req_create_body = json!({
            "order_ids": [wo2],
            "reason": "Solicitud concurrente",
            "expected_versions": { wo2.to_string(): 1 }
        })
        .to_string();
        let ((sc_c1, _, _), (sc_c2, _, _)) = tokio::join!(
            http_req(addr, "POST", "/api/orders/outside-ense-requests", Some(&tok1), &[("Content-Type", "application/json")], Some(req_create_body.as_bytes())),
            http_req(addr, "POST", "/api/orders/outside-ense-requests", Some(&tok2), &[("Content-Type", "application/json")], Some(req_create_body.as_bytes())),
        );
        if [sc_c1, sc_c2].iter().filter(|&&s| s == StatusCode::OK).count() != 1
            || [sc_c1, sc_c2].iter().filter(|&&s| s == StatusCode::CONFLICT).count() != 1
        {
            return Err(format!("Carrera create outside-ense debió dar 1x200 y 1x409: {:?} vs {:?}", sc_c1, sc_c2));
        }

        let req_wo2_id: Uuid = sqlx::query_scalar(
            "SELECT id FROM outside_ense_requests WHERE work_order_id = $1 AND status = 'PENDING'",
        )
        .bind(wo2)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;

        let (st_app_428, _, _) = http_req(
            addr,
            "POST",
            &format!("/api/orders/outside-ense-requests/{}/approve", req_wo2_id),
            Some(&tok1),
            &[("Content-Type", "application/json")],
            Some(json!({ "note": "Sin version" }).to_string().as_bytes()),
        )
        .await;
        if st_app_428 != StatusCode::PRECONDITION_REQUIRED {
            return Err(format!("approve sin expected_order_version debió dar 428: {}", st_app_428));
        }
        let (st_bapp_428, _, _) = http_req(
            addr,
            "POST",
            "/api/orders/outside-ense-requests/batch-review",
            Some(&tok1),
            &[("Content-Type", "application/json")],
            Some(json!({ "request_ids": [req_wo2_id], "decision": "APPROVE" }).to_string().as_bytes()),
        )
        .await;
        if st_bapp_428 != StatusCode::PRECONDITION_REQUIRED {
            return Err(format!("batch-review APPROVE sin expected_order_versions debió dar 428: {}", st_bapp_428));
        }

        let (st_prio, _, b_prio) = http_req(
            addr,
            "PUT",
            &format!("/api/orders/{}/priority", wo2),
            Some(&tok1),
            &[("Content-Type", "application/json")],
            Some(json!({ "priority_level": 1, "expected_version": 1 }).to_string().as_bytes()),
        )
        .await;
        if st_prio != StatusCode::OK {
            return Err(format!("priority update falló: {} {}", st_prio, b_prio));
        }
        let (st_app_stale, _, _) = http_req(
            addr,
            "POST",
            &format!("/api/orders/outside-ense-requests/{}/approve", req_wo2_id),
            Some(&tok2),
            &[("Content-Type", "application/json")],
            Some(json!({ "expected_order_version": 1 }).to_string().as_bytes()),
        )
        .await;
        if st_app_stale != StatusCode::CONFLICT {
            return Err(format!("approve con OT modificada debió dar 409: {}", st_app_stale));
        }

        let (st_c3, _, _) = http_req(
            addr,
            "POST",
            "/api/orders/outside-ense-requests",
            Some(&tok1),
            &[("Content-Type", "application/json")],
            Some(json!({ "order_ids": [wo3], "reason": "Race approve vs cancel", "expected_versions": { wo3.to_string(): 1 } }).to_string().as_bytes()),
        )
        .await;
        if st_c3 != StatusCode::OK {
            return Err(format!("create outside-ense wo3 falló: {}", st_c3));
        }
        let req_wo3_id: Uuid = sqlx::query_scalar(
            "SELECT id FROM outside_ense_requests WHERE work_order_id = $1 AND status = 'PENDING'",
        )
        .bind(wo3)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;

        let app_url3 = format!("/api/orders/outside-ense-requests/{}/approve", req_wo3_id);
        let can_url3 = format!("/api/orders/outside-ense-requests/{}/cancel", req_wo3_id);
        let app_body3 = json!({ "expected_order_version": 1 }).to_string();
        let ((sc_r1, _, _), (sc_r2, _, _)) = tokio::join!(
            http_req(addr, "POST", &app_url3, Some(&tok2), &[("Content-Type", "application/json")], Some(app_body3.as_bytes())),
            http_req(addr, "POST", &can_url3, Some(&tok1), &[], None),
        );
        if [sc_r1, sc_r2].iter().filter(|&&s| s == StatusCode::OK).count() != 1
            || [sc_r1, sc_r2].iter().filter(|&&s| s == StatusCode::CONFLICT).count() != 1
        {
            return Err(format!("Carrera approve vs cancel debió dar 1x200 y 1x409: {:?} vs {:?}", sc_r1, sc_r2));
        }

        let (st_rej1, _, b_rej1) = http_req(
            addr,
            "POST",
            &format!("/api/orders/outside-ense-requests/{}/reject", req_wo2_id),
            Some(&tok2),
            &[("Content-Type", "application/json")],
            Some(json!({ "note": "Rechazo atómico" }).to_string().as_bytes()),
        )
        .await;
        if st_rej1 != StatusCode::OK {
            return Err(format!("Primer reject debió dar 200: {} {}", st_rej1, b_rej1));
        }
        let (st_rej2, _, _) = http_req(
            addr,
            "POST",
            &format!("/api/orders/outside-ense-requests/{}/reject", req_wo2_id),
            Some(&tok1),
            &[("Content-Type", "application/json")],
            Some(json!({ "note": "Segundo reject" }).to_string().as_bytes()),
        )
        .await;
        if st_rej2 != StatusCode::CONFLICT {
            return Err(format!("Segundo reject debió dar 409 CONFLICT: {}", st_rej2));
        }

        // 5) Carrera simultánea en exclude-preview y request-exclude-preview
        let prev_body_a = json!({
            "orders": [mk_preview_item(&prev_code_a)],
            "reason": "Carrera preview A",
            "expected_versions": {}
        })
        .to_string();
        let ((sp_a1, _, _), (sp_a2, _, _)) = tokio::join!(
            http_req(addr, "POST", "/api/orders/exclude-preview", Some(&tok1), &[("Content-Type", "application/json")], Some(prev_body_a.as_bytes())),
            http_req(addr, "POST", "/api/orders/exclude-preview", Some(&tok2), &[("Content-Type", "application/json")], Some(prev_body_a.as_bytes())),
        );
        if [sp_a1, sp_a2].iter().filter(|&&s| s == StatusCode::OK).count() != 1
            || [sp_a1, sp_a2].iter().filter(|&&s| s == StatusCode::CONFLICT).count() != 1
        {
            return Err(format!("Carrera exclude-preview debió dar 1x200 y 1x409: {:?} vs {:?}", sp_a1, sp_a2));
        }

        let prev_body_b = json!({
            "orders": [mk_preview_item(&prev_code_b)],
            "reason": "Carrera preview B",
            "expected_versions": {}
        })
        .to_string();
        let ((sp_b1, _, _), (sp_b2, _, _)) = tokio::join!(
            http_req(addr, "POST", "/api/orders/request-exclude-preview", Some(&tok1), &[("Content-Type", "application/json")], Some(prev_body_b.as_bytes())),
            http_req(addr, "POST", "/api/orders/request-exclude-preview", Some(&tok2), &[("Content-Type", "application/json")], Some(prev_body_b.as_bytes())),
        );
        if [sp_b1, sp_b2].iter().filter(|&&s| s == StatusCode::OK).count() != 1
            || [sp_b1, sp_b2].iter().filter(|&&s| s == StatusCode::CONFLICT).count() != 1
        {
            return Err(format!("Carrera request-exclude-preview debió dar 1x200 y 1x409: {:?} vs {:?}", sp_b1, sp_b2));
        }

        let (st_del_ok, _, b_del_ok) = http_req(
            addr,
            "DELETE",
            &format!("/api/orders/{}?expected_version=3", wo1),
            Some(&tok1),
            &[],
            None,
        )
        .await;
        if st_del_ok != StatusCode::OK {
            return Err(format!("DELETE con versión exacta falló: {} {}", st_del_ok, b_del_ok));
        }

        Ok(())
    }
    .await;

    let _ = sqlx::query("DELETE FROM work_orders WHERE customer_code LIKE $1 OR customer_code IN ($2, $3)")
        .bind(format!("{}%", cust_prefix))
        .bind(&prev_code_a)
        .bind(&prev_code_b)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM jireh_base_mappings WHERE source_system = 'JIREH_SPS' AND jireh_branch_name = $1")
        .bind(&branch_code)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM mct_tracking_statuses WHERE code = $1")
        .bind(&mct_code)
        .execute(&pool)
        .await;
    tracker.cleanup(&pool).await;
    if let Err(e) = outcome {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn oleada5_blk0_pg_role_separation_and_runtime_compat() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();

    let is_super: bool = sqlx::query_scalar("SELECT rolsuper FROM pg_roles WHERE rolname = CURRENT_USER")
        .fetch_one(&pool)
        .await
        .unwrap_or(false);
    if !is_super {
        panic!("oleada5_blk0_pg_role_separation_and_runtime_compat requiere instancia PostgreSQL aislada con superusuario");
    }

    let base_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL o DATABASE_URL requerido");
    let verify_db = format!("jantrar_sec_db01_{}", tag.to_lowercase());

    let mut admin_url_parsed = url::Url::parse(&base_url).expect("URL Postgres válida");
    admin_url_parsed.set_path(&format!("/{}", verify_db));
    let verify_admin_url = admin_url_parsed.to_string();

    sqlx::query(&format!("CREATE DATABASE \"{}\"", verify_db))
        .execute(&pool)
        .await
        .expect("crear BD aislada SEC-DB-01");

    let res: Result<(), String> = async {
        let admin_pool = create_pool(&verify_admin_url).await.map_err(|e| e.to_string())?;
        run_migrations(&admin_pool).await.map_err(|e| e.to_string())?;

        let script_sql = include_str!("../scripts/harden_pg_roles_and_audit.sql");
        sqlx::raw_sql(script_sql)
            .execute(&admin_pool)
            .await
            .map_err(|e| format!("harden_pg_roles_and_audit.sql falló: {}", e))?;

        let migrator_pw = format!("MigPass!{}", tag);
        let app_pw = format!("AppPass!{}", tag);
        sqlx::raw_sql(&format!(
            "ALTER ROLE jantrar_migrator WITH PASSWORD '{}'; ALTER ROLE jantrar_app WITH PASSWORD '{}';",
            migrator_pw, app_pw
        ))
        .execute(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let mig_has_owner: bool = sqlx::query_scalar(
            "SELECT pg_has_role('jantrar_migrator', 'jantrar_owner', 'USAGE')",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        if !mig_has_owner {
            return Err("jantrar_migrator debe pertenecer a jantrar_owner".to_string());
        }

        let base_a = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO bases (code, name) VALUES ($1, $2) RETURNING id",
        )
        .bind(format!("RBS{}", tag))
        .bind(format!("Role Sep Base {}", tag))
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let role_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO roles (code, name, department, hierarchy_rank, permissions, is_active) VALUES ($1, $2, 'ENSE', 100, $3, TRUE) RETURNING id",
        )
        .bind(format!("RR{}", tag))
        .bind(format!("Role Sep Gerencia {}", tag))
        .bind(json!({
            "can_view_orders": true,
            "can_manage_schedule": true,
            "can_delete_orders": true,
            "can_move_out_of_ense": true,
            "can_view_dashboard_warranties": true,
            "can_view_logs": true
        }))
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let pw_hash = hash_password("RoleSepRun!2026").map_err(|e| e.to_string())?;
        let user_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Runtime App User', $2, $3, FALSE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(format!("RAPP{}", tag))
        .bind(&pw_hash)
        .bind(role_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2)")
            .bind(user_id)
            .bind(base_a)
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;

        let wo_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, order_type, source_system, resolved_tab, priority_level) VALUES ($1, '000000101', 'Cli Role Runtime', $2, 'REPARACION', 'JIREH_SPS', 'ABIERTA', 3) RETURNING id",
        )
        .bind(format!("RWO{}", tag))
        .bind(base_a)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        admin_pool.close().await;

        let mut mig_url_parsed = url::Url::parse(&verify_admin_url).map_err(|e| e.to_string())?;
        mig_url_parsed.set_username("jantrar_migrator").map_err(|_| "bad user".to_string())?;
        mig_url_parsed.set_password(Some(&migrator_pw)).map_err(|_| "bad pass".to_string())?;
        let mig_url = mig_url_parsed.to_string();

        let mut app_url_parsed = url::Url::parse(&verify_admin_url).map_err(|e| e.to_string())?;
        app_url_parsed.set_username("jantrar_app").map_err(|_| "bad user".to_string())?;
        app_url_parsed.set_password(Some(&app_pw)).map_err(|_| "bad pass".to_string())?;
        let app_url = app_url_parsed.to_string();

        // 1) Probar arranque separado: run_migrations_on_startup=true usando MIGRATION_DATABASE_URL (migrator) + pool runtime usando jantrar_app
        let mut cfg_split_boot = Config::from_env();
        cfg_split_boot.database_url = Some(app_url.clone());
        cfg_split_boot.migration_database_url = Some(mig_url.clone());
        cfg_split_boot.run_migrations_on_startup = true;
        cfg_split_boot.cors_allowed_origins = vec!["http://localhost:5173".to_string()];
        let split_pool = crate::init_db_pool_from_config(&cfg_split_boot)
            .await
            .map_err(|e| format!("init_db_pool_from_config separado falló: {}", e))?
            .ok_or("pool None inesperado")?;
        let runtime_role: String = sqlx::query_scalar("SELECT CURRENT_USER::text")
            .fetch_one(split_pool.as_ref())
            .await
            .map_err(|e| e.to_string())?;
        if runtime_role != "jantrar_app" {
            return Err(format!("Pool operativo debió conectarse como jantrar_app, actual: {}", runtime_role));
        }
        split_pool.close().await;

        // 2) Probar arranque 100% operativo sin DDL (run_migrations_on_startup=false) con jantrar_app
        let mut cfg_app_only = Config::from_env();
        cfg_app_only.database_url = Some(app_url.clone());
        cfg_app_only.migration_database_url = Some(mig_url.clone());
        cfg_app_only.run_migrations_on_startup = false;
        cfg_app_only.cors_allowed_origins = vec!["http://localhost:5173".to_string()];
        let app_pool_arc = crate::init_db_pool_from_config(&cfg_app_only)
            .await
            .map_err(|e| format!("init_db_pool_from_config operativo (RUN_MIGRATIONS=false) falló: {}", e))?
            .ok_or("app_pool None inesperado")?;
        let app_pool = (*app_pool_arc).clone();

        // 3) Confirmar restricciones de seguridad reales conectando como jantrar_app
        let (is_app_super, has_schema_create): (bool, bool) = sqlx::query_as(
            "SELECT r.rolsuper, has_schema_privilege('jantrar_app', 'public', 'CREATE') FROM pg_roles r WHERE r.rolname = 'jantrar_app'",
        )
        .fetch_one(&app_pool)
        .await
        .map_err(|e| e.to_string())?;
        if is_app_super || has_schema_create {
            return Err("jantrar_app no debe ser superusuario ni tener CREATE en public".to_string());
        }

        let blocked_ddl_or_tamper = [
            "CREATE TABLE public.tmp_intruder (x int)",
            "ALTER TABLE public.work_orders ADD COLUMN tmp_intruder int",
            "DROP TABLE public.work_orders",
            "SET ROLE jantrar_owner",
            "SET ROLE jantrar_migrator",
            "ALTER TABLE public.system_activity_logs DISABLE TRIGGER trg_guard_system_activity_logs_immutable",
            "ALTER TABLE public.work_order_logs DISABLE TRIGGER ALL",
            "DELETE FROM public.system_activity_logs",
            "UPDATE public.work_order_logs SET notes = 'alter'",
            "TRUNCATE public.work_order_logs",
            "DELETE FROM public._sqlx_migrations",
            "INSERT INTO public._sqlx_migrations (version, description, installed_on, success, checksum, execution_time) VALUES (999999, 'fake', NOW(), TRUE, E'\\\\x00', 1)",
        ];
        for stmt in blocked_ddl_or_tamper {
            if sqlx::raw_sql(stmt).execute(&app_pool).await.is_ok() {
                return Err(format!("jantrar_app pudo ejecutar operación prohibida: {}", stmt));
            }
        }

        // 4) Probar flujo HTTP operativo real ejecutándose íntegramente bajo jantrar_app
        let addr = spawn_test_server(app_pool.clone(), cfg_app_only).await;
        let (tok, _) = create_user_session(&app_pool, user_id, None).await.map_err(|e| e.to_string())?;

        let (st_list, _, b_list) = http_req(addr, "GET", "/api/orders", Some(&tok), &[], None).await;
        if st_list != StatusCode::OK {
            return Err(format!("GET /api/orders bajo jantrar_app falló: {} {}", st_list, b_list));
        }

        let (st_wa, _, b_wa) = http_req(
            addr,
            "PUT",
            &format!("/api/orders/{}/warranty-audit", wo_id),
            Some(&tok),
            &[("Content-Type", "application/json")],
            Some(json!({ "audit_status": "CONFIRMADA", "notes": "Validado bajo jantrar_app", "expected_version": 1 }).to_string().as_bytes()),
        )
        .await;
        if st_wa != StatusCode::OK {
            return Err(format!("PUT warranty-audit bajo jantrar_app falló: {} {}", st_wa, b_wa));
        }

        let (st_req, _, b_req) = http_req(
            addr,
            "POST",
            "/api/orders/outside-ense-requests",
            Some(&tok),
            &[("Content-Type", "application/json")],
            Some(json!({ "order_ids": [wo_id], "reason": "Prueba bajo jantrar_app", "expected_versions": { wo_id.to_string(): 2 } }).to_string().as_bytes()),
        )
        .await;
        if st_req != StatusCode::OK {
            return Err(format!("POST outside-ense-requests bajo jantrar_app falló: {} {}", st_req, b_req));
        }

        let req_id: Uuid = sqlx::query_scalar(
            "SELECT id FROM outside_ense_requests WHERE work_order_id = $1 AND status = 'PENDING'",
        )
        .bind(wo_id)
        .fetch_one(&app_pool)
        .await
        .map_err(|e| e.to_string())?;

        let (st_app_req, _, b_app_req) = http_req(
            addr,
            "POST",
            &format!("/api/orders/outside-ense-requests/{}/approve", req_id),
            Some(&tok),
            &[("Content-Type", "application/json")],
            Some(json!({ "expected_order_version": 2 }).to_string().as_bytes()),
        )
        .await;
        if st_app_req != StatusCode::OK {
            return Err(format!("POST approve outside-ense bajo jantrar_app falló: {} {}", st_app_req, b_app_req));
        }

        let (st_del, _, b_del) = http_req(
            addr,
            "DELETE",
            &format!("/api/orders/{}?expected_version=3", wo_id),
            Some(&tok),
            &[],
            None,
        )
        .await;
        if st_del != StatusCode::OK {
            return Err(format!("DELETE order (ON DELETE SET NULL logs) bajo jantrar_app falló: {} {}", st_del, b_del));
        }

        let (st_logs, _, b_logs) = http_req(addr, "GET", "/api/logs?page=1&limit=10", Some(&tok), &[], None).await;
        if st_logs != StatusCode::OK {
            return Err(format!("GET /api/logs bajo jantrar_app falló: {} {}", st_logs, b_logs));
        }

        app_pool.close().await;

        // 5) Detección controlada de migraciones pendientes e incompatibles cuando RUN_MIGRATIONS_ON_STARTUP=false
        let mut cfg_no_mig = Config::from_env();
        cfg_no_mig.database_url = Some(app_url.clone());
        cfg_no_mig.migration_database_url = None;
        cfg_no_mig.run_migrations_on_startup = false;

        let mig_check_pool = create_pool(&mig_url).await.map_err(|e| e.to_string())?;
        let saved_row: (i64, String, Vec<u8>) = sqlx::query_as(
            "SELECT version, description, checksum FROM _sqlx_migrations ORDER BY version DESC LIMIT 1",
        )
        .fetch_one(&mig_check_pool)
        .await
        .map_err(|e| e.to_string())?;

        // 5a) Checksum alterado -> incompatibilidad detectada antes de operar
        sqlx::query("UPDATE _sqlx_migrations SET checksum = E'\\\\xdeadbeef' WHERE version = $1")
            .bind(saved_row.0)
            .execute(&mig_check_pool)
            .await
            .map_err(|e| e.to_string())?;
        let mismatch_err = crate::init_db_pool_from_config(&cfg_no_mig)
            .await
            .err()
            .ok_or("init_db_pool_from_config debió fallar por checksum incompatible")?;
        if !mismatch_err.to_string().contains("checksum") {
            return Err(format!("Error inesperado por checksum incompatible: {}", mismatch_err));
        }

        // 5b) Migración pendiente (eliminada de _sqlx_migrations) -> falla controlada al iniciar
        sqlx::query("DELETE FROM _sqlx_migrations WHERE version = $1")
            .bind(saved_row.0)
            .execute(&mig_check_pool)
            .await
            .map_err(|e| e.to_string())?;
        let pending_err = crate::init_db_pool_from_config(&cfg_no_mig)
            .await
            .err()
            .ok_or("init_db_pool_from_config debió fallar por migración pendiente")?;
        if !pending_err.to_string().contains("falta aplicar la migración") {
            return Err(format!("Error inesperado por migración pendiente: {}", pending_err));
        }

        mig_check_pool.close().await;
        Ok(())
    }
    .await;

    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", verify_db))
        .execute(&pool)
        .await;

    if let Err(e) = res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn db_wave5b_catalog_and_filter_equivalence() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let cust_prefix = format!("W5BEQ_{}_", tag);
    let mut tracker = CleanupTracker {
        cust_prefix: cust_prefix.clone(),
        ..Default::default()
    };

    let b1_id = Uuid::new_v4();
    let b2_id = Uuid::new_v4();
    let c1_id = Uuid::new_v4();
    let t1_id = Uuid::new_v4();
    let t2_id = Uuid::new_v4();
    let sec1_id = Uuid::new_v4();
    let sys1_id = Uuid::new_v4();
    let adm_id = Uuid::new_v4();
    let sub_id = Uuid::new_v4();
    let custom_jos_id = Uuid::new_v4();

    let b1_code = format!("W5B1{}", &tag[..4]);
    let b2_code = format!("W5B2{}", &tag[..4]);
    let sys_code = format!("SYS5B_{}", tag);
    let adm_uname = format!("WFIVEBADM{}", &tag[..5]);
    let sub_uname = format!("WFIVEBSUB{}", &tag[..5]);

    tracker.base_ids.extend([b1_id, b2_id]);
    tracker.contractor_ids.push(c1_id);
    tracker.tech_ids.extend([t1_id, t2_id]);
    tracker.sector_ids.push(sec1_id);
    tracker.system_ids.push(sys1_id);
    tracker.system_codes.push(sys_code.clone());
    tracker.user_ids.extend([adm_id, sub_id]);
    tracker.usernames.extend([adm_uname.clone(), sub_uname.clone()]);

    let ot_excl_space = format!("  EXCL_5B_{}  ", tag);
    let ot_incl_spec = format!("Incl & / Spec_5B_{}", tag);
    let ot_excl_pct = format!("EXCL_5B_%_{}", tag);
    let ot_unconfigured = format!("SIN_CONFIG_5B_{}", tag);

    let pat_exact = format!("EXACT_ADM_{}", tag);
    let pat_pref = format!("PREF_ADM_{}_", tag);
    let pat_cont = format!("CONT_%_{}", tag);
    let pat_inact = format!("INACT_ADM_{}", tag);

    let custom_jos_code = format!("STAT5B_{}", tag);
    let colonia_name = format!("COL_5B_{}", tag);
    tracker.colonia_names.push(colonia_name.clone());

    let res: Result<(), String> = async {
        let ger_role_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let jef_role_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'JEFATURA_ENSE' LIMIT 1")
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let abierta_jos_id: Uuid = sqlx::query_scalar("SELECT id FROM jantrar_order_statuses WHERE code = 'ABIERTA' LIMIT 1")
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let pw = "JantrarW5b#2026";
        let pw_hash = hash_password(pw).map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO bases (id, code, name, is_active) VALUES ($1, $2, $3, TRUE), ($4, $5, $6, TRUE)")
            .bind(b1_id)
            .bind(&b1_code)
            .bind(format!("Base 5B Uno {}", tag))
            .bind(b2_id)
            .bind(&b2_code)
            .bind(format!("Base 5B Dos {}", tag))
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO external_systems (id, code, name, is_active) VALUES ($1, $2, $3, TRUE)")
            .bind(sys1_id)
            .bind(&sys_code)
            .bind(format!("Sistema 5B {}", tag))
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO jireh_base_mappings (source_system, jireh_branch_name, base_id) VALUES ($1, $2, $3), ($1, $4, $5)")
            .bind(&sys_code)
            .bind(format!("BR5B_1_{}", tag))
            .bind(b1_id)
            .bind(format!("BR5B_2_{}", tag))
            .bind(b2_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO contractors (id, name, is_active, default_daily_limit) VALUES ($1, $2, TRUE, 20)")
            .bind(c1_id)
            .bind(format!("CONTRATISTA_5B_{}", tag))
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO technicians (id, code, full_name, base_id, contractor_id, is_active) VALUES ($1, $2, $3, $4, $5, TRUE), ($6, $7, $8, $4, $5, TRUE)")
            .bind(t1_id)
            .bind(format!("T5B1{}", &tag[..4]))
            .bind(format!("Tecnico 5B Uno {}", tag))
            .bind(b1_id)
            .bind(c1_id)
            .bind(t2_id)
            .bind(format!("T5B2{}", &tag[..4]))
            .bind(format!("Tecnico 5B Dos {}", tag))
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO sectors (id, name, code, base_id, is_active) VALUES ($1, $2, $3, $4, TRUE)")
            .bind(sec1_id)
            .bind(format!("SECTOR_5B_{}", tag))
            .bind(format!("S5B{}", &tag[..4]))
            .bind(b1_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO jireh_colonia_sectors (colonia_name, sector_id) VALUES ($1, $2)")
            .bind(format!("  {}  ", colonia_name.to_lowercase()))
            .bind(sec1_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO colonia_locations (colonia_name, base_id, latitude, longitude, source) VALUES ($1, $2, 15.51, -88.02, 'MANUAL')")
            .bind(&colonia_name)
            .bind(b1_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO order_type_configs (name, is_ense_applicable, operation_category) VALUES ($1, FALSE, 'REPARACION'), ($2, TRUE, 'REPARACION'), ($3, FALSE, 'INSTALACION')")
            .bind(&ot_excl_space)
            .bind(&ot_incl_spec)
            .bind(&ot_excl_pct)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO jantrar_order_statuses (id, code, name, color_hex, target_tab, is_system, sort_order) VALUES ($1, $2, $2, '#10B981', 'ANULADA', FALSE, 95)")
            .bind(custom_jos_id)
            .bind(&custom_jos_code)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let st_custom_b = format!("CUSTOM_ST_B_{}", tag);
        sqlx::query("INSERT INTO external_status_mappings (source_system, external_status_name, jantrar_status_id, operational_category) VALUES ($1, $2, $3, 'ABIERTA'), ($4, $5, NULL, 'EJECUTADA'), ($4, $6, NULL, NULL), ($7, $8, $9, 'ANULADA'), ($4, $10, $9, 'ANULADA')")
            .bind(format!("  {}  ", sys_code.to_lowercase()))
            .bind(format!("  pend_map_{}  ", tag))
            .bind(abierta_jos_id)
            .bind(&sys_code)
            .bind(format!("FALLBACK_EXEC_{}", tag))
            .bind(format!("UNMAPPED_ST_{}", tag))
            .bind(format!(" {} ", sys_code.to_lowercase()))
            .bind(format!("  custom_st_{}  ", tag.to_lowercase()))
            .bind(custom_jos_id)
            .bind(&st_custom_b)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO origin_admin_queue_patterns (pattern, match_mode, is_active) VALUES ($1, 'EXACT', TRUE), ($2, 'PREFIX', TRUE), ($3, 'CONTAINS', TRUE), ($4, 'EXACT', FALSE)")
            .bind(&pat_exact)
            .bind(&pat_pref)
            .bind(&pat_cont)
            .bind(&pat_inact)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let jrh_t1 = format!("JRH_T1_{}", tag);
        let jrh_t1_ws = format!("  jrh_t1_ws_{}  ", tag);
        let jrh_t2 = format!("JRH_T2_{}", tag);
        sqlx::query("INSERT INTO jireh_technician_mappings (jireh_tech_name, technician_id) VALUES ($1, $2), ($3, $2), ($4, $5), ($6, $2)")
            .bind(&jrh_t1)
            .bind(t1_id)
            .bind(&jrh_t1_ws)
            .bind(&jrh_t2)
            .bind(t2_id)
            .bind(&pat_exact)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO users (id, username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, $2, '5B Admin', $3, $4, TRUE, TRUE, TRUE, FALSE), ($5, $6, '5B Scoped', $3, $7, FALSE, FALSE, TRUE, FALSE)")
            .bind(adm_id)
            .bind(&adm_uname)
            .bind(&pw_hash)
            .bind(ger_role_id)
            .bind(sub_id)
            .bind(&sub_uname)
            .bind(jef_role_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2)")
            .bind(sub_id)
            .bind(b1_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO user_systems (user_id, system_id) VALUES ($1, $2)")
            .bind(sub_id)
            .bind(sys1_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let st_mapped = format!("pend_map_{}", tag);
        let st_fallback = format!("FALLBACK_EXEC_{}", tag);
        let st_unmapped = format!("UNMAPPED_ST_{}", tag);
        let st_custom = format!("CUSTOM_ST_{}", tag);

        struct EqWoSpec<'a> {
            idx: i32,
            base_id: Uuid,
            ot: Option<String>,
            cat: Option<String>,
            tab: &'a str,
            sched_tid: Option<Uuid>,
            orig_tech: Option<String>,
            status: &'a str,
            is_excl: bool,
        }
        let o_specs = vec![
            EqWoSpec { idx: 1, base_id: b1_id, ot: Some("".to_string()), cat: None, tab: "ABIERTA", sched_tid: None, orig_tech: None, status: st_mapped.as_str(), is_excl: false },
            EqWoSpec { idx: 2, base_id: b1_id, ot: Some(format!("excl_5b_{}", tag)), cat: Some("REPARACION".to_string()), tab: "ABIERTA", sched_tid: None, orig_tech: Some(format!("NON_ADM_O2_{}", tag)), status: st_unmapped.as_str(), is_excl: false },
            EqWoSpec { idx: 3, base_id: b1_id, ot: Some(format!("  incl & / spec_5b_{}  ", tag)), cat: Some("REPARACION".to_string()), tab: "ABIERTA", sched_tid: Some(t1_id), orig_tech: Some(jrh_t1.clone()), status: st_fallback.as_str(), is_excl: false },
            EqWoSpec { idx: 4, base_id: b1_id, ot: Some(format!("EXCL_5B_%_{}", tag)), cat: Some("INSTALACION".to_string()), tab: "EJECUTADA", sched_tid: None, orig_tech: Some(format!("exact_adm_{}", tag)), status: st_mapped.as_str(), is_excl: false },
            EqWoSpec { idx: 5, base_id: b1_id, ot: Some(ot_unconfigured.clone()), cat: None, tab: "ABIERTA", sched_tid: None, orig_tech: Some(format!("exact_adm_{}", tag)), status: st_unmapped.as_str(), is_excl: false },
            EqWoSpec { idx: 6, base_id: b1_id, ot: Some("   ".to_string()), cat: Some("   ".to_string()), tab: "ABIERTA", sched_tid: None, orig_tech: Some(format!("pref_adm_{}_01", tag)), status: st_mapped.as_str(), is_excl: false },
            EqWoSpec { idx: 7, base_id: b1_id, ot: Some(ot_incl_spec.clone()), cat: Some("REPARACION".to_string()), tab: "EJECUTADA", sched_tid: Some(t1_id), orig_tech: Some(jrh_t2.clone()), status: st_mapped.as_str(), is_excl: false },
            EqWoSpec { idx: 8, base_id: b1_id, ot: Some(ot_incl_spec.clone()), cat: Some("REPARACION".to_string()), tab: "ABIERTA", sched_tid: None, orig_tech: Some(format!("PRE {} X", pat_cont)), status: st_mapped.as_str(), is_excl: false },
            EqWoSpec { idx: 9, base_id: b1_id, ot: Some(ot_incl_spec.clone()), cat: Some("REPARACION".to_string()), tab: "ABIERTA", sched_tid: None, orig_tech: Some(format!("PRE CONT_Z_{} X", tag)), status: st_custom.as_str(), is_excl: false },
            EqWoSpec { idx: 10, base_id: b1_id, ot: Some(ot_incl_spec.clone()), cat: Some("REPARACION".to_string()), tab: "ABIERTA", sched_tid: None, orig_tech: Some(pat_inact.clone()), status: st_mapped.as_str(), is_excl: false },
            EqWoSpec { idx: 11, base_id: b2_id, ot: Some(ot_incl_spec.clone()), cat: Some("REPARACION".to_string()), tab: "ABIERTA", sched_tid: None, orig_tech: Some(format!("jrh_t1_ws_{}", tag)), status: st_custom_b.as_str(), is_excl: false },
            EqWoSpec { idx: 12, base_id: b1_id, ot: Some(ot_incl_spec.clone()), cat: Some("REPARACION".to_string()), tab: "ABIERTA", sched_tid: Some(t1_id), orig_tech: Some(jrh_t1.clone()), status: st_mapped.as_str(), is_excl: true },
        ];

        for spec in o_specs {
            let wid = Uuid::new_v4();
            tracker.wo_ids.push(wid);
            let odate = format!("2097-03-{:02}", spec.idx);
            sqlx::query(
                r#"
                INSERT INTO work_orders (
                    id, customer_code, sequential, customer_name, order_type, colonia, sectorization,
                    resolved_sector_id, resolved_category, resolved_tab, jireh_sucursal, source_system, base_id,
                    origin_registered_at, order_date, scheduled_date, scheduled_technician_id, jireh_official_tech,
                    jireh_official_status, is_excluded_from_ense, created_at, updated_at
                ) VALUES (
                    $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13,
                    ($14 || 'T12:00:00Z')::timestamptz, $14::date,
                    CASE WHEN $15::uuid IS NOT NULL THEN ($14::date + 1) ELSE NULL END,
                    $15, $16, $17, $18,
                    ($14 || 'T12:00:00Z')::timestamptz, ($14 || 'T12:00:00Z')::timestamptz
                )
                "#,
            )
            .bind(wid)
            .bind(format!("{}{:02}", cust_prefix, spec.idx))
            .bind(format!("{:03}", spec.idx))
            .bind(format!("Cliente 5B {}", spec.idx))
            .bind(spec.ot)
            .bind(&colonia_name)
            .bind(format!("SECTOR_5B_{}", tag))
            .bind(sec1_id)
            .bind(spec.cat)
            .bind(spec.tab)
            .bind(if spec.base_id == b1_id { format!("BR5B_1_{}", tag) } else { format!("BR5B_2_{}", tag) })
            .bind(&sys_code)
            .bind(spec.base_id)
            .bind(&odate)
            .bind(spec.sched_tid)
            .bind(spec.orig_tech)
            .bind(spec.status)
            .bind(spec.is_excl)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        }

        let addr = spawn_test_server(pool.clone(), Config::from_env()).await;
        let r_adm = http_req_raw(addr, "POST", "/api/auth/login", None, &[("X-Forwarded-For", "127.0.0.51")], Some(json!({"username": adm_uname, "password": pw}).to_string().as_bytes())).await;
        if r_adm.status != StatusCode::OK {
            return Err(format!("Login admin 5B falló: {} {}", r_adm.status, r_adm.body));
        }
        let adm_tok = assert_cookie_login_response(&r_adm, "5B Admin")?;

        let r_sub = http_req_raw(addr, "POST", "/api/auth/login", None, &[("X-Forwarded-For", "127.0.0.52")], Some(json!({"username": sub_uname, "password": pw}).to_string().as_bytes())).await;
        if r_sub.status != StatusCode::OK {
            return Err(format!("Login scoped 5B falló: {} {}", r_sub.status, r_sub.body));
        }
        let sub_tok = assert_cookie_login_response(&r_sub, "5B Scoped")?;

        // 1) KPIs ENSE: en B1 O1..O10 sin O2 y O4 (excluidos por catálogo) = 8 (1 finalizada O7, 1 programada O3, 6 pendientes O1,O5,O6,O8,O9,O10)
        let (st, _, body) = http_req(addr, "GET", &format!("/api/dashboard/kpis?bases={}&date_from=2097-03-01&date_to=2097-03-31", b1_code), Some(&adm_tok), &[], None).await;
        if st != StatusCode::OK { return Err(format!("kpis B1 failed: {} {}", st, body)); }
        let kpis: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        if kpis["total"].as_i64() != Some(8)
            || kpis["finalizadas"].as_i64() != Some(1)
            || kpis["programadas"].as_i64() != Some(1)
            || kpis["pendientes"].as_i64() != Some(6)
        {
            return Err(format!("KPIs 5B inesperados (esperado 8/1/1/6): {}", kpis));
        }

        // 2) General stats: total_ense=8, fallback EJECUTADA=1 (O3), CUSTOM=1 (O9), unmapped=1 (O5), ABIERTA mapped=5 (O1,O6,O7,O8,O10)
        let (st, _, body) = http_req(addr, "GET", &format!("/api/dashboard/general-stats?bases={}&date_from=2097-03-01&date_to=2097-03-31", b1_code), Some(&adm_tok), &[], None).await;
        if st != StatusCode::OK { return Err(format!("general-stats failed: {} {}", st, body)); }
        let gen_s: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        if gen_s["total_ense"].as_i64() != Some(8) || gen_s["unmapped_count"].as_i64() != Some(1) {
            return Err(format!("general-stats 5B inesperado (total=8, unmapped=1): {}", gen_s));
        }
        let gen_statuses = gen_s["statuses"].as_array().ok_or("general-stats sin statuses")?;
        let count_for_code = |code: &str| -> i64 {
            gen_statuses.iter().find(|s| s["code"].as_str() == Some(code)).and_then(|s| s["count"].as_i64()).unwrap_or(-1)
        };
        if count_for_code("ABIERTA") != 5 || count_for_code("EJECUTADA") != 1 || count_for_code(&custom_jos_code) != 1 {
            return Err(format!("general-stats desglose inesperado: {}", gen_s));
        }

        // 3) Categories stats: en 2dff8b0 REPARACION=5 (O3,O7,O8,O9,O10) y unclassified solo cuenta resolved_category IS NULL (O1,O5 = 2, total_ense=7), mientras top_types agrupa COALESCE(NULLIF(TRIM,''),'SIN_CATEGORIA') (O1,O5,O6)
        let (st, _, body) = http_req(addr, "GET", &format!("/api/dashboard/categories-stats?bases={}&date_from=2097-03-01&date_to=2097-03-31", b1_code), Some(&adm_tok), &[], None).await;
        if st != StatusCode::OK { return Err(format!("categories-stats failed: {} {}", st, body)); }
        let cat_s: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        if cat_s["total_ense"].as_i64() != Some(7) {
            return Err(format!("categories-stats total_ense != 7: {}", cat_s));
        }
        let cats = cat_s["categories"].as_array().ok_or("categories array faltante")?;
        let rep_tot = cats.iter().find(|c| c["code"].as_str() == Some("REPARACION")).and_then(|c| c["total"].as_i64());
        let sin_tot = cat_s["unclassified_category"]["total"].as_i64();
        let sin_top_len = cat_s["unclassified_category"]["top_types"].as_array().map(|a| a.len());
        if rep_tot != Some(5) || sin_tot != Some(2) || sin_top_len != Some(3) {
            return Err(format!("categories-stats totales REPARACION/SIN_CATEGORIA inesperados (5/2/3): {}", cat_s));
        }

        // 4) Zones stats & available months
        let (st, _, body) = http_req(addr, "GET", &format!("/api/dashboard/zones-stats?bases={}&date_from=2097-03-01&date_to=2097-03-31&zone_mode=sector", b1_code), Some(&adm_tok), &[], None).await;
        if st != StatusCode::OK { return Err(format!("zones-stats failed: {} {}", st, body)); }
        let z_s: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        if z_s["total_ense"].as_i64() != Some(8) {
            return Err(format!("zones-stats total_ense != 8: {}", z_s));
        }
        let (st, _, body) = http_req(addr, "GET", &format!("/api/dashboard/available-months?bases={}", b1_code), Some(&adm_tok), &[], None).await;
        if st != StatusCode::OK || !body.contains("2097-03") {
            return Err(format!("available-months faltante 2097-03: {} {}", st, body));
        }

        // 5) Order types list: excl_space=1 (O2), incl_spec=7 (O3,O7,O8,O9,O10,O11,O12), excl_pct=1 (O4)
        let (st, _, body) = http_req(addr, "GET", "/api/order-types", Some(&adm_tok), &[], None).await;
        if st != StatusCode::OK { return Err(format!("order-types failed: {} {}", st, body)); }
        let ot_list: Vec<Value> = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        let ot_count = |n: &str| ot_list.iter().find(|x| x["name"].as_str() == Some(n)).and_then(|x| x["orders_count"].as_i64());
        if ot_count(&ot_excl_space) != Some(1) || ot_count(&ot_incl_spec) != Some(7) || ot_count(&ot_excl_pct) != Some(1) {
            return Err(format!("order-types conteos inesperados: excl_space={:?}, incl_spec={:?}, excl_pct={:?}", ot_count(&ot_excl_space), ot_count(&ot_incl_spec), ot_count(&ot_excl_pct)));
        }

        // 6) Jantrar statuses list: CUSTOM_ST mapeado en B1(O9) + B2(O11) pese a espacios/case => orders_count = 2
        let (st, _, body) = http_req(addr, "GET", "/api/jantrar-statuses", Some(&adm_tok), &[], None).await;
        if st != StatusCode::OK { return Err(format!("jantrar-statuses failed: {} {}", st, body)); }
        let jos_list: Vec<Value> = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        let custom_cnt = jos_list.iter().find(|s| s["code"].as_str() == Some(custom_jos_code.as_str())).and_then(|s| s["orders_count"].as_i64());
        if custom_cnt != Some(2) {
            return Err(format!("jantrar-statuses orders_count inesperado para {}: {:?} en {}", custom_jos_code, custom_cnt, body));
        }

        // 7) Orders pendientes FIFO, admin_origin y CON_ORIGEN_SIN_JANTRAR (CONTAINS literal %, inactive)
        let (st, _, body) = http_req(addr, "GET", &format!("/api/orders?tab=pendientes&bases={}&date_from=2097-03-01&date_to=2097-03-31&limit=50", b1_code), Some(&adm_tok), &[], None).await;
        if st != StatusCode::OK { return Err(format!("orders pendientes failed: {} {}", st, body)); }
        let ord_p: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        let seqs: Vec<&str> = ord_p["orders"].as_array().ok_or("orders array")?
            .iter().filter_map(|o| o["sequential"].as_str()).collect();
        if seqs != vec!["001", "002", "005", "006", "008", "009", "010"] {
            return Err(format!("FIFO pendientes inesperado: {:?}", seqs));
        }
        let admin_flags: Vec<(Option<&str>, Option<bool>)> = ord_p["orders"].as_array().unwrap()
            .iter().map(|o| (o["sequential"].as_str(), o["is_admin_origin_tech"].as_bool())).collect();
        if admin_flags != vec![
            (Some("001"), Some(false)),
            (Some("002"), Some(false)),
            (Some("005"), Some(true)),
            (Some("006"), Some(true)),
            (Some("008"), Some(true)),
            (Some("009"), Some(false)),
            (Some("010"), Some(false)),
        ] {
            return Err(format!("is_admin_origin_tech flags inesperados: {:?}", admin_flags));
        }

        let (st, _, body) = http_req(addr, "GET", &format!("/api/orders?tab=todas&bases={}&date_from=2097-03-01&date_to=2097-03-31&tech_audit=admin_origin", b1_code), Some(&adm_tok), &[], None).await;
        if st != StatusCode::OK { return Err(format!("admin_origin filter failed: {} {}", st, body)); }
        let ord_adm: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        let seqs_adm: Vec<&str> = ord_adm["orders"].as_array().unwrap().iter().filter_map(|o| o["sequential"].as_str()).collect();
        if seqs_adm != vec!["004"] {
            return Err(format!("tech_audit=admin_origin inesperado: {:?}", seqs_adm));
        }

        let (st, _, body) = http_req(addr, "GET", &format!("/api/orders?tab=pendientes&bases={}&date_from=2097-03-01&date_to=2097-03-31&technicians=CON_ORIGEN_SIN_JANTRAR", b1_code), Some(&adm_tok), &[], None).await;
        if st != StatusCode::OK { return Err(format!("CON_ORIGEN_SIN_JANTRAR failed: {} {}", st, body)); }
        let ord_orig: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        let seqs_orig: Vec<&str> = ord_orig["orders"].as_array().unwrap().iter().filter_map(|o| o["sequential"].as_str()).collect();
        if seqs_orig != vec!["002", "009", "010"] {
            return Err(format!("CON_ORIGEN_SIN_JANTRAR inesperado: {:?}", seqs_orig));
        }

        // 8) jireh-mappings excluye admin EXACT/PREFIX/CONTAINS(%) y conserva NON_ADM_O2, CONT_Z y INACT_ADM
        let (st, _, body) = http_req(addr, "GET", "/api/technicians/jireh-mappings", Some(&adm_tok), &[], None).await;
        if st != StatusCode::OK { return Err(format!("jireh-mappings failed: {} {}", st, body)); }
        if body.contains(&format!("exact_adm_{}", tag)) || body.contains(&format!("pref_adm_{}_01", tag)) || body.contains(&format!("PRE {} X", pat_cont)) {
            return Err(format!("jireh-mappings filtró mal patrón administrativo: {}", body));
        }
        if !body.contains(&format!("NON_ADM_O2_{}", tag)) || !body.contains(&format!("PRE CONT_Z_{} X", tag)) || !body.contains(&pat_inact) {
            return Err(format!("jireh-mappings omitió técnico válido: {}", body));
        }

        // 9) realtime-tracking (Opción A sin ANULADAS): ABIERTA solo cuenta si tiene técnico ORDEXA y las ANULADAS no entran; global T1=2 (O3 + O7, sin O11 por ser ANULADA ni O12 por exclusión), T2=0; sub_user (solo B1) ve T1=2
        let (st, _, body) = http_req(addr, "GET", &format!("/api/technicians/realtime-tracking?bases={},{}&contractors={}", b1_code, b2_code, c1_id), Some(&adm_tok), &[], None).await;
        if st != StatusCode::OK { return Err(format!("realtime-tracking admin failed: {} {}", st, body)); }
        let rt_adm: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        let techs_adm = rt_adm["technicians"].as_array().ok_or("rt technicians")?;
        let rt_cnt = |list: &[Value], tid: Uuid| -> Option<(i64, i64, i64)> {
            list.iter().find(|t| t["id"].as_str() == Some(&tid.to_string())).map(|t| (
                t["total_orders"].as_i64().unwrap_or(-1),
                t["open_orders"].as_i64().unwrap_or(-1),
                t["completed_orders"].as_i64().unwrap_or(-1),
            ))
        };
        if rt_cnt(techs_adm, t1_id) != Some((2, 1, 1)) || rt_cnt(techs_adm, t2_id) != Some((0, 0, 0)) {
            return Err(format!("realtime-tracking admin inesperado: {:?}", techs_adm));
        }

        let (st, _, body) = http_req(addr, "GET", &format!("/api/technicians/realtime-tracking?contractors={}", c1_id), Some(&sub_tok), &[], None).await;
        if st != StatusCode::OK { return Err(format!("realtime-tracking scoped failed: {} {}", st, body)); }
        let rt_sub: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        let techs_sub = rt_sub["technicians"].as_array().ok_or("rt sub technicians")?;
        if rt_cnt(techs_sub, t1_id) != Some((2, 1, 1)) {
            return Err(format!("realtime-tracking scoped base_id filtró mal: {:?}", techs_sub));
        }

        // 10) Regresión de escritura: 428 sin expected_version, 200 con expected_version=1, 409 con expected_version=1 obsoleto
        let o1_id = tracker.wo_ids[0];
        let (st_pre, _, _) = http_req(
            addr,
            "PUT",
            &format!("/api/orders/{}/priority", o1_id),
            Some(&adm_tok),
            &[],
            Some(json!({ "priority_level": 1 }).to_string().as_bytes()),
        ).await;
        if st_pre != StatusCode::PRECONDITION_REQUIRED {
            return Err(format!("Esperado 428 Precondition Required sin expected_version, obtenido: {}", st_pre));
        }
        let (st, _, body) = http_req(
            addr,
            "PUT",
            &format!("/api/orders/{}/priority", o1_id),
            Some(&adm_tok),
            &[],
            Some(json!({ "priority_level": 1, "expected_version": 1 }).to_string().as_bytes()),
        ).await;
        if st != StatusCode::OK { return Err(format!("update priority write regression failed: {} {}", st, body)); }
        let (st_stale, _, _) = http_req(
            addr,
            "PUT",
            &format!("/api/orders/{}/priority", o1_id),
            Some(&adm_tok),
            &[],
            Some(json!({ "priority_level": 2, "expected_version": 1 }).to_string().as_bytes()),
        ).await;
        if st_stale != StatusCode::CONFLICT {
            return Err(format!("Esperado 409 Conflict tras bump de version, obtenido: {}", st_stale));
        }

        Ok(())
    }
    .await;

    tracker.cleanup(&pool).await;
    let _ = sqlx::query("DELETE FROM external_status_mappings WHERE source_system = $1 OR UPPER(TRIM(source_system)) = $1")
        .bind(&sys_code).execute(&pool).await;
    let _ = sqlx::query("DELETE FROM jantrar_order_statuses WHERE id = $1")
        .bind(custom_jos_id).execute(&pool).await;
    let _ = sqlx::query("DELETE FROM order_type_configs WHERE name = ANY($1)")
        .bind(vec![ot_excl_space, ot_incl_spec, ot_excl_pct]).execute(&pool).await;
    let _ = sqlx::query("DELETE FROM origin_admin_queue_patterns WHERE pattern = ANY($1)")
        .bind(vec![pat_exact, pat_pref, pat_cont, pat_inact]).execute(&pool).await;

    if let Err(e) = res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn oleada5_sub5c_auth_pool_and_health_resilience() {
    let pool = connect_test_pool().await;
    let db_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL o DATABASE_URL requerida");
    let tag = alpha_tag();
    let mut tracker = CleanupTracker::default();

    let role_id = Uuid::new_v4();
    let b1_id = Uuid::new_v4();
    let b2_id = Uuid::new_v4();
    let sys1_id = Uuid::new_v4();
    let sys2_id = Uuid::new_v4();
    let u1_id = Uuid::new_v4();
    let u_legacy_id = Uuid::new_v4();
    let role_code = format!("R5C_{}", tag);
    let b1_code = format!("H5B1{}", &tag[..4]);
    let b2_code = format!("H5B2{}", &tag[..4]);
    let sys1_code = format!("H5SYS1_{}", tag);
    let sys2_code = format!("H5SYS2_{}", tag);
    let uname = format!("UCINCOA{}", &tag[..5]);
    let uname_legacy = format!("UCINCOLG{}", &tag[..5]);
    let empty_db = format!("jantrar_5c_ready_empty_{}", tag.to_ascii_lowercase());

    tracker.role_ids.push(role_id);
    tracker.base_ids.extend([b1_id, b2_id]);
    tracker.system_ids.extend([sys1_id, sys2_id]);
    tracker.system_codes.extend([sys1_code.clone(), sys2_code.clone()]);
    tracker.user_ids.extend([u1_id, u_legacy_id]);
    tracker.usernames.extend([uname.clone(), uname_legacy.clone()]);

    let res: Result<(), String> = async {
        let mut stmt_cfg = Config::from_env();
        stmt_cfg.pg_pool_max_connections = 4;
        stmt_cfg.pg_pool_min_connections = 1;
        stmt_cfg.pg_pool_acquire_timeout_secs = 2;
        stmt_cfg.pg_statement_timeout_ms = 500;
        let timeout_pool = crate::db::create_pool_with_config(&db_url, &stmt_cfg)
            .await
            .map_err(|e| format!("create_pool_with_config falló: {}", e))?;
        let sleep_err = sqlx::query("SELECT pg_sleep(1.5)")
            .execute(&timeout_pool)
            .await
            .err()
            .ok_or("PG_STATEMENT_TIMEOUT_MS=500 debió cancelar pg_sleep(1.5)")?;
        let err_lower = sleep_err.to_string().to_lowercase();
        if !err_lower.contains("statement timeout") && !err_lower.contains("canceling statement") {
            return Err(format!("Error inesperado de statement_timeout: {}", sleep_err));
        }
        timeout_pool.close().await;

        let pw = "Jantrar5cAuth#2026";
        let pw_hash = hash_password(pw).map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO roles (id, code, name, department, hierarchy_rank, can_view_security_module, can_manage_roles, can_manage_users, can_assign_bases, permissions, is_active) VALUES ($1, $2, 'Rol 5C Auth', 'OPERACIONES', 50, FALSE, FALSE, FALSE, FALSE, $3, TRUE)")
            .bind(role_id)
            .bind(&role_code)
            .bind(json!({
                "can_view_dashboard": true,
                "can_view_dashboard_recurrence": true,
                "can_view_dashboard_warranties": true
            }))
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO bases (id, code, name, is_active) VALUES ($1, $2, 'Base 5C 1', TRUE), ($3, $4, 'Base 5C 2', TRUE)")
            .bind(b1_id)
            .bind(&b1_code)
            .bind(b2_id)
            .bind(&b2_code)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO external_systems (id, code, name, is_active) VALUES ($1, $2, 'Sys 5C 1', TRUE), ($3, $4, 'Sys 5C 2', TRUE)")
            .bind(sys1_id)
            .bind(&sys1_code)
            .bind(sys2_id)
            .bind(&sys2_code)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO users (id, username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, $2, 'Usuario 5C Auth', $3, $4, FALSE, FALSE, TRUE, FALSE)")
            .bind(u1_id)
            .bind(&uname)
            .bind(&pw_hash)
            .bind(role_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2)")
            .bind(u1_id)
            .bind(b1_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO user_systems (user_id, system_id) VALUES ($1, $2)")
            .bind(u1_id)
            .bind(sys1_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        // Usuario con fallback legacy base_id en users.base_id sin filas en user_bases
        sqlx::query("INSERT INTO users (id, username, full_name, password_hash, role_id, base_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, $2, 'Usuario 5C Legacy', $3, $4, $5, FALSE, TRUE, TRUE, FALSE)")
            .bind(u_legacy_id)
            .bind(&uname_legacy)
            .bind(&pw_hash)
            .bind(role_id)
            .bind(b1_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let addr = spawn_test_server(pool.clone(), Config::from_env()).await;

        // 1) Health probes con pool saludable
        let (st, _, body) = http_req(addr, "GET", "/api/health/live", None, &[], None).await;
        let live_v: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        if st != StatusCode::OK || live_v["status"].as_str() != Some("alive") {
            return Err(format!("health/live saludable inesperado: {} {}", st, body));
        }
        let (st, _, body) = http_req(addr, "GET", "/api/health/ready", None, &[], None).await;
        let ready_v: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        if st != StatusCode::OK
            || ready_v["ready"].as_bool() != Some(true)
            || ready_v["checks"]["database_connected"].as_bool() != Some(true)
            || ready_v["checks"]["pool_ready"].as_bool() != Some(true)
            || ready_v["checks"]["migrations_compatible"].as_bool() != Some(true)
        {
            return Err(format!("health/ready saludable inesperado: {} {}", st, body));
        }
        let (st, _, body) = http_req(addr, "GET", "/api/health?strict=true", None, &[], None).await;
        if st != StatusCode::OK {
            return Err(format!("health?strict=true saludable debió ser 200: {} {}", st, body));
        }

        // 2) Health probes con None pool (servicio no inicializado)
        let addr_none = spawn_test_server_opt(None, Config::from_env()).await;
        let (st_live_n, _, _) = http_req(addr_none, "GET", "/api/health/live", None, &[], None).await;
        let (st_rdy_n, _, body_rdy_n) = http_req(addr_none, "GET", "/api/health/ready", None, &[], None).await;
        let (st_hlth_n, _, _) = http_req(addr_none, "GET", "/api/health", None, &[], None).await;
        let (st_strict_n, _, _) = http_req(addr_none, "GET", "/api/health?strict=true", None, &[], None).await;
        if st_live_n != StatusCode::OK
            || st_rdy_n != StatusCode::SERVICE_UNAVAILABLE
            || st_hlth_n != StatusCode::OK
            || st_strict_n != StatusCode::SERVICE_UNAVAILABLE
        {
            return Err(format!(
                "Comportamiento probes None inesperado: live={} ready={} health={} strict={}",
                st_live_n, st_rdy_n, st_hlth_n, st_strict_n
            ));
        }
        if body_rdy_n.contains("postgres://") || body_rdy_n.contains("SQLSTATE") {
            return Err(format!("health/ready filtró detalle interno: {}", body_rdy_n));
        }

        // 3) Saturación de pool (max_connections=1, acquire_timeout=1s) -> 503 y recuperación automática al liberar
        let mut sat_cfg = Config::from_env();
        sat_cfg.pg_pool_max_connections = 1;
        sat_cfg.pg_pool_min_connections = 1;
        sat_cfg.pg_pool_acquire_timeout_secs = 1;
        let sat_pool = Arc::new(
            sqlx::postgres::PgPoolOptions::new()
                .max_connections(1)
                .acquire_timeout(std::time::Duration::from_secs(1))
                .connect(&db_url)
                .await
                .map_err(|e| e.to_string())?,
        );
        let addr_sat = spawn_test_server_opt(Some(sat_pool.clone()), sat_cfg).await;
        let held_conn = sat_pool.acquire().await.map_err(|e| e.to_string())?;
        let (st_live_sat, _, _) = http_req(addr_sat, "GET", "/api/health/live", None, &[], None).await;
        let (st_rdy_sat, _, body_rdy_sat) = http_req(addr_sat, "GET", "/api/health/ready", None, &[], None).await;
        if st_live_sat != StatusCode::OK || st_rdy_sat != StatusCode::SERVICE_UNAVAILABLE {
            return Err(format!(
                "Probe bajo pool saturado inesperado: live={} ready={} body={}",
                st_live_sat, st_rdy_sat, body_rdy_sat
            ));
        }
        drop(held_conn);
        let (st_rdy_rec, _, body_rdy_rec) = http_req(addr_sat, "GET", "/api/health/ready", None, &[], None).await;
        if st_rdy_rec != StatusCode::OK {
            return Err(format!("Probe debió recuperarse a 200 al liberar pool: {} {}", st_rdy_rec, body_rdy_rec));
        }
        sat_pool.close().await;

        // 4) Migraciones incompatibles (BD vacía sin _sqlx_migrations) -> 503 migrations_compatible=false
        sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", empty_db))
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query(&format!("CREATE DATABASE \"{}\"", empty_db))
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let mut empty_url_parsed = url::Url::parse(&db_url).map_err(|e| e.to_string())?;
        empty_url_parsed.set_path(&format!("/{}", empty_db));
        let empty_url = empty_url_parsed.to_string();
        let empty_pool = Arc::new(create_pool(&empty_url).await.map_err(|e| e.to_string())?);
        let addr_empty = spawn_test_server_opt(Some(empty_pool.clone()), Config::from_env()).await;
        let (st_mig_rdy, _, body_mig_rdy) = http_req(addr_empty, "GET", "/api/health/ready", None, &[], None).await;
        let mig_v: Value = serde_json::from_str(&body_mig_rdy).map_err(|e| e.to_string())?;
        if st_mig_rdy != StatusCode::SERVICE_UNAVAILABLE
            || mig_v["checks"]["database_connected"].as_bool() != Some(true)
            || mig_v["checks"]["migrations_compatible"].as_bool() != Some(false)
        {
            return Err(format!("health/ready sin migraciones inesperado: {} {}", st_mig_rdy, body_mig_rdy));
        }
        empty_pool.close().await;

        // 5) Login consolidado + /api/auth/me + efecto inmediato de mutaciones (0 caché obsoleta)
        let r_login = http_req_raw(
            addr,
            "POST",
            "/api/auth/login",
            None,
            &[("X-Forwarded-For", "127.0.0.71")],
            Some(json!({ "username": uname, "password": pw }).to_string().as_bytes()),
        )
        .await;
        if r_login.status != StatusCode::OK {
            return Err(format!("Login 5C falló: {} {}", r_login.status, r_login.body));
        }
        let tok1 = assert_cookie_login_response(&r_login, "5C login")?;

        let (st, _, body) = http_req(addr, "GET", "/api/auth/me", Some(&tok1), &[], None).await;
        if st != StatusCode::OK {
            return Err(format!("/api/auth/me falló: {} {}", st, body));
        }
        let me_v: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        if me_v["allowed_bases"].as_array().map(|a| a.len()) != Some(1)
            || me_v["allowed_bases"][0]["id"].as_str() != Some(&b1_id.to_string())
            || me_v["allowed_systems"].as_array().map(|a| a.len()) != Some(1)
            || me_v["allowed_systems"][0]["code"].as_str() != Some(sys1_code.as_str())
        {
            return Err(format!("Alcance /api/auth/me inesperado: {}", body));
        }

        let (st, _, _) = http_req(addr, "GET", "/api/dashboard/customer-recurrence?limit=10", Some(&tok1), &[], None).await;
        if st != StatusCode::OK {
            return Err(format!("recurrence permitido debió devolver 200, dio {}", st));
        }

        // Mutación de permisos en BD -> efecto inmediato sin relogin
        sqlx::query("UPDATE roles SET permissions = $1 WHERE id = $2")
            .bind(json!({
                "can_view_dashboard": true,
                "can_view_dashboard_recurrence": false,
                "can_view_dashboard_warranties": false
            }))
            .bind(role_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let (st_rev, _, _) = http_req(addr, "GET", "/api/dashboard/customer-recurrence?limit=10", Some(&tok1), &[], None).await;
        if st_rev != StatusCode::FORBIDDEN {
            return Err(format!("Revocación permiso en rol debió surtir efecto inmediato (403), dio {}", st_rev));
        }
        sqlx::query("UPDATE roles SET permissions = $1 WHERE id = $2")
            .bind(json!({
                "can_view_dashboard": true,
                "can_view_dashboard_recurrence": true,
                "can_view_dashboard_warranties": true
            }))
            .bind(role_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        // Cambio inmediato de user_bases / user_systems
        sqlx::query("DELETE FROM user_bases WHERE user_id = $1")
            .bind(u1_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2)")
            .bind(u1_id)
            .bind(b2_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("DELETE FROM user_systems WHERE user_id = $1")
            .bind(u1_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO user_systems (user_id, system_id) VALUES ($1, $2)")
            .bind(u1_id)
            .bind(sys2_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let (st_sc, _, body_sc) = http_req(addr, "GET", "/api/auth/me", Some(&tok1), &[], None).await;
        let me_sc: Value = serde_json::from_str(&body_sc).map_err(|e| e.to_string())?;
        if st_sc != StatusCode::OK
            || me_sc["allowed_bases"].as_array().map(|a| a.len()) != Some(1)
            || me_sc["allowed_bases"][0]["id"].as_str() != Some(&b2_id.to_string())
            || me_sc["allowed_systems"].as_array().map(|a| a.len()) != Some(1)
            || me_sc["allowed_systems"][0]["code"].as_str() != Some(sys2_code.as_str())
        {
            return Err(format!("Cambio inmediato de bases/sistemas falló: {} {}", st_sc, body_sc));
        }

        // must_change_password = TRUE -> inmediato 403 en API de negocio
        sqlx::query("UPDATE users SET must_change_password = TRUE WHERE id = $1")
            .bind(u1_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let (st_mcp, _, _) = http_req(addr, "GET", "/api/dashboard/customer-recurrence?limit=10", Some(&tok1), &[], None).await;
        if st_mcp != StatusCode::FORBIDDEN {
            return Err(format!("must_change_password=TRUE debió bloquear con 403, dio {}", st_mcp));
        }
        sqlx::query("UPDATE users SET must_change_password = FALSE WHERE id = $1")
            .bind(u1_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        // CSRF sin X-CSRF-Token -> 403
        let cookie_hdr = format!("{}={}; {}={}", SESSION_COOKIE_NAME, tok1, CSRF_COOKIE_NAME, derive_csrf_token(&tok1));
        let (st_csrf, _, _) = http_req(addr, "POST", "/api/auth/logout", None, &[("Cookie", &cookie_hdr)], None).await;
        if st_csrf != StatusCode::FORBIDDEN {
            return Err(format!("POST sin X-CSRF-Token debió ser 403, dio {}", st_csrf));
        }

        // Revocación / expiración de sesión -> inmediato 401
        sqlx::query("UPDATE user_sessions SET expires_at = NOW() - INTERVAL '1 minute' WHERE user_id = $1")
            .bind(u1_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let (st_rev_s, _, _) = http_req(addr, "GET", "/api/auth/me", Some(&tok1), &[], None).await;
        if st_rev_s != StatusCode::UNAUTHORIZED {
            return Err(format!("Sesión expirada debió dar 401, dio {}", st_rev_s));
        }

        // Logout con CSRF válido -> revoca sesión en BD y rechaza inmediatamente el token previo con 401
        let r_login2 = http_req_raw(
            addr,
            "POST",
            "/api/auth/login",
            None,
            &[("X-Forwarded-For", "127.0.0.73")],
            Some(json!({ "username": uname, "password": pw }).to_string().as_bytes()),
        )
        .await;
        let tok2 = assert_cookie_login_response(&r_login2, "5C logout test login")?;
        let (st_lo, _, _) = http_req(addr, "POST", "/api/auth/logout", Some(&tok2), &[], None).await;
        if st_lo != StatusCode::OK {
            return Err(format!("POST /api/auth/logout válido falló: {}", st_lo));
        }
        let (st_post_lo, _, _) = http_req(addr, "GET", "/api/auth/me", Some(&tok2), &[], None).await;
        if st_post_lo != StatusCode::UNAUTHORIZED {
            return Err(format!("Sesión cerrada vía logout debió dar 401 inmediato, dio {}", st_post_lo));
        }

        // Fallback legacy users.base_id + desactivación inmediata de usuario / rol -> 401
        let r_leg = http_req_raw(
            addr,
            "POST",
            "/api/auth/login",
            None,
            &[("X-Forwarded-For", "127.0.0.72")],
            Some(json!({ "username": uname_legacy, "password": pw }).to_string().as_bytes()),
        )
        .await;
        let tok_leg = assert_cookie_login_response(&r_leg, "5C legacy login")?;
        let (st_leg, _, body_leg) = http_req(addr, "GET", "/api/auth/me", Some(&tok_leg), &[], None).await;
        let me_leg: Value = serde_json::from_str(&body_leg).map_err(|e| e.to_string())?;
        if st_leg != StatusCode::OK
            || me_leg["allowed_bases"].as_array().map(|a| a.len()) != Some(1)
            || me_leg["allowed_bases"][0]["id"].as_str() != Some(&b1_id.to_string())
        {
            return Err(format!("Legacy users.base_id fallback falló: {} {}", st_leg, body_leg));
        }

        sqlx::query("UPDATE users SET is_active = FALSE WHERE id = $1")
            .bind(u_legacy_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let (st_u_inact, _, _) = http_req(addr, "GET", "/api/auth/me", Some(&tok_leg), &[], None).await;
        if st_u_inact != StatusCode::UNAUTHORIZED {
            return Err(format!("Usuario desactivado debió dar 401 inmediato, dio {}", st_u_inact));
        }

        sqlx::query("UPDATE users SET is_active = TRUE WHERE id = $1")
            .bind(u_legacy_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("UPDATE roles SET is_active = FALSE WHERE id = $1")
            .bind(role_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        let (st_r_inact, _, _) = http_req(addr, "GET", "/api/auth/me", Some(&tok_leg), &[], None).await;
        if st_r_inact != StatusCode::UNAUTHORIZED {
            return Err(format!("Rol desactivado debió dar 401 inmediato, dio {}", st_r_inact));
        }

        Ok(())
    }
    .await;

    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", empty_db))
        .execute(&pool)
        .await;
    tracker.cleanup(&pool).await;

    if let Err(e) = res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn db_order_versions_lookup_and_scope_isolation() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let cust_prefix = format!("VERLKP_{}_", tag);
    let mut tracker = CleanupTracker {
        cust_prefix: cust_prefix.clone(),
        ..Default::default()
    };

    let b1_id = Uuid::new_v4();
    let b2_id = Uuid::new_v4();
    let s1_id = Uuid::new_v4();
    let s2_id = Uuid::new_v4();
    let u_glob_id = Uuid::new_v4();
    let u_sc_id = Uuid::new_v4();
    let r_glob_id = Uuid::new_v4();
    let r_op_id = Uuid::new_v4();

    let s1_code = format!("SYSV1_{}", tag);
    let s2_code = format!("SYSV2_{}", tag);
    let u_glob_name = format!("VERGLOB{}", &tag[..5]);
    let u_sc_name = format!("VERSCOP{}", &tag[..5]);

    tracker.base_ids.extend([b1_id, b2_id]);
    tracker.system_ids.extend([s1_id, s2_id]);
    tracker.system_codes.extend([s1_code.clone(), s2_code.clone()]);
    tracker.user_ids.extend([u_glob_id, u_sc_id]);
    tracker.usernames.extend([u_glob_name.clone(), u_sc_name.clone()]);
    tracker.role_ids.extend([r_glob_id, r_op_id]);

    let res: Result<(), String> = async {
        sqlx::query("INSERT INTO bases (id, code, name) VALUES ($1, $2, $3), ($4, $5, $6)")
            .bind(b1_id)
            .bind(format!("VB1{}", &tag[..4]))
            .bind(format!("Ver Base 1 {}", tag))
            .bind(b2_id)
            .bind(format!("VB2{}", &tag[..4]))
            .bind(format!("Ver Base 2 {}", tag))
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO external_systems (id, code, name) VALUES ($1, $2, $3), ($4, $5, $6)")
            .bind(s1_id)
            .bind(&s1_code)
            .bind(&s1_code)
            .bind(s2_id)
            .bind(&s2_code)
            .bind(&s2_code)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        sqlx::query(
            "INSERT INTO roles (id, code, name, department, hierarchy_rank, permissions, is_active) VALUES ($1, $2, $3, 'OPERACIONES', 100, $4, TRUE), ($5, $6, $7, 'OPERACIONES', 50, $8, TRUE)",
        )
        .bind(r_glob_id)
        .bind(format!("RGV{}", &tag[..5]))
        .bind("Gerente Ver")
        .bind(json!({ "can_view_governance": true, "can_manage_governance": true, "can_move_out_of_ense": true }))
        .bind(r_op_id)
        .bind(format!("ROV{}", &tag[..5]))
        .bind("Supervisor Ver")
        .bind(json!({ "can_move_out_of_ense": true }))
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

        let pw_hash = hash_password("VerTestPass#2026").map_err(|e| e.to_string())?;
        sqlx::query(
            "INSERT INTO users (id, username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, $2, 'Global Ver', $3, $4, TRUE, TRUE, TRUE, FALSE), ($5, $6, 'Scoped Ver', $3, $7, FALSE, FALSE, TRUE, FALSE)",
        )
        .bind(u_glob_id)
        .bind(&u_glob_name)
        .bind(&pw_hash)
        .bind(r_glob_id)
        .bind(u_sc_id)
        .bind(&u_sc_name)
        .bind(r_op_id)
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2)")
            .bind(u_sc_id)
            .bind(b1_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO user_systems (user_id, system_id) VALUES ($1, $2)")
            .bind(u_sc_id)
            .bind(s1_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let wo1 = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, order_type, source_system, resolved_tab, priority_level, version) VALUES ($1, '000000001', 'Cli V1', $2, 'REPARACION', $3, 'EJECUTADA', 3, 7) RETURNING id",
        )
        .bind(format!("{}1", cust_prefix))
        .bind(b1_id)
        .bind(&s1_code)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;

        let wo2 = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, order_type, source_system, resolved_tab, priority_level, version) VALUES ($1, '000000002', 'Cli V2', $2, 'INSTALACION', $3, 'ANULADA', 2, 4) RETURNING id",
        )
        .bind(format!("{}2", cust_prefix))
        .bind(b2_id)
        .bind(&s2_code)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;

        tracker.wo_ids.extend([wo1, wo2]);

        let addr = spawn_test_server(pool.clone(), Config::from_env()).await;
        let (tok_glob, _) = create_user_session(&pool, u_glob_id, None).await.map_err(|e| e.to_string())?;
        let (tok_sc, _) = create_user_session(&pool, u_sc_id, None).await.map_err(|e| e.to_string())?;

        let (st_glob, _, body_glob) = http_req(
            addr,
            "POST",
            "/api/orders/versions",
            Some(&tok_glob),
            &[("Content-Type", "application/json")],
            Some(json!({ "order_ids": [wo1, wo2, wo1] }).to_string().as_bytes()),
        )
        .await;
        if st_glob != StatusCode::OK {
            return Err(format!("POST /api/orders/versions global falló: {} {}", st_glob, body_glob));
        }
        let v_glob: Value = serde_json::from_str(&body_glob).map_err(|e| e.to_string())?;
        if v_glob["versions"][wo1.to_string()].as_i64() != Some(7)
            || v_glob["versions"][wo2.to_string()].as_i64() != Some(4)
        {
            return Err(format!("Versiones devueltas inesperadas para global: {}", body_glob));
        }

        let (st_sc_ok, _, body_sc_ok) = http_req(
            addr,
            "POST",
            "/api/orders/versions",
            Some(&tok_sc),
            &[("Content-Type", "application/json")],
            Some(json!({ "order_ids": [wo1] }).to_string().as_bytes()),
        )
        .await;
        if st_sc_ok != StatusCode::OK {
            return Err(format!("POST /api/orders/versions dentro de alcance falló: {} {}", st_sc_ok, body_sc_ok));
        }

        let (st_sc_denied, _, _) = http_req(
            addr,
            "POST",
            "/api/orders/versions",
            Some(&tok_sc),
            &[("Content-Type", "application/json")],
            Some(json!({ "order_ids": [wo1, wo2] }).to_string().as_bytes()),
        )
        .await;
        if st_sc_denied != StatusCode::FORBIDDEN {
            return Err(format!("Consultar orden fuera de base/sistema debió dar 403, dio {}", st_sc_denied));
        }

        Ok(())
    }
    .await;

    tracker.cleanup(&pool).await;
    if let Err(e) = res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn db_operational_reset_under_jantrar_app_preserves_catalogs_and_audits() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();

    let is_super: bool = sqlx::query_scalar("SELECT rolsuper FROM pg_roles WHERE rolname = CURRENT_USER")
        .fetch_one(&pool)
        .await
        .unwrap_or(false);
    if !is_super {
        panic!("db_operational_reset_under_jantrar_app requiere instancia aislada con superusuario");
    }

    let base_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL o DATABASE_URL requerido");
    let reset_db = format!("jantrar_opreset_{}", tag.to_lowercase());
    let mut admin_url_parsed = url::Url::parse(&base_url).expect("URL Postgres válida");
    admin_url_parsed.set_path(&format!("/{}", reset_db));
    let reset_admin_url = admin_url_parsed.to_string();

    sqlx::query(&format!("CREATE DATABASE \"{}\"", reset_db))
        .execute(&pool)
        .await
        .expect("crear BD aislada reinicio operativo");

    let res: Result<(), String> = async {
        let admin_pool = create_pool(&reset_admin_url).await.map_err(|e| e.to_string())?;
        run_migrations(&admin_pool).await.map_err(|e| e.to_string())?;

        let script_sql = include_str!("../scripts/harden_pg_roles_and_audit.sql");
        sqlx::raw_sql(script_sql)
            .execute(&admin_pool)
            .await
            .map_err(|e| format!("harden_pg_roles_and_audit.sql falló: {}", e))?;

        let app_pw = format!("AppReset!{}", tag);
        sqlx::raw_sql(&format!("ALTER ROLE jantrar_app WITH PASSWORD '{}';", app_pw))
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;

        let base_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO bases (code, name) VALUES ($1, $2) RETURNING id",
        )
        .bind(format!("OR{}", &tag[..4]))
        .bind("Base Reinicio")
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let tech_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO technicians (full_name, base_id, is_active) VALUES ('TECNICO REINICIO', $1, TRUE) RETURNING id",
        )
        .bind(base_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        sqlx::query(
            "INSERT INTO brand_logos (name, mime_type, width_px, height_px, file_size_bytes, sha256_hex, image_data, is_active) VALUES ('Logo Preservado', 'image/png', 512, 512, 4, 'deadbeef', E'\\\\x89504e47', TRUE)",
        )
        .execute(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let ger_role_id = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let sup_role_id = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM roles WHERE code = 'SUPERVISOR_MCT' LIMIT 1",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let ger_pw = "GerenteClave#2026";
        let sup_pw = "SupClave#2026";
        let ger_hash = hash_password(ger_pw).map_err(|e| e.to_string())?;
        let sup_hash = hash_password(sup_pw).map_err(|e| e.to_string())?;

        let ger_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Gerente Reinicio', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(format!("GERRES{}", &tag[..4]))
        .bind(&ger_hash)
        .bind(ger_role_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let sup_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Sup Reinicio', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(format!("SUPRES{}", &tag[..4]))
        .bind(&sup_hash)
        .bind(sup_role_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let batch_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO import_batches (file_name, user_id, source_system, total_records, new_records, updated_records, error_count, status) VALUES ('reset_test.xlsx', $1, 'JIREH_SPS', 1, 1, 0, 0, 'COMPLETADO') RETURNING id",
        )
        .bind(ger_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let wo_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, order_type, source_system, resolved_tab, priority_level, last_import_batch_id) VALUES ('RESET001', '000000001', 'Cli Reset', $1, 'INSTALACION', 'JIREH_SPS', 'ABIERTA', 3, $2) RETURNING id",
        )
        .bind(base_id)
        .bind(batch_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO external_order_references (work_order_id, source_system, external_customer_code, external_sequential) VALUES ($1, 'JIREH_SPS', 'RESET001', '000000001')")
            .bind(wo_id)
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO work_order_logs (work_order_id, user_id, action_type, title, notes) VALUES ($1, $2, 'GESTION', 'Bitácora inicial', 'Detalle')")
            .bind(wo_id)
            .bind(ger_id)
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO outside_ense_requests (batch_id, work_order_id, requested_by_user_id, request_reason, status) VALUES ($1, $2, $3, 'Prueba reset', 'PENDING')")
            .bind(Uuid::new_v4())
            .bind(wo_id)
            .bind(sup_id)
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO technician_route_history (work_order_id, technician_id, route_date, outcome) VALUES ($1, $2, CURRENT_DATE, 'ASSIGNED')")
            .bind(wo_id)
            .bind(tech_id)
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO technician_daily_assignments (technician_id, work_date, assigned_category_code, role_source) VALUES ($1, CURRENT_DATE, 'INSTALACION', 'MANUAL_OVERRIDE')")
            .bind(tech_id)
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO system_activity_logs (user_id, module, action_type, title, work_order_id) VALUES ($1, 'ORDENES', 'PRUEBA', 'Log con referencia OT', $2)")
            .bind(ger_id)
            .bind(wo_id)
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;

        admin_pool.close().await;

        let mut app_url_parsed = url::Url::parse(&reset_admin_url).map_err(|e| e.to_string())?;
        app_url_parsed.set_username("jantrar_app").map_err(|_| "bad user".to_string())?;
        app_url_parsed.set_password(Some(&app_pw)).map_err(|_| "bad pass".to_string())?;

        let mut cfg = Config::from_env();
        cfg.database_url = Some(app_url_parsed.to_string());
        cfg.migration_database_url = None;
        cfg.run_migrations_on_startup = false;
        cfg.cors_allowed_origins = vec!["http://localhost:5173".to_string()];

        let app_pool_arc = crate::init_db_pool_from_config(&cfg)
            .await
            .map_err(|e| format!("init app pool reset falló: {}", e))?
            .ok_or("app_pool None inesperado")?;
        let app_pool = (*app_pool_arc).clone();
        let addr = spawn_test_server(app_pool.clone(), cfg).await;

        let (tok_sup, _) = create_user_session(&app_pool, sup_id, None).await.map_err(|e| e.to_string())?;
        let (tok_ger, _) = create_user_session(&app_pool, ger_id, None).await.map_err(|e| e.to_string())?;

        // 1) No Gerencia -> 403
        let (st_sup, _, _) = http_req(
            addr,
            "POST",
            "/api/settings/operational-reset",
            Some(&tok_sup),
            &[("Content-Type", "application/json")],
            Some(json!({ "confirm_password": sup_pw }).to_string().as_bytes()),
        )
        .await;
        if st_sup != StatusCode::FORBIDDEN {
            return Err(format!("Supervisor debió recibir 403 en operational-reset, dio {}", st_sup));
        }

        // 2) Gerencia con contraseña incorrecta -> 403 y sin borrar órdenes
        let (st_bad_pw, _, b_bad_pw) = http_req(
            addr,
            "POST",
            "/api/settings/operational-reset",
            Some(&tok_ger),
            &[("Content-Type", "application/json")],
            Some(json!({ "confirm_password": "ClaveEquivocada!99" }).to_string().as_bytes()),
        )
        .await;
        if st_bad_pw != StatusCode::FORBIDDEN {
            return Err(format!("Contraseña errónea debió devolver 403, dio {} {}", st_bad_pw, b_bad_pw));
        }

        // 3) Gerencia con contraseña válida bajo rol operativo jantrar_app -> 200 OK
        let (st_ok, _, b_ok) = http_req(
            addr,
            "POST",
            "/api/settings/operational-reset",
            Some(&tok_ger),
            &[("Content-Type", "application/json")],
            Some(json!({ "confirm_password": ger_pw }).to_string().as_bytes()),
        )
        .await;
        if st_ok != StatusCode::OK {
            return Err(format!("Operational reset válido bajo jantrar_app falló: {} {}", st_ok, b_ok));
        }
        let body_json: Value = serde_json::from_str(&b_ok).map_err(|e| e.to_string())?;
        if body_json["deleted_work_orders"].as_u64() != Some(1)
            || body_json["deleted_import_batches"].as_u64() != Some(1)
            || body_json["deleted_outside_requests"].as_u64() != Some(1)
            || body_json["deleted_route_history"].as_u64() != Some(1)
            || body_json["deleted_external_refs"].as_u64() != Some(1)
            || body_json["deleted_daily_assignments"].as_u64() != Some(1)
        {
            return Err(format!("Conteos eliminados inesperados: {}", b_ok));
        }

        // 4) Verificar cero datos operativos y preservación íntegra de configuración/auditoría
        let op_left: (i64, i64, i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM work_orders), (SELECT COUNT(*) FROM work_order_logs), (SELECT COUNT(*) FROM import_batches), (SELECT COUNT(*) FROM outside_ense_requests), (SELECT COUNT(*) FROM technician_route_history), (SELECT COUNT(*) FROM external_order_references), (SELECT COUNT(*) FROM technician_daily_assignments)",
        )
        .fetch_one(&app_pool)
        .await
        .map_err(|e| e.to_string())?;
        if op_left != (0, 0, 0, 0, 0, 0, 0) {
            return Err(format!("Quedaron registros operativos tras reinicio: {:?}", op_left));
        }

        let preserved: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM users WHERE id IN ($1, $2)), (SELECT COUNT(*) FROM bases WHERE id = $3), (SELECT COUNT(*) FROM technicians WHERE id = $4), (SELECT COUNT(*) FROM brand_logos WHERE name = 'Logo Preservado'), (SELECT COUNT(*) FROM system_activity_logs WHERE action_type = 'REINICIO_OPERATIVO_SISTEMA')",
        )
        .bind(ger_id)
        .bind(sup_id)
        .bind(base_id)
        .bind(tech_id)
        .fetch_one(&app_pool)
        .await
        .map_err(|e| e.to_string())?;
        if preserved != (2, 1, 1, 1, 1) {
            return Err(format!("No se preservaron catálogos/auditoría correctamente: {:?}", preserved));
        }

        app_pool.close().await;
        Ok(())
    }
    .await;

    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", reset_db))
        .execute(&pool)
        .await;

    if let Err(e) = res {
        panic!("{}", e);
    }
}

fn build_multipart_backup(
    file_bytes: &[u8],
    fields: &[(&str, &str)],
) -> (String, Vec<u8>) {
    let boundary = format!("----OrdexaBackupBoundary{}", alpha_tag());
    let mut body = Vec::new();
    for (k, v) in fields {
        body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{}\"\r\n\r\n", k).as_bytes(),
        );
        body.extend_from_slice(v.as_bytes());
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"file\"; filename=\"test.ordexa.zip\"\r\nContent-Type: application/zip\r\n\r\n",
    );
    body.extend_from_slice(file_bytes);
    body.extend_from_slice(format!("\r\n--{}--\r\n", boundary).as_bytes());
    (format!("multipart/form-data; boundary={}", boundary), body)
}

#[tokio::test]
async fn db_portable_state_backup_and_restore_under_jantrar_app() {
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::ERROR)
        .with_test_writer()
        .try_init();
    let pool = connect_test_pool().await;
    let tag = alpha_tag();

    let is_super: bool = sqlx::query_scalar("SELECT rolsuper FROM pg_roles WHERE rolname = CURRENT_USER")
        .fetch_one(&pool)
        .await
        .unwrap_or(false);
    if !is_super {
        panic!("db_portable_state_backup_and_restore_under_jantrar_app requiere superusuario en instancia aislada");
    }

    let base_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL o DATABASE_URL requerido");

    let src_db = format!("ordexa_bak_src_{}", tag.to_lowercase());
    let dest_db = format!("ordexa_bak_dst_{}", tag.to_lowercase());
    let mut src_admin_u = url::Url::parse(&base_url).expect("URL Postgres válida");
    src_admin_u.set_path(&format!("/{}", src_db));
    let mut dst_admin_u = url::Url::parse(&base_url).expect("URL Postgres válida");
    dst_admin_u.set_path(&format!("/{}", dest_db));

    sqlx::query(&format!("CREATE DATABASE \"{}\"", src_db))
        .execute(&pool)
        .await
        .expect("crear BD origen respaldo");
    sqlx::query(&format!("CREATE DATABASE \"{}\"", dest_db))
        .execute(&pool)
        .await
        .expect("crear BD destino respaldo");

    let res: Result<(), String> = async {
        let src_admin = create_pool(src_admin_u.as_str()).await.map_err(|e| e.to_string())?;
        let dst_admin = create_pool(dst_admin_u.as_str()).await.map_err(|e| e.to_string())?;
        run_migrations(&src_admin).await.map_err(|e| e.to_string())?;
        run_migrations(&dst_admin).await.map_err(|e| e.to_string())?;

        let harden_sql = include_str!("../scripts/harden_pg_roles_and_audit.sql");
        sqlx::raw_sql(harden_sql)
            .execute(&src_admin)
            .await
            .map_err(|e| format!("harden src falló: {}", e))?;
        sqlx::raw_sql(harden_sql)
            .execute(&dst_admin)
            .await
            .map_err(|e| format!("harden dst falló: {}", e))?;

        let app_pw = format!("AppBak!{}", tag);
        sqlx::raw_sql(&format!("ALTER ROLE jantrar_app WITH PASSWORD '{}';", app_pw))
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;

        // 1) Poblar servidor ORIGEN con configuración personalizada (eliminando BIJ de semillas)
        sqlx::query("DELETE FROM bases WHERE code = 'BIJ'")
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;

        let custom_base_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO bases (code, name, is_active) VALUES ('PLT', 'Base Piloto Cloud', TRUE) RETURNING id",
        )
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        let custom_sys_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO external_systems (code, name, description, is_default, is_active) VALUES ('PILOTO_SYS', 'Sistema Piloto', 'Prueba portátil', FALSE, TRUE) RETURNING id",
        )
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        sqlx::query(
            "INSERT INTO system_column_mappings (system_id, source_column_name, target_field_key, is_required) VALUES ($1, 'COD_CLI', 'customer_code', TRUE)",
        )
        .bind(custom_sys_id)
        .execute(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        let contractor_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO contractors (name, is_active, allow_mixed_categories, allow_mct_exceptions, warranty_category_codes) VALUES ('Contratista Piloto', TRUE, FALSE, TRUE, ARRAY['GARANTIA_DE_SERVICIOS']) RETURNING id",
        )
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        sqlx::query(
            "INSERT INTO contractor_quota_groups (contractor_id, code, name, daily_max_orders, category_codes, is_catch_all, sort_order) VALUES ($1, 'GRP_PILOTO', 'Grupo Piloto', 9, ARRAY['INSTALACION'], TRUE, 1)",
        )
        .bind(contractor_id)
        .execute(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        let tech_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO technicians (code, full_name, base_id, contractor_id, is_active) VALUES ('TECHPLT1', 'TECNICO PILOTO UNO', $1, $2, TRUE) RETURNING id",
        )
        .bind(custom_base_id)
        .bind(contractor_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        let sector_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO sectors (name, code, base_id, color_hex, fill_opacity, polygon_geojson) VALUES ('SECTOR PILOTO POL', 'PLT-01', $1, '#0080FF', 0.4, $2) RETURNING id",
        )
        .bind(custom_base_id)
        .bind(json!({ "type": "Polygon", "coordinates": [[[ -88.0, 15.5 ], [ -87.9, 15.5 ], [ -87.9, 15.6 ], [ -88.0, 15.5 ]]] }))
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        sqlx::query(
            "INSERT INTO jireh_colonia_sectors (colonia_name, sector_id) VALUES ('COLONIA PILOTO UNO', $1)",
        )
        .bind(sector_id)
        .execute(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        sqlx::query(
            "INSERT INTO colonia_locations (colonia_name, base_id, latitude, longitude, source) VALUES ('COLONIA PILOTO UNO', $1, 15.501, -88.021, 'MANUAL')",
        )
        .bind(custom_base_id)
        .execute(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        let png_512 = include_bytes!("../assets/ordexa-icon-512.png");
        let png_192 = include_bytes!("../assets/ordexa-icon-192.png");
        let logo_sha = crate::services::state_backup::sha256_hex(png_512);
        sqlx::query(
            "INSERT INTO brand_logos (name, mime_type, width_px, height_px, file_size_bytes, image_data, icon_192_data, sha256_hex, is_active) VALUES ('Logo Portátil Piloto', 'image/png', 512, 512, $1, $2, $3, $4, TRUE)",
        )
        .bind(png_512.len() as i32)
        .bind(&png_512[..])
        .bind(&png_192[..])
        .bind(&logo_sha)
        .execute(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        let ger_role_id = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1",
        )
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        let sup_role_id = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM roles WHERE code = 'SUPERVISOR_MCT' LIMIT 1",
        )
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        let ofc_role_id = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM roles WHERE code = 'OFICIAL_MCT' LIMIT 1",
        )
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        let src_ger_pw = "GerenteBak#2026";
        let src_sup_pw = "SupBak#2026";
        let src_ofc_pw = "OficialBak#2026";
        let src_ger_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO users (username, full_name, email, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('GERORGBK', 'Gerente Origen', 'gerbak@jantrar.test', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password(src_ger_pw).map_err(|e| e.to_string())?)
        .bind(ger_role_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        let src_sup_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('SUPORGBK', 'Sup Origen', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password(src_sup_pw).map_err(|e| e.to_string())?)
        .bind(sup_role_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        let src_ofc_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO users (username, full_name, password_hash, role_id, base_id, all_bases, all_systems, is_active, must_change_password) VALUES ('OFICLG', 'Oficial Migrado', $1, $2, $3, FALSE, FALSE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password(src_ofc_pw).map_err(|e| e.to_string())?)
        .bind(ofc_role_id)
        .bind(custom_base_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2)")
            .bind(src_ofc_id)
            .bind(custom_base_id)
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO user_systems (user_id, system_id) VALUES ($1, $2)")
            .bind(src_ofc_id)
            .bind(custom_sys_id)
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;

        let batch_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO import_batches (file_name, user_id, source_system, total_records, new_records, updated_records, error_count, status) VALUES ('piloto_bak.xlsx', $1, 'PILOTO_SYS', 1, 1, 0, 0, 'COMPLETADO') RETURNING id",
        )
        .bind(src_ger_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        let wo_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO work_orders (internal_number, customer_code, sequential, customer_name, base_id, colonia, order_type, source_system, resolved_tab, priority_level, last_import_batch_id, scheduled_technician_id, scheduled_date) VALUES (42, 'CUSTBAK01', '000000042', 'Cliente Respaldo', $1, 'COLONIA PILOTO UNO', 'INSTALACION', 'PILOTO_SYS', 'ABIERTA', 2, $2, $3, CURRENT_DATE) RETURNING id",
        )
        .bind(custom_base_id)
        .bind(batch_id)
        .bind(tech_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO work_order_logs (work_order_id, user_id, action_type, title, notes) VALUES ($1, $2, 'GESTION', 'Nota portable', 'Bitácora conservada')")
            .bind(wo_id)
            .bind(src_ger_id)
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO outside_ense_requests (batch_id, work_order_id, requested_by_user_id, request_reason, status) VALUES ($1, $2, $3, 'Solicitud portable', 'PENDING')")
            .bind(Uuid::new_v4())
            .bind(wo_id)
            .bind(src_sup_id)
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO technician_route_history (work_order_id, technician_id, route_date, outcome) VALUES ($1, $2, CURRENT_DATE, 'ASSIGNED')")
            .bind(wo_id)
            .bind(tech_id)
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO technician_daily_assignments (technician_id, work_date, assigned_category_code, role_source) VALUES ($1, CURRENT_DATE, 'INSTALACION', 'MANUAL_OVERRIDE')")
            .bind(tech_id)
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;

        // 2) Crear cuenta bootstrap temporal en servidor DESTINO (donde BIJ aún existe por semilla de migración)
        let dst_ger_role_id = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1",
        )
        .fetch_one(&dst_admin)
        .await
        .map_err(|e| e.to_string())?;
        let dst_ger_pw = "DestBootstrap#2026";
        let dst_ger_id = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO users (username, full_name, email, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('DESTADMIN', 'Bootstrap Destino', 'gerbak@jantrar.test', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password(dst_ger_pw).map_err(|e| e.to_string())?)
        .bind(dst_ger_role_id)
        .fetch_one(&dst_admin)
        .await
        .map_err(|e| e.to_string())?;

        src_admin.close().await;
        dst_admin.close().await;

        // Levantar ambos servidores bajo rol operativo restringido jantrar_app
        let mut src_app_u = src_admin_u.clone();
        src_app_u.set_username("jantrar_app").map_err(|_| "src user".to_string())?;
        src_app_u.set_password(Some(&app_pw)).map_err(|_| "src pw".to_string())?;
        let mut dst_app_u = dst_admin_u.clone();
        dst_app_u.set_username("jantrar_app").map_err(|_| "dst user".to_string())?;
        dst_app_u.set_password(Some(&app_pw)).map_err(|_| "dst pw".to_string())?;

        let src_app_pool = create_pool(src_app_u.as_str()).await.map_err(|e| e.to_string())?;
        let dst_app_pool = create_pool(dst_app_u.as_str()).await.map_err(|e| e.to_string())?;

        let mut cfg = Config::from_env();
        cfg.cors_allowed_origins = vec!["http://localhost:5173".to_string()];
        let src_addr = spawn_test_server(src_app_pool.clone(), cfg.clone()).await;
        let dst_addr = spawn_test_server(dst_app_pool.clone(), cfg).await;

        let (tok_src_sup, _) = create_user_session(&src_app_pool, src_sup_id, None).await.map_err(|e| e.to_string())?;
        let (tok_src_ger, _) = create_user_session(&src_app_pool, src_ger_id, None).await.map_err(|e| e.to_string())?;
        let (tok_dst_ger, _) = create_user_session(&dst_app_pool, dst_ger_id, None).await.map_err(|e| e.to_string())?;

        // 3) Supervisor NO puede exportar ni inspeccionar ni restaurar -> 403
        let (st_sup_exp, _, _) = http_req(
            src_addr,
            "POST",
            "/api/settings/backup/export",
            Some(&tok_src_sup),
            &[("Content-Type", "application/json")],
            Some(json!({ "include_users": true, "include_orders": true, "confirm_password": src_sup_pw }).to_string().as_bytes()),
        )
        .await;
        if st_sup_exp != StatusCode::FORBIDDEN {
            return Err(format!("Supervisor debió recibir 403 en export, dio {}", st_sup_exp));
        }

        // 4) Contraseña incorrecta -> 403
        let (st_bad_pw, _, _) = http_req(
            src_addr,
            "POST",
            "/api/settings/backup/export",
            Some(&tok_src_ger),
            &[("Content-Type", "application/json")],
            Some(json!({ "include_users": true, "include_orders": true, "confirm_password": "WrongPassword!99" }).to_string().as_bytes()),
        )
        .await;
        if st_bad_pw != StatusCode::FORBIDDEN {
            return Err(format!("Export con contraseña inválida debió dar 403, dio {}", st_bad_pw));
        }

        // 5) Gerente ORIGEN descarga ZIP binario completo usando reqwest
        let http_cli = reqwest::Client::new();
        let src_csrf = derive_csrf_token(&tok_src_ger);
        let export_resp = http_cli
            .post(format!("http://{}/api/settings/backup/export", src_addr))
            .header("Cookie", format!("{}={}; {}={}", SESSION_COOKIE_NAME, tok_src_ger, CSRF_COOKIE_NAME, src_csrf))
            .header("X-CSRF-Token", src_csrf)
            .json(&json!({ "include_users": true, "include_orders": true, "confirm_password": src_ger_pw }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if export_resp.status() != StatusCode::OK {
            let st = export_resp.status();
            let err_txt = export_resp.text().await.unwrap_or_default();
            return Err(format!("Export válido falló: {} {}", st, err_txt));
        }
        let zip_bytes = export_resp.bytes().await.map_err(|e| e.to_string())?.to_vec();

        // 6) Inspección de archivo corrupto -> 400; inspección del respaldo real en DESTINO -> 200 compatible=true
        let (bad_ct, bad_body) = build_multipart_backup(b"not-a-zip", &[]);
        let (st_bad_zip, _, _) = http_req(
            dst_addr,
            "POST",
            "/api/settings/backup/inspect",
            Some(&tok_dst_ger),
            &[("Content-Type", &bad_ct)],
            Some(&bad_body),
        )
        .await;
        if st_bad_zip != StatusCode::BAD_REQUEST {
            return Err(format!("Inspect ZIP inválido debió dar 400, dio {}", st_bad_zip));
        }

        let (insp_ct, insp_body) = build_multipart_backup(&zip_bytes, &[]);
        let (st_insp, _, b_insp) = http_req(
            dst_addr,
            "POST",
            "/api/settings/backup/inspect",
            Some(&tok_dst_ger),
            &[("Content-Type", &insp_ct)],
            Some(&insp_body),
        )
        .await;
        if st_insp != StatusCode::OK {
            return Err(format!("Inspect respaldo válido falló: {} {}", st_insp, b_insp));
        }
        let insp_json: Value = serde_json::from_str(&b_insp).map_err(|e| e.to_string())?;
        if insp_json["compatible"].as_bool() != Some(true)
            || insp_json["manifest"]["counts"]["work_orders"].as_u64() != Some(1)
            || insp_json["manifest"]["counts"]["brand_logos"].as_u64() != Some(1)
            || insp_json["manifest"]["counts"]["users"].as_u64() != Some(3)
        {
            return Err(format!("Inspect inesperado: {}", b_insp));
        }

        // 7) Restaurar con contraseña incorrecta -> 403
        let (rest_bad_ct, rest_bad_body) = build_multipart_backup(
            &zip_bytes,
            &[
                ("restore_config", "true"),
                ("restore_users", "true"),
                ("restore_orders", "true"),
                ("replace_existing_orders", "false"),
                ("confirm_password", "ClaveMala!123"),
            ],
        );
        let (st_rest_bad, _, _) = http_req(
            dst_addr,
            "POST",
            "/api/settings/backup/restore",
            Some(&tok_dst_ger),
            &[("Content-Type", &rest_bad_ct)],
            Some(&rest_bad_body),
        )
        .await;
        if st_rest_bad != StatusCode::FORBIDDEN {
            return Err(format!("Restore con mala contraseña debió dar 403, dio {}", st_rest_bad));
        }

        // 8) Restaurar completo bajo jantrar_app en servidor DESTINO -> 200 OK
        let (rest_ct, rest_body) = build_multipart_backup(
            &zip_bytes,
            &[
                ("restore_config", "true"),
                ("restore_users", "true"),
                ("restore_orders", "true"),
                ("replace_existing_orders", "false"),
                ("confirm_password", dst_ger_pw),
            ],
        );
        let (st_rest, _, b_rest) = http_req(
            dst_addr,
            "POST",
            "/api/settings/backup/restore",
            Some(&tok_dst_ger),
            &[("Content-Type", &rest_ct)],
            Some(&rest_body),
        )
        .await;
        if st_rest != StatusCode::OK {
            return Err(format!("Restore completo bajo jantrar_app falló: {} {}", st_rest, b_rest));
        }

        // 9) Verificar estado restaurado en DESTINO:
        //    - sesión actual DESTADMIN sigue activa (/api/auth/me == 200)
        //    - base eliminada BIJ no resucitó, PLT existe
        //    - logo activo coincide con SHA-256
        //    - usuario migrado OFICLG puede iniciar sesión con su contraseña original
        //    - secuencia work_orders.internal_number continúa desde >= 43
        let (st_me, _, _) = http_req(dst_addr, "GET", "/api/auth/me", Some(&tok_dst_ger), &[], None).await;
        if st_me != StatusCode::OK {
            return Err(format!("La sesión del Gerente restaurador se perdió tras restore: {}", st_me));
        }

        let (st_brand, _, b_brand) = http_req(dst_addr, "GET", "/api/branding/active", None, &[], None).await;
        if st_brand != StatusCode::OK || !b_brand.contains("\"has_custom_logo\":true") {
            return Err(format!("Branding activo no restaurado: {} {}", st_brand, b_brand));
        }

        let (st_login_migrated, _, b_login_migrated) = http_req(
            dst_addr,
            "POST",
            "/api/auth/login",
            None,
            &[("Origin", "http://localhost:5173")],
            Some(json!({ "username": "OFICLG", "password": src_ofc_pw }).to_string().as_bytes()),
        )
        .await;
        if st_login_migrated != StatusCode::OK {
            return Err(format!("Usuario migrado OFICLG no pudo iniciar sesión en destino: {} {}", st_login_migrated, b_login_migrated));
        }

        let checks: (i64, i64, i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM bases WHERE code = 'BIJ'), (SELECT COUNT(*) FROM bases WHERE code = 'PLT'), (SELECT COUNT(*) FROM sectors WHERE name = 'SECTOR PILOTO POL'), (SELECT COUNT(*) FROM work_orders WHERE customer_code = 'CUSTBAK01' AND internal_number = 42), (SELECT COUNT(*) FROM work_order_logs WHERE title = 'Nota portable'), (SELECT COUNT(*) FROM outside_ense_requests WHERE request_reason = 'Solicitud portable'), (SELECT COUNT(*) FROM system_activity_logs WHERE action_type = 'RESPALDO_ESTADO_RESTAURADO')",
        )
        .fetch_one(&dst_app_pool)
        .await
        .map_err(|e| e.to_string())?;
        if checks != (0, 1, 1, 1, 1, 1, 1) {
            return Err(format!("Estado restaurado inconsistente: {:?}", checks));
        }

        let next_num: i64 = sqlx::query_scalar(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, order_type, source_system, resolved_tab, priority_level) VALUES ('CUSTBAK02', '000000043', 'Siguiente OT', $1, 'INSTALACION', 'PILOTO_SYS', 'ABIERTA', 3) RETURNING internal_number",
        )
        .bind(custom_base_id)
        .fetch_one(&dst_app_pool)
        .await
        .map_err(|e| e.to_string())?;
        if next_num < 43 {
            return Err(format!("Secuencia internal_number desincronizada tras restore: {}", next_num));
        }

        src_app_pool.close().await;
        dst_app_pool.close().await;
        Ok(())
    }
    .await;

    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", src_db))
        .execute(&pool)
        .await;
    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", dest_db))
        .execute(&pool)
        .await;

    if let Err(e) = res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn db_0058_fresh_install_has_zero_jireh_or_branch_residues() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag().to_lowercase();
    let base_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL o DATABASE_URL requerido");

    let clean_db = format!("ordexa_clean_{}", tag);
    let mut clean_u = url::Url::parse(&base_url).expect("URL Postgres válida");
    clean_u.set_path(&format!("/{}", clean_db));

    sqlx::query(&format!("CREATE DATABASE \"{}\"", clean_db))
        .execute(&pool)
        .await
        .expect("crear BD virgen de prueba");

    let check_res: Result<(), String> = async {
        let clean_pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(4)
            .connect(clean_u.as_str())
            .await
            .map_err(|e| e.to_string())?;

        crate::db::run_migrations(&clean_pool)
            .await
            .map_err(|e| format!("run_migrations en BD virgen: {}", e))?;

        let counts: (i64, i64, i64, i64, i64, i64, i64, i64, i64, i64) = sqlx::query_as(
            r#"
            SELECT
                (SELECT COUNT(*) FROM external_systems),
                (SELECT COUNT(*) FROM system_column_mappings),
                (SELECT COUNT(*) FROM bases),
                (SELECT COUNT(*) FROM jireh_base_mappings),
                (SELECT COUNT(*) FROM order_type_configs),
                (SELECT COUNT(*) FROM contractors),
                (SELECT COUNT(*) FROM technicians),
                (SELECT COUNT(*) FROM mct_tracking_statuses WHERE code = 'PENDIENTE_CIERRE_JIREH'),
                (SELECT COUNT(*) FROM origin_admin_queue_patterns WHERE pattern IN ('MCT CNB', 'MONITOREO CNB', 'COORDINACION ENSE')),
                (SELECT COUNT(*) FROM roles WHERE company_scope ILIKE '%Cablenet%')
            "#,
        )
        .fetch_one(&clean_pool)
        .await
        .map_err(|e| e.to_string())?;

        if counts != (0, 0, 0, 0, 0, 0, 0, 0, 0, 0) {
            return Err(format!("Instalación nueva conservó residuos inesperados: {:?}", counts));
        }

        let ger_name: String =
            sqlx::query_scalar("SELECT name FROM roles WHERE code = 'GERENCIA_ENSE'")
                .fetch_one(&clean_pool)
                .await
                .map_err(|e| e.to_string())?;
        if ger_name != "Gerencia General" {
            return Err(format!("Nombre esperado 'Gerencia General', obtuvo '{}'", ger_name));
        }

        clean_pool.close().await;
        Ok(())
    }
    .await;

    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", clean_db))
        .execute(&pool)
        .await;

    if let Err(e) = check_res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn test_technician_base_unlink_and_mapping_bases() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let cfg = Config::from_env();
    let addr = spawn_test_server(pool.clone(), cfg).await;
    let global_uname = format!("UNLINKGLOB{}", tag);
    let scoped_uname = format!("UNLINSCOP{}", tag);
    let mut tracker = CleanupTracker {
        cust_prefix: format!("UNLINKCUST{}", tag),
        usernames: vec![global_uname.clone(), scoped_uname.clone()],
        ..Default::default()
    };

    let test_res: Result<(), String> = async {
        let base_a_code = format!("UA{}", &tag[..4]);
        let base_b_code = format!("UB{}", &tag[..4]);
        let base_a_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name) VALUES ($1, $2) RETURNING id",
        )
        .bind(&base_a_code)
        .bind(format!("BASE UNLINK A {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        let base_b_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name) VALUES ($1, $2) RETURNING id",
        )
        .bind(&base_b_code)
        .bind(format!("BASE UNLINK B {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.base_ids.extend([base_a_id, base_b_id]);

        let contractor_id: Uuid = sqlx::query_scalar(
            "INSERT INTO contractors (name, is_active) VALUES ($1, TRUE) RETURNING id",
        )
        .bind(format!("EMP UNLINK {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.contractor_ids.push(contractor_id);

        let ger_role_id: Uuid =
            sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
                .fetch_one(&pool)
                .await
                .map_err(|e| e.to_string())?;
        let sup_role_id: Uuid =
            sqlx::query_scalar("SELECT id FROM roles WHERE code = 'SUPERVISOR_MCT' LIMIT 1")
                .fetch_one(&pool)
                .await
                .map_err(|e| e.to_string())?;

        let pw_hash = hash_password("ClaveUnlink2026!").map_err(|e| e.to_string())?;
        let global_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Global Unlink', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&global_uname)
        .bind(&pw_hash)
        .bind(ger_role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        let scoped_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, base_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Scoped Unlink', $2, $3, $4, FALSE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&scoped_uname)
        .bind(&pw_hash)
        .bind(sup_role_id)
        .bind(base_a_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.extend([global_uid, scoped_uid]);

        sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2)")
            .bind(scoped_uid)
            .bind(base_a_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let (global_tok, _) = create_user_session(&pool, global_uid, None)
            .await
            .map_err(|e| e.to_string())?;
        let (scoped_tok, _) = create_user_session(&pool, scoped_uid, None)
            .await
            .map_err(|e| e.to_string())?;

        // 1) Crear técnico en Base A
        let (st_create, _, body_create) = http_req(
            addr,
            "POST",
            "/api/technicians",
            Some(&global_tok),
            &[],
            Some(
                json!({
                    "full_name": format!("TEC UNLINK {}", tag),
                    "code": format!("DNI{}", tag),
                    "base_id": base_a_id,
                    "contractor_id": contractor_id,
                })
                .to_string()
                .as_bytes(),
            ),
        )
        .await;
        if st_create != StatusCode::OK {
            return Err(format!("create_technician falló {}: {}", st_create, body_create));
        }
        let tech_json: Value = serde_json::from_str(&body_create).map_err(|e| e.to_string())?;
        let tech_id = Uuid::parse_str(tech_json["id"].as_str().unwrap_or_default())
            .map_err(|e| e.to_string())?;
        tracker.tech_ids.push(tech_id);

        // Orden de prueba para verificar base en homologación y bloqueo de programación sin base
        let ext_tech_name = format!("EXT TECH {}", tag);
        let (wo_id, wo_version): (Uuid, i32) = sqlx::query_as(
            "INSERT INTO work_orders (customer_code, order_type, jireh_official_status, jireh_official_tech, base_id, source_system) VALUES ($1, 'INSTALACION', 'PENDIENTE', $2, $3, 'JIREH_SPS') RETURNING id, version",
        )
        .bind(format!("{}01", tracker.cust_prefix))
        .bind(&ext_tech_name)
        .bind(base_b_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.wo_ids.push(wo_id);

        // Homologar técnico externo -> técnico oficial
        let (st_map, _, body_map) = http_req(
            addr,
            "POST",
            "/api/technicians/jireh-mappings",
            Some(&global_tok),
            &[],
            Some(
                json!({
                    "jireh_tech_name": ext_tech_name,
                    "technician_id": tech_id,
                })
                .to_string()
                .as_bytes(),
            ),
        )
        .await;
        if st_map != StatusCode::OK {
            return Err(format!("save_jireh_technician_mapping falló {}: {}", st_map, body_map));
        }

        // Verificar que jireh-mappings incluye base del técnico y bases de origen de OTs
        let (st_list_map, _, body_list_map) = http_req(
            addr,
            "GET",
            "/api/technicians/jireh-mappings",
            Some(&global_tok),
            &[],
            None,
        )
        .await;
        if st_list_map != StatusCode::OK {
            return Err(format!("list_jireh_technician_mappings falló {}", st_list_map));
        }
        let mappings: Vec<Value> = serde_json::from_str(&body_list_map).map_err(|e| e.to_string())?;
        let found = mappings
            .iter()
            .find(|m| m["jireh_tech_name"].as_str() == Some(ext_tech_name.as_str()))
            .ok_or_else(|| "No apareció el mapeo creado en jireh-mappings".to_string())?;
        if found["base_id"].as_str() != Some(&base_a_id.to_string())
            || found["base_code"].as_str() != Some(&base_a_code)
            || !found["origin_base_names"].as_str().unwrap_or("").contains(&base_b_code)
        {
            return Err(format!("Metadatos de base incompletos en jireh-mappings: {}", found));
        }

        // 2) No se puede eliminar Base A mientras tenga técnico asignado
        let (st_del_blocked, _, _) = http_req(
            addr,
            "DELETE",
            &format!("/api/bases/{}", base_a_id),
            Some(&global_tok),
            &[],
            None,
        )
        .await;
        if st_del_blocked != StatusCode::BAD_REQUEST {
            return Err(format!("Eliminar base con técnico debía dar 400, obtuvo {}", st_del_blocked));
        }

        // 3) Usuario restringido a Base A NO puede desvincular técnico de su base (403)
        let (st_scoped_unlink, _, _) = http_req(
            addr,
            "POST",
            &format!("/api/technicians/{}/unlink-base", tech_id),
            Some(&scoped_tok),
            &[],
            None,
        )
        .await;
        if st_scoped_unlink != StatusCode::FORBIDDEN {
            return Err(format!("Usuario no global debía recibir 403 al desvincular base, obtuvo {}", st_scoped_unlink));
        }

        // 4) Admin global desvincula técnico de Base A -> base_id null -> Base A ya se puede eliminar
        let (st_unlink, _, body_unlink) = http_req(
            addr,
            "POST",
            &format!("/api/technicians/{}/unlink-base", tech_id),
            Some(&global_tok),
            &[],
            None,
        )
        .await;
        if st_unlink != StatusCode::OK {
            return Err(format!("unlink_technician_base falló {}: {}", st_unlink, body_unlink));
        }
        let unlinked_json: Value = serde_json::from_str(&body_unlink).map_err(|e| e.to_string())?;
        if !unlinked_json["base_id"].is_null() {
            return Err(format!("Se esperaba base_id null tras desvincular: {}", unlinked_json));
        }

        // Mover usuario de prueba fuera de Base A antes de eliminar Base A
        sqlx::query("DELETE FROM user_bases WHERE user_id = $1")
            .bind(scoped_uid)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("UPDATE users SET base_id = $2 WHERE id = $1")
            .bind(scoped_uid)
            .bind(base_b_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let (st_del_ok, _, body_del_ok) = http_req(
            addr,
            "DELETE",
            &format!("/api/bases/{}", base_a_id),
            Some(&global_tok),
            &[],
            None,
        )
        .await;
        if st_del_ok != StatusCode::NO_CONTENT {
            return Err(format!("Base A debía poderse eliminar tras desvincular técnico ({}): {}", st_del_ok, body_del_ok));
        }

        // 5) Programar una OT a un técnico desvinculado de base debe rechazarse con 400
        let (st_sched, _, body_sched) = http_req(
            addr,
            "POST",
            "/api/orders/batch-schedule",
            Some(&global_tok),
            &[],
            Some(
                json!({
                    "order_ids": [wo_id],
                    "scheduled_date": "2026-12-20",
                    "scheduled_technician_id": tech_id,
                    "notes": "Prueba técnico sin base",
                    "expected_versions": { wo_id.to_string(): wo_version },
                })
                .to_string()
                .as_bytes(),
            ),
        )
        .await;
        if st_sched != StatusCode::BAD_REQUEST {
            return Err(format!("Programar técnico sin base debía dar 400, obtuvo {} ({})", st_sched, body_sched));
        }

        // 6) Reasignar técnico a Base B via PUT update_technician y luego limpiar via clear_base=true
        let (st_reassign, _, body_reassign) = http_req(
            addr,
            "PUT",
            &format!("/api/technicians/{}", tech_id),
            Some(&global_tok),
            &[],
            Some(
                json!({
                    "full_name": format!("TEC UNLINK {}", tag),
                    "code": format!("DNI{}", tag),
                    "contractor_id": contractor_id,
                    "base_id": base_b_id,
                })
                .to_string()
                .as_bytes(),
            ),
        )
        .await;
        if st_reassign != StatusCode::OK {
            return Err(format!("Reasignar base por PUT falló {}: {}", st_reassign, body_reassign));
        }
        let reassigned: Value = serde_json::from_str(&body_reassign).map_err(|e| e.to_string())?;
        if reassigned["base_id"].as_str() != Some(&base_b_id.to_string()) {
            return Err(format!("Base B no se guardó en PUT: {}", reassigned));
        }

        let (st_clear, _, body_clear) = http_req(
            addr,
            "PUT",
            &format!("/api/technicians/{}", tech_id),
            Some(&global_tok),
            &[],
            Some(
                json!({
                    "full_name": format!("TEC UNLINK {}", tag),
                    "code": format!("DNI{}", tag),
                    "contractor_id": contractor_id,
                    "base_id": serde_json::Value::Null,
                    "clear_base": true,
                })
                .to_string()
                .as_bytes(),
            ),
        )
        .await;
        if st_clear != StatusCode::OK {
            return Err(format!("clear_base=true en PUT falló {}: {}", st_clear, body_clear));
        }
        let cleared: Value = serde_json::from_str(&body_clear).map_err(|e| e.to_string())?;
        if !cleared["base_id"].is_null() {
            return Err(format!("clear_base=true debía dejar base_id null: {}", cleared));
        }

        Ok(())
    }
    .await;

    tracker.cleanup(&pool).await;
    if let Err(e) = test_res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn test_programadas_technician_count_and_strict_ordexa_filter() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let cfg = Config::from_env();
    let addr = spawn_test_server(pool.clone(), cfg).await;
    let uname = format!("PROGCNT{}", tag);
    let mut tracker = CleanupTracker {
        cust_prefix: format!("PROGCUST{}", tag),
        usernames: vec![uname.clone()],
        ..Default::default()
    };

    let test_res: Result<(), String> = async {
        let base_code = format!("PR{}", &tag[..4]);
        let base_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name) VALUES ($1, $2) RETURNING id",
        )
        .bind(&base_code)
        .bind(format!("BASE PROG {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.base_ids.push(base_id);

        let contractor_id: Uuid = sqlx::query_scalar(
            "INSERT INTO contractors (name, is_active) VALUES ($1, TRUE) RETURNING id",
        )
        .bind(format!("EMP PROG {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.contractor_ids.push(contractor_id);

        let ger_role_id: Uuid =
            sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
                .fetch_one(&pool)
                .await
                .map_err(|e| e.to_string())?;
        let pw_hash = hash_password("ClaveProg2026!").map_err(|e| e.to_string())?;
        let uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Prog Count Tester', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&uname)
        .bind(&pw_hash)
        .bind(ger_role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(uid);

        let (tok, _) = create_user_session(&pool, uid, None)
            .await
            .map_err(|e| e.to_string())?;

        let mut created_tech_ids = Vec::new();
        for suffix in ["A", "B"] {
            let (st, _, body) = http_req(
                addr,
                "POST",
                "/api/technicians",
                Some(&tok),
                &[],
                Some(
                    json!({
                        "full_name": format!("TEC PROG {} {}", suffix, tag),
                        "code": format!("P{}{}", suffix, &tag[..4]),
                        "base_id": base_id,
                        "contractor_id": contractor_id,
                    })
                    .to_string()
                    .as_bytes(),
                ),
            )
            .await;
            if st != StatusCode::OK {
                return Err(format!("POST /api/technicians {} failed: {} {}", suffix, st, body));
            }
            let val: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
            let parsed_id = Uuid::parse_str(val["id"].as_str().unwrap_or_default()).map_err(|e| e.to_string())?;
            created_tech_ids.push(parsed_id);
        }

        let tech_a_id = created_tech_ids[0];
        let tech_b_id = created_tech_ids[1];
        tracker.tech_ids.extend([tech_a_id, tech_b_id]);

        let insert_wo = |seq: &str,
                         status: &str,
                         resolved_tab: &str,
                         sched_tech: Option<Uuid>,
                         jireh_tech: Option<Uuid>,
                         excluded: bool| {
            let cust_code = format!("{}{}", tracker.cust_prefix, seq);
            let seq_owned = seq.to_string();
            let status_owned = status.to_string();
            let tab_owned = resolved_tab.to_string();
            let pool_ref = &pool;
            async move {
                sqlx::query_scalar::<_, Uuid>(
                    r#"
                    INSERT INTO work_orders (
                        customer_code, sequential, customer_name, base_id, order_type,
                        jireh_official_status, resolved_jireh_tech_id, scheduled_technician_id,
                        scheduled_date, source_system, resolved_tab, is_excluded_from_ense,
                        priority_level, origin_registered_at
                    )
                    VALUES ($1, $2, 'Cliente Prog', $3, 'REPARACION', $4, $5, $6, '2098-05-01', 'JIREH_SPS', $7, $8, 3, NOW())
                    RETURNING id
                    "#,
                )
                .bind(cust_code)
                .bind(seq_owned)
                .bind(base_id)
                .bind(status_owned)
                .bind(jireh_tech)
                .bind(sched_tech)
                .bind(tab_owned)
                .bind(excluded)
                .fetch_one(pool_ref)
                .await
                .map_err(|e| e.to_string())
            }
        };

        // 001: ABIERTA, ORDEXA=A, JIREH=A (cuenta en Abiertas y en OT con técnicos para A)
        tracker.wo_ids.push(insert_wo("001", "PENDIENTE", "ABIERTA", Some(tech_a_id), Some(tech_a_id), false).await?);
        // 002: ABIERTA, ORDEXA=A, JIREH=B (ORDEXA manda en OT con técnicos: cuenta para A, NO para B)
        tracker.wo_ids.push(insert_wo("002", "PENDIENTE", "ABIERTA", Some(tech_a_id), Some(tech_b_id), false).await?);
        // 003: ABIERTA sin ORDEXA, JIREH=A (vive en Abiertas, NO en OT con técnicos)
        tracker.wo_ids.push(insert_wo("003", "PENDIENTE", "ABIERTA", None, Some(tech_a_id), false).await?);
        // 004: EJECUTADA, ORDEXA=A, JIREH=A (no cuenta como abierta ni en OT con técnicos)
        tracker.wo_ids.push(insert_wo("004", "FINALIZADO", "EJECUTADA", Some(tech_a_id), Some(tech_a_id), false).await?);
        // 005: Fuera de área, ORDEXA=A, JIREH=A (excluida)
        tracker.wo_ids.push(insert_wo("005", "PENDIENTE", "ABIERTA", Some(tech_a_id), Some(tech_a_id), true).await?);

        // 1) GET /api/technicians devuelve ambos conteos separados
        let (st_techs, _, body_techs) = http_req(addr, "GET", "/api/technicians", Some(&tok), &[], None).await;
        if st_techs != StatusCode::OK {
            return Err(format!("GET /api/technicians falló: {} {}", st_techs, body_techs));
        }
        let techs_json: Vec<Value> = serde_json::from_str(&body_techs).map_err(|e| e.to_string())?;
        let tech_a_json = techs_json
            .iter()
            .find(|t| t["id"].as_str() == Some(&tech_a_id.to_string()))
            .ok_or("No se encontró Tech A")?;
        let tech_b_json = techs_json
            .iter()
            .find(|t| t["id"].as_str() == Some(&tech_b_id.to_string()))
            .ok_or("No se encontró Tech B")?;

        if tech_a_json["active_orders_count"].as_i64() != Some(3)
            || tech_a_json["scheduled_active_orders_count"].as_i64() != Some(2)
        {
            return Err(format!("Conteos incorrectos para Tech A: {}", tech_a_json));
        }
        if tech_b_json["active_orders_count"].as_i64() != Some(1)
            || tech_b_json["scheduled_active_orders_count"].as_i64() != Some(0)
        {
            return Err(format!("Conteos incorrectos para Tech B: {}", tech_b_json));
        }

        // 2) En OT con técnicos, filtrar por Tech B debe devolver 0 OTs (aunque JIREH diga B en 002)
        let (st_pb, _, body_pb) = http_req(
            addr,
            "GET",
            &format!("/api/orders?tab=programadas&bases={}&technicians={}&technician_mode=include&limit=50", base_code, tech_b_id),
            Some(&tok),
            &[],
            None,
        )
        .await;
        if st_pb != StatusCode::OK {
            return Err(format!("orders programadas Tech B falló: {} {}", st_pb, body_pb));
        }
        let ord_pb: Value = serde_json::from_str(&body_pb).map_err(|e| e.to_string())?;
        if ord_pb["orders"].as_array().map(|a| a.len()).unwrap_or(99) != 0 {
            return Err(format!("Tech B en programadas debía devolver 0 órdenes: {}", ord_pb));
        }

        // 3) En OT con técnicos, filtrar por Tech A debe devolver exactamente 001 y 002 (= 2)
        let (st_pa, _, body_pa) = http_req(
            addr,
            "GET",
            &format!("/api/orders?tab=programadas&bases={}&technicians={}&technician_mode=include&limit=50", base_code, tech_a_id),
            Some(&tok),
            &[],
            None,
        )
        .await;
        if st_pa != StatusCode::OK {
            return Err(format!("orders programadas Tech A falló: {} {}", st_pa, body_pa));
        }
        let ord_pa: Value = serde_json::from_str(&body_pa).map_err(|e| e.to_string())?;
        let mut seqs_pa: Vec<&str> = ord_pa["orders"]
            .as_array()
            .ok_or("orders array A")?
            .iter()
            .filter_map(|o| o["sequential"].as_str())
            .collect();
        seqs_pa.sort();
        if seqs_pa != vec!["001", "002"] {
            return Err(format!("Tech A en programadas esperaba [001, 002], obtuvo {:?}", seqs_pa));
        }

        // 4) Excluir Tech B en OT con técnicos NO oculta la orden 002 asignada en ORDEXA a Tech A
        let (st_pex, _, body_pex) = http_req(
            addr,
            "GET",
            &format!("/api/orders?tab=programadas&bases={}&technicians={}&technician_mode=exclude&limit=50", base_code, tech_b_id),
            Some(&tok),
            &[],
            None,
        )
        .await;
        if st_pex != StatusCode::OK {
            return Err(format!("orders programadas exclude Tech B falló: {} {}", st_pex, body_pex));
        }
        let ord_pex: Value = serde_json::from_str(&body_pex).map_err(|e| e.to_string())?;
        let mut seqs_pex: Vec<&str> = ord_pex["orders"]
            .as_array()
            .ok_or("orders array exclude B")?
            .iter()
            .filter_map(|o| o["sequential"].as_str())
            .collect();
        seqs_pex.sort();
        if seqs_pex != vec!["001", "002"] {
            return Err(format!("Exclude Tech B en programadas esperaba [001, 002], obtuvo {:?}", seqs_pex));
        }

        // 5) En Abiertas (pendientes), se mantiene el filtro por sistemas de origen (Tech A -> 003)
        let (st_open, _, body_open) = http_req(
            addr,
            "GET",
            &format!("/api/orders?tab=pendientes&bases={}&technicians={}&technician_mode=include&limit=50", base_code, tech_a_id),
            Some(&tok),
            &[],
            None,
        )
        .await;
        if st_open != StatusCode::OK {
            return Err(format!("orders pendientes Tech A falló: {} {}", st_open, body_open));
        }
        let ord_open: Value = serde_json::from_str(&body_open).map_err(|e| e.to_string())?;
        let seqs_open: Vec<&str> = ord_open["orders"]
            .as_array()
            .ok_or("orders array open A")?
            .iter()
            .filter_map(|o| o["sequential"].as_str())
            .collect();
        if seqs_open != vec!["003"] {
            return Err(format!("Tech A en Abiertas esperaba [003], obtuvo {:?}", seqs_open));
        }

        // 6) PUT /api/technicians/{id} preserva scheduled_active_orders_count = 2
        let (st_upd, _, body_upd) = http_req(
            addr,
            "PUT",
            &format!("/api/technicians/{}", tech_a_id),
            Some(&tok),
            &[],
            Some(
                json!({
                    "full_name": format!("TEC PROG A {} UPD", tag),
                    "code": format!("PA{}", &tag[..4]),
                    "base_id": base_id,
                    "contractor_id": contractor_id,
                })
                .to_string()
                .as_bytes(),
            ),
        )
        .await;
        if st_upd != StatusCode::OK {
            return Err(format!("PUT /api/technicians falló: {} {}", st_upd, body_upd));
        }
        let upd_json: Value = serde_json::from_str(&body_upd).map_err(|e| e.to_string())?;
        if upd_json["scheduled_active_orders_count"].as_i64() != Some(2) {
            return Err(format!("PUT /api/technicians debía preservar scheduled_active_orders_count=2: {}", upd_json));
        }

        Ok(())
    }
    .await;

    tracker.cleanup(&pool).await;
    if let Err(e) = test_res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn test_programadas_tech_mismatch_warning_and_audit_filter() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let cfg = Config::from_env();
    let addr = spawn_test_server(pool.clone(), cfg).await;
    let uname = format!("PROGMIS{}", tag);
    let adm_pat = format!("SAC_QUEUE_{}", tag);
    let mut tracker = CleanupTracker {
        cust_prefix: format!("PMISCUST{}", tag),
        usernames: vec![uname.clone()],
        ..Default::default()
    };

    let test_res: Result<(), String> = async {
        let base_code = format!("PM{}", &tag[..4]);
        let base_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name) VALUES ($1, $2) RETURNING id",
        )
        .bind(&base_code)
        .bind(format!("BASE PROG MIS {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.base_ids.push(base_id);

        let contractor_id: Uuid = sqlx::query_scalar(
            "INSERT INTO contractors (name, is_active) VALUES ($1, TRUE) RETURNING id",
        )
        .bind(format!("EMP PROG MIS {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.contractor_ids.push(contractor_id);

        sqlx::query("INSERT INTO origin_admin_queue_patterns (pattern, match_mode, is_active) VALUES ($1, 'EXACT', TRUE)")
            .bind(&adm_pat)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let ger_role_id: Uuid =
            sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
                .fetch_one(&pool)
                .await
                .map_err(|e| e.to_string())?;
        let pw_hash = hash_password("ClaveMis2026!").map_err(|e| e.to_string())?;
        let uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Prog Mismatch Tester', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&uname)
        .bind(&pw_hash)
        .bind(ger_role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(uid);

        let (tok, _) = create_user_session(&pool, uid, None)
            .await
            .map_err(|e| e.to_string())?;

        let mut tech_ids = Vec::new();
        for suffix in ["A", "B"] {
            let (st, _, body) = http_req(
                addr,
                "POST",
                "/api/technicians",
                Some(&tok),
                &[],
                Some(
                    json!({
                        "full_name": format!("TEC MIS {} {}", suffix, tag),
                        "code": format!("M{}{}", suffix, &tag[..4]),
                        "base_id": base_id,
                        "contractor_id": contractor_id,
                    })
                    .to_string()
                    .as_bytes(),
                ),
            )
            .await;
            if st != StatusCode::OK {
                return Err(format!("POST /api/technicians {} failed: {} {}", suffix, st, body));
            }
            let val: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
            tech_ids.push(Uuid::parse_str(val["id"].as_str().unwrap_or_default()).map_err(|e| e.to_string())?);
        }
        let tech_a_id = tech_ids[0];
        let tech_b_id = tech_ids[1];
        tracker.tech_ids.extend([tech_a_id, tech_b_id]);

        let insert_wo = |seq: &str,
                         sched_tech: Option<Uuid>,
                         jireh_tech_id: Option<Uuid>,
                         jireh_official_tech: Option<&str>| {
            let cust_code = format!("{}{}", tracker.cust_prefix, seq);
            let seq_owned = seq.to_string();
            let orig_owned = jireh_official_tech.map(str::to_string);
            let pool_ref = &pool;
            async move {
                sqlx::query_as::<_, (Uuid, i32)>(
                    r#"
                    INSERT INTO work_orders (
                        customer_code, sequential, customer_name, base_id, order_type,
                        jireh_official_status, jireh_official_tech, resolved_jireh_tech_id,
                        scheduled_technician_id, scheduled_date, source_system, resolved_tab,
                        is_excluded_from_ense, priority_level, origin_registered_at
                    )
                    VALUES ($1, $2, 'Cliente Mis', $3, 'INSTALACION', 'PENDIENTE', $4, $5, $6, '2098-06-01', 'JIREH_SPS', 'ABIERTA', FALSE, 3, NOW())
                    RETURNING id, version
                    "#,
                )
                .bind(cust_code)
                .bind(seq_owned)
                .bind(base_id)
                .bind(orig_owned)
                .bind(jireh_tech_id)
                .bind(sched_tech)
                .fetch_one(pool_ref)
                .await
                .map_err(|e| e.to_string())
            }
        };

        // 001: coincide (ORDEXA=A, JIREH homologado=A) -> MATCH
        let (wo1_id, _) = insert_wo("001", Some(tech_a_id), Some(tech_a_id), Some("JIR_TEC_A")).await?;
        // 002: discrepancia confirmada (ORDEXA=A, JIREH homologado=B) -> MISMATCH
        let (wo2_id, wo2_ver) = insert_wo("002", Some(tech_a_id), Some(tech_b_id), Some("JIR_TEC_B")).await?;
        // 003: origen no homologado en ABIERTA -> NULL (no falso positivo)
        let (wo3_id, _) = insert_wo("003", Some(tech_a_id), None, Some("EXTERNO_SIN_MAP")).await?;
        // 004: cola administrativa en ABIERTA -> NULL (no falso positivo)
        let (wo4_id, _) = insert_wo("004", Some(tech_a_id), Some(tech_b_id), Some(&adm_pat)).await?;
        // 005: abierta sin asignar en ORDEXA -> vive en Abiertas -> NULL
        let (wo5_id, _) = insert_wo("005", None, Some(tech_b_id), Some("JIR_TEC_B")).await?;
        tracker.wo_ids.extend([wo1_id, wo2_id, wo3_id, wo4_id, wo5_id]);

        // 1) Listado de OT con técnicos devuelve count_scheduled_tech_mismatch=1 y solo marca 002 como MISMATCH
        let (st, _, body) = http_req(
            addr,
            "GET",
            &format!("/api/orders?tab=programadas&bases={}&limit=50", base_code),
            Some(&tok),
            &[],
            None,
        )
        .await;
        if st != StatusCode::OK {
            return Err(format!("GET tab=programadas failed: {} {}", st, body));
        }
        let res: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        if res["count_scheduled_tech_mismatch"].as_i64() != Some(1)
            || res["count_tech_mismatch"].as_i64() != Some(0)
        {
            return Err(format!("Conteos mismatch inesperados: {}", res));
        }
        let orders = res["orders"].as_array().ok_or("orders array")?;
        let status_for = |seq: &str| -> Option<String> {
            orders
                .iter()
                .find(|o| o["sequential"].as_str() == Some(seq))
                .and_then(|o| o["tech_completion_status"].as_str().map(str::to_string))
        };
        if status_for("001").as_deref() != Some("MATCH")
            || status_for("002").as_deref() != Some("MISMATCH")
            || status_for("003").is_some()
            || status_for("004").is_some()
        {
            return Err(format!(
                "Estados de discrepancia inesperados en programadas: 001={:?} 002={:?} 003={:?} 004={:?}",
                status_for("001"),
                status_for("002"),
                status_for("003"),
                status_for("004"),
            ));
        }

        // 2) Filtro Auditoría Técnico mismatch en programadas devuelve solo 002
        let (st_mis, _, body_mis) = http_req(
            addr,
            "GET",
            &format!("/api/orders?tab=programadas&bases={}&tech_audits=mismatch&tech_audit_mode=include&limit=50", base_code),
            Some(&tok),
            &[],
            None,
        )
        .await;
        if st_mis != StatusCode::OK {
            return Err(format!("tech_audits=mismatch failed: {} {}", st_mis, body_mis));
        }
        let res_mis: Value = serde_json::from_str(&body_mis).map_err(|e| e.to_string())?;
        let seqs_mis: Vec<&str> = res_mis["orders"]
            .as_array()
            .ok_or("orders mis")?
            .iter()
            .filter_map(|o| o["sequential"].as_str())
            .collect();
        if seqs_mis != vec!["002"] {
            return Err(format!("tech_audits=mismatch en programadas esperaba [002], obtuvo {:?}", seqs_mis));
        }

        // 3) Filtro match en programadas devuelve solo 001
        let (st_ok, _, body_ok) = http_req(
            addr,
            "GET",
            &format!("/api/orders?tab=programadas&bases={}&tech_audits=match&tech_audit_mode=include&limit=50", base_code),
            Some(&tok),
            &[],
            None,
        )
        .await;
        if st_ok != StatusCode::OK {
            return Err(format!("tech_audits=match failed: {} {}", st_ok, body_ok));
        }
        let res_ok: Value = serde_json::from_str(&body_ok).map_err(|e| e.to_string())?;
        let seqs_ok: Vec<&str> = res_ok["orders"]
            .as_array()
            .ok_or("orders ok")?
            .iter()
            .filter_map(|o| o["sequential"].as_str())
            .collect();
        if seqs_ok != vec!["001"] {
            return Err(format!("tech_audits=match en programadas esperaba [001], obtuvo {:?}", seqs_ok));
        }

        // 4) Detalle GET /api/orders/{id} refleja MISMATCH en ABIERTA
        let (st_det, _, body_det) = http_req(addr, "GET", &format!("/api/orders/{}", wo2_id), Some(&tok), &[], None).await;
        if st_det != StatusCode::OK {
            return Err(format!("GET /api/orders/id failed: {} {}", st_det, body_det));
        }
        let det_json: Value = serde_json::from_str(&body_det).map_err(|e| e.to_string())?;
        if det_json["tech_completion_status"].as_str() != Some("MISMATCH") {
            return Err(format!("Detalle wo2 esperaba MISMATCH: {}", det_json));
        }

        // 5) Reasignar 002 al técnico homologado (Tech B) elimina la discrepancia
        let (st_fix, _, body_fix) = http_req(
            addr,
            "POST",
            "/api/orders/batch-schedule",
            Some(&tok),
            &[],
            Some(
                json!({
                    "order_ids": [wo2_id],
                    "scheduled_date": "2098-06-02",
                    "scheduled_technician_id": tech_b_id,
                    "notes": "Alinear con origen",
                    "expected_versions": { wo2_id.to_string(): wo2_ver },
                })
                .to_string()
                .as_bytes(),
            ),
        )
        .await;
        if st_fix != StatusCode::OK {
            return Err(format!("batch-schedule align failed: {} {}", st_fix, body_fix));
        }

        let (st_after, _, body_after) = http_req(
            addr,
            "GET",
            &format!("/api/orders?tab=programadas&bases={}&limit=50", base_code),
            Some(&tok),
            &[],
            None,
        )
        .await;
        if st_after != StatusCode::OK {
            return Err(format!("GET tab=programadas after fix failed: {} {}", st_after, body_after));
        }
        let after_json: Value = serde_json::from_str(&body_after).map_err(|e| e.to_string())?;
        if after_json["count_scheduled_tech_mismatch"].as_i64() != Some(0) {
            return Err(format!("count_scheduled_tech_mismatch debía quedar en 0: {}", after_json));
        }
        let wo2_after = after_json["orders"]
            .as_array()
            .and_then(|arr| arr.iter().find(|o| o["sequential"].as_str() == Some("002")))
            .ok_or("wo2 missing after align")?;
        if wo2_after["tech_completion_status"].as_str() != Some("MATCH") {
            return Err(format!("wo2 debía pasar a MATCH tras reasignar: {}", wo2_after));
        }

        Ok(())
    }
    .await;

    let _ = sqlx::query("DELETE FROM origin_admin_queue_patterns WHERE pattern = $1")
        .bind(&adm_pat)
        .execute(&pool)
        .await;
    tracker.cleanup(&pool).await;
    if let Err(e) = test_res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn test_realtime_tracking_option_a_ordexa_open_and_carryover() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let cfg = Config::from_env();
    let addr = spawn_test_server(pool.clone(), cfg).await;
    let uname = format!("MONOPTA{}", tag);
    let adm_pat = format!("ADM_MON_{}", tag);
    let jir_map_a = format!("JIR_MON_A_{}", tag);
    let mut tracker = CleanupTracker {
        cust_prefix: format!("MONCUST{}", tag),
        usernames: vec![uname.clone()],
        ..Default::default()
    };

    let test_res: Result<(), String> = async {
        let base_code = format!("MA{}", &tag[..4]);
        let base_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name) VALUES ($1, $2) RETURNING id",
        )
        .bind(&base_code)
        .bind(format!("BASE MON OPTA {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.base_ids.push(base_id);

        let contractor_id: Uuid = sqlx::query_scalar(
            "INSERT INTO contractors (name, is_active) VALUES ($1, TRUE) RETURNING id",
        )
        .bind(format!("EMP MON OPTA {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.contractor_ids.push(contractor_id);

        sqlx::query("INSERT INTO origin_admin_queue_patterns (pattern, match_mode, is_active) VALUES ($1, 'EXACT', TRUE)")
            .bind(&adm_pat)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

        let ger_role_id: Uuid =
            sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
                .fetch_one(&pool)
                .await
                .map_err(|e| e.to_string())?;
        let pw_hash = hash_password("ClaveMon2026!").map_err(|e| e.to_string())?;
        let uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Mon Option A Tester', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&uname)
        .bind(&pw_hash)
        .bind(ger_role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(uid);

        let (tok, _) = create_user_session(&pool, uid, None)
            .await
            .map_err(|e| e.to_string())?;

        let mut tech_ids = Vec::new();
        for suffix in ["A", "B"] {
            let (st, _, body) = http_req(
                addr,
                "POST",
                "/api/technicians",
                Some(&tok),
                &[],
                Some(
                    json!({
                        "full_name": format!("TEC MON {} {}", suffix, tag),
                        "code": format!("O{}{}", suffix, &tag[..4]),
                        "base_id": base_id,
                        "contractor_id": contractor_id,
                    })
                    .to_string()
                    .as_bytes(),
                ),
            )
            .await;
            if st != StatusCode::OK {
                return Err(format!("POST /api/technicians {} failed: {} {}", suffix, st, body));
            }
            let val: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
            tech_ids.push(Uuid::parse_str(val["id"].as_str().unwrap_or_default()).map_err(|e| e.to_string())?);
        }
        let tech_a_id = tech_ids[0];
        let tech_b_id = tech_ids[1];
        tracker.tech_ids.extend([tech_a_id, tech_b_id]);

        for origin_name in [&jir_map_a, &adm_pat] {
            sqlx::query("INSERT INTO jireh_technician_mappings (jireh_tech_name, technician_id) VALUES ($1, $2)")
                .bind(origin_name)
                .bind(tech_a_id)
                .execute(&pool)
                .await
                .map_err(|e| e.to_string())?;
        }

        let today = chrono::Utc::now().date_naive();
        let yesterday = today.pred_opt().ok_or("yesterday date")?;
        let tomorrow = today.succ_opt().ok_or("tomorrow date")?;
        let today_ts = today.and_hms_opt(15, 0, 0).ok_or("today_ts")?.and_utc();
        let yesterday_ts = yesterday.and_hms_opt(18, 0, 0).ok_or("yesterday_ts")?.and_utc();

        let insert_mon_wo = |seq: &str,
                             status: &str,
                             resolved_tab: &str,
                             sched_tech: Option<Uuid>,
                             sched_date: Option<chrono::NaiveDate>,
                             jireh_tech: Option<&str>,
                             comp_at: Option<chrono::DateTime<chrono::Utc>>,
                             orig_at: chrono::DateTime<chrono::Utc>| {
            let cust_code = format!("{}{}", tracker.cust_prefix, seq);
            let seq_owned = seq.to_string();
            let status_owned = status.to_string();
            let tab_owned = resolved_tab.to_string();
            let jtech_owned = jireh_tech.map(str::to_string);
            let pool_ref = &pool;
            async move {
                sqlx::query_as::<_, (Uuid, i32)>(
                    r#"
                    INSERT INTO work_orders (
                        customer_code, sequential, customer_name, base_id, order_type,
                        jireh_official_status, jireh_official_tech, scheduled_technician_id,
                        scheduled_date, jireh_completed_at, origin_registered_at,
                        source_system, resolved_tab, is_excluded_from_ense, priority_level
                    )
                    VALUES ($1, $2, 'Cliente Mon', $3, 'REPARACION DE INTERNET', $4, $5, $6, $7, $8, $9, 'JIREH_SPS', $10, FALSE, 3)
                    RETURNING id, version
                    "#,
                )
                .bind(cust_code)
                .bind(seq_owned)
                .bind(base_id)
                .bind(status_owned)
                .bind(jtech_owned)
                .bind(sched_tech)
                .bind(sched_date)
                .bind(comp_at)
                .bind(orig_at)
                .bind(tab_owned)
                .fetch_one(pool_ref)
                .await
                .map_err(|e| e.to_string())
            }
        };

        // 101, 102: abiertas asignadas en ORDEXA para hoy (102 también tiene JIR_MON_A para validar desasignación)
        let (wo101_id, _) = insert_mon_wo("101", "PENDIENTE", "ABIERTA", Some(tech_a_id), Some(today), None, None, today_ts).await?;
        let (wo102_id, wo102_ver) = insert_mon_wo("102", "PENDIENTE", "ABIERTA", Some(tech_a_id), Some(today), Some(&jir_map_a), None, today_ts).await?;
        // 103: abierta asignada de ayer (arrastre visible en Hoy, y visible en Ayer)
        let (wo103_id, _) = insert_mon_wo("103", "PENDIENTE", "ABIERTA", Some(tech_a_id), Some(yesterday), None, None, yesterday_ts).await?;
        // 104: abierta programada a futuro -> NO debe salir en Hoy
        let (wo104_id, _) = insert_mon_wo("104", "PENDIENTE", "ABIERTA", Some(tech_a_id), Some(tomorrow), None, None, today_ts).await?;
        // 105: abierta SIN asignar en ORDEXA aunque JIREH tenga técnico homologado y sea de hoy (caso OT 7014) -> NO debe contar
        let (wo105_id, _) = insert_mon_wo("105", "PENDIENTE", "ABIERTA", None, None, Some(&jir_map_a), None, today_ts).await?;
        // 106: abierta asignada en ORDEXA a Tech B aunque JIREH diga Tech A -> solo cuenta para Tech B
        let (wo106_id, _) = insert_mon_wo("106", "PENDIENTE", "ABIERTA", Some(tech_b_id), Some(today), Some(&jir_map_a), None, today_ts).await?;
        // 107: ejecutada hoy sin técnico ORDEXA, atribuida por JIREH homologado -> cuenta en Hoy
        let (wo107_id, _) = insert_mon_wo("107", "TERMINADO", "EJECUTADA", None, None, Some(&jir_map_a), Some(today_ts), yesterday_ts).await?;
        // 108: programada ayer pero liquidada hoy -> cuenta en Hoy, NO en Ayer
        let (wo108_id, _) = insert_mon_wo("108", "FINALIZADO", "EJECUTADA", Some(tech_a_id), Some(yesterday), None, Some(today_ts), yesterday_ts).await?;
        // 109: ejecutada ayer -> excluida de Hoy, incluida en Ayer
        let (wo109_id, _) = insert_mon_wo("109", "TERMINADO", "EJECUTADA", Some(tech_a_id), Some(yesterday), Some(&jir_map_a), Some(yesterday_ts), yesterday_ts).await?;
        // 110: anulada hoy con JIREH homologado -> NO entra en monitoreo
        let (wo110_id, _) = insert_mon_wo("110", "ANULADO", "ANULADA", None, None, Some(&jir_map_a), Some(today_ts), today_ts).await?;
        // 111: anulada hoy asignada en ORDEXA a Tech A -> tampoco debe entrar en monitoreo
        let (wo111_id, _) = insert_mon_wo("111", "CANCELADO", "ANULADA", Some(tech_a_id), Some(today), Some(&jir_map_a), Some(today_ts), today_ts).await?;
        // 112: ejecutada hoy con patrón administrativo aunque exista fila en jtm -> excluida
        let (wo112_id, _) = insert_mon_wo("112", "TERMINADO", "EJECUTADA", None, None, Some(&adm_pat), Some(today_ts), today_ts).await?;
        tracker.wo_ids.extend([
            wo101_id, wo102_id, wo103_id, wo104_id, wo105_id,
            wo106_id, wo107_id, wo108_id, wo109_id, wo110_id,
            wo111_id, wo112_id,
        ]);

        let today_str = today.format("%Y-%m-%d").to_string();
        let yesterday_str = yesterday.format("%Y-%m-%d").to_string();

        let extract_counts = |list: &[Value], tid: Uuid| -> Option<(i64, i64, i64, i64)> {
            list.iter().find(|t| t["id"].as_str() == Some(&tid.to_string())).map(|t| (
                t["total_orders"].as_i64().unwrap_or(-1),
                t["open_orders"].as_i64().unwrap_or(-1),
                t["completed_orders"].as_i64().unwrap_or(-1),
                t["canceled_orders"].as_i64().unwrap_or(-1),
            ))
        };

        // 1) Vista HOY con carryover_open=true: Tech A = (5, 3 open [101,102,103], 2 comp [107,108], 0 canc), Tech B = (1, 1, 0, 0)
        let hoy_url = format!(
            "/api/technicians/realtime-tracking?bases={}&date_from={}&date_to={}&carryover_open=true",
            base_code, today_str, today_str
        );
        let (st_hoy, _, body_hoy) = http_req(addr, "GET", &hoy_url, Some(&tok), &[], None).await;
        if st_hoy != StatusCode::OK {
            return Err(format!("GET hoy tracking failed: {} {}", st_hoy, body_hoy));
        }
        let hoy_json: Value = serde_json::from_str(&body_hoy).map_err(|e| e.to_string())?;
        let hoy_techs = hoy_json["technicians"].as_array().ok_or("hoy technicians")?;
        if extract_counts(hoy_techs, tech_a_id) != Some((5, 3, 2, 0))
            || extract_counts(hoy_techs, tech_b_id) != Some((1, 1, 0, 0))
        {
            return Err(format!("Conteos HOY inesperados antes de desasignar: {:?}", hoy_techs));
        }

        // Paridad exacta en /api/technicians/{tech_a}/orders para HOY
        let (st_ord, _, body_ord) = http_req(
            addr,
            "GET",
            &format!(
                "/api/technicians/{}/orders?bases={}&date_from={}&date_to={}&carryover_open=true",
                tech_a_id, base_code, today_str, today_str
            ),
            Some(&tok),
            &[],
            None,
        )
        .await;
        if st_ord != StatusCode::OK {
            return Err(format!("GET tech orders hoy failed: {} {}", st_ord, body_ord));
        }
        let ord_json: Vec<Value> = serde_json::from_str(&body_ord).map_err(|e| e.to_string())?;
        let mut seqs: Vec<&str> = ord_json.iter().filter_map(|o| o["sequential"].as_str()).collect();
        seqs.sort();
        if seqs != vec!["101", "102", "103", "107", "108"] {
            return Err(format!("Drilldown HOY debía traer [101,102,103,107,108], trajo {:?}", seqs));
        }

        // 2) Desasignar 102 en ORDEXA debe descontarla inmediatamente de abiertas (3 -> 2), sin reactivarla por JIR_MON_A
        let (st_un, _, body_un) = http_req(
            addr,
            "POST",
            "/api/orders/batch-unassign",
            Some(&tok),
            &[],
            Some(
                json!({
                    "order_ids": [wo102_id],
                    "notes": "Prueba desasignacion monitoreo",
                    "expected_versions": { wo102_id.to_string(): wo102_ver },
                })
                .to_string()
                .as_bytes(),
            ),
        )
        .await;
        if st_un != StatusCode::OK {
            return Err(format!("batch-unassign 102 failed: {} {}", st_un, body_un));
        }

        let (st_hoy2, _, body_hoy2) = http_req(addr, "GET", &hoy_url, Some(&tok), &[], None).await;
        if st_hoy2 != StatusCode::OK {
            return Err(format!("GET hoy2 failed: {} {}", st_hoy2, body_hoy2));
        }
        let hoy2_json: Value = serde_json::from_str(&body_hoy2).map_err(|e| e.to_string())?;
        let hoy2_techs = hoy2_json["technicians"].as_array().ok_or("hoy2 technicians")?;
        if extract_counts(hoy2_techs, tech_a_id) != Some((4, 2, 2, 0)) {
            return Err(format!("Tras desasignar 102 esperaba Tech A (4,2,2,0), obtuvo {:?}", hoy2_techs));
        }
        let tech_a_rate = hoy2_techs
            .iter()
            .find(|t| t["id"].as_str() == Some(&tech_a_id.to_string()))
            .and_then(|t| t["completion_rate"].as_f64());
        if tech_a_rate != Some(50.0) {
            return Err(format!("Sin anuladas la efectividad de Tech A debía ser 50.0%, obtuvo {:?}", tech_a_rate));
        }

        let (st_canc, _, body_canc) = http_req(
            addr,
            "GET",
            &format!(
                "/api/technicians/{}/orders?bases={}&date_from={}&date_to={}&carryover_open=true&status_filter=canceled",
                tech_a_id, base_code, today_str, today_str
            ),
            Some(&tok),
            &[],
            None,
        )
        .await;
        if st_canc != StatusCode::OK {
            return Err(format!("GET canceled filter failed: {} {}", st_canc, body_canc));
        }
        let canc_json: Vec<Value> = serde_json::from_str(&body_canc).map_err(|e| e.to_string())?;
        if !canc_json.is_empty() {
            return Err(format!("status_filter=canceled en monitoreo debía retornar [], trajo {:?}", canc_json));
        }

        let (st_open, _, body_open) = http_req(
            addr,
            "GET",
            &format!(
                "/api/technicians/{}/orders?bases={}&date_from={}&date_to={}&carryover_open=true&status_filter=open",
                tech_a_id, base_code, today_str, today_str
            ),
            Some(&tok),
            &[],
            None,
        )
        .await;
        if st_open != StatusCode::OK {
            return Err(format!("GET open orders after unassign failed: {} {}", st_open, body_open));
        }
        let open_json: Vec<Value> = serde_json::from_str(&body_open).map_err(|e| e.to_string())?;
        let mut open_seqs: Vec<&str> = open_json.iter().filter_map(|o| o["sequential"].as_str()).collect();
        open_seqs.sort();
        if open_seqs != vec!["101", "103"] {
            return Err(format!("Drilldown open tras desasignar 102 esperaba [101,103], trajo {:?}", open_seqs));
        }

        // 3) Vista AYER (sin carryover): Tech A = (2, 1 open [103], 1 comp [109], 0 canc), Tech B = (0,0,0,0)
        let ayer_url = format!(
            "/api/technicians/realtime-tracking?bases={}&date_from={}&date_to={}",
            base_code, yesterday_str, yesterday_str
        );
        let (st_ayer, _, body_ayer) = http_req(addr, "GET", &ayer_url, Some(&tok), &[], None).await;
        if st_ayer != StatusCode::OK {
            return Err(format!("GET ayer tracking failed: {} {}", st_ayer, body_ayer));
        }
        let ayer_json: Value = serde_json::from_str(&body_ayer).map_err(|e| e.to_string())?;
        let ayer_techs = ayer_json["technicians"].as_array().ok_or("ayer technicians")?;
        if extract_counts(ayer_techs, tech_a_id) != Some((2, 1, 1, 0))
            || extract_counts(ayer_techs, tech_b_id) != Some((0, 0, 0, 0))
        {
            return Err(format!("Conteos AYER inesperados: {:?}", ayer_techs));
        }

        Ok(())
    }
    .await;

    let _ = sqlx::query("DELETE FROM jireh_technician_mappings WHERE jireh_tech_name IN ($1, $2)")
        .bind(&jir_map_a)
        .bind(&adm_pat)
        .execute(&pool)
        .await;
    let _ = sqlx::query("DELETE FROM origin_admin_queue_patterns WHERE pattern = $1")
        .bind(&adm_pat)
        .execute(&pool)
        .await;
    tracker.cleanup(&pool).await;
    if let Err(e) = test_res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn test_catalog_view_only_vs_create_permissions() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let cfg = Config::from_env();
    let addr = spawn_test_server(pool.clone(), cfg).await;
    let sup_uname = format!("SUPCAT{}", tag);
    let mut tracker = CleanupTracker {
        cust_prefix: format!("CATPERM{}", tag),
        usernames: vec![sup_uname.clone()],
        ..Default::default()
    };
    let mut created_role_id: Option<Uuid> = None;
    let mut created_status_id: Option<Uuid> = None;

    let test_res: Result<(), String> = async {
        let ger_role_id: Uuid =
            sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
                .fetch_one(&pool)
                .await
                .map_err(|e| e.to_string())?;
        let ger_uname = format!("GERCAT{}", tag);
        tracker.usernames.push(ger_uname.clone());
        let pw_hash = hash_password("ClaveCat2026!").map_err(|e| e.to_string())?;
        let ger_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Ger Cat Tester', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&ger_uname)
        .bind(&pw_hash)
        .bind(ger_role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(ger_uid);
        let (ger_tok, _) = create_user_session(&pool, ger_uid, None)
            .await
            .map_err(|e| e.to_string())?;

        // 1) Crear nivel con Situaciones MCT, Técnicos y Tipos OT en Solo Vista, Empresas Sin Acceso
        let (st_role, _, body_role) = http_req(
            addr,
            "POST",
            "/api/roles",
            Some(&ger_tok),
            &[],
            Some(
                json!({
                    "name": format!("SUPERVISOR VISTA MCT {}", tag),
                    "hierarchy_rank": 55,
                    "permissions": {
                        "can_view_catalogs_masters": true,
                        "can_view_catalog_technicians": true,
                        "can_manage_catalog_technicians": false,
                        "can_view_catalog_companies": false,
                        "can_manage_catalog_companies": false,
                        "can_view_catalog_order_types": true,
                        "can_manage_catalog_order_types": false,
                        "can_view_catalog_mct_statuses": true,
                        "can_manage_catalog_mct_statuses": false
                    }
                })
                .to_string()
                .as_bytes(),
            ),
        )
        .await;
        if st_role != StatusCode::OK {
            return Err(format!("POST /api/roles failed: {} {}", st_role, body_role));
        }
        let role_json: Value = serde_json::from_str(&body_role).map_err(|e| e.to_string())?;
        let rid = Uuid::parse_str(role_json["id"].as_str().unwrap_or_default())
            .map_err(|e| e.to_string())?;
        created_role_id = Some(rid);

        if role_json["permissions"]["can_view_catalogs_masters"] != true
            || role_json["permissions"]["can_view_catalog_mct_statuses"] != true
            || role_json["permissions"]["can_manage_catalog_mct_statuses"] != false
            || role_json["permissions"]["can_view_catalog_companies"] != false
        {
            return Err(format!("Permisos de rol inesperados: {}", role_json["permissions"]));
        }

        let sup_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Sup Solo Vista', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&sup_uname)
        .bind(&pw_hash)
        .bind(rid)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(sup_uid);
        let (sup_tok, _) = create_user_session(&pool, sup_uid, None)
            .await
            .map_err(|e| e.to_string())?;

        // 2) Supervisor puede consultar GET /api/statuses, /api/technicians y /api/order-types
        for ep in ["/api/statuses", "/api/technicians", "/api/order-types"] {
            let (st_get, _, body_get) = http_req(addr, "GET", ep, Some(&sup_tok), &[], None).await;
            if st_get != StatusCode::OK {
                return Err(format!("GET {} con Solo Vista falló: {} {}", ep, st_get, body_get));
            }
        }

        // 3) Mutaciones en catálogos de Solo Vista y Sin Acceso responden 403 FORBIDDEN
        let (st_create_status, _, _) = http_req(
            addr,
            "POST",
            "/api/statuses",
            Some(&sup_tok),
            &[],
            Some(json!({ "name": format!("MCT BLOQUEADA {}", tag) }).to_string().as_bytes()),
        )
        .await;
        if st_create_status != StatusCode::FORBIDDEN {
            return Err(format!("POST /api/statuses debió dar 403, dio {}", st_create_status));
        }

        let (st_create_comp, _, _) = http_req(
            addr,
            "POST",
            "/api/companies",
            Some(&sup_tok),
            &[],
            Some(json!({ "name": format!("EMP BLOQUEADA {}", tag) }).to_string().as_bytes()),
        )
        .await;
        if st_create_comp != StatusCode::FORBIDDEN {
            return Err(format!("POST /api/companies debió dar 403, dio {}", st_create_comp));
        }

        let (st_create_subcat, _, _) = http_req(
            addr,
            "POST",
            "/api/order-types/subcategories",
            Some(&sup_tok),
            &[],
            Some(json!({ "name": format!("SUB BLOQUEADA {}", tag) }).to_string().as_bytes()),
        )
        .await;
        if st_create_subcat != StatusCode::FORBIDDEN {
            return Err(format!("POST /api/order-types/subcategories debió dar 403, dio {}", st_create_subcat));
        }

        // 4) Gerente habilita Ver y crear SOLO en Situaciones MCT (dejando Técnicos en Solo Vista)
        let (st_upd_role, _, body_upd_role) = http_req(
            addr,
            "PUT",
            &format!("/api/roles/{}", rid),
            Some(&ger_tok),
            &[],
            Some(
                json!({
                    "permissions": {
                        "can_view_catalogs_masters": true,
                        "can_view_catalog_mct_statuses": true,
                        "can_manage_catalog_mct_statuses": true
                    }
                })
                .to_string()
                .as_bytes(),
            ),
        )
        .await;
        if st_upd_role != StatusCode::OK {
            return Err(format!("PUT /api/roles failed: {} {}", st_upd_role, body_upd_role));
        }

        // La edición del rol revoca la sesión anterior y la nueva sesión hereda el permiso
        let (st_revoked, _, _) = http_req(
            addr,
            "GET",
            "/api/statuses",
            Some(&sup_tok),
            &[],
            None,
        )
        .await;
        if st_revoked != StatusCode::UNAUTHORIZED {
            return Err(format!("La sesión previa debió revocarse (401), dio {}", st_revoked));
        }
        let (sup_tok2, _) = create_user_session(&pool, sup_uid, None)
            .await
            .map_err(|e| e.to_string())?;

        let (st_create_status_ok, _, body_status_ok) = http_req(
            addr,
            "POST",
            "/api/statuses",
            Some(&sup_tok2),
            &[],
            Some(json!({ "name": format!("MCT PERMITIDA {}", tag) }).to_string().as_bytes()),
        )
        .await;
        if st_create_status_ok != StatusCode::OK {
            return Err(format!(
                "POST /api/statuses tras habilitar crear debió dar 200, dio {}: {}",
                st_create_status_ok, body_status_ok
            ));
        }
        let status_val: Value = serde_json::from_str(&body_status_ok).map_err(|e| e.to_string())?;
        created_status_id = Uuid::parse_str(status_val["id"].as_str().unwrap_or_default()).ok();

        // Técnicos sigue en Solo Vista -> POST /api/technicians sigue dando 403
        let (st_create_tech_403, _, _) = http_req(
            addr,
            "POST",
            "/api/technicians",
            Some(&sup_tok2),
            &[],
            Some(json!({ "full_name": "TEC BLOQ", "code": "0501199999999" }).to_string().as_bytes()),
        )
        .await;
        if st_create_tech_403 != StatusCode::FORBIDDEN {
            return Err(format!("POST /api/technicians en Solo Vista debió dar 403, dio {}", st_create_tech_403));
        }

        Ok(())
    }
    .await;

    if let Some(sid) = created_status_id {
        let _ = sqlx::query("DELETE FROM mct_tracking_statuses WHERE id = $1")
            .bind(sid)
            .execute(&pool)
            .await;
    }
    tracker.cleanup(&pool).await;
    if let Some(rid) = created_role_id {
        let _ = sqlx::query("DELETE FROM roles WHERE id = $1")
            .bind(rid)
            .execute(&pool)
            .await;
    }
    if let Err(e) = test_res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn test_add_order_log_reassignment_mct_exception_audit() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let cfg = Config::from_env();
    let addr = spawn_test_server(pool.clone(), cfg).await;
    let ger_uname = format!("GEREXC{}", tag);
    let mut tracker = CleanupTracker {
        cust_prefix: format!("EXC{}", tag),
        usernames: vec![ger_uname.clone()],
        ..Default::default()
    };

    let test_res: Result<(), String> = async {
        let ger_role_id: Uuid =
            sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
                .fetch_one(&pool)
                .await
                .map_err(|e| e.to_string())?;
        let pw_hash = hash_password("ClaveExc2026!").map_err(|e| e.to_string())?;
        let ger_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Ger Exc Tester', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&ger_uname)
        .bind(&pw_hash)
        .bind(ger_role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(ger_uid);
        let (ger_tok, _) = create_user_session(&pool, ger_uid, None)
            .await
            .map_err(|e| e.to_string())?;

        let b_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ($1, $2, TRUE) RETURNING id",
        )
        .bind(format!("BX{}", tag))
        .bind(format!("Base Exc {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.base_ids.push(b_id);

        let c_id: Uuid = sqlx::query_scalar(
            "INSERT INTO contractors (name, is_active, allow_mct_exceptions, allow_mixed_categories, default_daily_limit) VALUES ($1, TRUE, TRUE, TRUE, 1) RETURNING id",
        )
        .bind(format!("Contr Exc {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.contractor_ids.push(c_id);

        let t1_id: Uuid = sqlx::query_scalar(
            "INSERT INTO technicians (full_name, code, contractor_id, base_id, is_active) VALUES ($1, $2, $3, $4, TRUE) RETURNING id",
        )
        .bind(format!("TEC ORIG {}", tag))
        .bind(format!("T1{}", tag))
        .bind(c_id)
        .bind(b_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        let t2_id: Uuid = sqlx::query_scalar(
            "INSERT INTO technicians (full_name, code, contractor_id, base_id, is_active) VALUES ($1, $2, $3, $4, TRUE) RETURNING id",
        )
        .bind(format!("TEC DEST {}", tag))
        .bind(format!("T2{}", tag))
        .bind(c_id)
        .bind(b_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.tech_ids.push(t1_id);
        tracker.tech_ids.push(t2_id);

        let target_date = "2097-04-05";
        let wo_existing = Uuid::new_v4();
        let wo_target = Uuid::new_v4();
        tracker.wo_ids.push(wo_existing);
        tracker.wo_ids.push(wo_target);

        for (idx, (wo_id, sched_tid)) in [(wo_existing, t2_id), (wo_target, t1_id)].into_iter().enumerate() {
            sqlx::query(
                r#"
                INSERT INTO work_orders (
                    id, customer_code, sequential, customer_name, order_type,
                    resolved_tab, source_system, base_id,
                    origin_registered_at, order_date, scheduled_date, scheduled_technician_id,
                    jireh_official_status, counts_toward_quota
                ) VALUES (
                    $1, $2, $3, 'Cliente Exc', 'REPARACION',
                    'EJECUTADA', 'JIREH_SPS', $4,
                    '2097-04-04T08:00:00Z'::timestamptz, '2097-04-04', $5::date, $6,
                    'TERMINADO', TRUE
                )
                "#,
            )
            .bind(wo_id)
            .bind(format!("EXC{}_{}", tag, idx))
            .bind(format!("00099{}", idx))
            .bind(b_id)
            .bind(target_date)
            .bind(sched_tid)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

            sqlx::query(
                "INSERT INTO technician_route_history (work_order_id, technician_id, route_date, outcome, is_valid, counts_toward_quota) VALUES ($1, $2, $3::date, 'ASSIGNED', TRUE, TRUE)",
            )
            .bind(wo_id)
            .bind(sched_tid)
            .bind(target_date)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        }

        // 1) Sin allow_exception -> 400 [REQUIERE_EXCEPCION_MCT] con 2/1
        let (st_req, _, body_req) = http_req(
            addr,
            "POST",
            &format!("/api/orders/{}/logs", wo_target),
            Some(&ger_tok),
            &[],
            Some(
                json!({
                    "scheduled_technician_id": t2_id,
                    "scheduled_date": target_date,
                    "was_in_route": false,
                    "notes": "Regularizar técnico ejecutado",
                    "expected_version": 1
                })
                .to_string()
                .as_bytes(),
            ),
        )
        .await;
        if st_req != StatusCode::BAD_REQUEST || !body_req.contains("[REQUIERE_EXCEPCION_MCT]") || !body_req.contains("2/1") {
            return Err(format!("Debió exigir Excepción MCT (2/1), dio {}: {}", st_req, body_req));
        }

        // 2) allow_exception=true con exception_reason en blanco y notes vacías -> 400
        let (st_blank, _, body_blank) = http_req(
            addr,
            "POST",
            &format!("/api/orders/{}/logs", wo_target),
            Some(&ger_tok),
            &[],
            Some(
                json!({
                    "scheduled_technician_id": t2_id,
                    "scheduled_date": target_date,
                    "was_in_route": false,
                    "allow_exception": true,
                    "exception_reason": "   ",
                    "expected_version": 1
                })
                .to_string()
                .as_bytes(),
            ),
        )
        .await;
        if st_blank != StatusCode::BAD_REQUEST {
            return Err(format!("Debió rechazar Excepción MCT sin motivo real, dio {}: {}", st_blank, body_blank));
        }

        // 3) allow_exception=true + motivo válido -> 200 OK
        let (st_ok, _, body_ok) = http_req(
            addr,
            "POST",
            &format!("/api/orders/{}/logs", wo_target),
            Some(&ger_tok),
            &[],
            Some(
                json!({
                    "scheduled_technician_id": t2_id,
                    "scheduled_date": target_date,
                    "was_in_route": false,
                    "notes": "Regularización de técnico en OT finalizada",
                    "allow_exception": true,
                    "exception_reason": "Liquidada en campo por TEC DEST",
                    "expected_version": 1
                })
                .to_string()
                .as_bytes(),
            ),
        )
        .await;
        if st_ok != StatusCode::OK {
            return Err(format!("POST /logs con Excepción MCT falló ({}): {}", st_ok, body_ok));
        }
        let log_json: Value = serde_json::from_str(&body_ok).map_err(|e| e.to_string())?;
        if log_json["title"] != "Asignación por Excepción MCT"
            || !log_json["notes"].as_str().unwrap_or_default().contains("[EXCEPCIÓN MCT: Liquidada en campo por TEC DEST]")
        {
            return Err(format!("Bitácora de excepción inesperada: {}", body_ok));
        }

        let new_sched_tid: Option<Uuid> =
            sqlx::query_scalar("SELECT scheduled_technician_id FROM work_orders WHERE id = $1")
                .bind(wo_target)
                .fetch_one(&pool)
                .await
                .map_err(|e| e.to_string())?;
        if new_sched_tid != Some(t2_id) {
            return Err(format!("scheduled_technician_id esperado {:?}, actual {:?}", t2_id, new_sched_tid));
        }

        let old_hist_cnt: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM technician_route_history WHERE work_order_id = $1 AND technician_id = $2",
        )
        .bind(wo_target)
        .bind(t1_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        if old_hist_cnt != 0 {
            return Err(format!("Debió limpiar historial de ruta de t1 (No salió a ruta), quedó {}", old_hist_cnt));
        }

        Ok(())
    }
    .await;

    tracker.cleanup(&pool).await;
    if let Err(e) = test_res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn test_technicians_productivity_meta_bolsa_fields() {
    let pool = connect_test_pool().await;
    let tag = alpha_tag();
    let cfg = Config::from_env();
    let addr = spawn_test_server(pool.clone(), cfg).await;
    let ger_uname = format!("GERMET{}", tag);
    let mut tracker = CleanupTracker {
        cust_prefix: format!("MET{}", tag),
        usernames: vec![ger_uname.clone()],
        ..Default::default()
    };

    let test_res: Result<(), String> = async {
        let ger_role_id: Uuid =
            sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
                .fetch_one(&pool)
                .await
                .map_err(|e| e.to_string())?;
        let pw_hash = hash_password("ClaveMet2026!").map_err(|e| e.to_string())?;
        let ger_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Ger Meta Tester', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&ger_uname)
        .bind(&pw_hash)
        .bind(ger_role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(ger_uid);
        let (ger_tok, _) = create_user_session(&pool, ger_uid, None)
            .await
            .map_err(|e| e.to_string())?;

        let b_name = format!("Base Meta {}", tag);
        let b_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ($1, $2, TRUE) RETURNING id",
        )
        .bind(format!("BM{}", tag))
        .bind(&b_name)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.base_ids.push(b_id);

        let jbm_name = b_name.to_uppercase();
        tracker.branch_names.push(jbm_name.clone());
        sqlx::query(
            "INSERT INTO jireh_base_mappings (base_id, source_system, jireh_branch_name) VALUES ($1, 'JIREH_SPS', $2)",
        )
        .bind(b_id)
        .bind(&jbm_name)
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

        let c_id: Uuid = sqlx::query_scalar(
            "INSERT INTO contractors (name, is_active, allow_mct_exceptions, allow_mixed_categories, default_daily_limit) VALUES ($1, TRUE, TRUE, FALSE, 7) RETURNING id",
        )
        .bind(format!("Contr Meta {}", tag))
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.contractor_ids.push(c_id);

        sqlx::query(
            "INSERT INTO contractor_quota_groups (contractor_id, code, name, daily_max_orders, category_codes, is_catch_all, sort_order) VALUES ($1, 'REP_GRP', 'Reparaciones Bolsa', 7, ARRAY['REPARACION']::text[], FALSE, 1), ($1, 'INST_GRP', 'Instalaciones Bolsa', 5, ARRAY['INSTALACION']::text[], FALSE, 2)",
        )
        .bind(c_id)
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

        let t_id: Uuid = sqlx::query_scalar(
            "INSERT INTO technicians (full_name, code, contractor_id, base_id, is_active) VALUES ($1, $2, $3, $4, TRUE) RETURNING id",
        )
        .bind(format!("TEC META {}", tag))
        .bind(format!("TM{}", tag))
        .bind(c_id)
        .bind(b_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.tech_ids.push(t_id);

        let d1 = "2097-05-10";
        let d2 = "2097-05-11";
        sqlx::query(
            "INSERT INTO technician_daily_assignments (technician_id, work_date, assigned_category_code, role_source) VALUES ($1, $2::date, 'REP_GRP', 'EXPLICIT'), ($1, $3::date, 'INST_GRP', 'EXPLICIT')",
        )
        .bind(t_id)
        .bind(d1)
        .bind(d2)
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

        for i in 0..8 {
            let wid = Uuid::new_v4();
            tracker.wo_ids.push(wid);
            sqlx::query(
                "INSERT INTO work_orders (id, customer_code, sequential, customer_name, order_type, resolved_category, resolved_tab, source_system, base_id, jireh_sucursal, origin_registered_at, order_date, scheduled_date, scheduled_technician_id, jireh_completed_at, jireh_official_status, counts_toward_quota) VALUES ($1, $2, $3, 'Cli Rep', 'REPARACION', 'REPARACION', 'EJECUTADA', 'JIREH_SPS', $4, $5, '2097-05-09T08:00:00Z'::timestamptz, '2097-05-09', $6::date, $7, '2097-05-10T15:00:00Z'::timestamptz, 'TERMINADO', TRUE)",
            )
            .bind(wid)
            .bind(format!("MET{}_R{}", tag, i))
            .bind(format!("00110{}", i))
            .bind(b_id)
            .bind(&jbm_name)
            .bind(d1)
            .bind(t_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        }

        let g_wid = Uuid::new_v4();
        tracker.wo_ids.push(g_wid);
        sqlx::query(
            "INSERT INTO work_orders (id, customer_code, sequential, customer_name, order_type, resolved_category, resolved_tab, source_system, base_id, jireh_sucursal, origin_registered_at, order_date, scheduled_date, scheduled_technician_id, jireh_completed_at, jireh_official_status, counts_toward_quota, warranty_audit_status) VALUES ($1, $2, '001190', 'Cli Gar', 'REPARACION', 'REPARACION', 'EJECUTADA', 'JIREH_SPS', $3, $4, '2097-05-09T08:00:00Z'::timestamptz, '2097-05-09', $5::date, $6, '2097-05-10T16:00:00Z'::timestamptz, 'TERMINADO', FALSE, 'CONFIRMADA')",
        )
        .bind(g_wid)
        .bind(format!("MET{}_G", tag))
        .bind(b_id)
        .bind(&jbm_name)
        .bind(d1)
        .bind(t_id)
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

        for i in 0..2 {
            let acc_wid = Uuid::new_v4();
            tracker.wo_ids.push(acc_wid);
            sqlx::query(
                "INSERT INTO work_orders (id, customer_code, sequential, customer_name, order_type, resolved_category, resolved_tab, source_system, base_id, jireh_sucursal, origin_registered_at, order_date, jireh_official_status, counts_toward_quota) VALUES ($1, $2, $3, 'Cli Acc', 'REPARACION', 'REPARACION', 'ABIERTA', 'JIREH_SPS', $4, $5, '2097-05-09T08:00:00Z'::timestamptz, '2097-05-09', 'PENDIENTE', TRUE)",
            )
            .bind(acc_wid)
            .bind(format!("MET{}_A{}", tag, i))
            .bind(format!("00120{}", i))
            .bind(b_id)
            .bind(&jbm_name)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;

            sqlx::query(
                "INSERT INTO technician_route_history (work_order_id, technician_id, route_date, outcome, is_valid, counts_toward_quota) VALUES ($1, $2, $3::date, 'UNASSIGNED_ROUTE', TRUE, TRUE)",
            )
            .bind(acc_wid)
            .bind(t_id)
            .bind(d1)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        }

        for i in 0..7 {
            let wid = Uuid::new_v4();
            tracker.wo_ids.push(wid);
            sqlx::query(
                "INSERT INTO work_orders (id, customer_code, sequential, customer_name, order_type, resolved_category, resolved_tab, source_system, base_id, jireh_sucursal, origin_registered_at, order_date, scheduled_date, scheduled_technician_id, jireh_completed_at, jireh_official_status, counts_toward_quota) VALUES ($1, $2, $3, 'Cli Inst', 'INSTALACION', 'INSTALACION', 'EJECUTADA', 'JIREH_SPS', $4, $5, '2097-05-10T08:00:00Z'::timestamptz, '2097-05-10', $6::date, $7, '2097-05-11T15:00:00Z'::timestamptz, 'TERMINADO', TRUE)",
            )
            .bind(wid)
            .bind(format!("MET{}_I{}", tag, i))
            .bind(format!("00210{}", i))
            .bind(b_id)
            .bind(&jbm_name)
            .bind(d2)
            .bind(t_id)
            .execute(&pool)
            .await
            .map_err(|e| e.to_string())?;
        }

        let (st, _, body) = http_req(
            addr,
            "GET",
            &format!("/api/dashboard/technicians-productivity?technicians={}&date_from=2097-05-01&date_to=2097-05-31", t_id),
            Some(&ger_tok),
            &[],
            None,
        )
        .await;
        if st != StatusCode::OK {
            return Err(format!("GET technicians-productivity failed ({}): {}", st, body));
        }
        let json_val: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        let cells = json_val["technicians"][0]["daily_breakdown"]
            .as_array()
            .ok_or_else(|| format!("daily_breakdown faltante: {}", body))?;
        let cell1 = cells.iter().find(|c| c["date"] == d1).ok_or("Falta d1")?;
        let cell2 = cells.iter().find(|c| c["date"] == d2).ok_or("Falta d2")?;

        if cell1["counted_executed_count"] != 8
            || cell1["executed_count"] != 9
            || cell1["route_total_count"] != 11
            || cell1["exempt_count"] != 1
            || cell1["contract_limit"] != 7
        {
            return Err(format!("Celda d1 inesperada: {}", cell1));
        }
        if cell2["counted_executed_count"] != 7
            || cell2["executed_count"] != 7
            || cell2["contract_limit"] != 5
        {
            return Err(format!("Celda d2 inesperada: {}", cell2));
        }

        Ok(())
    }
    .await;

    tracker.cleanup(&pool).await;
    if let Err(e) = test_res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn test_session_idle_30m_background_poll_and_remember_12h() {
    let pool = connect_test_pool().await;
    run_migrations(&pool)
        .await
        .expect("Migraciones fallidas en test_session_idle_30m_background_poll_and_remember_12h");
    let cfg = Config::from_env();
    let addr = spawn_test_server(pool.clone(), cfg).await;

    let mut tracker = CleanupTracker::default();
    let tag = alpha_tag();

    let test_res: Result<(), String> = async {
        let role_id: Uuid = sqlx::query_scalar(
            "SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1",
        )
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;

        let uname = format!("SESSMODE{}", tag);
        let raw_pw = "ClaveSesionSegura!2026";
        let pw_hash = hash_password(raw_pw).map_err(|e| e.to_string())?;
        let uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, 'Session Mode User', $2, $3, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(&uname)
        .bind(&pw_hash)
        .bind(role_id)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        tracker.user_ids.push(uid);
        tracker.usernames.push(uname.clone());

        // 1) Login estándar (remember_session = false): cookie de sesión sin Max-Age + vence tras 30m sin actividad real
        let login_std_body = json!({
            "username": uname,
            "password": raw_pw,
            "remember_session": false,
        });
        let raw_std = http_req_raw(
            addr,
            "POST",
            "/api/auth/login",
            None,
            &[],
            Some(login_std_body.to_string().as_bytes()),
        )
        .await;
        if raw_std.status != StatusCode::OK {
            return Err(format!("Login estándar falló ({}): {}", raw_std.status, raw_std.body));
        }
        let tok_std = assert_cookie_login_response(&raw_std, "login remember=false")?;
        let sess_cookie_std = extract_set_cookie_line(&raw_std.set_cookies, SESSION_COOKIE_NAME)
            .ok_or("Falta Set-Cookie sesión estándar")?;
        let csrf_cookie_std = extract_set_cookie_line(&raw_std.set_cookies, CSRF_COOKIE_NAME)
            .ok_or("Falta Set-Cookie CSRF estándar")?;
        if sess_cookie_std.contains("Max-Age=") || csrf_cookie_std.contains("Max-Age=") {
            return Err(format!(
                "Sesión estándar no debe persistir con Max-Age: {} / {}",
                sess_cookie_std, csrf_cookie_std
            ));
        }

        // Envejecer last_seen_at a hace 20 minutos
        sqlx::query(
            "UPDATE user_sessions SET last_seen_at = CURRENT_TIMESTAMP - INTERVAL '20 minutes' WHERE user_id = $1",
        )
        .bind(uid)
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

        // Consulta en segundo plano NO debe extender last_seen_at
        let (st_bg, _, body_bg) = http_req(
            addr,
            "GET",
            "/api/auth/me",
            Some(&tok_std),
            &[("X-Ordexa-Background", "1")],
            None,
        )
        .await;
        if st_bg != StatusCode::OK {
            return Err(format!("Poll con <30m debió responder 200 ({}): {}", st_bg, body_bg));
        }
        let mins_after_bg: f64 = sqlx::query_scalar(
            "SELECT (EXTRACT(EPOCH FROM (CURRENT_TIMESTAMP - last_seen_at)) / 60.0)::float8 FROM user_sessions WHERE user_id = $1 ORDER BY created_at DESC LIMIT 1",
        )
        .bind(uid)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        if mins_after_bg < 18.0 {
            return Err(format!(
                "X-Ordexa-Background no debe refrescar last_seen_at (edad quedó en {:.2} min)",
                mins_after_bg
            ));
        }

        // Actividad humana (POST /api/auth/activity) SÍ debe refrescar last_seen_at
        let (st_act, _, body_act) = http_req(
            addr,
            "POST",
            "/api/auth/activity",
            Some(&tok_std),
            &[],
            None,
        )
        .await;
        if st_act != StatusCode::OK {
            return Err(format!("POST /api/auth/activity falló ({}): {}", st_act, body_act));
        }
        let secs_after_act: f64 = sqlx::query_scalar(
            "SELECT EXTRACT(EPOCH FROM (CURRENT_TIMESTAMP - last_seen_at))::float8 FROM user_sessions WHERE user_id = $1 ORDER BY created_at DESC LIMIT 1",
        )
        .bind(uid)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        if secs_after_act > 15.0 {
            return Err(format!(
                "POST /api/auth/activity debió actualizar last_seen_at (quedó en {:.2}s)",
                secs_after_act
            ));
        }

        // Envejecer last_seen_at a 31 minutos -> debe expirar (401) y eliminar fila de BD
        sqlx::query(
            "UPDATE user_sessions SET last_seen_at = CURRENT_TIMESTAMP - INTERVAL '31 minutes' WHERE user_id = $1",
        )
        .bind(uid)
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;

        let (st_idle, _, body_idle) = http_req(
            addr,
            "GET",
            "/api/auth/me",
            Some(&tok_std),
            &[("X-Ordexa-Background", "1")],
            None,
        )
        .await;
        if st_idle != StatusCode::UNAUTHORIZED {
            return Err(format!(
                "Sesión estándar inactiva 31m debió retornar 401, obtuvo {} ({})",
                st_idle, body_idle
            ));
        }
        let remaining_std: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM user_sessions WHERE user_id = $1",
        )
        .bind(uid)
        .fetch_one(&pool)
        .await
        .map_err(|e| e.to_string())?;
        if remaining_std != 0 {
            return Err(format!(
                "Sesión expirada por inactividad debió limpiarse de BD, quedaron {}",
                remaining_std
            ));
        }

        // 2) Login con remember_session = true: Max-Age=43200 (12h), sobrevive inactividad de 2h, caduca tras 12h
        let login_rem_body = json!({
            "username": uname,
            "password": raw_pw,
            "remember_session": true,
        });
        let raw_rem = http_req_raw(
            addr,
            "POST",
            "/api/auth/login",
            None,
            &[],
            Some(login_rem_body.to_string().as_bytes()),
        )
        .await;
        if raw_rem.status != StatusCode::OK {
            return Err(format!("Login 12h falló ({}): {}", raw_rem.status, raw_rem.body));
        }
        let tok_rem = assert_cookie_login_response(&raw_rem, "login remember=true")?;
        let sess_cookie_rem = extract_set_cookie_line(&raw_rem.set_cookies, SESSION_COOKIE_NAME)
            .ok_or("Falta Set-Cookie 12h")?;
        if !sess_cookie_rem.contains("Max-Age=43200") {
            return Err(format!("Sesión 12h debe emitir Max-Age=43200: {}", sess_cookie_rem));
        }

        // 2 horas sin actividad todavía debe seguir vigente
        sqlx::query(
            "UPDATE user_sessions SET last_seen_at = CURRENT_TIMESTAMP - INTERVAL '2 hours' WHERE user_id = $1",
        )
        .bind(uid)
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;
        let (st_rem_ok, _, body_rem_ok) = http_req(
            addr,
            "GET",
            "/api/auth/me",
            Some(&tok_rem),
            &[("X-Ordexa-Background", "1")],
            None,
        )
        .await;
        if st_rem_ok != StatusCode::OK {
            return Err(format!(
                "Sesión 12h con 2h sin actividad debió seguir activa (obtuvo {}: {})",
                st_rem_ok, body_rem_ok
            ));
        }

        // Al superar tope de 12 horas (expires_at <= now) debe expirar
        sqlx::query(
            "UPDATE user_sessions SET expires_at = CURRENT_TIMESTAMP - INTERVAL '1 minute' WHERE user_id = $1",
        )
        .bind(uid)
        .execute(&pool)
        .await
        .map_err(|e| e.to_string())?;
        let (st_rem_exp, _, body_rem_exp) = http_req(
            addr,
            "GET",
            "/api/auth/me",
            Some(&tok_rem),
            &[],
            None,
        )
        .await;
        if st_rem_exp != StatusCode::UNAUTHORIZED {
            return Err(format!(
                "Sesión 12h vencida debió retornar 401, obtuvo {} ({})",
                st_rem_exp, body_rem_exp
            ));
        }

        Ok(())
    }
    .await;

    tracker.cleanup(&pool).await;
    if let Err(e) = test_res {
        panic!("{}", e);
    }
}
