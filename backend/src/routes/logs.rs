use axum::{
    extract::{Query, State},
    http::StatusCode,
    Extension, Json,
};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

use crate::auth::{require_perm, AuthenticatedUser};
use crate::models::{
    SystemActivityLogItem, SystemLogActorOption, SystemLogModuleCount, SystemLogsPageResponse,
    SystemLogsQueryParams,
};

fn build_scope_sql(auth_user: &AuthenticatedUser) -> String {
    let base_clause = if auth_user.all_bases {
        String::new()
    } else if auth_user.allowed_base_ids.is_empty() {
        "AND FALSE".to_string()
    } else {
        let ids = auth_user
            .allowed_base_ids
            .iter()
            .map(|id| format!("'{}'::uuid", id))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "AND (l.base_id IN ({ids}) OR (l.base_id IS NULL AND (l.user_id = '{self_id}'::uuid OR EXISTS (SELECT 1 FROM user_bases ub WHERE ub.user_id = l.user_id AND ub.base_id IN ({ids})))))",
            ids = ids,
            self_id = auth_user.user_id
        )
    };

    let sys_clause = if auth_user.all_systems {
        String::new()
    } else if auth_user.allowed_system_codes.is_empty() {
        format!(
            "AND l.source_system IS NULL AND l.user_id = '{}'::uuid",
            auth_user.user_id
        )
    } else {
        let quoted = auth_user
            .allowed_system_codes
            .iter()
            .map(|c| format!("'{}'", c.trim().to_ascii_uppercase().replace('\'', "''")))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "AND (UPPER(TRIM(l.source_system)) IN ({quoted}) OR (l.source_system IS NULL AND (l.user_id = '{self_id}'::uuid OR EXISTS (SELECT 1 FROM user_systems us JOIN external_systems es ON es.id = us.system_id WHERE us.user_id = l.user_id AND UPPER(TRIM(es.code)) IN ({quoted})))))",
            quoted = quoted,
            self_id = auth_user.user_id
        )
    };

    format!("{} {}", base_clause, sys_clause)
}

pub async fn list_system_logs(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<SystemLogsQueryParams>,
) -> Result<Json<SystemLogsPageResponse>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_activity_logs",
        "No tienes permiso para ver los Logs de Actividad del Sistema.",
    )?;

    let pool = crate::db::require_pool(&pool)?;

    let scope_sql = build_scope_sql(&auth_user);

    let module_filter: Option<String> = params
        .module
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("ALL"))
        .map(|s| s.to_ascii_uppercase());

    let user_tokens = crate::routes::filters::parse_csv_items(
        params.user_ids.as_deref(),
        params.user_id.as_deref(),
        &["ALL", "TODOS"],
    );
    let user_mode = crate::routes::filters::normalize_filter_mode(params.user_mode.as_deref());
    let has_system_actor = user_tokens.iter().any(|t| t.eq_ignore_ascii_case("SYSTEM"));
    let mut user_uuids: Vec<Uuid> = Vec::new();
    for tok in &user_tokens {
        if tok.eq_ignore_ascii_case("SYSTEM") {
            continue;
        }
        let parsed = Uuid::parse_str(tok).map_err(|_| {
            (
                StatusCode::BAD_REQUEST,
                "Identificador de usuario inválido".to_string(),
            )
        })?;
        user_uuids.push(parsed);
    }

    let build_actor_and_base_clauses = |binds: &mut crate::db::DynBindList| -> (String, String) {
        let user_clause = match (has_system_actor, user_uuids.is_empty()) {
            (false, true) => String::new(),
            (true, true) => {
                if user_mode == "exclude" {
                    "AND l.user_id IS NOT NULL".to_string()
                } else {
                    "AND l.user_id IS NULL".to_string()
                }
            }
            (false, false) => {
                let ph = binds.push_uuid_vec(user_uuids.clone());
                if user_mode == "exclude" {
                    format!("AND (l.user_id IS NULL OR NOT (l.user_id = ANY({ph}::uuid[])))")
                } else {
                    format!("AND l.user_id = ANY({ph}::uuid[])")
                }
            }
            (true, false) => {
                let ph = binds.push_uuid_vec(user_uuids.clone());
                if user_mode == "exclude" {
                    format!("AND (l.user_id IS NOT NULL AND NOT (l.user_id = ANY({ph}::uuid[])))")
                } else {
                    format!("AND (l.user_id IS NULL OR l.user_id = ANY({ph}::uuid[]))")
                }
            }
        };

        let base_clause = crate::routes::filters::build_uuid_list_clause(
            binds,
            "l.base_id",
            true,
            params.bases.as_deref(),
            params.base_id,
            params.base_mode.as_deref(),
        );
        (user_clause, base_clause)
    };

    let action_filter: Option<String> = params
        .action_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("ALL"))
        .map(|s| s.to_ascii_uppercase());

    let search_pattern: Option<String> = params
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", crate::db::escape_ilike_pattern(s)));

    let page = params.page.unwrap_or(1).max(1);
    let limit = params.limit.unwrap_or(50).clamp(1, 200);
    let offset = page.saturating_sub(1).saturating_mul(limit);

    let make_filter_where = |user_clause: &str, base_clause: &str| {
        format!(
            r#"
        WHERE TRUE
          {scope_sql}
          {user_clause}
          {base_clause}
          AND ($1::text IS NULL OR l.module = $1)
          AND ($2::text IS NULL OR l.action_type = $2)
          AND ($3::date IS NULL OR l.created_at >= ($3::date::timestamp AT TIME ZONE 'America/Tegucigalpa'))
          AND ($4::date IS NULL OR l.created_at < (($4::date + INTERVAL '1 day')::timestamp AT TIME ZONE 'America/Tegucigalpa'))
          AND (
                $5::text IS NULL
             OR l.title ILIKE $5 ESCAPE '\'
             OR COALESCE(l.details, '') ILIKE $5 ESCAPE '\'
             OR COALESCE(l.actor_full_name, '') ILIKE $5 ESCAPE '\'
             OR COALESCE(l.actor_username, '') ILIKE $5 ESCAPE '\'
             OR COALESCE(l.customer_code, '') ILIKE $5 ESCAPE '\'
             OR COALESCE(l.order_sequential, '') ILIKE $5 ESCAPE '\'
             OR COALESCE(l.target_label, '') ILIKE $5 ESCAPE '\'
             OR l.action_type ILIKE $5 ESCAPE '\'
          )
        "#,
        )
    };

    let mut total_binds = crate::db::DynBindList::starting_at(6);
    let (total_user_clause, total_base_clause) = build_actor_and_base_clauses(&mut total_binds);
    let total_filter_where = make_filter_where(&total_user_clause, &total_base_clause);
    let total_sql = format!(
        "SELECT COUNT(*) FROM system_activity_logs l {}",
        total_filter_where
    );
    let total = crate::db::apply_dyn_binds_scalar(
        sqlx::query_scalar::<_, i64>(&total_sql)
            .bind(&module_filter)
            .bind(&action_filter)
            .bind(params.date_from)
            .bind(params.date_to)
            .bind(&search_pattern),
        total_binds.values(),
    )
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("logs_count", e))?;

    let mut rows_binds = crate::db::DynBindList::starting_at(8);
    let (rows_user_clause, rows_base_clause) = build_actor_and_base_clauses(&mut rows_binds);
    let rows_filter_where = make_filter_where(&rows_user_clause, &rows_base_clause);
    let rows_sql = format!(
        r#"
        SELECT
            l.id,
            l.user_id,
            l.actor_username,
            l.actor_full_name,
            l.actor_role_name,
            l.module,
            l.action_type,
            l.title,
            l.details,
            l.work_order_id,
            l.customer_code,
            l.order_sequential,
            l.base_id,
            b.name AS base_name,
            l.source_system,
            l.target_label,
            l.outcome,
            l.correlation_id,
            l.before_data,
            l.after_data,
            l.created_at
        FROM system_activity_logs l
        LEFT JOIN bases b ON b.id = l.base_id
        {}
        ORDER BY l.created_at DESC
        LIMIT $6 OFFSET $7
        "#,
        rows_filter_where
    );

    let logs = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, SystemActivityLogItem>(&rows_sql)
            .bind(&module_filter)
            .bind(&action_filter)
            .bind(params.date_from)
            .bind(params.date_to)
            .bind(&search_pattern)
            .bind(limit)
            .bind(offset),
        rows_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("logs_list", e))?;

    let today_sql = format!(
        r#"
        SELECT COUNT(*)
        FROM system_activity_logs l
        WHERE l.created_at >= ((CURRENT_TIMESTAMP AT TIME ZONE 'America/Tegucigalpa')::date::timestamp AT TIME ZONE 'America/Tegucigalpa')
          AND l.created_at < (((CURRENT_TIMESTAMP AT TIME ZONE 'America/Tegucigalpa')::date + INTERVAL '1 day')::timestamp AT TIME ZONE 'America/Tegucigalpa')
          {}
        "#,
        scope_sql
    );
    let today_count = sqlx::query_scalar::<_, i64>(&today_sql)
        .fetch_one(pool.as_ref())
        .await
        .unwrap_or(0);

    let mut mod_binds = crate::db::DynBindList::starting_at(4);
    let (mod_user_clause, mod_base_clause) = build_actor_and_base_clauses(&mut mod_binds);
    let module_counts_sql = format!(
        r#"
        SELECT l.module, COUNT(*) AS count
        FROM system_activity_logs l
        WHERE TRUE
          {scope_sql}
          {mod_user_clause}
          {mod_base_clause}
          AND ($1::date IS NULL OR l.created_at >= ($1::date::timestamp AT TIME ZONE 'America/Tegucigalpa'))
          AND ($2::date IS NULL OR l.created_at < (($2::date + INTERVAL '1 day')::timestamp AT TIME ZONE 'America/Tegucigalpa'))
          AND (
                $3::text IS NULL
             OR l.title ILIKE $3 ESCAPE '\'
             OR COALESCE(l.details, '') ILIKE $3 ESCAPE '\'
             OR COALESCE(l.actor_full_name, '') ILIKE $3 ESCAPE '\'
             OR COALESCE(l.actor_username, '') ILIKE $3 ESCAPE '\'
             OR COALESCE(l.customer_code, '') ILIKE $3 ESCAPE '\'
             OR COALESCE(l.order_sequential, '') ILIKE $3 ESCAPE '\'
             OR COALESCE(l.target_label, '') ILIKE $3 ESCAPE '\'
          )
        GROUP BY l.module
        ORDER BY count DESC
        "#,
    );
    let module_counts = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, SystemLogModuleCount>(&module_counts_sql)
            .bind(params.date_from)
            .bind(params.date_to)
            .bind(&search_pattern),
        mod_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .unwrap_or_default();

    let actors_sql = format!(
        r#"
        SELECT
            u.id,
            u.username,
            u.full_name,
            r.name AS role_name,
            COUNT(l.id) AS events_count
        FROM users u
        LEFT JOIN roles r ON r.id = u.role_id
        LEFT JOIN system_activity_logs l ON l.user_id = u.id {scope_sql}
        WHERE u.is_active = TRUE OR l.id IS NOT NULL
        GROUP BY u.id, u.username, u.full_name, r.name
        HAVING (
            ($3::boolean AND $4::boolean)
            OR u.id = $1
            OR COUNT(l.id) > 0
            OR (
                ($3::boolean OR EXISTS (SELECT 1 FROM user_bases ub WHERE ub.user_id = u.id AND ub.base_id = ANY($2)))
                AND ($4::boolean OR EXISTS (
                    SELECT 1 FROM user_systems us
                    JOIN external_systems es ON es.id = us.system_id
                    WHERE us.user_id = u.id AND UPPER(TRIM(es.code)) = ANY($5)
                ))
            )
        )
        ORDER BY events_count DESC, u.full_name ASC
        "#
    );
    let allowed_sys_upper: Vec<String> = auth_user
        .allowed_system_codes
        .iter()
        .map(|s| s.trim().to_ascii_uppercase())
        .collect();
    let actors = sqlx::query_as::<_, SystemLogActorOption>(&actors_sql)
        .bind(auth_user.user_id)
        .bind(&auth_user.allowed_base_ids)
        .bind(auth_user.all_bases)
        .bind(auth_user.all_systems)
        .bind(&allowed_sys_upper)
        .fetch_all(pool.as_ref())
        .await
        .unwrap_or_default();

    Ok(Json(SystemLogsPageResponse {
        logs,
        total,
        page,
        limit,
        today_count,
        module_counts,
        actors,
    }))
}
