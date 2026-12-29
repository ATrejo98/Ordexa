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

static GLOBAL_PG_ROLE_MUTEX: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn validate_isolated_test_db_url(url: &str) -> Result<(), String> {
    let parsed = url::Url::parse(url).map_err(|e| format!("URL Postgres inválida: {}", e))?;
    let db_name = parsed.path().trim_start_matches('/').trim().to_ascii_lowercase();
    if matches!(db_name.as_str(), "jantrar_dev" | "jantrar_prod" | "ordexa_prod") {
        return Err(format!(
            "BLOQUEO VAL-05: URL de pruebas apunta directamente a base operativa '{}'. Define TEST_DATABASE_URL hacia una instancia aislada.",
            db_name
        ));
    }
    Ok(())
}

async fn ensure_isolated_pg_cluster(pool: &PgPool) -> Result<(), String> {
    let forbidden_dbs: Vec<String> = sqlx::query_scalar(
        "SELECT datname FROM pg_database WHERE datname IN ('jantrar_dev', 'jantrar_prod', 'ordexa_prod') ORDER BY datname",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| format!("Error validando aislamiento de clúster PostgreSQL: {}", e))?;
    if !forbidden_dbs.is_empty() {
        return Err(format!(
            "BLOQUEO VAL-05: Se detectaron bases operativas {:?} en el clúster destino; abortando ejecución de pruebas.",
            forbidden_dbs
        ));
    }
    Ok(())
}

#[derive(Clone)]
struct PgRoleSnapshot {
    rolname: String,
    existed: bool,
    rolsuper: bool,
    rolinherit: bool,
    rolcreaterole: bool,
    rolcreatedb: bool,
    rolcanlogin: bool,
    rolbypassrls: bool,
    rolpassword: Option<String>,
}

struct IsolatedPgRoleGuard {
    _lock: Option<tokio::sync::MutexGuard<'static, ()>>,
    pool: PgPool,
    base_url: String,
    snapshots: Vec<PgRoleSnapshot>,
    restored: bool,
}

async fn snapshot_pg_roles(pool: &PgPool, roles: &[&str]) -> Result<Vec<PgRoleSnapshot>, String> {
    type PgAuthidTuple = (bool, bool, bool, bool, bool, bool, Option<String>);
    let mut out = Vec::with_capacity(roles.len());
    for &role_name in roles {
        let row_opt: Option<PgAuthidTuple> =
            sqlx::query_as(
                "SELECT rolsuper, rolinherit, rolcreaterole, rolcreatedb, rolcanlogin, rolbypassrls, rolpassword FROM pg_authid WHERE rolname = $1",
            )
            .bind(role_name)
            .fetch_optional(pool)
            .await
            .map_err(|e| format!("No se pudo capturar snapshot de rol '{}': {}", role_name, e))?;
        if let Some((rolsuper, rolinherit, rolcreaterole, rolcreatedb, rolcanlogin, rolbypassrls, rolpassword)) = row_opt {
            out.push(PgRoleSnapshot {
                rolname: role_name.to_string(),
                existed: true,
                rolsuper,
                rolinherit,
                rolcreaterole,
                rolcreatedb,
                rolcanlogin,
                rolbypassrls,
                rolpassword,
            });
        } else {
            out.push(PgRoleSnapshot {
                rolname: role_name.to_string(),
                existed: false,
                rolsuper: false,
                rolinherit: true,
                rolcreaterole: false,
                rolcreatedb: false,
                rolcanlogin: false,
                rolbypassrls: false,
                rolpassword: None,
            });
        }
    }
    Ok(out)
}

async fn restore_pg_role_snapshots(pool: &PgPool, snapshots: &[PgRoleSnapshot]) {
    for snap in snapshots {
        let quoted = snap.rolname.replace('"', "\"\"");
        if !snap.existed {
            let _ = sqlx::raw_sql(&format!(
                "DO $$ BEGIN IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = '{r}') THEN ALTER ROLE \"{q}\" WITH NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOLOGIN NOBYPASSRLS PASSWORD NULL; BEGIN DROP ROLE \"{q}\"; EXCEPTION WHEN dependent_objects_still_exist THEN NULL; END; END IF; END $$;",
                r = snap.rolname.replace('\'', "''"),
                q = quoted
            ))
            .execute(pool)
            .await;
            continue;
        }
        let pw_clause = match snap.rolpassword.as_deref() {
            Some(h) => format!("PASSWORD '{}'", h.replace('\'', "''")),
            None => "PASSWORD NULL".to_string(),
        };
        let alter_sql = format!(
            "ALTER ROLE \"{}\" WITH {} {} {} {} {} {} {};",
            quoted,
            if snap.rolsuper { "SUPERUSER" } else { "NOSUPERUSER" },
            if snap.rolinherit { "INHERIT" } else { "NOINHERIT" },
            if snap.rolcreaterole { "CREATEROLE" } else { "NOCREATEROLE" },
            if snap.rolcreatedb { "CREATEDB" } else { "NOCREATEDB" },
            if snap.rolcanlogin { "LOGIN" } else { "NOLOGIN" },
            if snap.rolbypassrls { "BYPASSRLS" } else { "NOBYPASSRLS" },
            pw_clause
        );
        let _ = sqlx::raw_sql(&alter_sql).execute(pool).await;
    }
}

impl IsolatedPgRoleGuard {
    async fn acquire(pool: &PgPool, roles: &[&str]) -> Self {
        let lock = GLOBAL_PG_ROLE_MUTEX.lock().await;
        let is_super: bool = sqlx::query_scalar("SELECT rolsuper FROM pg_roles WHERE rolname = current_user")
            .fetch_one(pool)
            .await
            .unwrap_or(false);
        if !is_super {
            panic!("BLOQUEO VAL-05: Se requiere superusuario en instancia PostgreSQL aislada para aislar roles.");
        }
        if let Err(err) = ensure_isolated_pg_cluster(pool).await {
            panic!("{}", err);
        }
        let base_url = std::env::var("TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .expect("TEST_DATABASE_URL requerida para aislamiento de roles");
        let snapshots = snapshot_pg_roles(pool, roles)
            .await
            .expect("Snapshot de roles PostgreSQL en instancia aislada");
        Self {
            _lock: Some(lock),
            pool: pool.clone(),
            base_url,
            snapshots,
            restored: false,
        }
    }

    async fn restore(mut self) {
        restore_pg_role_snapshots(&self.pool, &self.snapshots).await;
        self.restored = true;
        self._lock.take();
    }
}

impl Drop for IsolatedPgRoleGuard {
    fn drop(&mut self) {
        if !self.restored {
            let url = self.base_url.clone();
            let snapshots = self.snapshots.clone();
            let _ = std::thread::spawn(move || {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() {
                    rt.block_on(async move {
                        if let Ok(pool) = sqlx::postgres::PgPoolOptions::new()
                            .max_connections(2)
                            .connect(&url)
                            .await
                        {
                            restore_pg_role_snapshots(&pool, &snapshots).await;
                            pool.close().await;
                        }
                    });
                }
            })
            .join();
            self._lock.take();
        }
    }
}

async fn connect_test_pool() -> PgPool {
    dotenvy::dotenv().ok();
    let url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL o DATABASE_URL debe estar definida para pruebas de integración");
    if let Err(err) = validate_isolated_test_db_url(&url) {
        panic!("{}", err);
    }
    let pool = create_pool(&url).await.expect("Conexión a PostgreSQL");
    if let Err(err) = ensure_isolated_pg_cluster(&pool).await {
        panic!("{}", err);
    }
    run_migrations(&pool).await.expect("Migraciones al día");
    pool
}

async fn spawn_test_server_opt(pool: Option<Arc<PgPool>>, config: Config) -> SocketAddr {
    let cors = build_cors_layer(&config.cors_allowed_origins);
    let proxy_cfg = config.clone();
    let app = create_router_with_config(pool, config)
        .layer(axum::middleware::from_fn(crate::errors::sanitize_error_responses_middleware))
        .layer(axum::middleware::from_fn(security_headers_middleware))
        .layer(axum::Extension(proxy_cfg))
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
    let role_guard = IsolatedPgRoleGuard::acquire(&pool, &["jantrar_app", "jantrar_migrator"]).await;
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
    role_guard.restore().await;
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
            "can_manage_orders": true,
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
    let role_guard = IsolatedPgRoleGuard::acquire(&pool, &["jantrar_app", "jantrar_migrator"]).await;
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
            "can_manage_orders": true,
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

    role_guard.restore().await;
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
        let mut timeout_conn = timeout_pool
            .acquire()
            .await
            .map_err(|e| format!("acquire timeout_pool falló: {}", e))?;
        let active_timeout: String = sqlx::query_scalar("SHOW statement_timeout")
            .fetch_one(&mut *timeout_conn)
            .await
            .map_err(|e| format!("SHOW statement_timeout falló: {}", e))?;
        if !active_timeout.contains("500") {
            return Err(format!("PG_STATEMENT_TIMEOUT_MS=500 no aplicó en sesión (valor={})", active_timeout));
        }

        // Probar en la configuración regional activa y explícitamente bajo C y español (si están disponibles en la instancia)
        for lc_target in [None, Some("C"), Some("Spanish_Honduras.1252"), Some("es_ES")] {
            if let Some(lc) = lc_target
                && sqlx::query(&format!("SET lc_messages = '{}'", lc))
                    .execute(&mut *timeout_conn)
                    .await
                    .is_err()
            {
                continue;
            }
            let started = std::time::Instant::now();
            let sleep_err = sqlx::query("SELECT pg_sleep(1.5)")
                .execute(&mut *timeout_conn)
                .await
                .err()
                .ok_or("PG_STATEMENT_TIMEOUT_MS=500 debió cancelar pg_sleep(1.5)")?;
            let elapsed = started.elapsed();
            let sqlstate_ok = matches!(
                &sleep_err,
                sqlx::Error::Database(db_err) if db_err.code().as_deref() == Some("57014")
            );
            let err_lower = sleep_err.to_string().to_lowercase();
            let context_ok = err_lower.contains("statement timeout")
                || err_lower.contains("canceling statement")
                || err_lower.contains("tiempo de espera de sentencias")
                || err_lower.contains("cancelando la sentencia");
            if !sqlstate_ok || !context_ok || elapsed.as_millis() >= 1400 {
                return Err(format!(
                    "Error inesperado de statement_timeout (locale={:?}, elapsed={:?}, sqlstate_ok={}): {}",
                    lc_target, elapsed, sqlstate_ok, sleep_err
                ));
            }
        }
        drop(timeout_conn);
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
    let role_guard = IsolatedPgRoleGuard::acquire(&pool, &["jantrar_app", "jantrar_migrator"]).await;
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

    role_guard.restore().await;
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
    let role_guard = IsolatedPgRoleGuard::acquire(&pool, &["jantrar_app", "jantrar_migrator"]).await;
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

    role_guard.restore().await;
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

#[tokio::test]
async fn wave6_backup_restore_checklists_and_legacy_v1_under_jantrar_app() {
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::ERROR)
        .with_test_writer()
        .try_init();
    let pool = connect_test_pool().await;
    let role_guard = IsolatedPgRoleGuard::acquire(&pool, &["jantrar_app", "jantrar_migrator"]).await;
    let tag = alpha_tag();

    let is_super: bool = sqlx::query_scalar("SELECT rolsuper FROM pg_roles WHERE rolname = CURRENT_USER")
        .fetch_one(&pool)
        .await
        .unwrap_or(false);
    if !is_super {
        panic!("wave6_backup_restore_checklists requiere superusuario en instancia aislada");
    }

    let base_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL o DATABASE_URL requerido");

    let src_db = format!("ordexa_w6bak_src_{}", tag.to_lowercase());
    let dest_db = format!("ordexa_w6bak_dst_{}", tag.to_lowercase());
    let mut src_admin_u = url::Url::parse(&base_url).expect("URL Postgres válida");
    src_admin_u.set_path(&format!("/{}", src_db));
    let mut dst_admin_u = url::Url::parse(&base_url).expect("URL Postgres válida");
    dst_admin_u.set_path(&format!("/{}", dest_db));

    sqlx::query(&format!("CREATE DATABASE \"{}\"", src_db))
        .execute(&pool)
        .await
        .expect("crear BD origen w6");
    sqlx::query(&format!("CREATE DATABASE \"{}\"", dest_db))
        .execute(&pool)
        .await
        .expect("crear BD destino w6");

    let res: Result<(), String> = async {
        let src_admin = create_pool(src_admin_u.as_str()).await.map_err(|e| e.to_string())?;
        let dst_admin = create_pool(dst_admin_u.as_str()).await.map_err(|e| e.to_string())?;
        run_migrations(&src_admin).await.map_err(|e| e.to_string())?;
        run_migrations(&dst_admin).await.map_err(|e| e.to_string())?;

        let harden_sql = include_str!("../scripts/harden_pg_roles_and_audit.sql");
        sqlx::raw_sql(harden_sql).execute(&src_admin).await.map_err(|e| e.to_string())?;
        sqlx::raw_sql(harden_sql).execute(&dst_admin).await.map_err(|e| e.to_string())?;

        let app_pw = format!("W6BakApp!{}", tag);
        sqlx::raw_sql(&format!("ALTER ROLE jantrar_app WITH PASSWORD '{}';", app_pw))
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;

        // 1) Poblar BD ORIGEN: base, técnico LIDER + AUX, orden, plantilla + inspección checklist con foto PNG y bitácora
        let src_base_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ('W6S', 'Base W6 Origen', TRUE) RETURNING id",
        )
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        let src_tech_id: Uuid = sqlx::query_scalar(
            "INSERT INTO technicians (code, full_name, base_id, is_active, crew_role) VALUES ('W6L1', 'LIDER W6 UNO', $1, TRUE, 'LIDER') RETURNING id",
        )
        .bind(src_base_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        let src_aux_id: Uuid = sqlx::query_scalar(
            "INSERT INTO technicians (code, full_name, base_id, is_active, crew_role) VALUES ('W6A1', 'AUXILIAR W6 UNO', $1, TRUE, 'AUXILIAR') RETURNING id",
        )
        .bind(src_base_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        sqlx::query(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, order_type, source_system, resolved_tab, priority_level) VALUES ('W6SRC01', '000000101', 'Cliente W6 Origen', $1, 'INSTALACION', 'JIREH', 'ABIERTA', 3)",
        )
        .bind(src_base_id)
        .execute(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        let ger_role_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&src_admin)
            .await
            .map_err(|e| e.to_string())?;
        let src_ger_pw = "W6SrcGer#2026";
        let src_ger_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('WSIXSRCGER', 'Gerente W6 Src', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password(src_ger_pw).map_err(|e| e.to_string())?)
        .bind(ger_role_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        let audit_type_id: Uuid = sqlx::query_scalar(
            "INSERT INTO checklist_audit_types (code, name, color) VALUES ('W6AT', 'Auditoría W6', '#10B981') RETURNING id",
        )
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        let tpl_id: Uuid = sqlx::query_scalar(
            "INSERT INTO checklist_templates (code, name, audit_type_id, category_tag, pass_score_pct, max_photos, allow_na, is_active, track_quantities, allow_assistants) VALUES ('W6_TPL', 'Plantilla W6 Portátil', $1, 'Auditoría W6', 85, 6, TRUE, TRUE, FALSE, TRUE) RETURNING id",
        )
        .bind(audit_type_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        let cat_id: Uuid = sqlx::query_scalar(
            "INSERT INTO checklist_categories (template_id, name, sort_order) VALUES ($1, 'Seguridad W6', 10) RETURNING id",
        )
        .bind(tpl_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        let item_id: Uuid = sqlx::query_scalar(
            "INSERT INTO checklist_items (template_id, category_id, label, points, is_critical, require_photo, is_active, sort_order) VALUES ($1, $2, 'Arnés dieléctrico', 100, TRUE, TRUE, TRUE, 10) RETURNING id",
        )
        .bind(tpl_id)
        .bind(cat_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        let src_insp_id: Uuid = sqlx::query_scalar(
            "INSERT INTO checklist_inspections (template_id, template_name_snapshot, template_category_tag, pass_score_snapshot, technician_id, technician_name_snapshot, base_id, base_name_snapshot, inspector_user_id, inspector_name_snapshot, inspection_date, earned_points, max_points, score_pct, result_status, workflow_status, vehicle_plate, pass_count) VALUES ($1, 'Plantilla W6 Portátil', 'Auditoría W6', 85, $2, 'LIDER W6 UNO', $3, 'Base W6 Origen', $4, 'Gerente W6 Src', CURRENT_DATE, 100, 100, 100, 'APROBADO', 'FINALIZADA', 'W6-999', 1) RETURNING id",
        )
        .bind(tpl_id)
        .bind(src_tech_id)
        .bind(src_base_id)
        .bind(src_ger_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        sqlx::query(
            "INSERT INTO checklist_inspection_answers (inspection_id, category_name, item_id, item_label, points_possible, points_earned, is_critical, require_photo, state, sort_order) VALUES ($1, 'Seguridad W6', $2, 'Arnés dieléctrico', 100, 100, TRUE, TRUE, 'pass', 10)",
        )
        .bind(src_insp_id)
        .bind(item_id)
        .execute(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        sqlx::query(
            "INSERT INTO checklist_inspection_assistants (inspection_id, technician_id, technician_name_snapshot, crew_role_snapshot) VALUES ($1, $2, 'AUXILIAR W6 UNO', 'AUXILIAR')",
        )
        .bind(src_insp_id)
        .bind(src_aux_id)
        .execute(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        let png_bytes = include_bytes!("../assets/ordexa-icon-192.png");
        let png_sha = crate::services::state_backup::sha256_hex(png_bytes);
        let src_att_id: Uuid = sqlx::query_scalar(
            "INSERT INTO checklist_attachments (inspection_id, item_id, caption, mime_type, width_px, height_px, file_size_bytes, sha256_hex, image_data) VALUES ($1, $2, 'Evidencia Arnés', 'image/png', 192, 192, $3, $4, $5) RETURNING id",
        )
        .bind(src_insp_id)
        .bind(item_id)
        .bind(png_bytes.len() as i32)
        .bind(&png_sha)
        .bind(&png_bytes[..])
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        sqlx::query(
            "INSERT INTO checklist_inspection_logs (inspection_id, action_type, title, details, actor_user_id, actor_name) VALUES ($1, 'AUDITORIA_CONCLUIDA', 'Cerrada en origen', 'Foto OK', $2, 'Gerente W6 Src')",
        )
        .bind(src_insp_id)
        .bind(src_ger_id)
        .execute(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        // 2) En DESTINO: sembrar una OT existente y un checklist existente ANTES de restaurar
        let dst_ger_role_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&dst_admin)
            .await
            .map_err(|e| e.to_string())?;
        let dst_ger_pw = "W6DstGer#2026";
        let dst_ger_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('WSIXDSTGER', 'Gerente W6 Dst', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password(dst_ger_pw).map_err(|e| e.to_string())?)
        .bind(dst_ger_role_id)
        .fetch_one(&dst_admin)
        .await
        .map_err(|e| e.to_string())?;

        let dst_base_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ('W6D', 'Base W6 Dst Keep', TRUE) RETURNING id",
        )
        .fetch_one(&dst_admin)
        .await
        .map_err(|e| format!("insert dst_base: {}", e))?;
        let dst_tech_id: Uuid = sqlx::query_scalar(
            "INSERT INTO technicians (code, full_name, base_id, is_active, crew_role) VALUES ('W6DSTT', 'TECNICO DEST KEEP', $1, TRUE, 'LIDER') RETURNING id",
        )
        .bind(dst_base_id)
        .fetch_one(&dst_admin)
        .await
        .map_err(|e| e.to_string())?;
        sqlx::query(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, scheduled_technician_id, order_type, source_system, resolved_tab, priority_level) VALUES ('W6KEEP01', '000000901', 'ORDEN EXISTENTE PRESERVAR', $1, $2, 'REPARACION', 'JIREH', 'ABIERTA', 2)",
        )
        .bind(dst_base_id)
        .bind(dst_tech_id)
        .execute(&dst_admin)
        .await
        .map_err(|e| e.to_string())?;
        let dst_tpl_id: Uuid = sqlx::query_scalar("SELECT id FROM checklist_templates LIMIT 1")
            .fetch_one(&dst_admin)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query(
            "INSERT INTO checklist_inspections (template_id, template_name_snapshot, template_category_tag, pass_score_snapshot, technician_id, technician_name_snapshot, base_id, inspector_user_id, inspector_name_snapshot, inspection_date, earned_points, max_points, score_pct, result_status, workflow_status) VALUES ($1, 'Plantilla Dst Keep', 'EPP', 85, $2, 'TECNICO DEST KEEP', $3, $4, 'Gerente W6 Dst', CURRENT_DATE, 100, 100, 100, 'APROBADO', 'FINALIZADA')",
        )
        .bind(dst_tpl_id)
        .bind(dst_tech_id)
        .bind(dst_base_id)
        .bind(dst_ger_id)
        .execute(&dst_admin)
        .await
        .map_err(|e| e.to_string())?;

        src_admin.close().await;
        dst_admin.close().await;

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

        let (tok_src_ger, _) = create_user_session(&src_app_pool, src_ger_id, None).await.map_err(|e| e.to_string())?;
        let (tok_dst_ger, _) = create_user_session(&dst_app_pool, dst_ger_id, None).await.map_err(|e| e.to_string())?;

        // Exportar respaldo v2 con include_checklists = true
        let http_cli = reqwest::Client::new();
        let src_csrf = derive_csrf_token(&tok_src_ger);
        let export_resp = http_cli
            .post(format!("http://{}/api/settings/backup/export", src_addr))
            .header("Cookie", format!("{}={}; {}={}", SESSION_COOKIE_NAME, tok_src_ger, CSRF_COOKIE_NAME, src_csrf))
            .header("X-CSRF-Token", src_csrf)
            .json(&json!({ "include_users": true, "include_orders": true, "include_checklists": true, "confirm_password": src_ger_pw }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if export_resp.status() != StatusCode::OK {
            return Err(format!("Export v2 checklists falló: {}", export_resp.status()));
        }
        let zip_bytes = export_resp.bytes().await.map_err(|e| e.to_string())?.to_vec();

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
            return Err(format!("Inspect v2 falló: {} {}", st_insp, b_insp));
        }
        let insp_v: Value = serde_json::from_str(&b_insp).map_err(|e| e.to_string())?;
        if insp_v["compatible"].as_bool() != Some(true)
            || insp_v["manifest"]["format_version"].as_u64() != Some(2)
            || insp_v["manifest"]["includes_checklists"].as_bool() != Some(true)
            || insp_v["manifest"]["counts"]["checklist_inspections"].as_u64() != Some(1)
            || insp_v["manifest"]["counts"]["checklist_attachments"].as_u64() != Some(1)
        {
            return Err(format!("Inspect v2 inesperado: {}", b_insp));
        }

        // Caso A (CRÍTICO): restore_config=true, restore_orders=false, restore_checklists=false -> NO borra ni modifica órdenes ni checklists existentes!
        let (c_a, b_a) = build_multipart_backup(
            &zip_bytes,
            &[
                ("restore_config", "true"),
                ("restore_users", "false"),
                ("restore_orders", "false"),
                ("restore_checklists", "false"),
                ("replace_existing_orders", "false"),
                ("replace_existing_checklists", "false"),
                ("confirm_password", dst_ger_pw),
            ],
        );
        let (st_a, _, txt_a) = http_req(
            dst_addr,
            "POST",
            "/api/settings/backup/restore",
            Some(&tok_dst_ger),
            &[("Content-Type", &c_a)],
            Some(&b_a),
        )
        .await;
        if st_a != StatusCode::OK {
            return Err(format!("Restore config-only con restore_orders=false falló: {} {}", st_a, txt_a));
        }
        let preserved_counts: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM work_orders WHERE customer_code = 'W6KEEP01'), (SELECT COUNT(*) FROM checklist_inspections WHERE template_name_snapshot = 'Plantilla Dst Keep'), (SELECT COUNT(*) FROM checklist_templates WHERE code = 'W6_TPL')",
        )
        .fetch_one(&dst_app_pool)
        .await
        .map_err(|e| e.to_string())?;
        if preserved_counts != (1, 1, 1) {
            return Err(format!("restore_orders=false borró o no preservó registros esperados: {:?}", preserved_counts));
        }

        // Caso B/C: 409 CONFLICT si pide restore_orders=true sin replace_existing_orders, o restore_checklists=true sin replace_existing_checklists
        let (c_b, b_b) = build_multipart_backup(
            &zip_bytes,
            &[
                ("restore_config", "false"),
                ("restore_orders", "true"),
                ("replace_existing_orders", "false"),
                ("confirm_password", dst_ger_pw),
            ],
        );
        let (st_b, _, _) = http_req(dst_addr, "POST", "/api/settings/backup/restore", Some(&tok_dst_ger), &[("Content-Type", &c_b)], Some(&b_b)).await;
        if st_b != StatusCode::CONFLICT {
            return Err(format!("Debió retornar 409 al restaurar órdenes sin replace_existing_orders, dio {}", st_b));
        }
        let (c_c, b_c) = build_multipart_backup(
            &zip_bytes,
            &[
                ("restore_config", "false"),
                ("restore_checklists", "true"),
                ("replace_existing_checklists", "false"),
                ("confirm_password", dst_ger_pw),
            ],
        );
        let (st_c, _, _) = http_req(dst_addr, "POST", "/api/settings/backup/restore", Some(&tok_dst_ger), &[("Content-Type", &c_c)], Some(&b_c)).await;
        if st_c != StatusCode::CONFLICT {
            return Err(format!("Debió retornar 409 al restaurar checklists sin replace_existing_checklists, dio {}", st_c));
        }

        // Caso D: restore_orders=true (replace=true) y restore_checklists=false -> reemplaza OTs y conserva checklists existentes
        let (c_d, b_d) = build_multipart_backup(
            &zip_bytes,
            &[
                ("restore_config", "true"),
                ("restore_orders", "true"),
                ("replace_existing_orders", "true"),
                ("restore_checklists", "false"),
                ("confirm_password", dst_ger_pw),
            ],
        );
        let (st_d, _, txt_d) = http_req(dst_addr, "POST", "/api/settings/backup/restore", Some(&tok_dst_ger), &[("Content-Type", &c_d)], Some(&b_d)).await;
        if st_d != StatusCode::OK {
            return Err(format!("Restore mixto (solo órdenes) falló: {} {}", st_d, txt_d));
        }
        let d_checks: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM work_orders WHERE customer_code = 'W6SRC01'), (SELECT COUNT(*) FROM work_orders WHERE customer_code = 'W6KEEP01'), (SELECT COUNT(*) FROM checklist_inspections WHERE template_name_snapshot = 'Plantilla Dst Keep')",
        )
        .fetch_one(&dst_app_pool)
        .await
        .map_err(|e| e.to_string())?;
        if d_checks != (1, 0, 1) {
            return Err(format!("Restore mixto no conservó checklists o no reemplazó órdenes: {:?}", d_checks));
        }

        // Caso E: Alterar binario de foto en el ZIP -> debe rechazar con 400 y hacer rollback total
        let mut tampered_zip = Vec::new();
        {
            let mut zr = zip::ZipArchive::new(Cursor::new(&zip_bytes)).map_err(|e| e.to_string())?;
            let mut zw = zip::ZipWriter::new(Cursor::new(&mut tampered_zip));
            let opts = zip::write::SimpleFileOptions::default();
            for i in 0..zr.len() {
                let mut f = zr.by_index(i).map_err(|e| e.to_string())?;
                let fname = f.name().map_err(|e| e.to_string())?.to_string();
                let mut data = Vec::new();
                std::io::Read::read_to_end(&mut f, &mut data).map_err(|e| e.to_string())?;
                if fname.starts_with("assets/checklists/") && !data.is_empty() {
                    data[0] ^= 0xFF;
                }
                zw.start_file(&fname, opts).map_err(|e| e.to_string())?;
                zw.write_all(&data).map_err(|e| e.to_string())?;
            }
            zw.finish().map_err(|e| e.to_string())?;
        }
        let (c_e, b_e) = build_multipart_backup(
            &tampered_zip,
            &[
                ("restore_config", "true"),
                ("restore_orders", "false"),
                ("restore_checklists", "true"),
                ("replace_existing_checklists", "true"),
                ("confirm_password", dst_ger_pw),
            ],
        );
        let (st_e, _, _) = http_req(dst_addr, "POST", "/api/settings/backup/restore", Some(&tok_dst_ger), &[("Content-Type", &c_e)], Some(&b_e)).await;
        if st_e != StatusCode::BAD_REQUEST {
            return Err(format!("ZIP con imagen checklist adulterada debió dar 400, dio {}", st_e));
        }
        let rollback_ok: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM checklist_inspections WHERE template_name_snapshot = 'Plantilla Dst Keep'",
        )
        .fetch_one(&dst_app_pool)
        .await
        .map_err(|e| e.to_string())?;
        if rollback_ok != 1 {
            return Err("Rollback falló tras ZIP corrupto".to_string());
        }

        // Caso F: Restauración completa (incluyendo checklists, fotos, auxiliares y logs bajo jantrar_app)
        let (c_f, b_f) = build_multipart_backup(
            &zip_bytes,
            &[
                ("restore_config", "true"),
                ("restore_users", "true"),
                ("restore_orders", "true"),
                ("restore_checklists", "true"),
                ("replace_existing_orders", "true"),
                ("replace_existing_checklists", "true"),
                ("confirm_password", dst_ger_pw),
            ],
        );
        let (st_f, _, txt_f) = http_req(dst_addr, "POST", "/api/settings/backup/restore", Some(&tok_dst_ger), &[("Content-Type", &c_f)], Some(&b_f)).await;
        if st_f != StatusCode::OK {
            return Err(format!("Restore completo con checklists falló: {} {}", st_f, txt_f));
        }
        let f_checks: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM checklist_inspections WHERE vehicle_plate = 'W6-999'), (SELECT COUNT(*) FROM checklist_inspection_answers), (SELECT COUNT(*) FROM checklist_inspection_assistants), (SELECT COUNT(*) FROM checklist_attachments WHERE sha256_hex = $1), (SELECT COUNT(*) FROM checklist_inspection_logs WHERE action_type = 'AUDITORIA_CONCLUIDA')",
        )
        .bind(&png_sha)
        .fetch_one(&dst_app_pool)
        .await
        .map_err(|e| e.to_string())?;
        if f_checks != (1, 1, 1, 1, 1) {
            return Err(format!("Datos checklist restaurados incompletos: {:?}", f_checks));
        }

        // Verificar descarga de fotografía restaurada y header Cache-Control privado estricto
        let raw_att = http_req_raw(
            dst_addr,
            "GET",
            &format!("/api/checklists/attachments/{}", src_att_id),
            Some(&tok_dst_ger),
            &[],
            None,
        )
        .await;
        if raw_att.status != StatusCode::OK {
            return Err(format!("Descarga de foto restaurada falló: {}", raw_att.status));
        }
        let cc = raw_att.headers.get("cache-control").cloned().unwrap_or_default();
        if !cc.contains("no-store") {
            return Err(format!("Evidencia checklist privada debe tener Cache-Control no-store, tuvo '{}'", cc));
        }

        // Caso G: Compatibilidad con respaldo legado v1 (sin bloque de checklists ni wipe de plantillas/auditorías)
        let now = Utc::now();
        let legacy_state = json!({
            "bases": [{
                "id": src_base_id,
                "code": "W6S",
                "name": "Base W6 Origen",
                "is_active": true,
                "created_at": now
            }]
        });
        let legacy_state_bytes = serde_json::to_vec(&legacy_state).unwrap();
        let legacy_sha = crate::services::state_backup::sha256_hex(&legacy_state_bytes);
        let mut legacy_counts = serde_json::Map::new();
        for k in [
            "bases", "external_systems", "system_column_mappings", "jireh_base_mappings",
            "contractors", "contractor_category_limits", "contractor_quota_groups",
            "technicians", "jireh_technician_mappings", "sectors",
            "jireh_colonia_sectors", "colonia_locations", "geocode_cache",
            "operation_subcategories", "order_type_configs", "mct_tracking_statuses",
            "jantrar_order_statuses", "external_status_mappings", "origin_admin_queue_patterns",
            "priority_configs", "warranty_scheme_rules", "brand_logos",
            "roles", "users", "user_bases", "user_systems",
            "import_batches", "work_orders", "external_order_references",
            "work_order_logs", "outside_ense_requests",
            "technician_route_history", "technician_daily_assignments",
        ] {
            legacy_counts.insert(k.to_string(), json!(if k == "bases" { 1 } else { 0 }));
        }
        let legacy_manifest = json!({
            "format": crate::services::state_backup::BACKUP_FORMAT_ID,
            "format_version": crate::services::state_backup::LEGACY_BACKUP_FORMAT_VERSION,
            "app_version": "0.1.0",
            "schema_migrations_max": 56,
            "exported_at": now,
            "exported_by_username": "LEGACY_ADMIN",
            "includes_config_catalogs": true,
            "includes_users_roles": false,
            "includes_work_orders": false,
            "payload_sha256": legacy_sha,
            "assets_sha256": {},
            "counts": Value::Object(legacy_counts)
        });
        let mut legacy_zip = Vec::new();
        {
            let mut zw = zip::ZipWriter::new(Cursor::new(&mut legacy_zip));
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("manifest.json", opts).unwrap();
            zw.write_all(&serde_json::to_vec(&legacy_manifest).unwrap()).unwrap();
            zw.start_file("state.json", opts).unwrap();
            zw.write_all(&legacy_state_bytes).unwrap();
            zw.finish().unwrap();
        }
        // Intentar restore_checklists=true con v1 -> 400
        let (c_g_bad, b_g_bad) = build_multipart_backup(
            &legacy_zip,
            &[
                ("restore_config", "false"),
                ("restore_checklists", "true"),
                ("confirm_password", dst_ger_pw),
            ],
        );
        let (st_g_bad, _, _) = http_req(dst_addr, "POST", "/api/settings/backup/restore", Some(&tok_dst_ger), &[("Content-Type", &c_g_bad)], Some(&b_g_bad)).await;
        if st_g_bad != StatusCode::BAD_REQUEST {
            return Err(format!("Respaldo v1 con restore_checklists=true debió dar 400, dio {}", st_g_bad));
        }

        // Restaurar legado v1 con restore_config=true, restore_orders=false, restore_checklists=false -> 200 y preserva plantillas + auditorías + órdenes
        let (c_g, b_g) = build_multipart_backup(
            &legacy_zip,
            &[
                ("restore_config", "true"),
                ("restore_users", "false"),
                ("restore_orders", "false"),
                ("restore_checklists", "false"),
                ("confirm_password", dst_ger_pw),
            ],
        );
        let (st_g, _, txt_g) = http_req(dst_addr, "POST", "/api/settings/backup/restore", Some(&tok_dst_ger), &[("Content-Type", &c_g)], Some(&b_g)).await;
        if st_g != StatusCode::OK {
            return Err(format!("Restore respaldo legado v1 falló: {} {}", st_g, txt_g));
        }
        let legacy_preserved: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM checklist_templates WHERE code = 'W6_TPL'), (SELECT COUNT(*) FROM checklist_inspections WHERE vehicle_plate = 'W6-999'), (SELECT COUNT(*) FROM work_orders WHERE customer_code = 'W6SRC01')",
        )
        .fetch_one(&dst_app_pool)
        .await
        .map_err(|e| e.to_string())?;
        if legacy_preserved != (1, 1, 1) {
            return Err(format!("Respaldo legado v1 borró plantillas, checklists u órdenes existentes: {:?}", legacy_preserved));
        }

        src_app_pool.close().await;
        dst_app_pool.close().await;
        Ok(())
    }
    .await;

    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", src_db)).execute(&pool).await;
    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", dest_db)).execute(&pool).await;
    role_guard.restore().await;
    if let Err(e) = res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn wave6_checklists_security_immutability_concurrency_and_rbac_under_jantrar_app() {
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::ERROR)
        .with_test_writer()
        .try_init();
    let pool = connect_test_pool().await;
    let role_guard = IsolatedPgRoleGuard::acquire(&pool, &["jantrar_app", "jantrar_migrator"]).await;
    let tag = alpha_tag();

    let is_super: bool = sqlx::query_scalar("SELECT rolsuper FROM pg_roles WHERE rolname = CURRENT_USER")
        .fetch_one(&pool)
        .await
        .unwrap_or(false);
    if !is_super {
        panic!("wave6_checklists_security requiere superusuario en instancia aislada");
    }

    let base_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL o DATABASE_URL requerido");
    let iso_db = format!("ordexa_w6sec_{}", tag.to_lowercase());
    let mut admin_u = url::Url::parse(&base_url).expect("URL Postgres válida");
    admin_u.set_path(&format!("/{}", iso_db));
    sqlx::query(&format!("CREATE DATABASE \"{}\"", iso_db))
        .execute(&pool)
        .await
        .expect("crear BD aislada w6sec");

    let res: Result<(), String> = async {
        let admin_pool = create_pool(admin_u.as_str()).await.map_err(|e| e.to_string())?;
        run_migrations(&admin_pool).await.map_err(|e| e.to_string())?;
        sqlx::raw_sql(include_str!("../scripts/harden_pg_roles_and_audit.sql"))
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;

        let app_pw = format!("W6SecApp!{}", tag);
        sqlx::raw_sql(&format!("ALTER ROLE jantrar_app WITH PASSWORD '{}';", app_pw))
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;

        let base_a: Uuid = sqlx::query_scalar("INSERT INTO bases (code, name, is_active) VALUES ('W6A', 'Base W6 A', TRUE) RETURNING id")
            .fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let base_b: Uuid = sqlx::query_scalar("INSERT INTO bases (code, name, is_active) VALUES ('W6B', 'Base W6 B', TRUE) RETURNING id")
            .fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;

        let t_a: Uuid = sqlx::query_scalar("INSERT INTO technicians (code, full_name, base_id, is_active, crew_role) VALUES ('TA1', 'LIDER BASE A', $1, TRUE, 'LIDER') RETURNING id")
            .bind(base_a).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let aux_a: Uuid = sqlx::query_scalar("INSERT INTO technicians (code, full_name, base_id, is_active, crew_role) VALUES ('AA1', 'AUX BASE A', $1, TRUE, 'AUXILIAR') RETURNING id")
            .bind(base_a).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let t_a_inact: Uuid = sqlx::query_scalar("INSERT INTO technicians (code, full_name, base_id, is_active, crew_role) VALUES ('TAI1', 'INACTIVO BASE A', $1, FALSE, 'LIDER') RETURNING id")
            .bind(base_a).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let t_b: Uuid = sqlx::query_scalar("INSERT INTO technicians (code, full_name, base_id, is_active, crew_role) VALUES ('TB1', 'LIDER BASE B', $1, TRUE, 'LIDER') RETURNING id")
            .bind(base_b).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let aux_b: Uuid = sqlx::query_scalar("INSERT INTO technicians (code, full_name, base_id, is_active, crew_role) VALUES ('AB1', 'AUX BASE B', $1, TRUE, 'AUXILIAR') RETURNING id")
            .bind(base_b).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let aux_null: Uuid = sqlx::query_scalar("INSERT INTO technicians (code, full_name, base_id, is_active, crew_role) VALUES ('AN1', 'AUX SIN BASE', NULL, TRUE, 'AUXILIAR') RETURNING id")
            .fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;

        let tpl_id: Uuid = sqlx::query_scalar(
            "INSERT INTO checklist_templates (code, name, category_tag, pass_score_pct, max_photos, allow_na, is_active, track_quantities, allow_assistants) VALUES ('W6_SEC_TPL', 'Plantilla W6 Base 100', 'EPP', 85, 6, TRUE, TRUE, FALSE, TRUE) RETURNING id",
        )
        .fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let cat_sec_id: Uuid = sqlx::query_scalar(
            "INSERT INTO checklist_categories (template_id, name, sort_order) VALUES ($1, 'Seguridad Base 100', 10) RETURNING id",
        )
        .bind(tpl_id).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        sqlx::query(
            "INSERT INTO checklist_items (template_id, category_id, label, points, is_critical, require_photo, is_active, sort_order) VALUES ($1, $2, 'Casco Base 100', 100, TRUE, FALSE, TRUE, 10)",
        )
        .bind(tpl_id).bind(cat_sec_id).execute(&admin_pool).await.map_err(|e| e.to_string())?;

        let ger_role_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let ger_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('WSIXSECGER', 'Gerente W6', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password("GerW6Sec!9").map_err(|e| e.to_string())?)
        .bind(ger_role_id)
        .fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;

        let sup_a_role_id: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, hierarchy_rank, permissions) VALUES ('W6_SUP_A', 'Sup Base A W6', 50, $1) RETURNING id",
        )
        .bind(json!({
            "can_view_checklists": true,
            "can_apply_checklists": true,
            "can_manage_checklist_templates": true,
            "can_approve_checklist_reopen": false,
            "can_view_orders": true,
            "can_manage_orders": true
        }))
        .fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let sup_a_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, base_id, all_bases, all_systems, is_active, must_change_password) VALUES ('WSIXSUPA', 'Sup Base A', $1, $2, $3, FALSE, FALSE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password("SupW6Sec!9").map_err(|e| e.to_string())?)
        .bind(sup_a_role_id)
        .bind(base_a)
        .fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;

        // Roles para las 3 modalidades de Centro de Control de Órdenes
        let role_no_orders: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, hierarchy_rank, permissions) VALUES ('W6_NO_ORD', 'Sin Ordenes', 30, $1) RETURNING id",
        )
        .bind(json!({
            "can_view_orders": false,
            "can_manage_orders": false,
            "can_view_technicians_monitor": false,
            "can_view_field_visibility": false,
            "can_view_dashboard": false,
            "can_view_coverage_map": false,
            "can_view_import": false,
            "can_move_out_of_ense": false,
            "can_view_activity_logs": false,
            "can_view_checklists": true
        }))
        .fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let role_view_orders: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, hierarchy_rank, permissions) VALUES ('W6_VIEW_ORD', 'Solo Vista Ordenes', 30, $1) RETURNING id",
        )
        .bind(json!({ "can_view_orders": true, "can_manage_orders": false }))
        .fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let role_mgr_orders: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, hierarchy_rank, permissions) VALUES ('W6_MGR_ORD', 'Ver y Gestionar', 30, $1) RETURNING id",
        )
        .bind(json!({ "can_view_orders": true, "can_manage_orders": true, "can_view_dashboard_warranties": false }))
        .fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;

        let u_no_ord: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('WSIXNOORD', 'Sin Ord', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        ).bind(hash_password("OrdTest#1").map_err(|e| e.to_string())?).bind(role_no_orders).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let u_view_ord: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('WSIXVWORD', 'Vista Ord', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        ).bind(hash_password("OrdTest#1").map_err(|e| e.to_string())?).bind(role_view_orders).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let u_mgr_ord: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('WSIXMGORD', 'Mgr Ord', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        ).bind(hash_password("OrdTest#1").map_err(|e| e.to_string())?).bind(role_mgr_orders).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;

        let wo_a_id: Uuid = sqlx::query_scalar(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, order_type, source_system, resolved_tab, priority_level) VALUES ('W6ORD1', '000000501', 'Cliente OT W6', $1, 'INSTALACION', 'JIREH', 'ABIERTA', 3) RETURNING id",
        )
        .bind(base_a).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;

        // Evidencia en Base B creada como Gerente para probar aislamiento de adjuntos
        let insp_b_id: Uuid = sqlx::query_scalar(
            "INSERT INTO checklist_inspections (template_id, template_name_snapshot, template_category_tag, pass_score_snapshot, technician_id, technician_name_snapshot, base_id, base_name_snapshot, inspector_user_id, inspector_name_snapshot, inspection_date, earned_points, max_points, score_pct, result_status, workflow_status) VALUES ($1, 'Plantilla B', 'EPP', 85, $2, 'LIDER BASE B', $3, 'Base W6 B', $4, 'Gerente W6', CURRENT_DATE, 100, 100, 100, 'APROBADO', 'FINALIZADA') RETURNING id",
        )
        .bind(tpl_id).bind(t_b).bind(base_b).bind(ger_id).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let png_bytes = include_bytes!("../assets/ordexa-icon-192.png");
        let att_b_id: Uuid = sqlx::query_scalar(
            "INSERT INTO checklist_attachments (inspection_id, caption, mime_type, width_px, height_px, file_size_bytes, sha256_hex, image_data) VALUES ($1, 'Foto Base B', 'image/png', 192, 192, $2, $3, $4) RETURNING id",
        )
        .bind(insp_b_id).bind(png_bytes.len() as i32).bind(crate::services::state_backup::sha256_hex(png_bytes)).bind(&png_bytes[..]).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;

        // Conectar servidor Axum estrictamente bajo jantrar_app
        let mut app_u = admin_u.clone();
        app_u.set_username("jantrar_app").map_err(|_| "user".to_string())?;
        app_u.set_password(Some(&app_pw)).map_err(|_| "pw".to_string())?;
        let app_pool = create_pool(app_u.as_str()).await.map_err(|e| e.to_string())?;
        let mut cfg = Config::from_env();
        cfg.cors_allowed_origins = vec!["http://localhost:5173".to_string()];
        let addr = spawn_test_server(app_pool.clone(), cfg).await;

        let (tok_ger, _) = create_user_session(&app_pool, ger_id, None).await.map_err(|e| e.to_string())?;
        let (tok_sup_a, _) = create_user_session(&app_pool, sup_a_id, None).await.map_err(|e| e.to_string())?;
        let (tok_no_ord, _) = create_user_session(&app_pool, u_no_ord, None).await.map_err(|e| e.to_string())?;
        let (tok_view_ord, _) = create_user_session(&app_pool, u_view_ord, None).await.map_err(|e| e.to_string())?;
        let (tok_mgr_ord, _) = create_user_session(&app_pool, u_mgr_ord, None).await.map_err(|e| e.to_string())?;

        // A) BOLA / Aislamiento de Base / Técnico Inactivo / Scope Global en Checklists
        let (st_chk_other, _, _) = http_req(
            addr, "GET", &format!("/api/checklists/inspections/check-existing?template_id={}&technician_id={}", tpl_id, t_b),
            Some(&tok_sup_a), &[], None,
        ).await;
        if st_chk_other != StatusCode::FORBIDDEN {
            return Err(format!("check-existing cross-base debió dar 403, dio {}", st_chk_other));
        }

        for (case_lbl, payload, expected_st) in [
            ("start tech otra base", json!({ "template_id": tpl_id, "technician_id": t_b }), StatusCode::FORBIDDEN),
            ("start tech B spoofing base A", json!({ "template_id": tpl_id, "technician_id": t_b, "base_id": base_a }), StatusCode::FORBIDDEN),
            ("start tech inactivo", json!({ "template_id": tpl_id, "technician_id": t_a_inact }), StatusCode::BAD_REQUEST),
            ("start aux otra base", json!({ "template_id": tpl_id, "technician_id": t_a, "assistant_ids": [aux_b] }), StatusCode::FORBIDDEN),
            ("start aux base NULL", json!({ "template_id": tpl_id, "technician_id": t_a, "assistant_ids": [aux_null] }), StatusCode::FORBIDDEN),
        ] {
            let (st, _, body) = http_req(
                addr, "POST", "/api/checklists/inspections/start", Some(&tok_sup_a),
                &[("Content-Type", "application/json")], Some(payload.to_string().as_bytes()),
            ).await;
            if st != expected_st {
                return Err(format!("Caso '{}' debió dar {}, dio {}: {}", case_lbl, expected_st, st, body));
            }
        }

        // Scope global requerido en CRUD de plantillas/tipos globales
        let (st_tpl_global, _, _) = http_req(
            addr, "POST", "/api/checklists/audit-types", Some(&tok_sup_a),
            &[("Content-Type", "application/json")], Some(json!({ "name": "Tipo Ilegal Local" }).to_string().as_bytes()),
        ).await;
        if st_tpl_global != StatusCode::FORBIDDEN {
            return Err(format!("Cuenta con base restringida no debe crear audit_types globales (403), dio {}", st_tpl_global));
        }

        // Foto Base B prohibida para Sup A; Permitida con no-store para Gerente
        let (st_att_forb, _, _) = http_req(addr, "GET", &format!("/api/checklists/attachments/{}", att_b_id), Some(&tok_sup_a), &[], None).await;
        if st_att_forb != StatusCode::FORBIDDEN {
            return Err(format!("Adjunto cross-base debió dar 403, dio {}", st_att_forb));
        }
        let raw_att_ok = http_req_raw(addr, "GET", &format!("/api/checklists/attachments/{}", att_b_id), Some(&tok_ger), &[], None).await;
        if raw_att_ok.status != StatusCode::OK || !raw_att_ok.headers.get("cache-control").map(|s| s.contains("no-store")).unwrap_or(false) {
            return Err(format!("Adjunto autorizado falló o debilitó no-store: {} {:?}", raw_att_ok.status, raw_att_ok.headers.get("cache-control")));
        }

        // Branding público conserva cache inmutable con ?v=, mientras privados fuerzan no-store
        let raw_pub_icon = http_req_raw(addr, "GET", "/api/branding/icon/192.png?v=ordexa-default-v1", None, &[], None).await;
        if raw_pub_icon.status != StatusCode::OK || !raw_pub_icon.headers.get("cache-control").map(|s| s.contains("immutable")).unwrap_or(false) {
            return Err(format!("Icono público versionado debió preservar Cache-Control immutable, tuvo {:?}", raw_pub_icon.headers.get("cache-control")));
        }
        let raw_me = http_req_raw(addr, "GET", "/api/auth/me", Some(&tok_ger), &[], None).await;
        if !raw_me.headers.get("cache-control").map(|s| s.contains("no-store")).unwrap_or(false) {
            return Err(format!("Endpoint privado /api/auth/me debe mantener no-store, tuvo {:?}", raw_me.headers.get("cache-control")));
        }

        // B) Camino positivo + Concurrencia Optimista (version / 428 / 409) + 0068 Inmutabilidad & RESTRICT
        let (st_start, _, b_start) = http_req(
            addr, "POST", "/api/checklists/inspections/start", Some(&tok_sup_a),
            &[("Content-Type", "application/json")],
            Some(json!({ "template_id": tpl_id, "technician_id": t_a, "assistant_ids": [aux_a] }).to_string().as_bytes()),
        ).await;
        if st_start != StatusCode::OK {
            return Err(format!("start_inspection legítimo falló: {} {}", st_start, b_start));
        }
        let started: Value = serde_json::from_str(&b_start).map_err(|e| e.to_string())?;
        let insp_a_id = started["inspection"]["id"].as_str().ok_or("missing insp id")?.to_string();
        let answers_payload: Vec<Value> = started["answers"].as_array().ok_or("missing answers")?.iter().map(|a| {
            json!({ "item_id": a["item_id"], "state": "pass" })
        }).collect();
        if started["inspection"]["version"].as_i64() != Some(1) {
            return Err(format!("Versión inicial debió ser 1: {}", b_start));
        }

        let build_save_multipart = |payload_val: &Value| -> (String, Vec<u8>) {
            let boundary = format!("----OrdexaSaveChk{}", alpha_tag());
            let mut body = Vec::new();
            body.extend_from_slice(format!("--{}\r\nContent-Disposition: form-data; name=\"payload\"\r\n\r\n{}\r\n--{}--\r\n", boundary, payload_val, boundary).as_bytes());
            (format!("multipart/form-data; boundary={}", boundary), body)
        };

        // Sin expected_version -> 428
        let (ct_428, body_428) = build_save_multipart(&json!({ "answers": answers_payload, "conclude": true }));
        let (st_428, _, _) = http_req(addr, "POST", &format!("/api/checklists/inspections/{}/save", insp_a_id), Some(&tok_sup_a), &[("Content-Type", &ct_428)], Some(&body_428)).await;
        if st_428 != StatusCode::PRECONDITION_REQUIRED {
            return Err(format!("save sin expected_version debió dar 428, dio {}", st_428));
        }
        // Con expected_version = 1 -> 200 y version sube a 2
        let (ct_ok, body_ok) = build_save_multipart(&json!({ "answers": answers_payload, "conclude": true, "expected_version": 1 }));
        let (st_save_ok, _, b_save_ok) = http_req(addr, "POST", &format!("/api/checklists/inspections/{}/save", insp_a_id), Some(&tok_sup_a), &[("Content-Type", &ct_ok)], Some(&body_ok)).await;
        if st_save_ok != StatusCode::OK {
            return Err(format!("save con expected_version=1 falló: {} {}", st_save_ok, b_save_ok));
        }
        let saved_v: Value = serde_json::from_str(&b_save_ok).map_err(|e| e.to_string())?;
        if saved_v["inspection"]["version"].as_i64() != Some(2) {
            return Err(format!("save debió subir version a 2: {}", b_save_ok));
        }
        // Reintento stale con expected_version = 1 -> 409 CONFLICT
        let (st_409, _, _) = http_req(addr, "POST", &format!("/api/checklists/inspections/{}/save", insp_a_id), Some(&tok_sup_a), &[("Content-Type", &ct_ok)], Some(&body_ok)).await;
        if st_409 != StatusCode::CONFLICT {
            return Err(format!("save stale debió dar 409, dio {}", st_409));
        }

        // Request reopen & Review reopen optimistic locking
        let (st_req_stale, _, _) = http_req(
            addr, "POST", &format!("/api/checklists/inspections/{}/request-reopen", insp_a_id), Some(&tok_sup_a),
            &[("Content-Type", "application/json")], Some(json!({ "reason": "Foto adicional", "expected_version": 1 }).to_string().as_bytes()),
        ).await;
        if st_req_stale != StatusCode::CONFLICT {
            return Err(format!("request-reopen stale debió dar 409, dio {}", st_req_stale));
        }
        let (st_req_ok, _, b_req_ok) = http_req(
            addr, "POST", &format!("/api/checklists/inspections/{}/request-reopen", insp_a_id), Some(&tok_sup_a),
            &[("Content-Type", "application/json")], Some(json!({ "reason": "Foto adicional", "expected_version": 2 }).to_string().as_bytes()),
        ).await;
        if st_req_ok != StatusCode::OK {
            return Err(format!("request-reopen válido falló: {} {}", st_req_ok, b_req_ok));
        }
        let (st_rev_ok, _, b_rev_ok) = http_req(
            addr, "POST", &format!("/api/checklists/inspections/{}/review-reopen", insp_a_id), Some(&tok_ger),
            &[("Content-Type", "application/json")], Some(json!({ "decision": "APPROVE", "note": "Autorizado", "expected_version": 3 }).to_string().as_bytes()),
        ).await;
        if st_rev_ok != StatusCode::OK {
            return Err(format!("review-reopen válido falló: {} {}", st_rev_ok, b_rev_ok));
        }
        let rev_v: Value = serde_json::from_str(&b_rev_ok).map_err(|e| e.to_string())?;
        if rev_v["inspection"]["version"].as_i64() != Some(4) {
            return Err(format!("review-reopen debió subir version a 4: {}", b_rev_ok));
        }

        // Inmutabilidad 0068: ni superusuario ni jantrar_app pueden UPDATE/DELETE checklist_inspection_logs
        let insp_uuid = Uuid::parse_str(&insp_a_id).unwrap();
        assert!(
            sqlx::query("UPDATE checklist_inspection_logs SET title = 'X' WHERE inspection_id = $1")
                .bind(insp_uuid).execute(&admin_pool).await.is_err(),
            "Trigger 0068 debe bloquear UPDATE en checklist_inspection_logs"
        );
        assert!(
            sqlx::query("DELETE FROM checklist_inspection_logs WHERE inspection_id = $1")
                .bind(insp_uuid).execute(&admin_pool).await.is_err(),
            "Trigger 0068 debe bloquear DELETE directo en checklist_inspection_logs"
        );

        // Protección baja de técnico y base (API 409 + DB ON DELETE RESTRICT)
        let (st_del_tech, _, _) = http_req(addr, "DELETE", &format!("/api/technicians/{}", t_a), Some(&tok_ger), &[], None).await;
        if st_del_tech != StatusCode::CONFLICT {
            return Err(format!("delete_technician con checklist histórico debió dar 409, dio {}", st_del_tech));
        }
        assert!(
            sqlx::query("DELETE FROM technicians WHERE id = $1").bind(t_a).execute(&admin_pool).await.is_err(),
            "FK 0068 ON DELETE RESTRICT debe impedir borrar técnico con checklists en SQL directo"
        );
        let (st_del_base, _, _) = http_req(addr, "DELETE", &format!("/api/bases/{}", base_b), Some(&tok_ger), &[], None).await;
        if st_del_base != StatusCode::BAD_REQUEST && st_del_base != StatusCode::CONFLICT {
            return Err(format!("delete_base con checklist histórico debió bloquearse, dio {}", st_del_base));
        }

        // Delete inspección sin expected_version -> 428, stale -> 409, exacto -> 200 (cascada segura)
        let (st_del_428, _, _) = http_req(addr, "DELETE", &format!("/api/checklists/inspections/{}", insp_a_id), Some(&tok_ger), &[], None).await;
        if st_del_428 != StatusCode::PRECONDITION_REQUIRED {
            return Err(format!("delete_inspection sin expected_version debió dar 428, dio {}", st_del_428));
        }
        let (st_del_409, _, _) = http_req(addr, "DELETE", &format!("/api/checklists/inspections/{}?expected_version=2", insp_a_id), Some(&tok_ger), &[], None).await;
        if st_del_409 != StatusCode::CONFLICT {
            return Err(format!("delete_inspection stale debió dar 409, dio {}", st_del_409));
        }
        let (st_del_ok, _, b_del_ok) = http_req(addr, "DELETE", &format!("/api/checklists/inspections/{}?expected_version=4", insp_a_id), Some(&tok_ger), &[], None).await;
        if st_del_ok != StatusCode::OK {
            return Err(format!("delete_inspection con version=4 falló: {} {}", st_del_ok, b_del_ok));
        }

        // C) orders/logs.rs bloquea AUXILIAR incluso con scheduled_date = NULL
        let (st_aux_log, _, b_aux_log) = http_req(
            addr, "POST", &format!("/api/orders/{}/logs", wo_a_id), Some(&tok_ger),
            &[("Content-Type", "application/json")],
            Some(json!({ "scheduled_technician_id": aux_a, "notes": "Intento asignar auxiliar", "expected_version": 1 }).to_string().as_bytes()),
        ).await;
        if st_aux_log != StatusCode::BAD_REQUEST {
            return Err(format!("add_order_log con técnico AUXILIAR sin fecha debió dar 400, dio {}: {}", st_aux_log, b_aux_log));
        }

        // D) Matriz completa de las 3 modalidades de RBAC en Centro de Control de Órdenes
        // 1. Sin acceso
        for (method, path, body_opt) in [
            ("GET", "/api/orders".to_string(), None),
            ("GET", format!("/api/orders/{}/logs", wo_a_id), None),
            ("POST", format!("/api/orders/{}/logs", wo_a_id), Some(json!({ "notes": "X", "expected_version": 1 }).to_string())),
            ("POST", "/api/orders/batch-schedule".to_string(), Some(json!({ "order_ids": [wo_a_id], "scheduled_technician_id": t_a, "scheduled_date": "2026-12-27", "notes": "Test" }).to_string())),
            ("DELETE", format!("/api/orders/{}?expected_version=1", wo_a_id), None),
        ] {
            let (st, _, _) = http_req(
                addr, method, &path, Some(&tok_no_ord),
                &[("Content-Type", "application/json")],
                body_opt.as_ref().map(|s| s.as_bytes()),
            ).await;
            if st != StatusCode::FORBIDDEN {
                return Err(format!("Modalidad 'Sin acceso' {} {} debió dar 403, dio {}", method, path, st));
            }
        }

        // 2. Solo vista: lectura 200, toda mutación 403
        let (st_vo_list, _, _) = http_req(addr, "GET", "/api/orders", Some(&tok_view_ord), &[], None).await;
        let (st_vo_logs, _, _) = http_req(addr, "GET", &format!("/api/orders/{}/logs", wo_a_id), Some(&tok_view_ord), &[], None).await;
        if st_vo_list != StatusCode::OK || st_vo_logs != StatusCode::OK {
            return Err(format!("Modalidad 'Solo vista' debió poder leer órdenes y bitácoras: {} {}", st_vo_list, st_vo_logs));
        }
        for (method, path, body_str) in [
            ("POST", format!("/api/orders/{}/logs", wo_a_id), json!({ "notes": "Bitácora prohibida", "expected_version": 1 }).to_string()),
            ("PUT", format!("/api/orders/{}/priority", wo_a_id), json!({ "priority_level": 1, "expected_version": 1 }).to_string()),
            ("PUT", format!("/api/orders/{}/mct-status", wo_a_id), json!({ "mct_status_code": "PROGRAMADA", "expected_version": 1 }).to_string()),
            ("POST", "/api/orders/batch-schedule".to_string(), json!({ "order_ids": [wo_a_id], "scheduled_technician_id": t_a, "scheduled_date": "2026-12-27", "notes": "Test" }).to_string()),
            ("POST", "/api/orders/batch-unassign".to_string(), json!({ "order_ids": [wo_a_id] }).to_string()),
            ("DELETE", format!("/api/orders/{}?expected_version=1", wo_a_id), String::new()),
        ] {
            let (st, _, _) = http_req(
                addr, method, &path, Some(&tok_view_ord),
                &[("Content-Type", "application/json")],
                if body_str.is_empty() { None } else { Some(body_str.as_bytes()) },
            ).await;
            if st != StatusCode::FORBIDDEN {
                return Err(format!("Modalidad 'Solo vista' no debe mutar {} {} (403), dio {}", method, path, st));
            }
        }

        // 3. Ver y gestionar: muta órdenes 200, pero auditoría de garantías sigue requiriendo can_view_dashboard_warranties (403)
        let (st_mgr_log, _, b_mgr_log) = http_req(
            addr, "POST", &format!("/api/orders/{}/logs", wo_a_id), Some(&tok_mgr_ord),
            &[("Content-Type", "application/json")],
            Some(json!({ "notes": "Gestión permitida", "expected_version": 1 }).to_string().as_bytes()),
        ).await;
        if st_mgr_log != StatusCode::OK {
            return Err(format!("Modalidad 'Ver y gestionar' debió poder registrar gestión: {} {}", st_mgr_log, b_mgr_log));
        }
        let (st_mgr_war, _, _) = http_req(
            addr, "PUT", &format!("/api/orders/{}/warranty-audit", wo_a_id), Some(&tok_mgr_ord),
            &[("Content-Type", "application/json")],
            Some(json!({ "audit_status": "CONFIRMADA", "expected_version": 1 }).to_string().as_bytes()),
        ).await;
        if st_mgr_war != StatusCode::FORBIDDEN {
            return Err(format!("Auditoría de garantías sin can_view_dashboard_warranties debió dar 403, dio {}", st_mgr_war));
        }

        app_pool.close().await;
        admin_pool.close().await;
        Ok(())
    }
    .await;

    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", iso_db)).execute(&pool).await;
    role_guard.restore().await;
    if let Err(e) = res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn wave7_blk1_cross_permissions_warranties_and_order_logs() {
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::ERROR)
        .with_test_writer()
        .try_init();
    let pool = connect_test_pool().await;
    let role_guard = IsolatedPgRoleGuard::acquire(&pool, &["jantrar_app", "jantrar_migrator"]).await;
    let tag = alpha_tag();

    let is_super: bool = sqlx::query_scalar("SELECT rolsuper FROM pg_roles WHERE rolname = CURRENT_USER")
        .fetch_one(&pool)
        .await
        .unwrap_or(false);
    if !is_super {
        panic!("wave7_blk1 requiere superusuario en instancia aislada");
    }

    let base_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL o DATABASE_URL requerido");
    let iso_db = format!("ordexa_w7b1_{}", tag.to_lowercase());
    let mut admin_u = url::Url::parse(&base_url).expect("URL Postgres válida");
    admin_u.set_path(&format!("/{}", iso_db));
    sqlx::query(&format!("CREATE DATABASE \"{}\"", iso_db))
        .execute(&pool)
        .await
        .expect("crear BD aislada w7b1");

    let res: Result<(), String> = async {
        let admin_pool = create_pool(admin_u.as_str()).await.map_err(|e| e.to_string())?;
        run_migrations(&admin_pool).await.map_err(|e| e.to_string())?;
        sqlx::raw_sql(include_str!("../scripts/harden_pg_roles_and_audit.sql"))
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;

        let app_pw = format!("W7B1App!{}", tag);
        sqlx::raw_sql(&format!("ALTER ROLE jantrar_app WITH PASSWORD '{}';", app_pw))
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;

        let base_a: Uuid = sqlx::query_scalar("INSERT INTO bases (code, name, is_active) VALUES ('W7A', 'Base W7 A', TRUE) RETURNING id")
            .fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let base_b: Uuid = sqlx::query_scalar("INSERT INTO bases (code, name, is_active) VALUES ('W7B', 'Base W7 B', TRUE) RETURNING id")
            .fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let sys_a_code = format!("SYSA_{}", tag);
        let sys_b_code = format!("SYSB_{}", tag);
        let sys_a: Uuid = sqlx::query_scalar("INSERT INTO external_systems (code, name, is_default, is_active) VALUES ($1, 'Sys W7 A', TRUE, TRUE) RETURNING id")
            .bind(&sys_a_code).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let _sys_b: Uuid = sqlx::query_scalar("INSERT INTO external_systems (code, name, is_default, is_active) VALUES ($1, 'Sys W7 B', FALSE, TRUE) RETURNING id")
            .bind(&sys_b_code).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;

        let tech_a: Uuid = sqlx::query_scalar("INSERT INTO technicians (code, full_name, base_id, is_active, crew_role) VALUES ('W7T1', 'TECNICO W7 A', $1, TRUE, 'LIDER') RETURNING id")
            .bind(base_a).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;

        let wo_a_id: Uuid = sqlx::query_scalar(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, scheduled_technician_id, order_type, source_system, resolved_tab, priority_level, jireh_sucursal) VALUES ('W7ORD1', '000000701', 'Cliente W7 A', $1, $2, 'GARANTIA', $3, 'ABIERTA', 2, 'Base W7 A') RETURNING id",
        )
        .bind(base_a).bind(tech_a).bind(&sys_a_code).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;

        let wo_b_id: Uuid = sqlx::query_scalar(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, order_type, source_system, resolved_tab, priority_level, jireh_sucursal) VALUES ('W7ORD2', '000000702', 'Cliente W7 B', $1, 'GARANTIA', $2, 'ABIERTA', 2, 'Base W7 B') RETURNING id",
        )
        .bind(base_b).bind(&sys_b_code).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;

        let secret_note = "NOTA_CONFIDENCIAL_BITACORA_INTERNA_701";
        let secret_title = "Nota privada supervisor JUAN";
        sqlx::query("INSERT INTO work_order_logs (work_order_id, action_type, title, notes) VALUES ($1, 'GESTION_MCT', $2, $3)")
            .bind(wo_a_id).bind(secret_title).bind(secret_note)
            .execute(&admin_pool).await.map_err(|e| e.to_string())?;

        // 4 perfiles en Base A + Sys A cubriendo la matriz completa
        let mk_user = |code: String, uname: String, perms: Value| {
            let admin_pool = admin_pool.clone();
            async move {
                let rid: Uuid = sqlx::query_scalar(
                    "INSERT INTO roles (code, name, hierarchy_rank, permissions) VALUES ($1, $1, 60, $2) RETURNING id",
                )
                .bind(&code).bind(perms).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
                let uid: Uuid = sqlx::query_scalar(
                    "INSERT INTO users (username, full_name, password_hash, role_id, base_id, all_bases, all_systems, is_active, must_change_password) VALUES ($1, $1, $2, $3, $4, FALSE, FALSE, TRUE, FALSE) RETURNING id",
                )
                .bind(&uname).bind(hash_password("W7Test!9").map_err(|e| e.to_string())?).bind(rid).bind(base_a)
                .fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
                sqlx::query("INSERT INTO user_systems (user_id, system_id) VALUES ($1, $2)")
                    .bind(uid).bind(sys_a).execute(&admin_pool).await.map_err(|e| e.to_string())?;
                Ok::<Uuid, String>(uid)
            }
        };

        // 1. Sin acceso a Órdenes, CON todos los demás módulos (Dashboard+Garantías gestionable, Seguimiento, Mapa, Visibilidad, Logs)
        let u_no_orders = mk_user(
            format!("W7NO_{}", tag),
            format!("WSEVENNO{}", tag),
            json!({
                "can_view_orders": false,
                "can_manage_orders": false,
                "can_view_dashboard": true,
                "can_view_dashboard_recurrence": true,
                "can_view_dashboard_warranties": true,
                "can_manage_dashboard_warranties": true,
                "can_view_technicians_monitor": true,
                "can_view_field_visibility": true,
                "can_view_coverage_map": true,
                "can_view_activity_logs": true
            }),
        ).await?;

        // 2. Solo vista en Órdenes + permiso de gestionar garantías
        let u_view_orders = mk_user(
            format!("W7VW_{}", tag),
            format!("WSEVENVW{}", tag),
            json!({
                "can_view_orders": true,
                "can_manage_orders": false,
                "can_view_dashboard": true,
                "can_view_dashboard_recurrence": true,
                "can_view_dashboard_warranties": true,
                "can_manage_dashboard_warranties": true
            }),
        ).await?;

        // 3. Ver y gestionar Órdenes + solo consulta de garantías
        let u_mgr_ro_warr = mk_user(
            format!("W7MR_{}", tag),
            format!("WSEVENMR{}", tag),
            json!({
                "can_view_orders": true,
                "can_manage_orders": true,
                "can_view_dashboard": true,
                "can_view_dashboard_recurrence": true,
                "can_view_dashboard_warranties": true,
                "can_manage_dashboard_warranties": false
            }),
        ).await?;

        // 4. Ver y gestionar Órdenes + gestión de garantías
        let u_mgr_full = mk_user(
            format!("W7MF_{}", tag),
            format!("WSEVENMF{}", tag),
            json!({
                "can_view_orders": true,
                "can_manage_orders": true,
                "can_view_dashboard": true,
                "can_view_dashboard_recurrence": true,
                "can_view_dashboard_warranties": true,
                "can_manage_dashboard_warranties": true
            }),
        ).await?;

        let mut app_u = admin_u.clone();
        app_u.set_username("jantrar_app").map_err(|_| "user".to_string())?;
        app_u.set_password(Some(&app_pw)).map_err(|_| "pw".to_string())?;
        let app_pool = create_pool(app_u.as_str()).await.map_err(|e| e.to_string())?;
        let mut cfg = Config::from_env();
        cfg.cors_allowed_origins = vec!["http://localhost:5173".to_string()];
        let addr = spawn_test_server(app_pool.clone(), cfg).await;

        let (t_no, _) = create_user_session(&app_pool, u_no_orders, None).await.map_err(|e| e.to_string())?;
        let (t_vw, _) = create_user_session(&app_pool, u_view_orders, None).await.map_err(|e| e.to_string())?;
        let (t_mr, _) = create_user_session(&app_pool, u_mgr_ro_warr, None).await.map_err(|e| e.to_string())?;
        let (t_mf, _) = create_user_session(&app_pool, u_mgr_full, None).await.map_err(|e| e.to_string())?;

        // A) Garantías: lectura 200 en los 4 perfiles; modificación 403 en Sin acceso / Solo vista / Solo consulta garantías; 200 solo en Ver y gestionar + can_manage_dashboard_warranties
        for (lbl, tok) in [("Sin acceso", &t_no), ("Solo vista", &t_vw), ("Mgr + warr solo consulta", &t_mr)] {
            let (st_read, _, _) = http_req(addr, "GET", "/api/dashboard/customer-recurrence?limit=10", Some(tok), &[], None).await;
            if st_read != StatusCode::OK {
                return Err(format!("Lectura indicadores garantías falló para '{}': {}", lbl, st_read));
            }
            let (st_mut, _, b_mut) = http_req(
                addr, "PUT", &format!("/api/orders/{}/warranty-audit", wo_a_id), Some(tok),
                &[("Content-Type", "application/json")],
                Some(json!({ "audit_status": "CONFIRMADA", "expected_version": 1 }).to_string().as_bytes()),
            ).await;
            if st_mut != StatusCode::FORBIDDEN {
                return Err(format!("Mutación garantías debió ser 403 para '{}', dio {}: {}", lbl, st_mut, b_mut));
            }
        }
        let (st_mf_cross, _, _) = http_req(
            addr, "PUT", &format!("/api/orders/{}/warranty-audit", wo_b_id), Some(&t_mf),
            &[("Content-Type", "application/json")],
            Some(json!({ "audit_status": "CONFIRMADA", "expected_version": 1 }).to_string().as_bytes()),
        ).await;
        if st_mf_cross != StatusCode::FORBIDDEN {
            return Err(format!("Garantía cross-base/sistema debió dar 403, dio {}", st_mf_cross));
        }
        let (st_mf_ok, _, b_mf_ok) = http_req(
            addr, "PUT", &format!("/api/orders/{}/warranty-audit", wo_a_id), Some(&t_mf),
            &[("Content-Type", "application/json")],
            Some(json!({ "audit_status": "CONFIRMADA", "expected_version": 1 }).to_string().as_bytes()),
        ).await;
        if st_mf_ok != StatusCode::OK {
            return Err(format!("Garantía con Ver y gestionar + can_manage_dashboard_warranties falló: {} {}", st_mf_ok, b_mf_ok));
        }

        // B) Bitácoras: Sin acceso con todos los demás módulos activos -> 403 en /logs, 200 limitado en /summary y sin fugas en módulos vinculados
        let (st_no_logs, _, _) = http_req(addr, "GET", &format!("/api/orders/{}/logs", wo_a_id), Some(&t_no), &[], None).await;
        if st_no_logs != StatusCode::FORBIDDEN {
            return Err(format!("GET /logs sin can_view_orders debió dar 403, dio {}", st_no_logs));
        }
        let (st_no_sum, _, b_no_sum) = http_req(addr, "GET", &format!("/api/orders/{}/summary", wo_a_id), Some(&t_no), &[], None).await;
        if st_no_sum != StatusCode::OK {
            return Err(format!("GET /summary autorizado falló: {} {}", st_no_sum, b_no_sum));
        }
        if b_no_sum.contains(secret_note) || b_no_sum.contains(secret_title) {
            return Err(format!("GET /summary filtró notas o título interno de bitácora: {}", b_no_sum));
        }
        let sum_v: Value = serde_json::from_str(&b_no_sum).map_err(|e| e.to_string())?;
        if sum_v["total_events"].as_i64() != Some(2) || sum_v["last_action_label"].as_str().is_none() {
            return Err(format!("GET /summary payload inesperado: {}", b_no_sum));
        }
        let (st_no_sum_cross, _, _) = http_req(addr, "GET", &format!("/api/orders/{}/summary", wo_b_id), Some(&t_no), &[], None).await;
        if st_no_sum_cross != StatusCode::FORBIDDEN {
            return Err(format!("GET /summary cross-base/sistema debió dar 403, dio {}", st_no_sum_cross));
        }

        for mod_ep in [
            "/api/dashboard/customer-recurrence?limit=10".to_string(),
            "/api/map/overview".to_string(),
            format!("/api/technicians/{}/orders", tech_a),
            "/api/orders/field-visibility".to_string(),
        ] {
            let (st_mod, _, b_mod) = http_req(addr, "GET", &mod_ep, Some(&t_no), &[], None).await;
            if st_mod != StatusCode::OK {
                return Err(format!("Endpoint módulo {} falló para u_no_orders: {} {}", mod_ep, st_mod, b_mod));
            }
            if b_mod.contains(secret_note) || b_mod.contains(secret_title) {
                return Err(format!("Módulo {} filtró historial interno de bitácora: {}", mod_ep, b_mod));
            }
        }

        // Solo vista y Ver y gestionar sí leen /logs en su base/sistema (200), bloqueando otra base/sistema (403)
        for tok in [&t_vw, &t_mf] {
            let (st_ok, _, _) = http_req(addr, "GET", &format!("/api/orders/{}/logs", wo_a_id), Some(tok), &[], None).await;
            if st_ok != StatusCode::OK {
                return Err(format!("GET /logs con can_view_orders falló: {}", st_ok));
            }
            let (st_cr, _, _) = http_req(addr, "GET", &format!("/api/orders/{}/logs", wo_b_id), Some(tok), &[], None).await;
            if st_cr != StatusCode::FORBIDDEN {
                return Err(format!("GET /logs cross-base debió dar 403, dio {}", st_cr));
            }
        }

        app_pool.close().await;
        admin_pool.close().await;
        Ok(())
    }
    .await;

    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", iso_db)).execute(&pool).await;
    role_guard.restore().await;
    if let Err(e) = res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn wave7_blk2_migration_0068_from_v67_and_cascade_guards() {
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::ERROR)
        .with_test_writer()
        .try_init();
    let pool = connect_test_pool().await;
    let role_guard = IsolatedPgRoleGuard::acquire(&pool, &["jantrar_app", "jantrar_migrator"]).await;
    let tag = alpha_tag();

    let is_super: bool = sqlx::query_scalar("SELECT rolsuper FROM pg_roles WHERE rolname = CURRENT_USER")
        .fetch_one(&pool)
        .await
        .unwrap_or(false);
    if !is_super {
        panic!("wave7_blk2 requiere superusuario en instancia aislada");
    }

    let base_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL o DATABASE_URL requerido");

    let v67_db = format!("ordexa_w7b2_v67_{}", tag.to_lowercase());
    let dst_db = format!("ordexa_w7b2_dst_{}", tag.to_lowercase());
    let mut v67_u = url::Url::parse(&base_url).expect("URL Postgres válida");
    v67_u.set_path(&format!("/{}", v67_db));
    let mut dst_u = url::Url::parse(&base_url).expect("URL Postgres válida");
    dst_u.set_path(&format!("/{}", dst_db));

    sqlx::query(&format!("CREATE DATABASE \"{}\"", v67_db)).execute(&pool).await.expect("crear BD v67");
    sqlx::query(&format!("CREATE DATABASE \"{}\"", dst_db)).execute(&pool).await.expect("crear BD dst");

    let res: Result<(), String> = async {
        let v67_admin = create_pool(v67_u.as_str()).await.map_err(|e| e.to_string())?;
        let dst_admin = create_pool(dst_u.as_str()).await.map_err(|e| e.to_string())?;

        // 1. Subir primera BD únicamente hasta v67 (previo a 0068)
        crate::db::run_migrations_up_to(&v67_admin, 67).await.map_err(|e| format!("run_migrations_up_to(67): {}", e))?;
        let max_before: i64 = sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations WHERE success = TRUE")
            .fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;
        if max_before != 67 {
            return Err(format!("Se esperaba esquema v67 antes de 0068, fue v{}", max_before));
        }

        // Poblar BD v67 con datos representativos (bases, técnicos, órdenes, tipos, plantillas, inspecciones FINALIZADA / REABIERTA / EN_CURSO, respuestas, fotos y bitácoras)
        let base_a: Uuid = sqlx::query_scalar("INSERT INTO bases (code, name, is_active) VALUES ('W7B2A', 'Base V67 A', TRUE) RETURNING id")
            .fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;
        let base_b: Uuid = sqlx::query_scalar("INSERT INTO bases (code, name, is_active) VALUES ('W7B2B', 'Base V67 B', TRUE) RETURNING id")
            .fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;
        let sys_code = format!("SYS67_{}", tag);
        sqlx::query("INSERT INTO external_systems (code, name, is_default, is_active) VALUES ($1, 'Sys V67', TRUE, TRUE)")
            .bind(&sys_code).execute(&v67_admin).await.map_err(|e| e.to_string())?;

        let tech_leader: Uuid = sqlx::query_scalar("INSERT INTO technicians (code, full_name, base_id, is_active, crew_role) VALUES ('T67L', 'LIDER V67', $1, TRUE, 'LIDER') RETURNING id")
            .bind(base_a).fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;
        let tech_aux: Uuid = sqlx::query_scalar("INSERT INTO technicians (code, full_name, base_id, is_active, crew_role) VALUES ('T67A', 'AUX V67', $1, TRUE, 'AUXILIAR') RETURNING id")
            .bind(base_a).fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;

        let ger_role_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;
        let sup_role_a: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, hierarchy_rank, permissions) VALUES ('SUP67A', 'Sup V67 Base A', 50, $1) RETURNING id",
        )
        .bind(json!({ "can_view_checklists": true, "can_apply_checklists": true, "can_manage_checklist_templates": false }))
        .fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;
        let tpl_mgr_role_b: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, hierarchy_rank, permissions) VALUES ('TPL67B', 'Mgr Tpl Base B', 80, $1) RETURNING id",
        )
        .bind(json!({ "can_view_checklists": true, "can_apply_checklists": true, "can_manage_checklist_templates": true }))
        .fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;

        let ger_pw = "W7B2Ger#2026";
        let ger_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('WSEVENBGER', 'Gerente V67', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        ).bind(hash_password(ger_pw).map_err(|e| e.to_string())?).bind(ger_role_id).fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;
        let sup_a_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, base_id, all_bases, all_systems, is_active, must_change_password) VALUES ('WSEVENBSUP', 'Sup V67 A', $1, $2, $3, FALSE, FALSE, TRUE, FALSE) RETURNING id",
        ).bind(hash_password("W7B2Sup#2026").map_err(|e| e.to_string())?).bind(sup_role_a).bind(base_a).fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;
        let mgr_b_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, base_id, all_bases, all_systems, is_active, must_change_password) VALUES ('WSEVENBMGRB', 'Mgr V67 B', $1, $2, $3, FALSE, FALSE, TRUE, FALSE) RETURNING id",
        ).bind(hash_password("W7B2Mgr#2026").map_err(|e| e.to_string())?).bind(tpl_mgr_role_b).bind(base_b).fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, scheduled_technician_id, order_type, source_system, resolved_tab, priority_level) VALUES ('V67OT1', '000000671', 'Cliente V67', $1, $2, 'INSTALACION', $3, 'ABIERTA', 2)")
            .bind(base_a).bind(tech_leader).bind(&sys_code).execute(&v67_admin).await.map_err(|e| e.to_string())?;

        let audit_type_id: Uuid = sqlx::query_scalar("INSERT INTO checklist_audit_types (code, name, color) VALUES ('AT67', 'Auditoría V67', '#0EA5E9') RETURNING id")
            .fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;
        let tpl_id: Uuid = sqlx::query_scalar(
            "INSERT INTO checklist_templates (code, name, category_tag, pass_score_pct, max_photos, allow_na, is_active, audit_type_id, track_quantities, allow_assistants) VALUES ('TPL_V67', 'Plantilla V67 Base 100', 'EPP', 85, 10, TRUE, TRUE, $1, TRUE, TRUE) RETURNING id",
        ).bind(audit_type_id).fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;
        let cat_id: Uuid = sqlx::query_scalar("INSERT INTO checklist_categories (template_id, name, sort_order) VALUES ($1, 'Seguridad V67', 10) RETURNING id")
            .bind(tpl_id).fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;
        let item_id: Uuid = sqlx::query_scalar("INSERT INTO checklist_items (template_id, category_id, label, points, is_critical, require_photo, is_active, sort_order, expected_quantity) VALUES ($1, $2, 'Arnés Dieléctrico', 100, TRUE, TRUE, TRUE, 10, 1) RETURNING id")
            .bind(tpl_id).bind(cat_id).fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;

        // Inspecciones bajo esquema v67 (SIN columna version)
        let insp_final_id: Uuid = sqlx::query_scalar(
            "INSERT INTO checklist_inspections (template_id, template_name_snapshot, template_category_tag, pass_score_snapshot, technician_id, technician_name_snapshot, base_id, base_name_snapshot, inspector_user_id, inspector_name_snapshot, inspection_date, vehicle_plate, earned_points, max_points, score_pct, result_status, workflow_status, concluded_at) VALUES ($1, 'Plantilla V67 Base 100', 'EPP', 85, $2, 'LIDER V67', $3, 'Base V67 A', $4, 'Sup V67 A', CURRENT_DATE - 2, 'HN-V67-FIN', 100, 100, 100, 'APROBADO', 'FINALIZADA', NOW() - INTERVAL '2 days') RETURNING id",
        ).bind(tpl_id).bind(tech_leader).bind(base_a).bind(sup_a_id).fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;
        let insp_reopen_id: Uuid = sqlx::query_scalar(
            "INSERT INTO checklist_inspections (template_id, template_name_snapshot, template_category_tag, pass_score_snapshot, technician_id, technician_name_snapshot, base_id, base_name_snapshot, inspector_user_id, inspector_name_snapshot, inspection_date, vehicle_plate, earned_points, max_points, score_pct, result_status, workflow_status) VALUES ($1, 'Plantilla V67 Base 100', 'EPP', 85, $2, 'LIDER V67', $3, 'Base V67 A', $4, 'Sup V67 A', CURRENT_DATE - 1, 'HN-V67-REO', 80, 100, 80, 'APROBADO_OBS', 'REABIERTA') RETURNING id",
        ).bind(tpl_id).bind(tech_leader).bind(base_a).bind(sup_a_id).fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;
        let insp_draft_id: Uuid = sqlx::query_scalar(
            "INSERT INTO checklist_inspections (template_id, template_name_snapshot, template_category_tag, pass_score_snapshot, technician_id, technician_name_snapshot, base_id, base_name_snapshot, inspector_user_id, inspector_name_snapshot, inspection_date, vehicle_plate, earned_points, max_points, score_pct, result_status, workflow_status) VALUES ($1, 'Plantilla V67 Base 100', 'EPP', 85, $2, 'LIDER V67', $3, 'Base V67 A', $4, 'Sup V67 A', CURRENT_DATE, 'HN-V67-DRF', 100, 100, 100, 'APROBADO', 'EN_CURSO') RETURNING id",
        ).bind(tpl_id).bind(tech_leader).bind(base_a).bind(sup_a_id).fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;

        for (iid, st, pts) in [(insp_final_id, "pass", 100.0_f64), (insp_reopen_id, "minor", 80.0_f64), (insp_draft_id, "pass", 100.0_f64)] {
            sqlx::query("INSERT INTO checklist_inspection_answers (inspection_id, category_name, item_id, item_label, points_possible, points_earned, is_critical, require_photo, state, expected_quantity, actual_quantity, sort_order) VALUES ($1, 'Seguridad V67', $2, 'Arnés Dieléctrico', 100, $3, TRUE, TRUE, $4, 1, 1, 10)")
                .bind(iid).bind(item_id).bind(pts).bind(st).execute(&v67_admin).await.map_err(|e| e.to_string())?;
            sqlx::query("INSERT INTO checklist_inspection_assistants (inspection_id, technician_id, technician_name_snapshot, crew_role_snapshot) VALUES ($1, $2, 'AUX V67', 'AUXILIAR')")
                .bind(iid).bind(tech_aux).execute(&v67_admin).await.map_err(|e| e.to_string())?;
        }

        let png_bytes = include_bytes!("../assets/ordexa-icon-192.png");
        let png_sha = crate::services::state_backup::sha256_hex(png_bytes);
        sqlx::query("INSERT INTO checklist_attachments (inspection_id, item_id, caption, mime_type, width_px, height_px, file_size_bytes, sha256_hex, image_data) VALUES ($1, $2, 'Foto Arnés V67', 'image/png', 192, 192, $3, $4, $5)")
            .bind(insp_final_id).bind(item_id).bind(png_bytes.len() as i32).bind(&png_sha).bind(&png_bytes[..]).execute(&v67_admin).await.map_err(|e| e.to_string())?;

        for (iid, act, title) in [
            (insp_final_id, "AUDITORIA_INICIADA", "Iniciada v67"),
            (insp_final_id, "AUDITORIA_CONCLUIDA", "Concluida v67"),
            (insp_reopen_id, "AUDITORIA_REABIERTA", "Reabierta v67"),
            (insp_draft_id, "AUDITORIA_INICIADA", "Borrador v67"),
        ] {
            sqlx::query("INSERT INTO checklist_inspection_logs (inspection_id, actor_user_id, actor_name, action_type, title, details) VALUES ($1, $2, 'Sup V67 A', $3, $4, 'Dato histórico v67')")
                .bind(iid).bind(sup_a_id).bind(act).bind(title).execute(&v67_admin).await.map_err(|e| e.to_string())?;
        }

        let counts_before: (i64, i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM checklist_templates), (SELECT COUNT(*) FROM checklist_inspections), (SELECT COUNT(*) FROM checklist_inspection_answers), (SELECT COUNT(*) FROM checklist_inspection_assistants), (SELECT COUNT(*) FROM checklist_attachments WHERE sha256_hex = $1), (SELECT COUNT(*) FROM checklist_inspection_logs)",
        ).bind(&png_sha).fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;

        // 2. Ejecutar migración 0068 sobre la BD v67 ya poblada y aplicar endurecimiento de roles PG
        run_migrations(&v67_admin).await.map_err(|e| format!("aplicar 0068+ sobre v67 falló: {}", e))?;
        let max_after: i64 = sqlx::query_scalar("SELECT MAX(version) FROM _sqlx_migrations WHERE success = TRUE")
            .fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;
        let has_v68: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM _sqlx_migrations WHERE version = 68 AND success = TRUE)")
            .fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;
        if max_after < 68 || !has_v68 {
            return Err(format!("Se esperaba esquema >= v68 con migración 0068 aplicada, fue v{} (has_v68={})", max_after, has_v68));
        }

        let harden_sql = include_str!("../scripts/harden_pg_roles_and_audit.sql");
        sqlx::raw_sql(harden_sql).execute(&v67_admin).await.map_err(|e| e.to_string())?;
        run_migrations(&dst_admin).await.map_err(|e| e.to_string())?;
        sqlx::raw_sql(harden_sql).execute(&dst_admin).await.map_err(|e| e.to_string())?;

        let app_pw = format!("W7B2App!{}", tag);
        sqlx::raw_sql(&format!("ALTER ROLE jantrar_app WITH PASSWORD '{}';", app_pw)).execute(&v67_admin).await.map_err(|e| e.to_string())?;

        // 3. Verificar conservación del 100% de registros tras 0068
        let preserved: (i64, i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM checklist_templates), (SELECT COUNT(*) FROM checklist_inspections WHERE version = 1), (SELECT COUNT(*) FROM checklist_inspection_answers), (SELECT COUNT(*) FROM checklist_inspection_assistants), (SELECT COUNT(*) FROM checklist_attachments WHERE sha256_hex = $1), (SELECT COUNT(*) FROM checklist_inspection_logs)",
        ).bind(&png_sha).fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;
        if preserved != counts_before || preserved.1 != 3 || preserved.4 != 1 || preserved.5 != 4 {
            return Err(format!("Conservación de datos tras 0068 incompleta: before={:?} after={:?}", counts_before, preserved));
        }

        // Verificar que la excepción en 0068 impide DELETE directo y UPDATE directo sobre logs mientras exista la inspección (SQLSTATE 42501)
        let del_log_err = sqlx::query("DELETE FROM checklist_inspection_logs WHERE inspection_id = $1")
            .bind(insp_final_id).execute(&v67_admin).await.err().ok_or("Trigger 0068 debió impedir DELETE directo de log finalizado")?;
        if !matches!(&del_log_err, sqlx::Error::Database(db) if db.code().as_deref() == Some("42501")) {
            return Err(format!("DELETE log directo debió emitir SQLSTATE 42501, dio: {}", del_log_err));
        }
        let del_tech_err = sqlx::query("DELETE FROM technicians WHERE id = $1")
            .bind(tech_leader).execute(&v67_admin).await.err().ok_or("0068 RESTRICT debió impedir borrar técnico con inspección finalizada")?;
        if !matches!(&del_tech_err, sqlx::Error::Database(db) if db.code().as_deref() == Some("23503")) {
            return Err(format!("DELETE technician debió emitir SQLSTATE 23503, dio: {}", del_tech_err));
        }

        // 4. Servidor bajo jantrar_app: comprobar que nadie sin autorización puede eliminar historial de inspecciones FINALIZADA / REABIERTA vía API (activando cascada)
        let mut v67_app_u = v67_u.clone();
        v67_app_u.set_username("jantrar_app").map_err(|_| "u".to_string())?;
        v67_app_u.set_password(Some(&app_pw)).map_err(|_| "pw".to_string())?;
        let v67_app_pool = create_pool(v67_app_u.as_str()).await.map_err(|e| e.to_string())?;

        let mut dst_app_u = dst_u.clone();
        dst_app_u.set_username("jantrar_app").map_err(|_| "u".to_string())?;
        dst_app_u.set_password(Some(&app_pw)).map_err(|_| "pw".to_string())?;
        let dst_app_pool = create_pool(dst_app_u.as_str()).await.map_err(|e| e.to_string())?;

        let mut cfg = Config::from_env();
        cfg.cors_allowed_origins = vec!["http://localhost:5173".to_string()];
        let v67_addr = spawn_test_server(v67_app_pool.clone(), cfg.clone()).await;
        let dst_addr = spawn_test_server(dst_app_pool.clone(), cfg).await;

        let (tok_ger, _) = create_user_session(&v67_app_pool, ger_id, None).await.map_err(|e| e.to_string())?;
        let (tok_sup_a, _) = create_user_session(&v67_app_pool, sup_a_id, None).await.map_err(|e| e.to_string())?;
        let (tok_mgr_b, _) = create_user_session(&v67_app_pool, mgr_b_id, None).await.map_err(|e| e.to_string())?;

        for (desc, tok, iid) in [
            ("Supervisor en FINALIZADA", &tok_sup_a, insp_final_id),
            ("Supervisor en REABIERTA", &tok_sup_a, insp_reopen_id),
            ("Otro alcance Base B en FINALIZADA", &tok_mgr_b, insp_final_id),
        ] {
            let (st, _, body) = http_req(v67_addr, "DELETE", &format!("/api/checklists/inspections/{}?expected_version=1", iid), Some(tok), &[], None).await;
            if st != StatusCode::FORBIDDEN {
                return Err(format!("'{}' no debió poder eliminar inspección (cascada), dio {}: {}", desc, st, body));
            }
        }
        let logs_final_after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM checklist_inspection_logs WHERE inspection_id = $1")
            .bind(insp_final_id).fetch_one(&v67_admin).await.map_err(|e| e.to_string())?;
        if logs_final_after != 2 {
            return Err(format!("Logs de inspección finalizada mutaron tras rechazo: {}", logs_final_after));
        }

        let (st_draft_ok, _, _) = http_req(v67_addr, "DELETE", &format!("/api/checklists/inspections/{}?expected_version=1", insp_draft_id), Some(&tok_sup_a), &[], None).await;
        if st_draft_ok != StatusCode::OK {
            return Err(format!("Supervisor debió poder cancelar su propio borrador EN_CURSO: {}", st_draft_ok));
        }

        // 5. Exportar v2 desde BD v67 migrada a v68 y validar restauraciones en BD destino (conjunta, selectiva e interrumpida/atómica)
        let http_cli = reqwest::Client::new();
        let csrf_src = derive_csrf_token(&tok_ger);
        let exp_resp = http_cli.post(format!("http://{}/api/settings/backup/export", v67_addr))
            .header("Cookie", format!("{}={}; {}={}", SESSION_COOKIE_NAME, tok_ger, CSRF_COOKIE_NAME, csrf_src))
            .header("X-CSRF-Token", csrf_src)
            .json(&json!({ "include_users": true, "include_orders": true, "include_checklists": true, "confirm_password": ger_pw }))
            .send().await.map_err(|e| e.to_string())?;
        if exp_resp.status() != StatusCode::OK {
            return Err(format!("Export v2 desde BD migrada falló: {}", exp_resp.status()));
        }
        let v2_zip = exp_resp.bytes().await.map_err(|e| e.to_string())?.to_vec();

        let dst_ger_role_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&dst_admin).await.map_err(|e| e.to_string())?;
        let dst_ger_pw = "W7B2DstGer#2026";
        let dst_ger_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('WSEVENDGER', 'Gerente Dst', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        ).bind(hash_password(dst_ger_pw).map_err(|e| e.to_string())?).bind(dst_ger_role_id).fetch_one(&dst_admin).await.map_err(|e| e.to_string())?;
        let (tok_dst_ger, _) = create_user_session(&dst_app_pool, dst_ger_id, None).await.map_err(|e| e.to_string())?;

        // Restauración conjunta inicial
        let (ct_all, body_all) = build_multipart_backup(&v2_zip, &[
            ("restore_config", "true"),
            ("restore_users", "true"),
            ("restore_orders", "true"),
            ("restore_checklists", "true"),
            ("replace_existing_orders", "true"),
            ("replace_existing_checklists", "true"),
            ("confirm_password", dst_ger_pw),
        ]);
        let (st_all, _, txt_all) = http_req(dst_addr, "POST", "/api/settings/backup/restore", Some(&tok_dst_ger), &[("Content-Type", &ct_all)], Some(&body_all)).await;
        if st_all != StatusCode::OK {
            return Err(format!("Restauración conjunta falló: {} {}", st_all, txt_all));
        }

        // Insertar OT extra en destino y probar restauración SELECTIVA solo Checklists (restore_orders=false) -> conserva W7B2_KEEP
        sqlx::query("INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, order_type, source_system, resolved_tab) SELECT 'W7B2_KEEP', '999999', 'Preservar Keep', id, 'INSTALACION', $1, 'ABIERTA' FROM bases WHERE code = 'W7B2A'")
            .bind(&sys_code).execute(&dst_admin).await.map_err(|e| e.to_string())?;
        let (ct_chk_only, body_chk_only) = build_multipart_backup(&v2_zip, &[
            ("restore_config", "false"),
            ("restore_users", "false"),
            ("restore_orders", "false"),
            ("restore_checklists", "true"),
            ("replace_existing_checklists", "true"),
            ("confirm_password", dst_ger_pw),
        ]);
        let (st_chk_only, _, txt_chk_only) = http_req(dst_addr, "POST", "/api/settings/backup/restore", Some(&tok_dst_ger), &[("Content-Type", &ct_chk_only)], Some(&body_chk_only)).await;
        if st_chk_only != StatusCode::OK {
            return Err(format!("Restauración selectiva checklists falló: {} {}", st_chk_only, txt_chk_only));
        }
        let keep_exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM work_orders WHERE customer_code = 'W7B2_KEEP'")
            .fetch_one(&dst_admin).await.map_err(|e| e.to_string())?;
        if keep_exists != 1 {
            return Err("Restauración selectiva de checklists eliminó orden existente en destino".to_string());
        }

        // Simular restauración INTERRUMPIDA a mitad de transacción (después de clear_operational_tables_tx y clear_checklists_tx):
        let mut interrupted_zip = Vec::new();
        {
            let mut zr = zip::ZipArchive::new(Cursor::new(&v2_zip)).map_err(|e| e.to_string())?;
            let mut manifest_v: Value = serde_json::from_reader(zr.by_name("manifest.json").map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            let mut state_v: Value = serde_json::from_reader(zr.by_name("state.json").map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            let first_wo = state_v["work_orders"][0].clone();
            let mut dup_wo = first_wo.clone();
            dup_wo["id"] = Value::String(Uuid::new_v4().to_string());
            dup_wo["internal_number"] = json!(9999999);
            state_v["work_orders"].as_array_mut().ok_or("work_orders debe ser array")?.push(dup_wo);
            let new_state_bytes = serde_json::to_vec(&state_v).map_err(|e| e.to_string())?;
            manifest_v["payload_sha256"] = Value::String(crate::services::state_backup::sha256_hex(&new_state_bytes));
            let mut c = manifest_v["counts"]["work_orders"].as_u64().unwrap_or(0);
            c += 1;
            manifest_v["counts"]["work_orders"] = json!(c);

            let mut zw = zip::ZipWriter::new(Cursor::new(&mut interrupted_zip));
            let opts = zip::write::SimpleFileOptions::default();
            for i in 0..zr.len() {
                let mut f = zr.by_index(i).map_err(|e| e.to_string())?;
                let fname = f.name().map_err(|e| e.to_string())?.to_string();
                let mut data = Vec::new();
                std::io::Read::read_to_end(&mut f, &mut data).map_err(|e| e.to_string())?;
                zw.start_file(&fname, opts).map_err(|e| e.to_string())?;
                if fname == "state.json" {
                    zw.write_all(&new_state_bytes).map_err(|e| e.to_string())?;
                } else if fname == "manifest.json" {
                    zw.write_all(&serde_json::to_vec(&manifest_v).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                } else {
                    zw.write_all(&data).map_err(|e| e.to_string())?;
                }
            }
            zw.finish().map_err(|e| e.to_string())?;
        }
        let (ct_int, body_int) = build_multipart_backup(&interrupted_zip, &[
            ("restore_config", "true"),
            ("restore_users", "true"),
            ("restore_orders", "true"),
            ("restore_checklists", "true"),
            ("replace_existing_orders", "true"),
            ("replace_existing_checklists", "true"),
            ("confirm_password", dst_ger_pw),
        ]);
        let (st_int, _, _) = http_req(dst_addr, "POST", "/api/settings/backup/restore", Some(&tok_dst_ger), &[("Content-Type", &ct_int)], Some(&body_int)).await;
        if st_int.is_success() {
            return Err(format!("Restauración interrumpida por duplicado debió fallar y revertirse, dio {}", st_int));
        }
        let after_rollback: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM work_orders WHERE customer_code = 'W7B2_KEEP'), (SELECT COUNT(*) FROM work_orders), (SELECT COUNT(*) FROM checklist_inspections), (SELECT COUNT(*) FROM checklist_attachments WHERE sha256_hex = $1)",
        ).bind(&png_sha).fetch_one(&dst_admin).await.map_err(|e| e.to_string())?;
        if after_rollback != (1, 2, 2, 1) {
            return Err(format!("Rollback tras interrupción SQL dejó estado inconsistente: {:?}", after_rollback));
        }

        v67_app_pool.close().await;
        dst_app_pool.close().await;
        v67_admin.close().await;
        dst_admin.close().await;
        Ok(())
    }
    .await;

    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", v67_db)).execute(&pool).await;
    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", dst_db)).execute(&pool).await;
    role_guard.restore().await;
    if let Err(e) = res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn wave7_blk8_http_regression_crew_pwa_branding_and_idle_under_jantrar_app() {
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::ERROR)
        .with_test_writer()
        .try_init();
    let pool = connect_test_pool().await;
    let role_guard = IsolatedPgRoleGuard::acquire(&pool, &["jantrar_app", "jantrar_migrator"]).await;
    let tag = alpha_tag();

    let is_super: bool = sqlx::query_scalar("SELECT rolsuper FROM pg_roles WHERE rolname = CURRENT_USER")
        .fetch_one(&pool)
        .await
        .unwrap_or(false);
    if !is_super {
        panic!("wave7_blk8 requiere superusuario en instancia aislada");
    }

    let base_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL o DATABASE_URL requerido");
    let iso_db = format!("ordexa_w7b8_{}", tag.to_lowercase());
    let mut admin_u = url::Url::parse(&base_url).expect("URL Postgres válida");
    admin_u.set_path(&format!("/{}", iso_db));
    sqlx::query(&format!("CREATE DATABASE \"{}\"", iso_db))
        .execute(&pool)
        .await
        .expect("crear BD aislada w7b8");

    let res: Result<(), String> = async {
        let admin_pool = create_pool(admin_u.as_str()).await.map_err(|e| e.to_string())?;
        run_migrations(&admin_pool).await.map_err(|e| e.to_string())?;
        sqlx::raw_sql(include_str!("../scripts/harden_pg_roles_and_audit.sql"))
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;

        let app_pw = format!("W7B8App!{}", tag);
        sqlx::raw_sql(&format!("ALTER ROLE jantrar_app WITH PASSWORD '{}';", app_pw))
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;

        let mut app_u = admin_u.clone();
        let _ = app_u.set_username("jantrar_app");
        let _ = app_u.set_password(Some(&app_pw));
        let app_pool = create_pool(app_u.as_str()).await.map_err(|e| e.to_string())?;

        let base_a: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ('B8A', 'Base 8 A', TRUE) RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let base_b: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ('B8B', 'Base 8 B', TRUE) RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let contractor_a: Uuid = sqlx::query_scalar(
            "INSERT INTO contractors (name, is_active, default_daily_limit) VALUES ('Empresa Prueba B8', TRUE, 10) RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let sys_a_code = format!("SYS8A_{}", tag);
        let sys_b_code = format!("SYS8B_{}", tag);
        let sys_a_id: Uuid = sqlx::query_scalar(
            "INSERT INTO external_systems (code, name, is_default, is_active) VALUES ($1, 'Sys 8 A', TRUE, TRUE) RETURNING id",
        )
        .bind(&sys_a_code)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let sys_b_id: Uuid = sqlx::query_scalar(
            "INSERT INTO external_systems (code, name, is_default, is_active) VALUES ($1, 'Sys 8 B', FALSE, TRUE) RETURNING id",
        )
        .bind(&sys_b_code)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let ger_role: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        let ger_pw = "GerenteW7B8!9";
        let _ger_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('WEIGHTGER', 'Gerente B8', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password(ger_pw).map_err(|e| e.to_string())?)
        .bind(ger_role)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let sup_a_role: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, hierarchy_rank, permissions) VALUES ('W8_SUP_A', 'Sup B8 A', 65, $1) RETURNING id",
        )
        .bind(json!({
            "can_view_orders": true,
            "can_manage_orders": true,
            "can_view_field_visibility": true,
            "can_export_field_visibility": true,
            "can_view_dashboard": true,
            "can_view_dashboard_warranties": true,
            "can_manage_dashboard_warranties": true,
            "can_view_checklists": true,
            "can_apply_checklists": true,
            "can_manage_checklist_templates": true,
            "can_approve_checklist_reopen": true,
            "can_export_checklists": true,
            "can_view_catalogs_masters": true,
            "can_view_catalog_technicians": true,
            "can_manage_catalog_technicians": true,
            "can_view_governance": true,
            "can_manage_governance": false
        }))
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let sup_a_pw = "SupAB8Pass!9";
        let sup_a_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, base_id, all_bases, all_systems, is_active, must_change_password) VALUES ('WEIGHTSUPA', 'Sup B8 A', $1, $2, $3, FALSE, FALSE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password(sup_a_pw).map_err(|e| e.to_string())?)
        .bind(sup_a_role)
        .bind(base_a)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO user_systems (user_id, system_id) VALUES ($1, $2)")
            .bind(sup_a_id)
            .bind(sys_a_id)
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;

        let view_b_role: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, hierarchy_rank, permissions) VALUES ('W8_VIEW_B', 'ViewOnly B8 B', 40, $1) RETURNING id",
        )
        .bind(json!({
            "can_view_orders": true,
            "can_manage_orders": false,
            "can_view_field_visibility": true,
            "can_view_checklists": true,
            "can_apply_checklists": false
        }))
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let view_b_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, base_id, all_bases, all_systems, is_active, must_change_password) VALUES ('WEIGHTVIEWB', 'Viewer B8 B', $1, $2, $3, FALSE, FALSE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password("ViewBB8Pass!9").map_err(|e| e.to_string())?)
        .bind(view_b_role)
        .bind(base_b)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO user_systems (user_id, system_id) VALUES ($1, $2)")
            .bind(view_b_id)
            .bind(sys_b_id)
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;

        let wo_a_id: Uuid = sqlx::query_scalar(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, order_type, source_system, resolved_tab, priority_level, jireh_sucursal, version) VALUES ('W8C_A', '000008001', 'Cliente Ocho A', $1, 'GARANTIA', $2, 'ABIERTA', 2, 'Base 8 A', 1) RETURNING id",
        )
        .bind(base_a)
        .bind(&sys_a_code)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let _wo_b_id: Uuid = sqlx::query_scalar(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, order_type, source_system, resolved_tab, priority_level, jireh_sucursal, version) VALUES ('W8C_B', '000008002', 'Cliente Ocho B', $1, 'INSTALACION', $2, 'ABIERTA', 1, 'Base 8 B', 1) RETURNING id",
        )
        .bind(base_b)
        .bind(&sys_b_code)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        // Detectar frontend/dist construido si existe (Docker / producción single-process)
        let dist_candidate = if std::path::Path::new("../frontend/dist/index.html").is_file() {
            Some("../frontend/dist".to_string())
        } else if std::path::Path::new("frontend/dist/index.html").is_file() {
            Some("frontend/dist".to_string())
        } else {
            None
        };

        let mut cfg = Config::from_env();
        cfg.frontend_dist_dir = dist_candidate.clone();
        let router = crate::build_app_router(Some(Arc::new(app_pool.clone())), cfg)
            .map_err(|e| e.to_string())?;
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let srv_handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()).await;
        });

        let client = reqwest::Client::new();
        let base_http = format!("http://{}", addr);
        let (tok_ger, _) = create_user_session(&app_pool, _ger_id, None)
            .await
            .map_err(|e| e.to_string())?;
        let (tok_view_b, _) = create_user_session(&app_pool, view_b_id, None)
            .await
            .map_err(|e| e.to_string())?;

        let build_multipart = |texts: &[(&str, &str)], files: &[(&str, &str, &str, &[u8])]| -> (String, Vec<u8>) {
            let boundary = "----OrdexaW7B8Boundary987654321";
            let mut body = Vec::new();
            for (k, v) in texts {
                body.extend_from_slice(
                    format!(
                        "--{}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n{}\r\n",
                        boundary, k, v
                    )
                    .as_bytes(),
                );
            }
            for (field, fname, mime, data) in files {
                body.extend_from_slice(
                    format!(
                        "--{}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: {}\r\n\r\n",
                        boundary, field, fname, mime
                    )
                    .as_bytes(),
                );
                body.extend_from_slice(data);
                body.extend_from_slice(b"\r\n");
            }
            body.extend_from_slice(format!("--{}--\r\n", boundary).as_bytes());
            (format!("multipart/form-data; boundary={}", boundary), body)
        };

        let auth_hdrs = |tok: &str| -> (String, String) {
            let csrf = derive_csrf_token(tok);
            (
                format!("{}={}; {}={}", SESSION_COOKIE_NAME, tok, CSRF_COOKIE_NAME, csrf),
                csrf,
            )
        };

        // 1) SPA + PWA + Seguridad HTTP contra frontend/dist real (cuando está compilado)
        if dist_candidate.is_some() {
            let root_r = client.get(format!("{}/", base_http)).send().await.map_err(|e| e.to_string())?;
            if root_r.status() != StatusCode::OK {
                return Err(format!("GET / esperado 200, dio {}", root_r.status()));
            }
            if root_r.headers().get(axum::http::header::CACHE_CONTROL).and_then(|v| v.to_str().ok()) != Some("no-cache") {
                return Err("GET / debe tener Cache-Control: no-cache".to_string());
            }
            let csp = root_r.headers().get(axum::http::header::CONTENT_SECURITY_POLICY).and_then(|v| v.to_str().ok()).unwrap_or("");
            if !csp.contains("manifest-src 'self'") || !csp.contains("worker-src 'self'") {
                return Err(format!("CSP de SPA no habilita manifest/worker self: {}", csp));
            }
            let html = root_r.text().await.map_err(|e| e.to_string())?;
            if !html.contains("width=device-width") || !html.contains("manifest.webmanifest") {
                return Err("index.html debe incluir meta viewport móvil y link manifest".to_string());
            }

            let sw_r = client.get(format!("{}/sw.js", base_http)).send().await.map_err(|e| e.to_string())?;
            if sw_r.status() != StatusCode::OK {
                return Err(format!("GET /sw.js esperado 200, dio {}", sw_r.status()));
            }
            let sw_js = sw_r.text().await.map_err(|e| e.to_string())?;
            if !sw_js.contains("url.pathname.startsWith('/api/')") {
                return Err("sw.js debe excluir /api/ de caché PWA".to_string());
            }

            let api404 = client.get(format!("{}/api/no-existe-7-8", base_http)).send().await.map_err(|e| e.to_string())?;
            if api404.status() != StatusCode::NOT_FOUND {
                return Err(format!("GET /api desconocida debe dar 404 JSON, dio {}", api404.status()));
            }
        }

        // 2) Login real HTTP + Inactividad + Logout revocation
        let login_res = client
            .post(format!("{}/api/auth/login", base_http))
            .json(&json!({ "username": "WEIGHTSUPA", "password": sup_a_pw, "remember_me": false }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if login_res.status() != StatusCode::OK {
            return Err(format!("POST /api/auth/login SupA falló: {}", login_res.status()));
        }
        let sc_vals: Vec<String> = login_res
            .headers()
            .get_all(axum::http::header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok().map(|s| s.to_string()))
            .collect();
        let tok_sup_a = extract_cookie_from_set_cookies(&sc_vals, SESSION_COOKIE_NAME)
            .ok_or("login HTTP no emitió cookie de sesión")?;
        let (cookie_sup_a, csrf_sup_a) = auth_hdrs(&tok_sup_a);
        let (cookie_ger, csrf_ger) = auth_hdrs(&tok_ger);
        let (cookie_view_b, csrf_view_b) = auth_hdrs(&tok_view_b);

        let act_res = client
            .post(format!("{}/api/auth/activity", base_http))
            .header("Cookie", &cookie_sup_a)
            .header("X-CSRF-Token", &csrf_sup_a)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if act_res.status() != StatusCode::OK {
            return Err(format!("POST /api/auth/activity falló: {}", act_res.status()));
        }
        let me_bg = client
            .get(format!("{}/api/auth/me?background=1", base_http))
            .header("Cookie", &cookie_sup_a)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if me_bg.status() != StatusCode::OK {
            return Err(format!("GET /api/auth/me?background=1 falló: {}", me_bg.status()));
        }

        // Probar revocación vía logout HTTP con sesión temporal dedicada
        let (tok_tmp, _) = create_user_session(&app_pool, _ger_id, None)
            .await
            .map_err(|e| e.to_string())?;
        let (cookie_tmp, csrf_tmp) = auth_hdrs(&tok_tmp);
        let lo_res = client
            .post(format!("{}/api/auth/logout", base_http))
            .header("Cookie", &cookie_tmp)
            .header("X-CSRF-Token", &csrf_tmp)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if lo_res.status() != StatusCode::OK {
            return Err(format!("POST /api/auth/logout falló: {}", lo_res.status()));
        }
        let me_after_lo = client
            .get(format!("{}/api/auth/me", base_http))
            .header("Cookie", &cookie_tmp)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if me_after_lo.status() != StatusCode::UNAUTHORIZED {
            return Err(format!("Sesión cerrada debió devolver 401, dio {}", me_after_lo.status()));
        }

        // 3) Branding dinámico y manifiesto PWA (PNG 512x512 + 192x192)
        let mut png512 = Vec::new();
        image::DynamicImage::ImageRgba8(image::ImageBuffer::from_pixel(512, 512, image::Rgba([0, 128, 255, 255])))
            .write_to(&mut Cursor::new(&mut png512), image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        let mut png192 = Vec::new();
        image::DynamicImage::ImageRgba8(image::ImageBuffer::from_pixel(192, 192, image::Rgba([0, 128, 255, 255])))
            .write_to(&mut Cursor::new(&mut png192), image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;

        // SupA tiene solo can_view_governance=true, NO puede subir logo (403)
        let (deny_ct, deny_body) = build_multipart(
            &[("name", "Logo No Auth")],
            &[("file", "logo.png", "image/png", &png512)],
        );
        let deny_brand = client
            .post(format!("{}/api/branding/logos", base_http))
            .header("Cookie", &cookie_sup_a)
            .header("X-CSRF-Token", &csrf_sup_a)
            .header("Content-Type", deny_ct)
            .body(deny_body)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if deny_brand.status() != StatusCode::FORBIDDEN {
            return Err(format!("Upload branding con solo vista debió ser 403, dio {}", deny_brand.status()));
        }

        let (brand_ct, brand_body) = build_multipart(
            &[("name", "Logo W7B8 Corp")],
            &[
                ("file", "logo512.png", "image/png", &png512),
                ("icon_192", "logo192.png", "image/png", &png192),
            ],
        );
        let up_brand = client
            .post(format!("{}/api/branding/logos", base_http))
            .header("Cookie", &cookie_ger)
            .header("X-CSRF-Token", &csrf_ger)
            .header("Content-Type", brand_ct)
            .body(brand_body)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !up_brand.status().is_success() {
            let st = up_brand.status();
            let b = up_brand.text().await.unwrap_or_default();
            return Err(format!("Upload branding Gerente falló: {} {}", st, b));
        }
        let brand_json: Value = up_brand.json().await.map_err(|e| e.to_string())?;
        let logo_id = brand_json["logos"][0]["id"].as_str().ok_or("logo sin id")?;
        let act_logo = client
            .put(format!("{}/api/branding/logos/{}/activate", base_http, logo_id))
            .header("Cookie", &cookie_ger)
            .header("X-CSRF-Token", &csrf_ger)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !act_logo.status().is_success() {
            return Err(format!("Activar logo falló: {}", act_logo.status()));
        }
        let active_br: Value = client
            .get(format!("{}/api/branding/active", base_http))
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        if active_br["has_custom_logo"].as_bool() != Some(true) {
            return Err(format!("Branding activo no reflejó logo cargado: {}", active_br));
        }
        let manifest_r = client
            .get(format!("{}/manifest.webmanifest", base_http))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if manifest_r.status() != StatusCode::OK {
            return Err(format!("GET /manifest.webmanifest dio {}", manifest_r.status()));
        }
        let icon192_r = client
            .get(format!("{}/api/branding/icon/192.png", base_http))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let icon_bytes = icon192_r.bytes().await.map_err(|e| e.to_string())?;
        if !icon_bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err("GET /api/branding/icon/192.png no devolvió PNG válido".to_string());
        }

        // 4) Cuadrillas (LIDER vs AUXILIAR) + Checklists + WebP Upload + Attachment Isolation + Excel
        let tech_leader_r = client
            .post(format!("{}/api/technicians", base_http))
            .header("Cookie", &cookie_sup_a)
            .header("X-CSRF-Token", &csrf_sup_a)
            .json(&json!({ "code": "L8A", "full_name": "LIDER CUADRILLA 8A", "base_id": base_a, "contractor_id": contractor_a, "crew_role": "LIDER" }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !tech_leader_r.status().is_success() {
            let st = tech_leader_r.status();
            let b = tech_leader_r.text().await.unwrap_or_default();
            return Err(format!("Crear líder falló: {} {}", st, b));
        }
        let tech_leader: Value = tech_leader_r.json().await.map_err(|e| e.to_string())?;
        let leader_id = tech_leader["id"].as_str().ok_or("leader sin id")?.to_string();

        let tech_aux_r = client
            .post(format!("{}/api/technicians", base_http))
            .header("Cookie", &cookie_sup_a)
            .header("X-CSRF-Token", &csrf_sup_a)
            .json(&json!({ "code": "AX8A", "full_name": "AUXILIAR CUADRILLA 8A", "base_id": base_a, "contractor_id": contractor_a, "crew_role": "AUXILIAR" }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !tech_aux_r.status().is_success() {
            let st = tech_aux_r.status();
            let b = tech_aux_r.text().await.unwrap_or_default();
            return Err(format!("Crear auxiliar falló: {} {}", st, b));
        }
        let tech_aux: Value = tech_aux_r.json().await.map_err(|e| e.to_string())?;
        if tech_aux["crew_role"].as_str() != Some("AUXILIAR") {
            return Err(format!("crew_role no persistió AUXILIAR: {}", tech_aux));
        }
        let aux_id = tech_aux["id"].as_str().ok_or("aux sin id")?.to_string();

        let parse_json_ok = |label: &'static str, resp: reqwest::Response| async move {
            let st = resp.status();
            let txt = resp.text().await.map_err(|e| format!("{label} read body: {e}"))?;
            if !st.is_success() {
                return Err(format!("{label} falló HTTP {}: {}", st, txt));
            }
            serde_json::from_str::<Value>(&txt).map_err(|e| format!("{label} JSON inválido ({e}): {txt}"))
        };

        let list_leaders_only = parse_json_ok(
            "list_leaders_only",
            client.get(format!("{}/api/technicians", base_http)).header("Cookie", &cookie_sup_a).send().await.map_err(|e| e.to_string())?,
        ).await?;
        let list_with_aux = parse_json_ok(
            "list_with_aux",
            client.get(format!("{}/api/technicians?include_assistants=true", base_http)).header("Cookie", &cookie_sup_a).send().await.map_err(|e| e.to_string())?,
        ).await?;
        if list_leaders_only.to_string().contains(&aux_id) || !list_with_aux.to_string().contains(&aux_id) {
            return Err("Filtro de auxiliares en GET /api/technicians falló".to_string());
        }

        let deny_at = client
            .post(format!("{}/api/checklists/audit-types", base_http))
            .header("Cookie", &cookie_sup_a)
            .header("X-CSRF-Token", &csrf_sup_a)
            .json(&json!({ "name": "Auditoria No Global", "color": "#0080FF" }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if deny_at.status() != StatusCode::FORBIDDEN {
            return Err(format!("Supervisor restringido no debe crear tipo auditoría global, dio {}", deny_at.status()));
        }

        let at_res = parse_json_ok(
            "create_audit_type",
            client
                .post(format!("{}/api/checklists/audit-types", base_http))
                .header("Cookie", &cookie_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "name": "Auditoria W8 EPP", "color": "#0080FF" }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        ).await?;
        let at_id = at_res["id"].as_str().ok_or("audit_type sin id")?;

        let tpl_res = parse_json_ok(
            "create_template",
            client
                .post(format!("{}/api/checklists/templates", base_http))
                .header("Cookie", &cookie_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({
                    "name": "Plantilla HTTP W8",
                    "audit_type_id": at_id,
                    "pass_score_pct": 85,
                    "max_photos": 6,
                    "allow_na": true,
                    "track_quantities": true,
                    "allow_assistants": true,
                    "starter_category_name": "Seguridad Base 100"
                }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        ).await?;
        let tpl_id = tpl_res["id"].as_str().ok_or("template sin id")?;
        let cat_id = tpl_res["categories"][0]["id"].as_str().ok_or("category sin id")?;

        let item_tpl = parse_json_ok(
            "create_item",
            client
                .post(format!("{}/api/checklists/categories/{}/items", base_http, cat_id))
                .header("Cookie", &cookie_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({
                    "label": "Casco Dielectrico Obligatorio",
                    "points": 100,
                    "expected_quantity": 1,
                    "is_critical": true,
                    "require_photo": true
                }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        ).await?;
        let item_id = item_tpl["categories"][0]["items"][0]["id"].as_str().ok_or("item sin id")?.to_string();

        let today_iso = Utc::now().date_naive().format("%Y-%m-%d").to_string();
        let sched_iso = (Utc::now().date_naive() + chrono::Duration::days(1))
            .format("%Y-%m-%d")
            .to_string();

        let start_r = client
            .post(format!("{}/api/checklists/inspections/start", base_http))
            .header("Cookie", &cookie_sup_a)
            .header("X-CSRF-Token", &csrf_sup_a)
            .json(&json!({
                "template_id": tpl_id,
                "technician_id": leader_id,
                "base_id": base_a,
                "inspection_date": today_iso,
                "vehicle_plate": "HAA-8808",
                "assistant_ids": [aux_id]
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !start_r.status().is_success() {
            let st = start_r.status();
            let txt = start_r.text().await.unwrap_or_default();
            return Err(format!("start inspection falló: {} {}", st, txt));
        }
        let started_detail: Value = start_r.json().await.map_err(|e| e.to_string())?;
        let insp_id = started_detail["inspection"]["id"].as_str().ok_or("inspection sin id")?.to_string();

        // Duplicado mismo técnico/plantilla/fecha -> 409
        let dup_r = client
            .post(format!("{}/api/checklists/inspections/start", base_http))
            .header("Cookie", &cookie_sup_a)
            .header("X-CSRF-Token", &csrf_sup_a)
            .json(&json!({
                "template_id": tpl_id,
                "technician_id": leader_id,
                "base_id": base_a,
                "inspection_date": today_iso
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if dup_r.status() != StatusCode::CONFLICT {
            return Err(format!("Duplicado misma fecha debió ser 409, dio {}", dup_r.status()));
        }

        // Generar WebP sintética válida y concluir inspección con evidencia
        let mut webp_bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image::ImageBuffer::from_pixel(64, 48, image::Rgba([20, 180, 90, 255])))
            .write_to(&mut Cursor::new(&mut webp_bytes), image::ImageFormat::WebP)
            .map_err(|e| e.to_string())?;
        let save_payload = json!({
            "vehicle_plate": "HAA-8808",
            "general_notes": "Auditoria HTTP W8 OK",
            "assistant_ids": [aux_id],
            "answers": [{ "item_id": item_id, "state": "pass", "note": null, "actual_quantity": 1 }],
            "photo_meta": [{ "caption": "Casco WebP", "item_id": item_id, "original_size_bytes": 12000 }],
            "removed_attachment_ids": [],
            "attachment_item_updates": [],
            "conclude": true,
            "expected_version": 1
        });
        let save_payload_str = save_payload.to_string();
        let (save_ct, save_body) = build_multipart(
            &[("payload", &save_payload_str)],
            &[("photos", "casco.webp", "image/webp", &webp_bytes)],
        );
        let save_r = client
            .post(format!("{}/api/checklists/inspections/{}/save", base_http, insp_id))
            .header("Cookie", &cookie_sup_a)
            .header("X-CSRF-Token", &csrf_sup_a)
            .header("Content-Type", save_ct)
            .body(save_body)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !save_r.status().is_success() {
            let st = save_r.status();
            let txt = save_r.text().await.unwrap_or_default();
            return Err(format!("Concluir checklist con WebP falló: {} {}", st, txt));
        }
        let saved_detail: Value = save_r.json().await.map_err(|e| e.to_string())?;
        if saved_detail["inspection"]["workflow_status"].as_str() != Some("FINALIZADA")
            || saved_detail["inspection"]["attachments_count"].as_i64() != Some(1)
            || saved_detail["logs"].as_array().map(|a| a.is_empty()).unwrap_or(true)
        {
            return Err(format!("Checklist concluida inconsistente: {}", saved_detail));
        }
        let att_id = saved_detail["attachments"][0]["id"].as_str().ok_or("attachment sin id")?;

        // Adjunto WebP accesible por SupA y aislado para ViewB
        let att_ok = client
            .get(format!("{}/api/checklists/attachments/{}", base_http, att_id))
            .header("Cookie", &cookie_sup_a)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if att_ok.status() != StatusCode::OK {
            return Err(format!("GET attachment SupA dio {}", att_ok.status()));
        }
        let att_cc = att_ok
            .headers()
            .get(axum::http::header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !att_cc.contains("no-store") {
            return Err(format!("GET attachment debe prohibir almacenamiento con no-store, dio '{}'", att_cc));
        }
        let att_bytes = att_ok.bytes().await.map_err(|e| e.to_string())?;
        if !att_bytes.starts_with(b"RIFF") {
            return Err("Adjunto descargado no conserva firma RIFF/WebP".to_string());
        }
        let att_denied = client
            .get(format!("{}/api/checklists/attachments/{}", base_http, att_id))
            .header("Cookie", &cookie_view_b)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !matches!(att_denied.status(), StatusCode::FORBIDDEN | StatusCode::NOT_FOUND) {
            return Err(format!("Adjunto Base A accesible por Base B: {}", att_denied.status()));
        }

        // Exportaciones Excel Checklists (individual + consolidado)
        for url in [
            format!("{}/api/checklists/inspections/{}/export-excel", base_http, insp_id),
            format!("{}/api/checklists/export-excel", base_http),
        ] {
            let xr = client.get(&url).header("Cookie", &cookie_sup_a).send().await.map_err(|e| e.to_string())?;
            if xr.status() != StatusCode::OK {
                return Err(format!("Export Excel {} falló: {}", url, xr.status()));
            }
            let xb = xr.bytes().await.map_err(|e| e.to_string())?;
            if !xb.starts_with(b"PK\x03\x04") {
                return Err(format!("Export Excel {} no devolvió ZIP/XLSX válido", url));
            }
        }

        // 5) Órdenes de trabajo + Visibilidad en Campo + Excel + Bitácora + Garantías + Concurrencia
        let sched_r = client
            .post(format!("{}/api/orders/batch-schedule", base_http))
            .header("Cookie", &cookie_sup_a)
            .header("X-CSRF-Token", &csrf_sup_a)
            .json(&json!({
                "order_ids": [wo_a_id],
                "scheduled_date": sched_iso,
                "scheduled_technician_id": leader_id,
                "notes": "Asignación W7B8",
                "expected_versions": { wo_a_id.to_string(): 1 }
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if sched_r.status() != StatusCode::OK {
            let st = sched_r.status();
            let b = sched_r.text().await.unwrap_or_default();
            return Err(format!("batch-schedule falló: {} {}", st, b));
        }

        // Versión obsoleta 1 debe rechazar con 409/428
        let stale_sched = client
            .post(format!("{}/api/orders/batch-schedule", base_http))
            .header("Cookie", &cookie_sup_a)
            .header("X-CSRF-Token", &csrf_sup_a)
            .json(&json!({
                "order_ids": [wo_a_id],
                "scheduled_date": sched_iso,
                "scheduled_technician_id": leader_id,
                "notes": "Reintento obsoleto",
                "expected_versions": { wo_a_id.to_string(): 1 }
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !matches!(stale_sched.status(), StatusCode::CONFLICT | StatusCode::PRECONDITION_REQUIRED) {
            return Err(format!("Versión obsoleta batch-schedule debió ser 409/428, dio {}", stale_sched.status()));
        }

        let fv_r = client
            .get(format!("{}/api/orders/field-visibility", base_http))
            .header("Cookie", &cookie_sup_a)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if fv_r.status() != StatusCode::OK {
            return Err(format!("GET field-visibility dio {}", fv_r.status()));
        }
        let fv_json: Value = fv_r.json().await.map_err(|e| e.to_string())?;
        let fv_txt = fv_json.to_string();
        if !fv_txt.contains("W8C_A") || fv_txt.contains("W8C_B") {
            return Err(format!("Field visibility rompió aislamiento base/sistema: {}", fv_txt));
        }

        let fv_xlsx = client
            .get(format!("{}/api/orders/field-visibility/export-excel", base_http))
            .header("Cookie", &cookie_sup_a)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if fv_xlsx.status() != StatusCode::OK || !fv_xlsx.bytes().await.map_err(|e| e.to_string())?.starts_with(b"PK\x03\x04") {
            return Err("Export Excel de Visibilidad en Campo falló".to_string());
        }

        // Bitácora orden A + aislamiento Base B + Garantía cross-perm
        let log_post = client
            .post(format!("{}/api/orders/{}/logs", base_http, wo_a_id))
            .header("Cookie", &cookie_sup_a)
            .header("X-CSRF-Token", &csrf_sup_a)
            .json(&json!({ "action_type": "SEGUIMIENTO", "title": "Bitacora HTTP W8", "notes": "Seguimiento ok" }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !log_post.status().is_success() {
            return Err(format!("POST order log falló: {}", log_post.status()));
        }
        let logs_ok = client
            .get(format!("{}/api/orders/{}/logs", base_http, wo_a_id))
            .header("Cookie", &cookie_sup_a)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if logs_ok.status() != StatusCode::OK {
            return Err(format!("GET order logs SupA falló: {}", logs_ok.status()));
        }
        let logs_denied = client
            .get(format!("{}/api/orders/{}/logs", base_http, wo_a_id))
            .header("Cookie", &cookie_view_b)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !matches!(logs_denied.status(), StatusCode::FORBIDDEN | StatusCode::NOT_FOUND) {
            return Err(format!("Bitácora Base A expuesta a Base B: {}", logs_denied.status()));
        }
        let wo_detail = parse_json_ok(
            "get_order_by_id",
            client
                .get(format!("{}/api/orders/{}", base_http, wo_a_id))
                .header("Cookie", &cookie_sup_a)
                .send()
                .await
                .map_err(|e| e.to_string())?,
        ).await?;
        let wo_ver = wo_detail["order"]["version"].as_i64().or_else(|| wo_detail["version"].as_i64()).unwrap_or(2);

        let warr_denied = client
            .put(format!("{}/api/orders/{}/warranty-audit", base_http, wo_a_id))
            .header("Cookie", &cookie_view_b)
            .header("X-CSRF-Token", &csrf_view_b)
            .json(&json!({ "audit_status": "CONFIRMADA", "notes": "No autorizado", "expected_version": wo_ver }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if warr_denied.status() != StatusCode::FORBIDDEN {
            return Err(format!("Garantía sin permiso debió dar 403, dio {}", warr_denied.status()));
        }
        let warr_ok = client
            .put(format!("{}/api/orders/{}/warranty-audit", base_http, wo_a_id))
            .header("Cookie", &cookie_sup_a)
            .header("X-CSRF-Token", &csrf_sup_a)
            .json(&json!({ "audit_status": "CONFIRMADA", "notes": "Validada en HTTP", "expected_version": wo_ver }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if warr_ok.status() != StatusCode::OK {
            let st = warr_ok.status();
            let b = warr_ok.text().await.unwrap_or_default();
            return Err(format!("Warranty audit SupA falló: {} {}", st, b));
        }

        srv_handle.abort();
        app_pool.close().await;
        admin_pool.close().await;
        Ok(())
    }
    .await;

    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", iso_db)).execute(&pool).await;
    role_guard.restore().await;
    if let Err(e) = res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn remediation_val01_complete_backup_restore_matrix() {
    use std::io::{Read, Write};

    let pool = connect_test_pool().await;
    let role_guard = IsolatedPgRoleGuard::acquire(&pool, &["jantrar_app", "jantrar_migrator"]).await;
    let tag = alpha_tag().to_lowercase();
    let app_pw = format!("AppVal01#{}", alpha_tag());
    let _ = sqlx::query(&format!(
        "DO $$ BEGIN IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'jantrar_app') THEN CREATE ROLE jantrar_app WITH LOGIN PASSWORD '{}'; ELSE ALTER ROLE jantrar_app WITH PASSWORD '{}'; END IF; END $$;",
        app_pw.replace('\'', "''"),
        app_pw.replace('\'', "''")
    ))
    .execute(&pool)
    .await;

    let base_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL requerida");

    let src_db = format!("ordexa_val01_src_{}", tag);
    let dst_a_db = format!("ordexa_val01_dsta_{}", tag);
    let dst_b_db = format!("ordexa_val01_dstb_{}", tag);
    let dst_c_db = format!("ordexa_val01_dstc_{}", tag);

    for dbn in [&src_db, &dst_a_db, &dst_b_db, &dst_c_db] {
        sqlx::query(&format!("CREATE DATABASE \"{}\"", dbn))
            .execute(&pool)
            .await
            .expect("crear BD aislada VAL-01");
    }

    let mk_db_urls = |dbn: &str| -> (String, String) {
        let mut admin_u = url::Url::parse(&base_url).expect("URL Postgres válida");
        admin_u.set_path(&format!("/{}", dbn));
        let mut app_u = admin_u.clone();
        let _ = app_u.set_username("jantrar_app");
        let _ = app_u.set_password(Some(&app_pw));
        (admin_u.to_string(), app_u.to_string())
    };

    let init_isolated_db = |dbn: &str| {
        let (admin_url, app_url) = mk_db_urls(dbn);
        async move {
            let admin_pool = sqlx::postgres::PgPoolOptions::new()
                .max_connections(4)
                .connect(&admin_url)
                .await
                .map_err(|e| format!("admin connect {}: {}", admin_url, e))?;
            run_migrations(&admin_pool)
                .await
                .map_err(|e| format!("migrations: {}", e))?;
            sqlx::raw_sql(
                "REVOKE ALL ON SCHEMA public FROM PUBLIC;
                 GRANT USAGE ON SCHEMA public TO jantrar_app;
                 GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO jantrar_app;
                 GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO jantrar_app;
                 ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO jantrar_app;
                 ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT USAGE, SELECT ON SEQUENCES TO jantrar_app;",
            )
            .execute(&admin_pool)
            .await
            .map_err(|e| format!("grants jantrar_app: {}", e))?;

            let app_pool = sqlx::postgres::PgPoolOptions::new()
                .max_connections(6)
                .connect(&app_url)
                .await
                .map_err(|e| format!("app connect {}: {}", app_url, e))?;
            Ok::<(PgPool, PgPool), String>((admin_pool, app_pool))
        }
    };

    let spawn_app_server = |app_pool: PgPool| async move {
        let router = crate::build_app_router(Some(Arc::new(app_pool)), Config::from_env())
            .map_err(|e| e.to_string())?;
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let handle = tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                router.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await;
        });
        Ok::<(SocketAddr, tokio::task::JoinHandle<()>), String>((addr, handle))
    };

    let auth_hdrs = |tok: &str| -> (String, String) {
        let csrf = derive_csrf_token(tok);
        (
            format!("{}={}; {}={}", SESSION_COOKIE_NAME, tok, CSRF_COOKIE_NAME, csrf),
            csrf,
        )
    };

    let res: Result<(), String> = async {
        let (src_admin, src_app) = init_isolated_db(&src_db).await?;
        let b1_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ('BMAT1', 'Base Matrix Uno', TRUE) RETURNING id",
        )
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        let _b2_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ('BMAT2', 'Base Matrix Dos', TRUE) RETURNING id",
        )
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        let sys1_id: Uuid = sqlx::query_scalar(
            "INSERT INTO external_systems (code, name, is_active) VALUES ('MATSYS1', 'Sistema Matrix 1', TRUE) RETURNING id",
        )
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        let _sys2_id: Uuid = sqlx::query_scalar(
            "INSERT INTO external_systems (code, name, is_active) VALUES ('MATSYS2', 'Sistema Matrix 2', TRUE) RETURNING id",
        )
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO system_column_mappings (system_id, source_column_name, target_field_key, is_required) VALUES ($1, 'CLIENTE', 'customer_name', TRUE)")
            .bind(sys1_id)
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;

        let mct_id: Uuid = sqlx::query_scalar(
            "INSERT INTO mct_tracking_statuses (code, name, color_hex, is_final, sort_order, target_tab) VALUES ('MCT_MAT', 'Programada Matrix', '#2563eb', FALSE, 1, 'ABIERTA') RETURNING id",
        )
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO external_status_mappings (source_system, external_status_name, mct_status_id) VALUES ('MATSYS1', 'PENDIENTE MAT', $1) ON CONFLICT DO NOTHING")
            .bind(mct_id)
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;

        let sec_id: Uuid = sqlx::query_scalar(
            "INSERT INTO sectors (name, base_id, is_active) VALUES ('SECTOR MATRIZ', $1, TRUE) RETURNING id",
        )
        .bind(b1_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO jireh_colonia_sectors (colonia_name, sector_id) VALUES ('COLONIA MATRIZ', $1)")
            .bind(sec_id)
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;

        let ctr_id: Uuid = sqlx::query_scalar(
            "INSERT INTO contractors (name, is_active, allow_mixed_categories, allow_mct_exceptions, default_daily_limit) VALUES ('MCT_MAT', TRUE, FALSE, FALSE, 8) RETURNING id",
        )
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        let tech_leader_id: Uuid = sqlx::query_scalar(
            "INSERT INTO technicians (code, full_name, base_id, contractor_id, crew_role, is_active) VALUES ('TL_MAT_01', 'TECNICO LIDER MATRIX', $1, $2, 'LIDER', TRUE) RETURNING id",
        )
        .bind(b1_id)
        .bind(ctr_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        let tech_aux_id: Uuid = sqlx::query_scalar(
            "INSERT INTO technicians (code, full_name, base_id, contractor_id, crew_role, is_active) VALUES (NULL, 'AUXILIAR HOMONIMO', $1, $2, 'AUXILIAR', TRUE) RETURNING id",
        )
        .bind(b1_id)
        .bind(ctr_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO jireh_technician_mappings (jireh_tech_name, technician_id) VALUES ('JIREH TECH MAT', $1)")
            .bind(tech_leader_id)
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;

        let png_512: &[u8] = include_bytes!("../assets/ordexa-icon-512.png");
        let png_192: &[u8] = include_bytes!("../assets/ordexa-icon-192.png");
        let png_m512: &[u8] = include_bytes!("../assets/ordexa-icon-maskable-512.png");
        sqlx::query(
            "INSERT INTO brand_logos (name, mime_type, width_px, height_px, file_size_bytes, image_data, icon_192_data, icon_maskable_512_data, sha256_hex, is_active) VALUES ('mat.png', 'image/png', 512, 512, $1, $2, $3, $4, $5, TRUE)",
        )
        .bind(png_512.len() as i32)
        .bind(png_512)
        .bind(png_192)
        .bind(png_m512)
        .bind(crate::services::state_backup::sha256_hex(png_512))
        .execute(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        let ger_role_id: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&src_admin)
            .await
            .map_err(|e| e.to_string())?;
        let sup_role_perms = json!({
            "can_view_orders": true,
            "can_manage_orders": true,
            "can_view_checklists": true,
            "can_apply_checklists": true,
            "can_view_governance": false,
            "can_manage_governance": false,
            "can_view_dashboard": false,
            "can_delete_orders": true
        });
        let sup_role_id: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, hierarchy_rank, can_view_security_module, can_manage_roles, can_manage_users, can_assign_bases, is_active, permissions) VALUES ('MAT_SUP_ROLE', 'Supervisor Matrix', 2, FALSE, FALSE, FALSE, FALSE, TRUE, $1) RETURNING id",
        )
        .bind(&sup_role_perms)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        let src_ger_pw = "MatrixGer#2026";
        let src_sup_pw = "MatrixSup#2026";
        let src_ger_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, email, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('MATSRCGER', 'Gerente Matrix', 'matger@jantrar.test', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password(src_ger_pw).map_err(|e| e.to_string())?)
        .bind(ger_role_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        let src_sup_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, email, password_hash, role_id, base_id, all_bases, all_systems, is_active, must_change_password) VALUES ('MATSRCSUP', 'Supervisor Matrix', 'matsup@jantrar.test', $1, $2, $3, FALSE, FALSE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password(src_sup_pw).map_err(|e| e.to_string())?)
        .bind(sup_role_id)
        .bind(b1_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2)")
            .bind(src_sup_id)
            .bind(b1_id)
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO user_systems (user_id, system_id) VALUES ($1, $2)")
            .bind(src_sup_id)
            .bind(sys1_id)
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;

        let batch_id: Uuid = sqlx::query_scalar(
            "INSERT INTO import_batches (user_id, file_name, source_system, total_records, new_records, updated_records, error_count, status) VALUES ($1, 'mat.xlsx', 'MATSYS1', 1, 1, 0, 0, 'COMPLETED') RETURNING id",
        )
        .bind(src_ger_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        let wo_id: Uuid = sqlx::query_scalar(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, sector, colonia, order_type, source_system, jireh_official_status, jireh_official_tech, scheduled_date, scheduled_technician_id, mct_status_id, priority_level, last_import_batch_id, resolved_tab, resolved_sector_id, resolved_jireh_tech_id, warranty_audit_status, warranty_audit_notes, warranty_audited_at, warranty_audited_by, jireh_sucursal, version) VALUES ('MATCL01', '900001', 'Cliente Matrix Uno', $1, 'SECTOR MATRIZ', 'COLONIA MATRIZ', 'GARANTIA', 'MATSYS1', 'PENDIENTE MAT', 'JIREH TECH MAT', DATE '2026-12-20', $2, $3, 3, $4, 'ABIERTA', $5, $2, 'CONFIRMADA', 'Audit ok', NOW(), $6, 'Base Matrix Uno', 2) RETURNING id",
        )
        .bind(b1_id)
        .bind(tech_leader_id)
        .bind(mct_id)
        .bind(batch_id)
        .bind(sec_id)
        .bind(src_ger_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        sqlx::query("INSERT INTO work_order_logs (work_order_id, user_id, action_type, title, notes) VALUES ($1, $2, 'SEGUIMIENTO', 'Log Matrix', 'Detalle log matrix')")
            .bind(wo_id)
            .bind(src_ger_id)
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO external_order_references (work_order_id, source_system, external_customer_code, external_sequential) VALUES ($1, 'MATSYS1', 'EXT-MAT-1', 'SEQ-MAT-1')")
            .bind(wo_id)
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO outside_ense_requests (batch_id, work_order_id, requested_by_user_id, status, request_reason, review_note, reviewed_by_user_id, reviewed_at) VALUES ($1, $2, $3, 'APPROVED', 'Fuera zona', 'Ok', $3, NOW())")
            .bind(Uuid::new_v4())
            .bind(wo_id)
            .bind(src_ger_id)
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO technician_route_history (work_order_id, technician_id, route_date, outcome, mct_status_id, mct_label_snapshot, notes, is_valid) VALUES ($1, $2, DATE '2026-12-20', 'ASSIGNED', $3, 'Programada Matrix', 'Ruta mat', TRUE)")
            .bind(wo_id)
            .bind(tech_leader_id)
            .bind(mct_id)
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO technician_daily_assignments (technician_id, work_date, assigned_category_code, role_source, adjusted_quota) VALUES ($1, DATE '2026-12-20', 'GARANTIA', 'MANUAL', 6)")
            .bind(tech_leader_id)
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;

        let audit_type_id: Uuid = sqlx::query_scalar(
            "INSERT INTO checklist_audit_types (code, name, color, description, is_active, sort_order, created_by) VALUES ('AT_MAT', 'Auditoría Matrix', '#0ea5e9', 'Tipo matrix', TRUE, 1, $1) RETURNING id",
        )
        .bind(src_ger_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        let tpl_id: Uuid = sqlx::query_scalar(
            "INSERT INTO checklist_templates (audit_type_id, code, name, category_tag, pass_score_pct, max_photos, allow_na, is_active, sort_order, created_by, track_quantities, allow_assistants) VALUES ($1, 'TPL_MAT', 'Plantilla Matrix', 'SEGURIDAD', 80, 10, TRUE, TRUE, 1, $2, FALSE, TRUE) RETURNING id",
        )
        .bind(audit_type_id)
        .bind(src_ger_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        let cat_id: Uuid = sqlx::query_scalar(
            "INSERT INTO checklist_categories (template_id, name, sort_order) VALUES ($1, 'Seguridad Matrix', 1) RETURNING id",
        )
        .bind(tpl_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        let item_id: Uuid = sqlx::query_scalar(
            "INSERT INTO checklist_items (template_id, category_id, label, points, is_critical, require_photo, is_active, sort_order) VALUES ($1, $2, 'Casco Matrix', 100, TRUE, TRUE, TRUE, 1) RETURNING id",
        )
        .bind(tpl_id)
        .bind(cat_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        let insp_id: Uuid = sqlx::query_scalar(
            "INSERT INTO checklist_inspections (template_id, template_name_snapshot, template_category_tag, pass_score_snapshot, technician_id, technician_name_snapshot, base_id, base_name_snapshot, contractor_id, contractor_name_snapshot, inspector_user_id, inspector_name_snapshot, inspection_date, earned_points, max_points, score_pct, result_status, critical_failed_count, minor_count, obs_count, fail_count, pass_count, na_count, workflow_status, started_at, concluded_at, concluded_by, concluded_by_name, reopen_request_status, version) VALUES ($1, 'Plantilla Matrix', 'SEGURIDAD', 80, $2, 'TECNICO LIDER MATRIX', $3, 'Base Matrix Uno', $4, 'MCT_MAT', $5, 'Gerente Matrix', DATE '2026-12-20', 100, 100, 100.00, 'APROBADO', 0, 0, 0, 0, 1, 0, 'FINALIZADA', NOW(), NOW(), $5, 'Gerente Matrix', NULL, 1) RETURNING id",
        )
        .bind(tpl_id)
        .bind(tech_leader_id)
        .bind(b1_id)
        .bind(ctr_id)
        .bind(src_ger_id)
        .fetch_one(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO checklist_inspection_answers (inspection_id, category_name, item_id, item_label, points_possible, points_earned, is_critical, require_photo, state, note, sort_order) VALUES ($1, 'Seguridad Matrix', $2, 'Casco Matrix', 100, 100, TRUE, TRUE, 'pass', 'Correcto', 1)")
            .bind(insp_id)
            .bind(item_id)
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO checklist_inspection_assistants (inspection_id, technician_id, technician_name_snapshot, crew_role_snapshot) VALUES ($1, $2, 'AUXILIAR HOMONIMO', 'AUXILIAR')")
            .bind(insp_id)
            .bind(tech_aux_id)
            .execute(&src_admin)
            .await
            .map_err(|e| e.to_string())?;
        let webp_bytes: &[u8] = b"RIFF\x1a\x00\x00\x00WEBPVP8 \x0e\x00\x00\x00\x10\x00\x00\x9d\x01\x2a\x01\x00\x01\x00\x00\x00\x00\x00";
        let webp_sha = crate::services::state_backup::sha256_hex(webp_bytes);
        sqlx::query(
            "INSERT INTO checklist_attachments (inspection_id, item_id, caption, mime_type, width_px, height_px, file_size_bytes, original_size_bytes, sha256_hex, image_data) VALUES ($1, $2, 'mat.webp', 'image/webp', 1, 1, $3, $3, $4, $5)",
        )
        .bind(insp_id)
        .bind(item_id)
        .bind(webp_bytes.len() as i32)
        .bind(&webp_sha)
        .bind(webp_bytes)
        .execute(&src_admin)
        .await
        .map_err(|e| e.to_string())?;
        sqlx::query(
            "INSERT INTO checklist_inspection_logs (inspection_id, action_type, title, details, actor_user_id, actor_name) VALUES ($1, 'FINALIZADA', 'Cierre Matrix', 'Checklist finalizado ok', $2, 'Gerente Matrix')",
        )
        .bind(insp_id)
        .bind(src_ger_id)
        .execute(&src_admin)
        .await
        .map_err(|e| e.to_string())?;

        src_admin.close().await;

        let (src_addr, src_srv) = spawn_app_server(src_app.clone()).await?;
        let client = reqwest::Client::new();
        let (tok_src_ger, _) = create_user_session(&src_app, src_ger_id, None)
            .await
            .map_err(|e| e.to_string())?;
        let (cookie_src_ger, csrf_src_ger) = auth_hdrs(&tok_src_ger);

        let full_zip = client
            .post(format!("http://{}/api/settings/backup/export", src_addr))
            .header("Cookie", &cookie_src_ger)
            .header("X-CSRF-Token", &csrf_src_ger)
            .json(&json!({
                "include_users": true,
                "include_orders": true,
                "include_checklists": true,
                "confirm_password": src_ger_pw
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if full_zip.status() != StatusCode::OK {
            let st = full_zip.status();
            let err_txt = full_zip.text().await.unwrap_or_default();
            return Err(format!("Export full_v2_zip falló: {} {}", st, err_txt));
        }
        let full_v2_bytes = full_zip.bytes().await.map_err(|e| e.to_string())?.to_vec();
        src_srv.abort();
        src_app.close().await;

        let post_backup = |addr: SocketAddr, cookie: &str, csrf: &str, path: &str, bytes: &[u8], fields: &[(&str, &str)]| {
            let cli = client.clone();
            let c = cookie.to_string();
            let x = csrf.to_string();
            let url = format!("http://{}{}", addr, path);
            let (ct, body) = build_multipart_backup(bytes, fields);
            async move {
                let r = cli
                    .post(url)
                    .header("Cookie", c)
                    .header("X-CSRF-Token", x)
                    .header("Content-Type", ct)
                    .body(body)
                    .send()
                    .await
                    .map_err(|e| e.to_string())?;
                let st = r.status();
                let txt = r.text().await.map_err(|e| e.to_string())?;
                Ok::<(StatusCode, String), String>((st, txt))
            }
        };

        // ── 2) DST_A: vacío -> Matriz incremental (1..9 + v1 legado + repetida + rollback tras corrupción)
        let (dst_a_admin, dst_a_app) = init_isolated_db(&dst_a_db).await?;
        let dst_a_ger_role: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&dst_a_admin)
            .await
            .map_err(|e| e.to_string())?;
        let dst_a_pw = "DstAdminA#2026";
        let dst_a_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, email, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('DSTAADMIN', 'Admin A', 'dstaadmin@jantrar.test', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password(dst_a_pw).map_err(|e| e.to_string())?)
        .bind(dst_a_ger_role)
        .fetch_one(&dst_a_admin)
        .await
        .map_err(|e| e.to_string())?;

        let (dst_a_addr, dst_a_srv) = spawn_app_server(dst_a_app.clone()).await?;
        let (tok_a, _) = create_user_session(&dst_a_app, dst_a_uid, None)
            .await
            .map_err(|e| e.to_string())?;
        let (ck_a, csrf_a) = auth_hdrs(&tok_a);

        // 2.1 Configuración únicamente sobre destino vacío
        let (st, b) = post_backup(
            dst_a_addr, &ck_a, &csrf_a, "/api/settings/backup/restore", &full_v2_bytes,
            &[
                ("restore_config", "true"),
                ("restore_users", "false"),
                ("restore_orders", "false"),
                ("restore_checklists", "false"),
                ("confirm_password", dst_a_pw),
            ],
        )
        .await?;
        if st != StatusCode::OK {
            return Err(format!("Caso 1 Config-only falló: {} {}", st, b));
        }
        let wo_cnt: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM work_orders").fetch_one(&dst_a_admin).await.map_err(|e| e.to_string())?;
        let insp_cnt: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM checklist_inspections").fetch_one(&dst_a_admin).await.map_err(|e| e.to_string())?;
        let sup_exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE username = 'MATSRCSUP')").fetch_one(&dst_a_admin).await.map_err(|e| e.to_string())?;
        let base_exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM bases WHERE code = 'BMAT1')").fetch_one(&dst_a_admin).await.map_err(|e| e.to_string())?;
        if wo_cnt != 0 || insp_cnt != 0 || sup_exists || !base_exists {
            return Err(format!("Caso 1 Config-only contaminó bloques: wo={}, insp={}, sup={}, base={}", wo_cnt, insp_cnt, sup_exists, base_exists));
        }

        // Insertar usuario y rol local antes de probar Usuarios únicamente (deben preservarse)
        let bmat1_a: Uuid = sqlx::query_scalar("SELECT id FROM bases WHERE code = 'BMAT1'").fetch_one(&dst_a_admin).await.map_err(|e| e.to_string())?;
        let sys1_a: Uuid = sqlx::query_scalar("SELECT id FROM external_systems WHERE code = 'MATSYS1'").fetch_one(&dst_a_admin).await.map_err(|e| e.to_string())?;
        let local_role_a: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, hierarchy_rank, is_active, permissions) VALUES ('LOCAL_KEEP_ROLE', 'Rol Local', 1, TRUE, '{\"can_view_orders\":true}') RETURNING id",
        )
        .fetch_one(&dst_a_admin)
        .await
        .map_err(|e| e.to_string())?;
        let local_user_a: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, email, password_hash, role_id, base_id, all_bases, all_systems, is_active, must_change_password) VALUES ('LOCALKEEP', 'Local Preservar', 'localkeep@jantrar.test', $1, $2, $3, FALSE, FALSE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password("LocalKeep#2026").map_err(|e| e.to_string())?)
        .bind(local_role_a)
        .bind(bmat1_a)
        .fetch_one(&dst_a_admin)
        .await
        .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2)")
            .bind(local_user_a)
            .bind(bmat1_a)
            .execute(&dst_a_admin)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO user_systems (user_id, system_id) VALUES ($1, $2)")
            .bind(local_user_a)
            .bind(sys1_a)
            .execute(&dst_a_admin)
            .await
            .map_err(|e| e.to_string())?;

        // 2.2 Usuarios únicamente
        let (st, b) = post_backup(
            dst_a_addr, &ck_a, &csrf_a, "/api/settings/backup/restore", &full_v2_bytes,
            &[
                ("restore_config", "false"),
                ("restore_users", "true"),
                ("restore_orders", "false"),
                ("restore_checklists", "false"),
                ("confirm_password", dst_a_pw),
            ],
        )
        .await?;
        if st != StatusCode::OK {
            return Err(format!("Caso 2 Users-only falló: {} {}", st, b));
        }
        let local_ub_cnt: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_bases WHERE user_id = $1")
            .bind(local_user_a)
            .fetch_one(&dst_a_admin)
            .await
            .map_err(|e| e.to_string())?;
        let sup_a_id: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE username = 'MATSRCSUP'")
            .fetch_one(&dst_a_admin)
            .await
            .map_err(|e| e.to_string())?;
        let sup_ub_cnt: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_bases WHERE user_id = $1 AND base_id = $2")
            .bind(sup_a_id)
            .bind(bmat1_a)
            .fetch_one(&dst_a_admin)
            .await
            .map_err(|e| e.to_string())?;
        let sup_us_cnt: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_systems WHERE user_id = $1 AND system_id = $2")
            .bind(sup_a_id)
            .bind(sys1_a)
            .fetch_one(&dst_a_admin)
            .await
            .map_err(|e| e.to_string())?;
        let sup_perm_pair: (Option<bool>, Option<bool>, Option<bool>) = sqlx::query_as(
            "SELECT (r.permissions->>'can_view_dashboard')::boolean, (r.permissions->>'can_delete_orders')::boolean, (r.permissions->>'can_apply_checklists')::boolean FROM roles r JOIN users u ON u.role_id = r.id WHERE u.id = $1",
        )
        .bind(sup_a_id)
        .fetch_one(&dst_a_admin)
        .await
        .map_err(|e| e.to_string())?;
        if local_ub_cnt != 1
            || sup_ub_cnt != 1
            || sup_us_cnt != 1
            || sup_perm_pair != (Some(false), Some(false), Some(true))
        {
            return Err(format!(
                "Caso 2 Users-only alteró alcances/permisos: local_ub={}, sup_ub={}, sup_us={}, perms={:?}",
                local_ub_cnt, sup_ub_cnt, sup_us_cnt, sup_perm_pair
            ));
        }

        // 2.3 Órdenes únicamente
        let (st, b) = post_backup(
            dst_a_addr, &ck_a, &csrf_a, "/api/settings/backup/restore", &full_v2_bytes,
            &[
                ("restore_config", "false"),
                ("restore_users", "false"),
                ("restore_orders", "true"),
                ("restore_checklists", "false"),
                ("confirm_password", dst_a_pw),
            ],
        )
        .await?;
        if st != StatusCode::OK {
            return Err(format!("Caso 3 Orders-only falló: {} {}", st, b));
        }
        let aux_counts: (i64, i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM work_orders), (SELECT COUNT(*) FROM import_batches), (SELECT COUNT(*) FROM work_order_logs), (SELECT COUNT(*) FROM outside_ense_requests), (SELECT COUNT(*) FROM technician_route_history), (SELECT COUNT(*) FROM technician_daily_assignments)",
        )
        .fetch_one(&dst_a_admin)
        .await
        .map_err(|e| e.to_string())?;
        if aux_counts != (1, 1, 1, 1, 1, 1) {
            return Err(format!("Caso 3 Orders-only perdió relaciones auxiliares: {:?}", aux_counts));
        }

        // 2.4 Checklists únicamente
        let (st, b) = post_backup(
            dst_a_addr, &ck_a, &csrf_a, "/api/settings/backup/restore", &full_v2_bytes,
            &[
                ("restore_config", "false"),
                ("restore_users", "false"),
                ("restore_orders", "false"),
                ("restore_checklists", "true"),
                ("confirm_password", dst_a_pw),
            ],
        )
        .await?;
        if st != StatusCode::OK {
            return Err(format!("Caso 4 Checklists-only falló: {} {}", st, b));
        }
        let chk_counts: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM checklist_inspections), (SELECT COUNT(*) FROM checklist_inspection_answers), (SELECT COUNT(*) FROM checklist_inspection_assistants), (SELECT COUNT(*) FROM checklist_attachments WHERE sha256_hex = $1), (SELECT COUNT(*) FROM checklist_inspection_logs)",
        )
        .bind(&webp_sha)
        .fetch_one(&dst_a_admin)
        .await
        .map_err(|e| e.to_string())?;
        let wo_still_1: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM work_orders").fetch_one(&dst_a_admin).await.map_err(|e| e.to_string())?;
        if chk_counts != (1, 1, 1, 1, 1) || wo_still_1 != 1 {
            return Err(format!("Caso 4 Checklists-only inconsistente: chk={:?}, wo={}", chk_counts, wo_still_1));
        }

        // 2.5 Rechazo 409 cuando replace_existing_orders=false
        let (st, _) = post_backup(
            dst_a_addr, &ck_a, &csrf_a, "/api/settings/backup/restore", &full_v2_bytes,
            &[
                ("restore_config", "false"),
                ("restore_users", "false"),
                ("restore_orders", "true"),
                ("restore_checklists", "false"),
                ("replace_existing_orders", "false"),
                ("confirm_password", dst_a_pw),
            ],
        )
        .await?;
        if st != StatusCode::CONFLICT {
            return Err(format!("Caso 5 replace=false con órdenes existentes debió dar 409, dio {}", st));
        }

        // 2.6 Órdenes + Checklists con reemplazo
        let (st, b) = post_backup(
            dst_a_addr, &ck_a, &csrf_a, "/api/settings/backup/restore", &full_v2_bytes,
            &[
                ("restore_config", "false"),
                ("restore_users", "false"),
                ("restore_orders", "true"),
                ("restore_checklists", "true"),
                ("replace_existing_orders", "true"),
                ("replace_existing_checklists", "true"),
                ("confirm_password", dst_a_pw),
            ],
        )
        .await?;
        if st != StatusCode::OK {
            return Err(format!("Caso 6 Orders+Checklists falló: {} {}", st, b));
        }

        // 2.7 Configuración y Órdenes
        let (st, b) = post_backup(
            dst_a_addr, &ck_a, &csrf_a, "/api/settings/backup/restore", &full_v2_bytes,
            &[
                ("restore_config", "true"),
                ("restore_users", "false"),
                ("restore_orders", "true"),
                ("restore_checklists", "false"),
                ("replace_existing_orders", "true"),
                ("confirm_password", dst_a_pw),
            ],
        )
        .await?;
        if st != StatusCode::OK {
            return Err(format!("Caso 7 Config+Orders falló: {} {}", st, b));
        }
        let insp_keep: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM checklist_inspections").fetch_one(&dst_a_admin).await.map_err(|e| e.to_string())?;
        let local_keep_ok: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE id = $1)")
            .bind(local_user_a)
            .fetch_one(&dst_a_admin)
            .await
            .map_err(|e| e.to_string())?;
        if insp_keep != 1 || !local_keep_ok {
            return Err(format!("Caso 7 borró checklists ({}) o usuario local ({})", insp_keep, local_keep_ok));
        }

        // 2.8 Configuración y Usuarios
        let (st, b) = post_backup(
            dst_a_addr, &ck_a, &csrf_a, "/api/settings/backup/restore", &full_v2_bytes,
            &[
                ("restore_config", "true"),
                ("restore_users", "true"),
                ("restore_orders", "false"),
                ("restore_checklists", "false"),
                ("confirm_password", dst_a_pw),
            ],
        )
        .await?;
        if st != StatusCode::OK {
            return Err(format!("Caso 8 Config+Users falló: {} {}", st, b));
        }
        let wo_keep8: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM work_orders").fetch_one(&dst_a_admin).await.map_err(|e| e.to_string())?;
        let insp_keep8: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM checklist_inspections").fetch_one(&dst_a_admin).await.map_err(|e| e.to_string())?;
        let local_keep8: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE id = $1)")
            .bind(local_user_a)
            .fetch_one(&dst_a_admin)
            .await
            .map_err(|e| e.to_string())?;
        if wo_keep8 != 1 || insp_keep8 != 1 || !local_keep8 {
            return Err(format!("Caso 8 Config+Users perdió registros: wo={}, insp={}, local={}", wo_keep8, insp_keep8, local_keep8));
        }

        // 2.9 Respaldo legado v1
        let v1_bytes: Vec<u8> = {
            let mut zr = zip::ZipArchive::new(std::io::Cursor::new(&full_v2_bytes)).map_err(|e| e.to_string())?;
            let mut manifest_txt = String::new();
            zr.by_name("manifest.json").map_err(|e| e.to_string())?.read_to_string(&mut manifest_txt).map_err(|e| e.to_string())?;
            let mut state_txt = String::new();
            zr.by_name("state.json").map_err(|e| e.to_string())?.read_to_string(&mut state_txt).map_err(|e| e.to_string())?;
            let mut mv: Value = serde_json::from_str(&manifest_txt).map_err(|e| e.to_string())?;
            mv["format_version"] = json!(1);
            mv["includes_checklists"] = json!(false);
            let mut cur = std::io::Cursor::new(Vec::new());
            {
                let mut zw = zip::ZipWriter::new(&mut cur);
                let opts = zip::write::SimpleFileOptions::default();
                zw.start_file("manifest.json", opts).map_err(|e| e.to_string())?;
                zw.write_all(serde_json::to_string_pretty(&mv).unwrap().as_bytes()).map_err(|e| e.to_string())?;
                zw.start_file("state.json", opts).map_err(|e| e.to_string())?;
                zw.write_all(state_txt.as_bytes()).map_err(|e| e.to_string())?;
                for i in 0..zr.len() {
                    let mut entry = zr.by_index(i).map_err(|e| e.to_string())?;
                    let ename = entry.name().map_err(|e| e.to_string())?.to_string();
                    if ename != "manifest.json" && ename != "state.json" {
                        let mut eb = Vec::new();
                        entry.read_to_end(&mut eb).map_err(|e| e.to_string())?;
                        zw.start_file(&ename, opts).map_err(|e| e.to_string())?;
                        zw.write_all(&eb).map_err(|e| e.to_string())?;
                    }
                }
                zw.finish().map_err(|e| e.to_string())?;
            }
            cur.into_inner()
        };
        let (st, _) = post_backup(
            dst_a_addr, &ck_a, &csrf_a, "/api/settings/backup/restore", &v1_bytes,
            &[
                ("restore_config", "true"),
                ("restore_users", "false"),
                ("restore_orders", "false"),
                ("restore_checklists", "true"),
                ("confirm_password", dst_a_pw),
            ],
        )
        .await?;
        if st != StatusCode::BAD_REQUEST {
            return Err(format!("Caso 9 v1 con restore_checklists=true debió dar 400, dio {}", st));
        }
        let (st, b) = post_backup(
            dst_a_addr, &ck_a, &csrf_a, "/api/settings/backup/restore", &v1_bytes,
            &[
                ("restore_config", "true"),
                ("restore_users", "false"),
                ("restore_orders", "false"),
                ("restore_checklists", "false"),
                ("confirm_password", dst_a_pw),
            ],
        )
        .await?;
        if st != StatusCode::OK {
            return Err(format!("Caso 9 v1 config-only falló: {} {}", st, b));
        }
        let insp_after_v1: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM checklist_inspections").fetch_one(&dst_a_admin).await.map_err(|e| e.to_string())?;
        if insp_after_v1 != 1 {
            return Err("Caso 9 v1 no conservó checklists existentes".to_string());
        }

        // 2.10 Fallo transaccional mid-TX en órdenes (con replace=true): atomic rollback preserva órdenes originales!
        let bad_fk_zip: Vec<u8> = {
            let mut zr = zip::ZipArchive::new(std::io::Cursor::new(&full_v2_bytes)).map_err(|e| e.to_string())?;
            let mut manifest_txt = String::new();
            zr.by_name("manifest.json").map_err(|e| e.to_string())?.read_to_string(&mut manifest_txt).map_err(|e| e.to_string())?;
            let mut state_txt = String::new();
            zr.by_name("state.json").map_err(|e| e.to_string())?.read_to_string(&mut state_txt).map_err(|e| e.to_string())?;
            let mut sv: Value = serde_json::from_str(&state_txt).map_err(|e| e.to_string())?;
            sv["work_orders"][0]["mct_status_id"] = json!(Uuid::new_v4());
            let new_state = serde_json::to_vec(&sv).map_err(|e| e.to_string())?;
            let new_sha = crate::services::state_backup::sha256_hex(&new_state);
            let mut mv: Value = serde_json::from_str(&manifest_txt).map_err(|e| e.to_string())?;
            mv["payload_sha256"] = json!(new_sha);
            let mut cur = std::io::Cursor::new(Vec::new());
            {
                let mut zw = zip::ZipWriter::new(&mut cur);
                let opts = zip::write::SimpleFileOptions::default();
                zw.start_file("manifest.json", opts).map_err(|e| e.to_string())?;
                zw.write_all(serde_json::to_string_pretty(&mv).unwrap().as_bytes()).map_err(|e| e.to_string())?;
                zw.start_file("state.json", opts).map_err(|e| e.to_string())?;
                zw.write_all(&new_state).map_err(|e| e.to_string())?;
                for i in 0..zr.len() {
                    let mut entry = zr.by_index(i).map_err(|e| e.to_string())?;
                    let ename = entry.name().map_err(|e| e.to_string())?.to_string();
                    if ename != "manifest.json" && ename != "state.json" {
                        let mut eb = Vec::new();
                        entry.read_to_end(&mut eb).map_err(|e| e.to_string())?;
                        zw.start_file(&ename, opts).map_err(|e| e.to_string())?;
                        zw.write_all(&eb).map_err(|e| e.to_string())?;
                    }
                }
                zw.finish().map_err(|e| e.to_string())?;
            }
            cur.into_inner()
        };
        let (st, _) = post_backup(
            dst_a_addr, &ck_a, &csrf_a, "/api/settings/backup/restore", &bad_fk_zip,
            &[
                ("restore_config", "false"),
                ("restore_users", "false"),
                ("restore_orders", "true"),
                ("restore_checklists", "false"),
                ("replace_existing_orders", "true"),
                ("confirm_password", dst_a_pw),
            ],
        )
        .await?;
        if st != StatusCode::BAD_REQUEST {
            return Err(format!("Caso 10 FK roto mid-TX debió dar 400, dio {}", st));
        }
        let wo_after_abort: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM work_orders").fetch_one(&dst_a_admin).await.map_err(|e| e.to_string())?;
        if wo_after_abort != 1 {
            return Err(format!("Caso 10 Rollback falló tras clear_operational_tables_tx: wo={}", wo_after_abort));
        }

        // 2.11 Restauración completa y repetida en dst_a
        for rep in 1..=2 {
            let (st, b) = post_backup(
                dst_a_addr, &ck_a, &csrf_a, "/api/settings/backup/restore", &full_v2_bytes,
                &[
                    ("restore_config", "true"),
                    ("restore_users", "true"),
                    ("restore_orders", "true"),
                    ("restore_checklists", "true"),
                    ("replace_existing_orders", "true"),
                    ("replace_existing_checklists", "true"),
                    ("confirm_password", dst_a_pw),
                ],
            )
            .await?;
            if st != StatusCode::OK {
                return Err(format!("Caso 11 Full+Repeat #{rep} falló: {} {}", st, b));
            }
        }
        let local_after_full: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE id = $1)")
            .bind(local_user_a)
            .fetch_one(&dst_a_admin)
            .await
            .map_err(|e| e.to_string())?;
        if local_after_full {
            return Err("Caso 11 Full replace debió limpiar usuario temporal no respaldado".to_string());
        }
        let me_r = client
            .get(format!("http://{}/api/auth/me", dst_a_addr))
            .header("Cookie", &ck_a)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if me_r.status() != StatusCode::OK {
            return Err(format!("Caso 11 sesión restaurador cayó tras full+repeat: {}", me_r.status()));
        }

        dst_a_srv.abort();
        dst_a_app.close().await;
        dst_a_admin.close().await;

        // ── 3) DST_B: work_orders = 0 PERO import_batches = 1
        let (dst_b_admin, dst_b_app) = init_isolated_db(&dst_b_db).await?;
        let dst_b_ger_role: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&dst_b_admin)
            .await
            .map_err(|e| e.to_string())?;
        let dst_b_pw = "DstAdminB#2026";
        let dst_b_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, email, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('DSTBADMIN', 'Admin B', 'dstb@jantrar.test', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password(dst_b_pw).map_err(|e| e.to_string())?)
        .bind(dst_b_ger_role)
        .fetch_one(&dst_b_admin)
        .await
        .map_err(|e| e.to_string())?;
        let aux_batch_id: Uuid = sqlx::query_scalar(
            "INSERT INTO import_batches (user_id, file_name, source_system, total_records, new_records, updated_records, error_count, status) VALUES ($1, 'aux_only.xlsx', 'MATSYS1', 5, 0, 0, 5, 'COMPLETED') RETURNING id",
        )
        .bind(dst_b_uid)
        .fetch_one(&dst_b_admin)
        .await
        .map_err(|e| e.to_string())?;

        let (dst_b_addr, dst_b_srv) = spawn_app_server(dst_b_app.clone()).await?;
        let (tok_b, _) = create_user_session(&dst_b_app, dst_b_uid, None)
            .await
            .map_err(|e| e.to_string())?;
        let (ck_b, csrf_b) = auth_hdrs(&tok_b);

        let (st_insp_b, body_insp_b) = post_backup(
            dst_b_addr, &ck_b, &csrf_b, "/api/settings/backup/inspect", &full_v2_bytes, &[],
        )
        .await?;
        if st_insp_b != StatusCode::OK {
            return Err(format!("Caso 12 inspect B falló: {} {}", st_insp_b, body_insp_b));
        }
        let insp_b_json: Value = serde_json::from_str(&body_insp_b).map_err(|e| e.to_string())?;
        if insp_b_json["target_current_counts"]["work_orders"].as_i64() != Some(0)
            || insp_b_json["target_current_counts"]["existing_aux_orders_count"].as_i64() != Some(1)
            || insp_b_json["can_replace_catalogs_cleanly"].as_bool() != Some(false)
        {
            return Err(format!("Caso 12 target_current_counts no reportó aux>0 con wo=0: {}", body_insp_b));
        }
        let (st_blk, _) = post_backup(
            dst_b_addr, &ck_b, &csrf_b, "/api/settings/backup/restore", &full_v2_bytes,
            &[
                ("restore_config", "false"),
                ("restore_users", "false"),
                ("restore_orders", "true"),
                ("restore_checklists", "false"),
                ("replace_existing_orders", "false"),
                ("confirm_password", dst_b_pw),
            ],
        )
        .await?;
        if st_blk != StatusCode::CONFLICT {
            return Err(format!("Caso 12 work_orders=0 + import_batches=1 debió dar 409, dio {}", st_blk));
        }
        let still_aux: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM import_batches WHERE id = $1)")
            .bind(aux_batch_id)
            .fetch_one(&dst_b_admin)
            .await
            .map_err(|e| e.to_string())?;
        if !still_aux {
            return Err("Caso 12 borró import_batches tras rechazo".to_string());
        }
        dst_b_srv.abort();
        dst_b_app.close().await;
        dst_b_admin.close().await;

        // ── 4) DST_C: Dependencias incompatibles, colisión correo selectivo y homónimo sin código
        let (dst_c_admin, dst_c_app) = init_isolated_db(&dst_c_db).await?;
        let dst_c_ger_role: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&dst_c_admin)
            .await
            .map_err(|e| e.to_string())?;
        let dst_c_pw = "DstAdminC#2026";
        let _dst_c_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, email, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('DSTCADMIN', 'Admin C', 'dstc@jantrar.test', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password(dst_c_pw).map_err(|e| e.to_string())?)
        .bind(dst_c_ger_role)
        .fetch_one(&dst_c_admin)
        .await
        .map_err(|e| e.to_string())?;

        let (dst_c_addr, dst_c_srv) = spawn_app_server(dst_c_app.clone()).await?;
        let (tok_c, _) = create_user_session(&dst_c_app, _dst_c_uid, None)
            .await
            .map_err(|e| e.to_string())?;
        let (ck_c, csrf_c) = auth_hdrs(&tok_c);

        for (lbl, rc, ru, ro, rch) in [
            ("orders sin catálogos", "false", "false", "true", "false"),
            ("users sin catálogos", "false", "true", "false", "false"),
            ("checklists sin catálogos", "false", "false", "false", "true"),
        ] {
            let (st, _) = post_backup(
                dst_c_addr, &ck_c, &csrf_c, "/api/settings/backup/restore", &full_v2_bytes,
                &[
                    ("restore_config", rc),
                    ("restore_users", ru),
                    ("restore_orders", ro),
                    ("restore_checklists", rch),
                    ("confirm_password", dst_c_pw),
                ],
            )
            .await?;
            if st != StatusCode::BAD_REQUEST {
                return Err(format!("Caso 13 {} debió dar 400, dio {}", lbl, st));
            }
        }

        // Restaurar config -> crear homónimo sin código + colisión correo selectivo -> 409 + rollback
        let (st, b) = post_backup(
            dst_c_addr, &ck_c, &csrf_c, "/api/settings/backup/restore", &full_v2_bytes,
            &[
                ("restore_config", "true"),
                ("restore_users", "false"),
                ("restore_orders", "false"),
                ("restore_checklists", "false"),
                ("confirm_password", dst_c_pw),
            ],
        )
        .await?;
        if st != StatusCode::OK {
            return Err(format!("Caso 14 prep config en C falló: {} {}", st, b));
        }
        let bmat1_c: Uuid = sqlx::query_scalar("SELECT id FROM bases WHERE code = 'BMAT1'").fetch_one(&dst_c_admin).await.map_err(|e| e.to_string())?;
        sqlx::query(
            "INSERT INTO users (username, full_name, email, password_hash, role_id, base_id, all_bases, all_systems, is_active, must_change_password) VALUES ('LOCALCOL', 'Colision Correo', 'matsup@jantrar.test', $1, $2, $3, FALSE, FALSE, TRUE, FALSE)",
        )
        .bind(hash_password("Collider#2026").map_err(|e| e.to_string())?)
        .bind(dst_c_ger_role)
        .bind(bmat1_c)
        .execute(&dst_c_admin)
        .await
        .map_err(|e| e.to_string())?;
        let (st_col, _) = post_backup(
            dst_c_addr, &ck_c, &csrf_c, "/api/settings/backup/restore", &full_v2_bytes,
            &[
                ("restore_config", "false"),
                ("restore_users", "true"),
                ("restore_orders", "false"),
                ("restore_checklists", "false"),
                ("confirm_password", dst_c_pw),
            ],
        )
        .await?;
        if st_col != StatusCode::CONFLICT {
            return Err(format!("Caso 14 colisión correo selectivo debió dar 409, dio {}", st_col));
        }

        sqlx::query(
            "INSERT INTO technicians (code, full_name, base_id, crew_role, is_active) VALUES (NULL, 'AUXILIAR HOMONIMO', $1, 'AUXILIAR', TRUE)",
        )
        .bind(bmat1_c)
        .execute(&dst_c_admin)
        .await
        .map_err(|e| e.to_string())?;
        let (st_amb, _) = post_backup(
            dst_c_addr, &ck_c, &csrf_c, "/api/settings/backup/restore", &full_v2_bytes,
            &[
                ("restore_config", "false"),
                ("restore_users", "false"),
                ("restore_orders", "false"),
                ("restore_checklists", "true"),
                ("confirm_password", dst_c_pw),
            ],
        )
        .await?;
        if st_amb != StatusCode::CONFLICT {
            return Err(format!("Caso 15 técnico homónimo ambiguo sin código debió dar 409, dio {}", st_amb));
        }

        dst_c_srv.abort();
        dst_c_app.close().await;
        dst_c_admin.close().await;

        Ok(())
    }
    .await;

    for dbn in [&src_db, &dst_a_db, &dst_b_db, &dst_c_db] {
        let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", dbn))
            .execute(&pool)
            .await;
    }

    role_guard.restore().await;
    if let Err(e) = res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn remediation_val05_pg_role_isolation_guard_and_rollback() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    // 1) Bloqueo preventivo por URL contra nombres operativos
    assert!(validate_isolated_test_db_url("postgres://u:p@localhost:5432/jantrar_dev").is_err());
    assert!(validate_isolated_test_db_url("postgres://u:p@localhost:5432/jantrar_prod").is_err());
    assert!(validate_isolated_test_db_url("postgres://u:p@localhost:5432/ordexa_prod").is_err());
    assert!(validate_isolated_test_db_url("postgres://u:p@localhost:55445/postgres").is_ok());

    let pool = connect_test_pool().await;
    assert!(ensure_isolated_pg_cluster(&pool).await.is_ok());

    // 2) Preparar estado previo conocido del rol jantrar_app (NOSUPERUSER + clave inicial)
    let _pre_lock = GLOBAL_PG_ROLE_MUTEX.lock().await;
    let init_pw = format!("Val05Init!{}", alpha_tag());
    sqlx::raw_sql(&format!(
        "DO $$ BEGIN IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'jantrar_app') THEN CREATE ROLE jantrar_app WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT PASSWORD '{p}'; ELSE ALTER ROLE jantrar_app WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT PASSWORD '{p}'; END IF; END $$;",
        p = init_pw.replace('\'', "''")
    ))
    .execute(&pool)
    .await
    .expect("preparar jantrar_app inicial");
    let orig_row: (bool, Option<String>) = sqlx::query_as(
        "SELECT rolsuper, rolpassword FROM pg_authid WHERE rolname = 'jantrar_app'",
    )
    .fetch_one(&pool)
    .await
    .expect("leer pg_authid inicial");
    assert!(!orig_row.0);
    drop(_pre_lock);

    // 3) Simular alteración severa + salida sin restore() explícito (Drop debe revertir exactamente)
    {
        let _guard = IsolatedPgRoleGuard::acquire(&pool, &["jantrar_app", "jantrar_migrator"]).await;
        sqlx::raw_sql("ALTER ROLE jantrar_app WITH SUPERUSER PASSWORD 'MutatedTmpPassword!99';")
            .execute(&pool)
            .await
            .expect("mutar rol durante prueba simulada");
        let during_super: bool =
            sqlx::query_scalar("SELECT rolsuper FROM pg_roles WHERE rolname = 'jantrar_app'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(during_super);
    }

    let restored_row: (bool, Option<String>) = sqlx::query_as(
        "SELECT rolsuper, rolpassword FROM pg_authid WHERE rolname = 'jantrar_app'",
    )
    .fetch_one(&pool)
    .await
    .expect("leer pg_authid restaurado tras Drop");
    assert_eq!(restored_row.0, orig_row.0, "Drop debió revertir NOSUPERUSER");
    assert_eq!(
        restored_row.1, orig_row.1,
        "Drop debió restaurar exactamente el verifier SCRAM previo"
    );

    // 4) Serialización mutua de tareas concurrentes sobre el mutex global de roles
    let active_workers = Arc::new(AtomicUsize::new(0));
    let overlap_detected = Arc::new(AtomicUsize::new(0));
    let aw1 = active_workers.clone();
    let od1 = overlap_detected.clone();
    let p1 = pool.clone();
    let t1 = tokio::spawn(async move {
        let g = IsolatedPgRoleGuard::acquire(&p1, &["jantrar_app"]).await;
        if aw1.fetch_add(1, Ordering::SeqCst) != 0 {
            od1.fetch_add(1, Ordering::SeqCst);
        }
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        aw1.fetch_sub(1, Ordering::SeqCst);
        g.restore().await;
    });
    let aw2 = active_workers.clone();
    let od2 = overlap_detected.clone();
    let p2 = pool.clone();
    let t2 = tokio::spawn(async move {
        let g = IsolatedPgRoleGuard::acquire(&p2, &["jantrar_app"]).await;
        if aw2.fetch_add(1, Ordering::SeqCst) != 0 {
            od2.fetch_add(1, Ordering::SeqCst);
        }
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        aw2.fetch_sub(1, Ordering::SeqCst);
        g.restore().await;
    });
    let _ = tokio::join!(t1, t2);
    assert_eq!(overlap_detected.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn remediation_val03_val04_target_fields_and_full_uncovered_routes_matrix() {
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::ERROR)
        .with_test_writer()
        .try_init();
    let pool = connect_test_pool().await;
    let role_guard = IsolatedPgRoleGuard::acquire(&pool, &["jantrar_app", "jantrar_migrator"]).await;
    let tag = alpha_tag();

    let base_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL requerida");
    let iso_db = format!("ordexa_val03_{}", tag.to_lowercase());
    sqlx::query(&format!("CREATE DATABASE \"{}\"", iso_db))
        .execute(&pool)
        .await
        .expect("crear BD aislada VAL-03");

    let mut admin_u = url::Url::parse(&base_url).expect("URL Postgres válida");
    admin_u.set_path(&format!("/{}", iso_db));
    let mut app_u = admin_u.clone();
    let app_pw = format!("Val03App!{}", tag);

    let res: Result<(), String> = async {
        let admin_pool = create_pool(admin_u.as_str()).await.map_err(|e| e.to_string())?;
        run_migrations(&admin_pool).await.map_err(|e| e.to_string())?;
        sqlx::raw_sql(include_str!("../scripts/harden_pg_roles_and_audit.sql"))
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::raw_sql(&format!("ALTER ROLE jantrar_app WITH PASSWORD '{}';", app_pw.replace('\'', "''")))
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;

        let _ = app_u.set_username("jantrar_app");
        let _ = app_u.set_password(Some(&app_pw));
        let app_pool = create_pool(app_u.as_str()).await.map_err(|e| e.to_string())?;

        // Router principal bajo jantrar_app con trusted proxy loopback (VAL-04 + VAL-03)
        let mut cfg = Config::from_env();
        cfg.cookie_secure = false;
        cfg.trust_proxy_headers = true;
        cfg.trusted_proxy_ips = vec![std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)];
        let router = crate::build_app_router(Some(Arc::new(app_pool.clone())), cfg.clone())
            .map_err(|e| e.to_string())?;
        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let srv_handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()).await;
        });

        let client = reqwest::Client::new();
        let base_http = format!("http://{}", addr);

        // A) Bootstrap limpio (/api/auth/bootstrap-status + /api/auth/bootstrap)
        let bs0: Value = client
            .get(format!("{}/api/auth/bootstrap-status", base_http))
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        if bs0["needs_setup"].as_bool() != Some(true) {
            return Err(format!("bootstrap-status esperado true en BD nueva: {}", bs0));
        }

        let boot_pw = "ClaveOrdexaSegura#2026";
        let boot_resp = client
            .post(format!("{}/api/auth/bootstrap", base_http))
            .header("x-forwarded-proto", "https")
            .json(&json!({
                "username": "BOOTGER",
                "full_name": "Gerente Bootstrap",
                "email": "bootger@jantrar.test",
                "password": boot_pw
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if boot_resp.status() != StatusCode::OK {
            let st = boot_resp.status();
            let b = boot_resp.text().await.unwrap_or_default();
            return Err(format!("POST /api/auth/bootstrap falló: {} {}", st, b));
        }
        // VAL-04: verificar Set-Cookie ; Secure emitido detrás de proxy HTTPS confiable
        let set_cookies: Vec<String> = boot_resp
            .headers()
            .get_all(axum::http::header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok().map(|s| s.to_string()))
            .collect();
        if !set_cookies.iter().any(|c| c.contains("; Secure")) || boot_resp.headers().get(axum::http::header::STRICT_TRANSPORT_SECURITY).is_none() {
            return Err(format!("VAL-04 detrás de proxy confiable debió emitir Secure y HSTS: {:?}", set_cookies));
        }
        let bs1: Value = client
            .get(format!("{}/api/auth/bootstrap-status", base_http))
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        if bs1["needs_setup"].as_bool() != Some(false) {
            return Err(format!("bootstrap-status debía cambiar a false: {}", bs1));
        }
        let boot_dup = client
            .post(format!("{}/api/auth/bootstrap", base_http))
            .json(&json!({ "username": "OTROGER", "full_name": "Otro", "password": boot_pw }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if boot_dup.status().is_success() {
            return Err("Segundo /api/auth/bootstrap debió rechazarse".to_string());
        }

        // Sesiones reales: Gerente, Básico (solo can_view_orders) y Lector Gobernanza (can_view_governance)
        let boot_ger_id: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE username = 'BOOTGER'")
            .fetch_one(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        let base_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ('BASE_V3', 'Base HTTP V3', TRUE) RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let sys_id: Uuid = sqlx::query_scalar(
            "INSERT INTO external_systems (code, name, is_active) VALUES ('JIREH_SPS', 'Sistema V3', TRUE) ON CONFLICT (code) DO UPDATE SET name = EXCLUDED.name RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let basic_role_id: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, hierarchy_rank, is_active, permissions) VALUES ('VAL03_BASIC', 'Basico V03', 1, TRUE, '{\"can_view_orders\":true,\"can_view_governance\":false,\"can_manage_governance\":false}') RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let basic_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, base_id, all_bases, all_systems, is_active, must_change_password) VALUES ('BASICVTHREE', 'Basico V3', $1, $2, $3, FALSE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password("BasicV3#2026").map_err(|e| e.to_string())?)
        .bind(basic_role_id)
        .bind(base_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2)")
            .bind(basic_uid)
            .bind(base_id)
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;

        let gov_role_id: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, hierarchy_rank, is_active, permissions) VALUES ('VAL03_GOV', 'Lector Gov V03', 2, TRUE, '{\"can_view_orders\":false,\"can_view_governance\":true,\"can_manage_governance\":false}') RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let gov_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('GOVVIEWTHREE', 'Lector Gov', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password("GovView3#2026").map_err(|e| e.to_string())?)
        .bind(gov_role_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let auth_hdrs = |tok: &str| -> (String, String) {
            let csrf = derive_csrf_token(tok);
            (
                format!("{}={}; {}={}", SESSION_COOKIE_NAME, tok, CSRF_COOKIE_NAME, csrf),
                csrf,
            )
        };
        let (tok_ger, _) = create_user_session(&app_pool, boot_ger_id, None).await.map_err(|e| e.to_string())?;
        let (tok_basic, _) = create_user_session(&app_pool, basic_uid, None).await.map_err(|e| e.to_string())?;
        let (tok_gov, _) = create_user_session(&app_pool, gov_uid, None).await.map_err(|e| e.to_string())?;
        let (ck_ger, csrf_ger) = auth_hdrs(&tok_ger);
        let (ck_basic, csrf_basic) = auth_hdrs(&tok_basic);
        let (ck_gov, _csrf_gov) = auth_hdrs(&tok_gov);

        // B) VAL-03 strict RBAC en GET /api/systems/target-fields
        let tf_unauth = client.get(format!("{}/api/systems/target-fields", base_http)).send().await.map_err(|e| e.to_string())?;
        if tf_unauth.status() != StatusCode::UNAUTHORIZED {
            return Err(format!("target-fields sin auth esperado 401, dio {}", tf_unauth.status()));
        }
        let tf_basic = client
            .get(format!("{}/api/systems/target-fields", base_http))
            .header("Cookie", &ck_basic)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if tf_basic.status() != StatusCode::FORBIDDEN {
            return Err(format!("VAL-03: usuario básico sin Gobernanza debió recibir 403 en target-fields, dio {}", tf_basic.status()));
        }
        for (lbl, ck) in [("gov_viewer", &ck_gov), ("gerente", &ck_ger)] {
            let tf_ok = client
                .get(format!("{}/api/systems/target-fields", base_http))
                .header("Cookie", ck)
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if tf_ok.status() != StatusCode::OK {
                return Err(format!("target-fields {} debió dar 200, dio {}", lbl, tf_ok.status()));
            }
            let body_txt = tf_ok.text().await.map_err(|e| e.to_string())?;
            if !body_txt.contains("customer_code") {
                return Err(format!("target-fields sin campo estándar: {}", body_txt));
            }
        }

        // C) VAL-04 CSRF Origin + HSTS desde IP no confiable vs confiable en router separado
        let mut untrusted_cfg = cfg.clone();
        untrusted_cfg.trusted_proxy_ips = vec![std::net::IpAddr::V4(std::net::Ipv4Addr::new(10, 88, 88, 88))];
        let untrusted_addr = spawn_test_server_opt(Some(Arc::new(app_pool.clone())), untrusted_cfg).await;
        let csrf_spoof = client
            .put(format!("http://{}/api/priorities/1", untrusted_addr))
            .header("Cookie", &ck_ger)
            .header("X-CSRF-Token", &csrf_ger)
            .header("Host", format!("127.0.0.1:{}", untrusted_addr.port()))
            .header("x-forwarded-proto", "https")
            .header("Origin", format!("https://127.0.0.1:{}", untrusted_addr.port()))
            .json(&json!({ "name": "Critica Spoof", "color_hex": "#ff0000" }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if csrf_spoof.status() != StatusCode::FORBIDDEN || csrf_spoof.headers().get(axum::http::header::STRICT_TRANSPORT_SECURITY).is_some() {
            return Err(format!("VAL-04 spoof desde proxy no confiable debió dar 403 sin HSTS, dio {}", csrf_spoof.status()));
        }

        // Helper para invocar rutas y afirmar ausencia de 5xx
        let expect_ok = |lbl: &str, r: reqwest::Response| {
            let lbl = lbl.to_string();
            async move {
                let st = r.status();
                let bytes = r.bytes().await.map_err(|e| e.to_string())?;
                if !st.is_success() {
                    return Err(format!("{} falló con {} body={}", lbl, st, String::from_utf8_lossy(&bytes)));
                }
                Ok::<Vec<u8>, String>(bytes.to_vec())
            }
        };

        // D) Gobernanza: /api/systems/{id}/mappings, detect-headers, SLA, priorities, warranty-rules, branding logos deactivate/image
        let xlsx_hdrs = build_minimal_xlsx(&[vec!["COD_CLI", "CLIENTE", "TIPO", "ESTADO"]]);
        let (hdr_ct, hdr_body) = build_multipart_excel("file", "cols.xlsx", &xlsx_hdrs, None);
        let det = client
            .post(format!("{}/api/systems/detect-headers", base_http))
            .header("Cookie", &ck_ger)
            .header("X-CSRF-Token", &csrf_ger)
            .header("Content-Type", hdr_ct)
            .body(hdr_body)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        expect_ok("POST /api/systems/detect-headers", det).await?;

        expect_ok(
            "POST /api/systems/{id}/mappings",
            client
                .post(format!("{}/api/systems/{}/mappings", base_http, sys_id))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({
                    "mappings": [{ "source_column_name": "COD_CLI", "target_field_key": "customer_code", "is_required": true }],
                    "detected_headers": ["COD_CLI", "CLIENTE"]
                }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "GET /api/systems/{id}/mappings",
            client.get(format!("{}/api/systems/{}/mappings", base_http, sys_id)).header("Cookie", &ck_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;

        expect_ok(
            "GET /api/settings/sla",
            client.get(format!("{}/api/settings/sla", base_http)).header("Cookie", &ck_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "PUT /api/settings/sla",
            client
                .put(format!("{}/api/settings/sla", base_http))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "green_max_days": 3, "yellow_max_days": 7, "red_min_days": 8, "enabled_tabs": ["ABIERTA", "ASIGNADA", "EJECUTADA", "ANULADA"] }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;

        expect_ok(
            "GET /api/priorities",
            client.get(format!("{}/api/priorities", base_http)).header("Cookie", &ck_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "PUT /api/priorities/{level}",
            client
                .put(format!("{}/api/priorities/1", base_http))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "name": "Normal V3", "color_hex": "#3b82f6" }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;

        sqlx::query(
            "INSERT INTO operation_subcategories (code, name, color) VALUES ('COV_A', 'Cov A', '#10b981'), ('COV_B', 'Cov B', '#3b82f6') ON CONFLICT DO NOTHING",
        )
        .execute(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let scheme_resp = expect_ok(
            "POST /api/settings/warranty-rules/schemes",
            client
                .post(format!("{}/api/settings/warranty-rules/schemes", base_http))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "from_category_code": "COV_A", "to_category_code": "COV_B", "custom_max_days": 45, "require_executed_previous": true, "priority_order": 1, "is_active": true }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        let scheme_v: Value = serde_json::from_slice(&scheme_resp).map_err(|e| e.to_string())?;
        let scheme_id = scheme_v["rules"]
            .as_array()
            .and_then(|a| {
                a.iter()
                    .find(|x| x["from_category_code"] == "COV_A" && x["to_category_code"] == "COV_B")
            })
            .and_then(|x| x["id"].as_str())
            .ok_or("missing rule id")?
            .to_string();
        expect_ok(
            "PUT /api/settings/warranty-rules/schemes/{id}",
            client
                .put(format!("{}/api/settings/warranty-rules/schemes/{}", base_http, scheme_id))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "from_category_code": "COV_A", "to_category_code": "COV_B", "custom_max_days": 60, "require_executed_previous": true, "priority_order": 1, "is_active": true }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "DELETE /api/settings/warranty-rules/schemes/{id}",
            client
                .delete(format!("{}/api/settings/warranty-rules/schemes/{}", base_http, scheme_id))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;

        let logo_id: Uuid = sqlx::query_scalar(
            "INSERT INTO brand_logos (name, mime_type, width_px, height_px, file_size_bytes, image_data, icon_192_data, icon_maskable_512_data, sha256_hex, is_active) VALUES ('http_cov.png', 'image/png', 512, 512, $1, $2, $3, $4, $5, TRUE) RETURNING id",
        )
        .bind(include_bytes!("../assets/ordexa-icon-512.png").len() as i32)
        .bind(include_bytes!("../assets/ordexa-icon-512.png").as_slice())
        .bind(include_bytes!("../assets/ordexa-icon-192.png").as_slice())
        .bind(include_bytes!("../assets/ordexa-icon-maskable-512.png").as_slice())
        .bind(crate::services::state_backup::sha256_hex(include_bytes!("../assets/ordexa-icon-512.png")))
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        expect_ok(
            "GET /api/branding/logos/{id}/image",
            client.get(format!("{}/api/branding/logos/{}/image", base_http, logo_id)).header("Cookie", &ck_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "POST /api/branding/logos/deactivate",
            client.post(format!("{}/api/branding/logos/deactivate", base_http)).header("Cookie", &ck_ger).header("X-CSRF-Token", &csrf_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;

        // E) Catálogos: jireh base unlink, status-mappings + jantrar-statuses PUT/DELETE, companies rules, order-types
        let jbm_id: Uuid = sqlx::query_scalar(
            "INSERT INTO jireh_base_mappings (jireh_branch_name, base_id, source_system) VALUES ('BRANCH V03', $1, 'JIREH_SPS') RETURNING id",
        )
        .bind(base_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        expect_ok(
            "POST /api/bases/jireh-mappings/{id}/unlink",
            client.post(format!("{}/api/bases/jireh-mappings/{}/unlink", base_http, jbm_id)).header("Cookie", &ck_ger).header("X-CSRF-Token", &csrf_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;

        let jos_bytes = expect_ok(
            "POST /api/jantrar-statuses",
            client
                .post(format!("{}/api/jantrar-statuses", base_http))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "name": "ESTADO_COV_V3", "target_tab": "ABIERTA", "color_hex": "#22c55e" }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        let jos_id = serde_json::from_slice::<Value>(&jos_bytes).map_err(|e| e.to_string())?["id"].as_str().ok_or("missing jos id")?.to_string();
        expect_ok(
            "PUT /api/jantrar-statuses/{id}",
            client
                .put(format!("{}/api/jantrar-statuses/{}", base_http, jos_id))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "name": "ESTADO_COV_V3_MOD" }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;

        expect_ok(
            "POST /api/status-mappings",
            client
                .post(format!("{}/api/status-mappings", base_http))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "source_system": "JIREH_SPS", "external_status_name": "EST_EXT_V3", "jantrar_status_id": jos_id }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        let sm_list_bytes = expect_ok(
            "GET /api/status-mappings",
            client.get(format!("{}/api/status-mappings", base_http)).header("Cookie", &ck_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;
        let sm_id = serde_json::from_slice::<Vec<Value>>(&sm_list_bytes)
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|v| v["external_status_name"] == "EST_EXT_V3")
            .and_then(|v| v["id"].as_str().map(|s| s.to_string()))
            .ok_or("missing sm id in GET /api/status-mappings")?;
        expect_ok(
            "DELETE /api/status-mappings/{id}",
            client.delete(format!("{}/api/status-mappings/{}", base_http, sm_id)).header("Cookie", &ck_ger).header("X-CSRF-Token", &csrf_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "POST /api/status-mappings/purge-unused",
            client.post(format!("{}/api/status-mappings/purge-unused", base_http)).header("Cookie", &ck_ger).header("X-CSRF-Token", &csrf_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "DELETE /api/jantrar-statuses/{id}",
            client.delete(format!("{}/api/jantrar-statuses/{}", base_http, jos_id)).header("Cookie", &ck_ger).header("X-CSRF-Token", &csrf_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;

        let comp_id: Uuid = sqlx::query_scalar("INSERT INTO contractors (name, is_active, default_daily_limit) VALUES ('COMP_V3', TRUE, 7) RETURNING id")
            .fetch_one(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        expect_ok(
            "PUT /api/companies/{id}/rules",
            client
                .put(format!("{}/api/companies/{}/rules", base_http, comp_id))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "allow_mixed_categories": false, "allow_mct_exceptions": true, "default_daily_limit": 9, "category_limits": [] }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;

        let ot_bytes = expect_ok(
            "POST /api/order-types/enable-by-name",
            client
                .post(format!("{}/api/order-types/enable-by-name", base_http))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "name": "TIPO_COV_V3", "is_ense_applicable": true }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        let ot_id = serde_json::from_slice::<Value>(&ot_bytes).map_err(|e| e.to_string())?["id"].as_str().ok_or("missing ot id")?.to_string();
        expect_ok(
            "PUT /api/order-types/{id}/category",
            client
                .put(format!("{}/api/order-types/{}/category", base_http, ot_id))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "category": "INSTALACION" }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "PUT /api/order-types/{id}/unified-type",
            client
                .put(format!("{}/api/order-types/{}/unified-type", base_http, ot_id))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "unified_type_name": "INSTALACION V3" }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "POST /api/order-types/batch-delete",
            client
                .post(format!("{}/api/order-types/batch-delete", base_http))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "ids": [ot_id] }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "POST /api/order-types/purge-unused",
            client.post(format!("{}/api/order-types/purge-unused", base_http)).header("Cookie", &ck_ger).header("X-CSRF-Token", &csrf_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;

        // F) Técnicos + Sectores KML + Mapa + Órdenes sweeps/alerts/outside/mct/priority/warranty/logs/summary + Dashboard shortage/oldest/export-excel
        let tech_id: Uuid = sqlx::query_scalar(
            "INSERT INTO technicians (code, full_name, base_id, contractor_id, crew_role, is_active) VALUES ('T_COV3', 'TECNICO COV V3', $1, $2, 'LIDER', TRUE) RETURNING id",
        )
        .bind(base_id)
        .bind(comp_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        expect_ok(
            "GET /api/technicians/daily-availability",
            client.get(format!("{}/api/technicians/daily-availability?date=2026-12-20", base_http)).header("Cookie", &ck_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "PUT /api/technicians/{id}/daily-role",
            client
                .put(format!("{}/api/technicians/{}/daily-role", base_http, tech_id))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "work_date": "2026-12-20", "category_code": "INSTALACION" }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "GET /api/technicians/{id}/orders",
            client.get(format!("{}/api/technicians/{}/orders", base_http, tech_id)).header("Cookie", &ck_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;

        let kml_data = br#"<?xml version="1.0" encoding="UTF-8"?><kml xmlns="http://www.opengis.net/kml/2.2"><Document><Placemark><name>SECTOR KML V3</name><Polygon><outerBoundaryIs><LinearRing><coordinates>-88.05,15.50,0 -88.00,15.50,0 -88.00,15.55,0 -88.05,15.55,0 -88.05,15.50,0</coordinates></LinearRing></outerBoundaryIs></Polygon></Placemark></Document></kml>"#;
        let kml_boundary = "----OrdexaKmlBoundaryV3";
        let mut kml_body = Vec::new();
        kml_body.extend_from_slice(format!("--{}\r\nContent-Disposition: form-data; name=\"default_base_id\"\r\n\r\n{}\r\n", kml_boundary, base_id).as_bytes());
        kml_body.extend_from_slice(format!("--{}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"sectores.kml\"\r\nContent-Type: application/vnd.google-earth.kml+xml\r\n\r\n", kml_boundary).as_bytes());
        kml_body.extend_from_slice(kml_data);
        kml_body.extend_from_slice(format!("\r\n--{}--\r\n", kml_boundary).as_bytes());
        expect_ok(
            "POST /api/sectors/import-kml",
            client
                .post(format!("{}/api/sectors/import-kml", base_http))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .header("Content-Type", format!("multipart/form-data; boundary={}", kml_boundary))
                .body(kml_body)
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        let sec_id: Uuid = sqlx::query_scalar("SELECT id FROM sectors WHERE name = 'SECTOR KML V3' LIMIT 1")
            .fetch_one(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        expect_ok(
            "GET /api/sectors/docs-kml-files",
            client.get(format!("{}/api/sectors/docs-kml-files", base_http)).header("Cookie", &ck_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;
        let bad_kml_path = client
            .post(format!("{}/api/sectors/import-docs-kml", base_http))
            .header("Cookie", &ck_ger)
            .header("X-CSRF-Token", &csrf_ger)
            .json(&json!({ "filename": "../escape.kml" }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if bad_kml_path.status().is_server_error() || bad_kml_path.status().is_success() {
            return Err(format!("import-docs-kml path traversal esperado 400/404, dio {}", bad_kml_path.status()));
        }
        expect_ok(
            "PUT /api/sectors/{id}/geometry",
            client
                .put(format!("{}/api/sectors/{}/geometry", base_http, sec_id))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "color_hex": "#10b981", "fill_opacity": 0.35 }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "POST /api/sectors/jireh-mappings/batch",
            client
                .post(format!("{}/api/sectors/jireh-mappings/batch", base_http))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "colonia_names": ["COLONIA KML TEST"], "sector_id": sec_id }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "POST /api/map/recalculate-sectors",
            client.post(format!("{}/api/map/recalculate-sectors", base_http)).header("Cookie", &ck_ger).header("X-CSRF-Token", &csrf_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;

        let mct_code: String = sqlx::query_scalar("SELECT code FROM mct_tracking_statuses ORDER BY sort_order LIMIT 1")
            .fetch_one(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        let wo_id: Uuid = sqlx::query_scalar(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, sector, colonia, order_type, source_system, scheduled_date, scheduled_technician_id, resolved_tab, priority_level, is_excluded_from_ense, jireh_sucursal, version) VALUES ('V3CL1', '000991', 'Cliente V3', $1, 'SECTOR KML V3', 'COLONIA KML TEST', 'GARANTIA', 'JIREH_SPS', DATE '2026-12-20', $2, 'ABIERTA', 2, TRUE, 'Base Test', 1) RETURNING id",
        )
        .bind(base_id)
        .bind(tech_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        expect_ok(
            "GET /api/orders/last-sweep",
            client.get(format!("{}/api/orders/last-sweep", base_http)).header("Cookie", &ck_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "GET /api/orders/sweeps-by-system",
            client.get(format!("{}/api/orders/sweeps-by-system", base_http)).header("Cookie", &ck_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "GET /api/orders/mct-alerts",
            client.get(format!("{}/api/orders/mct-alerts", base_http)).header("Cookie", &ck_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "PUT /api/orders/{id}/mct-status",
            client
                .put(format!("{}/api/orders/{}/mct-status", base_http, wo_id))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "mct_status_code": mct_code, "notes": "Estado HTTP V3", "expected_version": 1 }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "PUT /api/orders/{id}/priority",
            client
                .put(format!("{}/api/orders/{}/priority", base_http, wo_id))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "priority_level": 3, "notes": "Prioridad HTTP V3", "expected_version": 2 }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "PUT /api/orders/{id}/warranty-audit",
            client
                .put(format!("{}/api/orders/{}/warranty-audit", base_http, wo_id))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "audit_status": "CONFIRMADA", "notes": "Garantia HTTP V3", "expected_version": 3 }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "GET /api/orders/{id}/logs",
            client.get(format!("{}/api/orders/{}/logs", base_http, wo_id)).header("Cookie", &ck_basic).send().await.map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "GET /api/orders/{id}/summary",
            client.get(format!("{}/api/orders/{}/summary", base_http, wo_id)).header("Cookie", &ck_basic).send().await.map_err(|e| e.to_string())?,
        )
        .await?;

        let wo_ver_app: i32 = sqlx::query_scalar("SELECT version FROM work_orders WHERE id = $1")
            .bind(wo_id)
            .fetch_one(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        let req_batch = Uuid::new_v4();
        let req_approve_id: Uuid = sqlx::query_scalar(
            "INSERT INTO outside_ense_requests (batch_id, work_order_id, requested_by_user_id, request_reason, status) VALUES ($1, $2, $3, 'Aprobar', 'PENDING') RETURNING id",
        )
        .bind(req_batch)
        .bind(wo_id)
        .bind(basic_uid)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        expect_ok(
            "POST /api/orders/outside-ense-requests/{id}/approve",
            client
                .post(format!("{}/api/orders/outside-ense-requests/{}/approve", base_http, req_approve_id))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "note": "Aprobado HTTP", "expected_order_version": wo_ver_app }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        let wo_rej_id: Uuid = sqlx::query_scalar(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, sector, colonia, order_type, source_system, scheduled_date, scheduled_technician_id, resolved_tab, priority_level, is_excluded_from_ense, jireh_sucursal, version) VALUES ('V3CL2', '000992', 'Cliente V3 Rej', $1, 'SECTOR KML V3', 'COLONIA KML TEST', 'GARANTIA', 'JIREH_SPS', DATE '2026-12-20', $2, 'ABIERTA', 2, TRUE, 'Base Test', 1) RETURNING id",
        )
        .bind(base_id)
        .bind(tech_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let req_reject_id: Uuid = sqlx::query_scalar(
            "INSERT INTO outside_ense_requests (batch_id, work_order_id, requested_by_user_id, request_reason, status) VALUES ($1, $2, $3, 'Rechazar', 'PENDING') RETURNING id",
        )
        .bind(req_batch)
        .bind(wo_rej_id)
        .bind(basic_uid)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        expect_ok(
            "POST /api/orders/outside-ense-requests/{id}/reject",
            client
                .post(format!("{}/api/orders/outside-ense-requests/{}/reject", base_http, req_reject_id))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "note": "Rechazado HTTP", "expected_order_version": 1 }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        let req_cancel_id: Uuid = sqlx::query_scalar(
            "INSERT INTO outside_ense_requests (batch_id, work_order_id, requested_by_user_id, request_reason, status) VALUES ($1, $2, $3, 'Cancelar', 'PENDING') RETURNING id",
        )
        .bind(req_batch)
        .bind(wo_id)
        .bind(basic_uid)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        expect_ok(
            "POST /api/orders/outside-ense-requests/{id}/cancel",
            client
                .post(format!("{}/api/orders/outside-ense-requests/{}/cancel", base_http, req_cancel_id))
                .header("Cookie", &ck_basic)
                .header("X-CSRF-Token", &csrf_basic)
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "POST /api/orders/outside-ense-requests/acknowledge",
            client
                .post(format!("{}/api/orders/outside-ense-requests/acknowledge", base_http))
                .header("Cookie", &ck_basic)
                .header("X-CSRF-Token", &csrf_basic)
                .json(&json!({ "request_ids": [req_approve_id] }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;

        expect_ok(
            "GET /api/dashboard/top-oldest-orders",
            client.get(format!("{}/api/dashboard/top-oldest-orders", base_http)).header("Cookie", &ck_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;
        sqlx::query(
            "INSERT INTO work_orders (customer_code, sequential, customer_name, base_id, sector, colonia, order_type, source_system, scheduled_date, scheduled_technician_id, resolved_tab, priority_level, is_excluded_from_ense, counts_toward_quota, jireh_sucursal, version) VALUES ('V3CL_SHORT', '000995', 'Cliente Shortage', $1, 'SECTOR KML V3', 'COLONIA KML TEST', 'INSTALACION', 'JIREH_SPS', DATE '2026-12-20', $2, 'ASIGNADA', 1, FALSE, TRUE, 'Base Test', 1)",
        )
        .bind(base_id)
        .bind(tech_id)
        .execute(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        expect_ok(
            "PUT /api/dashboard/technician-day-shortage",
            client
                .put(format!("{}/api/dashboard/technician-day-shortage", base_http))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "technician_id": tech_id, "work_date": "2026-12-20", "justified": true, "note": "Justificado HTTP V3" }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        let dash_xlsx = expect_ok(
            "GET /api/dashboard/export-excel",
            client.get(format!("{}/api/dashboard/export-excel", base_http)).header("Cookie", &ck_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;
        if !dash_xlsx.starts_with(b"PK\x03\x04") {
            return Err("Dashboard export-excel no devolvió XLSX válido".to_string());
        }

        // G) Checklists CRUD completo (audit-types PUT/DELETE, templates PUT/DELETE/categories, items PUT/DELETE, inspections save/request-reopen/review-reopen/export-excel)
        let at_bytes = expect_ok(
            "POST /api/checklists/audit-types",
            client
                .post(format!("{}/api/checklists/audit-types", base_http))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "name": "Tipo Aud HTTP V3", "color": "#8b5cf6" }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        let at_id = serde_json::from_slice::<Value>(&at_bytes).map_err(|e| e.to_string())?["id"].as_str().ok_or("missing at id")?.to_string();
        expect_ok(
            "PUT /api/checklists/audit-types/{id}",
            client
                .put(format!("{}/api/checklists/audit-types/{}", base_http, at_id))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "name": "Tipo Aud HTTP V3 Ed", "color": "#ec4899" }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;

        let tpl_bytes = expect_ok(
            "POST /api/checklists/templates",
            client
                .post(format!("{}/api/checklists/templates", base_http))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "audit_type_id": at_id, "name": "Plantilla HTTP V3", "pass_score_pct": 80, "max_photos": 5 }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        let tpl_id = serde_json::from_slice::<Value>(&tpl_bytes).map_err(|e| e.to_string())?["id"].as_str().ok_or("missing tpl id")?.to_string();
        expect_ok(
            "PUT /api/checklists/templates/{id}",
            client
                .put(format!("{}/api/checklists/templates/{}", base_http, tpl_id))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "audit_type_id": at_id, "name": "Plantilla HTTP V3 Mod", "pass_score_pct": 85 }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        let cat_bytes = expect_ok(
            "POST /api/checklists/templates/{id}/categories",
            client
                .post(format!("{}/api/checklists/templates/{}/categories", base_http, tpl_id))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "name": "Cat V3", "sort_order": 1 }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        let cat_v: Value = serde_json::from_slice(&cat_bytes).map_err(|e| e.to_string())?;
        let cat_id = cat_v["categories"]
            .as_array()
            .and_then(|arr| arr.iter().find(|c| c["name"] == "Cat V3"))
            .and_then(|c| c["id"].as_str())
            .ok_or("missing cat id in template view")?
            .to_string();
        let item_bytes = expect_ok(
            "POST /api/checklists/categories/{id}/items",
            client
                .post(format!("{}/api/checklists/categories/{}/items", base_http, cat_id))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "label": "Item V3", "points": 100 }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        let item_v: Value = serde_json::from_slice(&item_bytes).map_err(|e| e.to_string())?;
        let item_id = item_v["categories"]
            .as_array()
            .and_then(|cats| cats.iter().find(|c| c["id"].as_str() == Some(&cat_id)))
            .and_then(|c| c["items"].as_array())
            .and_then(|items| items.iter().find(|i| i["label"] == "Item V3"))
            .and_then(|i| i["id"].as_str())
            .ok_or("missing item id in template view")?
            .to_string();
        expect_ok(
            "PUT /api/checklists/items/{id}",
            client
                .put(format!("{}/api/checklists/items/{}", base_http, item_id))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "label": "Item V3 Editado", "points": 100 }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;

        let start_bytes = expect_ok(
            "POST /api/checklists/inspections/start",
            client
                .post(format!("{}/api/checklists/inspections/start", base_http))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "template_id": tpl_id, "technician_id": tech_id, "base_id": base_id, "inspection_date": "2026-12-21" }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        let start_v: Value = serde_json::from_slice(&start_bytes).map_err(|e| e.to_string())?;
        let insp_id = start_v["inspection"]["id"]
            .as_str()
            .ok_or("missing insp id")?
            .to_string();
        let start_ver = start_v["inspection"]["version"].as_i64().unwrap_or(1);
        let save_boundary = "----OrdexaChkSaveV3";
        let save_payload = json!({
            "answers": [{ "item_id": item_id, "state": "pass", "note": "Todo bien" }],
            "conclude": true,
            "expected_version": start_ver
        })
        .to_string();
        let save_body = format!(
            "--{b}\r\nContent-Disposition: form-data; name=\"payload\"\r\n\r\n{p}\r\n--{b}--\r\n",
            b = save_boundary,
            p = save_payload
        );
        let save_bytes = expect_ok(
            "POST /api/checklists/inspections/{id}/save",
            client
                .post(format!("{}/api/checklists/inspections/{}/save", base_http, insp_id))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .header("Content-Type", format!("multipart/form-data; boundary={}", save_boundary))
                .body(save_body)
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        let v_after_save = serde_json::from_slice::<Value>(&save_bytes).map_err(|e| e.to_string())?["inspection"]["version"]
            .as_i64()
            .ok_or("missing version after save")?;
        let chk_xlsx = expect_ok(
            "GET /api/checklists/inspections/{id}/export-excel",
            client.get(format!("{}/api/checklists/inspections/{}/export-excel", base_http, insp_id)).header("Cookie", &ck_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;
        if !chk_xlsx.starts_with(b"PK\x03\x04") {
            return Err("Checklist inspection export-excel no devolvió XLSX válido".to_string());
        }
        let req_reopen_ger = client
            .post(format!("{}/api/checklists/inspections/{}/request-reopen", base_http, insp_id))
            .header("Cookie", &ck_ger)
            .header("X-CSRF-Token", &csrf_ger)
            .json(&json!({ "reason": "Reabrir HTTP V3", "expected_version": v_after_save }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if req_reopen_ger.status() != StatusCode::BAD_REQUEST {
            return Err(format!("request-reopen por Gerencia con permiso directo debió dar 400, dio {}", req_reopen_ger.status()));
        }
        expect_ok(
            "POST /api/checklists/inspections/{id}/review-reopen (directo)",
            client
                .post(format!("{}/api/checklists/inspections/{}/review-reopen", base_http, insp_id))
                .header("Cookie", &ck_ger)
                .header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "decision": "APPROVE", "note": "Aprobada reapertura directa", "expected_version": v_after_save }))
                .send()
                .await
                .map_err(|e| e.to_string())?,
        )
        .await?;
        let chk_xlsx_reopened = client
            .get(format!("{}/api/checklists/inspections/{}/export-excel", base_http, insp_id))
            .header("Cookie", &ck_ger)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if chk_xlsx_reopened.status() != StatusCode::CONFLICT {
            return Err(format!("export-excel tras reapertura esperado 409, dio {}", chk_xlsx_reopened.status()));
        }

        expect_ok(
            "DELETE /api/checklists/items/{id}",
            client.delete(format!("{}/api/checklists/items/{}", base_http, item_id)).header("Cookie", &ck_ger).header("X-CSRF-Token", &csrf_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;
        // Crear plantilla e audit-type temporal libre de inspecciones para validar DELETE limpio
        let at_del_bytes = expect_ok(
            "POST /api/checklists/audit-types (temp)",
            client.post(format!("{}/api/checklists/audit-types", base_http)).header("Cookie", &ck_ger).header("X-CSRF-Token", &csrf_ger).json(&json!({ "name": "Temp Del AT", "color": "#14b8a6" })).send().await.map_err(|e| e.to_string())?,
        )
        .await?;
        let at_del_id = serde_json::from_slice::<Value>(&at_del_bytes).map_err(|e| e.to_string())?["id"].as_str().ok_or("missing at_del id")?.to_string();
        let tpl_del_bytes = expect_ok(
            "POST /api/checklists/templates (temp)",
            client.post(format!("{}/api/checklists/templates", base_http)).header("Cookie", &ck_ger).header("X-CSRF-Token", &csrf_ger).json(&json!({ "audit_type_id": at_del_id, "name": "Temp Del TPL" })).send().await.map_err(|e| e.to_string())?,
        )
        .await?;
        let tpl_del_id = serde_json::from_slice::<Value>(&tpl_del_bytes).map_err(|e| e.to_string())?["id"].as_str().ok_or("missing tpl_del id")?.to_string();
        expect_ok(
            "DELETE /api/checklists/templates/{id}",
            client.delete(format!("{}/api/checklists/templates/{}", base_http, tpl_del_id)).header("Cookie", &ck_ger).header("X-CSRF-Token", &csrf_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;
        expect_ok(
            "DELETE /api/checklists/audit-types/{id}",
            client.delete(format!("{}/api/checklists/audit-types/{}", base_http, at_del_id)).header("Cookie", &ck_ger).header("X-CSRF-Token", &csrf_ger).send().await.map_err(|e| e.to_string())?,
        )
        .await?;

        srv_handle.abort();
        app_pool.close().await;
        admin_pool.close().await;
        Ok(())
    }
    .await;

    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", iso_db)).execute(&pool).await;
    role_guard.restore().await;
    if let Err(e) = res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn checklist_v69_absence_controls_and_crew_attendance_e2e() {
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::ERROR)
        .with_test_writer()
        .try_init();
    let pool = connect_test_pool().await;
    let role_guard = IsolatedPgRoleGuard::acquire(&pool, &["jantrar_app", "jantrar_migrator"]).await;
    let tag = alpha_tag();

    let base_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL requerida");

    let src_db = format!("ordexa_v69_src_{}", tag.to_lowercase());
    let dst_db = format!("ordexa_v69_dst_{}", tag.to_lowercase());
    for dbn in [&src_db, &dst_db] {
        sqlx::query(&format!("CREATE DATABASE \"{}\"", dbn))
            .execute(&pool)
            .await
            .expect("crear BD aislada v69");
    }

    let setup_db = |db_name: String, app_pw: String| {
        let base_url = base_url.clone();
        async move {
            let mut adm_u = url::Url::parse(&base_url).map_err(|e| e.to_string())?;
            adm_u.set_path(&format!("/{}", db_name));
            let mut app_u = adm_u.clone();
            let admin_pool = create_pool(adm_u.as_str()).await.map_err(|e| e.to_string())?;
            run_migrations(&admin_pool).await.map_err(|e| e.to_string())?;
            sqlx::raw_sql(include_str!("../scripts/harden_pg_roles_and_audit.sql"))
                .execute(&admin_pool)
                .await
                .map_err(|e| e.to_string())?;
            sqlx::raw_sql(&format!(
                "ALTER ROLE jantrar_app WITH PASSWORD '{}';",
                app_pw.replace('\'', "''")
            ))
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
            let _ = app_u.set_username("jantrar_app");
            let _ = app_u.set_password(Some(&app_pw));
            let app_pool = create_pool(app_u.as_str()).await.map_err(|e| e.to_string())?;
            Ok::<(PgPool, PgPool), String>((admin_pool, app_pool))
        }
    };

    let res: Result<(), String> = async {
        let pw = format!("V69App!{}", tag);
        let (admin_pool, app_pool) = setup_db(src_db.clone(), pw.clone()).await?;
        let mut cfg = Config::from_env();
        cfg.cookie_secure = false;
        let router = crate::build_app_router(Some(Arc::new(app_pool.clone())), cfg.clone())
            .map_err(|e| e.to_string())?;
        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let srv_handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()).await;
        });

        let client = reqwest::Client::new();
        let base_http = format!("http://{}", addr);

        let ger_role: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        let ger_pw = "V69Gerente#2026";
        let ger_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, email, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('GERAUS', 'Gerente V69', 'v69ger@jantrar.test', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password(ger_pw).map_err(|e| e.to_string())?)
        .bind(ger_role)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let base_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ('B_V69', 'Base V69', TRUE) RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let lead_id: Uuid = sqlx::query_scalar(
            "INSERT INTO technicians (code, full_name, base_id, crew_role, is_active) VALUES ('0501199800001', 'Lider V69', $1, 'LIDER', TRUE) RETURNING id",
        )
        .bind(base_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let aux_present_id: Uuid = sqlx::query_scalar(
            "INSERT INTO technicians (code, full_name, base_id, crew_role, is_active) VALUES ('0501199900002', 'Auxiliar Presente V69', $1, 'AUXILIAR', TRUE) RETURNING id",
        )
        .bind(base_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let aux_absent_id: Uuid = sqlx::query_scalar(
            "INSERT INTO technicians (code, full_name, base_id, crew_role, is_active) VALUES ('0501200000003', 'Auxiliar Ausente V69', $1, 'AUXILIAR', TRUE) RETURNING id",
        )
        .bind(base_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let auth_hdrs = |tok: &str| -> (String, String) {
            let csrf = derive_csrf_token(tok);
            (
                format!("{}={}; {}={}", SESSION_COOKIE_NAME, tok, CSRF_COOKIE_NAME, csrf),
                csrf,
            )
        };
        let (tok_ger, _) = create_user_session(&app_pool, ger_uid, None).await.map_err(|e| e.to_string())?;
        let (ck_ger, csrf_ger) = auth_hdrs(&tok_ger);

        // 1) Plantilla Herramientas (allow_absent_zero = false, allow_assistants = true)
        let tools_tpl_resp = client
            .post(format!("{}/api/checklists/templates", base_http))
            .header("Cookie", &ck_ger)
            .header("X-CSRF-Token", &csrf_ger)
            .json(&json!({
                "name": "Herramientas Cuadrilla V69",
                "pass_score_pct": 85,
                "max_photos": 6,
                "allow_na": true,
                "track_quantities": false,
                "allow_assistants": true,
                "allow_absent_zero": false,
                "starter_category_name": "Herramientas"
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if tools_tpl_resp.status() != StatusCode::OK {
            return Err(format!("crear plantilla herramientas falló: {}", tools_tpl_resp.status()));
        }
        let tools_tpl_v: Value = tools_tpl_resp.json().await.map_err(|e| e.to_string())?;
        let tools_tpl_id = tools_tpl_v["id"].as_str().ok_or("missing tools_tpl_id")?.to_string();
        let tools_cat_id = tools_tpl_v["categories"][0]["id"].as_str().ok_or("missing tools_cat_id")?.to_string();
        let tools_item_v: Value = client
            .post(format!("{}/api/checklists/categories/{}/items", base_http, tools_cat_id))
            .header("Cookie", &ck_ger)
            .header("X-CSRF-Token", &csrf_ger)
            .json(&json!({ "label": "Power Meter", "points": 100 }))
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        let tools_item_id = tools_item_v["categories"][0]["items"][0]["id"]
            .as_str()
            .ok_or("missing tools_item_id")?
            .to_string();

        // Bloquear iniciar herramientas con is_absent = true (no aplica 0% por ausencia)
        let bad_tools_start = client
            .post(format!("{}/api/checklists/inspections/start", base_http))
            .header("Cookie", &ck_ger)
            .header("X-CSRF-Token", &csrf_ger)
            .json(&json!({
                "template_id": tools_tpl_id,
                "technician_id": lead_id,
                "base_id": base_id,
                "inspection_date": "2026-12-28",
                "is_absent": true
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if bad_tools_start.status() != StatusCode::BAD_REQUEST {
            return Err(format!("Herramientas con is_absent=true debió dar 400, dio {}", bad_tools_start.status()));
        }

        // Iniciar herramientas normal con 1 auxiliar PRESENTE y 1 auxiliar AUSENTE con motivo
        let tools_start: Value = client
            .post(format!("{}/api/checklists/inspections/start", base_http))
            .header("Cookie", &ck_ger)
            .header("X-CSRF-Token", &csrf_ger)
            .json(&json!({
                "template_id": tools_tpl_id,
                "technician_id": lead_id,
                "base_id": base_id,
                "inspection_date": "2026-12-28",
                "assistants": [
                    { "technician_id": aux_present_id, "attendance_status": "PRESENTE" },
                    { "technician_id": aux_absent_id, "attendance_status": "AUSENTE", "absence_note": "Incapacidad" }
                ]
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        let tools_insp_id = tools_start["inspection"]["id"].as_str().ok_or("missing tools_insp_id")?.to_string();
        let tools_ver = tools_start["inspection"]["version"].as_i64().unwrap_or(1);

        // Rechazar save con is_absent=true sobre plantilla herramientas
        let boundary = "----OrdexaV69Save";
        let bad_save_body = format!(
            "--{b}\r\nContent-Disposition: form-data; name=\"payload\"\r\n\r\n{p}\r\n--{b}--\r\n",
            b = boundary,
            p = json!({
                "is_absent": true,
                "answers": [{ "item_id": tools_item_id, "state": "absent" }],
                "conclude": true,
                "expected_version": tools_ver
            })
        );
        let bad_save_resp = client
            .post(format!("{}/api/checklists/inspections/{}/save", base_http, tools_insp_id))
            .header("Cookie", &ck_ger)
            .header("X-CSRF-Token", &csrf_ger)
            .header("Content-Type", format!("multipart/form-data; boundary={}", boundary))
            .body(bad_save_body)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if bad_save_resp.status() != StatusCode::BAD_REQUEST {
            return Err(format!("save herramientas is_absent=true debió dar 400, dio {}", bad_save_resp.status()));
        }

        // Concluir herramientas normal en 100% manteniendo al auxiliar ausente registrado sin penalizar herramientas
        let ok_tools_save_body = format!(
            "--{b}\r\nContent-Disposition: form-data; name=\"payload\"\r\n\r\n{p}\r\n--{b}--\r\n",
            b = boundary,
            p = json!({
                "is_absent": false,
                "assistants": [
                    { "technician_id": aux_present_id, "attendance_status": "PRESENTE" },
                    { "technician_id": aux_absent_id, "attendance_status": "AUSENTE", "absence_note": "Incapacidad" }
                ],
                "answers": [{ "item_id": tools_item_id, "state": "pass" }],
                "conclude": true,
                "expected_version": tools_ver
            })
        );
        let ok_tools_save: Value = client
            .post(format!("{}/api/checklists/inspections/{}/save", base_http, tools_insp_id))
            .header("Cookie", &ck_ger)
            .header("X-CSRF-Token", &csrf_ger)
            .header("Content-Type", format!("multipart/form-data; boundary={}", boundary))
            .body(ok_tools_save_body)
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        if ok_tools_save["inspection"]["score_pct"].as_f64() != Some(100.0)
            || ok_tools_save["inspection"]["result_status"].as_str() != Some("APROBADO")
            || ok_tools_save["inspection"]["absent_assistants_count"].as_i64() != Some(1)
        {
            return Err(format!("Herramientas con auxiliar ausente inesperado: {}", ok_tools_save["inspection"]));
        }

        // 2) Plantilla Presentación Personal (allow_absent_zero = true, con foto obligatoria y cantidades)
        let pers_tpl_v: Value = client
            .post(format!("{}/api/checklists/templates", base_http))
            .header("Cookie", &ck_ger)
            .header("X-CSRF-Token", &csrf_ger)
            .json(&json!({
                "name": "Presentación Personal V69",
                "pass_score_pct": 85,
                "max_photos": 4,
                "allow_na": false,
                "track_quantities": true,
                "allow_assistants": false,
                "allow_absent_zero": true,
                "starter_category_name": "Imagen y Uniforme"
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        let pers_tpl_id = pers_tpl_v["id"].as_str().ok_or("missing pers_tpl_id")?.to_string();
        let pers_cat_id = pers_tpl_v["categories"][0]["id"].as_str().ok_or("missing pers_cat_id")?.to_string();
        let pers_item_v: Value = client
            .post(format!("{}/api/checklists/categories/{}/items", base_http, pers_cat_id))
            .header("Cookie", &ck_ger)
            .header("X-CSRF-Token", &csrf_ger)
            .json(&json!({
                "label": "Uniforme limpio",
                "points": 100,
                "expected_quantity": 1,
                "require_photo": true
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        let pers_item_id = pers_item_v["categories"][0]["items"][0]["id"]
            .as_str()
            .ok_or("missing pers_item_id")?
            .to_string();

        let pers_start: Value = client
            .post(format!("{}/api/checklists/inspections/start", base_http))
            .header("Cookie", &ck_ger)
            .header("X-CSRF-Token", &csrf_ger)
            .json(&json!({
                "template_id": pers_tpl_id,
                "technician_id": lead_id,
                "base_id": base_id,
                "inspection_date": "2026-12-28",
                "is_absent": true
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        let pers_insp_id = pers_start["inspection"]["id"].as_str().ok_or("missing pers_insp_id")?.to_string();
        let pers_ver = pers_start["inspection"]["version"].as_i64().unwrap_or(1);

        // Concluir Presentación Personal como Ausente SIN fotos ni cantidades -> 0% AUSENTE
        let pers_save_body = format!(
            "--{b}\r\nContent-Disposition: form-data; name=\"payload\"\r\n\r\n{p}\r\n--{b}--\r\n",
            b = boundary,
            p = json!({
                "is_absent": true,
                "general_notes": "Faltó sin aviso a formación",
                "answers": [{ "item_id": pers_item_id, "state": "absent" }],
                "conclude": true,
                "expected_version": pers_ver
            })
        );
        let pers_saved: Value = client
            .post(format!("{}/api/checklists/inspections/{}/save", base_http, pers_insp_id))
            .header("Cookie", &ck_ger)
            .header("X-CSRF-Token", &csrf_ger)
            .header("Content-Type", format!("multipart/form-data; boundary={}", boundary))
            .body(pers_save_body)
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        if pers_saved["inspection"]["score_pct"].as_f64() != Some(0.0)
            || pers_saved["inspection"]["result_status"].as_str() != Some("AUSENTE")
            || pers_saved["inspection"]["is_absent"].as_bool() != Some(true)
            || pers_saved["answers"][0]["state"].as_str() != Some("absent")
        {
            return Err(format!("Presentación ausente inesperada: {}", pers_saved));
        }

        // 3) Historial, filtro result_status=AUSENTE, KPIs y Ranking (100% + 0% => promedio 50.0%, absent_count=1)
        let list_all: Value = client
            .get(format!("{}/api/checklists/inspections", base_http))
            .header("Cookie", &ck_ger)
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        if list_all["kpis"]["absent_count"].as_i64() != Some(1)
            || list_all["kpis"]["avg_score_pct"].as_f64() != Some(50.0)
            || list_all["ranking"][0]["absent_count"].as_i64() != Some(1)
            || list_all["ranking"][0]["avg_score_pct"].as_f64() != Some(50.0)
        {
            return Err(format!("KPIs o Ranking con AUSENTE incorrectos: {}", list_all));
        }
        let list_abs: Value = client
            .get(format!("{}/api/checklists/inspections?result_status=AUSENTE", base_http))
            .header("Cookie", &ck_ger)
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        if list_abs["total_count"].as_i64() != Some(1) {
            return Err(format!("Filtro result_status=AUSENTE debió traer 1, trajo {}", list_abs["total_count"]));
        }

        // 4) Excel consolidado e individual válidos
        let xlsx_cons = client
            .get(format!("{}/api/checklists/export-excel", base_http))
            .header("Cookie", &ck_ger)
            .send()
            .await
            .map_err(|e| e.to_string())?
            .bytes()
            .await
            .map_err(|e| e.to_string())?;
        let xlsx_indiv = client
            .get(format!("{}/api/checklists/inspections/{}/export-excel", base_http, pers_insp_id))
            .header("Cookie", &ck_ger)
            .send()
            .await
            .map_err(|e| e.to_string())?
            .bytes()
            .await
            .map_err(|e| e.to_string())?;
        if !xlsx_cons.starts_with(b"PK\x03\x04") || !xlsx_indiv.starts_with(b"PK\x03\x04") {
            return Err("Export Excel consolidado o individual de ausencia inválido".to_string());
        }

        // 5) Backup & Restore preserva allow_absent_zero, is_absent, attendance_status y absence_note
        let zip_resp = client
            .post(format!("{}/api/settings/backup/export", base_http))
            .header("Cookie", &ck_ger)
            .header("X-CSRF-Token", &csrf_ger)
            .json(&json!({
                "include_users": true,
                "include_orders": false,
                "include_checklists": true,
                "confirm_password": ger_pw
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if zip_resp.status() != StatusCode::OK {
            return Err(format!("Backup export V69 falló: {}", zip_resp.status()));
        }
        let zip_bytes = zip_resp.bytes().await.map_err(|e| e.to_string())?.to_vec();

        srv_handle.abort();
        app_pool.close().await;
        admin_pool.close().await;

        let dst_pw = format!("V69DstApp!{}", tag);
        let (dst_admin, dst_app) = setup_db(dst_db.clone(), dst_pw).await?;
        let dst_ger_role: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&dst_admin)
            .await
            .map_err(|e| e.to_string())?;
        let dst_ger_pw = "DstV69Ger#2026";
        let dst_ger_id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, email, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('DSTGERAUS', 'Dst V69', 'dstv69@jantrar.test', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password(dst_ger_pw).map_err(|e| e.to_string())?)
        .bind(dst_ger_role)
        .fetch_one(&dst_admin)
        .await
        .map_err(|e| e.to_string())?;
        let dst_router = crate::build_app_router(Some(Arc::new(dst_app.clone())), cfg)
            .map_err(|e| e.to_string())?;
        let dst_listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
        let dst_addr = dst_listener.local_addr().map_err(|e| e.to_string())?;
        let dst_srv = tokio::spawn(async move {
            let _ = axum::serve(dst_listener, dst_router.into_make_service_with_connect_info::<SocketAddr>()).await;
        });
        let (tok_dst, _) = create_user_session(&dst_app, dst_ger_id, None).await.map_err(|e| e.to_string())?;
        let (ck_dst, csrf_dst) = auth_hdrs(&tok_dst);
        let (ct, body) = build_multipart_backup(
            &zip_bytes,
            &[
                ("restore_config", "true"),
                ("restore_users", "true"),
                ("restore_orders", "false"),
                ("restore_checklists", "true"),
                ("replace_existing_checklists", "true"),
                ("confirm_password", dst_ger_pw),
            ],
        );
        let restore_resp = client
            .post(format!("http://{}/api/settings/backup/restore", dst_addr))
            .header("Cookie", &ck_dst)
            .header("X-CSRF-Token", &csrf_dst)
            .header("Content-Type", ct)
            .body(body)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if restore_resp.status() != StatusCode::OK {
            let st = restore_resp.status();
            let txt = restore_resp.text().await.unwrap_or_default();
            return Err(format!("Backup restore V69 falló: {} {}", st, txt));
        }

        let restored_pers: (bool, bool, String, f64) = sqlx::query_as(
            "SELECT ct.allow_absent_zero, ci.is_absent, ci.result_status, ci.score_pct::DOUBLE PRECISION FROM checklist_inspections ci JOIN checklist_templates ct ON ct.id = ci.template_id WHERE ci.id = $1::uuid",
        )
        .bind(&pers_insp_id)
        .fetch_one(&dst_admin)
        .await
        .map_err(|e| e.to_string())?;
        if restored_pers != (true, true, "AUSENTE".to_string(), 0.0) {
            return Err(format!("Inspección ausente restaurada incorrectamente: {:?}", restored_pers));
        }
        let restored_asst: (String, Option<String>) = sqlx::query_as(
            "SELECT attendance_status, absence_note FROM checklist_inspection_assistants WHERE inspection_id = $1::uuid AND technician_id = $2",
        )
        .bind(&tools_insp_id)
        .bind(aux_absent_id)
        .fetch_one(&dst_admin)
        .await
        .map_err(|e| e.to_string())?;
        if restored_asst != ("AUSENTE".to_string(), Some("Incapacidad".to_string())) {
            return Err(format!("Auxiliar ausente restaurado incorrectamente: {:?}", restored_asst));
        }

        dst_srv.abort();
        dst_app.close().await;
        dst_admin.close().await;
        Ok(())
    }
    .await;

    for dbn in [&src_db, &dst_db] {
        let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", dbn))
            .execute(&pool)
            .await;
    }
    role_guard.restore().await;
    if let Err(e) = res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn checklist_v70_reopen_notifications_and_direct_reopen_e2e() {
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::ERROR)
        .with_test_writer()
        .try_init();
    let pool = connect_test_pool().await;
    let role_guard = IsolatedPgRoleGuard::acquire(&pool, &["jantrar_app", "jantrar_migrator"]).await;
    let tag = alpha_tag();

    let base_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL requerida");
    let iso_db = format!("ordexa_v70_notif_{}", tag.to_lowercase());
    sqlx::query(&format!("CREATE DATABASE \"{}\"", iso_db))
        .execute(&pool)
        .await
        .expect("crear BD aislada v70");

    let res: Result<(), String> = async {
        let mut adm_u = url::Url::parse(&base_url).map_err(|e| e.to_string())?;
        adm_u.set_path(&format!("/{}", iso_db));
        let mut app_u = adm_u.clone();
        let admin_pool = create_pool(adm_u.as_str()).await.map_err(|e| e.to_string())?;
        run_migrations(&admin_pool).await.map_err(|e| e.to_string())?;
        sqlx::raw_sql(include_str!("../scripts/harden_pg_roles_and_audit.sql"))
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        let app_pw = format!("V70App!{}", tag);
        sqlx::raw_sql(&format!("ALTER ROLE jantrar_app WITH PASSWORD '{}';", app_pw.replace('\'', "''")))
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        let _ = app_u.set_username("jantrar_app");
        let _ = app_u.set_password(Some(&app_pw));
        let app_pool = create_pool(app_u.as_str()).await.map_err(|e| e.to_string())?;

        let mut cfg = Config::from_env();
        cfg.cookie_secure = false;
        let router = crate::build_app_router(Some(Arc::new(app_pool.clone())), cfg)
            .map_err(|e| e.to_string())?;
        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let srv_handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()).await;
        });

        let client = reqwest::Client::new();
        let base_http = format!("http://{}", addr);
        let auth_hdrs = |tok: &str| -> (String, String) {
            let csrf = derive_csrf_token(tok);
            (
                format!("{}={}; {}={}", SESSION_COOKIE_NAME, tok, CSRF_COOKIE_NAME, csrf),
                csrf,
            )
        };
        let expect_ok = |lbl: &str, r: reqwest::Response| {
            let lbl = lbl.to_string();
            async move {
                let st = r.status();
                let bytes = r.bytes().await.map_err(|e| e.to_string())?;
                if !st.is_success() {
                    return Err(format!("{} falló con {} body={}", lbl, st, String::from_utf8_lossy(&bytes)));
                }
                Ok::<Vec<u8>, String>(bytes.to_vec())
            }
        };

        let base_a: Uuid = sqlx::query_scalar("INSERT INTO bases (code, name, is_active) VALUES ('BVA', 'Base V70 A', TRUE) RETURNING id")
            .fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let base_b: Uuid = sqlx::query_scalar("INSERT INTO bases (code, name, is_active) VALUES ('BVB', 'Base V70 B', TRUE) RETURNING id")
            .fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let tech_a: Uuid = sqlx::query_scalar("INSERT INTO technicians (code, full_name, base_id, crew_role, is_active) VALUES ('0501199500010', 'Tecnico Base A', $1, 'LIDER', TRUE) RETURNING id")
            .bind(base_a).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;

        let ger_role: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let ger_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('GERSEVEN', 'Gerente V70', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        ).bind(hash_password("GerV70#2026").map_err(|e| e.to_string())?).bind(ger_role).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;

        let sup_role: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, hierarchy_rank, is_active, permissions) VALUES ('V70_SUP', 'Supervisor V70', 50, TRUE, '{\"can_view_orders\":false,\"can_view_checklists\":true,\"can_apply_checklists\":true,\"can_approve_checklist_reopen\":false}') RETURNING id",
        ).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let sup_a_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, base_id, all_bases, all_systems, is_active, must_change_password) VALUES ('SUPASEVEN', 'Supervisor A', $1, $2, $3, FALSE, TRUE, TRUE, FALSE) RETURNING id",
        ).bind(hash_password("SupV70#2026").map_err(|e| e.to_string())?).bind(sup_role).bind(base_a).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let sup_other_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, base_id, all_bases, all_systems, is_active, must_change_password) VALUES ('SUPBSEVEN', 'Supervisor Otro', $1, $2, $3, FALSE, TRUE, TRUE, FALSE) RETURNING id",
        ).bind(hash_password("SupV70#2026").map_err(|e| e.to_string())?).bind(sup_role).bind(base_a).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;

        let chk_apr_role: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, hierarchy_rank, is_active, permissions) VALUES ('V70_CHKAPR', 'Jefe Checklists Solo', 80, TRUE, '{\"can_view_orders\":false,\"can_view_import\":false,\"can_move_out_of_ense\":false,\"can_view_checklists\":true,\"can_apply_checklists\":true,\"can_manage_checklist_templates\":true,\"can_approve_checklist_reopen\":true}') RETURNING id",
        ).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let chk_apr_a_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, base_id, all_bases, all_systems, is_active, must_change_password) VALUES ('CHKAPRA', 'Aprobador Base A', $1, $2, $3, FALSE, TRUE, TRUE, FALSE) RETURNING id",
        ).bind(hash_password("AprV70#2026").map_err(|e| e.to_string())?).bind(chk_apr_role).bind(base_a).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let chk_apr_b_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, base_id, all_bases, all_systems, is_active, must_change_password) VALUES ('CHKAPRB', 'Aprobador Base B', $1, $2, $3, FALSE, TRUE, TRUE, FALSE) RETURNING id",
        ).bind(hash_password("AprV70#2026").map_err(|e| e.to_string())?).bind(chk_apr_role).bind(base_b).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;

        let no_access_role: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, hierarchy_rank, is_active, permissions) VALUES ('V70_NONE', 'Sin Modulos', 2, TRUE, '{\"can_view_orders\":false,\"can_view_import\":false,\"can_move_out_of_ense\":false,\"can_view_checklists\":false}') RETURNING id",
        ).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;
        let no_access_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('NOACCESS', 'Sin Acceso', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        ).bind(hash_password("NoAccV70#2026").map_err(|e| e.to_string())?).bind(no_access_role).fetch_one(&admin_pool).await.map_err(|e| e.to_string())?;

        for (uid, bid) in [(sup_a_uid, base_a), (sup_other_uid, base_a), (chk_apr_a_uid, base_a), (chk_apr_b_uid, base_b)] {
            sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2)")
                .bind(uid).bind(bid).execute(&admin_pool).await.map_err(|e| e.to_string())?;
        }

        let (tok_ger, _) = create_user_session(&app_pool, ger_uid, None).await.map_err(|e| e.to_string())?;
        let (tok_sup_a, _) = create_user_session(&app_pool, sup_a_uid, None).await.map_err(|e| e.to_string())?;
        let (tok_sup_other, _) = create_user_session(&app_pool, sup_other_uid, None).await.map_err(|e| e.to_string())?;
        let (tok_apr_a, _) = create_user_session(&app_pool, chk_apr_a_uid, None).await.map_err(|e| e.to_string())?;
        let (tok_apr_b, _) = create_user_session(&app_pool, chk_apr_b_uid, None).await.map_err(|e| e.to_string())?;
        let (tok_none, _) = create_user_session(&app_pool, no_access_uid, None).await.map_err(|e| e.to_string())?;

        let (ck_ger, csrf_ger) = auth_hdrs(&tok_ger);
        let (ck_sup_a, csrf_sup_a) = auth_hdrs(&tok_sup_a);
        let (ck_sup_other, csrf_sup_other) = auth_hdrs(&tok_sup_other);
        let (ck_apr_a, csrf_apr_a) = auth_hdrs(&tok_apr_a);
        let (ck_apr_b, _) = auth_hdrs(&tok_apr_b);
        let (ck_none, _) = auth_hdrs(&tok_none);

        // Usuario sin permisos de órdenes ni checklists -> 403 en mct-alerts
        let alerts_none = client.get(format!("{}/api/orders/mct-alerts", base_http)).header("Cookie", &ck_none).send().await.map_err(|e| e.to_string())?;
        if alerts_none.status() != StatusCode::FORBIDDEN {
            return Err(format!("Sin permisos de órdenes ni checklists debió dar 403 en mct-alerts, dio {}", alerts_none.status()));
        }

        // Crear plantilla y finalizar inspección con Supervisor A
        let tpl_bytes = expect_ok(
            "POST template v70",
            client.post(format!("{}/api/checklists/templates", base_http)).header("Cookie", &ck_ger).header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "name": "Plantilla V70 Notif", "pass_score_pct": 85, "max_photos": 4, "starter_category_name": "General" }))
                .send().await.map_err(|e| e.to_string())?,
        ).await?;
        let tpl_v: Value = serde_json::from_slice(&tpl_bytes).map_err(|e| e.to_string())?;
        let tpl_id = tpl_v["id"].as_str().ok_or("missing tpl_id")?;
        let cat_id = tpl_v["categories"][0]["id"].as_str().ok_or("missing cat_id")?;
        let item_bytes = expect_ok(
            "POST item v70",
            client.post(format!("{}/api/checklists/categories/{}/items", base_http, cat_id)).header("Cookie", &ck_ger).header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "label": "Uniforme", "points": 100 }))
                .send().await.map_err(|e| e.to_string())?,
        ).await?;
        let item_v: Value = serde_json::from_slice(&item_bytes).map_err(|e| e.to_string())?;
        let item_id = item_v["categories"][0]["items"][0]["id"].as_str().ok_or("missing item_id")?;

        let start_bytes = expect_ok(
            "POST start v70",
            client.post(format!("{}/api/checklists/inspections/start", base_http)).header("Cookie", &ck_sup_a).header("X-CSRF-Token", &csrf_sup_a)
                .json(&json!({ "template_id": tpl_id, "technician_id": tech_a, "base_id": base_a, "inspection_date": "2026-12-28" }))
                .send().await.map_err(|e| e.to_string())?,
        ).await?;
        let start_v: Value = serde_json::from_slice(&start_bytes).map_err(|e| e.to_string())?;
        let insp_id = start_v["inspection"]["id"].as_str().ok_or("missing insp_id")?.to_string();
        let mut ver = start_v["inspection"]["version"].as_i64().unwrap_or(1);

        let save_conc = |ck: &str, csrf: &str, exp_v: i64| {
            let client = client.clone();
            let url = format!("{}/api/checklists/inspections/{}/save", base_http, insp_id);
            let ck = ck.to_string();
            let csrf = csrf.to_string();
            let body_json = json!({ "answers": [{ "item_id": item_id, "state": "pass" }], "conclude": true, "expected_version": exp_v }).to_string();
            async move {
                let boundary = "----V70SaveBoundary";
                let body = format!("--{b}\r\nContent-Disposition: form-data; name=\"payload\"\r\n\r\n{p}\r\n--{b}--\r\n", b = boundary, p = body_json);
                let resp = client.post(url).header("Cookie", ck).header("X-CSRF-Token", csrf)
                    .header("Content-Type", format!("multipart/form-data; boundary={}", boundary))
                    .body(body).send().await.map_err(|e| e.to_string())?;
                let bytes = expect_ok("save conclude v70", resp).await?;
                let v: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                Ok::<i64, String>(v["inspection"]["version"].as_i64().unwrap_or(exp_v + 1))
            }
        };
        ver = save_conc(&ck_sup_a, &csrf_sup_a, ver).await?;

        // 1) Quien tiene permiso directo (can_approve_checklist_reopen) NO puede enviarse solicitud, solo reabrir directo
        let self_req = client.post(format!("{}/api/checklists/inspections/{}/request-reopen", base_http, insp_id))
            .header("Cookie", &ck_apr_a).header("X-CSRF-Token", &csrf_apr_a)
            .json(&json!({ "reason": "Intento auto solicitud", "expected_version": ver }))
            .send().await.map_err(|e| e.to_string())?;
        if self_req.status() != StatusCode::BAD_REQUEST {
            return Err(format!("Usuario con reapertura directa debió dar 400 al auto-solicitar, dio {}", self_req.status()));
        }

        // Reapertura directa en 1 paso por aprobador autorizado
        let direct_bytes = expect_ok(
            "POST review-reopen directo v70",
            client.post(format!("{}/api/checklists/inspections/{}/review-reopen", base_http, insp_id))
                .header("Cookie", &ck_apr_a).header("X-CSRF-Token", &csrf_apr_a)
                .json(&json!({ "decision": "APPROVE", "note": "Reapertura directa Gerencia/Jefatura", "expected_version": ver }))
                .send().await.map_err(|e| e.to_string())?,
        ).await?;
        let direct_v: Value = serde_json::from_slice(&direct_bytes).map_err(|e| e.to_string())?;
        if direct_v["inspection"]["workflow_status"].as_str() != Some("REABIERTA") {
            return Err("Reapertura directa no dejó REABIERTA".to_string());
        }
        ver = direct_v["inspection"]["version"].as_i64().unwrap_or(ver + 1);

        // Re-concluir para probar flujo de solicitud + notificaciones por nivel
        ver = save_conc(&ck_sup_a, &csrf_sup_a, ver).await?;
        let req_bytes = expect_ok(
            "POST request-reopen Supervisor A",
            client.post(format!("{}/api/checklists/inspections/{}/request-reopen", base_http, insp_id))
                .header("Cookie", &ck_sup_a).header("X-CSRF-Token", &csrf_sup_a)
                .json(&json!({ "reason": "Faltó fotografía de credencial", "expected_version": ver }))
                .send().await.map_err(|e| e.to_string())?,
        ).await?;
        ver = serde_json::from_slice::<Value>(&req_bytes).map_err(|e| e.to_string())?["inspection"]["version"].as_i64().unwrap_or(ver + 1);

        let fetch_alerts = |ck: &str| {
            let client = client.clone();
            let url = format!("{}/api/orders/mct-alerts", base_http);
            let ck = ck.to_string();
            async move {
                let bytes = expect_ok("GET mct-alerts v70", client.get(url).header("Cookie", ck).send().await.map_err(|e| e.to_string())?).await?;
                serde_json::from_slice::<Value>(&bytes).map_err(|e| e.to_string())
            }
        };

        // 2) Otro supervisor sin permiso de reapertura -> 0 notificaciones
        let a_sup_other = fetch_alerts(&ck_sup_other).await?;
        if a_sup_other["pending_checklist_reopen_count"].as_i64() != Some(0) {
            return Err(format!("Supervisor sin permiso debió ver 0 reaperturas pendientes: {}", a_sup_other));
        }
        // Aprobador de OTRA base -> 0 notificaciones (aislamiento por base)
        let a_apr_b = fetch_alerts(&ck_apr_b).await?;
        if a_apr_b["pending_checklist_reopen_count"].as_i64() != Some(0) {
            return Err(format!("Aprobador de Base B no debió ver solicitud de Base A: {}", a_apr_b));
        }
        // Aprobador SOLO Checklists (sin permisos de órdenes) de Base A -> 200 OK y 1 notificación
        let a_apr_a = fetch_alerts(&ck_apr_a).await?;
        if a_apr_a["pending_checklist_reopen_count"].as_i64() != Some(1)
            || a_apr_a["critical_sla_count"].as_i64() != Some(0)
            || a_apr_a["pending_checklist_reopen_requests"][0]["id"].as_str() != Some(insp_id.as_str())
        {
            return Err(format!("Aprobador Checklists Base A debió recibir 1 alerta sin órdenes: {}", a_apr_a));
        }
        // Gerencia global -> 1 notificación
        let a_ger = fetch_alerts(&ck_ger).await?;
        if a_ger["pending_checklist_reopen_count"].as_i64() != Some(1) {
            return Err(format!("Gerencia debió recibir 1 notificación pendiente: {}", a_ger));
        }

        // 3) Gerencia aprueba -> baja a 0 para aprobadores y aparece resolución sin leer al solicitante
        let rev_bytes = expect_ok(
            "POST approve v70",
            client.post(format!("{}/api/checklists/inspections/{}/review-reopen", base_http, insp_id))
                .header("Cookie", &ck_ger).header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "decision": "APPROVE", "note": "Autorizada para adjuntar foto", "expected_version": ver }))
                .send().await.map_err(|e| e.to_string())?,
        ).await?;
        ver = serde_json::from_slice::<Value>(&rev_bytes).map_err(|e| e.to_string())?["inspection"]["version"].as_i64().unwrap_or(ver + 1);

        let a_apr_after = fetch_alerts(&ck_apr_a).await?;
        if a_apr_after["pending_checklist_reopen_count"].as_i64() != Some(0) {
            return Err("Tras aprobar debe bajar a 0 pendientes para aprobadores".to_string());
        }
        let a_sup_a = fetch_alerts(&ck_sup_a).await?;
        if a_sup_a["unseen_checklist_reopen_decisions_count"].as_i64() != Some(1)
            || a_sup_a["my_checklist_reopen_decisions"][0]["reopen_request_status"].as_str() != Some("APROBADA")
        {
            return Err(format!("Solicitante debió ver 1 resolución APROBADA sin leer: {}", a_sup_a));
        }

        // Otro supervisor no puede marcar como leída la resolución ajena
        let ack_other_bytes = expect_ok(
            "POST reopen-acknowledge otro usuario",
            client.post(format!("{}/api/checklists/inspections/reopen-acknowledge", base_http))
                .header("Cookie", &ck_sup_other).header("X-CSRF-Token", &csrf_sup_other)
                .json(&json!({ "request_ids": [&insp_id] }))
                .send().await.map_err(|e| e.to_string())?,
        ).await?;
        let ack_other_v: Value = serde_json::from_slice(&ack_other_bytes).map_err(|e| e.to_string())?;
        if ack_other_v["updated_count"].as_i64() != Some(0) {
            return Err("Otro usuario no debió poder confirmar notificación ajena".to_string());
        }

        // Solicitante confirma lectura -> unseen baja a 0
        let ack_ok_bytes = expect_ok(
            "POST reopen-acknowledge solicitante",
            client.post(format!("{}/api/checklists/inspections/reopen-acknowledge", base_http))
                .header("Cookie", &ck_sup_a).header("X-CSRF-Token", &csrf_sup_a)
                .json(&json!({ "request_ids": [&insp_id] }))
                .send().await.map_err(|e| e.to_string())?,
        ).await?;
        let ack_ok_v: Value = serde_json::from_slice(&ack_ok_bytes).map_err(|e| e.to_string())?;
        if ack_ok_v["updated_count"].as_i64() != Some(1) {
            return Err("Solicitante debió marcar 1 notificación como vista".to_string());
        }
        let a_sup_a_after = fetch_alerts(&ck_sup_a).await?;
        if a_sup_a_after["unseen_checklist_reopen_decisions_count"].as_i64() != Some(0) {
            return Err("Tras acknowledge debe quedar en 0 unseen".to_string());
        }

        // 4) Si luego Gerencia vuelve a reabrir DIRECTO tras re-concluir, NO debe generar notificación al solicitante previo
        ver = save_conc(&ck_sup_a, &csrf_sup_a, ver).await?;
        let direct2_bytes = expect_ok(
            "POST second direct reopen",
            client.post(format!("{}/api/checklists/inspections/{}/review-reopen", base_http, insp_id))
                .header("Cookie", &ck_ger).header("X-CSRF-Token", &csrf_ger)
                .json(&json!({ "decision": "APPROVE", "note": "Ajuste directo posterior", "expected_version": ver }))
                .send().await.map_err(|e| e.to_string())?,
        ).await?;
        ver = serde_json::from_slice::<Value>(&direct2_bytes).map_err(|e| e.to_string())?["inspection"]["version"].as_i64().unwrap_or(ver + 1);
        let a_sup_a_direct2 = fetch_alerts(&ck_sup_a).await?;
        if a_sup_a_direct2["unseen_checklist_reopen_decisions_count"].as_i64() != Some(0) {
            return Err("Reapertura directa posterior no debe notificar al solicitante previo".to_string());
        }

        // 5) Re-concluir, solicitar de nuevo y rechazar -> notifica RECHAZADA al solicitante
        ver = save_conc(&ck_sup_a, &csrf_sup_a, ver).await?;
        let req2_bytes = expect_ok(
            "POST request-reopen 2",
            client.post(format!("{}/api/checklists/inspections/{}/request-reopen", base_http, insp_id))
                .header("Cookie", &ck_sup_a).header("X-CSRF-Token", &csrf_sup_a)
                .json(&json!({ "reason": "Segunda solicitud para probar rechazo", "expected_version": ver }))
                .send().await.map_err(|e| e.to_string())?,
        ).await?;
        ver = serde_json::from_slice::<Value>(&req2_bytes).map_err(|e| e.to_string())?["inspection"]["version"].as_i64().unwrap_or(ver + 1);
        expect_ok(
            "POST reject v70",
            client.post(format!("{}/api/checklists/inspections/{}/review-reopen", base_http, insp_id))
                .header("Cookie", &ck_apr_a).header("X-CSRF-Token", &csrf_apr_a)
                .json(&json!({ "decision": "REJECT", "note": "Evidencia previa suficiente", "expected_version": ver }))
                .send().await.map_err(|e| e.to_string())?,
        ).await?;
        let a_sup_a_rej = fetch_alerts(&ck_sup_a).await?;
        if a_sup_a_rej["unseen_checklist_reopen_decisions_count"].as_i64() != Some(1)
            || a_sup_a_rej["my_checklist_reopen_decisions"][0]["reopen_request_status"].as_str() != Some("RECHAZADA")
        {
            return Err(format!("Solicitante debió ver resolución RECHAZADA: {}", a_sup_a_rej));
        }

        srv_handle.abort();
        app_pool.close().await;
        admin_pool.close().await;
        Ok(())
    }
    .await;

    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", iso_db))
        .execute(&pool)
        .await;
    role_guard.restore().await;
    if let Err(e) = res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn field_visibility_plan_name_query_search_and_excel_e2e() {
    use calamine::{open_workbook_from_rs, Data, Reader, Xlsx};
    use std::io::Cursor;

    let _ = tracing_subscriber::fmt()
        .with_env_filter("warn")
        .with_test_writer()
        .try_init();
    let pool = connect_test_pool().await;
    let role_guard = IsolatedPgRoleGuard::acquire(&pool, &["jantrar_app", "jantrar_migrator"]).await;
    let tag = alpha_tag();

    let base_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL requerida");
    let iso_db = format!("ordexa_fv_plan_{}", tag.to_lowercase());
    sqlx::query(&format!("CREATE DATABASE \"{}\"", iso_db))
        .execute(&pool)
        .await
        .expect("crear BD aislada fv_plan");

    let res: Result<(), String> = async {
        let mut adm_u = url::Url::parse(&base_url).map_err(|e| e.to_string())?;
        adm_u.set_path(&format!("/{}", iso_db));
        let mut app_u = adm_u.clone();
        let admin_pool = create_pool(adm_u.as_str()).await.map_err(|e| e.to_string())?;
        run_migrations(&admin_pool).await.map_err(|e| e.to_string())?;
        sqlx::raw_sql(include_str!("../scripts/harden_pg_roles_and_audit.sql"))
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        let app_pw = format!("FvPlan!{}", tag);
        sqlx::raw_sql(&format!("ALTER ROLE jantrar_app WITH PASSWORD '{}';", app_pw.replace('\'', "''")))
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        let _ = app_u.set_username("jantrar_app");
        let _ = app_u.set_password(Some(&app_pw));
        let app_pool = create_pool(app_u.as_str()).await.map_err(|e| e.to_string())?;

        let mut cfg = Config::from_env();
        cfg.cookie_secure = false;
        let router = crate::build_app_router(Some(Arc::new(app_pool.clone())), cfg)
            .map_err(|e| e.to_string())?;
        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let srv_handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()).await;
        });

        let contractor_id: Uuid = sqlx::query_scalar(
            "INSERT INTO contractors (name, is_active) VALUES ('Contratista Fibra S.A.', TRUE) RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let base_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ('FVBS', 'Base Campo FV', TRUE) RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let tech_id: Uuid = sqlx::query_scalar(
            "INSERT INTO technicians (code, full_name, base_id, contractor_id, crew_role, is_active) VALUES ('0501199200077', 'Técnico Plan Campo', $1, $2, 'LIDER', TRUE) RETURNING id",
        )
        .bind(base_id)
        .bind(contractor_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        sqlx::query(
            r#"
            INSERT INTO work_orders (
                customer_code, sequential, customer_name, order_type, plan_name,
                source_system, base_id, scheduled_technician_id, order_date, scheduled_date,
                is_excluded_from_ense, resolved_tab
            )
            VALUES
                ('100001', '000000101', 'Cliente Fibra', 'INSTALACION', '  Fibra Hogar 150M  ', 'JIREH_SPS', $1, $2, CURRENT_DATE, CURRENT_DATE, FALSE, 'ABIERTA'),
                ('100002', '000000102', 'Cliente Formula', 'REPARACION', '=CMD|''/C calc''!A0', 'JIREH_SPS', $1, $2, CURRENT_DATE, CURRENT_DATE, FALSE, 'ABIERTA')
            "#,
        )
        .bind(base_id)
        .bind(tech_id)
        .execute(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let ger_role: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        let uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('FVPLANUSR', 'Usuario FV Plan', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password("FvPlan#2026").map_err(|e| e.to_string())?)
        .bind(ger_role)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let (tok, _) = create_user_session(&app_pool, uid, None).await.map_err(|e| e.to_string())?;
        let csrf = derive_csrf_token(&tok);
        let cookie = format!("{}={}; {}={}", SESSION_COOKIE_NAME, tok, CSRF_COOKIE_NAME, csrf);

        let client = reqwest::Client::new();
        let base_http = format!("http://{}", addr);

        // 1) JSON endpoint devuelve plan_name normalizado
        let list_res = client
            .get(format!("{}/api/orders/field-visibility", base_http))
            .header("Cookie", &cookie)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if list_res.status() != StatusCode::OK {
            return Err(format!("GET field-visibility falló con {}", list_res.status()));
        }
        let body: Value = list_res.json().await.map_err(|e| e.to_string())?;
        let orders = body["orders"].as_array().ok_or("orders debe ser array")?;
        if orders.len() != 2 {
            return Err(format!("Se esperaban 2 OTs en visibilidad, got {}", orders.len()));
        }
        if orders[0]["plan_name"].as_str() != Some("Fibra Hogar 150M") {
            return Err(format!("plan_name no fue recortado/devuelto: {:?}", orders[0]["plan_name"]));
        }

        // 2) Búsqueda ILIKE por plan_name encuentra únicamente la OT del plan buscado
        let search_res = client
            .get(format!("{}/api/orders/field-visibility?search=150M", base_http))
            .header("Cookie", &cookie)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if search_res.status() != StatusCode::OK {
            return Err(format!("search field-visibility falló con {}", search_res.status()));
        }
        let search_body: Value = search_res.json().await.map_err(|e| e.to_string())?;
        let filtered = search_body["orders"].as_array().ok_or("search orders array")?;
        if filtered.len() != 1 || filtered[0]["customer_code"].as_str() != Some("100001") {
            return Err(format!("Búsqueda por plan_name debió devolver solo 100001: {:?}", filtered));
        }

        // 3) Exportación Excel incluye columna Plan / Paquete y sanitiza fórmulas
        let xlsx_res = client
            .get(format!("{}/api/orders/field-visibility/export-excel", base_http))
            .header("Cookie", &cookie)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if xlsx_res.status() != StatusCode::OK {
            return Err(format!("export-excel falló con {}", xlsx_res.status()));
        }
        let xlsx_bytes = xlsx_res.bytes().await.map_err(|e| e.to_string())?.to_vec();
        let mut book: Xlsx<_> = open_workbook_from_rs(Cursor::new(xlsx_bytes))
            .map_err(|e| format!("Xlsx inválido: {e}"))?;
        let range = book
            .worksheet_range("Asignaciones en Campo")
            .map_err(|e| format!("Falta hoja Asignaciones en Campo: {e}"))?;
        if range.get_value((3, 13)) != Some(&Data::String("Plan / Paquete".to_string())) {
            return Err(format!("Encabezado col 13 inesperado: {:?}", range.get_value((3, 13))));
        }
        if range.get_value((4, 13)) != Some(&Data::String("Fibra Hogar 150M".to_string())) {
            return Err(format!("Valor plan fila 4 inesperado: {:?}", range.get_value((4, 13))));
        }
        match range.get_value((5, 13)) {
            Some(Data::String(s)) if s.starts_with("'=") => {}
            other => return Err(format!("Plan fórmula no sanitizado en fila 5 col 13: {:?}", other)),
        }

        srv_handle.abort();
        app_pool.close().await;
        admin_pool.close().await;
        Ok(())
    }
    .await;

    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", iso_db))
        .execute(&pool)
        .await;
    role_guard.restore().await;
    if let Err(e) = res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn technicians_v71_status_toggle_excel_and_historical_stats_e2e() {
    use calamine::{open_workbook_from_rs, Data, Reader, Xlsx};
    use std::io::Cursor;

    let _ = tracing_subscriber::fmt()
        .with_env_filter("warn")
        .with_test_writer()
        .try_init();
    let pool = connect_test_pool().await;
    let role_guard = IsolatedPgRoleGuard::acquire(&pool, &["jantrar_app", "jantrar_migrator"]).await;
    let tag = alpha_tag();

    let base_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL requerida");
    let iso_db = format!("ordexa_v71_tech_{}", tag.to_lowercase());
    sqlx::query(&format!("CREATE DATABASE \"{}\"", iso_db))
        .execute(&pool)
        .await
        .expect("crear BD aislada v71");

    let res: Result<(), String> = async {
        let mut adm_u = url::Url::parse(&base_url).map_err(|e| e.to_string())?;
        adm_u.set_path(&format!("/{}", iso_db));
        let mut app_u = adm_u.clone();
        let admin_pool = create_pool(adm_u.as_str()).await.map_err(|e| e.to_string())?;
        run_migrations(&admin_pool).await.map_err(|e| e.to_string())?;
        sqlx::raw_sql(include_str!("../scripts/harden_pg_roles_and_audit.sql"))
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        let app_pw = format!("V71Tech!{}", tag);
        sqlx::raw_sql(&format!("ALTER ROLE jantrar_app WITH PASSWORD '{}';", app_pw.replace('\'', "''")))
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        let _ = app_u.set_username("jantrar_app");
        let _ = app_u.set_password(Some(&app_pw));
        let app_pool = create_pool(app_u.as_str()).await.map_err(|e| e.to_string())?;

        let mut cfg = Config::from_env();
        cfg.cookie_secure = false;
        let router = crate::build_app_router(Some(Arc::new(app_pool.clone())), cfg)
            .map_err(|e| e.to_string())?;
        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let srv_handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()).await;
        });

        let contractor_id: Uuid = sqlx::query_scalar(
            "INSERT INTO contractors (name, is_active) VALUES ('Contratista V71', TRUE) RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let base_id: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ('V71B', 'Base V71', TRUE) RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        sqlx::query(
            "INSERT INTO jireh_base_mappings (source_system, jireh_branch_name, base_id) VALUES ('JIREH_SPS', 'BASE V71', $1)",
        )
        .bind(base_id)
        .execute(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let tech_hist_id: Uuid = sqlx::query_scalar(
            "INSERT INTO technicians (code, full_name, base_id, contractor_id, crew_role, is_active) VALUES ('0501199100011', 'TECNICO CON HISTORIAL', $1, $2, 'LIDER', TRUE) RETURNING id",
        )
        .bind(base_id)
        .bind(contractor_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let _tech_zero_inactive_id: Uuid = sqlx::query_scalar(
            "INSERT INTO technicians (code, full_name, base_id, contractor_id, crew_role, is_active, status_note) VALUES ('0501199100022', 'INACTIVO SIN ORDENES', $1, $2, 'LIDER', FALSE, 'Nunca operó') RETURNING id",
        )
        .bind(base_id)
        .bind(contractor_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let order_open_id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO work_orders (
                customer_code, sequential, customer_name, order_type, source_system, base_id,
                jireh_sucursal, scheduled_technician_id, order_date, scheduled_date,
                is_excluded_from_ense, resolved_tab
            )
            VALUES ('710001', '000007101', 'Cliente Abierta', 'INSTALACION', 'JIREH_SPS', $1, 'BASE V71', $2, CURRENT_DATE, CURRENT_DATE, FALSE, 'ABIERTA')
            RETURNING id
            "#,
        )
        .bind(base_id)
        .bind(tech_hist_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let order_unassigned_id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO work_orders (
                customer_code, sequential, customer_name, order_type, source_system, base_id,
                jireh_sucursal, order_date, is_excluded_from_ense, resolved_tab
            )
            VALUES ('710002', '000007102', 'Cliente Sin Tec', 'INSTALACION', 'JIREH_SPS', $1, 'BASE V71', CURRENT_DATE, FALSE, 'ABIERTA')
            RETURNING id
            "#,
        )
        .bind(base_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        sqlx::query(
            r#"
            INSERT INTO work_orders (
                customer_code, sequential, customer_name, order_type, source_system, base_id,
                jireh_sucursal, scheduled_technician_id, order_date, scheduled_date,
                jireh_completed_at, jireh_official_status, is_excluded_from_ense, resolved_tab
            )
            VALUES ('710003', '000007103', 'Cliente Ejecutada', 'INSTALACION', 'JIREH_SPS', $1, 'BASE V71', $2, CURRENT_DATE, CURRENT_DATE, NOW(), 'TERMINADO', FALSE, 'EJECUTADA')
            "#,
        )
        .bind(base_id)
        .bind(tech_hist_id)
        .execute(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let ger_role: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        let admin_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('VTECHADMIN', 'Admin V71', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password("V71Adm#2026").map_err(|e| e.to_string())?)
        .bind(ger_role)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let ops_only_role: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, hierarchy_rank, is_active, permissions) VALUES ('V71_OPSONLY', 'Solo Ordenes V71', 50, TRUE, '{\"can_view_orders\":true,\"can_manage_orders\":true,\"can_view_catalog_technicians\":false,\"can_manage_catalog_technicians\":false}') RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let ops_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('VTECHOPS', 'Operador V71', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password("V71Ops#2026").map_err(|e| e.to_string())?)
        .bind(ops_only_role)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let (tok_adm, _) = create_user_session(&app_pool, admin_uid, None).await.map_err(|e| e.to_string())?;
        let (tok_ops, _) = create_user_session(&app_pool, ops_uid, None).await.map_err(|e| e.to_string())?;
        let csrf_adm = derive_csrf_token(&tok_adm);
        let csrf_ops = derive_csrf_token(&tok_ops);
        let ck_adm = format!("{}={}; {}={}", SESSION_COOKIE_NAME, tok_adm, CSRF_COOKIE_NAME, csrf_adm);
        let ck_ops = format!("{}={}; {}={}", SESSION_COOKIE_NAME, tok_ops, CSRF_COOKIE_NAME, csrf_ops);

        let client = reqwest::Client::new();
        let base_http = format!("http://{}", addr);

        // 1) Sin permiso de catálogo de técnicos -> 403 en include_inactive=true y export-excel
        let denied_inact = client
            .get(format!("{}/api/technicians?include_inactive=true", base_http))
            .header("Cookie", &ck_ops)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if denied_inact.status() != StatusCode::FORBIDDEN {
            return Err(format!("include_inactive sin permiso debió dar 403, dio {}", denied_inact.status()));
        }
        let denied_xlsx = client
            .get(format!("{}/api/technicians/export-excel", base_http))
            .header("Cookie", &ck_ops)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if denied_xlsx.status() != StatusCode::FORBIDDEN {
            return Err(format!("export-excel sin permiso debió dar 403, dio {}", denied_xlsx.status()));
        }

        // 1b) Jefatura (rango 80) con gestión de catálogo de técnicos pero SIN can_export_catalog_technicians -> 403 (Opción A)
        let jefe_no_export_role: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, hierarchy_rank, is_active, permissions) VALUES ('V71_JEFENOEXP', 'Jefe Sin Export Tech', 80, TRUE, '{\"can_view_catalogs_masters\":true,\"can_view_catalog_technicians\":true,\"can_manage_catalog_technicians\":true}') RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let jefe_no_exp_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('VTECHJEFE', 'Jefe Sin Export', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password("V71Jefe#2026").map_err(|e| e.to_string())?)
        .bind(jefe_no_export_role)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let (tok_jefe_no_exp, _) = create_user_session(&app_pool, jefe_no_exp_uid, None)
            .await
            .map_err(|e| e.to_string())?;
        let ck_jefe_no_exp = format!("{}={}", SESSION_COOKIE_NAME, tok_jefe_no_exp);
        let denied_jefe_xlsx = client
            .get(format!("{}/api/technicians/export-excel", base_http))
            .header("Cookie", &ck_jefe_no_exp)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if denied_jefe_xlsx.status() != StatusCode::FORBIDDEN {
            return Err(format!(
                "export-excel para Jefatura sin can_export_catalog_technicians debió dar 403, dio {}",
                denied_jefe_xlsx.status()
            ));
        }

        // 1c) Nivel inferior explícitamente autorizado por Gerencia (Solo vista + can_export_catalog_technicians=true) -> 200 OK
        let view_with_export_role: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, hierarchy_rank, is_active, permissions) VALUES ('V71_SUPEXPORT', 'Supervisor Export Tech', 50, TRUE, '{\"can_view_catalogs_masters\":true,\"can_view_catalog_technicians\":true,\"can_manage_catalog_technicians\":false,\"can_export_catalog_technicians\":true}') RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let sup_exp_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('VTECHSUPEXP', 'Sup Export', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password("V71SupExp#2026").map_err(|e| e.to_string())?)
        .bind(view_with_export_role)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let (tok_sup_exp, _) = create_user_session(&app_pool, sup_exp_uid, None)
            .await
            .map_err(|e| e.to_string())?;
        let ck_sup_exp = format!("{}={}", SESSION_COOKIE_NAME, tok_sup_exp);
        let allowed_sup_xlsx = client
            .get(format!("{}/api/technicians/export-excel", base_http))
            .header("Cookie", &ck_sup_exp)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if allowed_sup_xlsx.status() != StatusCode::OK {
            return Err(format!(
                "export-excel habilitado explícitamente por Gerencia debió dar 200, dio {}",
                allowed_sup_xlsx.status()
            ));
        }

        // 2) Desactivar sin observación válida (<5 chars) falla con 400
        let short_obs_res = client
            .post(format!("{}/api/technicians/{}/status", base_http, tech_hist_id))
            .header("Cookie", &ck_adm)
            .header("X-CSRF-Token", &csrf_adm)
            .json(&json!({ "is_active": false, "observation": "ok" }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if short_obs_res.status() != StatusCode::BAD_REQUEST {
            return Err(format!("Observación corta debió dar 400, dio {}", short_obs_res.status()));
        }

        // 3) Desactivar con observación obligatoria válida -> 200 OK y conserva conteo histórico
        let deact_res = client
            .post(format!("{}/api/technicians/{}/status", base_http, tech_hist_id))
            .header("Cookie", &ck_adm)
            .header("X-CSRF-Token", &csrf_adm)
            .json(&json!({ "is_active": false, "observation": "Baja definitiva por despido" }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if deact_res.status() != StatusCode::OK {
            let st = deact_res.status();
            let b = deact_res.text().await.unwrap_or_default();
            return Err(format!("Desactivación falló con {}: {}", st, b));
        }
        let deact_json: Value = deact_res.json().await.map_err(|e| e.to_string())?;
        if deact_json["is_active"].as_bool() != Some(false)
            || deact_json["status_note"].as_str() != Some("Baja definitiva por despido")
            || deact_json["total_orders_count"].as_i64() != Some(2)
        {
            return Err(format!("Respuesta de desactivación inesperada: {}", deact_json));
        }

        // 4) Selectores operativos (sin include_inactive) ya NO incluyen al técnico inactivo
        let active_sel: Vec<Value> = client
            .get(format!("{}/api/technicians", base_http))
            .header("Cookie", &ck_ops)
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        if active_sel.iter().any(|t| t["id"].as_str() == Some(&tech_hist_id.to_string())) {
            return Err("Técnico inactivo siguió apareciendo en selector operativo".to_string());
        }

        // 5) Intentar asignar nueva orden al inactivo falla con 400
        let assign_inact = client
            .post(format!("{}/api/orders/batch-schedule", base_http))
            .header("Cookie", &ck_ops)
            .header("X-CSRF-Token", &csrf_ops)
            .json(&json!({
                "order_ids": [order_unassigned_id],
                "scheduled_technician_id": tech_hist_id,
                "scheduled_date": chrono::Utc::now().date_naive().format("%Y-%m-%d").to_string(),
                "notes": "Prueba inactivo"
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let st_assign = assign_inact.status();
        let body_assign = assign_inact.text().await.unwrap_or_default();
        if st_assign != StatusCode::NOT_FOUND || !body_assign.to_lowercase().contains("inactivo") {
            return Err(format!("Asignar OT a técnico inactivo debió dar 404 con 'inactivo', dio {}: {}", st_assign, body_assign));
        }

        // 6) Realtime tracking y Matriz de Productividad conservan al técnico con órdenes/historial y omiten al inactivo con 0 actividad
        let rt_res: Value = client
            .get(format!("{}/api/technicians/realtime-tracking", base_http))
            .header("Cookie", &ck_adm)
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        let rt_techs = rt_res["technicians"].as_array().ok_or("rt technicians array")?;
        if !rt_techs.iter().any(|t| t["id"].as_str() == Some(&tech_hist_id.to_string()) && t["is_active"].as_bool() == Some(false)) {
            return Err(format!("Realtime tracking perdió técnico inactivo con OTs activas/ejecutadas: {:?}", rt_techs));
        }
        if rt_techs.iter().any(|t| t["full_name"].as_str() == Some("INACTIVO SIN ORDENES")) {
            return Err("Realtime tracking mostró técnico inactivo con 0 órdenes".to_string());
        }

        let month_str = chrono::Utc::now().format("%Y-%m").to_string();
        let prod_res: Value = client
            .get(format!("{}/api/dashboard/technicians-productivity?month={}", base_http, month_str))
            .header("Cookie", &ck_adm)
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        let prod_techs = prod_res["technicians"].as_array().ok_or("prod technicians array")?;
        if !prod_techs.iter().any(|t| t["technician_id"].as_str() == Some(&tech_hist_id.to_string()) && t["is_active"].as_bool() == Some(false) && t["total_executed"].as_i64() == Some(1)) {
            return Err(format!("Matriz de productividad perdió histórico de técnico desactivado: {:?}", prod_techs));
        }
        if prod_techs.iter().any(|t| t["full_name"].as_str() == Some("INACTIVO SIN ORDENES")) {
            return Err("Matriz de productividad mostró técnico inactivo sin actividad".to_string());
        }

        // 7) Exportación Excel del catálogo con filtro status=INACTIVE y búsqueda
        let xlsx_res = client
            .get(format!("{}/api/technicians/export-excel?status=INACTIVE&search=HISTORIAL", base_http))
            .header("Cookie", &ck_adm)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if xlsx_res.status() != StatusCode::OK {
            return Err(format!("export-excel de técnicos falló con {}", xlsx_res.status()));
        }
        let xlsx_bytes = xlsx_res.bytes().await.map_err(|e| e.to_string())?.to_vec();
        let mut book: Xlsx<_> = open_workbook_from_rs(Cursor::new(xlsx_bytes))
            .map_err(|e| format!("Xlsx de técnicos inválido: {e}"))?;
        let range = book
            .worksheet_range("Catálogo de Técnicos")
            .map_err(|e| format!("Falta hoja Catálogo de Técnicos: {e}"))?;
        if range.get_value((4, 1)) != Some(&Data::String("TECNICO CON HISTORIAL".to_string())) {
            return Err(format!("Nombre en Excel inesperado: {:?}", range.get_value((4, 1))));
        }
        if range.get_value((4, 8)) != Some(&Data::String("Inactivo".to_string())) {
            return Err(format!("Estado en Excel inesperado: {:?}", range.get_value((4, 8))));
        }
        if range.get_value((4, 9)) != Some(&Data::String("Baja definitiva por despido".to_string())) {
            return Err(format!("Observación en Excel inesperada: {:?}", range.get_value((4, 9))));
        }
        if range.get_value((5, 0)).is_some() {
            return Err("Filtro status=INACTIVE&search=HISTORIAL debió exportar solo 1 técnico".to_string());
        }

        // 8) Orden abierta sigue vinculada intacta al técnico en BD
        let linked_after: Option<Uuid> = sqlx::query_scalar("SELECT scheduled_technician_id FROM work_orders WHERE id = $1")
            .bind(order_open_id)
            .fetch_one(&app_pool)
            .await
            .map_err(|e| e.to_string())?;
        if linked_after != Some(tech_hist_id) {
            return Err("Desactivar técnico no debe desvincular work_orders".to_string());
        }

        // 9) Reactivación devuelve al selector activo y registra nueva observación
        let react_res = client
            .post(format!("{}/api/technicians/{}/status", base_http, tech_hist_id))
            .header("Cookie", &ck_adm)
            .header("X-CSRF-Token", &csrf_adm)
            .json(&json!({ "is_active": true, "observation": "Reingreso aprobado por gerencia" }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if react_res.status() != StatusCode::OK {
            return Err(format!("Reactivación falló con {}", react_res.status()));
        }
        let active_after: Vec<Value> = client
            .get(format!("{}/api/technicians", base_http))
            .header("Cookie", &ck_ops)
            .send()
            .await
            .map_err(|e| e.to_string())?
            .json()
            .await
            .map_err(|e| e.to_string())?;
        if !active_after.iter().any(|t| t["id"].as_str() == Some(&tech_hist_id.to_string())) {
            return Err("Técnico reactivado debió volver al selector operativo".to_string());
        }

        // 10) Verificar respaldo portable exporta status_note y status_changed_by_name
        let bk_resp = client
            .post(format!("{}/api/settings/backup/export", base_http))
            .header("Cookie", &ck_adm)
            .header("X-CSRF-Token", &csrf_adm)
            .json(&json!({
                "include_users": true,
                "include_orders": false,
                "include_checklists": false,
                "confirm_password": "V71Adm#2026"
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if bk_resp.status() != StatusCode::OK {
            return Err(format!("Backup export V71 falló con {}", bk_resp.status()));
        }
        let backup_bytes = bk_resp.bytes().await.map_err(|e| e.to_string())?.to_vec();
        let parsed_bk = crate::services::state_backup::parse_and_verify_backup_zip_sync(&backup_bytes)
            .map_err(|e| format!("Backup con v71 inválido: {:?}", e))?;
        let bk_tech = parsed_bk
            .state
            .technicians
            .iter()
            .find(|t| t.id == tech_hist_id)
            .ok_or("Técnico faltante en respaldo")?;
        if bk_tech.status_note.as_deref() != Some("Reingreso aprobado por gerencia") {
            return Err(format!("Respaldo no preservó status_note: {:?}", bk_tech.status_note));
        }

        srv_handle.abort();
        app_pool.close().await;
        admin_pool.close().await;
        Ok(())
    }
    .await;

    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", iso_db))
        .execute(&pool)
        .await;
    role_guard.restore().await;
    if let Err(e) = res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn order_unassign_and_technician_dependencies_e2e() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter("warn")
        .with_test_writer()
        .try_init();
    let pool = connect_test_pool().await;
    let role_guard = IsolatedPgRoleGuard::acquire(&pool, &["jantrar_app", "jantrar_migrator"]).await;
    let tag = alpha_tag();

    let base_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL requerida");
    let iso_db = format!("ordexa_unassign_dep_{}", tag.to_lowercase());
    sqlx::query(&format!("CREATE DATABASE \"{}\"", iso_db))
        .execute(&pool)
        .await
        .expect("crear BD aislada unassign/dep");

    let res: Result<(), String> = async {
        let mut adm_u = url::Url::parse(&base_url).map_err(|e| e.to_string())?;
        adm_u.set_path(&format!("/{}", iso_db));
        let mut app_u = adm_u.clone();
        let admin_pool = create_pool(adm_u.as_str()).await.map_err(|e| e.to_string())?;
        run_migrations(&admin_pool).await.map_err(|e| e.to_string())?;
        sqlx::raw_sql(include_str!("../scripts/harden_pg_roles_and_audit.sql"))
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        let app_pw = format!("UnassignDep!{}", tag);
        sqlx::raw_sql(&format!(
            "ALTER ROLE jantrar_app WITH PASSWORD '{}';",
            app_pw.replace('\'', "''")
        ))
        .execute(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let _ = app_u.set_username("jantrar_app");
        let _ = app_u.set_password(Some(&app_pw));
        let app_pool = create_pool(app_u.as_str()).await.map_err(|e| e.to_string())?;

        let mut cfg = Config::from_env();
        cfg.cookie_secure = false;
        let router = crate::build_app_router(Some(Arc::new(app_pool.clone())), cfg)
            .map_err(|e| e.to_string())?;
        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let srv_handle = tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                router.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await;
        });

        let contractor_id: Uuid = sqlx::query_scalar(
            "INSERT INTO contractors (name, is_active) VALUES ('Contratista Dep', TRUE) RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let base_sps: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ('SPSU', 'SAN PEDRO SULA', TRUE) RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let base_other: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ('TEGU', 'TEGUCIGALPA', TRUE) RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        sqlx::query(
            "INSERT INTO external_systems (code, name, is_active) VALUES ('JIREH_SPS', 'JIREH SPS', TRUE), ('OTRO_SYS', 'Otro Sistema', TRUE) ON CONFLICT (code) DO NOTHING",
        )
        .execute(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let tech_luis_id: Uuid = sqlx::query_scalar(
            "INSERT INTO technicians (code, full_name, base_id, contractor_id, crew_role, is_active) VALUES ('0501199200011', 'LUIS FERNANDO HERRERA', $1, $2, 'LIDER', TRUE) RETURNING id",
        )
        .bind(base_sps)
        .bind(contractor_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let tech_mct_id: Uuid = sqlx::query_scalar(
            "INSERT INTO technicians (code, full_name, base_id, contractor_id, crew_role, is_active) VALUES ('0501199200022', 'MCT SPS', $1, $2, 'LIDER', TRUE) RETURNING id",
        )
        .bind(base_sps)
        .bind(contractor_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let tech_blocked_id: Uuid = sqlx::query_scalar(
            "INSERT INTO technicians (code, full_name, base_id, contractor_id, crew_role, is_active) VALUES ('0501199200033', 'TECNICO BLOQUEADO RUTA', $1, $2, 'LIDER', TRUE) RETURNING id",
        )
        .bind(base_sps)
        .bind(contractor_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        // Mapeo JIREH que vincula texto origen a MCT SPS
        sqlx::query(
            "INSERT INTO jireh_technician_mappings (jireh_tech_name, technician_id) VALUES ('SAN PEDRO SULA MESA DE CONTROL', $1)",
        )
        .bind(tech_mct_id)
        .execute(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        // Orden ANULADA con origen JIREH = SAN PEDRO SULA MESA DE CONTROL y prog interno = LUIS (y antes pasada luego a clear_technician)
        let today = chrono::Utc::now().date_naive();
        let order_anul_id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO work_orders (
                customer_code, sequential, customer_name, order_type, source_system, base_id,
                jireh_sucursal, jireh_official_status, jireh_official_tech, resolved_jireh_tech_id,
                scheduled_technician_id, scheduled_date, order_date, is_excluded_from_ense, resolved_tab
            )
            VALUES (
                '20884', '000006084', 'SAMUEL ANTONIO CASTRO', 'REPARACION DE INTERNET',
                'JIREH_SPS', $1, 'SAN PEDRO SULA', 'ANULADO',
                'SAN PEDRO SULA MESA DE CONTROL', $2, $3, $4, $4, FALSE, 'ANULADA'
            )
            RETURNING id
            "#,
        )
        .bind(base_sps)
        .bind(tech_mct_id)
        .bind(tech_luis_id)
        .bind(today)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        // Simular fila residual de asignación AUTO_FIRST_ORDER en Luis + MCT SPS con una OT en OTRO_SYS
        let order_foreign_id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO work_orders (
                customer_code, sequential, customer_name, order_type, source_system, base_id,
                scheduled_technician_id, scheduled_date, order_date, is_excluded_from_ense, resolved_tab
            )
            VALUES ('99887', '000099887', 'CLIENTE SECRETO OTRO SYS', 'REPARACION', 'OTRO_SYS', $1, $2, $3, $3, FALSE, 'ABIERTA')
            RETURNING id
            "#,
        )
        .bind(base_sps)
        .bind(tech_blocked_id)
        .bind(today)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        sqlx::query(
            "INSERT INTO technician_route_history (work_order_id, technician_id, route_date, outcome, mct_label_snapshot, is_valid) VALUES ($1, $2, $3, 'ASSIGNED', 'Confirmada', TRUE)",
        )
        .bind(order_foreign_id)
        .bind(tech_blocked_id)
        .bind(today)
        .execute(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        // Usuario gerencia y usuario sin permiso de catálogo / con alcance parcial
        let ger_role: Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1")
            .fetch_one(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        let adm_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('UDEPADM', 'Admin Dep', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password("UdepAdm#2026").map_err(|e| e.to_string())?)
        .bind(ger_role)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let scoped_role: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, hierarchy_rank, is_active, permissions) VALUES ('UDEP_SCOPED', 'Vista Scoped', 60, TRUE, '{\"can_view_catalogs_masters\":true,\"can_view_catalog_technicians\":true}') RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let scoped_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('UDEPSCOPED', 'Scoped SPS', $1, $2, FALSE, FALSE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password("UdepScp#2026").map_err(|e| e.to_string())?)
        .bind(scoped_role)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2)")
            .bind(scoped_uid)
            .bind(base_sps)
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO user_systems (user_id, system_id) SELECT $1, id FROM external_systems WHERE code = 'JIREH_SPS' LIMIT 1")
            .bind(scoped_uid)
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;

        let other_base_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('UDEPTEGU', 'Scoped Tegu', $1, $2, FALSE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password("UdepTeg#2026").map_err(|e| e.to_string())?)
        .bind(scoped_role)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2)")
            .bind(other_base_uid)
            .bind(base_other)
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;

        let (tok_adm, _) = create_user_session(&app_pool, adm_uid, None).await.map_err(|e| e.to_string())?;
        let (tok_scp, _) = create_user_session(&app_pool, scoped_uid, None).await.map_err(|e| e.to_string())?;
        let (tok_oth, _) = create_user_session(&app_pool, other_base_uid, None).await.map_err(|e| e.to_string())?;
        let csrf_adm = derive_csrf_token(&tok_adm);
        let ck_adm = format!("{}={}; {}={}", SESSION_COOKIE_NAME, tok_adm, CSRF_COOKIE_NAME, csrf_adm);
        let ck_scp = format!("{}={}", SESSION_COOKIE_NAME, tok_scp);
        let ck_oth = format!("{}={}", SESSION_COOKIE_NAME, tok_oth);

        let client = reqwest::Client::new();
        let base_http = format!("http://{}", addr);

        // 1) Asignar luego quitar técnico desde Ficha y Gestión (clear_technician=true, was_in_route=false)
        let bad_conflict = client
            .post(format!("{}/api/orders/{}/logs", base_http, order_anul_id))
            .header("Cookie", &ck_adm)
            .header("X-CSRF-Token", &csrf_adm)
            .json(&json!({
                "scheduled_technician_id": tech_luis_id,
                "clear_technician": true,
                "expected_version": 1
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if bad_conflict.status() != StatusCode::BAD_REQUEST {
            return Err(format!("clear_technician + tech_id debió dar 400, dio {}", bad_conflict.status()));
        }

        // Simular fila diaria FREE residual en Luis para probar que no bloquea posterior borrado
        sqlx::query(
            "INSERT INTO technician_daily_assignments (technician_id, work_date, role_source, shortage_justified) VALUES ($1, $2, 'FREE', FALSE)",
        )
        .bind(tech_luis_id)
        .bind(today)
        .execute(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        // Versión incorrecta debe fallar con 409 porque clear_technician muta la orden
        let stale_ver = client
            .post(format!("{}/api/orders/{}/logs", base_http, order_anul_id))
            .header("Cookie", &ck_adm)
            .header("X-CSRF-Token", &csrf_adm)
            .json(&json!({
                "clear_technician": true,
                "was_in_route": false,
                "expected_version": 999
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if stale_ver.status() != StatusCode::CONFLICT {
            return Err(format!("clear_technician con version obsoleta debió dar 409, dio {}", stale_ver.status()));
        }

        // Desasignación válida limpia scheduled_technician_id en BD y registra título descriptivo
        let clear_res = client
            .post(format!("{}/api/orders/{}/logs", base_http, order_anul_id))
            .header("Cookie", &ck_adm)
            .header("X-CSRF-Token", &csrf_adm)
            .json(&json!({
                "clear_technician": true,
                "clear_date": true,
                "was_in_route": false,
                "expected_version": 1
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if clear_res.status() != StatusCode::OK {
            let st = clear_res.status();
            let txt = clear_res.text().await.unwrap_or_default();
            return Err(format!("clear_technician válido falló con {}: {}", st, txt));
        }
        let log_json: Value = clear_res.json().await.map_err(|e| e.to_string())?;
        if log_json["title"].as_str() != Some("Retiro de técnico asignado") {
            return Err(format!("Título inesperado al retirar técnico: {:?}", log_json["title"]));
        }

        let (sched_tech_after, sched_date_after): (Option<Uuid>, Option<chrono::NaiveDate>) =
            sqlx::query_as("SELECT scheduled_technician_id, scheduled_date FROM work_orders WHERE id = $1")
                .bind(order_anul_id)
                .fetch_one(&app_pool)
                .await
                .map_err(|e| e.to_string())?;
        if sched_tech_after.is_some() || sched_date_after.is_some() {
            return Err(format!(
                "scheduled_technician_id y scheduled_date debieron quedar NULL, quedaron {:?} / {:?}",
                sched_tech_after, sched_date_after
            ));
        }

        // 2) Luis solo tiene fila residual 'FREE' vacía -> ahora DELETE /api/technicians/{id} debe limpiar esa fila y permitir 204
        let del_luis = client
            .delete(format!("{}/api/technicians/{}", base_http, tech_luis_id))
            .header("Cookie", &ck_adm)
            .header("X-CSRF-Token", &csrf_adm)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if del_luis.status() != StatusCode::NO_CONTENT {
            let st = del_luis.status();
            let txt = del_luis.text().await.unwrap_or_default();
            return Err(format!("DELETE de técnico con solo fila FREE vacía debió dar 204, dio {}: {}", st, txt));
        }

        // 3) MCT SPS tiene orden 20884 en Anuladas vinculada vía HOMOLOGADO_JIREH ('SAN PEDRO SULA MESA DE CONTROL')
        let dep_mct_res = client
            .get(format!("{}/api/technicians/{}/dependencies", base_http, tech_mct_id))
            .header("Cookie", &ck_adm)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if dep_mct_res.status() != StatusCode::OK {
            return Err(format!("GET dependencies MCT falló con {}", dep_mct_res.status()));
        }
        let dep_mct: Value = dep_mct_res.json().await.map_err(|e| e.to_string())?;
        if dep_mct["can_delete"].as_bool() != Some(true) {
            return Err(format!("MCT sin rutas ni checklists debió permitir can_delete=true: {:?}", dep_mct));
        }
        let mct_orders = dep_mct["orders"].as_array().ok_or("orders array faltante")?;
        if !mct_orders.iter().any(|o| {
            o["customer_code"].as_str() == Some("20884")
                && o["tab_bucket"].as_str() == Some("Anuladas")
                && o["link_type"].as_str() == Some("HOMOLOGADO_JIREH")
        }) {
            return Err(format!("No apareció la OT 20884 en Anuladas bajo HOMOLOGADO_JIREH: {:?}", mct_orders));
        }

        // 4) Bloqueo de base externa (403) y enmascaramiento de sistema fuera de alcance en dependencies
        let oth_res = client
            .get(format!("{}/api/technicians/{}/dependencies", base_http, tech_blocked_id))
            .header("Cookie", &ck_oth)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if oth_res.status() != StatusCode::FORBIDDEN {
            return Err(format!("Usuario de otra base debió recibir 403 en dependencies, recibió {}", oth_res.status()));
        }

        let scp_res = client
            .get(format!("{}/api/technicians/{}/dependencies", base_http, tech_blocked_id))
            .header("Cookie", &ck_scp)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if scp_res.status() != StatusCode::OK {
            return Err(format!("Scoped user SPS falló en dependencies: {}", scp_res.status()));
        }
        let scp_json: Value = scp_res.json().await.map_err(|e| e.to_string())?;
        if scp_json["can_delete"].as_bool() != Some(false) {
            return Err("Técnico con ruta debe reportar can_delete=false".to_string());
        }
        if scp_json["hidden_scope_orders_count"].as_i64() != Some(1) {
            return Err(format!("hidden_scope_orders_count debió ser 1, fue {:?}", scp_json["hidden_scope_orders_count"]));
        }
        let routes_scp = scp_json["route_history"].as_array().ok_or("route_history faltante")?;
        if routes_scp.is_empty()
            || routes_scp[0]["masked_scope"].as_bool() != Some(true)
            || routes_scp[0]["customer_code"].as_str().is_some()
        {
            return Err(format!("route_history debió enmascarar OT de sistema externo: {:?}", routes_scp));
        }

        // 5) Admin consulta dependencies y DELETE /api/technicians/{id} -> 409 con código de OT concreto
        let adm_blk_res = client
            .get(format!("{}/api/technicians/{}/dependencies", base_http, tech_blocked_id))
            .header("Cookie", &ck_adm)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let adm_blk_json: Value = adm_blk_res.json().await.map_err(|e| e.to_string())?;
        let adm_routes = adm_blk_json["route_history"].as_array().ok_or("admin routes faltante")?;
        if adm_routes.is_empty() || adm_routes[0]["customer_code"].as_str() != Some("99887") {
            return Err(format!("Admin no vio customer_code 99887 en route_history: {:?}", adm_routes));
        }

        let del_blk = client
            .delete(format!("{}/api/technicians/{}", base_http, tech_blocked_id))
            .header("Cookie", &ck_adm)
            .header("X-CSRF-Token", &csrf_adm)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if del_blk.status() != StatusCode::CONFLICT {
            return Err(format!("DELETE bloqueado por ruta debió dar 409, dio {}", del_blk.status()));
        }
        let del_blk_msg = del_blk.text().await.unwrap_or_default();
        if !del_blk_msg.contains("99887") {
            return Err(format!("Mensaje 409 debió incluir la OT ejemplo 99887, dijo: {}", del_blk_msg));
        }

        srv_handle.abort();
        app_pool.close().await;
        admin_pool.close().await;
        Ok(())
    }
    .await;

    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", iso_db))
        .execute(&pool)
        .await;
    role_guard.restore().await;
    if let Err(e) = res {
        panic!("{}", e);
    }
}

#[tokio::test]
async fn governance_delete_technician_preserving_logs_and_stale_jireh_sync_e2e() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter("warn")
        .with_test_writer()
        .try_init();
    let pool = connect_test_pool().await;
    let role_guard = IsolatedPgRoleGuard::acquire(&pool, &["jantrar_app", "jantrar_migrator"]).await;
    let tag = alpha_tag();

    let base_url = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("TEST_DATABASE_URL requerida");
    let iso_db = format!("ordexa_gov_del_{}", tag.to_lowercase());
    sqlx::query(&format!("CREATE DATABASE \"{}\"", iso_db))
        .execute(&pool)
        .await
        .expect("crear BD aislada gov delete");

    let res: Result<(), String> = async {
        let mut adm_u = url::Url::parse(&base_url).map_err(|e| e.to_string())?;
        adm_u.set_path(&format!("/{}", iso_db));
        let mut app_u = adm_u.clone();
        let admin_pool = create_pool(adm_u.as_str()).await.map_err(|e| e.to_string())?;
        run_migrations(&admin_pool).await.map_err(|e| e.to_string())?;
        sqlx::raw_sql(include_str!("../scripts/harden_pg_roles_and_audit.sql"))
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        let app_pw = format!("GovDel!{}", tag);
        sqlx::raw_sql(&format!(
            "ALTER ROLE jantrar_app WITH PASSWORD '{}';",
            app_pw.replace('\'', "''")
        ))
        .execute(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let _ = app_u.set_username("jantrar_app");
        let _ = app_u.set_password(Some(&app_pw));
        let app_pool = create_pool(app_u.as_str()).await.map_err(|e| e.to_string())?;

        let mut cfg = Config::from_env();
        cfg.cookie_secure = false;
        let router = crate::build_app_router(Some(Arc::new(app_pool.clone())), cfg)
            .map_err(|e| e.to_string())?;
        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let srv_handle = tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                router.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await;
        });

        let contractor_id: Uuid = sqlx::query_scalar(
            "INSERT INTO contractors (name, is_active) VALUES ('Cable net Broadband / Grupo Multicables', TRUE) RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let base_sps: Uuid = sqlx::query_scalar(
            "INSERT INTO bases (code, name, is_active) VALUES ('GVSPS', 'SAN PEDRO SULA', TRUE) RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let tech_mct_id: Uuid = sqlx::query_scalar(
            "INSERT INTO technicians (code, full_name, base_id, contractor_id, crew_role, is_active) VALUES ('0000000000000', 'MCT SPS', NULL, $1, 'LIDER', TRUE) RETURNING id",
        )
        .bind(contractor_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let tech_ck_id: Uuid = sqlx::query_scalar(
            "INSERT INTO technicians (code, full_name, base_id, contractor_id, crew_role, is_active) VALUES ('0501199300099', 'TECNICO CON AUDITORIA', $1, $2, 'LIDER', TRUE) RETURNING id",
        )
        .bind(base_sps)
        .bind(contractor_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        // Usuario de Gobernanza Global (rango 100 + all_bases + all_systems + can_manage_governance)
        let gov_role_id: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, hierarchy_rank, is_active, permissions) VALUES ('GOV_PRUEBA', 'Gobernanza Prueba', 100, TRUE, '{\"can_view_governance\":true,\"can_manage_governance\":true,\"can_view_catalogs_masters\":true,\"can_view_catalog_technicians\":true,\"can_manage_catalog_technicians\":true,\"can_view_orders\":true}') RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let gov_pw = "GovPass#2026";
        let gov_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('GOBERNANZATEST', 'Usuario Gobernanza', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password(gov_pw).map_err(|e| e.to_string())?)
        .bind(gov_role_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        // Usuario Jefatura sin Gobernanza (rango 80, gestiona catálogo técnicos pero SIN permiso de Gobernanza)
        let mgr_role_id: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (code, name, hierarchy_rank, is_active, permissions) VALUES ('JEF_SIN_GOV', 'Jefatura Sin Gov', 80, TRUE, '{\"can_view_catalogs_masters\":true,\"can_view_catalog_technicians\":true,\"can_manage_catalog_technicians\":true}') RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        let mgr_uid: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password) VALUES ('JEFSINGOV', 'Jefe Sin Gov', $1, $2, TRUE, TRUE, TRUE, FALSE) RETURNING id",
        )
        .bind(hash_password("JefePass#2026").map_err(|e| e.to_string())?)
        .bind(mgr_role_id)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        // Crear órdenes con logs mencionando 'MCT SPS', una con vínculo huérfano resolved_jireh_tech_id (0 filas en jireh_technician_mappings)
        let d1 = chrono::NaiveDate::from_ymd_opt(2026, 12, 17).unwrap();
        let d2 = chrono::NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
        let d3 = chrono::NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();

        let wo_jireh_stale: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO work_orders (
                customer_code, sequential, customer_name, order_type, source_system, base_id,
                jireh_official_status, jireh_official_tech, resolved_jireh_tech_id,
                order_date, is_excluded_from_ense, resolved_tab
            )
            VALUES ('41091', '000041091', 'ALMA LILIBETH RAMIREZ CRUZ', 'INSTALACION', 'JIREH_SPS', $1, 'TERMINADO', 'LUIS FERNANDO HERRERA', $2, $3, FALSE, 'EJECUTADA')
            RETURNING id
            "#,
        )
        .bind(base_sps)
        .bind(tech_mct_id)
        .bind(d3)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let wo_anul: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO work_orders (
                customer_code, sequential, customer_name, order_type, source_system, base_id,
                jireh_official_status, jireh_official_tech, order_date, is_excluded_from_ense, resolved_tab
            )
            VALUES ('20002', '000020002', 'CLIENTE ANULADA HIST', 'REPARACION', 'JIREH_SPS', $1, 'ANULADO', 'SAN PEDRO SULA MESA DE CONTROL', $2, FALSE, 'ANULADA')
            RETURNING id
            "#,
        )
        .bind(base_sps)
        .bind(d2)
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        // Logs previos mencionando a MCT SPS en work_order_logs y system_activity_logs
        sqlx::query(
            "INSERT INTO work_order_logs (work_order_id, user_id, action_type, title, notes) VALUES ($1, $2, 'ASIGNACION', 'Asignación inicial', 'Asignado temporalmente a MCT SPS en pruebas'), ($3, $2, 'DESASIGNACION', 'Retiro de ruta', 'Retirado de MCT SPS antes de anulación')",
        )
        .bind(wo_jireh_stale)
        .bind(gov_uid)
        .bind(wo_anul)
        .execute(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        sqlx::query(
            "INSERT INTO system_activity_logs (module, action_type, title, details, target_label) VALUES ('TECNICOS', 'EVENTO_PREVIO', 'Mención previa', 'MCT SPS participó en prueba de despacho', 'MCT SPS')",
        )
        .execute(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        // 6 eventos de ruta UNASSIGNED_ROUTE + 3 turnos diarios (d1, d2, d3) como en la captura real
        for (idx, dt) in [d1, d1, d2, d2, d3, d3].iter().enumerate() {
            let wo_ref = if idx % 2 == 0 { wo_jireh_stale } else { wo_anul };
            sqlx::query(
                "INSERT INTO technician_route_history (work_order_id, technician_id, route_date, outcome, mct_label_snapshot, notes, is_valid) VALUES ($1, $2, $3, 'UNASSIGNED_ROUTE', 'Sin etiqueta', $4, TRUE) ON CONFLICT (work_order_id, technician_id, route_date) DO NOTHING",
            )
            .bind(wo_ref)
            .bind(tech_mct_id)
            .bind(*dt)
            .bind(format!("Evento histórico MCT #{}", idx + 1))
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        }
        for dt in [d1, d2, d3] {
            sqlx::query(
                "INSERT INTO technician_daily_assignments (technician_id, work_date, assigned_category_code, role_source) VALUES ($1, $2, 'INSTALACION', 'AUTO_FIRST_ORDER')",
            )
            .bind(tech_mct_id)
            .bind(dt)
            .execute(&admin_pool)
            .await
            .map_err(|e| e.to_string())?;
        }

        // Técnico con checklist finalizado debe seguir protegido incluso ante Gobernanza
        let tpl_id: Uuid = sqlx::query_scalar(
            "INSERT INTO checklist_templates (code, name, category_tag, pass_score_pct, is_active) VALUES ('TPL_GOV_GUARD', 'Auditoria Guard', 'GENERAL', 80, TRUE) RETURNING id",
        )
        .fetch_one(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;
        sqlx::query(
            "INSERT INTO checklist_inspections (template_id, template_name_snapshot, technician_id, technician_name_snapshot, inspector_user_id, inspector_name_snapshot, inspection_date, earned_points, max_points, score_pct, result_status, workflow_status) VALUES ($1, 'Auditoria Guard', $2, 'TECNICO CON AUDITORIA', $3, 'Usuario Gobernanza', $4, 100, 100, 100.00, 'APROBADO', 'FINALIZADA')",
        )
        .bind(tpl_id)
        .bind(tech_ck_id)
        .bind(gov_uid)
        .bind(d3)
        .execute(&admin_pool)
        .await
        .map_err(|e| e.to_string())?;

        let (tok_gov, _) = create_user_session(&app_pool, gov_uid, None).await.map_err(|e| e.to_string())?;
        let (tok_mgr, _) = create_user_session(&app_pool, mgr_uid, None).await.map_err(|e| e.to_string())?;
        let csrf_gov = derive_csrf_token(&tok_gov);
        let csrf_mgr = derive_csrf_token(&tok_mgr);
        let ck_gov = format!("{}={}; {}={}", SESSION_COOKIE_NAME, tok_gov, CSRF_COOKIE_NAME, csrf_gov);
        let ck_mgr = format!("{}={}; {}={}", SESSION_COOKIE_NAME, tok_mgr, CSRF_COOKIE_NAME, csrf_mgr);

        let client = reqwest::Client::new();
        let base_http = format!("http://{}", addr);

        // 1) Jefe SIN Gobernanza no puede ejecutar sync-jireh-links ni governance-delete (403)
        let denied_sync = client
            .post(format!("{}/api/technicians/{}/sync-jireh-links", base_http, tech_mct_id))
            .header("Cookie", &ck_mgr)
            .header("X-CSRF-Token", &csrf_mgr)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if denied_sync.status() != StatusCode::FORBIDDEN {
            return Err(format!("sync-jireh-links sin gobernanza debió dar 403, dio {}", denied_sync.status()));
        }

        let denied_purge = client
            .post(format!("{}/api/technicians/{}/governance-delete", base_http, tech_mct_id))
            .header("Cookie", &ck_mgr)
            .header("X-CSRF-Token", &csrf_mgr)
            .json(&json!({ "reason": "Intento sin gobernanza", "confirm_password": "JefePass#2026" }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if denied_purge.status() != StatusCode::FORBIDDEN {
            return Err(format!("governance-delete sin gobernanza debió dar 403, dio {}", denied_purge.status()));
        }

        // 2) Usuario de Gobernanza limpia vínculo huérfano JIREH (JIREH: 1 con 0 mapeos -> 0)
        let sync_res = client
            .post(format!("{}/api/technicians/{}/sync-jireh-links", base_http, tech_mct_id))
            .header("Cookie", &ck_gov)
            .header("X-CSRF-Token", &csrf_gov)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if sync_res.status() != StatusCode::OK {
            return Err(format!("sync-jireh-links con Gobernanza falló: {}", sync_res.status()));
        }
        let sync_json: Value = sync_res.json().await.map_err(|e| e.to_string())?;
        if sync_json["cleared_orders_count"].as_i64() != Some(1) {
            return Err(format!("sync-jireh-links debió limpiar 1 orden residual: {:?}", sync_json));
        }

        // 3) Borrado normal sigue bloqueado (409) preservando ON DELETE RESTRICT por rutas/turnos
        let norm_del = client
            .delete(format!("{}/api/technicians/{}", base_http, tech_mct_id))
            .header("Cookie", &ck_gov)
            .header("X-CSRF-Token", &csrf_gov)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if norm_del.status() != StatusCode::CONFLICT {
            return Err(format!("DELETE normal con rutas debió dar 409, dio {}", norm_del.status()));
        }

        // 4) Contraseña inválida en governance-delete falla y audita; motivo corto da 400
        let bad_pw = client
            .post(format!("{}/api/technicians/{}/governance-delete", base_http, tech_mct_id))
            .header("Cookie", &ck_gov)
            .header("X-CSRF-Token", &csrf_gov)
            .json(&json!({ "reason": "Depurar MCT SPS", "confirm_password": "WrongPassword!" }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if bad_pw.status().is_success() {
            return Err("Contraseña incorrecta no debió autorizar governance-delete".to_string());
        }

        // 5) Técnico con checklist finalizado sigue protegido (409) incluso en governance-delete
        let ck_guard = client
            .post(format!("{}/api/technicians/{}/governance-delete", base_http, tech_ck_id))
            .header("Cookie", &ck_gov)
            .header("X-CSRF-Token", &csrf_gov)
            .json(&json!({ "reason": "Intentar borrar técnico con checklist", "confirm_password": gov_pw }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if ck_guard.status() != StatusCode::CONFLICT {
            return Err(format!("Técnico con checklist debió dar 409 incluso en Gobernanza, dio {}", ck_guard.status()));
        }

        // 6) Gobernanza ejecuta governance-delete sobre MCT SPS -> 200 OK y conserva OTs + bitácoras + menciones
        let purge_res = client
            .post(format!("{}/api/technicians/{}/governance-delete", base_http, tech_mct_id))
            .header("Cookie", &ck_gov)
            .header("X-CSRF-Token", &csrf_gov)
            .json(&json!({ "reason": "Usuario temporal MCT ya no requerido en catálogo", "confirm_password": gov_pw }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if purge_res.status() != StatusCode::OK {
            let st = purge_res.status();
            let txt = purge_res.text().await.unwrap_or_default();
            return Err(format!("governance-delete válido falló con {}: {}", st, txt));
        }
        let purge_json: Value = purge_res.json().await.map_err(|e| e.to_string())?;
        if purge_json["success"].as_bool() != Some(true)
            || purge_json["archived_daily_assignments"].as_i64() != Some(3)
        {
            return Err(format!("Respuesta inesperada de governance-delete: {:?}", purge_json));
        }

        // Verificar eliminación del catálogo y preservación íntegra de órdenes, bitácoras y auditoría inmutable
        let tech_exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM technicians WHERE id = $1)")
            .bind(tech_mct_id)
            .fetch_one(&app_pool)
            .await
            .map_err(|e| e.to_string())?;
        if tech_exists {
            return Err("MCT SPS debió quedar eliminado de technicians".to_string());
        }

        let wo_logs_preserved: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM work_order_logs WHERE notes ILIKE '%MCT SPS%'",
        )
        .fetch_one(&app_pool)
        .await
        .map_err(|e| e.to_string())?;
        if wo_logs_preserved != 2 {
            return Err(format!("Se esperaban 2 menciones preservadas en work_order_logs, hubo {}", wo_logs_preserved));
        }

        let origin_txt: Option<String> = sqlx::query_scalar(
            "SELECT jireh_official_tech FROM work_orders WHERE id = $1",
        )
        .bind(wo_anul)
        .fetch_one(&app_pool)
        .await
        .map_err(|e| e.to_string())?;
        if origin_txt.as_deref() != Some("SAN PEDRO SULA MESA DE CONTROL") {
            return Err(format!("Texto original de JIREH debió conservarse intacto: {:?}", origin_txt));
        }

        let gov_audit_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM system_activity_logs WHERE action_type = 'TECNICO_PURGADO_GOBERNANZA' AND target_label = 'MCT SPS'",
        )
        .fetch_one(&app_pool)
        .await
        .map_err(|e| e.to_string())?;
        let prior_mentions: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM system_activity_logs WHERE target_label = 'MCT SPS'",
        )
        .fetch_one(&app_pool)
        .await
        .map_err(|e| e.to_string())?;
        if gov_audit_count != 1 || prior_mentions < 2 {
            return Err(format!("Logs de Gobernanza/menciones incompletos: gov={} total_mct={}", gov_audit_count, prior_mentions));
        }

        srv_handle.abort();
        app_pool.close().await;
        admin_pool.close().await;
        Ok(())
    }
    .await;

    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)", iso_db))
        .execute(&pool)
        .await;
    role_guard.restore().await;
    if let Err(e) = res {
        panic!("{}", e);
    }
}
