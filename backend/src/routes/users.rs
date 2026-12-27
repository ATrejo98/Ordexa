use axum::{
    extract::{Path, State},
    http::StatusCode,
    Extension, Json,
};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use uuid::Uuid;

#[cfg(test)]
use crate::auth::hash_password;
use crate::auth::{validate_password_policy, validate_username, AuthenticatedUser};
use crate::models::{BaseSummary, CreateUserRequest, SystemSummary, UpdateUserRequest, UserAccountView};

fn normalize_opt(input: Option<&str>) -> Option<String> {
    input
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

async fn load_users_views_conn(
    conn: &mut sqlx::PgConnection,
    only_id: Option<Uuid>,
) -> Result<Vec<UserAccountView>, sqlx::Error> {
    #[derive(sqlx::FromRow)]
    struct RawUserRow {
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
        all_bases: bool,
        legacy_base_id: Option<Uuid>,
        all_systems: bool,
        is_active: bool,
        must_change_password: bool,
        active_sessions_count: i64,
        last_login_at: Option<DateTime<Utc>>,
        created_at: DateTime<Utc>,
        updated_at: DateTime<Utc>,
    }

    let rows = if let Some(uid) = only_id {
        sqlx::query_as::<_, RawUserRow>(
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
                u.all_bases,
                u.base_id AS legacy_base_id,
                u.all_systems,
                u.is_active,
                u.must_change_password,
                COALESCE(
                    (
                        SELECT COUNT(*)::int8
                        FROM user_sessions s
                        WHERE s.user_id = u.id
                          AND s.expires_at > CURRENT_TIMESTAMP
                          AND (
                              s.remember_session = TRUE
                              OR s.last_seen_at > CURRENT_TIMESTAMP - INTERVAL '30 minutes'
                          )
                    ),
                    0
                ) AS active_sessions_count,
                u.last_login_at,
                u.created_at,
                u.updated_at
            FROM users u
            JOIN roles r ON r.id = u.role_id
            WHERE u.id = $1
            "#,
        )
        .bind(uid)
        .fetch_all(&mut *conn)
        .await?
    } else {
        sqlx::query_as::<_, RawUserRow>(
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
                u.all_bases,
                u.base_id AS legacy_base_id,
                u.all_systems,
                u.is_active,
                u.must_change_password,
                COALESCE(
                    (
                        SELECT COUNT(*)::int8
                        FROM user_sessions s
                        WHERE s.user_id = u.id
                          AND s.expires_at > CURRENT_TIMESTAMP
                          AND (
                              s.remember_session = TRUE
                              OR s.last_seen_at > CURRENT_TIMESTAMP - INTERVAL '30 minutes'
                          )
                    ),
                    0
                ) AS active_sessions_count,
                u.last_login_at,
                u.created_at,
                u.updated_at
            FROM users u
            JOIN roles r ON r.id = u.role_id
            ORDER BY r.hierarchy_rank DESC, u.is_active DESC, u.full_name ASC
            "#,
        )
        .fetch_all(&mut *conn)
        .await?
    };

    #[derive(sqlx::FromRow)]
    struct UserBaseJoinRow {
        user_id: Uuid,
        base_id: Uuid,
        base_code: String,
        base_name: String,
    }

    let base_links = sqlx::query_as::<_, UserBaseJoinRow>(
        r#"
        SELECT ub.user_id, b.id AS base_id, b.code AS base_code, b.name AS base_name
        FROM user_bases ub
        JOIN bases b ON b.id = ub.base_id
        ORDER BY b.name ASC
        "#,
    )
    .fetch_all(&mut *conn)
    .await?;

    let mut bases_by_user: HashMap<Uuid, Vec<BaseSummary>> = HashMap::new();
    for link in base_links {
        bases_by_user.entry(link.user_id).or_default().push(BaseSummary {
            id: link.base_id,
            code: link.base_code,
            name: link.base_name,
        });
    }

    // Respaldo si algún usuario antiguo solo tenía users.base_id
    let all_bases_lookup: HashMap<Uuid, BaseSummary> = sqlx::query_as::<_, BaseSummary>(
        "SELECT id, code, name FROM bases",
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .map(|b| (b.id, b))
    .collect();

    #[derive(sqlx::FromRow)]
    struct UserSystemJoinRow {
        user_id: Uuid,
        system_id: Uuid,
        system_code: String,
        system_name: String,
    }

    let system_links = sqlx::query_as::<_, UserSystemJoinRow>(
        r#"
        SELECT us.user_id, es.id AS system_id, es.code AS system_code, es.name AS system_name
        FROM user_systems us
        JOIN external_systems es ON es.id = us.system_id
        ORDER BY es.name ASC
        "#,
    )
    .fetch_all(&mut *conn)
    .await?;

    let mut systems_by_user: HashMap<Uuid, Vec<SystemSummary>> = HashMap::new();
    for link in system_links {
        systems_by_user
            .entry(link.user_id)
            .or_default()
            .push(SystemSummary {
                id: link.system_id,
                code: link.system_code,
                name: link.system_name,
            });
    }

    Ok(rows
        .into_iter()
        .map(|r| {
            let mut assigned = bases_by_user.remove(&r.id).unwrap_or_default();
            if assigned.is_empty() && !r.all_bases
                && let Some(bid) = r.legacy_base_id
                    && let Some(b) = all_bases_lookup.get(&bid) {
                        assigned.push(b.clone());
                    }
            let assigned_systems = systems_by_user.remove(&r.id).unwrap_or_default();
            UserAccountView {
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
                all_bases: r.all_bases,
                assigned_bases: assigned,
                all_systems: r.all_systems,
                assigned_systems,
                is_active: r.is_active,
                must_change_password: r.must_change_password,
                active_sessions_count: r.active_sessions_count,
                last_login_at: r.last_login_at,
                created_at: r.created_at,
                updated_at: r.updated_at,
            }
        })
        .collect())
}

async fn load_users_views(
    pool: &PgPool,
    only_id: Option<Uuid>,
) -> Result<Vec<UserAccountView>, sqlx::Error> {
    let mut conn = pool.acquire().await?;
    load_users_views_conn(&mut conn, only_id).await
}

async fn validate_base_ids_for_caller(
    pool: &PgPool,
    auth_user: &AuthenticatedUser,
    all_bases: bool,
    requested_ids: &[Uuid],
) -> Result<Vec<Uuid>, (StatusCode, String)> {
    if !auth_user.can_assign_bases {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes autorización para definir o cambiar el alcance territorial de bases de las cuentas."
                .to_string(),
        ));
    }

    if all_bases {
        if !auth_user.all_bases {
            return Err((
                StatusCode::FORBIDDEN,
                "Solo un usuario con alcance de Todas las Bases puede asignar alcance global."
                    .to_string(),
            ));
        }
        return Ok(Vec::new());
    }

    let mut seen = HashSet::new();
    let unique_ids: Vec<Uuid> = requested_ids
        .iter()
        .copied()
        .filter(|id| seen.insert(*id))
        .collect();

    if unique_ids.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Debes seleccionar al menos 1 base territorial permitida o marcar 'Todas las Bases'."
                .to_string(),
        ));
    }

    if !auth_user.all_bases {
        for bid in &unique_ids {
            if !auth_user.allowed_base_ids.contains(bid) {
                return Err((
                    StatusCode::FORBIDDEN,
                    "No puedes asignar bases que tu propio usuario no tiene autorizadas."
                        .to_string(),
                ));
            }
        }
    }

    let valid_count =
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM bases WHERE id = ANY($1)")
            .bind(&unique_ids)
            .fetch_one(pool)
            .await
            .map_err(|e| crate::errors::db_err("validate_base_ids", e))?;

    if valid_count as usize != unique_ids.len() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Una o más bases seleccionadas no existen.".to_string(),
        ));
    }

    Ok(unique_ids)
}

async fn validate_system_ids_for_caller(
    pool: &PgPool,
    auth_user: &AuthenticatedUser,
    all_systems: bool,
    requested_ids: &[Uuid],
) -> Result<Vec<Uuid>, (StatusCode, String)> {
    if !auth_user.can_assign_bases {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes autorización para definir o cambiar el alcance de sistemas externos de las cuentas."
                .to_string(),
        ));
    }

    if all_systems {
        if !auth_user.all_systems {
            return Err((
                StatusCode::FORBIDDEN,
                "Solo un usuario con alcance global de sistemas puede otorgar acceso a Todos los Sistemas."
                    .to_string(),
            ));
        }
        return Ok(Vec::new());
    }

    let mut seen = HashSet::new();
    let unique_ids: Vec<Uuid> = requested_ids
        .iter()
        .copied()
        .filter(|id| seen.insert(*id))
        .collect();

    if unique_ids.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Debes seleccionar al menos 1 sistema externo permitido o marcar 'Todos los Sistemas'."
                .to_string(),
        ));
    }

    if !auth_user.all_systems {
        for sid in &unique_ids {
            if !auth_user.allowed_system_ids.contains(sid) {
                return Err((
                    StatusCode::FORBIDDEN,
                    "No puedes asignar sistemas externos que tu propio usuario no tiene autorizados."
                        .to_string(),
                ));
            }
        }
    }

    let valid_count = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM external_systems WHERE id = ANY($1)",
    )
    .bind(&unique_ids)
    .fetch_one(pool)
    .await
    .map_err(|e| crate::errors::db_err("validate_system_ids", e))?;

    if valid_count as usize != unique_ids.len() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Uno o más sistemas externos seleccionados no existen.".to_string(),
        ));
    }

    Ok(unique_ids)
}

pub async fn list_users(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<Vec<UserAccountView>>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    if !auth_user.can_view_security_module && !auth_user.can_manage_users {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes autorización para consultar la lista de usuarios.".to_string(),
        ));
    }

    let mut users = load_users_views(pool.as_ref(), None)
        .await
        .map_err(|e| crate::errors::db_err("list_users", e))?;

    if !(auth_user.is_super_admin() && auth_user.all_bases && auth_user.all_systems) {
        users.retain(|u| {
            if u.id == auth_user.user_id {
                return true;
            }
            if !auth_user.can_admin_rank(u.hierarchy_rank) {
                return false;
            }
            let base_ids: Vec<Uuid> = u.assigned_bases.iter().map(|b| b.id).collect();
            let sys_ids: Vec<Uuid> = u.assigned_systems.iter().map(|s| s.id).collect();
            auth_user.covers_base_scope(u.all_bases, &base_ids)
                && auth_user.covers_system_scope(u.all_systems, &sys_ids)
        });
    }

    Ok(Json(users))
}

async fn load_user_effective_scope(
    pool: &PgPool,
    user_id: Uuid,
    all_bases: bool,
    legacy_base_id: Option<Uuid>,
    all_systems: bool,
) -> Result<(Vec<Uuid>, Vec<Uuid>), sqlx::Error> {
    let mut base_ids = if all_bases {
        Vec::new()
    } else {
        let mut ids = sqlx::query_scalar::<_, Uuid>(
            "SELECT base_id FROM user_bases WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_all(pool)
        .await?;
        if ids.is_empty()
            && let Some(bid) = legacy_base_id {
                ids.push(bid);
            }
        ids
    };
    base_ids.sort_unstable();
    base_ids.dedup();

    let mut sys_ids = if all_systems {
        Vec::new()
    } else {
        sqlx::query_scalar::<_, Uuid>(
            "SELECT system_id FROM user_systems WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_all(pool)
        .await?
    };
    sys_ids.sort_unstable();
    sys_ids.dedup();

    Ok((base_ids, sys_ids))
}

fn normalized_uuid_set(ids: &[Uuid]) -> Vec<Uuid> {
    let mut out = ids.to_vec();
    out.sort_unstable();
    out.dedup();
    out
}

pub async fn create_user(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<CreateUserRequest>,
) -> Result<Json<UserAccountView>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    if !auth_user.can_manage_users {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes permiso para crear cuentas de usuario.".to_string(),
        ));
    }

    let username = validate_username(&payload.username)?;
    let full_name = payload.full_name.trim().to_string();
    if full_name.len() < 2 {
        return Err((
            StatusCode::BAD_REQUEST,
            "El nombre completo del usuario es obligatorio.".to_string(),
        ));
    }
    validate_password_policy(&payload.password, Some(&username))?;

    let email = normalize_opt(payload.email.as_deref()).map(|s| s.to_lowercase());
    let phone = normalize_opt(payload.phone.as_deref());
    let job_title = normalize_opt(payload.job_title.as_deref());

    #[derive(sqlx::FromRow)]
    struct TargetRoleInfo {
        name: String,
        department: String,
        hierarchy_rank: i32,
        is_active: bool,
        can_view_security_module: bool,
        can_manage_roles: bool,
        can_manage_users: bool,
        can_assign_bases: bool,
        permissions: Value,
    }

    let role = sqlx::query_as::<_, TargetRoleInfo>(
        r#"
        SELECT name, department, hierarchy_rank, is_active,
               can_view_security_module, can_manage_roles, can_manage_users, can_assign_bases, permissions
        FROM roles WHERE id = $1
        "#,
    )
    .bind(payload.role_id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("create_user lookup role", e))?
    .ok_or_else(|| (StatusCode::BAD_REQUEST, "Nivel de acceso no encontrado.".to_string()))?;

    if !role.is_active {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("El nivel '{}' está desactivado.", role.name),
        ));
    }

    auth_user.validate_role_grantable(
        &role.name,
        role.hierarchy_rank,
        role.can_view_security_module,
        role.can_manage_roles,
        role.can_manage_users,
        role.can_assign_bases,
        &role.permissions,
    )?;

    let clean_base_ids =
        validate_base_ids_for_caller(pool.as_ref(), &auth_user, payload.all_bases, &payload.base_ids)
            .await?;

    let req_all_systems = payload.all_systems.unwrap_or(auth_user.all_systems);
    let req_system_ids = payload.system_ids.as_deref().unwrap_or(&[]);
    let clean_system_ids =
        validate_system_ids_for_caller(pool.as_ref(), &auth_user, req_all_systems, req_system_ids)
            .await?;

    let dup_username = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM users WHERE UPPER(TRIM(username)) = $1",
    )
    .bind(&username)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("create_user check username", e))?;
    if dup_username > 0 {
        return Err((
            StatusCode::CONFLICT,
            format!("El usuario '{}' ya existe.", username),
        ));
    }

    if let Some(ref em) = email {
        let dup_email = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM users WHERE email IS NOT NULL AND LOWER(TRIM(email)) = $1",
        )
        .bind(em)
        .fetch_one(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("create_user check email", e))?;
        if dup_email > 0 {
            return Err((
                StatusCode::CONFLICT,
                format!("El correo '{}' ya está registrado en otro usuario.", em),
            ));
        }
    }

    let department = normalize_opt(payload.department.as_deref()).unwrap_or(role.department);
    let final_job_title = job_title.unwrap_or(role.name);
    let password_hash =
        crate::auth::hash_password_blocking(payload.password.clone()).await?;
    let primary_base_id = if payload.all_bases {
        None
    } else {
        clean_base_ids.first().copied()
    };

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("create_user begin tx", e))?;

    let new_user_id = sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO users (
            username, full_name, email, phone, job_title, department,
            password_hash, role_id, base_id, all_bases, all_systems, is_active,
            must_change_password, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)
        RETURNING id
        "#,
    )
    .bind(&username)
    .bind(&full_name)
    .bind(&email)
    .bind(&phone)
    .bind(&final_job_title)
    .bind(&department)
    .bind(&password_hash)
    .bind(payload.role_id)
    .bind(primary_base_id)
    .bind(payload.all_bases)
    .bind(req_all_systems)
    .bind(payload.is_active.unwrap_or(true))
    .bind(payload.must_change_password.unwrap_or(false))
    .bind(auth_user.user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err_with_conflict("create_user insert", "El usuario o correo ya existe.", e))?;

    if !payload.all_bases {
        for bid in &clean_base_ids {
            sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
                .bind(new_user_id)
                .bind(bid)
                .execute(&mut *tx)
                .await
                .map_err(|e| crate::errors::db_err("create_user insert base", e))?;
        }
    }

    if !req_all_systems {
        for sid in &clean_system_ids {
            sqlx::query("INSERT INTO user_systems (user_id, system_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
                .bind(new_user_id)
                .bind(sid)
                .execute(&mut *tx)
                .await
                .map_err(|e| crate::errors::db_err("create_user insert system", e))?;
        }
    }

    let view = load_users_views_conn(&mut tx, Some(new_user_id))
        .await
        .map_err(|e| crate::errors::db_err("create_user load view", e))?
        .into_iter()
        .next()
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Usuario recién creado no encontrado.".to_string()))?;

    let title = format!("Usuario Creado: @{}", view.username);
    let details = format!("{} · Nivel: {} (Rango {})", view.full_name, view.role_name, view.hierarchy_rank);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "SEGURIDAD",
            action_type: "USUARIO_CREADO",
            title: &title,
            details: Some(&details),
            target_label: Some(&view.username),
            after_data: serde_json::to_value(&view).ok(),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("create_user commit", e))?;

    Ok(Json(view))
}

pub async fn update_user(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<UpdateUserRequest>,
) -> Result<Json<UserAccountView>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    if !auth_user.can_manage_users {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes permiso para modificar usuarios.".to_string(),
        ));
    }

    #[derive(sqlx::FromRow)]
    struct CurrentUserTarget {
        username: String,
        full_name: String,
        email: Option<String>,
        phone: Option<String>,
        job_title: Option<String>,
        department: Option<String>,
        role_id: Uuid,
        role_hierarchy_rank: i32,
        role_is_super_admin: bool,
        all_bases: bool,
        base_id: Option<Uuid>,
        all_systems: bool,
        is_active: bool,
        must_change_password: bool,
    }

    let current = sqlx::query_as::<_, CurrentUserTarget>(
        r#"
        SELECT
            u.username, u.full_name, u.email, u.phone, u.job_title, u.department,
            u.role_id,
            r.hierarchy_rank AS role_hierarchy_rank,
            (r.can_view_security_module AND r.can_manage_roles) AS role_is_super_admin,
            u.all_bases, u.base_id, u.all_systems, u.is_active, u.must_change_password
        FROM users u
        JOIN roles r ON r.id = u.role_id
        WHERE u.id = $1
        "#,
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("update_user lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Usuario no encontrado.".to_string()))?;

    let is_self = id == auth_user.user_id;
    let (current_base_ids, current_system_ids) = load_user_effective_scope(
        pool.as_ref(),
        id,
        current.all_bases,
        current.base_id,
        current.all_systems,
    )
    .await
    .map_err(|e| crate::errors::db_err("update_user scope lookup", e))?;

    if !is_self {
        if !auth_user.can_admin_rank(current.role_hierarchy_rank) {
            return Err((
                StatusCode::FORBIDDEN,
                "Jerarquía estricta: no puedes editar ni desactivar cuentas de nivel igual o superior al tuyo."
                    .to_string(),
            ));
        }
        if !auth_user.covers_base_scope(current.all_bases, &current_base_ids)
            || !auth_user.covers_system_scope(current.all_systems, &current_system_ids)
        {
            return Err((
                StatusCode::FORBIDDEN,
                "No puedes editar cuentas fuera de tu alcance territorial de bases o sistemas."
                    .to_string(),
            ));
        }
    }

    let new_username = if let Some(ref un) = payload.username {
        validate_username(un)?
    } else {
        current.username.clone()
    };

    let new_full_name = match payload.full_name {
        Some(ref fn_raw) => {
            let trimmed = fn_raw.trim();
            if trimmed.len() < 2 {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "El nombre completo del usuario debe tener al menos 2 caracteres."
                        .to_string(),
                ));
            }
            trimmed.to_string()
        }
        None => current.full_name.clone(),
    };

    let new_email = match payload.email {
        Some(ref e) => normalize_opt(Some(e)).map(|s| s.to_lowercase()),
        None => current.email.clone(),
    };
    let new_phone = match payload.phone {
        Some(ref p) => normalize_opt(Some(p)),
        None => current.phone.clone(),
    };
    let new_job_title = match payload.job_title {
        Some(ref j) => normalize_opt(Some(j)),
        None => current.job_title.clone(),
    };

    let new_role_id = payload.role_id.unwrap_or(current.role_id);
    #[derive(sqlx::FromRow)]
    struct RoleCheck {
        name: String,
        department: String,
        hierarchy_rank: i32,
        is_active: bool,
        can_view_security_module: bool,
        can_manage_roles: bool,
        can_manage_users: bool,
        can_assign_bases: bool,
        permissions: Value,
    }

    let new_role = sqlx::query_as::<_, RoleCheck>(
        r#"
        SELECT name, department, hierarchy_rank, is_active,
               can_view_security_module, can_manage_roles, can_manage_users, can_assign_bases, permissions
        FROM roles WHERE id = $1
        "#,
    )
    .bind(new_role_id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("update_user role lookup", e))?
    .ok_or_else(|| (StatusCode::BAD_REQUEST, "Nivel de acceso no encontrado.".to_string()))?;

    if new_role_id != current.role_id {
        if !new_role.is_active {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("El nivel '{}' está desactivado.", new_role.name),
            ));
        }
        if is_self {
            return Err((
                StatusCode::FORBIDDEN,
                "No puedes modificar tu propio nivel de acceso ni escalar tus privilegios."
                    .to_string(),
            ));
        }
        auth_user.validate_role_grantable(
            &new_role.name,
            new_role.hierarchy_rank,
            new_role.can_view_security_module,
            new_role.can_manage_roles,
            new_role.can_manage_users,
            new_role.can_assign_bases,
            &new_role.permissions,
        )?;
    }

    let new_active = payload.is_active.unwrap_or(current.is_active);
    if is_self && !new_active {
        return Err((
            StatusCode::BAD_REQUEST,
            "No puedes desactivar tu propia cuenta mientras estás conectado.".to_string(),
        ));
    }
    if is_self && new_active != current.is_active {
        return Err((
            StatusCode::FORBIDDEN,
            "No puedes alterar el estado de activación de tu propia cuenta.".to_string(),
        ));
    }

    let target_loses_super_admin = current.role_is_super_admin
        && current.is_active
        && (!new_active || !(new_role.can_view_security_module && new_role.can_manage_roles));
    if target_loses_super_admin {
        let other_admins = sqlx::query_scalar::<_, i64>(
            r#"
            SELECT COUNT(*)
            FROM users u
            JOIN roles r ON r.id = u.role_id
            WHERE u.id <> $1
              AND u.is_active = TRUE
              AND r.is_active = TRUE
              AND r.can_view_security_module = TRUE
              AND r.can_manage_roles = TRUE
            "#,
        )
        .bind(id)
        .fetch_one(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("update_user check other admins", e))?;

        if other_admins == 0 {
            return Err((
                StatusCode::BAD_REQUEST,
                "Debe permanecer al menos una cuenta activa de Gerencia para administrar la plataforma."
                    .to_string(),
            ));
        }
    }

    let bases_touched = payload.all_bases.is_some() || payload.base_ids.is_some();
    let new_all_bases = payload.all_bases.unwrap_or(current.all_bases);
    let validated_base_ids: Option<Vec<Uuid>> = if bases_touched {
        let requested_ids = match payload.base_ids {
            Some(ref ids) => ids.clone(),
            None => current_base_ids.clone(),
        };
        if is_self {
            let scope_changed = new_all_bases != current.all_bases
                || (!new_all_bases && normalized_uuid_set(&requested_ids) != current_base_ids);
            if scope_changed {
                return Err((
                    StatusCode::FORBIDDEN,
                    "No puedes modificar ni ampliar tu propio alcance territorial de bases."
                        .to_string(),
                ));
            }
            None
        } else {
            Some(
                validate_base_ids_for_caller(
                    pool.as_ref(),
                    &auth_user,
                    new_all_bases,
                    &requested_ids,
                )
                .await?,
            )
        }
    } else {
        None
    };

    let systems_touched = payload.all_systems.is_some() || payload.system_ids.is_some();
    let new_all_systems = payload.all_systems.unwrap_or(current.all_systems);
    let validated_system_ids: Option<Vec<Uuid>> = if systems_touched {
        let requested_sys_ids = match payload.system_ids {
            Some(ref ids) => ids.clone(),
            None => current_system_ids.clone(),
        };
        if is_self {
            let scope_changed = new_all_systems != current.all_systems
                || (!new_all_systems
                    && normalized_uuid_set(&requested_sys_ids) != current_system_ids);
            if scope_changed {
                return Err((
                    StatusCode::FORBIDDEN,
                    "No puedes modificar ni ampliar tu propio alcance de sistemas externos."
                        .to_string(),
                ));
            }
            None
        } else {
            Some(
                validate_system_ids_for_caller(
                    pool.as_ref(),
                    &auth_user,
                    new_all_systems,
                    &requested_sys_ids,
                )
                .await?,
            )
        }
    } else {
        None
    };

    if new_username != current.username {
        let dup_u = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM users WHERE id <> $1 AND UPPER(TRIM(username)) = $2",
        )
        .bind(id)
        .bind(&new_username)
        .fetch_one(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("update_user check username", e))?;
        if dup_u > 0 {
            return Err((
                StatusCode::CONFLICT,
                format!("El usuario '{}' ya está en uso.", new_username),
            ));
        }
    }

    if let Some(ref em) = new_email {
        let dup_e = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM users WHERE id <> $1 AND email IS NOT NULL AND LOWER(TRIM(email)) = $2",
        )
        .bind(id)
        .bind(em)
        .fetch_one(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("update_user check email", e))?;
        if dup_e > 0 {
            return Err((
                StatusCode::CONFLICT,
                format!("El correo '{}' ya está asignado a otra cuenta.", em),
            ));
        }
    }

    let new_password_hash = if let Some(ref np) = payload.new_password {
        if np.is_empty() {
            None
        } else {
            if is_self {
                return Err((
                    StatusCode::FORBIDDEN,
                    "Para cambiar tu propia contraseña utiliza 'Cambiar Contraseña' confirmando tu clave actual."
                        .to_string(),
                ));
            }
            validate_password_policy(np, Some(&new_username))?;
            Some(crate::auth::hash_password_blocking(np.to_string()).await?)
        }
    } else {
        None
    };

    let new_department = match payload.department {
        Some(ref d) => normalize_opt(Some(d)),
        None => current.department.clone(),
    };
    let final_department = new_department.unwrap_or(new_role.department);
    let new_must_change = match payload.must_change_password {
        Some(req_mcp) => {
            if is_self && req_mcp != current.must_change_password {
                return Err((
                    StatusCode::FORBIDDEN,
                    "No puedes modificar tu estado de cambio obligatorio de contraseña desde aquí."
                        .to_string(),
                ));
            }
            req_mcp
        }
        None => current.must_change_password,
    };
    let new_primary_base_id = match validated_base_ids {
        Some(ref list) => {
            if new_all_bases {
                None
            } else {
                list.first().copied()
            }
        }
        None => current.base_id,
    };

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("update_user begin tx", e))?;

    sqlx::query(
        r#"
        UPDATE users
        SET
            username = $1,
            full_name = $2,
            email = $3,
            phone = $4,
            job_title = $5,
            department = $6,
            role_id = $7,
            base_id = $8,
            all_bases = $9,
            all_systems = $10,
            is_active = $11,
            must_change_password = $12,
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $13
        "#,
    )
    .bind(&new_username)
    .bind(&new_full_name)
    .bind(&new_email)
    .bind(&new_phone)
    .bind(&new_job_title)
    .bind(&final_department)
    .bind(new_role_id)
    .bind(new_primary_base_id)
    .bind(new_all_bases)
    .bind(new_all_systems)
    .bind(new_active)
    .bind(new_must_change)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err_with_conflict("update_user", "El usuario o correo ya existe.", e))?;

    if let Some(ref p_hash) = new_password_hash {
        sqlx::query(
            "UPDATE users SET password_hash = $1, updated_at = CURRENT_TIMESTAMP WHERE id = $2",
        )
        .bind(p_hash)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("update_user update password", e))?;
    }

    if let Some(ref list) = validated_base_ids {
        sqlx::query("DELETE FROM user_bases WHERE user_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("update_user clear bases", e))?;

        if !new_all_bases {
            for bid in list {
                sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
                    .bind(id)
                    .bind(bid)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| crate::errors::db_err("update_user insert base", e))?;
            }
        }
    }

    if let Some(ref sys_list) = validated_system_ids {
        sqlx::query("DELETE FROM user_systems WHERE user_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("update_user clear systems", e))?;

        if !new_all_systems {
            for sid in sys_list {
                sqlx::query("INSERT INTO user_systems (user_id, system_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
                    .bind(id)
                    .bind(sid)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| crate::errors::db_err("update_user insert system", e))?;
            }
        }
    }

    // Revocar sesiones inmediatamente si cambia estado, rol, usuario, alcance o contraseña
    let revoke_needed = !new_active
        || new_role_id != current.role_id
        || new_username != current.username
        || (new_must_change && !current.must_change_password)
        || bases_touched
        || systems_touched
        || new_password_hash.is_some();

    if revoke_needed {
        if is_self {
            sqlx::query("DELETE FROM user_sessions WHERE user_id = $1 AND id <> $2")
                .bind(id)
                .bind(auth_user.session_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| crate::errors::db_err("update_user revoke other sessions", e))?;
        } else {
            sqlx::query("DELETE FROM user_sessions WHERE user_id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(|e| crate::errors::db_err("update_user revoke sessions", e))?;
        }
    }

    let updated = load_users_views_conn(&mut tx, Some(id))
        .await
        .map_err(|e| crate::errors::db_err("update_user load view", e))?
        .into_iter()
        .next()
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Usuario no encontrado tras actualizar.".to_string()))?;

    let title = format!("Usuario Actualizado: @{}", updated.username);
    let details = format!(
        "{} · Nivel: {} · Estado: {}",
        updated.full_name,
        updated.role_name,
        if updated.is_active { "Activo" } else { "Inactivo" }
    );
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "SEGURIDAD",
            action_type: "USUARIO_EDITADO",
            title: &title,
            details: Some(&details),
            target_label: Some(&updated.username),
            before_data: Some(serde_json::json!({
                "username": &current.username,
                "full_name": &current.full_name,
                "role_id": current.role_id,
                "all_bases": current.all_bases,
                "base_ids": &current_base_ids,
                "all_systems": current.all_systems,
                "system_ids": &current_system_ids,
                "is_active": current.is_active,
            })),
            after_data: serde_json::to_value(&updated).ok(),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("update_user commit", e))?;

    Ok(Json(updated))
}

pub async fn delete_user(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    if !auth_user.can_manage_users {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes permiso para eliminar cuentas de usuario.".to_string(),
        ));
    }

    if id == auth_user.user_id {
        return Err((
            StatusCode::BAD_REQUEST,
            "No puedes eliminar tu propia cuenta mientras tienes la sesión activa.".to_string(),
        ));
    }

    #[derive(sqlx::FromRow)]
    struct DeleteTargetRow {
        username: String,
        full_name: String,
        role_hierarchy_rank: i32,
        role_is_super_admin: bool,
        all_bases: bool,
        base_id: Option<Uuid>,
        all_systems: bool,
        is_active: bool,
    }

    let target = sqlx::query_as::<_, DeleteTargetRow>(
        r#"
        SELECT
            u.username,
            u.full_name,
            r.hierarchy_rank AS role_hierarchy_rank,
            (r.can_view_security_module AND r.can_manage_roles) AS role_is_super_admin,
            u.all_bases,
            u.base_id,
            u.all_systems,
            u.is_active
        FROM users u
        JOIN roles r ON r.id = u.role_id
        WHERE u.id = $1
        "#,
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_user lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Usuario no encontrado.".to_string()))?;

    if !auth_user.can_admin_rank(target.role_hierarchy_rank) {
        return Err((
            StatusCode::FORBIDDEN,
            "Jerarquía estricta: no puedes eliminar un usuario de nivel igual o superior al tuyo."
                .to_string(),
        ));
    }

    let (target_base_ids, target_system_ids) = load_user_effective_scope(
        pool.as_ref(),
        id,
        target.all_bases,
        target.base_id,
        target.all_systems,
    )
    .await
    .map_err(|e| crate::errors::db_err("delete_user scope lookup", e))?;

    if !auth_user.covers_base_scope(target.all_bases, &target_base_ids)
        || !auth_user.covers_system_scope(target.all_systems, &target_system_ids)
    {
        return Err((
            StatusCode::FORBIDDEN,
            "No puedes eliminar cuentas fuera de tu alcance territorial de bases o sistemas."
                .to_string(),
        ));
    }

    if target.role_is_super_admin && target.is_active {
        let other_admins = sqlx::query_scalar::<_, i64>(
            r#"
            SELECT COUNT(*)
            FROM users u
            JOIN roles r ON r.id = u.role_id
            WHERE u.id <> $1
              AND u.is_active = TRUE
              AND r.is_active = TRUE
              AND r.can_view_security_module = TRUE
              AND r.can_manage_roles = TRUE
            "#,
        )
        .bind(id)
        .fetch_one(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("delete_user check other admins", e))?;

        if other_admins == 0 {
            return Err((
                StatusCode::BAD_REQUEST,
                "Debe permanecer al menos una cuenta activa de Gerencia para administrar la plataforma."
                    .to_string(),
            ));
        }
    }

    let logs_count = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM work_order_logs WHERE user_id = $1",
    )
    .bind(id)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_user check logs", e))?;

    let batches_count = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM import_batches WHERE user_id = $1",
    )
    .bind(id)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_user check batches", e))?;

    let outside_req_count = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM outside_ense_requests WHERE requested_by_user_id = $1 OR reviewed_by_user_id = $1",
    )
    .bind(id)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_user check requests", e))?;

    if logs_count > 0 || batches_count > 0 || outside_req_count > 0 {
        return Err((
            StatusCode::CONFLICT,
            format!(
                "Este usuario registra {} acciones en bitácoras, {} lotes de importación y {} solicitudes Fuera de Área. Para conservar la auditoría histórica, desactívalo en lugar de eliminarlo.",
                logs_count, batches_count, outside_req_count
            ),
        ));
    }

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("delete_user begin tx", e))?;

    let del_res = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_user", e))?;

    if del_res.rows_affected() == 0 {
        return Err((StatusCode::NOT_FOUND, "Usuario no encontrado.".to_string()));
    }

    let title = format!("Usuario Eliminado: @{}", target.username);
    let details = format!("{} · Cuenta eliminada permanentemente", target.full_name);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "SEGURIDAD",
            action_type: "USUARIO_ELIMINADO",
            title: &title,
            details: Some(&details),
            target_label: Some(&target.username),
            before_data: Some(serde_json::json!({
                "id": id,
                "username": &target.username,
                "full_name": &target.full_name,
                "all_bases": target.all_bases,
                "all_systems": target.all_systems,
                "is_active": target.is_active,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("delete_user commit", e))?;

    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::normalized_permissions;

    #[tokio::test]
    async fn blocks_self_privilege_escalation_in_update_user() {
        let Some(pool) = crate::db::try_connect_test_pool().await else {
            return;
        };

        let gerencia_id = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM roles WHERE code = 'GERENCIA_ENSE' LIMIT 1",
        )
        .fetch_one(pool.as_ref())
        .await
        .expect("GERENCIA_ENSE role must exist");

        let del_role_code = "TESTSECDELEGATED".to_string();
        let test_username = "TESTSECAUDITUSER".to_string();
        let perms = normalized_permissions(80, &json!({ "can_view_dashboard": true }));

        let _ = sqlx::query("DELETE FROM users WHERE username = $1")
            .bind(&test_username)
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM roles WHERE code = $1")
            .bind(&del_role_code)
            .execute(pool.as_ref())
            .await;

        let del_role_id = sqlx::query_scalar::<_, Uuid>(
            r#"
            INSERT INTO roles (
                code, name, department, company_scope, hierarchy_rank, color_hex,
                can_view_security_module, can_manage_roles, can_manage_users, can_assign_bases,
                is_system, is_active, permissions
            )
            VALUES ($1, 'Rol Test Auditoria Self', 'ENSE', 'Test', 80, '#0EA5E9', FALSE, FALSE, TRUE, FALSE, FALSE, TRUE, $2)
            RETURNING id
            "#,
        )
        .bind(&del_role_code)
        .bind(sqlx::types::Json(&perms))
        .fetch_one(pool.as_ref())
        .await
        .expect("insert test role");

        let dummy_hash = hash_password("ClaveTemporalFicticia#2026").unwrap();
        let test_user_id = sqlx::query_scalar::<_, Uuid>(
            r#"
            INSERT INTO users (
                username, full_name, password_hash, role_id, all_bases, all_systems, is_active, must_change_password
            )
            VALUES ($1, 'Usuario Test Auditoria', $2, $3, FALSE, FALSE, TRUE, TRUE)
            RETURNING id
            "#,
        )
        .bind(&test_username)
        .bind(&dummy_hash)
        .bind(del_role_id)
        .fetch_one(pool.as_ref())
        .await
        .expect("insert test user");

        let caller = AuthenticatedUser {
            session_id: Uuid::new_v4(),
            user_id: test_user_id,
            username: test_username.clone(),
            full_name: "Usuario Test Auditoria".to_string(),
            role_id: del_role_id,
            role_code: del_role_code.clone(),
            role_name: "Rol Test Auditoria Self".to_string(),
            department: "ENSE".to_string(),
            hierarchy_rank: 80,
            can_view_security_module: false,
            can_manage_roles: false,
            can_manage_users: true,
            can_assign_bases: false,
            all_bases: false,
            allowed_base_ids: Vec::new(),
            all_systems: false,
            allowed_system_ids: Vec::new(),
            allowed_system_codes: Vec::new(),
            must_change_password: true,
            permissions: perms,
            resolved_flags: None,
        };

        // 1. Intento de auto-promocion a GERENCIA_ENSE + quitar must_change_password -> 403
        let res_escalate = update_user(
            State(Some(pool.clone())),
            Extension(caller.clone()),
            Path(test_user_id),
            Json(UpdateUserRequest {
                username: None,
                full_name: Some("Usuario Test Auditoria".to_string()),
                email: None,
                phone: None,
                job_title: None,
                department: None,
                new_password: None,
                role_id: Some(gerencia_id),
                all_bases: None,
                base_ids: None,
                all_systems: None,
                system_ids: None,
                is_active: None,
                must_change_password: Some(false),
            }),
        )
        .await;

        // 2. Intento de auto-asignarse all_bases = true -> 403
        let res_self_bases = update_user(
            State(Some(pool.clone())),
            Extension(caller.clone()),
            Path(test_user_id),
            Json(UpdateUserRequest {
                username: None,
                full_name: None,
                email: None,
                phone: None,
                job_title: None,
                department: None,
                new_password: None,
                role_id: None,
                all_bases: Some(true),
                base_ids: Some(vec![]),
                all_systems: None,
                system_ids: None,
                is_active: None,
                must_change_password: None,
            }),
        )
        .await;

        // 3. Edición legítima de perfil personal (sin tocar rol/alcance/clave) -> 200 OK
        let res_legit_profile = update_user(
            State(Some(pool.clone())),
            Extension(caller),
            Path(test_user_id),
            Json(UpdateUserRequest {
                username: None,
                full_name: Some("Nombre Actualizado Legitimo".to_string()),
                email: None,
                phone: Some("99990000".to_string()),
                job_title: None,
                department: None,
                new_password: None,
                role_id: Some(del_role_id),
                all_bases: Some(false),
                base_ids: Some(vec![]),
                all_systems: Some(false),
                system_ids: Some(vec![]),
                is_active: Some(true),
                must_change_password: Some(true),
            }),
        )
        .await;

        let _ = sqlx::query("DELETE FROM system_activity_logs WHERE actor_username = $1 OR target_label = $1")
            .bind(&test_username)
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(test_user_id)
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM roles WHERE id = $1")
            .bind(del_role_id)
            .execute(pool.as_ref())
            .await;

        assert!(
            matches!(res_escalate, Err((StatusCode::FORBIDDEN, _))),
            "La auto-promocion de rol debe rechazarse con 403 Forbidden: {:?}",
            res_escalate.err()
        );
        assert!(
            matches!(res_self_bases, Err((StatusCode::FORBIDDEN, _))),
            "Auto-ampliarse bases debe rechazarse con 403 Forbidden: {:?}",
            res_self_bases.err()
        );
        assert!(
            res_legit_profile.is_ok(),
            "Edicion legitima de perfil sin escalamiento debe seguir funcionando: {:?}",
            res_legit_profile.err()
        );
    }

    #[tokio::test]
    async fn enforces_base_system_scope_and_role_perms_across_users_crud() {
        let Some(pool) = crate::db::try_connect_test_pool().await else {
            return;
        };

        let tag = Uuid::new_v4().simple().to_string()[..6].to_uppercase();
        let mut created_bases: Vec<Uuid> = Vec::new();
        let mut bases = sqlx::query_scalar::<_, Uuid>("SELECT id FROM bases ORDER BY name ASC LIMIT 2")
            .fetch_all(pool.as_ref())
            .await
            .unwrap_or_default();
        while bases.len() < 2 {
            let idx = bases.len() + 1;
            let bid = sqlx::query_scalar::<_, Uuid>(
                "INSERT INTO bases (code, name, is_active) VALUES ($1, $2, TRUE) RETURNING id",
            )
            .bind(format!("UB{}_{}", idx, tag))
            .bind(format!("Base Test {} {}", idx, tag))
            .fetch_one(pool.as_ref())
            .await
            .expect("insert test base");
            bases.push(bid);
            created_bases.push(bid);
        }
        let b1 = bases[0];
        let b2 = bases[1];

        let role_low_code = "TESTBOLALOW".to_string();
        let role_highperm_code = "TESTBOLAHIGHPERM".to_string();
        let target_username = "TESTBOLATARGET".to_string();
        let new_username = "TESTBOLACREATED".to_string();

        let _ = sqlx::query("DELETE FROM users WHERE username IN ($1, $2)")
            .bind(&target_username)
            .bind(&new_username)
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM roles WHERE code IN ($1, $2)")
            .bind(&role_low_code)
            .bind(&role_highperm_code)
            .execute(pool.as_ref())
            .await;

        let perms_caller = normalized_permissions(80, &json!({ "can_view_dashboard": false }));
        let perms_extra = normalized_permissions(50, &json!({ "can_view_dashboard": true }));

        let r_low_id = sqlx::query_scalar::<_, Uuid>(
            r#"
            INSERT INTO roles (code, name, department, company_scope, hierarchy_rank, color_hex, permissions)
            VALUES ($1, 'Rol Bola Bajo', 'ENSE', 'Test', 30, '#0EA5E9', $2)
            RETURNING id
            "#,
        )
        .bind(&role_low_code)
        .bind(sqlx::types::Json(&perms_caller))
        .fetch_one(pool.as_ref())
        .await
        .expect("insert low role");

        let r_extra_id = sqlx::query_scalar::<_, Uuid>(
            r#"
            INSERT INTO roles (code, name, department, company_scope, hierarchy_rank, color_hex, permissions)
            VALUES ($1, 'Rol Bola Perm Extra', 'ENSE', 'Test', 50, '#0EA5E9', $2)
            RETURNING id
            "#,
        )
        .bind(&role_highperm_code)
        .bind(sqlx::types::Json(&perms_extra))
        .fetch_one(pool.as_ref())
        .await
        .expect("insert extra perm role");

        let dummy_hash = hash_password("ClaveFicticiaBola#2026").unwrap();
        let target_uid = sqlx::query_scalar::<_, Uuid>(
            r#"
            INSERT INTO users (username, full_name, password_hash, role_id, base_id, all_bases, all_systems, is_active)
            VALUES ($1, 'Usuario Base Dos', $2, $3, $4, FALSE, TRUE, TRUE)
            RETURNING id
            "#,
        )
        .bind(&target_username)
        .bind(&dummy_hash)
        .bind(r_low_id)
        .bind(b2)
        .fetch_one(pool.as_ref())
        .await
        .expect("insert target user");
        let _ = sqlx::query("INSERT INTO user_bases (user_id, base_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
            .bind(target_uid)
            .bind(b2)
            .execute(pool.as_ref())
            .await;

        let caller_base1 = AuthenticatedUser {
            session_id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            username: "TESTBOLACALLER".to_string(),
            full_name: "Jefe Base Uno".to_string(),
            role_id: Uuid::new_v4(),
            role_code: "TESTCALLER".to_string(),
            role_name: "Jefe Base Uno".to_string(),
            department: "ENSE".to_string(),
            hierarchy_rank: 80,
            can_view_security_module: false,
            can_manage_roles: false,
            can_manage_users: true,
            can_assign_bases: true,
            all_bases: false,
            allowed_base_ids: vec![b1],
            all_systems: true,
            allowed_system_ids: Vec::new(),
            allowed_system_codes: Vec::new(),
            must_change_password: false,
            permissions: perms_caller,
            resolved_flags: None,
        };

        // 1. list_users no debe exponer target_uid de base b2
        let listed = list_users(State(Some(pool.clone())), Extension(caller_base1.clone()))
            .await
            .expect("list_users")
            .0;
        let leaked_target = listed.iter().any(|u| u.id == target_uid);

        // 2. update_user sobre target_uid de base b2 debe fallar con 403
        let upd_res = update_user(
            State(Some(pool.clone())),
            Extension(caller_base1.clone()),
            Path(target_uid),
            Json(UpdateUserRequest {
                username: None,
                full_name: Some("Intento BOLA".to_string()),
                email: None,
                phone: None,
                job_title: None,
                department: None,
                new_password: None,
                role_id: None,
                all_bases: None,
                base_ids: None,
                all_systems: None,
                system_ids: None,
                is_active: None,
                must_change_password: None,
            }),
        )
        .await;

        // 3. delete_user sobre target_uid de base b2 debe fallar con 403
        let del_res = delete_user(
            State(Some(pool.clone())),
            Extension(caller_base1.clone()),
            Path(target_uid),
        )
        .await;

        // 4. create_user asignando rol con permiso can_view_dashboard que el caller no tiene -> 403
        let create_res = create_user(
            State(Some(pool.clone())),
            Extension(caller_base1),
            Json(CreateUserRequest {
                username: new_username.clone(),
                full_name: "Intento Perm Extra".to_string(),
                email: None,
                phone: None,
                job_title: None,
                department: None,
                password: "ClaveLargaFicticia#2026".to_string(),
                role_id: r_extra_id,
                all_bases: false,
                base_ids: vec![b1],
                all_systems: Some(true),
                system_ids: None,
                is_active: Some(true),
                must_change_password: Some(false),
            }),
        )
        .await;

        let _ = sqlx::query("DELETE FROM users WHERE id = $1 OR username = $2")
            .bind(target_uid)
            .bind(&new_username)
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM roles WHERE id IN ($1, $2)")
            .bind(r_low_id)
            .bind(r_extra_id)
            .execute(pool.as_ref())
            .await;
        for bid in created_bases {
            let _ = sqlx::query("DELETE FROM bases WHERE id = $1")
                .bind(bid)
                .execute(pool.as_ref())
                .await;
        }

        assert!(!leaked_target, "list_users no debe exponer usuarios de otras bases");
        assert!(matches!(upd_res, Err((StatusCode::FORBIDDEN, _))), "update_user BOLA debe dar 403");
        assert!(matches!(del_res, Err((StatusCode::FORBIDDEN, _))), "delete_user BOLA debe dar 403");
        assert!(matches!(create_res, Err((StatusCode::FORBIDDEN, _))), "create_user con permisos superiores debe dar 403");
    }
}
