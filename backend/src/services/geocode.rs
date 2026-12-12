use axum::http::StatusCode;
use reqwest::redirect::Policy;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration as StdDuration, Instant};
use tokio::sync::{Mutex as TokioMutex, Notify};
use tracing::{error, warn};
use url::Url;

use crate::config::Config;
use crate::models::GeocodeColoniaResponse;

const POSITIVE_CACHE_TTL_DAYS: i64 = 30;
const NEGATIVE_CACHE_TTL_HOURS: i64 = 24;
const DEFAULT_MIN_INTERVAL_MS: u64 = 1_100;
const MAX_COLONIA_LEN: usize = 100;
const MAX_CITY_LEN: usize = 80;
const CONNECT_TIMEOUT_SECS: u64 = 4;
const REQUEST_TIMEOUT_SECS: u64 = 8;

const FORBIDDEN_PII_OR_STREET_TOKENS: &[&str] = &[
    "TEL",
    "CEL",
    "TELEFONO",
    "TELEFONOS",
    "TELÉFONO",
    "TELÉFONOS",
    "CLIENTE",
    "CONTRATO",
    "IDENTIDAD",
    "DPI",
    "RTN",
    "CORREO",
    "EMAIL",
    "CASA",
    "LOTE",
    "APARTAMENTO",
    "DEPTO",
    "EDIFICIO",
    "AVENIDA",
    "AVE",
    "CALLE",
    "NO",
];

#[derive(Debug, Clone)]
pub struct CleanGeocodeInput {
    pub cache_key: String,
    pub colonia_normalized: String,
    pub city_normalized: String,
    pub query_text: String,
}

#[derive(Deserialize)]
struct NominatimSearchItem {
    lat: String,
    lon: String,
    display_name: Option<String>,
}

struct InFlightGuard {
    map: Arc<Mutex<HashMap<String, Arc<Notify>>>>,
    key: String,
    notify: Arc<Notify>,
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.map.lock() {
            guard.remove(&self.key);
        }
        self.notify.notify_waiters();
    }
}

pub struct GeocodeService {
    in_flight: Arc<Mutex<HashMap<String, Arc<Notify>>>>,
    upstream_gate: TokioMutex<Option<Instant>>,
    min_interval: StdDuration,
}

impl GeocodeService {
    pub fn new() -> Self {
        Self::with_min_interval(StdDuration::from_millis(DEFAULT_MIN_INTERVAL_MS))
    }

    pub fn with_min_interval(min_interval: StdDuration) -> Self {
        Self {
            in_flight: Arc::new(Mutex::new(HashMap::new())),
            upstream_gate: TokioMutex::new(None),
            min_interval,
        }
    }

    pub async fn geocode_colonia(
        &self,
        pool: &PgPool,
        config: &Config,
        raw_colonia: &str,
        raw_city: Option<&str>,
    ) -> Result<GeocodeColoniaResponse, (StatusCode, String)> {
        let clean = validate_and_normalize_geocode_input(raw_colonia, raw_city)?;

        if let Some(cached) = fetch_cached_entry(pool, &clean.cache_key).await? {
            return Ok(cached);
        }

        let (owner_guard, wait_notify) = {
            let mut map = self.in_flight.lock().map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Error interno en el coordinador de geocodificación.".to_string(),
                )
            })?;
            if let Some(existing) = map.get(&clean.cache_key) {
                (None, Some(Arc::clone(existing)))
            } else {
                let notify = Arc::new(Notify::new());
                map.insert(clean.cache_key.clone(), Arc::clone(&notify));
                (
                    Some(InFlightGuard {
                        map: Arc::clone(&self.in_flight),
                        key: clean.cache_key.clone(),
                        notify,
                    }),
                    None,
                )
            }
        };

        if let Some(notify) = wait_notify {
            let _ = tokio::time::timeout(StdDuration::from_secs(12), notify.notified()).await;
            if let Some(cached) = fetch_cached_entry(pool, &clean.cache_key).await? {
                return Ok(cached);
            }
            return Err((
                StatusCode::SERVICE_UNAVAILABLE,
                "La consulta de geocodificación está en curso o excedió el tiempo de espera."
                    .to_string(),
            ));
        }

        let _guard = owner_guard;

        // Re-verificar caché después de obtener liderazgo single-flight
        if let Some(cached) = fetch_cached_entry(pool, &clean.cache_key).await? {
            return Ok(cached);
        }

        let allow_test_loopback = test_loopback_allowed(config);
        let validated_target = validate_upstream_geocode_url(
            &config.geocode_provider_url,
            &config.geocode_allowed_hosts,
            allow_test_loopback,
        )
        .await?;

        let result = {
            let mut gate = self.upstream_gate.lock().await;
            if let Some(last_at) = *gate {
                let elapsed = last_at.elapsed();
                if elapsed < self.min_interval {
                    tokio::time::sleep(self.min_interval - elapsed).await;
                }
            }
            let fetched =
                query_upstream_provider(&validated_target, &config.geocode_user_agent, &clean.query_text)
                    .await;
            *gate = Some(Instant::now());
            fetched?
        };

        store_cached_entry(pool, &clean, &result).await?;
        Ok(result)
    }
}

impl Default for GeocodeService {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
fn test_loopback_allowed(config: &Config) -> bool {
    config.geocode_allow_test_http
}

#[cfg(not(test))]
fn test_loopback_allowed(_config: &Config) -> bool {
    false
}

fn collapse_spaces(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_prefix_ci<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    if input.len() >= prefix.len() && input.is_char_boundary(prefix.len()) {
        let (head, tail) = input.split_at(prefix.len());
        if head.eq_ignore_ascii_case(prefix) {
            return Some(tail);
        }
    }
    None
}

fn format_colonia_search_term(collapsed: &str) -> String {
    let trimmed = collapsed.trim();
    if let Some(rest) = strip_prefix_ci(trimmed, "COL.") {
        return rest.trim().to_string();
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "COL ") {
        return rest.trim().to_string();
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "RES.") {
        return format!("Residencial {}", rest.trim());
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "RES ") {
        return format!("Residencial {}", rest.trim());
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "BO.") {
        return format!("Barrio {}", rest.trim());
    }
    if let Some(rest) = strip_prefix_ci(trimmed, "BO ") {
        return format!("Barrio {}", rest.trim());
    }
    trimmed.to_string()
}

fn reject_pii_or_unsafe_text(value: &str, field_label: &str) -> Result<(), (StatusCode, String)> {
    if value.chars().any(char::is_control) {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("{} contiene caracteres de control no permitidos.", field_label),
        ));
    }
    let lower = value.to_ascii_lowercase();
    if lower.contains("http://")
        || lower.contains("https://")
        || lower.contains("://")
        || value.contains('@')
        || value.contains('?')
        || value.contains('&')
        || value.contains('=')
        || value.contains(';')
        || value.contains('<')
        || value.contains('>')
        || value.contains('"')
    {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("{} contiene formato o caracteres no permitidos.", field_label),
        ));
    }

    if value.matches(',').count() > 1 {
        return Err((
            StatusCode::BAD_REQUEST,
            "Solo se permite geocodificar nombre de colonia y ciudad/base, no direcciones domiciliarias completas."
                .to_string(),
        ));
    }

    // Rechazar secuencias numéricas largas (teléfonos, cuentas, códigos de cliente, DNI/RTN)
    let mut consecutive_digits = 0usize;
    for ch in value.chars() {
        if ch.is_ascii_digit() {
            consecutive_digits += 1;
            if consecutive_digits >= 5 {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "No se permite enviar códigos de cliente, teléfonos o identificadores numéricos al geocodificador."
                        .to_string(),
                ));
            }
        } else {
            consecutive_digits = 0;
        }
    }

    // Rechazar patrón telefónico 4-4 (ej. 9988-7766 o 9988 7766)
    let bytes = value.as_bytes();
    if bytes.len() >= 9 {
        for win in bytes.windows(9) {
            let first4 = win[0..4].iter().all(u8::is_ascii_digit);
            let sep = win[4] == b'-' || win[4] == b' ';
            let last4 = win[5..9].iter().all(u8::is_ascii_digit);
            if first4 && sep && last4 {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "No se permite enviar números telefónicos al geocodificador.".to_string(),
                ));
            }
        }
    }

    for raw_tok in value.split(|c: char| !c.is_alphanumeric()) {
        if raw_tok.is_empty() {
            continue;
        }
        let upper = raw_tok.to_uppercase();
        if FORBIDDEN_PII_OR_STREET_TOKENS.contains(&upper.as_str()) {
            return Err((
                StatusCode::BAD_REQUEST,
                "Solo se admite nombre de colonia y municipio/base (sin calle exacta, casa ni datos personales)."
                    .to_string(),
            ));
        }
    }

    Ok(())
}

pub fn validate_and_normalize_geocode_input(
    raw_colonia: &str,
    raw_city: Option<&str>,
) -> Result<CleanGeocodeInput, (StatusCode, String)> {
    let col_clean = collapse_spaces(raw_colonia);
    let col_chars = col_clean.chars().count();
    if !(2..=MAX_COLONIA_LEN).contains(&col_chars) {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "El nombre de la colonia debe tener entre 2 y {} caracteres.",
                MAX_COLONIA_LEN
            ),
        ));
    }
    reject_pii_or_unsafe_text(&col_clean, "La colonia")?;

    let city_clean = raw_city
        .map(collapse_spaces)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "San Pedro Sula".to_string());
    if city_clean.chars().count() > MAX_CITY_LEN {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "La ciudad/base de referencia no debe exceder {} caracteres.",
                MAX_CITY_LEN
            ),
        ));
    }
    reject_pii_or_unsafe_text(&city_clean, "La ciudad/base")?;

    let colonia_normalized = col_clean.to_uppercase();
    let city_normalized = city_clean.to_uppercase();
    let search_term = format_colonia_search_term(&col_clean);
    let query_text = format!("{}, {}, Honduras", search_term, city_clean);

    let mut hasher = Sha256::new();
    hasher.update(format!("hn|{}|{}", colonia_normalized, city_normalized).as_bytes());
    let cache_key = hex::encode(hasher.finalize());

    Ok(CleanGeocodeInput {
        cache_key,
        colonia_normalized,
        city_normalized,
        query_text,
    })
}

pub fn is_forbidden_ssrf_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_forbidden_v4(v4),
        IpAddr::V6(v6) => is_forbidden_v6(v6),
    }
}

fn is_forbidden_v4(v4: Ipv4Addr) -> bool {
    if v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_documentation()
        || v4.is_unspecified()
        || v4.is_multicast()
    {
        return true;
    }
    let o = v4.octets();
    // 100.64.0.0/10 (CGNAT)
    if o[0] == 100 && (o[1] & 0b1100_0000) == 64 {
        return true;
    }
    // 192.0.0.0/24, 198.18.0.0/15, >= 240.0.0.0/4
    if (o[0] == 192 && o[1] == 0 && o[2] == 0)
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
        || o[0] >= 240
    {
        return true;
    }
    false
}

fn is_forbidden_v6(v6: Ipv6Addr) -> bool {
    if let Some(mapped) = v6.to_ipv4_mapped() {
        return is_forbidden_v4(mapped);
    }
    let seg0 = v6.segments()[0];
    let is_ula = (seg0 & 0xfe00) == 0xfc00;
    let is_link_local = (seg0 & 0xffc0) == 0xfe80;
    v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() || is_ula || is_link_local
}

pub struct ValidatedUpstreamTarget {
    pub url: Url,
    pub host: String,
    pub resolved_addrs: Vec<SocketAddr>,
}

pub async fn validate_upstream_geocode_url(
    raw_url: &str,
    allowed_hosts: &[String],
    allow_test_loopback: bool,
) -> Result<ValidatedUpstreamTarget, (StatusCode, String)> {
    let parsed = Url::parse(raw_url.trim()).map_err(|_| {
        (
            StatusCode::BAD_GATEWAY,
            "Configuración inválida para el proveedor de geocodificación.".to_string(),
        )
    })?;

    let scheme_ok =
        parsed.scheme() == "https" || (allow_test_loopback && parsed.scheme() == "http");
    if !scheme_ok {
        return Err((
            StatusCode::FORBIDDEN,
            "Esquema del proveedor de geocodificación rechazado por política HTTPS/anti-SSRF."
                .to_string(),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() || parsed.fragment().is_some() {
        return Err((
            StatusCode::FORBIDDEN,
            "URL del proveedor de geocodificación contiene credenciales o fragmentos prohibidos."
                .to_string(),
        ));
    }

    let Some(host_str) = parsed.host_str().map(str::to_string) else {
        return Err((
            StatusCode::BAD_GATEWAY,
            "El proveedor de geocodificación no especifica un host válido.".to_string(),
        ));
    };

    let host_allowlisted = allowed_hosts
        .iter()
        .any(|h| h.eq_ignore_ascii_case(&host_str))
        || (allow_test_loopback
            && matches!(
                host_str.to_ascii_lowercase().as_str(),
                "127.0.0.1" | "::1" | "localhost"
            ));
    if !host_allowlisted {
        return Err((
            StatusCode::FORBIDDEN,
            "Host del proveedor de geocodificación fuera de la lista blanca permitida.".to_string(),
        ));
    }

    let port = parsed.port_or_known_default().unwrap_or(443);

    if let Ok(ip_lit) = host_str.trim_matches(|c| c == '[' || c == ']').parse::<IpAddr>()
        && !allow_test_loopback
        && is_forbidden_ssrf_ip(ip_lit)
    {
        return Err((
            StatusCode::FORBIDDEN,
            "Dirección IP bloqueada por política anti-SSRF.".to_string(),
        ));
    }

    let resolved_addrs: Vec<SocketAddr> = tokio::net::lookup_host((host_str.as_str(), port))
        .await
        .map_err(|e| {
            warn!(error = %e, "No se pudo resolver DNS del proveedor de geocodificación");
            (
                StatusCode::BAD_GATEWAY,
                "No se pudo conectar con el servicio de geocodificación.".to_string(),
            )
        })?
        .collect();

    if resolved_addrs.is_empty() {
        return Err((
            StatusCode::BAD_GATEWAY,
            "No se resolvieron direcciones válidas para el servicio de geocodificación."
                .to_string(),
        ));
    }

    if !allow_test_loopback {
        for addr in &resolved_addrs {
            if is_forbidden_ssrf_ip(addr.ip()) {
                return Err((
                    StatusCode::FORBIDDEN,
                    "Resolución DNS del geocodificador bloqueada por política anti-SSRF."
                        .to_string(),
                ));
            }
        }
    } else {
        for addr in &resolved_addrs {
            if !addr.ip().is_loopback() {
                return Err((
                    StatusCode::FORBIDDEN,
                    "En modo prueba solo se permiten destinos loopback.".to_string(),
                ));
            }
        }
    }

    Ok(ValidatedUpstreamTarget {
        url: parsed,
        host: host_str,
        resolved_addrs,
    })
}

async fn query_upstream_provider(
    target: &ValidatedUpstreamTarget,
    user_agent: &str,
    query_text: &str,
) -> Result<GeocodeColoniaResponse, (StatusCode, String)> {
    let mut builder = reqwest::Client::builder()
        .redirect(Policy::none())
        .connect_timeout(StdDuration::from_secs(CONNECT_TIMEOUT_SECS))
        .timeout(StdDuration::from_secs(REQUEST_TIMEOUT_SECS));

    if let Some(&first_addr) = target.resolved_addrs.first() {
        builder = builder.resolve(&target.host, first_addr);
    }

    let client = builder.build().map_err(|e| {
        error!(error = %e, "Error construyendo cliente HTTP de geocodificación");
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Error interno inicializando el cliente de geocodificación.".to_string(),
        )
    })?;

    let mut req_url = target.url.clone();
    req_url
        .query_pairs_mut()
        .clear()
        .append_pair("format", "json")
        .append_pair("limit", "1")
        .append_pair("countrycodes", "hn")
        .append_pair("q", query_text);

    let resp = client
        .get(req_url)
        .header(reqwest::header::USER_AGENT, user_agent.trim())
        .header(reqwest::header::ACCEPT, "application/json")
        .header(reqwest::header::ACCEPT_LANGUAGE, "es")
        .send()
        .await
        .map_err(|e| {
            warn!(error = %e, "Fallo consultando proveedor externo de geocodificación");
            if e.is_timeout() {
                (
                    StatusCode::GATEWAY_TIMEOUT,
                    "Tiempo de espera agotado al consultar el servicio de geocodificación."
                        .to_string(),
                )
            } else {
                (
                    StatusCode::BAD_GATEWAY,
                    "El servicio externo de geocodificación no está disponible temporalmente."
                        .to_string(),
                )
            }
        })?;

    if !resp.status().is_success() {
        warn!(status = %resp.status(), "Proveedor de geocodificación retornó estado no exitoso");
        return Err((
            StatusCode::BAD_GATEWAY,
            "El servicio externo de geocodificación no respondió satisfactoriamente.".to_string(),
        ));
    }

    let items = resp.json::<Vec<NominatimSearchItem>>().await.map_err(|e| {
        warn!(error = %e, "Respuesta inválida del proveedor de geocodificación");
        (
            StatusCode::BAD_GATEWAY,
            "Respuesta inválida recibida desde el servicio de geocodificación.".to_string(),
        )
    })?;

    if let Some(first) = items.into_iter().next() {
        let lat = first.lat.trim().parse::<f64>().ok();
        let lng = first.lon.trim().parse::<f64>().ok();
        if let (Some(lat), Some(lng)) = (lat, lng)
            && lat.is_finite()
            && lng.is_finite()
            && (-90.0..=90.0).contains(&lat)
            && (-180.0..=180.0).contains(&lng)
        {
            let clean_display = first
                .display_name
                .map(|d| d.trim().chars().take(240).collect::<String>())
                .filter(|d| !d.is_empty());
            return Ok(GeocodeColoniaResponse {
                found: true,
                latitude: Some(lat),
                longitude: Some(lng),
                display_name: clean_display,
                source: "NOMINATIM".to_string(),
                cached: false,
            });
        }
    }

    Ok(GeocodeColoniaResponse {
        found: false,
        latitude: None,
        longitude: None,
        display_name: None,
        source: "NOMINATIM".to_string(),
        cached: false,
    })
}

async fn fetch_cached_entry(
    pool: &PgPool,
    cache_key: &str,
) -> Result<Option<GeocodeColoniaResponse>, (StatusCode, String)> {
    #[derive(sqlx::FromRow)]
    struct CacheRow {
        found: bool,
        latitude: Option<f64>,
        longitude: Option<f64>,
        display_name: Option<String>,
        provider: String,
    }

    let row = sqlx::query_as::<_, CacheRow>(
        r#"
        UPDATE geocode_cache
        SET hit_count = hit_count + 1,
            updated_at = CURRENT_TIMESTAMP
        WHERE cache_key = $1
          AND expires_at > CURRENT_TIMESTAMP
        RETURNING found, latitude, longitude, display_name, provider
        "#,
    )
    .bind(cache_key)
    .fetch_optional(pool)
    .await
    .map_err(|e| crate::errors::db_err("geocode fetch cache", e))?;

    Ok(row.map(|r| GeocodeColoniaResponse {
        found: r.found,
        latitude: r.latitude,
        longitude: r.longitude,
        display_name: r.display_name,
        source: r.provider,
        cached: true,
    }))
}

async fn store_cached_entry(
    pool: &PgPool,
    clean: &CleanGeocodeInput,
    resp: &GeocodeColoniaResponse,
) -> Result<(), (StatusCode, String)> {
    let ttl_hours = if resp.found {
        POSITIVE_CACHE_TTL_DAYS * 24
    } else {
        NEGATIVE_CACHE_TTL_HOURS
    };
    sqlx::query(
        r#"
        INSERT INTO geocode_cache (
            cache_key,
            colonia_normalized,
            city_normalized,
            query_text,
            provider,
            found,
            latitude,
            longitude,
            display_name,
            hit_count,
            expires_at
        )
        VALUES (
            $1, $2, $3, $4, $5, $6, $7, $8, $9, 1,
            CURRENT_TIMESTAMP + make_interval(hours => $10)
        )
        ON CONFLICT (cache_key) DO UPDATE SET
            query_text = EXCLUDED.query_text,
            provider = EXCLUDED.provider,
            found = EXCLUDED.found,
            latitude = EXCLUDED.latitude,
            longitude = EXCLUDED.longitude,
            display_name = EXCLUDED.display_name,
            hit_count = geocode_cache.hit_count + 1,
            updated_at = CURRENT_TIMESTAMP,
            expires_at = EXCLUDED.expires_at
        "#,
    )
    .bind(&clean.cache_key)
    .bind(&clean.colonia_normalized)
    .bind(&clean.city_normalized)
    .bind(&clean.query_text)
    .bind(&resp.source)
    .bind(resp.found)
    .bind(resp.latitude)
    .bind(resp.longitude)
    .bind(resp.display_name.as_deref())
    .bind(ttl_hours as i32)
    .execute(pool)
    .await
    .map_err(|e| crate::errors::db_err("geocode store cache", e))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_colonia_and_rejects_pii_and_street_addresses() {
        let ok1 = validate_and_normalize_geocode_input("  COL.  SATELITE ", Some("San Pedro Sula"))
            .expect("valid colonia");
        assert_eq!(ok1.colonia_normalized, "COL. SATELITE");
        assert_eq!(ok1.city_normalized, "SAN PEDRO SULA");
        assert_eq!(ok1.query_text, "SATELITE, San Pedro Sula, Honduras");

        let ok2 = validate_and_normalize_geocode_input("15 DE SEPTIEMBRE", None)
            .expect("date-based colonia name allowed");
        assert_eq!(ok2.city_normalized, "SAN PEDRO SULA");

        for bad in [
            "X",
            "Juan Perez Tel 9988-7766",
            "cliente@correo.com",
            "https://evil.example/ssrf",
            "Casa #12, Bloque B, 4ta Calle",
            "Colonia Con Codigo 1234567",
            "Avenida Los Proceres",
            "Col. Uno, Sector Dos, Ciudad Tres",
        ] {
            assert!(
                validate_and_normalize_geocode_input(bad, Some("SPS")).is_err(),
                "must reject PII/address/unsafe query: {}",
                bad
            );
        }
    }

    #[tokio::test]
    async fn blocks_ssrf_schemes_metadata_ips_and_unlisted_hosts() {
        assert!(is_forbidden_ssrf_ip(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))));
        assert!(is_forbidden_ssrf_ip(IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254))));
        assert!(is_forbidden_ssrf_ip(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))));
        assert!(is_forbidden_ssrf_ip(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10))));
        assert!(is_forbidden_ssrf_ip(IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1))));
        assert!(!is_forbidden_ssrf_ip(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8))));

        let allowed = vec!["nominatim.openstreetmap.org".to_string()];
        for bad_url in [
            "http://nominatim.openstreetmap.org/search",
            "https://169.254.169.254/latest/meta-data",
            "https://127.0.0.1:8080/api/health",
            "https://evil.example/search",
            "https://user:pass@nominatim.openstreetmap.org/search",
        ] {
            assert!(
                validate_upstream_geocode_url(bad_url, &allowed, false).await.is_err(),
                "must reject SSRF upstream URL: {}",
                bad_url
            );
        }
    }
}
