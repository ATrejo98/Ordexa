use axum::http::StatusCode;
use serde_json::{Map, Value};
use sqlx::{PgPool, Postgres, Transaction};
use tracing::error;
use uuid::Uuid;

use crate::auth::AuthenticatedUser;

#[derive(Default)]
pub struct ActivityEvent<'a> {
    pub module: &'a str,
    pub action_type: &'a str,
    pub title: &'a str,
    pub details: Option<&'a str>,
    pub work_order_id: Option<Uuid>,
    pub customer_code: Option<&'a str>,
    pub order_sequential: Option<&'a str>,
    pub base_id: Option<Uuid>,
    pub source_system: Option<&'a str>,
    pub target_label: Option<&'a str>,
    pub outcome: Option<&'a str>,
    pub correlation_id: Option<&'a str>,
    pub before_data: Option<Value>,
    pub after_data: Option<Value>,
}

const SENSITIVE_AUDIT_KEYS: &[&str] = &[
    "password",
    "new_password",
    "current_password",
    "password_hash",
    "token",
    "token_hash",
    "secret",
    "authorization",
    "bearer",
    "cookie",
    "csrf",
];

pub fn sanitize_json_snapshot(val: Value) -> Value {
    match val {
        Value::Object(map) => {
            let mut clean = Map::with_capacity(map.len());
            for (k, v) in map {
                let lower = k.to_ascii_lowercase();
                if SENSITIVE_AUDIT_KEYS.iter().any(|s| lower.contains(s)) {
                    clean.insert(k, Value::String("[REDACTED]".to_string()));
                } else {
                    clean.insert(k, sanitize_json_snapshot(v));
                }
            }
            Value::Object(clean)
        }
        Value::Array(arr) => Value::Array(arr.into_iter().map(sanitize_json_snapshot).collect()),
        other => other,
    }
}

async fn insert_audit_row<'e, E: sqlx::PgExecutor<'e>>(
    exec: E,
    user_id: Option<Uuid>,
    username: Option<&str>,
    full_name: Option<&str>,
    role_name: Option<&str>,
    ev: ActivityEvent<'_>,
) -> Result<(), sqlx::Error> {
    let outcome = ev.outcome.unwrap_or("SUCCESS");
    let before_clean = ev.before_data.map(sanitize_json_snapshot);
    let after_clean = ev.after_data.map(sanitize_json_snapshot);

    sqlx::query(
        r#"
        INSERT INTO system_activity_logs (
            user_id,
            actor_username,
            actor_full_name,
            actor_role_name,
            module,
            action_type,
            title,
            details,
            work_order_id,
            customer_code,
            order_sequential,
            base_id,
            source_system,
            target_label,
            outcome,
            correlation_id,
            before_data,
            after_data
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18)
        "#,
    )
    .bind(user_id)
    .bind(username)
    .bind(full_name.unwrap_or("Sistema JANTRAR"))
    .bind(role_name)
    .bind(ev.module)
    .bind(ev.action_type)
    .bind(ev.title)
    .bind(ev.details)
    .bind(ev.work_order_id)
    .bind(ev.customer_code)
    .bind(ev.order_sequential)
    .bind(ev.base_id)
    .bind(ev.source_system)
    .bind(ev.target_label)
    .bind(outcome)
    .bind(ev.correlation_id)
    .bind(before_clean)
    .bind(after_clean)
    .execute(exec)
    .await?;

    Ok(())
}

/// Registra un evento en la bitácora global de auditoría del sistema asociándolo a un actor (rutas de solo lectura o fallos de login).
pub async fn log_user_event(
    pool: &PgPool,
    user_id: Option<Uuid>,
    username: Option<&str>,
    full_name: Option<&str>,
    role_name: Option<&str>,
    ev: ActivityEvent<'_>,
) {
    let action_type = ev.action_type;
    if let Err(e) = insert_audit_row(pool, user_id, username, full_name, role_name, ev).await {
        error!("FALLO CRITICO: no se pudo guardar registro de auditoría ({}): {}", action_type, e);
    }
}

/// Registra un evento de auditoría DENTRO de la misma transacción de negocio (si falla la auditoría, se revierte toda la operación).
pub async fn log_user_event_tx(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Option<Uuid>,
    username: Option<&str>,
    full_name: Option<&str>,
    role_name: Option<&str>,
    ev: ActivityEvent<'_>,
) -> Result<(), (StatusCode, String)> {
    let action_type = ev.action_type;
    insert_audit_row(&mut **tx, user_id, username, full_name, role_name, ev)
        .await
        .map_err(|e| {
            error!("FALLO CRITICO TX: auditoría abortada para ({}): {}", action_type, e);
            crate::errors::db_err("audit log transaction", e)
        })
}

/// Atajo transaccional para registrar una mutación ejecutada por el actor autenticado actual dentro de `tx`.
pub async fn log_actor_event_tx(
    tx: &mut Transaction<'_, Postgres>,
    auth_user: &AuthenticatedUser,
    ev: ActivityEvent<'_>,
) -> Result<(), (StatusCode, String)> {
    log_user_event_tx(
        tx,
        Some(auth_user.user_id),
        Some(auth_user.username.as_str()),
        Some(auth_user.full_name.as_str()),
        Some(auth_user.role_name.as_str()),
        ev,
    )
    .await
}
