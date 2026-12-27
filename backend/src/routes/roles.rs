use axum::{
    extract::{Path, State},
    http::StatusCode,
    Extension, Json,
};
use serde_json::{json, Value};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

use crate::auth::{normalized_permissions, AuthenticatedUser, MODULE_PERMISSION_KEYS};
use crate::models::{AccessLevel, CreateAccessLevelRequest, UpdateAccessLevelRequest};

fn require_global_roles_admin(auth_user: &AuthenticatedUser) -> Result<(), (StatusCode, String)> {
    if !auth_user.can_manage_roles {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes permiso para administrar niveles de acceso.".to_string(),
        ));
    }
    if !auth_user.all_bases || !auth_user.all_systems {
        return Err((
            StatusCode::FORBIDDEN,
            "Los niveles de acceso son globales: se requiere alcance completo de bases y sistemas."
                .to_string(),
        ));
    }
    Ok(())
}

fn normalize_role_code(code_opt: Option<&str>, name: &str) -> String {
    let source = code_opt
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(name);

    let mut out = String::new();
    let mut last_underscore = false;
    for ch in source.trim().chars() {
        let mapped = match ch {
            'á' | 'Á' => 'A',
            'é' | 'É' => 'E',
            'í' | 'Í' => 'I',
            'ó' | 'Ó' => 'O',
            'ú' | 'Ú' | 'ü' | 'Ü' => 'U',
            'ñ' | 'Ñ' => 'N',
            c if c.is_ascii_alphanumeric() => c.to_ascii_uppercase(),
            _ => '_',
        };
        if mapped == '_' {
            if !last_underscore && !out.is_empty() {
                out.push('_');
                last_underscore = true;
            }
        } else {
            out.push(mapped);
            last_underscore = false;
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        format!("NIVEL_{}", Uuid::new_v4().simple().to_string()[..6].to_uppercase())
    } else {
        trimmed.chars().take(48).collect()
    }
}

async fn fetch_role_by_id<'e, E: sqlx::PgExecutor<'e>>(
    exec: E,
    id: Uuid,
) -> Result<AccessLevel, (StatusCode, String)> {
    let mut role = sqlx::query_as::<_, AccessLevel>(
        r#"
        SELECT
            r.id,
            r.code,
            r.name,
            r.description,
            r.department,
            r.company_scope,
            r.hierarchy_rank,
            r.color_hex,
            r.can_view_security_module,
            r.can_manage_roles,
            r.can_manage_users,
            r.can_assign_bases,
            r.is_system,
            r.is_active,
            r.permissions,
            COALESCE((SELECT COUNT(*)::int8 FROM users u WHERE u.role_id = r.id), 0) AS users_count,
            r.created_at,
            r.updated_at
        FROM roles r
        WHERE r.id = $1
        "#,
    )
    .bind(id)
    .fetch_optional(exec)
    .await
    .map_err(|e| crate::errors::db_err("fetch_role_by_id", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Nivel de acceso no encontrado.".to_string()))?;

    role.permissions = normalized_permissions(role.hierarchy_rank, &role.permissions);
    Ok(role)
}

pub async fn list_roles(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<Vec<AccessLevel>>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    if !auth_user.can_view_security_module
        && !auth_user.can_manage_roles
        && !auth_user.can_manage_users
    {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes autorización para consultar niveles de acceso.".to_string(),
        ));
    }

    let mut rows = sqlx::query_as::<_, AccessLevel>(
        r#"
        SELECT
            r.id,
            r.code,
            r.name,
            r.description,
            r.department,
            r.company_scope,
            r.hierarchy_rank,
            r.color_hex,
            r.can_view_security_module,
            r.can_manage_roles,
            r.can_manage_users,
            r.can_assign_bases,
            r.is_system,
            r.is_active,
            r.permissions,
            COALESCE((SELECT COUNT(*)::int8 FROM users u WHERE u.role_id = r.id), 0) AS users_count,
            r.created_at,
            r.updated_at
        FROM roles r
        ORDER BY r.hierarchy_rank DESC, r.name ASC
        "#,
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("list_roles", e))?;

    for row in &mut rows {
        row.permissions = normalized_permissions(row.hierarchy_rank, &row.permissions);
    }

    Ok(Json(rows))
}

pub async fn create_role(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<CreateAccessLevelRequest>,
) -> Result<Json<AccessLevel>, (StatusCode, String)> {
    require_global_roles_admin(&auth_user)?;

    let pool = crate::db::require_pool(&pool)?;

    let name = payload.name.trim().to_string();
    if name.len() < 2 {
        return Err((
            StatusCode::BAD_REQUEST,
            "El nombre del nivel de acceso es obligatorio.".to_string(),
        ));
    }

    let rank = payload.hierarchy_rank;
    let can_view_sec = payload.can_view_security_module.unwrap_or(false);
    let can_manage_roles = payload.can_manage_roles.unwrap_or(false);
    let can_manage_users = payload.can_manage_users.unwrap_or(false);
    let can_assign_bases = payload.can_assign_bases.unwrap_or(false);

    let code = normalize_role_code(payload.code.as_deref(), &name);
    let department = payload
        .department
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("ENSE")
        .to_string();
    let company_scope = payload
        .company_scope
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Cablenet / ENSE")
        .to_string();
    let description = payload
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let color_hex = crate::db::sanitize_hex_color(payload.color_hex.as_deref(), "#0EA5E9");
    let is_active = payload.is_active.unwrap_or(true);
    let raw_perms = payload.permissions.unwrap_or_else(|| json!({}));
    auth_user.validate_role_grantable(
        &name,
        rank,
        can_view_sec,
        can_manage_roles,
        can_manage_users,
        can_assign_bases,
        &raw_perms,
    )?;
    let permissions = normalized_permissions(rank, &raw_perms);

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("create_role begin tx", e))?;

    let duplicate = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM roles WHERE UPPER(TRIM(code)) = $1 OR UPPER(TRIM(name)) = UPPER(TRIM($2))",
    )
    .bind(&code)
    .bind(&name)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("create_role check duplicate", e))?;

    if duplicate > 0 {
        return Err((
            StatusCode::CONFLICT,
            format!("Ya existe un nivel con el nombre '{}' o código '{}'.", name, code),
        ));
    }

    let id = sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO roles (
            code, name, description, department, company_scope, hierarchy_rank, color_hex,
            can_view_security_module, can_manage_roles, can_manage_users, can_assign_bases,
            is_system, is_active, permissions
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, FALSE, $12, $13)
        RETURNING id
        "#,
    )
    .bind(&code)
    .bind(&name)
    .bind(&description)
    .bind(&department)
    .bind(&company_scope)
    .bind(rank)
    .bind(&color_hex)
    .bind(can_view_sec)
    .bind(can_manage_roles)
    .bind(can_manage_users)
    .bind(can_assign_bases)
    .bind(is_active)
    .bind(sqlx::types::Json(permissions))
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err_with_conflict("create_role", "Ya existe un nivel con ese nombre o código", e))?;

    let created = fetch_role_by_id(&mut *tx, id).await?;
    let title = format!("Nivel de Acceso Creado: {}", created.name);
    let details = format!("Código: {} · Rango Jerárquico: {}", created.code, created.hierarchy_rank);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "SEGURIDAD",
            action_type: "NIVEL_CREADO",
            title: &title,
            details: Some(&details),
            target_label: Some(&created.name),
            after_data: serde_json::to_value(&created).ok(),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("create_role commit", e))?;
    Ok(Json(created))
}

pub async fn update_role(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<UpdateAccessLevelRequest>,
) -> Result<Json<AccessLevel>, (StatusCode, String)> {
    require_global_roles_admin(&auth_user)?;

    let pool = crate::db::require_pool(&pool)?;

    let current = fetch_role_by_id(pool.as_ref(), id).await?;

    if !auth_user.can_admin_rank(current.hierarchy_rank) {
        return Err((
            StatusCode::FORBIDDEN,
            format!(
                "Jerarquía estricta: no puedes modificar el nivel '{}' (rango {}).",
                current.name, current.hierarchy_rank
            ),
        ));
    }

    let new_name = payload
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| current.name.clone());

    let new_code = if let Some(ref c) = payload.code {
        if current.is_system {
            current.code.clone()
        } else {
            normalize_role_code(Some(c), &new_name)
        }
    } else {
        current.code.clone()
    };

    let new_rank = payload.hierarchy_rank.unwrap_or(current.hierarchy_rank);
    let new_view_sec = payload
        .can_view_security_module
        .unwrap_or(current.can_view_security_module);
    let new_manage_roles = payload.can_manage_roles.unwrap_or(current.can_manage_roles);
    let new_manage_users = payload.can_manage_users.unwrap_or(current.can_manage_users);
    let new_assign_bases = payload.can_assign_bases.unwrap_or(current.can_assign_bases);
    let new_active = payload.is_active.unwrap_or(current.is_active);

    if current.is_system
        && (!new_active
            || !new_view_sec
            || !new_manage_roles
            || !new_manage_users
            || !new_assign_bases
            || new_rank < 100)
        {
            return Err((
                StatusCode::BAD_REQUEST,
                "El nivel principal Gerente de ENSE no puede desactivarse, bajar de rango ni perder control administrativo para evitar bloqueo del sistema."
                    .to_string(),
            ));
        }

    let new_department = payload
        .department
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| current.department.clone());

    let new_company_scope = payload
        .company_scope
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| current.company_scope.clone());

    let new_description = match payload.description {
        Some(ref d) => {
            let clean = d.trim();
            if clean.is_empty() {
                None
            } else {
                Some(clean.to_string())
            }
        }
        None => current.description.clone(),
    };

    let new_color = crate::db::sanitize_hex_color(payload.color_hex.as_deref(), &current.color_hex);
    let raw_merged = match payload.permissions {
        Some(ref incoming) => {
            let mut base = normalized_permissions(new_rank, &current.permissions);
            if let (Some(base_obj), Some(inc_obj)) = (base.as_object_mut(), incoming.as_object()) {
                for (k, v) in inc_obj {
                    base_obj.insert(k.clone(), v.clone());
                }
            }
            base
        }
        None => normalized_permissions(new_rank, &current.permissions),
    };
    auth_user.validate_role_grantable(
        &new_name,
        new_rank,
        new_view_sec,
        new_manage_roles,
        new_manage_users,
        new_assign_bases,
        &raw_merged,
    )?;
    let merged_perms = normalized_permissions(new_rank, &raw_merged);
    let new_permissions: Value = if current.is_system {
        let mut pinned = merged_perms;
        if let Some(obj) = pinned.as_object_mut() {
            for &k in MODULE_PERMISSION_KEYS {
                obj.insert(k.to_string(), Value::Bool(true));
            }
        }
        pinned
    } else {
        merged_perms
    };

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("update_role begin tx", e))?;

    let duplicate = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM roles WHERE id <> $1 AND (UPPER(TRIM(code)) = $2 OR UPPER(TRIM(name)) = UPPER(TRIM($3)))",
    )
    .bind(id)
    .bind(&new_code)
    .bind(&new_name)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("update_role check duplicate", e))?;

    if duplicate > 0 {
        return Err((
            StatusCode::CONFLICT,
            format!("Ya existe otro nivel llamado '{}' o con código '{}'.", new_name, new_code),
        ));
    }

    sqlx::query(
        r#"
        UPDATE roles
        SET
            code = $1,
            name = $2,
            description = $3,
            department = $4,
            company_scope = $5,
            hierarchy_rank = $6,
            color_hex = $7,
            can_view_security_module = $8,
            can_manage_roles = $9,
            can_manage_users = $10,
            can_assign_bases = $11,
            is_active = $12,
            permissions = $13,
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $14
        "#,
    )
    .bind(&new_code)
    .bind(&new_name)
    .bind(&new_description)
    .bind(&new_department)
    .bind(&new_company_scope)
    .bind(new_rank)
    .bind(&new_color)
    .bind(new_view_sec)
    .bind(new_manage_roles)
    .bind(new_manage_users)
    .bind(new_assign_bases)
    .bind(new_active)
    .bind(sqlx::types::Json(&new_permissions))
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err_with_conflict("update_role", "Ya existe otro nivel con ese nombre o código", e))?;

    let privileges_changed = !new_active
        || new_rank != current.hierarchy_rank
        || new_view_sec != current.can_view_security_module
        || new_manage_roles != current.can_manage_roles
        || new_manage_users != current.can_manage_users
        || new_assign_bases != current.can_assign_bases
        || new_permissions != current.permissions;

    // Si el nivel fue desactivado o cambiaron sus privilegios/permisos/rango, revocar sesiones activas
    if privileges_changed {
        if !new_active {
            sqlx::query(
                "DELETE FROM user_sessions WHERE user_id IN (SELECT id FROM users WHERE role_id = $1)",
            )
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("update_role revoke sessions", e))?;
        } else {
            sqlx::query(
                "DELETE FROM user_sessions WHERE user_id IN (SELECT id FROM users WHERE role_id = $1) AND id <> $2",
            )
            .bind(id)
            .bind(auth_user.session_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("update_role revoke other sessions", e))?;
        }
    }

    let updated = fetch_role_by_id(&mut *tx, id).await?;
    let title = format!("Nivel de Acceso Actualizado: {}", updated.name);
    let details = format!(
        "Código: {} · Rango: {} · Activo: {}",
        updated.code, updated.hierarchy_rank, if updated.is_active { "Sí" } else { "No" }
    );
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "SEGURIDAD",
            action_type: "NIVEL_EDITADO",
            title: &title,
            details: Some(&details),
            target_label: Some(&updated.name),
            before_data: serde_json::to_value(&current).ok(),
            after_data: serde_json::to_value(&updated).ok(),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("update_role commit", e))?;
    Ok(Json(updated))
}

pub async fn delete_role(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, (StatusCode, String)> {
    require_global_roles_admin(&auth_user)?;

    let pool = crate::db::require_pool(&pool)?;

    let target = fetch_role_by_id(pool.as_ref(), id).await?;

    if target.is_system {
        return Err((
            StatusCode::BAD_REQUEST,
            "No se puede eliminar el nivel principal protegido del sistema.".to_string(),
        ));
    }

    if !auth_user.can_admin_rank(target.hierarchy_rank) {
        return Err((
            StatusCode::FORBIDDEN,
            "No puedes eliminar un nivel igual o superior al tuyo.".to_string(),
        ));
    }

    if target.users_count > 0 {
        return Err((
            StatusCode::CONFLICT,
            format!(
                "No se puede eliminar '{}': tiene {} usuario(s) asignado(s). Reasígnalos primero.",
                target.name, target.users_count
            ),
        ));
    }

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("delete_role begin tx", e))?;

    let res = sqlx::query("DELETE FROM roles WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_role", e))?;

    if res.rows_affected() == 0 {
        return Err((StatusCode::NOT_FOUND, "Nivel de acceso no encontrado.".to_string()));
    }

    let title = format!("Nivel de Acceso Eliminado: {}", target.name);
    let details = format!("Código: {} · Rango Jerárquico: {}", target.code, target.hierarchy_rank);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "SEGURIDAD",
            action_type: "NIVEL_ELIMINADO",
            title: &title,
            details: Some(&details),
            target_label: Some(&target.name),
            before_data: serde_json::to_value(&target).ok(),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("delete_role commit", e))?;

    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::hash_password;

    #[tokio::test]
    async fn blocks_scoped_user_from_managing_global_roles() {
        let scoped_admin = AuthenticatedUser {
            session_id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            username: "SCOPEDADMIN".to_string(),
            full_name: "Scoped Admin".to_string(),
            role_id: Uuid::new_v4(),
            role_code: "TEST".to_string(),
            role_name: "Test".to_string(),
            department: "ENSE".to_string(),
            hierarchy_rank: 90,
            can_view_security_module: true,
            can_manage_roles: true,
            can_manage_users: true,
            can_assign_bases: true,
            all_bases: false,
            allowed_base_ids: vec![Uuid::new_v4()],
            all_systems: true,
            allowed_system_ids: Vec::new(),
            allowed_system_codes: Vec::new(),
            must_change_password: false,
            permissions: normalized_permissions(90, &json!({})),
            resolved_flags: None,
        };

        let res = create_role(
            State(None),
            Extension(scoped_admin),
            Json(CreateAccessLevelRequest {
                code: Some("TESTSCOPEDROLE".to_string()),
                name: "Test Scoped".to_string(),
                description: None,
                department: None,
                company_scope: None,
                hierarchy_rank: 20,
                color_hex: None,
                can_view_security_module: Some(false),
                can_manage_roles: Some(false),
                can_manage_users: Some(false),
                can_assign_bases: Some(false),
                is_active: Some(true),
                permissions: None,
            }),
        )
        .await;
        assert!(matches!(res, Err((StatusCode::FORBIDDEN, _))));
    }

    #[tokio::test]
    async fn revokes_sessions_when_role_permissions_change() {
        let Some(pool) = crate::db::try_connect_test_pool().await else {
            return;
        };

        let role_code = "TESTROLESESSREVOKE".to_string();
        let test_user = "TESTROLESESSUSER".to_string();
        let _ = sqlx::query("DELETE FROM users WHERE username = $1")
            .bind(&test_user)
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM roles WHERE code = $1")
            .bind(&role_code)
            .execute(pool.as_ref())
            .await;

        let init_perms = normalized_permissions(40, &json!({ "can_view_import": true }));
        let role_id = sqlx::query_scalar::<_, Uuid>(
            r#"
            INSERT INTO roles (code, name, department, company_scope, hierarchy_rank, color_hex, permissions)
            VALUES ($1, 'Rol Sesion Test', 'ENSE', 'Test', 40, '#0EA5E9', $2)
            RETURNING id
            "#,
        )
        .bind(&role_code)
        .bind(sqlx::types::Json(&init_perms))
        .fetch_one(pool.as_ref())
        .await
        .expect("insert test role");

        let p_hash = hash_password("ClaveTestSesion#2026").unwrap();
        let uid = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems) VALUES ($1, 'Usuario Sesion Test', $2, $3, TRUE, TRUE) RETURNING id",
        )
        .bind(&test_user)
        .bind(&p_hash)
        .bind(role_id)
        .fetch_one(pool.as_ref())
        .await
        .expect("insert user");

        let _ = sqlx::query("DELETE FROM users WHERE username = 'GERENTEUNIT'")
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM roles WHERE code = 'GERENTEUNIT_ROLE'")
            .execute(pool.as_ref())
            .await;

        let gerente_perms = normalized_permissions(100, &json!({}));
        let gerente_role_id = sqlx::query_scalar::<_, Uuid>(
            r#"
            INSERT INTO roles (
                code, name, department, company_scope, hierarchy_rank, color_hex,
                can_view_security_module, can_manage_roles, can_manage_users, can_assign_bases, permissions
            )
            VALUES ('GERENTEUNIT_ROLE', 'Gerente Unit Role', 'ENSE', 'Test', 100, '#10B981', TRUE, TRUE, TRUE, TRUE, $1)
            RETURNING id
            "#,
        )
        .bind(sqlx::types::Json(&gerente_perms))
        .fetch_one(pool.as_ref())
        .await
        .expect("insert gerente test role");

        let gerente_uid = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO users (username, full_name, password_hash, role_id, all_bases, all_systems) VALUES ('GERENTEUNIT', 'Gerente Unit', $1, $2, TRUE, TRUE) RETURNING id",
        )
        .bind(&p_hash)
        .bind(gerente_role_id)
        .fetch_one(pool.as_ref())
        .await
        .expect("insert gerente user");

        let _ = crate::auth::create_user_session(pool.as_ref(), uid, Some("test-agent"))
            .await
            .expect("create session");

        let global_gerente = AuthenticatedUser {
            session_id: Uuid::new_v4(),
            user_id: gerente_uid,
            username: "GERENTEUNIT".to_string(),
            full_name: "Gerente Unit".to_string(),
            role_id: Uuid::new_v4(),
            role_code: "GERENCIA_ENSE".to_string(),
            role_name: "Gerente de ENSE".to_string(),
            department: "ENSE".to_string(),
            hierarchy_rank: 100,
            can_view_security_module: true,
            can_manage_roles: true,
            can_manage_users: true,
            can_assign_bases: true,
            all_bases: true,
            allowed_base_ids: Vec::new(),
            all_systems: true,
            allowed_system_ids: Vec::new(),
            allowed_system_codes: Vec::new(),
            must_change_password: false,
            permissions: normalized_permissions(100, &json!({})),
            resolved_flags: None,
        };

        let upd = update_role(
            State(Some(pool.clone())),
            Extension(global_gerente),
            Path(role_id),
            Json(UpdateAccessLevelRequest {
                code: None,
                name: None,
                description: None,
                department: None,
                company_scope: None,
                hierarchy_rank: None,
                color_hex: None,
                can_view_security_module: None,
                can_manage_roles: None,
                can_manage_users: None,
                can_assign_bases: None,
                is_active: None,
                permissions: Some(json!({ "can_view_import": false })),
            }),
        )
        .await;

        let remaining_sessions = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM user_sessions WHERE user_id = $1",
        )
        .bind(uid)
        .fetch_one(pool.as_ref())
        .await
        .unwrap_or(-1);

        let _ = sqlx::query("DELETE FROM system_activity_logs WHERE actor_username = 'GERENTEUNIT' AND target_label = 'Rol Sesion Test'")
            .execute(pool.as_ref())
            .await;
        let _ = sqlx::query("DELETE FROM users WHERE id IN ($1, $2)").bind(uid).bind(gerente_uid).execute(pool.as_ref()).await;
        let _ = sqlx::query("DELETE FROM roles WHERE id IN ($1, $2)").bind(role_id).bind(gerente_role_id).execute(pool.as_ref()).await;

        assert!(upd.is_ok(), "update_role debe funcionar para gerente global: {:?}", upd.err());
        assert_eq!(remaining_sessions, 0, "Cambiar permisos de rol debe revocar sesiones activas");
    }
}
