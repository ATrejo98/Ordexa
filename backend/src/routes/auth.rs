use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Extension, Json,
};
use chrono::{Duration, Utc};
use serde_json::json;
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

use crate::auth::{
    append_clear_session_cookies, append_session_cookies, create_user_session,
    create_user_session_with_options, effective_cookie_secure, extract_cookie_value,
    generate_session_token, hash_token, load_auth_user_profile, normalize_tab_order,
    resolve_client_ip, validate_csrf_origin_headers, validate_password_policy, validate_username,
    AuthenticatedUser, LoginRateLimiter, OptionalPeerIp, DEFAULT_DASHBOARD_TAB_ORDER,
    DEFAULT_ORDERS_TAB_ORDER, SESSION_COOKIE_NAME, SESSION_MAX_TTL_SECS,
};
use crate::config::Config;
use crate::models::{
    AuthUserProfile, BootstrapGerenteRequest, BootstrapStatusResponse, ChangePasswordRequest,
    LoginRequest, LoginResponse, UpdateUserPreferencesRequest,
};

fn normalize_optional(input: Option<&str>) -> Option<String> {
    input
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

pub async fn bootstrap_status(
    State(pool): State<Option<Arc<PgPool>>>,
) -> Result<Json<BootstrapStatusResponse>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    let users_count = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM users")
        .fetch_one(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("bootstrap_status users count", e))?;

    let role_name = sqlx::query_scalar::<_, String>(
        "SELECT name FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1",
    )
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("bootstrap_status role lookup", e))?
    .unwrap_or_else(|| "Gerente de ENSE".to_string());

    Ok(Json(BootstrapStatusResponse {
        needs_setup: users_count == 0,
        bootstrap_role_name: role_name,
    }))
}

pub async fn bootstrap_gerente(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(config): Extension<Config>,
    OptionalPeerIp(peer_ip): OptionalPeerIp,
    headers: HeaderMap,
    Json(payload): Json<BootstrapGerenteRequest>,
) -> Result<(HeaderMap, Json<LoginResponse>), (StatusCode, String)> {
    validate_csrf_origin_headers(&config, peer_ip, &headers)?;

    let pool = crate::db::require_pool(&pool)?;

    let username = validate_username(&payload.username)?;
    let full_name = payload.full_name.trim().to_string();
    if full_name.len() < 2 {
        return Err((
            StatusCode::BAD_REQUEST,
            "El nombre completo es obligatorio.".to_string(),
        ));
    }
    validate_password_policy(&payload.password, Some(&username))?;

    let email = normalize_optional(payload.email.as_deref()).map(|e| e.to_lowercase());
    let phone = normalize_optional(payload.phone.as_deref());
    let password_hash = crate::auth::hash_password_blocking(payload.password.clone()).await?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("bootstrap_gerente begin tx", e))?;

    // Bloqueo transaccional exclusivo para evitar condiciones de carrera (TOCTOU) en bootstrap
    sqlx::query("SELECT pg_advisory_xact_lock(734202601)")
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("bootstrap_gerente advisory lock", e))?;

    let existing_users = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM users")
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("bootstrap_gerente users count", e))?;

    if existing_users > 0 {
        return Err((
            StatusCode::CONFLICT,
            "La cuenta inicial de Gerencia ya fue configurada. Inicia sesión con tu usuario."
                .to_string(),
        ));
    }

    let role_row = sqlx::query_as::<_, (Uuid, String)>(
        r#"
        SELECT id, department
        FROM roles
        WHERE code = 'GERENCIA_ENSE'
           OR (can_manage_roles = TRUE AND can_view_security_module = TRUE AND is_active = TRUE)
        ORDER BY (code = 'GERENCIA_ENSE') DESC, hierarchy_rank DESC
        LIMIT 1
        "#,
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("bootstrap_gerente role lookup", e))?
    .ok_or_else(|| crate::errors::internal_msg("bootstrap_gerente role lookup", "No se encontró el nivel Gerente de ENSE en la base de datos.", "bootstrap role missing"))?;

    let user_id = sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO users (
            username, full_name, email, phone, job_title, department,
            password_hash, role_id, base_id, all_bases, all_systems, is_active, must_change_password
        )
        VALUES ($1, $2, $3, $4, 'Gerente de ENSE', $5, $6, $7, NULL, TRUE, TRUE, TRUE, FALSE)
        RETURNING id
        "#,
    )
    .bind(&username)
    .bind(&full_name)
    .bind(&email)
    .bind(&phone)
    .bind(&role_row.1)
    .bind(&password_hash)
    .bind(role_row.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err_with_conflict("bootstrap_gerente insert", "El usuario o correo ya existe.", e))?;

    let boot_details = format!("Cuenta inicial de Gerencia creada para @{}.", username);
    crate::audit::log_user_event_tx(
        &mut tx,
        Some(user_id),
        Some(&username),
        Some(&full_name),
        Some("Gerente de ENSE"),
        crate::audit::ActivityEvent {
            module: "SEGURIDAD",
            action_type: "BOOTSTRAP_GERENCIA",
            title: "Cuenta inicial de Gerencia configurada",
            details: Some(&boot_details),
            target_label: Some(&username),
            after_data: Some(serde_json::json!({
                "user_id": user_id,
                "username": &username,
                "role_id": role_row.0,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("bootstrap_gerente commit", e))?;

    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok());
    let (token, expires_at) = create_user_session(pool.as_ref(), user_id, ua)
        .await
        .map_err(|e| crate::errors::db_err("bootstrap_gerente create session", e))?;

    let user = load_auth_user_profile(pool.as_ref(), user_id)
        .await
        .map_err(|e| crate::errors::db_err("bootstrap_gerente load profile", e))?
        .ok_or_else(|| crate::errors::internal_msg("bootstrap_gerente profile missing", "No se pudo cargar el perfil recién creado.", "created user missing"))?;

    let mut resp_headers = HeaderMap::new();
    append_session_cookies(
        &mut resp_headers,
        &token,
        effective_cookie_secure(&config, peer_ip, &headers),
        false,
    );

    Ok((
        resp_headers,
        Json(LoginResponse {
            expires_at,
            user,
        }),
    ))
}

pub async fn login(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(config): Extension<Config>,
    Extension(rate_limiter): Extension<Arc<LoginRateLimiter>>,
    OptionalPeerIp(peer_ip): OptionalPeerIp,
    headers: HeaderMap,
    Json(payload): Json<LoginRequest>,
) -> Response {
    match login_inner(pool, config, rate_limiter, peer_ip, headers, payload).await {
        Ok(resp) => resp.into_response(),
        Err(resp) => *resp,
    }
}

async fn login_inner(
    pool: Option<Arc<PgPool>>,
    config: Config,
    rate_limiter: Arc<LoginRateLimiter>,
    peer_ip: Option<std::net::IpAddr>,
    headers: HeaderMap,
    payload: LoginRequest,
) -> Result<(HeaderMap, Json<LoginResponse>), Box<Response>> {
    if let Err(err) = validate_csrf_origin_headers(&config, peer_ip, &headers) {
        return Err(Box::new(err.into_response()));
    }

    let pool = crate::db::require_pool(&pool).map_err(|e| Box::new(e.into_response()))?;

    let raw_identifier = payload.username.trim();
    if raw_identifier.is_empty() || payload.password.is_empty() {
        return Err(Box::new(
            (
                StatusCode::BAD_REQUEST,
                "Ingresa tu usuario y contraseña.".to_string(),
            )
                .into_response(),
        ));
    }
    let identifier_upper = raw_identifier.to_ascii_uppercase();
    let identifier_lower = raw_identifier.to_lowercase();
    let client_ip = resolve_client_ip(&headers, peer_ip, &config);

    if let Err(wait_secs) = rate_limiter.check_allowed(client_ip, &identifier_upper) {
        let rate_msg = format!(
            "Demasiados intentos fallidos de inicio de sesión. Espera {} segundos antes de volver a intentar.",
            wait_secs
        );
        let audit_detail = format!("IP: {} · Enfriamiento temporal ({}s)", client_ip, wait_secs);
        crate::audit::log_user_event(
            pool.as_ref(),
            None,
            Some(&identifier_upper),
            Some(&identifier_upper),
            None,
            crate::audit::ActivityEvent {
                module: "SESION",
                action_type: "AUTH_LOGIN_BLOQUEADO",
                title: "Intento de Acceso Limitado por Fuerza Bruta",
                details: Some(&audit_detail),
                ..Default::default()
            },
        )
        .await;
        return Err(Box::new(
            (
                StatusCode::TOO_MANY_REQUESTS,
                [(header::RETRY_AFTER, wait_secs.to_string())],
                rate_msg,
            )
                .into_response(),
        ));
    }

    #[derive(sqlx::FromRow)]
    struct LoginUserRow {
        id: Uuid,
        username: String,
        full_name: String,
        password_hash: String,
        user_active: bool,
        role_active: bool,
    }

    let found = sqlx::query_as::<_, LoginUserRow>(
        r#"
        SELECT
            u.id,
            u.username,
            u.full_name,
            u.password_hash,
            u.is_active AS user_active,
            r.is_active AS role_active
        FROM users u
        JOIN roles r ON r.id = u.role_id
        WHERE UPPER(TRIM(u.username)) = $1
           OR (u.email IS NOT NULL AND LOWER(TRIM(u.email)) = $2)
        LIMIT 1
        "#,
    )
    .bind(&identifier_upper)
    .bind(&identifier_lower)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| Box::new(crate::errors::db_err_resp("login lookup user", e)))?;

    let Some(u) = found else {
        // Igualar tiempos de respuesta contra enumeración ejecutando Argon2id constante en pool bloqueante
        crate::auth::verify_dummy_password_blocking(payload.password.clone()).await;
        rate_limiter.record_failure(client_ip, &identifier_upper);
        let fail_detail = format!("IP: {} · Identificador no reconocido", client_ip);
        crate::audit::log_user_event(
            pool.as_ref(),
            None,
            Some(&identifier_upper),
            Some(&identifier_upper),
            None,
            crate::audit::ActivityEvent {
                module: "SESION",
                action_type: "AUTH_LOGIN_FALLIDO",
                title: "Intento de Inicio de Sesión Fallido",
                details: Some(&fail_detail),
                ..Default::default()
            },
        )
        .await;
        return Err(Box::new(
            (
                StatusCode::UNAUTHORIZED,
                "Usuario o contraseña incorrectos.".to_string(),
            )
                .into_response(),
        ));
    };

    let pw_ok = crate::auth::verify_password_blocking(
        payload.password.clone(),
        u.password_hash.clone(),
    )
    .await
    .map_err(|(st, msg)| Box::new((st, msg).into_response()))?;
    if !pw_ok {
        rate_limiter.record_failure(client_ip, &identifier_upper);
        let fail_detail = format!("IP: {} · Credencial inválida", client_ip);
        crate::audit::log_user_event(
            pool.as_ref(),
            Some(u.id),
            Some(&u.username),
            Some(&u.full_name),
            None,
            crate::audit::ActivityEvent {
                module: "SESION",
                action_type: "AUTH_LOGIN_FALLIDO",
                title: "Intento de Inicio de Sesión Fallido",
                details: Some(&fail_detail),
                ..Default::default()
            },
        )
        .await;
        return Err(Box::new(
            (
                StatusCode::UNAUTHORIZED,
                "Usuario o contraseña incorrectos.".to_string(),
            )
                .into_response(),
        ));
    }

    if !u.user_active {
        return Err(Box::new(
            (
                StatusCode::FORBIDDEN,
                "Tu cuenta está desactivada. Contacta a Gerencia de ENSE.".to_string(),
            )
                .into_response(),
        ));
    }

    if !u.role_active {
        return Err(Box::new(
            (
                StatusCode::FORBIDDEN,
                "Tu nivel de acceso está desactivado actualmente.".to_string(),
            )
                .into_response(),
        ));
    }

    rate_limiter.clear_on_success(client_ip, &identifier_upper);

    let _ = sqlx::query(
        "UPDATE users SET last_login_at = CURRENT_TIMESTAMP WHERE id = $1",
    )
    .bind(u.id)
    .execute(pool.as_ref())
    .await;

    if let Some(prev_tok) = extract_cookie_value(&headers, SESSION_COOKIE_NAME) {
        let prev_hash = hash_token(prev_tok);
        let _ = sqlx::query("DELETE FROM user_sessions WHERE token_hash = $1")
            .bind(&prev_hash)
            .execute(pool.as_ref())
            .await;
    }

    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok());
    let remember_session = payload.remember_session;
    let (token, expires_at) =
        create_user_session_with_options(pool.as_ref(), u.id, ua, remember_session)
            .await
            .map_err(|e| Box::new(crate::errors::db_err_resp("login create session", e)))?;

    let profile = load_auth_user_profile(pool.as_ref(), u.id)
        .await
        .map_err(|e| Box::new(crate::errors::db_err_resp("login load profile", e)))?
        .ok_or_else(|| {
            Box::new(
                (
                    StatusCode::UNAUTHORIZED,
                    "No se pudo cargar el perfil del usuario.".to_string(),
                )
                    .into_response(),
            )
        })?;

    crate::audit::log_user_event(
        pool.as_ref(),
        Some(profile.id),
        Some(profile.username.as_str()),
        Some(profile.full_name.as_str()),
        Some(profile.role_name.as_str()),
        crate::audit::ActivityEvent {
            module: "SESION",
            action_type: "AUTH_LOGIN",
            title: "Inicio de Sesión",
            details: ua.map(|s| &s[..s.len().min(180)]),
            base_id: if profile.all_bases {
                None
            } else {
                profile.allowed_bases.first().map(|b| b.id)
            },
            ..Default::default()
        },
    )
    .await;

    let mut resp_headers = HeaderMap::new();
    append_session_cookies(
        &mut resp_headers,
        &token,
        effective_cookie_secure(&config, peer_ip, &headers),
        remember_session,
    );

    Ok((
        resp_headers,
        Json(LoginResponse {
            expires_at,
            user: profile,
        }),
    ))
}

pub async fn me(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<AuthUserProfile>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    let profile = load_auth_user_profile(pool.as_ref(), auth_user.user_id)
        .await
        .map_err(|e| crate::errors::db_err("me load profile", e))?
        .ok_or_else(|| {
            (
                StatusCode::UNAUTHORIZED,
                "Usuario no encontrado o inactivo.".to_string(),
            )
        })?;

    Ok(Json(profile))
}

pub async fn touch_session_activity(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;
    sqlx::query("UPDATE user_sessions SET last_seen_at = CURRENT_TIMESTAMP WHERE id = $1")
        .bind(auth_user.session_id)
        .execute(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("touch_session_activity", e))?;

    Ok(Json(json!({ "ok": true })))
}

pub async fn logout(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(config): Extension<Config>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    OptionalPeerIp(peer_ip): OptionalPeerIp,
    headers: HeaderMap,
) -> Result<(HeaderMap, Json<serde_json::Value>), (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("logout begin tx", e))?;

    sqlx::query("DELETE FROM user_sessions WHERE id = $1")
        .bind(auth_user.session_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("logout delete session", e))?;

    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "SESION",
            action_type: "AUTH_LOGOUT",
            title: "Cierre de Sesión",
            base_id: if auth_user.all_bases {
                None
            } else {
                auth_user.allowed_base_ids.first().copied()
            },
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("logout commit", e))?;

    let mut resp_headers = HeaderMap::new();
    append_clear_session_cookies(
        &mut resp_headers,
        effective_cookie_secure(&config, peer_ip, &headers),
    );

    Ok((resp_headers, Json(json!({ "ok": true }))))
}

pub async fn change_password(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(config): Extension<Config>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    OptionalPeerIp(peer_ip): OptionalPeerIp,
    headers: HeaderMap,
    Json(payload): Json<ChangePasswordRequest>,
) -> Result<(HeaderMap, Json<serde_json::Value>), (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    validate_password_policy(&payload.new_password, Some(&auth_user.username))?;
    if payload.current_password == payload.new_password {
        return Err((
            StatusCode::BAD_REQUEST,
            "La nueva contraseña debe ser diferente a la actual.".to_string(),
        ));
    }

    let current_hash =
        sqlx::query_scalar::<_, String>("SELECT password_hash FROM users WHERE id = $1")
            .bind(auth_user.user_id)
            .fetch_optional(pool.as_ref())
            .await
            .map_err(|e| crate::errors::db_err("change_password lookup hash", e))?
            .ok_or_else(|| (StatusCode::NOT_FOUND, "Usuario no encontrado".to_string()))?;

    if !crate::auth::verify_password_blocking(payload.current_password.clone(), current_hash)
        .await?
    {
        return Err((
            StatusCode::UNAUTHORIZED,
            "La contraseña actual es incorrecta.".to_string(),
        ));
    }

    let new_hash = crate::auth::hash_password_blocking(payload.new_password.clone()).await?;

    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok());
    let (new_token, token_hash) = generate_session_token();
    let expires_at = Utc::now() + Duration::seconds(SESSION_MAX_TTL_SECS);

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("change_password begin tx", e))?;

    let remember_session = sqlx::query_scalar::<_, bool>(
        "SELECT COALESCE((SELECT remember_session FROM user_sessions WHERE id = $1), FALSE)",
    )
    .bind(auth_user.session_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("change_password lookup remember_session", e))?;

    sqlx::query(
        r#"
        UPDATE users
        SET password_hash = $1,
            must_change_password = FALSE,
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $2
        "#,
    )
    .bind(&new_hash)
    .bind(auth_user.user_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("change_password update hash", e))?;

    // Rotar todas las sesiones previas y emitir un token renovado atómicamente
    sqlx::query("DELETE FROM user_sessions WHERE user_id = $1")
        .bind(auth_user.user_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("change_password clear sessions", e))?;

    sqlx::query(
        r#"
        INSERT INTO user_sessions (user_id, token_hash, user_agent, expires_at, remember_session)
        VALUES ($1, $2, $3, $4, $5)
        "#,
    )
    .bind(auth_user.user_id)
    .bind(&token_hash)
    .bind(ua)
    .bind(expires_at)
    .bind(remember_session)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("change_password create session", e))?;

    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "SESION",
            action_type: "AUTH_CAMBIO_CLAVE",
            title: "Cambio de Contraseña Propia",
            details: Some("El usuario actualizó su contraseña y rotó su sesión activa."),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("change_password commit", e))?;

    let profile = load_auth_user_profile(pool.as_ref(), auth_user.user_id)
        .await
        .map_err(|e| crate::errors::db_err("change_password load profile", e))?;

    let mut resp_headers = HeaderMap::new();
    append_session_cookies(
        &mut resp_headers,
        &new_token,
        effective_cookie_secure(&config, peer_ip, &headers),
        remember_session,
    );

    Ok((
        resp_headers,
        Json(json!({
            "ok": true,
            "expires_at": expires_at,
            "user": profile
        })),
    ))
}

pub async fn update_preferences(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<UpdateUserPreferencesRequest>,
) -> Result<Json<AuthUserProfile>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    let clean_theme_id = match payload.theme_id.as_deref().map(str::trim) {
        Some(raw) => {
            if raw.is_empty()
                || raw.len() > 64
                || !raw
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "Identificador de tema inválido.".to_string(),
                ));
            }
            Some(raw.to_string())
        }
        None => None,
    };

    let clean_mode = match payload.theme_mode.as_deref() {
        Some(raw) => {
            let m = raw.trim().to_ascii_lowercase();
            if !matches!(m.as_str(), "light" | "dark" | "system") {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "El modo visual debe ser 'light', 'dark' o 'system'.".to_string(),
                ));
            }
            Some(m)
        }
        None => None,
    };

    let mut ui_patch = serde_json::Map::new();
    if let Some(orders_order) = payload.orders_tab_order.as_deref() {
        let normalized = normalize_tab_order(Some(orders_order), DEFAULT_ORDERS_TAB_ORDER);
        ui_patch.insert("orders_tab_order".to_string(), json!(normalized));
    }
    if let Some(dash_order) = payload.dashboard_tab_order.as_deref() {
        let normalized = normalize_tab_order(Some(dash_order), DEFAULT_DASHBOARD_TAB_ORDER);
        ui_patch.insert("dashboard_tab_order".to_string(), json!(normalized));
    }
    let ui_patch_val = serde_json::Value::Object(ui_patch);

    sqlx::query(
        r#"
        UPDATE users
        SET theme_id = COALESCE($1, theme_id),
            theme_mode = COALESCE($2, theme_mode),
            ui_preferences = COALESCE(ui_preferences, '{}'::jsonb) || $3,
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $4
        "#,
    )
    .bind(clean_theme_id.as_deref())
    .bind(clean_mode.as_deref())
    .bind(&ui_patch_val)
    .bind(auth_user.user_id)
    .execute(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("update_preferences", e))?;

    let profile = load_auth_user_profile(pool.as_ref(), auth_user.user_id)
        .await
        .map_err(|e| crate::errors::db_err("update_preferences load profile", e))?
        .ok_or_else(|| {
            (
                StatusCode::UNAUTHORIZED,
                "Usuario no encontrado o inactivo.".to_string(),
            )
        })?;

    Ok(Json(profile))
}
