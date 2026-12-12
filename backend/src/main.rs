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
    http::{header, HeaderValue, Method, Request},
    middleware::{self, Next},
    response::Response,
};
use config::Config;
use std::net::SocketAddr;
use std::sync::Arc;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::trace::TraceLayer;
use tracing::{error, info, warn};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

pub(crate) async fn security_headers_middleware(
    request: Request<Body>,
    next: Next,
) -> Response {
    let is_https_proxied = request
        .headers()
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.trim().eq_ignore_ascii_case("https"))
        .unwrap_or(false);

    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::X_FRAME_OPTIONS,
        HeaderValue::from_static("DENY"),
    );
    headers.insert(
        header::HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'; base-uri 'none'"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store"),
    );
    if is_https_proxied {
        headers.insert(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        );
    }
    response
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

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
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

    let cors = build_cors_layer(&config.cors_allowed_origins);
    let addr: SocketAddr = format!("{}:{}", config.server_host, config.server_port).parse()?;

    let app = routes::create_router_with_config(pool, config)
        .layer(middleware::from_fn(errors::sanitize_error_responses_middleware))
        .layer(middleware::from_fn(security_headers_middleware))
        .layer(cors)
        .layer(TraceLayer::new_for_http());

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
}
