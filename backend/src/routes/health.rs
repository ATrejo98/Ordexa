use axum::{
    extract::{Query, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::sync::Arc;
use std::time::Duration;
use tracing::{error, warn};

const HEALTH_CHECK_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Deserialize, Default)]
pub struct HealthQueryParams {
    pub strict: Option<String>,
}

#[derive(Serialize)]
pub struct HealthResponse {
    pub status: &'static str,
    pub ready: bool,
    pub service: &'static str,
    pub version: &'static str,
    pub database: DatabaseHealth,
}

#[derive(Serialize)]
pub struct DatabaseHealth {
    pub connected: bool,
    pub message: String,
}

#[derive(Serialize)]
pub struct LivenessResponse {
    pub status: &'static str,
    pub service: &'static str,
    pub version: &'static str,
}

#[derive(Serialize)]
pub struct ReadinessResponse {
    pub status: &'static str,
    pub ready: bool,
    pub service: &'static str,
    pub version: &'static str,
    pub checks: ReadinessChecks,
}

#[derive(Serialize)]
pub struct ReadinessChecks {
    pub database_connected: bool,
    pub pool_ready: bool,
    pub migrations_compatible: bool,
    pub message: &'static str,
}

fn is_truthy_flag(v: Option<&str>) -> bool {
    matches!(
        v.map(str::trim).map(str::to_ascii_lowercase).as_deref(),
        Some("1" | "true" | "yes" | "si")
    )
}

async fn evaluate_readiness(pool: Option<&Arc<PgPool>>) -> (bool, bool, bool, &'static str) {
    let Some(pool) = pool else {
        return (false, false, false, "Servicio no inicializado");
    };

    let check_fut = async {
        let mut conn = match pool.acquire().await {
            Ok(c) => c,
            Err(e) => {
                error!(error = %e, "Fallo adquiriendo conexión en readiness check");
                return (false, false, false, "Dependencia de base de datos o pool no disponible temporalmente");
            }
        };

        if let Err(e) = sqlx::query("SELECT 1").execute(&mut *conn).await {
            error!(error = %e, "Fallo ejecutando SELECT 1 en readiness check");
            return (false, true, false, "Base de datos no responde temporalmente");
        }
        drop(conn);

        match crate::db::verify_migrations_applied(pool.as_ref()).await {
            Ok(()) => (true, true, true, "Servicio operativo y listo para tráfico"),
            Err(reason) => {
                warn!(reason = %reason, "Readiness fallido por incompatibilidad de esquema");
                (true, true, false, "Esquema o migraciones pendientes o incompatibles")
            }
        }
    };

    match tokio::time::timeout(HEALTH_CHECK_TIMEOUT, check_fut).await {
        Ok(res) => res,
        Err(_) => {
            warn!("Readiness check excedió el límite de espera ({:?})", HEALTH_CHECK_TIMEOUT);
            (false, false, false, "Tiempo de espera agotado al verificar base de datos o pool")
        }
    }
}

/// Liveness probe: indica si el proceso HTTP y runtime asíncrono responden sin bloquearse en BD.
pub async fn health_live_handler() -> (StatusCode, Json<LivenessResponse>) {
    (
        StatusCode::OK,
        Json(LivenessResponse {
            status: "alive",
            service: "JANTRAR Backend API",
            version: env!("CARGO_PKG_VERSION"),
        }),
    )
}

/// Readiness probe: valida conectividad PostgreSQL, disponibilidad del pool y compatibilidad de migraciones.
pub async fn health_ready_handler(
    State(pool): State<Option<Arc<PgPool>>>,
) -> (StatusCode, Json<ReadinessResponse>) {
    let (db_connected, pool_ready, migrations_compatible, message) =
        evaluate_readiness(pool.as_ref()).await;
    let ready = db_connected && pool_ready && migrations_compatible;
    let code = if ready {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };

    (
        code,
        Json(ReadinessResponse {
            status: if ready { "ready" } else { "not_ready" },
            ready,
            service: "JANTRAR Backend API",
            version: env!("CARGO_PKG_VERSION"),
            checks: ReadinessChecks {
                database_connected: db_connected,
                pool_ready,
                migrations_compatible,
                message,
            },
        }),
    )
}

/// Endpoint histórico `/api/health`: conserva `200` por defecto para compatibilidad y retorna `503` con `?strict=true`.
pub async fn health_handler(
    State(pool): State<Option<Arc<PgPool>>>,
    Query(params): Query<HealthQueryParams>,
) -> (StatusCode, Json<HealthResponse>) {
    let strict = is_truthy_flag(params.strict.as_deref());
    let (db_connected, pool_ready, migrations_compatible, ready_msg) =
        evaluate_readiness(pool.as_ref()).await;
    let ready = db_connected && pool_ready && migrations_compatible;

    let db_message = if ready {
        "PostgreSQL conectado y respondiendo".to_string()
    } else if db_connected && !migrations_compatible {
        "Esquema de base de datos pendiente o incompatible".to_string()
    } else if pool.is_none() {
        "Base de datos no inicializada".to_string()
    } else {
        "Base de datos no disponible temporalmente".to_string()
    };
    let _ = ready_msg;

    let status_code = if strict && !ready {
        StatusCode::SERVICE_UNAVAILABLE
    } else {
        StatusCode::OK
    };

    (
        status_code,
        Json(HealthResponse {
            status: if db_connected && migrations_compatible {
                "healthy"
            } else {
                "degraded"
            },
            ready,
            service: "JANTRAR Backend API",
            version: env!("CARGO_PKG_VERSION"),
            database: DatabaseHealth {
                connected: db_connected,
                message: db_message,
            },
        }),
    )
}
