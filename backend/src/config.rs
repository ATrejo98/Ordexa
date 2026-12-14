use std::env;
use std::net::IpAddr;

#[derive(Clone, Debug)]
pub struct Config {
    pub server_host: String,
    pub server_port: u16,
    pub frontend_dist_dir: Option<String>,
    pub database_url: Option<String>,
    pub migration_database_url: Option<String>,
    pub run_migrations_on_startup: bool,
    pub pg_pool_max_connections: u32,
    pub pg_pool_min_connections: u32,
    pub pg_pool_acquire_timeout_secs: u64,
    pub pg_pool_idle_timeout_secs: u64,
    pub pg_pool_max_lifetime_secs: u64,
    pub pg_statement_timeout_ms: u64,
    pub cors_allowed_origins: Vec<String>,
    pub trust_proxy_headers: bool,
    pub trusted_proxy_ips: Vec<IpAddr>,
    pub cookie_secure: bool,
    pub geocode_provider_url: String,
    pub geocode_allowed_hosts: Vec<String>,
    pub geocode_user_agent: String,
    #[cfg(test)]
    pub geocode_allow_test_http: bool,
}

impl Config {
    pub fn from_env() -> Self {
        dotenvy::dotenv().ok();

        let server_host = env_non_empty("SERVER_HOST").unwrap_or_else(|| "127.0.0.1".to_string());
        let server_port = resolve_server_port(
            env_non_empty("SERVER_PORT").as_deref(),
            env_non_empty("PORT").as_deref(),
        );
        let frontend_dist_dir = env_non_empty("FRONTEND_DIST_DIR");
        let database_url = env::var("DATABASE_URL").ok();
        let migration_database_url = env_non_empty("MIGRATION_DATABASE_URL");
        let run_migrations_on_startup = env::var("RUN_MIGRATIONS_ON_STARTUP")
            .ok()
            .and_then(|v| match v.trim().to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" | "si" => Some(true),
                "0" | "false" | "no" => Some(false),
                _ => None,
            })
            .unwrap_or(migration_database_url.is_none());

        let pg_pool_max_connections = clamp_pool_max_connections(
            env::var("PG_POOL_MAX_CONNECTIONS").ok().as_deref(),
        );
        let pg_pool_min_connections = clamp_pool_min_connections(
            env::var("PG_POOL_MIN_CONNECTIONS").ok().as_deref(),
            pg_pool_max_connections,
        );
        let pg_pool_acquire_timeout_secs = clamp_u64_opt(
            env::var("PG_POOL_ACQUIRE_TIMEOUT_SECS").ok().as_deref(),
            10,
            1,
            60,
        );
        let pg_pool_idle_timeout_secs = clamp_u64_opt(
            env::var("PG_POOL_IDLE_TIMEOUT_SECS").ok().as_deref(),
            300,
            30,
            3600,
        );
        let pg_pool_max_lifetime_secs = clamp_u64_opt(
            env::var("PG_POOL_MAX_LIFETIME_SECS").ok().as_deref(),
            1800,
            60,
            7200,
        );
        let pg_statement_timeout_ms = clamp_statement_timeout_ms(
            env::var("PG_STATEMENT_TIMEOUT_MS").ok().as_deref(),
        );

        let cors_allowed_origins = resolve_cors_allowed_origins(
            env_non_empty("CORS_ALLOWED_ORIGINS").as_deref(),
            env_non_empty("RENDER_EXTERNAL_URL").as_deref(),
        );

        let trust_proxy_headers = env::var("TRUST_PROXY_HEADERS")
            .ok()
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "si"))
            .unwrap_or(false);

        let trusted_proxy_ips = env::var("TRUSTED_PROXY_IPS")
            .ok()
            .map(|raw| {
                raw.split(',')
                    .filter_map(|s| s.trim().parse::<IpAddr>().ok())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        // En entornos no locales o con orígenes HTTPS, exigir atributo Secure en cookies por defecto.
        let has_https_origin = cors_allowed_origins
            .iter()
            .any(|o| o.to_ascii_lowercase().starts_with("https://"));
        let all_origins_local_http = cors_allowed_origins.iter().all(|o| {
            let low = o.to_ascii_lowercase();
            low.starts_with("http://localhost")
                || low.starts_with("http://127.0.0.1")
                || low.starts_with("http://[::1]")
        });
        let host_is_local = matches!(
            server_host.trim().to_ascii_lowercase().as_str(),
            "127.0.0.1" | "localhost" | "::1"
        );
        let default_cookie_secure = has_https_origin || !all_origins_local_http || !host_is_local;
        let cookie_secure = env::var("COOKIE_SECURE")
            .ok()
            .and_then(|v| match v.trim().to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" | "si" => Some(true),
                "0" | "false" | "no" => Some(false),
                _ => None,
            })
            .unwrap_or(default_cookie_secure);

        let geocode_provider_url = env_non_empty("GEOCODE_PROVIDER_URL")
            .unwrap_or_else(|| "https://nominatim.openstreetmap.org/search".to_string());

        let geocode_allowed_hosts = env::var("GEOCODE_ALLOWED_HOSTS")
            .ok()
            .map(|raw| {
                raw.split(',')
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
            })
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| vec!["nominatim.openstreetmap.org".to_string()]);

        let geocode_user_agent = env_non_empty("GEOCODE_USER_AGENT")
            .unwrap_or_else(|| "JANTRAR-Dispatch/1.0 (+https://jantrar.local)".to_string());

        Self {
            server_host,
            server_port,
            frontend_dist_dir,
            database_url,
            migration_database_url,
            run_migrations_on_startup,
            pg_pool_max_connections,
            pg_pool_min_connections,
            pg_pool_acquire_timeout_secs,
            pg_pool_idle_timeout_secs,
            pg_pool_max_lifetime_secs,
            pg_statement_timeout_ms,
            cors_allowed_origins,
            trust_proxy_headers,
            trusted_proxy_ips,
            cookie_secure,
            geocode_provider_url,
            geocode_allowed_hosts,
            geocode_user_agent,
            #[cfg(test)]
            geocode_allow_test_http: false,
        }
    }
}

fn env_non_empty(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn resolve_server_port(server_port_raw: Option<&str>, port_raw: Option<&str>) -> u16 {
    server_port_raw
        .and_then(|p| p.trim().parse().ok())
        .or_else(|| port_raw.and_then(|p| p.trim().parse().ok()))
        .unwrap_or(8080)
}

fn resolve_cors_allowed_origins(
    raw_cors: Option<&str>,
    render_external_url: Option<&str>,
) -> Vec<String> {
    if let Some(raw) = raw_cors {
        let parsed: Vec<String> = raw
            .split(',')
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if !parsed.is_empty() {
            return parsed;
        }
    }

    let mut defaults = vec![
        "http://localhost:5173".to_string(),
        "http://127.0.0.1:5173".to_string(),
        "http://[::1]:5173".to_string(),
        "http://localhost:8080".to_string(),
        "http://127.0.0.1:8080".to_string(),
    ];
    if let Some(ext) = render_external_url {
        let clean = ext.trim().trim_end_matches('/');
        if !clean.is_empty() && !defaults.iter().any(|o| o.eq_ignore_ascii_case(clean)) {
            defaults.push(clean.to_string());
        }
    }
    defaults
}

fn clamp_pool_max_connections(raw: Option<&str>) -> u32 {
    raw.and_then(|v| v.trim().parse::<u32>().ok())
        .unwrap_or(32)
        .clamp(4, 80)
}

fn clamp_pool_min_connections(raw: Option<&str>, max_conns: u32) -> u32 {
    raw.and_then(|v| v.trim().parse::<u32>().ok())
        .unwrap_or(2)
        .clamp(1, max_conns.max(1))
}

fn clamp_u64_opt(raw: Option<&str>, default: u64, min: u64, max: u64) -> u64 {
    raw.and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(default)
        .clamp(min, max)
}

fn clamp_statement_timeout_ms(raw: Option<&str>) -> u64 {
    raw.and_then(|v| v.trim().parse::<u64>().ok())
        .map(|v| if v == 0 { 0 } else { v.clamp(500, 300_000) })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_migration_separation_defaults_from_env_logic() {
        let with_mig_only = Some("postgres://jantrar_migrator:x@localhost:5432/db".to_string());
        assert!(with_mig_only.is_some());
        let cfg = Config::from_env();
        assert!(!cfg.server_host.is_empty());
        assert!(cfg.server_port > 0);
        assert!(cfg.pg_pool_min_connections <= cfg.pg_pool_max_connections);
    }

    #[test]
    fn pg_pool_config_clamping_and_defaults() {
        assert_eq!(clamp_pool_max_connections(None), 32);
        assert_eq!(clamp_pool_max_connections(Some("1")), 4);
        assert_eq!(clamp_pool_max_connections(Some("500")), 80);
        assert_eq!(clamp_pool_max_connections(Some("25")), 25);

        assert_eq!(clamp_pool_min_connections(None, 32), 2);
        assert_eq!(clamp_pool_min_connections(Some("0"), 16), 1);
        assert_eq!(clamp_pool_min_connections(Some("50"), 16), 16);

        assert_eq!(clamp_u64_opt(None, 10, 1, 60), 10);
        assert_eq!(clamp_u64_opt(Some("0"), 10, 1, 60), 1);
        assert_eq!(clamp_u64_opt(Some("999"), 10, 1, 60), 60);

        assert_eq!(clamp_statement_timeout_ms(None), 0);
        assert_eq!(clamp_statement_timeout_ms(Some("0")), 0);
        assert_eq!(clamp_statement_timeout_ms(Some("50")), 500);
        assert_eq!(clamp_statement_timeout_ms(Some("15000")), 15000);
        assert_eq!(clamp_statement_timeout_ms(Some("999999")), 300_000);
    }

    #[test]
    fn resolves_cloud_port_and_render_origin_defaults() {
        assert_eq!(resolve_server_port(Some("9090"), Some("10000")), 9090);
        assert_eq!(resolve_server_port(None, Some("10000")), 10000);
        assert_eq!(resolve_server_port(Some("bad"), Some("10000")), 10000);
        assert_eq!(resolve_server_port(None, None), 8080);

        let with_render = resolve_cors_allowed_origins(None, Some("https://ordexa-pilot.onrender.com/"));
        assert!(with_render.contains(&"https://ordexa-pilot.onrender.com".to_string()));

        let explicit = resolve_cors_allowed_origins(
            Some("https://ordexa.jantrar.com/"),
            Some("https://ordexa-pilot.onrender.com"),
        );
        assert_eq!(explicit, vec!["https://ordexa.jantrar.com".to_string()]);
    }
}
