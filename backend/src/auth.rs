use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use axum::{
    body::Body,
    extract::{ConnectInfo, FromRequestParts, State},
    http::{header, request::Parts, HeaderMap, HeaderValue, Method, Request, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Extension,
};
use chrono::{DateTime, Duration, Utc};
use rand::RngCore;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration as StdDuration, Instant};
use uuid::Uuid;

use crate::config::Config;
use crate::models::{AuthUserProfile, BaseSummary, SystemSummary};

pub const MIN_PASSWORD_CHARS: usize = 8;
pub const MAX_PASSWORD_CHARS: usize = 128;
pub const MAX_PASSWORD_BYTES: usize = 256;

static DUMMY_PASSWORD_HASH: OnceLock<String> = OnceLock::new();

const COMMON_OR_COMPROMISED_PASSWORDS: &[&str] = &[
    "password",
    "password1",
    "password123",
    "password1234567",
    "password12345678",
    "passwordpassword",
    "12345678",
    "123456789",
    "1234567890",
    "123456789012345",
    "1234567890123456",
    "01234567",
    "012345678901234",
    "00000000",
    "000000000000000",
    "11111111",
    "111111111111111",
    "qwerty12",
    "qwerty123",
    "qwertyui",
    "qwertyuiop",
    "qwertyuiopasdfg",
    "qwertyuiop12345",
    "qwerty123456789",
    "admin123",
    "admin1234",
    "administrator",
    "admin1234567890",
    "administrator12",
    "letmein1",
    "letmein123",
    "letmein12345678",
    "welcome1",
    "welcome123",
    "welcome12345678",
    "iloveyou",
    "iloveyou1234567",
    "contrasena",
    "contraseña",
    "contrasena123",
    "contraseña123",
    "contrasena12345",
    "contraseña12345",
    "clave123",
    "clave1234",
    "clave1234567890",
    "jantrar1",
    "jantrar123",
    "jantrar12345678",
    "jantrardispatch",
    "cablenet",
    "cablenet1",
    "cablenet123",
    "cablenet1234567",
    "cablenetense123",
    "ensecablenet123",
    "ense1234",
    "abcdefgh",
    "abc12345",
    "abcdefghijklmno",
    "abcdefg12345678",
    "passphrase12345",
    "changeme",
    "changeme1234567",
    "temp1234",
];

fn normalize_common_pw(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '_' && *c != '.')
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn is_simple_sequential_or_repetitive(password: &str) -> bool {
    let chars: Vec<char> = password.chars().collect();
    if chars.is_empty() {
        return true;
    }
    let first = chars[0];
    if chars.iter().all(|&c| c == first) {
        return true;
    }
    let trimmed: Vec<char> = password.trim().chars().collect();
    if trimmed.len() >= MIN_PASSWORD_CHARS {
        let mut all_asc = true;
        let mut all_desc = true;
        for w in trimmed.windows(2) {
            let a = w[0] as u32;
            let b = w[1] as u32;
            if b != a + 1 {
                all_asc = false;
            }
            if a != b + 1 {
                all_desc = false;
            }
        }
        if all_asc || all_desc {
            return true;
        }
    }
    false
}

/// Política de contraseñas acordada (OWASP ASVS / NIST 800-63B adaptada):
/// - Mínimo 8 caracteres (Unicode) sin recortar ni truncar silenciosamente espacios/frases.
/// - Permite contraseñas largas y frases de contraseña (hasta 128 caracteres / 256 bytes).
/// - Rechaza valores vacíos o solo espacios, coincidencia con usuario, secuencias triviales y lista local comprometida.
pub fn validate_password_policy(
    password: &str,
    username: Option<&str>,
) -> Result<(), (StatusCode, String)> {
    if password.trim().is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "La contraseña no puede estar vacía ni consistir únicamente en espacios.".to_string(),
        ));
    }

    let char_count = password.chars().count();
    if char_count < MIN_PASSWORD_CHARS {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "La contraseña debe tener al menos {} caracteres (puedes usar una frase de contraseña segura con espacios o símbolos).",
                MIN_PASSWORD_CHARS
            ),
        ));
    }

    if char_count > MAX_PASSWORD_CHARS || password.len() > MAX_PASSWORD_BYTES {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "La contraseña supera el límite máximo permitido ({} caracteres / {} bytes).",
                MAX_PASSWORD_CHARS, MAX_PASSWORD_BYTES
            ),
        ));
    }

    if let Some(un) = username {
        let un_clean = un.trim().to_ascii_lowercase();
        if un_clean.len() >= 3 && password.to_lowercase().contains(&un_clean) {
            return Err((
                StatusCode::BAD_REQUEST,
                "La contraseña no debe contener tu nombre de usuario.".to_string(),
            ));
        }
    }

    if is_simple_sequential_or_repetitive(password) {
        return Err((
            StatusCode::BAD_REQUEST,
            "La contraseña utiliza caracteres repetidos o una secuencia predecible. Elige una frase más robusta."
                .to_string(),
        ));
    }

    let compact = normalize_common_pw(password);
    if COMMON_OR_COMPROMISED_PASSWORDS
        .iter()
        .any(|bad| compact == normalize_common_pw(bad))
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "Esta contraseña o frase es demasiado común o ha sido comprometida en filtraciones conocidas. Elige otra."
                .to_string(),
        ));
    }

    Ok(())
}

/// Límite de concurrencia para operaciones CPU/memoria intensivas de Argon2id (aprox. 19 MiB c/u).
fn argon2_semaphore() -> &'static Arc<tokio::sync::Semaphore> {
    static SEM: OnceLock<Arc<tokio::sync::Semaphore>> = OnceLock::new();
    SEM.get_or_init(|| {
        let permits = std::thread::available_parallelism()
            .map(|n| (n.get() * 2).clamp(4, 16))
            .unwrap_or(8);
        Arc::new(tokio::sync::Semaphore::new(permits))
    })
}

async fn acquire_argon2_permit() -> Result<tokio::sync::OwnedSemaphorePermit, (StatusCode, String)> {
    match tokio::time::timeout(
        StdDuration::from_secs(15),
        argon2_semaphore().clone().acquire_owned(),
    )
    .await
    {
        Ok(Ok(permit)) => Ok(permit),
        _ => Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "El servicio de autenticación está ocupado temporalmente. Intenta nuevamente.".to_string(),
        )),
    }
}

/// Hash Argon2id ficticio constante para igualar tiempos de verificación cuando la cuenta no existe.
pub fn verify_dummy_password(password: &str) {
    let dummy = DUMMY_PASSWORD_HASH.get_or_init(|| {
        hash_password("JanTrar#TimingGuard!2026$AntiEnum").unwrap_or_else(|_| {
            "$argon2id$v=19$m=19456,t=2,p=1$AAAAAAAAAAAAAAAAAAAAAA$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".to_string()
        })
    });
    let _ = verify_password(password, dummy);
}

/// Ejecuta el hashing Argon2id en el pool bloqueante acotado para no bloquear hilos asíncronos.
pub async fn hash_password_blocking(password: String) -> Result<String, (StatusCode, String)> {
    let permit = acquire_argon2_permit().await?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        hash_password(&password)
    })
    .await
    .map_err(|e| crate::errors::internal_err("argon2_hash_spawn", e))?
    .map_err(|e| crate::errors::internal_err("argon2_hash", e))
}

/// Ejecuta la verificación Argon2id en el pool bloqueante acotado para no bloquear hilos asíncronos.
pub async fn verify_password_blocking(
    password: String,
    hash: String,
) -> Result<bool, (StatusCode, String)> {
    let permit = acquire_argon2_permit().await?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        verify_password(&password, &hash)
    })
    .await
    .map_err(|e| crate::errors::internal_err("argon2_verify_spawn", e))
}

/// Igualación de tiempo constante en pool bloqueante cuando la cuenta no existe.
pub async fn verify_dummy_password_blocking(password: String) {
    if let Ok(permit) = acquire_argon2_permit().await {
        let _ = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            verify_dummy_password(&password);
        })
        .await;
    }
}

#[derive(Debug, Clone)]
pub struct OptionalPeerIp(pub Option<IpAddr>);

impl<S> FromRequestParts<S> for OptionalPeerIp
where
    S: Send + Sync,
{
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let ip = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ci| ci.0.ip());
        Ok(Self(ip))
    }
}

pub fn is_trusted_proxy_request(config: &Config, peer_ip: Option<IpAddr>) -> bool {
    let Some(socket_ip) = peer_ip else {
        return false;
    };
    config.trust_proxy_headers && config.trusted_proxy_ips.contains(&socket_ip)
}

pub fn request_has_trusted_https_proto(
    headers: &HeaderMap,
    peer_ip: Option<IpAddr>,
    config: &Config,
) -> bool {
    if !is_trusted_proxy_request(config, peer_ip) {
        return false;
    }
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .map(|v| v.trim().eq_ignore_ascii_case("https"))
        .unwrap_or(false)
}

pub fn effective_cookie_secure(config: &Config, peer_ip: Option<IpAddr>, headers: &HeaderMap) -> bool {
    config.cookie_secure || request_has_trusted_https_proto(headers, peer_ip, config)
}

pub fn resolve_client_ip(headers: &HeaderMap, peer_ip: Option<IpAddr>, config: &Config) -> IpAddr {
    let socket_ip = peer_ip.unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
    if config.trust_proxy_headers && config.trusted_proxy_ips.contains(&socket_ip) {
        if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok())
            && let Some(first) = xff.split(',').next().and_then(|s| s.trim().parse::<IpAddr>().ok()) {
                return first;
            }
        if let Some(xri) = headers.get("x-real-ip").and_then(|v| v.to_str().ok())
            && let Ok(ip) = xri.trim().parse::<IpAddr>() {
                return ip;
            }
    }
    socket_ip
}

#[derive(Debug, Clone)]
struct RateBucket {
    failures: u32,
    window_start: Instant,
    blocked_until: Option<Instant>,
    last_touched: Instant,
}

#[derive(Debug, Default)]
struct RateLimiterState {
    ip_account: HashMap<(IpAddr, String), RateBucket>,
    account: HashMap<String, RateBucket>,
    ip_global: HashMap<IpAddr, RateBucket>,
}

/// Limitador de fuerza bruta en memoria acotada:
/// - Combina `(IP, cuenta)`, límite distribuido por `cuenta`, y umbral alto por `IP` compatible con NAT corporativo.
/// - Retroceso exponencial temporal (máx 15 min), nunca bloqueo permanente DoS.
#[derive(Debug)]
pub struct LoginRateLimiter {
    state: Mutex<RateLimiterState>,
}

impl Default for LoginRateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

impl LoginRateLimiter {
    const WINDOW_SECS: u64 = 900;
    const MAX_MAP_ENTRIES: usize = 10_000;
    const IP_ACCOUNT_FREE_TRIES: u32 = 5;
    const ACCOUNT_FREE_TRIES: u32 = 10;
    const IP_NAT_FREE_TRIES: u32 = 40;

    pub fn new() -> Self {
        Self {
            state: Mutex::new(RateLimiterState::default()),
        }
    }

    fn prune_map<K: Eq + std::hash::Hash + Clone>(map: &mut HashMap<K, RateBucket>, now: Instant) {
        let stale_cutoff = StdDuration::from_secs(Self::WINDOW_SECS * 2);
        map.retain(|_, b| {
            now.saturating_duration_since(b.last_touched) < stale_cutoff
                || b.blocked_until.map(|u| u > now).unwrap_or(false)
        });
        if map.len() >= Self::MAX_MAP_ENTRIES {
            let remove_cnt = map.len() / 2;
            let keys: Vec<K> = map.keys().take(remove_cnt).cloned().collect();
            for k in keys {
                map.remove(&k);
            }
        }
    }

    fn bump_bucket(bucket: &mut RateBucket, now: Instant, free_tries: u32, base_cooldown_secs: u64, max_cooldown_secs: u64) {
        if now.saturating_duration_since(bucket.window_start).as_secs() > Self::WINDOW_SECS {
            bucket.failures = 0;
            bucket.window_start = now;
            bucket.blocked_until = None;
        }
        bucket.failures = bucket.failures.saturating_add(1);
        bucket.last_touched = now;
        if bucket.failures >= free_tries {
            let over = (bucket.failures - free_tries).min(5);
            let secs = (base_cooldown_secs << over).min(max_cooldown_secs);
            let candidate = now + StdDuration::from_secs(secs);
            if bucket.blocked_until.map(|prev| candidate > prev).unwrap_or(true) {
                bucket.blocked_until = Some(candidate);
            }
        }
    }

    pub fn check_allowed(&self, ip: IpAddr, account_upper: &str) -> Result<(), u64> {
        let now = Instant::now();
        let Ok(mut guard) = self.state.lock() else {
            return Ok(());
        };
        let mut max_wait_secs: u64 = 0;

        if let Some(b) = guard.ip_account.get(&(ip, account_upper.to_string()))
            && let Some(until) = b.blocked_until
                && until > now {
                    max_wait_secs = max_wait_secs.max(until.saturating_duration_since(now).as_secs().max(1));
                }
        if let Some(b) = guard.account.get(account_upper)
            && let Some(until) = b.blocked_until
                && until > now {
                    max_wait_secs = max_wait_secs.max(until.saturating_duration_since(now).as_secs().max(1));
                }
        if let Some(b) = guard.ip_global.get(&ip)
            && let Some(until) = b.blocked_until
                && until > now {
                    max_wait_secs = max_wait_secs.max(until.saturating_duration_since(now).as_secs().max(1));
                }

        if max_wait_secs > 0 {
            Err(max_wait_secs)
        } else {
            // Limpieza pasiva si se expiraron ventanas
            if guard.ip_account.len() > Self::MAX_MAP_ENTRIES / 2 {
                Self::prune_map(&mut guard.ip_account, now);
            }
            Ok(())
        }
    }

    pub fn record_failure(&self, ip: IpAddr, account_upper: &str) {
        let now = Instant::now();
        let Ok(mut guard) = self.state.lock() else {
            return;
        };
        if guard.ip_account.len() >= Self::MAX_MAP_ENTRIES {
            Self::prune_map(&mut guard.ip_account, now);
        }
        if guard.account.len() >= Self::MAX_MAP_ENTRIES {
            Self::prune_map(&mut guard.account, now);
        }
        if guard.ip_global.len() >= Self::MAX_MAP_ENTRIES {
            Self::prune_map(&mut guard.ip_global, now);
        }

        let ip_acc_entry = guard.ip_account.entry((ip, account_upper.to_string())).or_insert(RateBucket {
            failures: 0,
            window_start: now,
            blocked_until: None,
            last_touched: now,
        });
        Self::bump_bucket(ip_acc_entry, now, Self::IP_ACCOUNT_FREE_TRIES, 30, 600);

        let acc_entry = guard.account.entry(account_upper.to_string()).or_insert(RateBucket {
            failures: 0,
            window_start: now,
            blocked_until: None,
            last_touched: now,
        });
        Self::bump_bucket(acc_entry, now, Self::ACCOUNT_FREE_TRIES, 60, 900);

        let ip_entry = guard.ip_global.entry(ip).or_insert(RateBucket {
            failures: 0,
            window_start: now,
            blocked_until: None,
            last_touched: now,
        });
        Self::bump_bucket(ip_entry, now, Self::IP_NAT_FREE_TRIES, 60, 300);
    }

    pub fn clear_on_success(&self, ip: IpAddr, account_upper: &str) {
        let Ok(mut guard) = self.state.lock() else {
            return;
        };
        guard.ip_account.remove(&(ip, account_upper.to_string()));
        guard.account.remove(account_upper);
    }
}

pub const MODULE_PERMISSION_KEYS: &[&str] = &[
    "can_view_orders",
    "can_manage_orders",
    "can_view_dashboard",
    "can_export_dashboard_excel",
    "can_view_dashboard_general",
    "can_view_dashboard_order_types",
    "can_view_dashboard_zones",
    "can_view_dashboard_technicians",
    "can_view_dashboard_recurrence",
    "can_view_dashboard_warranties",
    "can_manage_dashboard_warranties",
    "can_view_import",
    "can_view_technicians_monitor",
    "can_view_field_visibility",
    "can_export_field_visibility",
    "can_view_coverage_map",
    "can_edit_coverage_map",
    "can_move_out_of_ense",
    "can_delete_orders",
    "can_view_catalogs_masters",
    "can_view_catalog_technicians",
    "can_manage_catalog_technicians",
    "can_view_catalog_companies",
    "can_manage_catalog_companies",
    "can_view_catalog_order_types",
    "can_manage_catalog_order_types",
    "can_view_catalog_mct_statuses",
    "can_manage_catalog_mct_statuses",
    "can_view_checklists",
    "can_apply_checklists",
    "can_manage_checklist_templates",
    "can_approve_checklist_reopen",
    "can_export_checklists",
    "can_view_governance",
    "can_manage_governance",
    "can_view_activity_logs",
    "can_export_catalog_technicians",
];

pub const CHECKLIST_CHILD_KEYS: &[&str] = &[
    "can_apply_checklists",
    "can_manage_checklist_templates",
    "can_approve_checklist_reopen",
    "can_export_checklists",
];

pub const DASHBOARD_TAB_KEYS: &[&str] = &[
    "can_view_dashboard_general",
    "can_view_dashboard_order_types",
    "can_view_dashboard_zones",
    "can_view_dashboard_technicians",
    "can_view_dashboard_recurrence",
    "can_view_dashboard_warranties",
];

pub const CATALOG_SUB_PAIRS: &[(&str, &str)] = &[
    ("can_view_catalog_technicians", "can_manage_catalog_technicians"),
    ("can_view_catalog_companies", "can_manage_catalog_companies"),
    ("can_view_catalog_order_types", "can_manage_catalog_order_types"),
    ("can_view_catalog_mct_statuses", "can_manage_catalog_mct_statuses"),
];

pub const DEFAULT_ORDERS_TAB_ORDER: &[&str] = &[
    "todas",
    "pendientes",
    "programadas",
    "finalizadas",
    "anuladas",
    "fuera_ense",
];

pub const DEFAULT_DASHBOARD_TAB_ORDER: &[&str] = &[
    "general",
    "order_types",
    "zones",
    "technicians",
    "recurrence",
    "warranties",
];

pub fn normalize_tab_order(raw: Option<&[String]>, defaults: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(defaults.len());
    if let Some(items) = raw {
        for candidate in items {
            let trimmed = candidate.trim();
            if let Some(&canonical) = defaults.iter().find(|&&d| d == trimmed)
                && !out.iter().any(|existing| existing == canonical) {
                    out.push(canonical.to_string());
                }
        }
    }
    for &fallback in defaults {
        if !out.iter().any(|existing| existing == fallback) {
            out.push(fallback.to_string());
        }
    }
    out
}

fn extract_tab_order(ui_prefs: &serde_json::Value, key: &str, defaults: &[&str]) -> Vec<String> {
    let parsed: Option<Vec<String>> = ui_prefs
        .get(key)
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.as_str().map(ToString::to_string))
                .collect()
        });
    normalize_tab_order(parsed.as_deref(), defaults)
}

pub fn perm_default(hierarchy_rank: i32, key: &str) -> bool {
    match key {
        "can_view_dashboard"
        | "can_export_dashboard_excel"
        | "can_view_dashboard_general"
        | "can_view_dashboard_order_types"
        | "can_view_dashboard_zones"
        | "can_view_dashboard_technicians"
        | "can_view_dashboard_recurrence"
        | "can_view_dashboard_warranties"
        | "can_manage_dashboard_warranties"
        | "can_edit_coverage_map"
        | "can_move_out_of_ense"
        | "can_view_field_visibility"
        | "can_export_field_visibility"
        | "can_view_checklists"
        | "can_apply_checklists"
        | "can_export_checklists" => hierarchy_rank >= 50,
        "can_delete_orders"
        | "can_view_governance"
        | "can_manage_governance"
        | "can_export_catalog_technicians" => hierarchy_rank >= 100,
        "can_view_orders" | "can_manage_orders" => true,
        "can_view_import" | "can_view_technicians_monitor" | "can_view_coverage_map" => true,
        "can_view_catalogs_masters"
        | "can_view_catalog_technicians"
        | "can_manage_catalog_technicians"
        | "can_view_catalog_companies"
        | "can_manage_catalog_companies"
        | "can_view_catalog_order_types"
        | "can_manage_catalog_order_types"
        | "can_view_catalog_mct_statuses"
        | "can_manage_catalog_mct_statuses"
        | "can_manage_checklist_templates"
        | "can_approve_checklist_reopen"
        | "can_view_activity_logs" => hierarchy_rank >= 80,
        _ => false,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PermissionFlags(pub u64);

impl PermissionFlags {
    pub fn bit_index(key: &str) -> Option<u32> {
        match key {
            "can_view_orders" => Some(0),
            "can_manage_orders" => Some(1),
            "can_view_dashboard" => Some(2),
            "can_export_dashboard_excel" => Some(3),
            "can_view_dashboard_general" => Some(4),
            "can_view_dashboard_order_types" => Some(5),
            "can_view_dashboard_zones" => Some(6),
            "can_view_dashboard_technicians" => Some(7),
            "can_view_dashboard_recurrence" => Some(8),
            "can_view_dashboard_warranties" => Some(9),
            "can_manage_dashboard_warranties" => Some(10),
            "can_view_import" => Some(11),
            "can_view_technicians_monitor" => Some(12),
            "can_view_field_visibility" => Some(13),
            "can_export_field_visibility" => Some(14),
            "can_view_coverage_map" => Some(15),
            "can_edit_coverage_map" => Some(16),
            "can_move_out_of_ense" => Some(17),
            "can_delete_orders" => Some(18),
            "can_view_catalogs_masters" => Some(19),
            "can_view_catalog_technicians" => Some(20),
            "can_manage_catalog_technicians" => Some(21),
            "can_view_catalog_companies" => Some(22),
            "can_manage_catalog_companies" => Some(23),
            "can_view_catalog_order_types" => Some(24),
            "can_manage_catalog_order_types" => Some(25),
            "can_view_catalog_mct_statuses" => Some(26),
            "can_manage_catalog_mct_statuses" => Some(27),
            "can_view_checklists" => Some(28),
            "can_apply_checklists" => Some(29),
            "can_manage_checklist_templates" => Some(30),
            "can_approve_checklist_reopen" => Some(31),
            "can_export_checklists" => Some(32),
            "can_view_governance" => Some(33),
            "can_manage_governance" => Some(34),
            "can_view_activity_logs" => Some(35),
            "can_export_catalog_technicians" => Some(36),
            _ => None,
        }
    }

    #[inline]
    pub fn contains_key(self, key: &str) -> bool {
        Self::bit_index(key)
            .map(|idx| (self.0 & (1u64 << idx)) != 0)
            .unwrap_or(false)
    }

    #[inline]
    fn set(&mut self, key: &str, enabled: bool) {
        if let Some(idx) = Self::bit_index(key) {
            if enabled {
                self.0 |= 1u64 << idx;
            } else {
                self.0 &= !(1u64 << idx);
            }
        }
    }

    pub fn from_raw(hierarchy_rank: i32, raw: &serde_json::Value) -> Self {
        let mut flags = Self(0);
        let dash_master = raw
            .get("can_view_dashboard")
            .and_then(|v| v.as_bool())
            .unwrap_or_else(|| perm_default(hierarchy_rank, "can_view_dashboard"));
        let field_vis_master = raw
            .get("can_view_field_visibility")
            .and_then(|v| v.as_bool())
            .unwrap_or_else(|| perm_default(hierarchy_rank, "can_view_field_visibility"));
        let raw_cat_master = raw
            .get("can_view_catalogs_masters")
            .and_then(|v| v.as_bool());
        let any_cat_sub_specified = CATALOG_SUB_PAIRS
            .iter()
            .any(|(vk, mk)| raw.get(*vk).is_some() || raw.get(*mk).is_some());
        let cat_master = if raw_cat_master == Some(false) {
            false
        } else {
            raw_cat_master.unwrap_or_else(|| {
                if any_cat_sub_specified {
                    true
                } else {
                    perm_default(hierarchy_rank, "can_view_catalogs_masters")
                }
            })
        };
        let raw_view_gov = raw.get("can_view_governance").and_then(|v| v.as_bool());
        let raw_manage_gov = raw.get("can_manage_governance").and_then(|v| v.as_bool());
        let manage_gov = if hierarchy_rank < 100 || raw_view_gov == Some(false) {
            false
        } else {
            raw_manage_gov.unwrap_or_else(|| {
                raw_view_gov.unwrap_or_else(|| perm_default(hierarchy_rank, "can_manage_governance"))
            })
        };
        let view_gov = raw_view_gov.unwrap_or_else(|| {
            if manage_gov {
                true
            } else {
                perm_default(hierarchy_rank, "can_view_governance")
            }
        });

        let raw_checklists_master = raw.get("can_view_checklists").and_then(|v| v.as_bool());
        let any_checklist_child_true = CHECKLIST_CHILD_KEYS
            .iter()
            .any(|ck| raw.get(*ck).and_then(|v| v.as_bool()) == Some(true));
        let checklists_master = match raw_checklists_master {
            Some(false) => false,
            Some(true) => true,
            None => {
                if any_checklist_child_true {
                    true
                } else {
                    perm_default(hierarchy_rank, "can_view_checklists")
                }
            }
        };

        let raw_orders_view = raw.get("can_view_orders").and_then(|v| v.as_bool());
        let raw_orders_manage = raw.get("can_manage_orders").and_then(|v| v.as_bool());
        let (orders_view, orders_manage) = if raw_orders_view == Some(false) {
            (false, false)
        } else if let Some(m) = raw_orders_manage {
            (true, m)
        } else if let Some(v) = raw_orders_view {
            let _ = v;
            (true, false)
        } else {
            (
                perm_default(hierarchy_rank, "can_view_orders"),
                perm_default(hierarchy_rank, "can_manage_orders"),
            )
        };

        for &key in MODULE_PERMISSION_KEYS {
            if key == "can_view_orders"
                || key == "can_manage_orders"
                || key == "can_export_catalog_technicians"
            {
                continue;
            }
            let is_catalog_sub = CATALOG_SUB_PAIRS
                .iter()
                .any(|(vk, mk)| *vk == key || *mk == key);
            if is_catalog_sub {
                continue;
            }
            let val = if key == "can_delete_orders" {
                if hierarchy_rank < 100 {
                    false
                } else {
                    raw.get(key)
                        .and_then(|v| v.as_bool())
                        .unwrap_or_else(|| perm_default(hierarchy_rank, key))
                }
            } else if key == "can_manage_governance" {
                manage_gov
            } else if key == "can_view_governance" {
                view_gov
            } else if key == "can_export_dashboard_excel" {
                if !dash_master {
                    false
                } else {
                    raw.get(key)
                        .and_then(|v| v.as_bool())
                        .unwrap_or_else(|| perm_default(hierarchy_rank, key))
                }
            } else if key == "can_export_field_visibility" {
                if !field_vis_master {
                    false
                } else {
                    raw.get(key)
                        .and_then(|v| v.as_bool())
                        .unwrap_or_else(|| perm_default(hierarchy_rank, key))
                }
            } else if key == "can_view_checklists" {
                checklists_master
            } else if CHECKLIST_CHILD_KEYS.contains(&key) {
                if !checklists_master {
                    false
                } else {
                    raw.get(key)
                        .and_then(|v| v.as_bool())
                        .unwrap_or_else(|| perm_default(hierarchy_rank, key))
                }
            } else if key == "can_view_dashboard_warranties" {
                if !dash_master {
                    false
                } else {
                    let raw_view = raw.get(key).and_then(|v| v.as_bool());
                    let raw_manage = raw
                        .get("can_manage_dashboard_warranties")
                        .and_then(|v| v.as_bool());
                    if raw_view == Some(false) {
                        false
                    } else if raw_manage == Some(true) {
                        true
                    } else {
                        raw_view.unwrap_or(dash_master)
                    }
                }
            } else if key == "can_manage_dashboard_warranties" {
                if !dash_master {
                    false
                } else {
                    let raw_view = raw
                        .get("can_view_dashboard_warranties")
                        .and_then(|v| v.as_bool());
                    let raw_manage = raw.get(key).and_then(|v| v.as_bool());
                    if raw_view == Some(false) {
                        false
                    } else if let Some(m) = raw_manage {
                        m
                    } else {
                        perm_default(hierarchy_rank, key)
                    }
                }
            } else if DASHBOARD_TAB_KEYS.contains(&key) {
                if !dash_master {
                    false
                } else {
                    raw.get(key).and_then(|v| v.as_bool()).unwrap_or(dash_master)
                }
            } else {
                raw.get(key)
                    .and_then(|v| v.as_bool())
                    .unwrap_or_else(|| perm_default(hierarchy_rank, key))
            };
            flags.set(key, val);
        }

        for &(view_key, manage_key) in CATALOG_SUB_PAIRS {
            let (view_val, manage_val) = if !cat_master {
                (false, false)
            } else {
                let raw_view = raw.get(view_key).and_then(|v| v.as_bool());
                let raw_manage = raw.get(manage_key).and_then(|v| v.as_bool());
                let manage_val = if raw_view == Some(false) {
                    false
                } else if let Some(m) = raw_manage {
                    m
                } else if raw_view == Some(true) {
                    false
                } else if !any_cat_sub_specified && raw_cat_master == Some(true) {
                    true
                } else {
                    perm_default(hierarchy_rank, manage_key)
                };
                let view_val = if manage_val {
                    true
                } else if let Some(v) = raw_view {
                    v
                } else if raw_manage == Some(false) {
                    false
                } else if !any_cat_sub_specified && raw_cat_master == Some(true) {
                    true
                } else {
                    perm_default(hierarchy_rank, view_key)
                };
                (view_val, manage_val)
            };
            flags.set(view_key, view_val);
            flags.set(manage_key, manage_val);
        }

        if dash_master && !DASHBOARD_TAB_KEYS.iter().any(|k| flags.contains_key(k)) {
            flags.set("can_view_dashboard", false);
            flags.set("can_export_dashboard_excel", false);
            flags.set("can_manage_dashboard_warranties", false);
        }
        let any_cat_view = CATALOG_SUB_PAIRS
            .iter()
            .any(|(vk, _)| flags.contains_key(vk));
        flags.set("can_view_catalogs_masters", cat_master && any_cat_view);
        let export_cat_techs = flags.contains_key("can_view_catalogs_masters")
            && flags.contains_key("can_view_catalog_technicians")
            && raw
                .get("can_export_catalog_technicians")
                .and_then(|v| v.as_bool())
                .unwrap_or_else(|| perm_default(hierarchy_rank, "can_export_catalog_technicians"));
        flags.set("can_export_catalog_technicians", export_cat_techs);
        flags.set("can_view_orders", orders_view);
        flags.set("can_manage_orders", orders_view && orders_manage);

        flags
    }

    pub fn to_json(self) -> serde_json::Value {
        let mut map = serde_json::Map::new();
        for &key in MODULE_PERMISSION_KEYS {
            map.insert(
                key.to_string(),
                serde_json::Value::Bool(self.contains_key(key)),
            );
        }
        serde_json::Value::Object(map)
    }
}

pub fn normalized_permissions(
    hierarchy_rank: i32,
    raw: &serde_json::Value,
) -> serde_json::Value {
    PermissionFlags::from_raw(hierarchy_rank, raw).to_json()
}

#[derive(Clone, Debug)]
pub struct AuthenticatedUser {
    pub session_id: Uuid,
    pub user_id: Uuid,
    pub username: String,
    pub full_name: String,
    #[allow(dead_code)] // Contexto de identidad retenido en extensión autenticada
    pub role_id: Uuid,
    #[allow(dead_code)] // Contexto de identidad retenido en extensión autenticada
    pub role_code: String,
    pub role_name: String,
    #[allow(dead_code)] // Contexto de identidad retenido en extensión autenticada
    pub department: String,
    pub hierarchy_rank: i32,
    pub can_view_security_module: bool,
    pub can_manage_roles: bool,
    pub can_manage_users: bool,
    pub can_assign_bases: bool,
    pub all_bases: bool,
    pub allowed_base_ids: Vec<Uuid>,
    pub all_systems: bool,
    pub allowed_system_ids: Vec<Uuid>,
    pub allowed_system_codes: Vec<String>,
    #[allow(dead_code)] // Consultado desde DB/sesión y expuesto en contexto autenticado
    pub must_change_password: bool,
    pub permissions: serde_json::Value,
    pub resolved_flags: Option<PermissionFlags>,
}

impl AuthenticatedUser {
    pub fn has_perm(&self, key: &str) -> bool {
        if let Some(flags) = self.resolved_flags {
            return flags.contains_key(key);
        }
        if key == "can_view_orders" {
            let rv = self.permissions.get("can_view_orders").and_then(|v| v.as_bool());
            let rm = self.permissions.get("can_manage_orders").and_then(|v| v.as_bool());
            if rv == Some(false) {
                return false;
            }
            if rm == Some(true) {
                return true;
            }
            return rv.unwrap_or_else(|| perm_default(self.hierarchy_rank, "can_view_orders"));
        }
        if key == "can_manage_orders" {
            if !self.has_perm("can_view_orders") {
                return false;
            }
            let rv = self.permissions.get("can_view_orders").and_then(|v| v.as_bool());
            let rm = self.permissions.get("can_manage_orders").and_then(|v| v.as_bool());
            if let Some(m) = rm {
                return m;
            }
            if rv == Some(true) {
                return false;
            }
            return perm_default(self.hierarchy_rank, "can_manage_orders");
        }
        if (key == "can_manage_governance" || key == "can_delete_orders")
            && self.hierarchy_rank < 100
        {
            return false;
        }
        if key == "can_view_governance" {
            if self.has_perm("can_manage_governance") {
                return true;
            }
            return self
                .permissions
                .get(key)
                .and_then(|v| v.as_bool())
                .unwrap_or_else(|| perm_default(self.hierarchy_rank, key));
        }
        if key == "can_export_dashboard_excel" {
            if !self.has_perm("can_view_dashboard") {
                return false;
            }
            return self
                .permissions
                .get(key)
                .and_then(|v| v.as_bool())
                .unwrap_or_else(|| perm_default(self.hierarchy_rank, key));
        }
        if key == "can_export_field_visibility" {
            if !self.has_perm("can_view_field_visibility") {
                return false;
            }
            return self
                .permissions
                .get(key)
                .and_then(|v| v.as_bool())
                .unwrap_or_else(|| perm_default(self.hierarchy_rank, key));
        }
        if key == "can_view_checklists" {
            return match self.permissions.get("can_view_checklists").and_then(|v| v.as_bool()) {
                Some(v) => v,
                None => {
                    CHECKLIST_CHILD_KEYS
                        .iter()
                        .any(|ck| self.permissions.get(*ck).and_then(|v| v.as_bool()) == Some(true))
                        || perm_default(self.hierarchy_rank, "can_view_checklists")
                }
            };
        }
        if CHECKLIST_CHILD_KEYS.contains(&key) {
            if !self.has_perm("can_view_checklists") {
                return false;
            }
            return self
                .permissions
                .get(key)
                .and_then(|v| v.as_bool())
                .unwrap_or_else(|| perm_default(self.hierarchy_rank, key));
        }
        if key == "can_view_dashboard_warranties" {
            if !self.has_perm("can_view_dashboard") {
                return false;
            }
            let raw_view = self.permissions.get(key).and_then(|v| v.as_bool());
            let raw_manage = self
                .permissions
                .get("can_manage_dashboard_warranties")
                .and_then(|v| v.as_bool());
            if raw_view == Some(false) {
                return false;
            }
            if raw_manage == Some(true) {
                return true;
            }
            return raw_view.unwrap_or_else(|| self.has_perm("can_view_dashboard"));
        }
        if key == "can_manage_dashboard_warranties" {
            if !self.has_perm("can_view_dashboard_warranties") {
                return false;
            }
            return self
                .permissions
                .get(key)
                .and_then(|v| v.as_bool())
                .unwrap_or_else(|| perm_default(self.hierarchy_rank, key));
        }
        if DASHBOARD_TAB_KEYS.contains(&key) {
            if !self.has_perm("can_view_dashboard") {
                return false;
            }
            return self
                .permissions
                .get(key)
                .and_then(|v| v.as_bool())
                .unwrap_or_else(|| self.has_perm("can_view_dashboard"));
        }
        for &(view_key, manage_key) in CATALOG_SUB_PAIRS {
            if key == view_key {
                if !self.has_perm("can_view_catalogs_masters") {
                    return false;
                }
                if self.permissions.get(manage_key).and_then(|v| v.as_bool()) == Some(true)
                    && self.permissions.get(view_key).and_then(|v| v.as_bool()) != Some(false)
                {
                    return true;
                }
                if let Some(v) = self.permissions.get(view_key).and_then(|v| v.as_bool()) {
                    return v;
                }
                return self
                    .permissions
                    .get(manage_key)
                    .and_then(|v| v.as_bool())
                    .unwrap_or_else(|| self.has_perm("can_view_catalogs_masters"));
            }
            if key == manage_key {
                if !self.has_perm("can_view_catalogs_masters") {
                    return false;
                }
                if self.permissions.get(view_key).and_then(|v| v.as_bool()) == Some(false) {
                    return false;
                }
                if let Some(m) = self.permissions.get(manage_key).and_then(|v| v.as_bool()) {
                    return m;
                }
                if self.permissions.get(view_key).and_then(|v| v.as_bool()) == Some(true) {
                    return false;
                }
                return self.has_perm("can_view_catalogs_masters");
            }
        }
        if key == "can_export_catalog_technicians" {
            if !self.has_perm("can_view_catalogs_masters")
                || !self.has_perm("can_view_catalog_technicians")
            {
                return false;
            }
            return self
                .permissions
                .get(key)
                .and_then(|v| v.as_bool())
                .unwrap_or_else(|| perm_default(self.hierarchy_rank, key));
        }
        self.permissions
            .get(key)
            .and_then(|v| v.as_bool())
            .unwrap_or_else(|| perm_default(self.hierarchy_rank, key))
    }

    /// Cláusula SQL para aislar datos según las bases permitidas del usuario.
    /// Si `all_bases` es `true`, no restringe. Si es `false` y no tiene bases, devuelve `AND FALSE`.
    pub fn sql_base_scope_clause(&self, col: &str) -> String {
        if self.all_bases {
            return String::new();
        }
        if self.allowed_base_ids.is_empty() {
            return "AND FALSE".to_string();
        }
        let ids: Vec<String> = self
            .allowed_base_ids
            .iter()
            .map(|id| format!("'{}'::uuid", id))
            .collect();
        format!("AND {} IN ({})", col, ids.join(", "))
    }

    /// Cláusula SQL para aislar órdenes según los Sistemas Externos autorizados del usuario.
    /// Si `all_systems` es `true`, no restringe. Si es `false` y no tiene sistemas, devuelve `AND FALSE`.
    pub fn sql_system_scope_clause(&self, col: &str) -> String {
        if self.all_systems {
            return String::new();
        }
        if self.allowed_system_codes.is_empty() {
            return "AND FALSE".to_string();
        }
        let quoted: Vec<String> = self
            .allowed_system_codes
            .iter()
            .map(|c| format!("'{}'", c.trim().to_ascii_uppercase().replace('\'', "''")))
            .collect();
        format!(
            "AND UPPER(TRIM(COALESCE(NULLIF(TRIM({}), ''), 'JIREH_SPS'))) IN ({})",
            col,
            quoted.join(", ")
        )
    }

    pub fn can_access_base(&self, base_id: Option<Uuid>) -> bool {
        if self.all_bases {
            return true;
        }
        match base_id {
            Some(bid) => self.allowed_base_ids.contains(&bid),
            None => false,
        }
    }

    pub fn can_access_system_code(&self, code: Option<&str>) -> bool {
        if self.all_systems {
            return true;
        }
        let normalized = code
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("JIREH_SPS")
            .to_ascii_uppercase();
        self.allowed_system_codes
            .iter()
            .any(|c| c.eq_ignore_ascii_case(&normalized))
    }

    pub fn can_access_system_id(&self, system_id: Uuid) -> bool {
        self.all_systems || self.allowed_system_ids.contains(&system_id)
    }

    pub fn is_super_admin(&self) -> bool {
        self.hierarchy_rank >= 100 && self.can_view_security_module && self.can_manage_roles
    }

    /// Evalúa si el alcance territorial de bases del solicitante cubre íntegramente el alcance objetivo.
    pub fn covers_base_scope(&self, target_all_bases: bool, target_base_ids: &[Uuid]) -> bool {
        if self.all_bases {
            return true;
        }
        if target_all_bases {
            return false;
        }
        target_base_ids
            .iter()
            .all(|bid| self.allowed_base_ids.contains(bid))
    }

    /// Evalúa si el alcance de sistemas externos del solicitante cubre íntegramente el alcance objetivo.
    pub fn covers_system_scope(
        &self,
        target_all_systems: bool,
        target_system_ids: &[Uuid],
    ) -> bool {
        if self.all_systems {
            return true;
        }
        if target_all_systems {
            return false;
        }
        target_system_ids
            .iter()
            .all(|sid| self.can_access_system_id(*sid))
    }

    /// Control centralizado para creación/edición de roles y asignación de roles a usuarios.
    /// Garantiza que ningún usuario otorgue jerarquía, capacidades administrativas ni permisos modulares
    /// superiores a los que él mismo posee.
    #[allow(clippy::too_many_arguments)]
    pub fn validate_role_grantable(
        &self,
        target_name: &str,
        target_rank: i32,
        target_view_sec: bool,
        target_manage_roles: bool,
        target_manage_users: bool,
        target_assign_bases: bool,
        target_perms: &serde_json::Value,
    ) -> Result<(), (StatusCode, String)> {
        if !(1..=100).contains(&target_rank) {
            return Err((
                StatusCode::BAD_REQUEST,
                "El rango jerárquico debe estar entre 1 y 100.".to_string(),
            ));
        }

        if !self.can_admin_rank(target_rank) {
            return Err((
                StatusCode::FORBIDDEN,
                format!(
                    "Jerarquía estricta: no puedes asignar ni administrar el nivel '{}' (rango {}).",
                    target_name, target_rank
                ),
            ));
        }

        if self.hierarchy_rank < 100 && (target_view_sec || target_manage_roles) {
            return Err((
                StatusCode::FORBIDDEN,
                "No puedes otorgar o asignar un nivel con control de seguridad superior."
                    .to_string(),
            ));
        }

        if (target_view_sec && !self.can_view_security_module)
            || (target_manage_roles && !self.can_manage_roles)
            || (target_manage_users && !self.can_manage_users)
            || (target_assign_bases && !self.can_assign_bases)
        {
            return Err((
                StatusCode::FORBIDDEN,
                "No puedes otorgar capacidades de administración que tu propio nivel no posee."
                    .to_string(),
            ));
        }

        let normalized = normalized_permissions(target_rank, target_perms);
        for &key in MODULE_PERMISSION_KEYS {
            let explicit_true = target_perms.get(key).and_then(|v| v.as_bool()) == Some(true);
            let requested_true =
                explicit_true || normalized.get(key).and_then(|v| v.as_bool()) == Some(true);
            if requested_true && !self.has_perm(key) {
                return Err((
                    StatusCode::FORBIDDEN,
                    format!(
                        "No puedes otorgar el permiso modular '{}' porque tu propio nivel no lo posee.",
                        key
                    ),
                ));
            }
            if explicit_true
                && (key == "can_manage_governance" || key == "can_delete_orders")
                && target_rank < 100
            {
                return Err((
                    StatusCode::FORBIDDEN,
                    format!(
                        "El permiso exclusivo '{}' requiere jerarquía administrativa máxima (rango 100).",
                        key
                    ),
                ));
            }
            if requested_true
                && key == "can_manage_governance"
                && (!self.all_bases || !self.all_systems)
            {
                return Err((
                    StatusCode::FORBIDDEN,
                    "Solo un usuario con alcance global en bases y sistemas puede delegar 'can_manage_governance'."
                        .to_string(),
                ));
            }
        }

        Ok(())
    }

    /// Indica si este nivel puede administrar (ver/crear/editar) el rango jerárquico objetivo.
    /// Regla estricta: un nivel inferior no puede crear/editar niveles superiores ni iguales,
    /// salvo Gerencia máxima (hierarchy_rank >= 100).
    pub fn can_admin_rank(&self, target_rank: i32) -> bool {
        if self.hierarchy_rank >= 100 {
            target_rank <= self.hierarchy_rank
        } else {
            target_rank < self.hierarchy_rank
        }
    }
}

pub fn require_perm(
    auth_user: &AuthenticatedUser,
    key: &str,
    msg: &str,
) -> Result<(), (StatusCode, String)> {
    if auth_user.has_perm(key) {
        Ok(())
    } else {
        Err((StatusCode::FORBIDDEN, msg.to_string()))
    }
}

pub fn require_any_perm(
    auth_user: &AuthenticatedUser,
    keys: &[&str],
    msg: &str,
) -> Result<(), (StatusCode, String)> {
    if keys.iter().any(|k| auth_user.has_perm(k)) {
        Ok(())
    } else {
        Err((StatusCode::FORBIDDEN, msg.to_string()))
    }
}

pub fn require_global_scope(
    auth_user: &AuthenticatedUser,
    msg: &str,
) -> Result<(), (StatusCode, String)> {
    if auth_user.all_bases && auth_user.all_systems {
        Ok(())
    } else {
        Err((StatusCode::FORBIDDEN, msg.to_string()))
    }
}

/// Exige conjuntamente para operaciones de administración global de Gobernanza:
/// - Permiso explícito `can_manage_governance`
/// - Jerarquía administrativa autorizada (`hierarchy_rank >= 100`)
/// - Alcance global completo (`all_bases = true && all_systems = true`)
pub fn require_governance_admin(
    auth_user: &AuthenticatedUser,
    perm_msg: &str,
) -> Result<(), (StatusCode, String)> {
    if auth_user.hierarchy_rank < 100 || !auth_user.has_perm("can_manage_governance") {
        return Err((StatusCode::FORBIDDEN, perm_msg.to_string()));
    }
    require_global_scope(
        auth_user,
        "Solo cuentas de Gerencia con alcance global en bases y sistemas pueden modificar la configuración de Gobernanza.",
    )
}

/// Normaliza y valida estrictamente un nombre de usuario:
/// únicamente letras ASCII mayúsculas (`A-Z`), sin números, espacios ni signos (3 a 60 caracteres).
pub fn validate_username(raw: &str) -> Result<String, (StatusCode, String)> {
    let clean = raw.trim().to_ascii_uppercase();
    if clean.len() < 3 || clean.len() > 60 {
        return Err((
            StatusCode::BAD_REQUEST,
            "El nombre de usuario debe tener entre 3 y 60 letras mayúsculas.".to_string(),
        ));
    }
    if !clean.chars().all(|c| c.is_ascii_uppercase()) {
        return Err((
            StatusCode::BAD_REQUEST,
            "El usuario solo admite letras mayúsculas (A-Z), sin números, espacios ni signos."
                .to_string(),
        ));
    }
    Ok(clean)
}

pub fn hash_password(password: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| {
            tracing::error!(error = ?e, "hash_password argon2 failure");
            "Error interno al procesar la contraseña.".to_string()
        })
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    let Ok(parsed_hash) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed_hash)
        .is_ok()
}

pub fn generate_session_token() -> (String, String) {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    let raw_token = hex::encode(bytes);
    let token_hash = hash_token(&raw_token);
    (raw_token, token_hash)
}

pub const SESSION_COOKIE_NAME: &str = "jantrar_session";
pub const CSRF_COOKIE_NAME: &str = "jantrar_csrf";
pub const CSRF_HEADER_NAME: &str = "x-csrf-token";
pub const BACKGROUND_POLL_HEADER: &str = "x-ordexa-background";
pub const SESSION_MAX_TTL_SECS: i64 = 12 * 60 * 60;
pub const SESSION_IDLE_TIMEOUT_SECS: i64 = 30 * 60;
pub const SESSION_TOUCH_INTERVAL_SECS: i64 = 60;

pub fn hash_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn derive_csrf_token(raw_session_token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"jantrar-csrf-v1:");
    hasher.update(raw_session_token.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    std::hint::black_box(diff) == 0
}

pub fn extract_cookie_value<'a>(headers: &'a HeaderMap, cookie_name: &str) -> Option<&'a str> {
    for hv in headers.get_all(header::COOKIE) {
        let Ok(raw) = hv.to_str() else {
            continue;
        };
        for part in raw.split(';') {
            let trimmed = part.trim();
            if let Some((name, val)) = trimmed.split_once('=')
                && name.trim() == cookie_name
            {
                let v = val.trim();
                if !v.is_empty() {
                    return Some(v);
                }
            }
        }
    }
    None
}

pub fn append_session_cookies(
    headers: &mut HeaderMap,
    raw_session_token: &str,
    cookie_secure: bool,
    remember_session: bool,
) {
    let secure_attr = if cookie_secure { "; Secure" } else { "" };
    let max_age_attr = if remember_session {
        format!("; Max-Age={}", SESSION_MAX_TTL_SECS)
    } else {
        String::new()
    };
    let csrf_token = derive_csrf_token(raw_session_token);
    let session_cookie = format!(
        "{}={}; HttpOnly; SameSite=Lax; Path=/api{}{}",
        SESSION_COOKIE_NAME, raw_session_token, max_age_attr, secure_attr
    );
    let csrf_cookie = format!(
        "{}={}; SameSite=Lax; Path=/{}{}",
        CSRF_COOKIE_NAME, csrf_token, max_age_attr, secure_attr
    );
    if let Ok(hv) = HeaderValue::from_str(&session_cookie) {
        headers.append(header::SET_COOKIE, hv);
    }
    if let Ok(hv) = HeaderValue::from_str(&csrf_cookie) {
        headers.append(header::SET_COOKIE, hv);
    }
}

pub fn append_clear_session_cookies(headers: &mut HeaderMap, cookie_secure: bool) {
    let secure_attr = if cookie_secure { "; Secure" } else { "" };
    let clear_session = format!(
        "{}=; HttpOnly; SameSite=Lax; Path=/api; Max-Age=0; Expires=Thu, 01 Jan 1970 00:00:00 GMT{}",
        SESSION_COOKIE_NAME, secure_attr
    );
    let clear_csrf = format!(
        "{}=; SameSite=Lax; Path=/; Max-Age=0; Expires=Thu, 01 Jan 1970 00:00:00 GMT{}",
        CSRF_COOKIE_NAME, secure_attr
    );
    if let Ok(hv) = HeaderValue::from_str(&clear_session) {
        headers.append(header::SET_COOKIE, hv);
    }
    if let Ok(hv) = HeaderValue::from_str(&clear_csrf) {
        headers.append(header::SET_COOKIE, hv);
    }
}

fn unauthorized_cleared_response(msg: &str, cookie_secure: bool) -> Response {
    let mut resp = (StatusCode::UNAUTHORIZED, msg.to_string()).into_response();
    append_clear_session_cookies(resp.headers_mut(), cookie_secure);
    resp
}

fn extract_origin_from_referer(referer: &str) -> Option<String> {
    let trimmed = referer.trim();
    let scheme_end = trimmed.find("://")?;
    let rest = &trimmed[scheme_end + 3..];
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let origin = &trimmed[..scheme_end + 3 + authority_end];
    if origin.is_empty() {
        None
    } else {
        Some(origin.to_string())
    }
}

fn is_allowed_request_origin(
    config: &Config,
    peer_ip: Option<IpAddr>,
    headers: &HeaderMap,
    raw_origin: &str,
) -> bool {
    let origin = raw_origin.trim().trim_end_matches('/');
    if origin.is_empty() || origin.eq_ignore_ascii_case("null") {
        return false;
    }
    if config
        .cors_allowed_origins
        .iter()
        .any(|allowed| allowed != "*" && allowed.trim_end_matches('/').eq_ignore_ascii_case(origin))
    {
        return true;
    }
    if let Some(host_val) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) {
        let host = host_val.trim();
        if !host.is_empty()
            && !host.chars().any(char::is_whitespace)
            && !host.contains('/')
        {
            let expected_scheme = if effective_cookie_secure(config, peer_ip, headers) {
                "https"
            } else {
                "http"
            };
            let same_host_origin = format!("{}://{}", expected_scheme, host);
            if same_host_origin.eq_ignore_ascii_case(origin) {
                return true;
            }
        }
    }
    false
}

pub fn validate_csrf_origin_headers(
    config: &Config,
    peer_ip: Option<IpAddr>,
    headers: &HeaderMap,
) -> Result<(), (StatusCode, String)> {
    if let Some(sfs) = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
        let low = sfs.trim().to_ascii_lowercase();
        if !matches!(low.as_str(), "same-origin" | "same-site" | "none") {
            return Err((
                StatusCode::FORBIDDEN,
                "Solicitud rechazada por política CSRF de origen cruzado.".to_string(),
            ));
        }
    }

    if let Some(origin_hdr) = headers.get(header::ORIGIN) {
        let Ok(origin_str) = origin_hdr.to_str() else {
            return Err((
                StatusCode::FORBIDDEN,
                "Encabezado Origin inválido.".to_string(),
            ));
        };
        if !is_allowed_request_origin(config, peer_ip, headers, origin_str) {
            return Err((
                StatusCode::FORBIDDEN,
                "Origen no autorizado para operaciones con sesión.".to_string(),
            ));
        }
    } else if let Some(referer_hdr) = headers.get(header::REFERER) {
        let Ok(referer_str) = referer_hdr.to_str() else {
            return Err((
                StatusCode::FORBIDDEN,
                "Encabezado Referer inválido.".to_string(),
            ));
        };
        let Some(ref_origin) = extract_origin_from_referer(referer_str) else {
            return Err((
                StatusCode::FORBIDDEN,
                "Referer inválido para operaciones con sesión.".to_string(),
            ));
        };
        if !is_allowed_request_origin(config, peer_ip, headers, &ref_origin) {
            return Err((
                StatusCode::FORBIDDEN,
                "Origen de referencia no autorizado para operaciones con sesión.".to_string(),
            ));
        }
    }

    Ok(())
}

pub async fn create_user_session(
    pool: &PgPool,
    user_id: Uuid,
    user_agent: Option<&str>,
) -> Result<(String, DateTime<Utc>), sqlx::Error> {
    create_user_session_with_options(pool, user_id, user_agent, false).await
}

/// Crea una nueva sesión opaca con tope máximo de 12 horas; si `remember_session` es falso,
/// caducará además tras 30 minutos de inactividad real y usará cookie efímera de navegador.
pub async fn create_user_session_with_options(
    pool: &PgPool,
    user_id: Uuid,
    user_agent: Option<&str>,
    remember_session: bool,
) -> Result<(String, DateTime<Utc>), sqlx::Error> {
    let (raw_token, token_hash) = generate_session_token();
    let expires_at = Utc::now() + Duration::seconds(SESSION_MAX_TTL_SECS);

    sqlx::query(
        r#"
        INSERT INTO user_sessions (user_id, token_hash, user_agent, expires_at, remember_session)
        VALUES ($1, $2, $3, $4, $5)
        "#,
    )
    .bind(user_id)
    .bind(&token_hash)
    .bind(user_agent)
    .bind(expires_at)
    .bind(remember_session)
    .execute(pool)
    .await?;

    Ok((raw_token, expires_at))
}

pub async fn load_auth_user_profile(
    pool: &PgPool,
    user_id: Uuid,
) -> Result<Option<AuthUserProfile>, sqlx::Error> {
    #[derive(sqlx::FromRow)]
    struct UserRoleRow {
        id: Uuid,
        username: String,
        full_name: String,
        email: Option<String>,
        phone: Option<String>,
        job_title: Option<String>,
        department: String,
        role_id: Uuid,
        role_code: String,
        role_name: String,
        role_color_hex: String,
        hierarchy_rank: i32,
        can_view_security_module: bool,
        can_manage_roles: bool,
        can_manage_users: bool,
        can_assign_bases: bool,
        all_bases: bool,
        all_systems: bool,
        must_change_password: bool,
        theme_id: String,
        theme_mode: String,
        ui_preferences: serde_json::Value,
        permissions: serde_json::Value,
        allowed_bases: sqlx::types::Json<Vec<BaseSummary>>,
        allowed_systems: sqlx::types::Json<Vec<SystemSummary>>,
    }

    let row = sqlx::query_as::<_, UserRoleRow>(
        r#"
        SELECT
            u.id,
            u.username,
            u.full_name,
            u.email,
            u.phone,
            u.job_title,
            COALESCE(NULLIF(TRIM(u.department), ''), r.department) AS department,
            r.id AS role_id,
            r.code AS role_code,
            r.name AS role_name,
            r.color_hex AS role_color_hex,
            r.hierarchy_rank,
            r.can_view_security_module,
            r.can_manage_roles,
            r.can_manage_users,
            r.can_assign_bases,
            u.all_bases,
            u.all_systems,
            u.must_change_password,
            u.theme_id,
            u.theme_mode,
            COALESCE(u.ui_preferences, '{}'::jsonb) AS ui_preferences,
            r.permissions,
            CASE
                WHEN u.all_bases THEN COALESCE(
                    (
                        SELECT jsonb_agg(jsonb_build_object('id', b.id, 'code', b.code, 'name', b.name) ORDER BY b.name ASC)
                        FROM bases b
                        WHERE b.is_active = TRUE
                    ),
                    '[]'::jsonb
                )
                ELSE COALESCE(
                    (
                        SELECT jsonb_agg(jsonb_build_object('id', b.id, 'code', b.code, 'name', b.name) ORDER BY b.name ASC)
                        FROM user_bases ub
                        JOIN bases b ON b.id = ub.base_id
                        WHERE ub.user_id = u.id
                    ),
                    CASE
                        WHEN u.base_id IS NOT NULL THEN (
                            SELECT COALESCE(
                                jsonb_agg(jsonb_build_object('id', b.id, 'code', b.code, 'name', b.name)),
                                '[]'::jsonb
                            )
                            FROM bases b
                            WHERE b.id = u.base_id
                        )
                        ELSE '[]'::jsonb
                    END
                )
            END AS allowed_bases,
            CASE
                WHEN u.all_systems THEN COALESCE(
                    (
                        SELECT jsonb_agg(jsonb_build_object('id', es.id, 'code', es.code, 'name', es.name) ORDER BY es.name ASC)
                        FROM external_systems es
                        WHERE es.is_active = TRUE
                    ),
                    '[]'::jsonb
                )
                ELSE COALESCE(
                    (
                        SELECT jsonb_agg(jsonb_build_object('id', es.id, 'code', es.code, 'name', es.name) ORDER BY es.name ASC)
                        FROM user_systems us
                        JOIN external_systems es ON es.id = us.system_id
                        WHERE us.user_id = u.id
                    ),
                    '[]'::jsonb
                )
            END AS allowed_systems
        FROM users u
        JOIN roles r ON r.id = u.role_id
        WHERE u.id = $1
          AND u.is_active = TRUE
          AND r.is_active = TRUE
        "#,
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await?;

    let Some(r) = row else {
        return Ok(None);
    };

    let allowed_bases = r.allowed_bases.0;
    let allowed_systems = r.allowed_systems.0;

    let resolved_perms = normalized_permissions(r.hierarchy_rank, &r.permissions);
    let orders_tab_order = extract_tab_order(
        &r.ui_preferences,
        "orders_tab_order",
        DEFAULT_ORDERS_TAB_ORDER,
    );
    let dashboard_tab_order = extract_tab_order(
        &r.ui_preferences,
        "dashboard_tab_order",
        DEFAULT_DASHBOARD_TAB_ORDER,
    );

    Ok(Some(AuthUserProfile {
        id: r.id,
        username: r.username,
        full_name: r.full_name,
        email: r.email,
        phone: r.phone,
        job_title: r.job_title,
        department: r.department,
        role_id: r.role_id,
        role_code: r.role_code,
        role_name: r.role_name,
        role_color_hex: r.role_color_hex,
        hierarchy_rank: r.hierarchy_rank,
        can_view_security_module: r.can_view_security_module,
        can_manage_roles: r.can_manage_roles,
        can_manage_users: r.can_manage_users,
        can_assign_bases: r.can_assign_bases,
        all_bases: r.all_bases,
        allowed_bases,
        all_systems: r.all_systems,
        allowed_systems,
        must_change_password: r.must_change_password,
        theme_id: r.theme_id,
        theme_mode: r.theme_mode,
        orders_tab_order,
        dashboard_tab_order,
        permissions: resolved_perms,
    }))
}

pub async fn require_auth(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(config): Extension<Config>,
    request: Request<Body>,
    next: Next,
) -> Response {
    match require_auth_inner(pool, config, request, next).await {
        Ok(resp) => resp,
        Err(resp) => *resp,
    }
}

async fn require_auth_inner(
    pool: Option<Arc<PgPool>>,
    config: Config,
    mut request: Request<Body>,
    next: Next,
) -> Result<Response, Box<Response>> {
    let pool = pool.as_ref().ok_or_else(|| {
        Box::new(
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "Base de datos no disponible".to_string(),
            )
                .into_response(),
        )
    })?;

    let is_mutating = !matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS
    );
    if is_mutating {
        let peer_ip = request
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip());
        validate_csrf_origin_headers(&config, peer_ip, request.headers())
            .map_err(|e| Box::new(e.into_response()))?;
    }

    let Some(raw_token) =
        extract_cookie_value(request.headers(), SESSION_COOKIE_NAME).map(ToString::to_string)
    else {
        return Err(Box::new(unauthorized_cleared_response(
            "Sesión requerida. Inicia sesión para continuar.",
            config.cookie_secure,
        )));
    };

    if raw_token.len() < 16 {
        return Err(Box::new(unauthorized_cleared_response(
            "Cookie de sesión inválida.",
            config.cookie_secure,
        )));
    }

    let token_hash = hash_token(&raw_token);

    #[derive(sqlx::FromRow)]
    struct SessionAuthRow {
        session_id: Uuid,
        expires_at: DateTime<Utc>,
        last_seen_at: DateTime<Utc>,
        remember_session: bool,
        user_id: Uuid,
        username: String,
        full_name: String,
        role_id: Uuid,
        role_code: String,
        role_name: String,
        department: String,
        hierarchy_rank: i32,
        can_view_security_module: bool,
        can_manage_roles: bool,
        can_manage_users: bool,
        can_assign_bases: bool,
        all_bases: bool,
        legacy_base_id: Option<Uuid>,
        all_systems: bool,
        must_change_password: bool,
        permissions: serde_json::Value,
        allowed_base_ids: Vec<Uuid>,
        allowed_system_ids: Vec<Uuid>,
        allowed_system_codes: Vec<String>,
    }

    let session = sqlx::query_as::<_, SessionAuthRow>(
        r#"
        SELECT
            s.id AS session_id,
            s.expires_at,
            s.last_seen_at,
            s.remember_session,
            u.id AS user_id,
            u.username,
            u.full_name,
            r.id AS role_id,
            r.code AS role_code,
            r.name AS role_name,
            COALESCE(NULLIF(TRIM(u.department), ''), r.department) AS department,
            r.hierarchy_rank,
            r.can_view_security_module,
            r.can_manage_roles,
            r.can_manage_users,
            r.can_assign_bases,
            u.all_bases,
            u.base_id AS legacy_base_id,
            u.all_systems,
            u.must_change_password,
            r.permissions,
            CASE
                WHEN u.all_bases THEN '{}'::uuid[]
                ELSE COALESCE(
                    ARRAY(
                        SELECT ub.base_id
                        FROM user_bases ub
                        WHERE ub.user_id = u.id
                        ORDER BY ub.base_id
                    ),
                    '{}'::uuid[]
                )
            END AS allowed_base_ids,
            CASE
                WHEN u.all_systems THEN '{}'::uuid[]
                ELSE COALESCE(sys_scope.sys_ids, '{}'::uuid[])
            END AS allowed_system_ids,
            CASE
                WHEN u.all_systems THEN '{}'::text[]
                ELSE COALESCE(sys_scope.sys_codes, '{}'::text[])
            END AS allowed_system_codes
        FROM user_sessions s
        JOIN users u ON u.id = s.user_id
        JOIN roles r ON r.id = u.role_id
        LEFT JOIN LATERAL (
            SELECT
                ARRAY_AGG(es.id ORDER BY es.id) AS sys_ids,
                ARRAY_AGG(UPPER(TRIM(es.code)) ORDER BY es.id) AS sys_codes
            FROM user_systems us
            JOIN external_systems es ON es.id = us.system_id
            WHERE NOT u.all_systems
              AND us.user_id = u.id
        ) sys_scope ON TRUE
        WHERE s.token_hash = $1
          AND u.is_active = TRUE
          AND r.is_active = TRUE
        "#,
    )
    .bind(&token_hash)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| Box::new(crate::errors::db_err("require_auth lookup session", e).into_response()))?;

    let Some(sess) = session else {
        return Err(Box::new(unauthorized_cleared_response(
            "Sesión expirada o revocada. Vuelve a iniciar sesión.",
            config.cookie_secure,
        )));
    };

    let now = Utc::now();
    if sess.expires_at <= now {
        let _ = sqlx::query("DELETE FROM user_sessions WHERE id = $1")
            .bind(sess.session_id)
            .execute(pool.as_ref())
            .await;
        return Err(Box::new(unauthorized_cleared_response(
            "Tu sesión alcanzó el límite de 12 horas. Inicia sesión nuevamente.",
            config.cookie_secure,
        )));
    }

    if !sess.remember_session
        && now.signed_duration_since(sess.last_seen_at)
            > Duration::seconds(SESSION_IDLE_TIMEOUT_SECS)
    {
        let _ = sqlx::query("DELETE FROM user_sessions WHERE id = $1")
            .bind(sess.session_id)
            .execute(pool.as_ref())
            .await;
        return Err(Box::new(unauthorized_cleared_response(
            "Tu sesión expiró tras 30 minutos sin actividad. Vuelve a iniciar sesión.",
            config.cookie_secure,
        )));
    }

    if is_mutating {
        let csrf_cookie = extract_cookie_value(request.headers(), CSRF_COOKIE_NAME)
            .ok_or_else(|| {
                Box::new(
                    (
                        StatusCode::FORBIDDEN,
                        "Cookie CSRF requerida. Recarga la sesión para continuar.".to_string(),
                    )
                        .into_response(),
                )
            })?;
        let csrf_header = request
            .headers()
            .get(CSRF_HEADER_NAME)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                Box::new(
                    (
                        StatusCode::FORBIDDEN,
                        "Encabezado X-CSRF-Token requerido para esta operación.".to_string(),
                    )
                        .into_response(),
                )
            })?;
        let expected_csrf = derive_csrf_token(&raw_token);
        if !constant_time_eq(csrf_cookie.as_bytes(), csrf_header.as_bytes())
            || !constant_time_eq(csrf_header.as_bytes(), expected_csrf.as_bytes())
        {
            return Err(Box::new(
                (
                    StatusCode::FORBIDDEN,
                    "Token CSRF inválido o desincronizado.".to_string(),
                )
                    .into_response(),
            ));
        }
    }

    let allowed_base_ids = if sess.all_bases {
        Vec::new()
    } else {
        let mut ids = sess.allowed_base_ids;
        if ids.is_empty()
            && let Some(legacy_bid) = sess.legacy_base_id
        {
            ids.push(legacy_bid);
        }
        ids
    };

    let (allowed_system_ids, allowed_system_codes) = if sess.all_systems {
        (Vec::new(), Vec::new())
    } else {
        (sess.allowed_system_ids, sess.allowed_system_codes)
    };

static SESSION_TOUCH_IN_FLIGHT: OnceLock<Mutex<HashSet<Uuid>>> = OnceLock::new();

struct SessionTouchGuard(Uuid);

impl Drop for SessionTouchGuard {
    fn drop(&mut self) {
        if let Some(set) = SESSION_TOUCH_IN_FLIGHT.get()
            && let Ok(mut guard) = set.lock()
        {
            guard.remove(&self.0);
        }
    }
}

fn try_acquire_session_touch_slot(session_id: Uuid) -> Option<SessionTouchGuard> {
    let set = SESSION_TOUCH_IN_FLIGHT.get_or_init(|| Mutex::new(HashSet::new()));
    let mut guard = set.lock().unwrap_or_else(|e| e.into_inner());
    if guard.insert(session_id) {
        Some(SessionTouchGuard(session_id))
    } else {
        None
    }
}

    let is_background_poll = request
        .headers()
        .get(BACKGROUND_POLL_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false);

    let is_activity_ping = request.uri().path() == "/api/auth/activity";

    if !is_background_poll
        && !is_activity_ping
        && now.signed_duration_since(sess.last_seen_at)
            > Duration::seconds(SESSION_TOUCH_INTERVAL_SECS)
        && let Some(touch_guard) = try_acquire_session_touch_slot(sess.session_id)
    {
        let bg_pool = Arc::clone(pool);
        let session_id = sess.session_id;
        tokio::spawn(async move {
            let _guard = touch_guard;
            let _ = sqlx::query(
                "UPDATE user_sessions
                 SET last_seen_at = CURRENT_TIMESTAMP
                 WHERE id = $1
                   AND COALESCE(last_seen_at, created_at) <= CURRENT_TIMESTAMP - INTERVAL '55 seconds'",
            )
            .bind(session_id)
            .execute(bg_pool.as_ref())
            .await;
        });
    }

    let resolved_flags = PermissionFlags::from_raw(sess.hierarchy_rank, &sess.permissions);
    let must_change_pw = sess.must_change_password;
    let allowed_while_pw_reset = must_change_pw
        && matches!(
            request.uri().path(),
            "/api/auth/me" | "/api/auth/activity" | "/api/auth/change-password" | "/api/auth/logout"
        );

    request.extensions_mut().insert(AuthenticatedUser {
        session_id: sess.session_id,
        user_id: sess.user_id,
        username: sess.username,
        full_name: sess.full_name,
        role_id: sess.role_id,
        role_code: sess.role_code,
        role_name: sess.role_name,
        department: sess.department,
        hierarchy_rank: sess.hierarchy_rank,
        can_view_security_module: sess.can_view_security_module,
        can_manage_roles: sess.can_manage_roles,
        can_manage_users: sess.can_manage_users,
        can_assign_bases: sess.can_assign_bases,
        all_bases: sess.all_bases,
        allowed_base_ids,
        all_systems: sess.all_systems,
        allowed_system_ids,
        allowed_system_codes,
        must_change_password: must_change_pw,
        permissions: serde_json::Value::Null,
        resolved_flags: Some(resolved_flags),
    });

    if must_change_pw && !allowed_while_pw_reset {
        return Err(Box::new(
            (
                StatusCode::FORBIDDEN,
                "PASSWORD_CHANGE_REQUIRED: Debes actualizar tu contraseña temporal antes de operar el sistema."
                    .to_string(),
            )
                .into_response(),
        ));
    }

    Ok(next.run(request).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_auth_user(hierarchy_rank: i32, all_bases: bool, allowed_base_ids: Vec<Uuid>) -> AuthenticatedUser {
        AuthenticatedUser {
            session_id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            username: "tester".to_string(),
            full_name: "Tester".to_string(),
            role_id: Uuid::new_v4(),
            role_code: "TEST".to_string(),
            role_name: "Test Role".to_string(),
            department: "ENSE".to_string(),
            hierarchy_rank,
            can_view_security_module: hierarchy_rank >= 100,
            can_manage_roles: hierarchy_rank >= 100,
            can_manage_users: hierarchy_rank >= 80,
            can_assign_bases: hierarchy_rank >= 100,
            all_bases,
            allowed_base_ids,
            all_systems: true,
            allowed_system_ids: Vec::new(),
            allowed_system_codes: Vec::new(),
            must_change_password: false,
            permissions: normalized_permissions(hierarchy_rank, &serde_json::json!({})),
            resolved_flags: None,
        }
    }

    #[test]
    fn permission_flags_match_json_normalization_across_ranks_and_overrides() {
        assert_eq!(MODULE_PERMISSION_KEYS.len(), 37);
        for (idx, &key) in MODULE_PERMISSION_KEYS.iter().enumerate() {
            assert_eq!(PermissionFlags::bit_index(key), Some(idx as u32));
        }
        assert_eq!(PermissionFlags::bit_index("non_existent_key"), None);

        let overrides = [
            serde_json::json!({}),
            serde_json::json!({ "can_view_orders": true }),
            serde_json::json!({ "can_view_orders": false, "can_manage_orders": true }),
            serde_json::json!({ "can_view_dashboard": false, "can_export_dashboard_excel": true }),
            serde_json::json!({
                "can_view_dashboard_general": false,
                "can_view_dashboard_order_types": false,
                "can_view_dashboard_zones": false,
                "can_view_dashboard_technicians": false,
                "can_view_dashboard_recurrence": false,
                "can_view_dashboard_warranties": false,
            }),
            serde_json::json!({ "can_view_catalog_mct_statuses": true, "can_manage_catalog_mct_statuses": false }),
            serde_json::json!({ "can_view_catalogs_masters": false, "can_manage_catalog_technicians": true }),
            serde_json::json!({ "can_view_catalogs_masters": false, "can_export_catalog_technicians": true }),
            serde_json::json!({ "can_view_catalog_technicians": false, "can_export_catalog_technicians": true }),
            serde_json::json!({
                "can_view_catalog_technicians": true,
                "can_manage_catalog_technicians": false,
                "can_export_catalog_technicians": true
            }),
            serde_json::json!({ "can_view_checklists": true, "can_export_checklists": true }),
            serde_json::json!({ "can_view_governance": true, "can_manage_governance": true }),
        ];

        for rank in [20, 50, 80, 100] {
            for raw in &overrides {
                let flags = PermissionFlags::from_raw(rank, raw);
                let json_map = normalized_permissions(rank, raw);
                let mut user_flags = sample_auth_user(rank, true, Vec::new());
                user_flags.permissions = serde_json::Value::Null;
                user_flags.resolved_flags = Some(flags);

                let mut user_json = sample_auth_user(rank, true, Vec::new());
                user_json.permissions = json_map.clone();
                user_json.resolved_flags = None;

                for &key in MODULE_PERMISSION_KEYS {
                    assert_eq!(
                        user_flags.has_perm(key),
                        user_json.has_perm(key),
                        "Parity mismatch for rank={rank} key={key} raw={raw}"
                    );
                    assert_eq!(
                        flags.contains_key(key),
                        json_map.get(key).and_then(|v| v.as_bool()).unwrap_or(false),
                        "JSON parity mismatch for rank={rank} key={key} raw={raw}"
                    );
                }
            }
        }
    }

    #[test]
    fn hashes_and_verifies_argon2_passwords() {
        let hash = hash_password("MiClaveSegura#2026").expect("hash must succeed");
        assert!(hash.starts_with("$argon2"));
        assert!(verify_password("MiClaveSegura#2026", &hash));
        assert!(!verify_password("Incorrecta123", &hash));
    }

    #[test]
    fn generates_distinct_tokens_with_matching_sha256_hash() {
        let (tok1, h1) = generate_session_token();
        let (tok2, h2) = generate_session_token();
        assert_eq!(tok1.len(), 64);
        assert_ne!(tok1, tok2);
        assert_eq!(hash_token(&tok1), h1);
        assert_ne!(h1, h2);
    }

    #[test]
    fn enforces_strict_hierarchy_and_base_isolation_sql() {
        let bid = Uuid::new_v4();
        let restricted = sample_auth_user(80, false, vec![bid]);
        assert!(!restricted.can_admin_rank(100));
        assert!(!restricted.can_admin_rank(80));
        assert!(restricted.can_admin_rank(50));
        assert!(restricted.can_access_base(Some(bid)));
        assert!(!restricted.can_access_base(Some(Uuid::new_v4())));
        assert!(!restricted.can_access_base(None));
        assert_eq!(
            restricted.sql_base_scope_clause("wo.base_id"),
            format!("AND wo.base_id IN ('{}'::uuid)", bid)
        );

        let empty_restricted = sample_auth_user(30, false, vec![]);
        assert_eq!(empty_restricted.sql_base_scope_clause("wo.base_id"), "AND FALSE");

        let gerente = sample_auth_user(100, true, vec![]);
        assert!(gerente.can_admin_rank(100));
        assert!(gerente.can_admin_rank(30));
        assert!(gerente.can_access_base(None));
        assert_eq!(gerente.sql_base_scope_clause("wo.base_id"), "");
    }

    #[test]
    fn enforces_modular_permissions_and_system_isolation_sql() {
        let oficial = sample_auth_user(30, false, vec![]);
        assert!(!oficial.has_perm("can_view_dashboard"));
        assert!(!oficial.has_perm("can_edit_coverage_map"));
        assert!(!oficial.has_perm("can_move_out_of_ense"));
        assert!(!oficial.has_perm("can_view_catalogs_masters"));
        assert!(!oficial.has_perm("can_view_governance"));
        assert!(oficial.has_perm("can_view_coverage_map"));
        assert!(oficial.has_perm("can_view_import"));
        assert!(oficial.has_perm("can_view_technicians_monitor"));
        assert!(!oficial.has_perm("can_view_field_visibility"));
        assert!(!oficial.has_perm("can_export_field_visibility"));
        assert!(!oficial.has_perm("can_export_dashboard_excel"));

        let supervisor = sample_auth_user(50, false, vec![]);
        assert!(supervisor.has_perm("can_view_dashboard"));
        assert!(supervisor.has_perm("can_export_dashboard_excel"));
        assert!(supervisor.has_perm("can_view_dashboard_general"));
        assert!(supervisor.has_perm("can_view_dashboard_warranties"));
        assert!(supervisor.has_perm("can_edit_coverage_map"));
        assert!(supervisor.has_perm("can_move_out_of_ense"));
        assert!(supervisor.has_perm("can_view_field_visibility"));
        assert!(supervisor.has_perm("can_export_field_visibility"));
        assert!(!supervisor.has_perm("can_delete_orders"));

        let dash_off_export_on = normalized_permissions(
            50,
            &serde_json::json!({
                "can_view_dashboard": false,
                "can_export_dashboard_excel": true,
                "can_view_field_visibility": true,
                "can_export_field_visibility": false
            }),
        );
        assert_eq!(dash_off_export_on["can_export_dashboard_excel"], false);
        assert_eq!(dash_off_export_on["can_view_field_visibility"], true);
        assert_eq!(dash_off_export_on["can_export_field_visibility"], false);

        let vis_off_export_on = normalized_permissions(
            30,
            &serde_json::json!({
                "can_view_field_visibility": false,
                "can_export_field_visibility": true
            }),
        );
        assert_eq!(vis_off_export_on["can_export_field_visibility"], false);
        assert!(!supervisor.has_perm("can_view_catalogs_masters"));
        assert!(!supervisor.has_perm("can_view_catalog_mct_statuses"));
        assert!(!supervisor.has_perm("can_manage_catalog_technicians"));
        assert!(!supervisor.has_perm("can_manage_catalog_mct_statuses"));
        assert!(!supervisor.has_perm("can_view_governance"));

        // Solo vista en Situaciones MCT: habilita vista del módulo y esa pestaña, bloquea creación/gestión
        let sup_mct_readonly = AuthenticatedUser {
            permissions: normalized_permissions(
                50,
                &serde_json::json!({
                    "can_view_catalog_mct_statuses": true,
                    "can_manage_catalog_mct_statuses": false
                }),
            ),
            ..supervisor.clone()
        };
        assert!(sup_mct_readonly.has_perm("can_view_catalogs_masters"));
        assert!(sup_mct_readonly.has_perm("can_view_catalog_mct_statuses"));
        assert!(!sup_mct_readonly.has_perm("can_manage_catalog_mct_statuses"));
        assert!(!sup_mct_readonly.has_perm("can_view_catalog_technicians"));
        assert!(!sup_mct_readonly.has_perm("can_manage_catalog_technicians"));

        // Invariante: intentar activar can_manage sin can_view en esa pestaña queda bloqueado
        let invalid_manage_without_view = normalized_permissions(
            80,
            &serde_json::json!({
                "can_view_catalogs_masters": true,
                "can_view_catalog_mct_statuses": false,
                "can_manage_catalog_mct_statuses": true
            }),
        );
        assert_eq!(invalid_manage_without_view["can_view_catalog_mct_statuses"], false);
        assert_eq!(invalid_manage_without_view["can_manage_catalog_mct_statuses"], false);

        // Si un rol posee Solo vista, validate_role_grantable permite delegar Solo vista pero bloquea Ver y crear
        let mut jefe_view_only_mct = sample_auth_user(80, false, vec![]);
        jefe_view_only_mct.can_manage_roles = true;
        jefe_view_only_mct.permissions = normalized_permissions(
            80,
            &serde_json::json!({
                "can_view_catalog_mct_statuses": true,
                "can_manage_catalog_mct_statuses": false
            }),
        );
        assert!(jefe_view_only_mct
            .validate_role_grantable(
                "Supervisor Vista MCT",
                50,
                false,
                false,
                false,
                false,
                &serde_json::json!({
                    "can_view_catalogs_masters": true,
                    "can_view_catalog_technicians": false,
                    "can_manage_catalog_technicians": false,
                    "can_view_catalog_companies": false,
                    "can_manage_catalog_companies": false,
                    "can_view_catalog_order_types": false,
                    "can_manage_catalog_order_types": false,
                    "can_view_catalog_mct_statuses": true,
                    "can_manage_catalog_mct_statuses": false
                })
            )
            .is_ok());
        assert!(jefe_view_only_mct
            .validate_role_grantable(
                "Supervisor Crear MCT",
                50,
                false,
                false,
                false,
                false,
                &serde_json::json!({
                    "can_view_catalogs_masters": true,
                    "can_view_catalog_mct_statuses": true,
                    "can_manage_catalog_mct_statuses": true
                })
            )
            .is_err());

        let jefe = sample_auth_user(80, false, vec![]);
        assert!(jefe.has_perm("can_view_catalogs_masters"));
        assert!(jefe.has_perm("can_view_catalog_technicians"));
        assert!(jefe.has_perm("can_manage_catalog_technicians"));
        assert!(!jefe.has_perm("can_export_catalog_technicians"));
        assert!(jefe.has_perm("can_view_catalog_mct_statuses"));
        assert!(jefe.has_perm("can_manage_catalog_mct_statuses"));
        assert!(!jefe.has_perm("can_view_governance"));
        assert!(!jefe.has_perm("can_manage_governance"));
        assert!(!jefe.has_perm("can_delete_orders"));

        let jefe_no_export_delegator = AuthenticatedUser {
            can_manage_roles: true,
            ..jefe.clone()
        };
        assert!(jefe_no_export_delegator
            .validate_role_grantable(
                "Supervisor Export Excel Tecnicos",
                50,
                false,
                false,
                false,
                false,
                &serde_json::json!({
                    "can_view_catalogs_masters": true,
                    "can_view_catalog_technicians": true,
                    "can_export_catalog_technicians": true
                })
            )
            .is_err());

        let gerente = sample_auth_user(100, true, vec![]);
        assert!(gerente.has_perm("can_view_governance"));
        assert!(gerente.has_perm("can_manage_governance"));
        assert!(gerente.has_perm("can_export_catalog_technicians"));
        assert!(require_governance_admin(&gerente, "req").is_ok());

        // Gerencia puede otorgar exportacion de tecnicos a niveles inferiores con acceso al catalogo
        let sup_con_export = AuthenticatedUser {
            permissions: normalized_permissions(
                50,
                &serde_json::json!({
                    "can_view_catalog_technicians": true,
                    "can_manage_catalog_technicians": false,
                    "can_export_catalog_technicians": true
                }),
            ),
            ..supervisor.clone()
        };
        assert!(sup_con_export.has_perm("can_view_catalog_technicians"));
        assert!(!sup_con_export.has_perm("can_manage_catalog_technicians"));
        assert!(sup_con_export.has_perm("can_export_catalog_technicians"));

        let gerente = sample_auth_user(100, true, vec![]);
        assert!(gerente.has_perm("can_view_governance"));
        assert!(gerente.has_perm("can_delete_orders"));
        assert!(gerente.has_perm("can_view_checklists"));
        assert!(gerente.has_perm("can_apply_checklists"));
        assert!(gerente.has_perm("can_manage_checklist_templates"));
        assert!(gerente.has_perm("can_approve_checklist_reopen"));
        assert!(gerente.has_perm("can_export_checklists"));

        // Permisos granulares del módulo de Checklists
        assert!(!oficial.has_perm("can_view_checklists"));
        assert!(!oficial.has_perm("can_apply_checklists"));
        assert!(supervisor.has_perm("can_view_checklists"));
        assert!(supervisor.has_perm("can_apply_checklists"));
        assert!(supervisor.has_perm("can_export_checklists"));
        assert!(!supervisor.has_perm("can_manage_checklist_templates"));
        assert!(!supervisor.has_perm("can_approve_checklist_reopen"));
        assert!(jefe.has_perm("can_manage_checklist_templates"));
        assert!(jefe.has_perm("can_approve_checklist_reopen"));

        // Invariante: si can_view_checklists está apagado, ningún permiso hijo puede quedar activo
        let checklists_off_child_on = normalized_permissions(
            80,
            &serde_json::json!({
                "can_view_checklists": false,
                "can_apply_checklists": true,
                "can_manage_checklist_templates": true,
                "can_export_checklists": true
            }),
        );
        assert_eq!(checklists_off_child_on["can_view_checklists"], false);
        assert_eq!(checklists_off_child_on["can_apply_checklists"], false);
        assert_eq!(checklists_off_child_on["can_manage_checklist_templates"], false);
        assert_eq!(checklists_off_child_on["can_export_checklists"], false);

        // Si un rol bajo recibe permiso explícito de aplicar checklists sin apagar vista, habilita la vista
        let oficial_apply_custom = normalized_permissions(
            30,
            &serde_json::json!({
                "can_apply_checklists": true
            }),
        );
        assert_eq!(oficial_apply_custom["can_view_checklists"], true);
        assert_eq!(oficial_apply_custom["can_apply_checklists"], true);
        assert_eq!(oficial_apply_custom["can_manage_checklist_templates"], false);
        assert_eq!(oficial_apply_custom["can_export_checklists"], false);

        // Delegación controlada: un supervisor no puede otorgar can_manage_checklist_templates si él no lo tiene
        let mut sup_delegator = sample_auth_user(50, false, vec![]);
        sup_delegator.can_manage_roles = true;
        sup_delegator.permissions = normalized_permissions(
            50,
            &serde_json::json!({
                "can_view_checklists": true,
                "can_apply_checklists": true,
                "can_manage_checklist_templates": false,
                "can_export_checklists": true
            }),
        );
        assert!(sup_delegator
            .validate_role_grantable(
                "Inspector Campo",
                30,
                false,
                false,
                false,
                false,
                &serde_json::json!({
                    "can_view_checklists": true,
                    "can_apply_checklists": true,
                    "can_manage_checklist_templates": false,
                    "can_export_checklists": false
                })
            )
            .is_ok());
        assert!(sup_delegator
            .validate_role_grantable(
                "Inspector con Plantillas",
                30,
                false,
                false,
                false,
                false,
                &serde_json::json!({
                    "can_view_checklists": true,
                    "can_manage_checklist_templates": true
                })
            )
            .is_err());

        let mut scoped_sys = sample_auth_user(30, true, vec![]);
        scoped_sys.all_systems = false;
        scoped_sys.allowed_system_codes = vec!["JIREH_SPS".to_string()];
        assert!(scoped_sys.can_access_system_code(Some("jireh_sps")));
        assert!(scoped_sys.can_access_system_code(None));
        assert!(!scoped_sys.can_access_system_code(Some("MULTICABLES")));
        assert_eq!(
            scoped_sys.sql_system_scope_clause("wo.source_system"),
            "AND UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS'))) IN ('JIREH_SPS')"
        );

        scoped_sys.allowed_system_codes.clear();
        assert_eq!(scoped_sys.sql_system_scope_clause("wo.source_system"), "AND FALSE");
    }

    #[test]
    fn enforces_uppercase_alpha_only_usernames() {
        assert_eq!(validate_username("  jtrejo ").unwrap(), "JTREJO");
        assert_eq!(validate_username("GBARAHONA").unwrap(), "GBARAHONA");

        assert!(validate_username("ab").is_err());
        assert!(validate_username(&"A".repeat(61)).is_err());
        assert!(validate_username("USER123").is_err());
        assert!(validate_username("J.TREJO").is_err());
        assert!(validate_username("J_TREJO").is_err());
        assert!(validate_username("J-TREJO").is_err());
        assert!(validate_username("J TREJO").is_err());
        assert!(validate_username("J@TREJO").is_err());
        assert!(validate_username("MARÍA").is_err());
        assert!(validate_username("PEÑA").is_err());
    }

    #[test]
    fn normalizes_per_user_tab_orders_safely() {
        let custom = vec![
            "pendientes".to_string(),
            "invalida".to_string(),
            "pendientes".to_string(),
            "todas".to_string(),
        ];
        assert_eq!(
            normalize_tab_order(Some(&custom), DEFAULT_ORDERS_TAB_ORDER),
            vec![
                "pendientes",
                "todas",
                "programadas",
                "finalizadas",
                "anuladas",
                "fuera_ense",
            ]
        );
        assert_eq!(
            normalize_tab_order(None, DEFAULT_DASHBOARD_TAB_ORDER),
            vec![
                "general",
                "order_types",
                "zones",
                "technicians",
                "recurrence",
                "warranties",
            ]
        );
    }

    #[test]
    fn enforces_centralized_role_grant_and_scope_coverage() {
        let b1 = Uuid::new_v4();
        let b2 = Uuid::new_v4();
        let s1 = Uuid::new_v4();
        let s2 = Uuid::new_v4();

        let mut jefe = sample_auth_user(80, false, vec![b1]);
        jefe.can_manage_users = true;
        jefe.can_assign_bases = true;
        jefe.all_systems = false;
        jefe.allowed_system_ids = vec![s1];
        jefe.permissions = normalized_permissions(80, &serde_json::json!({ "can_view_dashboard": false }));

        assert!(jefe.covers_base_scope(false, &[b1]));
        assert!(!jefe.covers_base_scope(true, &[]));
        assert!(!jefe.covers_base_scope(false, &[b1, b2]));
        assert!(jefe.covers_system_scope(false, &[s1]));
        assert!(!jefe.covers_system_scope(true, &[]));
        assert!(!jefe.covers_system_scope(false, &[s1, s2]));

        // Rango igual o superior rechazado
        assert!(jefe
            .validate_role_grantable("Jefe Igual", 80, false, false, false, false, &serde_json::json!({}))
            .is_err());
        // Permiso modular que el emisor no tiene (can_view_dashboard) rechazado
        assert!(jefe
            .validate_role_grantable(
                "Supervisor Dash",
                50,
                false,
                false,
                false,
                false,
                &serde_json::json!({ "can_view_dashboard": true })
            )
            .is_err());
        // Permiso dentro de las capacidades y rango inferior aceptado
        assert!(jefe
            .validate_role_grantable(
                "Oficial",
                30,
                false,
                false,
                false,
                false,
                &serde_json::json!({ "can_view_dashboard": false, "can_view_import": true })
            )
            .is_ok());

        let gerente = sample_auth_user(100, true, vec![]);
        assert!(gerente.is_super_admin());
        assert!(gerente.covers_base_scope(true, &[]));
        assert!(gerente.covers_system_scope(true, &[]));
    }

    #[test]
    fn validates_cookie_parsing_csrf_derivation_and_origin_policy() {
        let mut hm = HeaderMap::new();
        hm.append(
            header::COOKIE,
            HeaderValue::from_static("other=1; jantrar_session=tok123; jantrar_csrf=csrf456"),
        );
        assert_eq!(extract_cookie_value(&hm, SESSION_COOKIE_NAME), Some("tok123"));
        assert_eq!(extract_cookie_value(&hm, CSRF_COOKIE_NAME), Some("csrf456"));
        assert_eq!(extract_cookie_value(&hm, "missing"), None);

        let csrf_a = derive_csrf_token("tok_a");
        let csrf_b = derive_csrf_token("tok_b");
        assert_eq!(csrf_a.len(), 64);
        assert_ne!(csrf_a, csrf_b);
        assert!(constant_time_eq(csrf_a.as_bytes(), csrf_a.as_bytes()));
        assert!(!constant_time_eq(csrf_a.as_bytes(), csrf_b.as_bytes()));

        let mut cfg = Config::from_env();
        cfg.cors_allowed_origins = vec!["http://localhost:5173".to_string()];
        cfg.cookie_secure = false;

        let mut good_hdrs = HeaderMap::new();
        good_hdrs.insert(header::ORIGIN, HeaderValue::from_static("http://localhost:5173"));
        good_hdrs.insert(header::HeaderName::from_static("sec-fetch-site"), HeaderValue::from_static("same-origin"));
        assert!(validate_csrf_origin_headers(&cfg, None, &good_hdrs).is_ok());

        let mut bad_origin = HeaderMap::new();
        bad_origin.insert(header::ORIGIN, HeaderValue::from_static("https://evil.example"));
        assert!(validate_csrf_origin_headers(&cfg, None, &bad_origin).is_err());

        let mut null_origin = HeaderMap::new();
        null_origin.insert(header::ORIGIN, HeaderValue::from_static("null"));
        assert!(validate_csrf_origin_headers(&cfg, None, &null_origin).is_err());

        let mut cross_sfs = HeaderMap::new();
        cross_sfs.insert(header::HeaderName::from_static("sec-fetch-site"), HeaderValue::from_static("cross-site"));
        assert!(validate_csrf_origin_headers(&cfg, None, &cross_sfs).is_err());

        // Proxy confiable HTTPS: respeta x-forwarded-proto solo si trust_proxy_headers=true y peer está permitido
        let mut proxy_cfg = Config::from_env();
        proxy_cfg.cookie_secure = false;
        proxy_cfg.trust_proxy_headers = true;
        proxy_cfg.trusted_proxy_ips = vec![IpAddr::V4(Ipv4Addr::new(10, 0, 1, 5))];
        let mut fwd_hdrs = HeaderMap::new();
        fwd_hdrs.insert(header::HOST, HeaderValue::from_static("ordexa.jantrar.example"));
        fwd_hdrs.insert(header::HeaderName::from_static("x-forwarded-proto"), HeaderValue::from_static("https"));
        fwd_hdrs.insert(header::ORIGIN, HeaderValue::from_static("https://ordexa.jantrar.example"));
        assert!(validate_csrf_origin_headers(&proxy_cfg, None, &fwd_hdrs).is_err());
        assert!(validate_csrf_origin_headers(&proxy_cfg, Some(IpAddr::V4(Ipv4Addr::new(10, 0, 1, 99))), &fwd_hdrs).is_err());
        assert!(validate_csrf_origin_headers(&proxy_cfg, Some(IpAddr::V4(Ipv4Addr::new(10, 0, 1, 5))), &fwd_hdrs).is_ok());
        assert!(!effective_cookie_secure(&proxy_cfg, Some(IpAddr::V4(Ipv4Addr::new(10, 0, 1, 99))), &fwd_hdrs));
        assert!(effective_cookie_secure(&proxy_cfg, Some(IpAddr::V4(Ipv4Addr::new(10, 0, 1, 5))), &fwd_hdrs));

        let mut session_cookie_headers = HeaderMap::new();
        append_session_cookies(&mut session_cookie_headers, "rawtok", true, false);
        let session_cookies: Vec<String> = session_cookie_headers
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|v| v.to_str().unwrap().to_string())
            .collect();
        assert_eq!(session_cookies.len(), 2);
        assert!(session_cookies[0].contains("jantrar_session=rawtok"));
        assert!(session_cookies[0].contains("HttpOnly"));
        assert!(session_cookies[0].contains("SameSite=Lax"));
        assert!(session_cookies[0].contains("; Secure"));
        assert!(!session_cookies[0].contains("Max-Age="));
        assert!(session_cookies[1].contains("jantrar_csrf="));
        assert!(!session_cookies[1].contains("HttpOnly"));
        assert!(!session_cookies[1].contains("Max-Age="));

        let mut remembered_headers = HeaderMap::new();
        append_session_cookies(&mut remembered_headers, "rawtok", true, true);
        let remembered_cookies: Vec<String> = remembered_headers
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|v| v.to_str().unwrap().to_string())
            .collect();
        assert_eq!(remembered_cookies.len(), 2);
        assert!(remembered_cookies[0].contains("Max-Age=43200"));
        assert!(remembered_cookies[1].contains("Max-Age=43200"));
    }

    #[test]
    fn enforces_three_mode_orders_permissions_and_delegation() {
        // Perfil heredado sin llaves explícitas mantiene acceso por compatibilidad
        let legacy_oficial = sample_auth_user(30, false, vec![]);
        assert!(legacy_oficial.has_perm("can_view_orders"));
        assert!(legacy_oficial.has_perm("can_manage_orders"));

        // Sin acceso: can_view_orders = false bloquea también can_manage_orders aunque intenten forzarlo
        let blocked_orders = normalized_permissions(
            30,
            &serde_json::json!({
                "can_view_orders": false,
                "can_manage_orders": true
            }),
        );
        assert_eq!(blocked_orders["can_view_orders"], false);
        assert_eq!(blocked_orders["can_manage_orders"], false);

        // Solo vista: puede entrar a Control de Órdenes sin editar ni gestionar
        let mut readonly_user = sample_auth_user(30, false, vec![]);
        readonly_user.permissions = normalized_permissions(
            30,
            &serde_json::json!({
                "can_view_orders": true,
                "can_manage_orders": false
            }),
        );
        assert!(readonly_user.has_perm("can_view_orders"));
        assert!(!readonly_user.has_perm("can_manage_orders"));

        // Un sub-administrador con Solo vista en Órdenes no puede delegar Ver y gestionar
        let mut jefe_orders_ro = sample_auth_user(80, false, vec![]);
        jefe_orders_ro.can_manage_roles = true;
        jefe_orders_ro.permissions = normalized_permissions(
            80,
            &serde_json::json!({
                "can_view_orders": true,
                "can_manage_orders": false
            }),
        );
        assert!(jefe_orders_ro
            .validate_role_grantable(
                "Consulta OTs",
                30,
                false,
                false,
                false,
                false,
                &serde_json::json!({
                    "can_view_orders": true,
                    "can_manage_orders": false
                }),
            )
            .is_ok());
        assert!(jefe_orders_ro
            .validate_role_grantable(
                "Escalación Órdenes",
                30,
                false,
                false,
                false,
                false,
                &serde_json::json!({
                    "can_view_orders": true,
                    "can_manage_orders": true
                }),
            )
            .is_err());

        // Diferenciación entre consulta de garantías y gestión de garantías
        let mut warranty_ro_user = sample_auth_user(80, false, vec![]);
        warranty_ro_user.can_manage_roles = true;
        warranty_ro_user.permissions = normalized_permissions(
            80,
            &serde_json::json!({
                "can_view_dashboard": true,
                "can_view_dashboard_warranties": true,
                "can_manage_dashboard_warranties": false,
                "can_view_orders": true,
                "can_manage_orders": true
            }),
        );
        assert!(warranty_ro_user.has_perm("can_view_dashboard_warranties"));
        assert!(!warranty_ro_user.has_perm("can_manage_dashboard_warranties"));
        assert!(warranty_ro_user
            .validate_role_grantable(
                "Escalación Garantías",
                50,
                false,
                false,
                false,
                false,
                &serde_json::json!({
                    "can_view_dashboard": true,
                    "can_view_dashboard_warranties": true,
                    "can_manage_dashboard_warranties": true
                }),
            )
            .is_err());
    }
}

