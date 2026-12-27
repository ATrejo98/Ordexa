mod audit;
mod auth;
mod config;
mod db;
mod errors;
mod models;
mod routes;
mod services;

#[cfg(test)]
mod security_tests;

use axum::{
    body::Body,
    http::{header, HeaderMap, HeaderValue, Method, Request, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    Router,
};
use config::Config;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;
use tracing::{error, info, warn};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

const SPA_CONTENT_SECURITY_POLICY: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https://tile.openstreetmap.org https://*.tile.openstreetmap.org https://server.arcgisonline.com; font-src 'self' data:; connect-src 'self'; manifest-src 'self'; worker-src 'self'; object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'";

fn request_is_https_proxied(request: &Request<Body>) -> bool {
    let Some(cfg) = request.extensions().get::<Config>() else {
        return false;
    };
    let peer_ip = request
        .extensions()
        .get::<axum::extract::ConnectInfo<SocketAddr>>()
        .map(|ci| ci.0.ip());
    auth::request_has_trusted_https_proto(request.headers(), peer_ip, cfg)
}

fn apply_common_security_headers(
    headers: &mut HeaderMap,
    is_https_proxied: bool,
    referrer_policy: &'static str,
) {
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static(referrer_policy),
    );
    headers.insert(
        header::HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );
    if is_https_proxied {
        headers.insert(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        );
    }
}

fn is_public_cacheable_branding_path(path: &str) -> bool {
    path == "/api/branding/manifest.webmanifest"
        || path == "/manifest.webmanifest"
        || path.starts_with("/api/branding/icon/")
}

fn apply_api_security_headers(
    headers: &mut HeaderMap,
    is_https_proxied: bool,
    preserve_public_branding_cache: bool,
) {
    apply_common_security_headers(headers, is_https_proxied, "no-referrer");
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'; base-uri 'none'"),
    );
    if !(preserve_public_branding_cache && headers.contains_key(header::CACHE_CONTROL)) {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
}

pub(crate) async fn security_headers_middleware(
    request: Request<Body>,
    next: Next,
) -> Response {
    let is_https_proxied = request_is_https_proxied(&request);
    let preserve_public_branding_cache = is_public_cacheable_branding_path(request.uri().path());
    let mut response = next.run(request).await;
    apply_api_security_headers(
        response.headers_mut(),
        is_https_proxied,
        preserve_public_branding_cache,
    );
    response
}

async fn spa_fallback_guard_and_headers_middleware(
    request: Request<Body>,
    next: Next,
) -> Response {
    let path = request.uri().path().to_string();
    let is_https_proxied = request_is_https_proxied(&request);

    if path == "/api" || path.starts_with("/api/") {
        let mut resp = (
            StatusCode::NOT_FOUND,
            axum::Json(serde_json::json!({ "error": "Endpoint no encontrado" })),
        )
            .into_response();
        apply_api_security_headers(resp.headers_mut(), is_https_proxied, false);
        return resp;
    }

    let mut response = next.run(request).await;
    let is_ok = response.status().is_success();
    let is_html = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|ct| ct.to_ascii_lowercase().starts_with("text/html"))
        .unwrap_or(false);
    let is_hashed_asset = is_ok && !is_html && path.starts_with("/assets/");

    let headers = response.headers_mut();
    // La SPA necesita enviar al menos el origen a servidores externos de mapas (OSM tile policy).
    apply_common_security_headers(headers, is_https_proxied, "strict-origin-when-cross-origin");
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(SPA_CONTENT_SECURITY_POLICY),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(if is_hashed_asset {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        }),
    );
    response
}

pub(crate) fn build_app_router(
    pool: Option<Arc<sqlx::PgPool>>,
    config: Config,
) -> Result<Router, Box<dyn std::error::Error>> {
    let cors = build_cors_layer(&config.cors_allowed_origins);
    let frontend_dist_dir = config.frontend_dist_dir.clone();
    let proxy_config = config.clone();

    let api_router = routes::create_router_with_config(pool, config)
        .layer(middleware::from_fn(errors::sanitize_error_responses_middleware))
        .layer(middleware::from_fn(security_headers_middleware));

    let app = if let Some(dist_dir) = frontend_dist_dir {
        let dist_path = PathBuf::from(&dist_dir);
        let index_path = dist_path.join("index.html");
        if !index_path.is_file() {
            return Err(format!(
                "FRONTEND_DIST_DIR inválido '{}': no existe index.html",
                dist_dir
            )
            .into());
        }

        info!("Sirviendo frontend estático desde '{}'", dist_dir);
        let assets_path = dist_path.join("assets");
        let static_service = ServeDir::new(&dist_path).fallback(ServeFile::new(&index_path));
        let mut spa_router = Router::new();
        if assets_path.is_dir() {
            spa_router = spa_router.nest_service("/assets", ServeDir::new(&assets_path));
        }
        let spa_router = spa_router
            .fallback_service(static_service)
            .layer(middleware::from_fn(spa_fallback_guard_and_headers_middleware));
        api_router.fallback_service(spa_router)
    } else {
        api_router
    };

    Ok(app
        .layer(cors)
        .layer(axum::Extension(proxy_config))
        .layer(TraceLayer::new_for_http()))
}

pub(crate) fn build_cors_layer(origins: &[String]) -> CorsLayer {
    let mut parsed_origins: Vec<HeaderValue> = Vec::with_capacity(origins.len());
    for origin in origins {
        if origin == "*" {
            warn!("CORS_ALLOWED_ORIGINS='*' ignorado por seguridad; especifica orígenes explícitos.");
            continue;
        }
        match HeaderValue::from_str(origin) {
            Ok(hv) => parsed_origins.push(hv),
            Err(e) => warn!("Origen CORS inválido '{}': {}", origin, e),
        }
    }

    CorsLayer::new()
        .allow_origin(AllowOrigin::list(parsed_origins))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            header::ACCEPT,
            header::HeaderName::from_static("x-csrf-token"),
            header::HeaderName::from_static("x-ordexa-background"),
        ])
        .allow_credentials(true)
}

pub(crate) async fn init_db_pool_from_config(
    config: &Config,
) -> Result<Option<Arc<sqlx::PgPool>>, Box<dyn std::error::Error>> {
    if let Some(ref db_url) = config.database_url {
        if config.run_migrations_on_startup
            && let Some(mig_url) = config.migration_database_url.as_deref()
        {
            let mig_pool = db::create_pool_with_config(mig_url, config).await.map_err(|e| {
                error!("No se pudo conectar a PostgreSQL con MIGRATION_DATABASE_URL: {}", e);
                e
            })?;
            let mig_res = db::run_migrations(&mig_pool).await;
            mig_pool.close().await;
            mig_res.map_err(|e| {
                error!("Error al ejecutar migraciones con MIGRATION_DATABASE_URL: {}", e);
                e
            })?;
        }

        let p = db::create_pool_with_config(db_url, config).await.map_err(|e| {
            error!("No se pudo conectar a PostgreSQL: {}", e);
            e
        })?;
        if config.run_migrations_on_startup && config.migration_database_url.is_none() {
            db::run_migrations(&p).await.map_err(|e| {
                error!("Error al ejecutar migraciones de base de datos: {}", e);
                e
            })?;
        } else if !config.run_migrations_on_startup {
            db::verify_migrations_applied(&p).await.map_err(|e| {
                error!("Verificación de esquema fallida en arranque: {}", e);
                std::io::Error::other(e)
            })?;
            info!("Migraciones automáticas omitidas en arranque operativo (RUN_MIGRATIONS_ON_STARTUP=false).");
        }
        let arc_pool = Arc::new(p);
        let cleanup_pool = Arc::clone(&arc_pool);
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(900));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                match sqlx::query(
                    "DELETE FROM user_sessions WHERE id IN (SELECT id FROM user_sessions WHERE expires_at <= CURRENT_TIMESTAMP LIMIT 2000)",
                )
                .execute(cleanup_pool.as_ref())
                .await
                {
                    Ok(res) => {
                        if res.rows_affected() > 0 {
                            info!(purged_sessions = res.rows_affected(), "Limpieza periódica de sesiones expiradas completada");
                        }
                    }
                    Err(e) => {
                        warn!(error = %e, "Error en limpieza periódica de sesiones expiradas");
                    }
                }
            }
        });
        Ok(Some(arc_pool))
    } else {
        warn!("Variable DATABASE_URL no encontrada en el entorno.");
        warn!("Crea un archivo .env en la raíz del proyecto basándote en .env.example para conectar a PostgreSQL.");
        Ok(None)
    }
}

pub(crate) async fn run_healthcheck_probe(url: &str) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(4))
        .no_proxy()
        .build()
        .map_err(|e| format!("reqwest client error: {}", e))?;

    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("request error: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("status {}", resp.status()));
    }

    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("invalid healthcheck json: {}", e))?;

    let is_ready = body.get("ready").and_then(|v| v.as_bool()) == Some(true)
        && body.get("status").and_then(|v| v.as_str()) == Some("ready");
    if !is_ready {
        return Err("healthcheck payload missing status=ready and ready=true".to_string());
    }

    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().any(|a| a == "--healthcheck") {
        let port = std::env::var("SERVER_PORT")
            .ok()
            .and_then(|s| s.trim().parse::<u16>().ok())
            .unwrap_or(8080);
        let url = format!("http://127.0.0.1:{}/api/health/ready", port);
        return match run_healthcheck_probe(&url).await {
            Ok(()) => Ok(()),
            Err(err) => {
                eprintln!("healthcheck failed: {}", err);
                std::process::exit(1);
            }
        };
    }

    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "backend=info,tower_http=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    info!("Iniciando JANTRAR Backend Service...");

    let config = Config::from_env();
    if std::env::args().any(|a| a == "--migrate-only") {
        let mig_url = config
            .migration_database_url
            .as_deref()
            .or(config.database_url.as_deref())
            .ok_or("Se requiere MIGRATION_DATABASE_URL o DATABASE_URL para ejecutar --migrate-only")?;
        info!("Ejecutando modo --migrate-only...");
        let mig_pool = db::create_pool_with_config(mig_url, &config).await?;
        let res = db::run_migrations(&mig_pool).await;
        mig_pool.close().await;
        res?;
        info!("Migraciones aplicadas exitosamente en modo --migrate-only.");
        return Ok(());
    }

    let pool = init_db_pool_from_config(&config).await?;

    let addr: SocketAddr = format!("{}:{}", config.server_host, config.server_port).parse()?;
    let app = build_app_router(pool, config)?;

    info!("Servidor escuchando en http://{}", addr);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn init_db_pool_fails_fast_when_configured_db_is_unreachable() {
        let mut cfg = Config::from_env();
        cfg.database_url = None;
        let none_res = init_db_pool_from_config(&cfg).await;
        assert!(matches!(none_res, Ok(None)));

        cfg.database_url = Some("postgres://invalid:invalid@127.0.0.1:1/nonexistent".to_string());
        cfg.run_migrations_on_startup = false;
        let err_res = init_db_pool_from_config(&cfg).await;
        assert!(err_res.is_err(), "configured unreachable DB must fail fast at startup");

        cfg.run_migrations_on_startup = true;
        cfg.migration_database_url = Some("postgres://invalid:invalid@127.0.0.1:1/nonexistent".to_string());
        let mig_err = init_db_pool_from_config(&cfg).await;
        assert!(mig_err.is_err(), "configured unreachable migration DB must fail fast at startup");
    }

    #[tokio::test]
    async fn serves_spa_assets_and_manifest_with_isolated_security_headers() {
        let temp_dir = std::env::temp_dir().join(format!("ordexa_spa_test_{}", uuid::Uuid::new_v4()));
        let assets_dir = temp_dir.join("assets");
        std::fs::create_dir_all(&assets_dir).expect("crear directorio temporal spa");
        std::fs::write(
            temp_dir.join("index.html"),
            "<!doctype html><html><body>ORDEXA</body></html>",
        )
        .expect("escribir index.html");
        std::fs::write(assets_dir.join("app-123.js"), "console.log('ordexa');")
            .expect("escribir asset js");

        let mut cfg = Config::from_env();
        cfg.frontend_dist_dir = Some(temp_dir.to_string_lossy().to_string());
        let app = build_app_router(None, cfg).expect("construir router con FRONTEND_DIST_DIR");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind puerto efímero");
        let addr = listener.local_addr().expect("obtener addr");
        let server_handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await;
        });

        let client = reqwest::Client::new();
        let base = format!("http://{}", addr);

        // 1) API conserva CSP default-src 'none' y no-store
        let api_res = client.get(format!("{}/api/health/live", base)).send().await.unwrap();
        assert_eq!(api_res.status(), StatusCode::OK);
        assert_eq!(
            api_res.headers().get(header::CONTENT_SECURITY_POLICY).unwrap(),
            "default-src 'none'; frame-ancestors 'none'; base-uri 'none'"
        );
        assert_eq!(
            api_res.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-store"
        );
        assert_eq!(
            api_res.headers().get("referrer-policy").unwrap(),
            "no-referrer"
        );

        // 2) Rutas /api inexistentes NO deben caer al index.html de la SPA
        let api_404 = client.get(format!("{}/api/ruta-inexistente", base)).send().await.unwrap();
        assert_eq!(api_404.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            api_404.headers().get(header::CONTENT_SECURITY_POLICY).unwrap(),
            "default-src 'none'; frame-ancestors 'none'; base-uri 'none'"
        );

        // 3) Raíz y fallback SPA entregan index.html con CSP propia, sin cache permanente y Referrer-Policy compatible con OSM
        let root_res = client.get(format!("{}/", base)).send().await.unwrap();
        assert_eq!(root_res.status(), StatusCode::OK);
        assert_eq!(root_res.headers().get(header::CACHE_CONTROL).unwrap(), "no-cache");
        assert_eq!(
            root_res.headers().get("referrer-policy").unwrap(),
            "strict-origin-when-cross-origin"
        );
        assert!(
            root_res
                .headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .unwrap()
                .to_str()
                .unwrap()
                .contains("script-src 'self'")
        );
        let root_body = root_res.text().await.unwrap();
        assert!(root_body.contains("ORDEXA"));

        let spa_route = client.get(format!("{}/centro-control", base)).send().await.unwrap();
        assert_eq!(spa_route.status(), StatusCode::OK);
        assert!(spa_route.text().await.unwrap().contains("ORDEXA"));

        // 4) Assets versionados reciben cache immutable y los inexistentes devuelven 404 (no index.html)
        let asset_res = client.get(format!("{}/assets/app-123.js", base)).send().await.unwrap();
        assert_eq!(asset_res.status(), StatusCode::OK);
        assert_eq!(
            asset_res.headers().get(header::CACHE_CONTROL).unwrap(),
            "public, max-age=31536000, immutable"
        );
        let missing_asset = client.get(format!("{}/assets/no-existe.js", base)).send().await.unwrap();
        assert_eq!(missing_asset.status(), StatusCode::NOT_FOUND);
        assert_eq!(missing_asset.headers().get(header::CACHE_CONTROL).unwrap(), "no-cache");

        // 5) /manifest.webmanifest usa el handler dinámico de branding (application/manifest+json)
        let manifest_res = client.get(format!("{}/manifest.webmanifest", base)).send().await.unwrap();
        assert_eq!(manifest_res.status(), StatusCode::OK);
        assert!(
            manifest_res
                .headers()
                .get(header::CONTENT_TYPE)
                .unwrap()
                .to_str()
                .unwrap()
                .contains("application/manifest+json")
        );

        server_handle.abort();
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[tokio::test]
    async fn healthcheck_probe_validates_status_and_ok_json_payload() {
        use axum::routing::get;

        let app = axum::Router::new()
            .route(
                "/ready-ok",
                get(|| async {
                    (
                        StatusCode::OK,
                        axum::Json(serde_json::json!({ "status": "ready", "ready": true })),
                    )
                }),
            )
            .route(
                "/ready-fail",
                get(|| async {
                    (
                        StatusCode::SERVICE_UNAVAILABLE,
                        axum::Json(serde_json::json!({ "status": "not_ready", "ready": false })),
                    )
                }),
            )
            .route(
                "/ready-false-200",
                get(|| async {
                    (
                        StatusCode::OK,
                        axum::Json(serde_json::json!({ "status": "not_ready", "ready": false })),
                    )
                }),
            )
            .route(
                "/live-only",
                get(|| async {
                    (
                        StatusCode::OK,
                        axum::Json(serde_json::json!({ "status": "alive" })),
                    )
                }),
            );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        assert!(run_healthcheck_probe(&format!("http://{}/ready-ok", addr)).await.is_ok());
        assert!(run_healthcheck_probe(&format!("http://{}/ready-fail", addr)).await.is_err());
        assert!(run_healthcheck_probe(&format!("http://{}/ready-false-200", addr)).await.is_err());
        assert!(run_healthcheck_probe(&format!("http://{}/live-only", addr)).await.is_err());

        handle.abort();

        let real_unready = build_app_router(None, Config::from_env()).unwrap();
        let l2 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a2 = l2.local_addr().unwrap();
        let h2 = tokio::spawn(async move {
            let _ = axum::serve(l2, real_unready).await;
        });
        assert!(
            run_healthcheck_probe(&format!("http://{}/api/health/ready", a2))
                .await
                .is_err()
        );
        assert!(
            run_healthcheck_probe(&format!("http://{}/api/health/live", a2))
                .await
                .is_err()
        );
        h2.abort();

        let closed_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let closed_port = closed_listener.local_addr().unwrap().port();
        drop(closed_listener);
        assert!(
            run_healthcheck_probe(&format!("http://127.0.0.1:{}/ready-ok", closed_port))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn hsts_proxy_header_requires_explicit_trust_and_trusted_peer_ip() {
        let mut cfg_untrusted = Config::from_env();
        cfg_untrusted.trust_proxy_headers = false;
        cfg_untrusted.trusted_proxy_ips = vec![];
        let router_untrusted = build_app_router(None, cfg_untrusted).unwrap();
        let l1 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a1 = l1.local_addr().unwrap();
        let h1 = tokio::spawn(async move {
            let _ = axum::serve(
                l1,
                router_untrusted.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await;
        });

        let client = reqwest::Client::new();
        let r1 = client
            .get(format!("http://{}/api/health/live", a1))
            .header("x-forwarded-proto", "https")
            .send()
            .await
            .unwrap();
        assert_eq!(r1.status(), StatusCode::OK);
        assert!(r1.headers().get(header::STRICT_TRANSPORT_SECURITY).is_none());
        h1.abort();

        let mut cfg_wrong_ip = Config::from_env();
        cfg_wrong_ip.trust_proxy_headers = true;
        cfg_wrong_ip.trusted_proxy_ips =
            vec![std::net::IpAddr::V4(std::net::Ipv4Addr::new(10, 99, 99, 99))];
        let router_wrong_ip = build_app_router(None, cfg_wrong_ip).unwrap();
        let l2 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a2 = l2.local_addr().unwrap();
        let h2 = tokio::spawn(async move {
            let _ = axum::serve(
                l2,
                router_wrong_ip.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await;
        });
        let r2 = client
            .get(format!("http://{}/api/health/live", a2))
            .header("x-forwarded-proto", "https")
            .send()
            .await
            .unwrap();
        assert_eq!(r2.status(), StatusCode::OK);
        assert!(r2.headers().get(header::STRICT_TRANSPORT_SECURITY).is_none());
        h2.abort();

        let mut cfg_trusted = Config::from_env();
        cfg_trusted.trust_proxy_headers = true;
        cfg_trusted.trusted_proxy_ips = vec![std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)];
        let router_trusted = build_app_router(None, cfg_trusted).unwrap();
        let l3 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a3 = l3.local_addr().unwrap();
        let h3 = tokio::spawn(async move {
            let _ = axum::serve(
                l3,
                router_trusted.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await;
        });
        let r3 = client
            .get(format!("http://{}/api/health/live", a3))
            .header("x-forwarded-proto", "https")
            .send()
            .await
            .unwrap();
        assert_eq!(r3.status(), StatusCode::OK);
        assert!(r3.headers().get(header::STRICT_TRANSPORT_SECURITY).is_some());
        h3.abort();
    }
}
