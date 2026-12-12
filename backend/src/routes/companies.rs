use axum::{
    extract::{Path, State},
    http::StatusCode,
    Extension, Json,
};
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

use crate::auth::{require_global_scope, require_perm, AuthenticatedUser};

use crate::models::{
    Company, ContractorCategoryLimit, ContractorCategoryLimitInput, ContractorQuotaGroup,
    ContractorQuotaGroupInput, CreateCompanyRequest, UpdateCompanyRulesRequest,
};

#[derive(sqlx::FromRow)]
struct CompanyRow {
    id: Uuid,
    name: String,
    is_active: bool,
    technicians_count: i64,
    allow_mixed_categories: bool,
    allow_mct_exceptions: bool,
    default_daily_limit: Option<i32>,
    warranty_category_codes: Vec<String>,
    created_at: DateTime<Utc>,
}

async fn load_limits_map<'e, E: sqlx::PgExecutor<'e>>(
    exec: E,
    contractor_id: Option<Uuid>,
) -> Result<HashMap<Uuid, Vec<ContractorCategoryLimit>>, (StatusCode, String)> {
    let rows = sqlx::query_as::<_, ContractorCategoryLimit>(
        r#"
        SELECT
            ccl.id,
            ccl.contractor_id,
            ccl.category_code,
            COALESCE(os.name, ccl.category_code) AS category_name,
            ccl.daily_max_orders
        FROM contractor_category_limits ccl
        LEFT JOIN operation_subcategories os ON UPPER(TRIM(os.code)) = UPPER(TRIM(ccl.category_code))
        WHERE ($1::uuid IS NULL OR ccl.contractor_id = $1)
        ORDER BY COALESCE(os.name, ccl.category_code) ASC
        "#,
    )
    .bind(contractor_id)
    .fetch_all(exec)
    .await
    .map_err(|e| crate::errors::db_err("load_limits_map", e))?;

    let mut map: HashMap<Uuid, Vec<ContractorCategoryLimit>> = HashMap::new();
    for r in rows {
        map.entry(r.contractor_id).or_default().push(r);
    }
    Ok(map)
}

pub fn resolve_quota_group_for_category<'a>(
    category_code: &str,
    groups: &'a [ContractorQuotaGroup],
) -> Option<&'a ContractorQuotaGroup> {
    let norm = category_code.trim().to_uppercase();
    if norm.is_empty() || norm == "SIN_CATEGORIA" {
        return groups.iter().find(|g| g.is_catch_all);
    }
    if let Some(exact) = groups
        .iter()
        .find(|g| g.category_codes.iter().any(|c| c.trim().to_uppercase() == norm))
    {
        return Some(exact);
    }
    groups.iter().find(|g| g.is_catch_all)
}

async fn load_quota_groups_map_exec<'e, E: sqlx::PgExecutor<'e>>(
    exec: E,
    contractor_id: Option<Uuid>,
) -> Result<HashMap<Uuid, Vec<ContractorQuotaGroup>>, (StatusCode, String)> {
    let rows = sqlx::query_as::<_, ContractorQuotaGroup>(
        r#"
        SELECT
            id,
            contractor_id,
            code,
            name,
            daily_max_orders,
            category_codes,
            is_catch_all,
            sort_order
        FROM contractor_quota_groups
        WHERE ($1::uuid IS NULL OR contractor_id = $1)
        ORDER BY sort_order ASC, name ASC
        "#,
    )
    .bind(contractor_id)
    .fetch_all(exec)
    .await
    .map_err(|e| crate::errors::db_err("load_quota_groups_map", e))?;

    let mut map: HashMap<Uuid, Vec<ContractorQuotaGroup>> = HashMap::new();
    for r in rows {
        map.entry(r.contractor_id).or_default().push(r);
    }
    Ok(map)
}

pub async fn load_quota_groups_map(
    pool: &PgPool,
    contractor_id: Option<Uuid>,
) -> Result<HashMap<Uuid, Vec<ContractorQuotaGroup>>, (StatusCode, String)> {
    load_quota_groups_map_exec(pool, contractor_id).await
}

async fn upsert_category_limits(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    contractor_id: Uuid,
    limits: &[ContractorCategoryLimitInput],
) -> Result<(), (StatusCode, String)> {
    sqlx::query("DELETE FROM contractor_category_limits WHERE contractor_id = $1")
        .bind(contractor_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("upsert_category_limits clear", e))?;

    for item in limits {
        let code = item.category_code.trim().to_uppercase();
        if code.is_empty() || item.daily_max_orders <= 0 {
            continue;
        }
        sqlx::query(
            r#"
            INSERT INTO contractor_category_limits (contractor_id, category_code, daily_max_orders)
            VALUES ($1, $2, $3)
            ON CONFLICT (contractor_id, category_code)
            DO UPDATE SET daily_max_orders = EXCLUDED.daily_max_orders, updated_at = CURRENT_TIMESTAMP
            "#,
        )
        .bind(contractor_id)
        .bind(&code)
        .bind(item.daily_max_orders)
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("upsert_category_limits insert", e))?;
    }
    Ok(())
}

fn slugify_group_code(name: &str, idx: usize) -> String {
    let clean: String = name
        .trim()
        .to_uppercase()
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect();
    let trimmed = clean.trim_matches('_');
    if trimmed.is_empty() {
        format!("GRUPO_{}", idx + 1)
    } else {
        trimmed.chars().take(72).collect()
    }
}

async fn upsert_quota_groups(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    contractor_id: Uuid,
    groups: &[ContractorQuotaGroupInput],
) -> Result<(), (StatusCode, String)> {
    sqlx::query("DELETE FROM contractor_quota_groups WHERE contractor_id = $1")
        .bind(contractor_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("upsert_quota_groups clear", e))?;

    let mut used_codes = std::collections::HashSet::new();
    for (idx, g) in groups.iter().enumerate() {
        let name = g.name.trim();
        if name.is_empty() || g.daily_max_orders <= 0 {
            continue;
        }
        let mut code = g
            .code
            .as_deref()
            .map(|c| c.trim().to_uppercase())
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| slugify_group_code(name, idx));
        if used_codes.contains(&code) {
            code = format!("{}_{}", code, idx + 1);
        }
        used_codes.insert(code.clone());

        let cats: Vec<String> = g
            .category_codes
            .iter()
            .map(|c| c.trim().to_uppercase())
            .filter(|c| !c.is_empty())
            .collect();

        sqlx::query(
            r#"
            INSERT INTO contractor_quota_groups (
                contractor_id, code, name, daily_max_orders, category_codes, is_catch_all, sort_order
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7)
            "#,
        )
        .bind(contractor_id)
        .bind(&code)
        .bind(name)
        .bind(g.daily_max_orders)
        .bind(&cats)
        .bind(g.is_catch_all)
        .bind(g.sort_order.unwrap_or(idx as i32 + 1))
        .execute(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("upsert_quota_groups insert", e))?;
    }
    Ok(())
}

async fn fetch_single_company_conn(
    conn: &mut sqlx::PgConnection,
    id: Uuid,
) -> Result<Company, (StatusCode, String)> {
    let row = sqlx::query_as::<_, CompanyRow>(
        r#"
        SELECT 
            c.id,
            c.name,
            c.is_active,
            COALESCE(
                (SELECT COUNT(*) FROM technicians t WHERE t.contractor_id = c.id AND t.is_active = TRUE),
                0
            ) AS technicians_count,
            c.allow_mixed_categories,
            c.allow_mct_exceptions,
            c.default_daily_limit,
            COALESCE(c.warranty_category_codes, '{}') AS warranty_category_codes,
            c.created_at
        FROM contractors c
        WHERE c.id = $1
        "#,
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(|e| crate::errors::db_err("fetch_single_company", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Empresa no encontrada".to_string()))?;

    let mut limits_map = load_limits_map(&mut *conn, Some(id)).await?;
    let mut groups_map = load_quota_groups_map_exec(&mut *conn, Some(id)).await?;
    Ok(Company {
        id: row.id,
        name: row.name,
        is_active: row.is_active,
        technicians_count: row.technicians_count,
        allow_mixed_categories: row.allow_mixed_categories,
        allow_mct_exceptions: row.allow_mct_exceptions,
        default_daily_limit: row.default_daily_limit,
        warranty_category_codes: row.warranty_category_codes,
        category_limits: limits_map.remove(&row.id).unwrap_or_default(),
        quota_groups: groups_map.remove(&row.id).unwrap_or_default(),
        created_at: row.created_at,
    })
}

pub async fn list_companies(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<Vec<Company>>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    let tech_scope = auth_user.sql_base_scope_clause("t.base_id");
    let query_str = format!(
        r#"
        SELECT 
            c.id,
            c.name,
            c.is_active,
            COALESCE(
                (SELECT COUNT(*) FROM technicians t WHERE t.contractor_id = c.id AND t.is_active = TRUE {}),
                0
            ) AS technicians_count,
            c.allow_mixed_categories,
            c.allow_mct_exceptions,
            c.default_daily_limit,
            COALESCE(c.warranty_category_codes, '{{}}') AS warranty_category_codes,
            c.created_at
        FROM contractors c
        WHERE c.is_active = TRUE
        ORDER BY c.name ASC
        "#,
        tech_scope
    );
    let rows = sqlx::query_as::<_, CompanyRow>(&query_str)
        .fetch_all(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("list_companies", e))?;

    let mut limits_map = load_limits_map(pool.as_ref(), None).await?;
    let mut groups_map = load_quota_groups_map(pool.as_ref(), None).await?;

    let companies = rows
        .into_iter()
        .map(|row| Company {
            id: row.id,
            name: row.name,
            is_active: row.is_active,
            technicians_count: row.technicians_count,
            allow_mixed_categories: row.allow_mixed_categories,
            allow_mct_exceptions: row.allow_mct_exceptions,
            default_daily_limit: row.default_daily_limit,
            warranty_category_codes: row.warranty_category_codes,
            category_limits: limits_map.remove(&row.id).unwrap_or_default(),
            quota_groups: groups_map.remove(&row.id).unwrap_or_default(),
            created_at: row.created_at,
        })
        .collect();

    Ok(Json(companies))
}

pub async fn create_company(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<CreateCompanyRequest>,
) -> Result<Json<Company>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_catalog_companies",
        "No tienes permiso para crear empresas en Catálogos Maestros.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo cuentas con alcance global en todas las bases y sistemas pueden administrar contratistas globales.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let name = payload.name.trim().to_string();
    if name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "El nombre de la empresa es obligatorio".to_string()));
    }

    let allow_mixed = payload.allow_mixed_categories.unwrap_or(true);
    let allow_exceptions = payload.allow_mct_exceptions.unwrap_or(true);
    let default_limit = payload.default_daily_limit.filter(|l| *l > 0);
    let warranty_cats: Vec<String> = payload
        .warranty_category_codes
        .unwrap_or_default()
        .into_iter()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .collect();

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("create_company begin tx", e))?;

    let id = sqlx::query_scalar::<_, Uuid>(
        r#"
        INSERT INTO contractors (
            name, is_active, allow_mixed_categories, allow_mct_exceptions, default_daily_limit, warranty_category_codes
        )
        VALUES ($1, TRUE, $2, $3, $4, $5)
        ON CONFLICT (name) DO UPDATE SET
            is_active = TRUE,
            allow_mixed_categories = EXCLUDED.allow_mixed_categories,
            allow_mct_exceptions = EXCLUDED.allow_mct_exceptions,
            default_daily_limit = EXCLUDED.default_daily_limit,
            warranty_category_codes = EXCLUDED.warranty_category_codes
        RETURNING id
        "#,
    )
    .bind(&name)
    .bind(allow_mixed)
    .bind(allow_exceptions)
    .bind(default_limit)
    .bind(&warranty_cats)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err_with_conflict("create_company insert", "Ya existe una empresa con ese nombre", e))?;

    if let Some(ref limits) = payload.category_limits {
        upsert_category_limits(&mut tx, id, limits).await?;
    }
    if let Some(ref groups) = payload.quota_groups {
        upsert_quota_groups(&mut tx, id, groups).await?;
    }

    let company = fetch_single_company_conn(&mut tx, id).await?;

    let details = format!("Se registró o actualizó la empresa '{}'.", company.name);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "CATALOGOS",
            action_type: "EMPRESA_CREADA",
            title: "Empresa / contratista registrada",
            details: Some(&details),
            target_label: Some(&company.name),
            after_data: serde_json::to_value(&company).ok(),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("create_company commit", e))?;

    Ok(Json(company))
}

pub async fn update_company_rules(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<UpdateCompanyRulesRequest>,
) -> Result<Json<Company>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_catalog_companies",
        "No tienes permiso para editar reglas de empresas en Catálogos Maestros.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo cuentas con alcance global en todas las bases y sistemas pueden modificar reglas globales de contratistas.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let default_limit = payload.default_daily_limit.filter(|l| *l > 0);
    let clean_name = payload
        .name
        .as_deref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let warranty_cats: Vec<String> = payload
        .warranty_category_codes
        .unwrap_or_default()
        .into_iter()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty())
        .collect();

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("update_company_rules begin tx", e))?;
    let before_company = fetch_single_company_conn(&mut tx, id).await.ok();

    let res = sqlx::query(
        r#"
        UPDATE contractors
        SET name = COALESCE($1, name),
            allow_mixed_categories = $2,
            allow_mct_exceptions = $3,
            default_daily_limit = $4,
            warranty_category_codes = $5
        WHERE id = $6
        "#,
    )
    .bind(clean_name)
    .bind(payload.allow_mixed_categories)
    .bind(payload.allow_mct_exceptions)
    .bind(default_limit)
    .bind(&warranty_cats)
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err_with_conflict("update_company_rules", "Ya existe una empresa con ese nombre", e))?;

    if res.rows_affected() == 0 {
        return Err((StatusCode::NOT_FOUND, "Empresa no encontrada".to_string()));
    }

    upsert_category_limits(&mut tx, id, &payload.category_limits).await?;
    if let Some(ref groups) = payload.quota_groups {
        upsert_quota_groups(&mut tx, id, groups).await?;
    }

    let company = fetch_single_company_conn(&mut tx, id).await?;

    let details = format!("Se actualizaron las reglas y cupos de la empresa '{}'.", company.name);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "CATALOGOS",
            action_type: "EMPRESA_EDITADA",
            title: "Reglas de empresa actualizadas",
            details: Some(&details),
            target_label: Some(&company.name),
            before_data: before_company.as_ref().and_then(|c| serde_json::to_value(c).ok()),
            after_data: serde_json::to_value(&company).ok(),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("update_company_rules commit", e))?;

    Ok(Json(company))
}

pub async fn delete_company(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    axum::extract::Path(id): axum::extract::Path<Uuid>,
) -> Result<StatusCode, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_catalog_companies",
        "No tienes permiso para eliminar empresas en Catálogos Maestros.",
    )?;
    require_global_scope(
        &auth_user,
        "Solo cuentas con alcance global en todas las bases y sistemas pueden eliminar contratistas globales.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("delete_company begin tx", e))?;

    let before_company = fetch_single_company_conn(&mut tx, id).await?;

    // Desvincular técnicos de esta empresa antes de borrar
    sqlx::query!("UPDATE technicians SET contractor_id = NULL WHERE contractor_id = $1", id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_company unlink technicians", e))?;

    // Eliminar la empresa
    sqlx::query!("DELETE FROM contractors WHERE id = $1", id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_company", e))?;

    let details = format!("Se eliminó la empresa '{}' y se desvincularon sus técnicos.", before_company.name);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "CATALOGOS",
            action_type: "EMPRESA_ELIMINADA",
            title: "Empresa / contratista eliminada",
            details: Some(&details),
            target_label: Some(&before_company.name),
            before_data: serde_json::to_value(&before_company).ok(),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("delete_company commit", e))?;

    Ok(StatusCode::NO_CONTENT)
}
