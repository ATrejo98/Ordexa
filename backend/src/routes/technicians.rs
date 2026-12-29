use axum::{
    body::Body,
    extract::{Path, Query, State},
    http::{header, HeaderValue, StatusCode},
    response::Response,
    Extension, Json,
};
use chrono::NaiveDate;
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::auth::{require_any_perm, require_governance_admin, require_perm, AuthenticatedUser};
use crate::routes::filters::{build_base_clause, build_uuid_list_clause};
use crate::models::{
    ContractorCategoryLimit, ContractorOpsSummary, CreateTechnicianRequest,
    ExportTechniciansQueryParams, GovernanceDeleteTechnicianRequest,
    GovernanceDeleteTechnicianResponse, JirehTechnicianMapping, JirehTechnicianMappingView,
    PriorOpenOrderHint, SaveJirehTechnicianMappingRequest, SetTechnicianActiveStatusRequest,
    SetTechnicianDailyRoleRequest, SyncTechJirehLinksResponse, Technician,
    TechnicianCategoryCount, TechnicianChecklistDependency, TechnicianDailyAvailability,
    TechnicianDailyAvailabilityQuery, TechnicianDailyDependency, TechnicianDependenciesReport,
    TechnicianDependencyOrder, TechnicianJirehMappingDependency, TechnicianOpsCard,
    TechnicianOpsCardRow, TechnicianOpsFilterParams, TechnicianOpsKpis,
    TechnicianOpsRealtimeResponse, TechnicianOrdersQueryParams, TechnicianRouteDependency,
    UpdateTechnicianRequest, WorkOrder,
};
use crate::services::export_security::{
    acquire_export_permit, map_blocking_export_result, ExportCancelGuard,
};
use crate::services::technicians_excel::{
    current_export_date_slug, render_technicians_catalog_workbook,
};

static TECH_CATALOG_EXCEL_SEMAPHORE: LazyLock<Arc<Semaphore>> =
    LazyLock::new(|| Arc::new(Semaphore::new(4)));

fn normalize_technician_crew_role(raw: Option<&str>) -> Result<String, (StatusCode, String)> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok("LIDER".to_string()),
        Some(v) => {
            let up = v.to_ascii_uppercase();
            if up == "LIDER" || up == "AUXILIAR" {
                Ok(up)
            } else {
                Err((
                    StatusCode::BAD_REQUEST,
                    "Rol de técnico inválido. Usa 'LIDER' o 'AUXILIAR'.".to_string(),
                ))
            }
        }
    }
}

#[derive(Debug, serde::Deserialize, Default)]
pub struct ListTechniciansQuery {
    pub include_assistants: Option<bool>,
    pub include_inactive: Option<bool>,
}

fn build_technician_wo_scope(auth_user: &AuthenticatedUser) -> String {
    format!(
        "{} {}",
        auth_user.sql_base_scope_clause("wo.base_id"),
        auth_user.sql_system_scope_clause("wo.source_system")
    )
}

/// Construye el `SELECT` de retorno tras actualizar un técnico reutilizando las subconsultas de conteo.
fn build_updated_technician_sql(updated_cte_sql: &str, auth_user: &AuthenticatedUser) -> String {
    let wo_scope = build_technician_wo_scope(auth_user);
    format!(
        r#"
        WITH updated AS (
            {updated_cte_sql}
        )
        SELECT 
            u.id, u.code, u.full_name, u.base_id, b.name AS base_name,
            u.contractor_id, c.name AS contractor_name, u.phone, u.is_active,
            u.crew_role,
            u.default_category_code,
            u.status_note,
            u.status_changed_at,
            COALESCE(u.status_changed_by_name, su.full_name) AS status_changed_by_name,
            COALESCE(
                (SELECT COUNT(*) 
                 FROM work_orders wo 
                 LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
                 WHERE (wo.scheduled_technician_id = u.id 
                        OR wo.jireh_official_tech IN (SELECT jtm.jireh_tech_name FROM jireh_technician_mappings jtm WHERE jtm.technician_id = u.id))
                   AND UPPER(COALESCE(wo.jireh_official_status, '')) NOT IN ('TERMINADO', 'FINALIZADO', 'REALIZADO', 'LIQUIDADO', 'ANULADO', 'CANCELADO')
                   AND (ms.is_final IS FALSE OR ms.is_final IS NULL)
                   {wo_scope}),
                0
            ) AS active_orders_count,
            COALESCE(
                (SELECT COUNT(*)
                 FROM work_orders wo
                 WHERE wo.scheduled_technician_id = u.id
                   AND NOT wo.is_excluded_from_ense
                   AND wo.resolved_tab = 'ABIERTA'
                   {wo_scope}),
                0
            ) AS scheduled_active_orders_count,
            COALESCE(
                (SELECT COUNT(*) 
                 FROM work_orders wo 
                 LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
                 WHERE (wo.scheduled_technician_id = u.id 
                        OR wo.jireh_official_tech IN (SELECT jtm.jireh_tech_name FROM jireh_technician_mappings jtm WHERE jtm.technician_id = u.id))
                   AND (UPPER(COALESCE(wo.jireh_official_status, '')) IN ('TERMINADO', 'FINALIZADO', 'REALIZADO', 'LIQUIDADO') OR ms.code = 'CERRADA_CONFIRMADA')
                   {wo_scope}),
                0
            ) AS completed_orders_count,
            COALESCE(
                (SELECT COUNT(*) 
                 FROM work_orders wo 
                 WHERE (wo.scheduled_technician_id = u.id 
                    OR wo.jireh_official_tech IN (SELECT jtm.jireh_tech_name FROM jireh_technician_mappings jtm WHERE jtm.technician_id = u.id))
                   {wo_scope}),
                0
            ) AS total_orders_count,
            u.created_at, u.updated_at
        FROM updated u
        LEFT JOIN bases b ON b.id = u.base_id
        LEFT JOIN contractors c ON c.id = u.contractor_id
        LEFT JOIN users su ON su.id = u.status_changed_by
        "#
    )
}

fn build_technicians_catalog_query_sql(
    wo_scope: &str,
    where_clauses: &str,
    order_by_sql: &str,
) -> String {
    format!(
        r#"
        WITH sched_agg AS (
            SELECT
                wo.scheduled_technician_id AS tech_id,
                COUNT(*) FILTER (
                    WHERE wo.resolved_tab = 'ABIERTA'
                      AND COALESCE(ms.is_final, FALSE) = FALSE
                )::BIGINT AS active_cnt,
                COUNT(*) FILTER (
                    WHERE wo.resolved_tab = 'ABIERTA'
                )::BIGINT AS scheduled_active_cnt,
                COUNT(*) FILTER (
                    WHERE wo.resolved_tab = 'EJECUTADA'
                       OR ms.code = 'CERRADA_CONFIRMADA'
                )::BIGINT AS completed_cnt,
                COUNT(*)::BIGINT AS total_cnt
            FROM work_orders wo
            LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
            WHERE wo.scheduled_technician_id IS NOT NULL
              AND NOT wo.is_excluded_from_ense {wo_scope}
            GROUP BY wo.scheduled_technician_id
        ),
        jireh_agg AS (
            SELECT
                wo.resolved_jireh_tech_id AS tech_id,
                COUNT(*) FILTER (
                    WHERE wo.resolved_tab = 'ABIERTA'
                      AND COALESCE(ms.is_final, FALSE) = FALSE
                )::BIGINT AS active_cnt,
                COUNT(*) FILTER (
                    WHERE wo.resolved_tab = 'EJECUTADA'
                       OR ms.code = 'CERRADA_CONFIRMADA'
                )::BIGINT AS completed_cnt,
                COUNT(*)::BIGINT AS total_cnt
            FROM work_orders wo
            LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
            WHERE wo.resolved_jireh_tech_id IS NOT NULL
              AND NOT wo.is_excluded_from_ense
              AND (wo.scheduled_technician_id IS NULL OR wo.scheduled_technician_id <> wo.resolved_jireh_tech_id)
              {wo_scope}
            GROUP BY wo.resolved_jireh_tech_id
        )
        SELECT 
            t.id,
            t.code,
            t.full_name,
            t.base_id,
            b.name AS base_name,
            t.contractor_id,
            c.name AS contractor_name,
            t.phone,
            t.is_active,
            t.crew_role,
            t.default_category_code,
            t.status_note,
            t.status_changed_at,
            COALESCE(t.status_changed_by_name, su.full_name) AS status_changed_by_name,
            (COALESCE(sa.active_cnt, 0) + COALESCE(ja.active_cnt, 0))::BIGINT AS active_orders_count,
            COALESCE(sa.scheduled_active_cnt, 0)::BIGINT AS scheduled_active_orders_count,
            (COALESCE(sa.completed_cnt, 0) + COALESCE(ja.completed_cnt, 0))::BIGINT AS completed_orders_count,
            (COALESCE(sa.total_cnt, 0) + COALESCE(ja.total_cnt, 0))::BIGINT AS total_orders_count,
            t.created_at,
            t.updated_at
        FROM technicians t
        LEFT JOIN bases b ON b.id = t.base_id
        LEFT JOIN contractors c ON c.id = t.contractor_id
        LEFT JOIN users su ON su.id = t.status_changed_by
        LEFT JOIN sched_agg sa ON sa.tech_id = t.id
        LEFT JOIN jireh_agg ja ON ja.tech_id = t.id
        WHERE TRUE {where_clauses}
        {order_by_sql}
        "#
    )
}

pub async fn list_technicians(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(query): Query<ListTechniciansQuery>,
) -> Result<Json<Vec<Technician>>, (StatusCode, String)> {
    let include_inactive = query.include_inactive.unwrap_or(false);
    if include_inactive {
        require_perm(
            &auth_user,
            "can_view_catalog_technicians",
            "No tienes permiso para consultar técnicos inactivos en el catálogo.",
        )?;
    }
    let pool = crate::db::require_pool(&pool)?;

    let include_assistants = query.include_assistants.unwrap_or(false);
    let active_filter = if include_inactive { "" } else { "AND t.is_active = TRUE" };
    let crew_role_filter = if include_assistants {
        ""
    } else {
        "AND t.crew_role = 'LIDER'"
    };
    let tech_scope = auth_user.sql_base_scope_clause("t.base_id");
    let wo_scope = build_technician_wo_scope(&auth_user);
    let where_clauses = format!("{active_filter} {crew_role_filter} {tech_scope}");
    let query_str = build_technicians_catalog_query_sql(
        &wo_scope,
        &where_clauses,
        "ORDER BY CASE WHEN t.crew_role = 'LIDER' THEN 0 ELSE 1 END ASC, total_orders_count DESC, t.full_name ASC",
    );

    let technicians = sqlx::query_as::<_, Technician>(&query_str)
        .fetch_all(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("list_technicians", e))?;

    Ok(Json(technicians))
}

fn build_nullable_uuid_filter_clause(
    binds: &mut crate::db::DynBindList,
    col: &str,
    raw_list: Option<&str>,
    mode: Option<&str>,
    null_token: &str,
) -> String {
    let Some(raw) = raw_list.map(str::trim).filter(|s| !s.is_empty()) else {
        return String::new();
    };
    let mut ids: Vec<Uuid> = Vec::new();
    let mut has_null = false;
    for tok in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if tok.eq_ignore_ascii_case(null_token) {
            has_null = true;
        } else if let Ok(uid) = Uuid::parse_str(tok) {
            ids.push(uid);
        }
    }
    if !has_null && ids.is_empty() {
        return String::new();
    }
    let is_exclude = mode.map(|m| m.trim().eq_ignore_ascii_case("exclude")).unwrap_or(false);
    if is_exclude {
        match (has_null, ids.is_empty()) {
            (true, true) => format!("AND {col} IS NOT NULL"),
            (true, false) => {
                let ph = binds.push_uuid_vec(ids);
                format!("AND {col} IS NOT NULL AND NOT ({col} = ANY({ph}::uuid[]))")
            }
            (false, false) => {
                let ph = binds.push_uuid_vec(ids);
                format!("AND ({col} IS NULL OR NOT ({col} = ANY({ph}::uuid[])))")
            }
            (false, true) => String::new(),
        }
    } else {
        match (has_null, ids.is_empty()) {
            (true, true) => format!("AND {col} IS NULL"),
            (true, false) => {
                let ph = binds.push_uuid_vec(ids);
                format!("AND ({col} IS NULL OR {col} = ANY({ph}::uuid[]))")
            }
            (false, false) => {
                let ph = binds.push_uuid_vec(ids);
                format!("AND {col} = ANY({ph}::uuid[])")
            }
            (false, true) => String::new(),
        }
    }
}

pub async fn export_technicians_excel(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<ExportTechniciansQueryParams>,
) -> Result<Response, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_export_catalog_technicians",
        "No tienes permiso para exportar el catálogo de Técnicos de Campo.",
    )?;
    let pool = crate::db::require_pool(&pool)?;
    let _permit = acquire_export_permit(
        &TECH_CATALOG_EXCEL_SEMAPHORE,
        Duration::from_secs(4),
        "Catálogo de Técnicos",
    )
    .await?;
    let (mut cancel_guard, cancel_flag) = ExportCancelGuard::new();

    let mut binds = crate::db::DynBindList::starting_at(1);
    let mut clauses = Vec::new();
    let mut filter_desc = Vec::new();

    match params
        .status
        .as_deref()
        .map(|s| s.trim().to_ascii_uppercase())
        .as_deref()
    {
        Some("ACTIVE") => {
            clauses.push("AND t.is_active = TRUE".to_string());
            filter_desc.push("Estado: Activos".to_string());
        }
        Some("INACTIVE") => {
            clauses.push("AND t.is_active = FALSE".to_string());
            filter_desc.push("Estado: Inactivos".to_string());
        }
        _ => filter_desc.push("Estado: Todos".to_string()),
    }

    match params
        .crew_role
        .as_deref()
        .map(|s| s.trim().to_ascii_uppercase())
        .as_deref()
    {
        Some("LIDER") => {
            clauses.push("AND t.crew_role = 'LIDER'".to_string());
            filter_desc.push("Rol: Líderes".to_string());
        }
        Some("AUXILIAR") => {
            clauses.push("AND t.crew_role = 'AUXILIAR'".to_string());
            filter_desc.push("Rol: Auxiliares".to_string());
        }
        _ => filter_desc.push("Rol: Todos".to_string()),
    }

    if let Some(q) = params.search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let pat = format!("%{}%", crate::db::escape_ilike_pattern(q));
        let ph = binds.push_text(pat);
        clauses.push(format!(
            "AND (t.full_name ILIKE {ph} ESCAPE '\\' OR COALESCE(t.code, '') ILIKE {ph} ESCAPE '\\' OR COALESCE(c.name, 'Sin Empresa') ILIKE {ph} ESCAPE '\\' OR COALESCE(b.name, 'Sin Base Asignada') ILIKE {ph} ESCAPE '\\')"
        ));
        filter_desc.push(format!("Búsqueda: \"{q}\""));
    }

    let base_clause = build_nullable_uuid_filter_clause(
        &mut binds,
        "t.base_id",
        params.bases.as_deref(),
        params.base_mode.as_deref(),
        "SIN_BASE",
    );
    if !base_clause.is_empty() {
        clauses.push(base_clause);
        filter_desc.push("Filtro Base activo".to_string());
    }

    let comp_clause = build_nullable_uuid_filter_clause(
        &mut binds,
        "t.contractor_id",
        params.companies.as_deref(),
        params.company_mode.as_deref(),
        "SIN_EMPRESA",
    );
    if !comp_clause.is_empty() {
        clauses.push(comp_clause);
        filter_desc.push("Filtro Empresa activo".to_string());
    }

    let tech_scope = auth_user.sql_base_scope_clause("t.base_id");
    if !tech_scope.is_empty() {
        clauses.push(tech_scope);
    }

    let wo_scope = build_technician_wo_scope(&auth_user);
    let where_clauses = clauses.join(" ");
    let query_str = build_technicians_catalog_query_sql(
        &wo_scope,
        &where_clauses,
        "ORDER BY t.is_active DESC, t.full_name ASC, t.id ASC",
    );

    let rows: Vec<Technician> = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, Technician>(&query_str),
        binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("export_technicians_excel query", e))?;

    let subcats: Vec<(String, String)> = sqlx::query_as(
        "SELECT UPPER(TRIM(code)), name FROM operation_subcategories",
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("export_technicians_excel subcats", e))?;
    let subcat_names: HashMap<String, String> = subcats.into_iter().collect();

    let filters_label = filter_desc.join(" · ");
    let tz_offset = params.tz_offset_minutes;
    let date_slug = current_export_date_slug(tz_offset);
    let cancel_blocking = cancel_flag.clone();
    let bytes = map_blocking_export_result(
        tokio::task::spawn_blocking(move || {
            render_technicians_catalog_workbook(
                &rows,
                &subcat_names,
                &filters_label,
                tz_offset,
                &cancel_blocking,
            )
        })
        .await,
        "No fue posible generar el Excel de Técnicos de Campo",
    )?;
    cancel_guard.mark_completed();

    let filename = format!("ordexa_catalogo_tecnicos_{date_slug}.xlsx");
    let content_disp = format!("attachment; filename=\"{filename}\"");
    let mut resp = Response::new(Body::from(bytes));
    *resp.status_mut() = StatusCode::OK;
    let headers = resp.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        ),
    );
    if let Ok(hv) = HeaderValue::from_str(&content_disp) {
        headers.insert(header::CONTENT_DISPOSITION, hv);
    }
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

pub async fn create_technician(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<CreateTechnicianRequest>,
) -> Result<Json<Technician>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_catalog_technicians",
        "No tienes permiso para registrar técnicos en Catálogos Maestros.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    if let Some(bid) = payload.base_id {
        if !auth_user.can_access_base(Some(bid)) {
            return Err((
                StatusCode::FORBIDDEN,
                "No tienes acceso a la base seleccionada para registrar este técnico.".to_string(),
            ));
        }
    } else if !auth_user.all_bases {
        return Err((
            StatusCode::FORBIDDEN,
            "Debes asignar una base operativa dentro de tu alcance para registrar este técnico.".to_string(),
        ));
    }

    let name = payload.full_name.trim().to_uppercase();
    if name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "El nombre completo del técnico es OBLIGATORIO".to_string()));
    }

    let dni = match payload.code {
        Some(c) if !c.trim().is_empty() => c.trim().to_uppercase(),
        _ => return Err((StatusCode::BAD_REQUEST, "El DNI del técnico es OBLIGATORIO para evitar duplicidad".to_string())),
    };

    let contractor_id = match payload.contractor_id {
        Some(cid) => cid,
        None => return Err((StatusCode::BAD_REQUEST, "La Empresa / Proveedor es OBLIGATORIA para registrar un técnico".to_string())),
    };

    // Validar duplicidad de DNI
    let dup_dni: Option<(bool, String)> = sqlx::query_as(
        "SELECT is_active, full_name FROM technicians WHERE code = $1 LIMIT 1",
    )
    .bind(&dni)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("create_technician check dni", e))?;

    if let Some((is_active, existing_name)) = dup_dni {
        if !is_active {
            return Err((
                StatusCode::BAD_REQUEST,
                format!(
                    "Ya existe un técnico INACTIVO con el DNI '{}' ({}). Reactívalo desde el filtro 'Inactivos' en Catálogos en lugar de duplicarlo.",
                    dni, existing_name
                ),
            ));
        }
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "Ya existe un técnico registrado con el DNI '{}'. No se permiten duplicados.",
                dni
            ),
        ));
    }

    // Validar duplicidad de Nombre
    let dup_name: Option<(bool, Option<String>)> = sqlx::query_as(
        "SELECT is_active, code FROM technicians WHERE UPPER(TRIM(full_name)) = $1 LIMIT 1",
    )
    .bind(&name)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("create_technician check name", e))?;

    if let Some((is_active, existing_code)) = dup_name {
        if !is_active {
            return Err((
                StatusCode::BAD_REQUEST,
                format!(
                    "Ya existe un técnico INACTIVO con el nombre '{}' (DNI {}). Reactívalo desde el filtro 'Inactivos' en Catálogos.",
                    name,
                    existing_code.as_deref().unwrap_or("N/A")
                ),
            ));
        }
        return Err((
            StatusCode::BAD_REQUEST,
            format!("Ya existe un técnico registrado con el nombre '{}'.", name),
        ));
    }

    let crew_role = normalize_technician_crew_role(payload.crew_role.as_deref())?;
    let default_cat = payload
        .default_category_code
        .as_deref()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty());

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("create_technician begin tx", e))?;

    let new_tech = sqlx::query_as::<_, Technician>(
        r#"
        WITH inserted AS (
            INSERT INTO technicians (code, full_name, base_id, contractor_id, phone, crew_role, default_category_code, is_active)
            VALUES ($1, $2, $3, $4, $5, $6, $7, TRUE)
            RETURNING id, code, full_name, base_id, contractor_id, phone, crew_role, default_category_code, is_active, status_note, status_changed_at, status_changed_by_name, created_at, updated_at
        )
        SELECT 
            i.id, i.code, i.full_name, i.base_id, b.name AS base_name,
            i.contractor_id, c.name AS contractor_name, i.phone, i.is_active,
            i.crew_role,
            i.default_category_code,
            i.status_note,
            i.status_changed_at,
            i.status_changed_by_name,
            0::int8 AS active_orders_count,
            0::int8 AS scheduled_active_orders_count,
            0::int8 AS completed_orders_count,
            0::int8 AS total_orders_count,
            i.created_at, i.updated_at
        FROM inserted i
        LEFT JOIN bases b ON b.id = i.base_id
        LEFT JOIN contractors c ON c.id = i.contractor_id
        "#,
    )
    .bind(dni)
    .bind(name)
    .bind(payload.base_id)
    .bind(contractor_id)
    .bind(payload.phone)
    .bind(&crew_role)
    .bind(default_cat)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err_with_conflict("create_technician", "Ya existe un técnico con ese DNI o nombre", e))?;

    let details = format!(
        "Se registró el técnico '{}' (Rol {}, DNI {}) en base '{}'.",
        new_tech.full_name,
        new_tech.crew_role,
        new_tech.code.as_deref().unwrap_or("N/A"),
        new_tech.base_name.as_deref().unwrap_or("Sin Base Asignada")
    );
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "CATALOGOS",
            action_type: "TECNICO_CREADO",
            title: "Técnico registrado",
            details: Some(&details),
            base_id: new_tech.base_id,
            target_label: Some(&new_tech.full_name),
            after_data: Some(serde_json::json!({
                "id": new_tech.id,
                "code": &new_tech.code,
                "full_name": &new_tech.full_name,
                "base_id": new_tech.base_id,
                "contractor_id": new_tech.contractor_id,
                "crew_role": &new_tech.crew_role,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("create_technician commit", e))?;

    Ok(Json(new_tech))
}

pub async fn delete_technician(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    axum::extract::Path(id): axum::extract::Path<Uuid>,
) -> Result<StatusCode, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_catalog_technicians",
        "No tienes permiso para eliminar técnicos en Catálogos Maestros.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let tech_meta = sqlx::query_as::<_, (Option<String>, String, Option<Uuid>)>(
        "SELECT code, full_name, base_id FROM technicians WHERE id = $1"
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_technician lookup", e))?;

    if !auth_user.all_bases
        && let Some((_, _, bid)) = &tech_meta
            && !auth_user.can_access_base(*bid) {
                return Err((StatusCode::FORBIDDEN, "No tienes acceso a la base de este técnico.".to_string()));
            }

    if !auth_user.all_systems {
        let sys_clause = auth_user.sql_system_scope_clause("source_system");
        let check_sql = format!(
            "SELECT COUNT(*) FROM work_orders WHERE scheduled_technician_id = $1 AND NOT (TRUE {})",
            sys_clause
        );
        let foreign_sys_orders = sqlx::query_scalar::<_, i64>(&check_sql)
            .bind(id)
            .fetch_one(pool.as_ref())
            .await
            .map_err(|e| crate::errors::db_err("delete_technician scope check", e))?;
        if foreign_sys_orders > 0 {
            return Err((
                StatusCode::FORBIDDEN,
                "No puedes eliminar este técnico porque tiene órdenes asignadas en sistemas externos fuera de tu alcance.".to_string(),
            ));
        }
    }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("delete_technician begin tx", e))?;

    let route_history_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM technician_route_history WHERE technician_id = $1"
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("delete_technician check route history", e))?;

    let daily_assignments_count: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*) FROM technician_daily_assignments tda
        WHERE tda.technician_id = $1
          AND (
              tda.role_source <> 'FREE'
              OR NULLIF(TRIM(COALESCE(tda.assigned_category_code, '')), '') IS NOT NULL
              OR tda.adjusted_quota IS NOT NULL
              OR tda.shortage_justified = TRUE
              OR EXISTS (
                  SELECT 1 FROM technician_route_history trh
                  WHERE trh.technician_id = tda.technician_id
                    AND trh.route_date = tda.work_date
              )
          )
        "#,
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("delete_technician check daily assignments", e))?;

    if route_history_count + daily_assignments_count > 0 {
        let wo_scope = build_technician_wo_scope(&auth_user);
        let route_samples_sql = format!(
            r#"
            SELECT CASE
                WHEN TRUE {wo_scope} THEN
                    COALESCE(NULLIF(TRIM(wo.customer_code), ''), NULLIF(TRIM(wo.sequential), ''), 'OT')
                    || ' (' || TO_CHAR(trh.route_date, 'DD/MM/YYYY') || ')'
                ELSE
                    'OT fuera de alcance (' || TO_CHAR(trh.route_date, 'DD/MM/YYYY') || ')'
            END AS sample_label
            FROM technician_route_history trh
            JOIN work_orders wo ON wo.id = trh.work_order_id
            WHERE trh.technician_id = $1
            ORDER BY trh.route_date DESC, trh.created_at DESC
            LIMIT 3
            "#
        );
        let route_samples: Vec<String> = sqlx::query_scalar(&route_samples_sql)
            .bind(id)
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("delete_technician route samples", e))?;

        let daily_samples: Vec<String> = sqlx::query_scalar(
            r#"
            SELECT TO_CHAR(tda.work_date, 'DD/MM/YYYY')
            FROM technician_daily_assignments tda
            WHERE tda.technician_id = $1
              AND (
                  tda.role_source <> 'FREE'
                  OR NULLIF(TRIM(COALESCE(tda.assigned_category_code, '')), '') IS NOT NULL
                  OR tda.adjusted_quota IS NOT NULL
                  OR tda.shortage_justified = TRUE
              )
            ORDER BY tda.work_date DESC
            LIMIT 3
            "#,
        )
        .bind(id)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_technician daily samples", e))?;

        let mut parts: Vec<String> = Vec::new();
        if route_history_count > 0 {
            let suffix = if route_samples.is_empty() {
                String::new()
            } else {
                format!(" (ej. {})", route_samples.join(", "))
            };
            parts.push(format!("{route_history_count} evento(s) en historial de rutas{suffix}"));
        }
        if daily_assignments_count > 0 {
            let suffix = if daily_samples.is_empty() {
                String::new()
            } else {
                format!(" (fechas: {})", daily_samples.join(", "))
            };
            parts.push(format!("{daily_assignments_count} turno(s)/cuota(s) diarios{suffix}"));
        }

        return Err((
            StatusCode::CONFLICT,
            format!(
                "No se puede eliminar este técnico porque registra {}. Para conservar las métricas históricas, desactívalo en lugar de eliminarlo.",
                parts.join(" y ")
            ),
        ));
    }

    let checklist_history_count: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM checklist_inspections WHERE technician_id = $1) + (SELECT COUNT(*) FROM checklist_inspection_assistants WHERE technician_id = $1)"
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("delete_technician check checklists", e))?;

    if checklist_history_count > 0 {
        let checklist_samples: Vec<String> = sqlx::query_scalar(
            r#"
            SELECT TO_CHAR(ci.inspection_date, 'DD/MM/YYYY') || ' · ' || ci.template_name_snapshot
            FROM checklist_inspections ci
            WHERE ci.technician_id = $1
               OR EXISTS (
                   SELECT 1 FROM checklist_inspection_assistants cia
                   WHERE cia.inspection_id = ci.id AND cia.technician_id = $1
               )
            ORDER BY ci.inspection_date DESC, ci.created_at DESC
            LIMIT 2
            "#,
        )
        .bind(id)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_technician checklist samples", e))?;

        let suffix = if checklist_samples.is_empty() {
            String::new()
        } else {
            format!(" (ej. {})", checklist_samples.join(", "))
        };
        return Err((
            StatusCode::CONFLICT,
            format!(
                "No se puede eliminar este técnico porque registra {checklist_history_count} auditoría(s) o checklist(s) en su historial{suffix}. Para preservar la trazabilidad, desactívalo en lugar de eliminarlo."
            ),
        ));
    }

    // Limpiar únicamente filas vacías residuales ('FREE' sin categoría, tope, justificación ni historial)
    sqlx::query(
        r#"
        DELETE FROM technician_daily_assignments tda
        WHERE tda.technician_id = $1
          AND tda.role_source = 'FREE'
          AND NULLIF(TRIM(COALESCE(tda.assigned_category_code, '')), '') IS NULL
          AND tda.adjusted_quota IS NULL
          AND tda.shortage_justified = FALSE
          AND NOT EXISTS (
              SELECT 1 FROM technician_route_history trh
              WHERE trh.technician_id = tda.technician_id
                AND trh.route_date = tda.work_date
          )
        "#,
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("delete_technician cleanup empty daily", e))?;

    // Desvincular órdenes de trabajo programadas con este técnico
    sqlx::query!("UPDATE work_orders SET scheduled_technician_id = NULL WHERE scheduled_technician_id = $1", id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_technician unlink orders", e))?;

    // Eliminar el técnico del catálogo
    sqlx::query!("DELETE FROM technicians WHERE id = $1", id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_technician", e))?;

    if let Some((code, full_name, base_id)) = tech_meta {
        let details = format!("Se eliminó el técnico '{}' (DNI {:?}).", full_name, code);
        crate::audit::log_actor_event_tx(
            &mut tx,
            &auth_user,
            crate::audit::ActivityEvent {
                module: "CATALOGOS",
                action_type: "TECNICO_ELIMINADO",
                title: "Técnico eliminado",
                details: Some(&details),
                base_id,
                target_label: Some(&full_name),
                before_data: Some(serde_json::json!({
                    "id": id,
                    "code": &code,
                    "full_name": &full_name,
                    "base_id": base_id,
                })),
                ..Default::default()
            },
        )
        .await?;
    }

    tx.commit().await.map_err(|e| crate::errors::db_err("delete_technician commit", e))?;

    Ok(StatusCode::NO_CONTENT)
}

pub async fn update_technician(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    axum::extract::Path(id): axum::extract::Path<Uuid>,
    Json(payload): Json<UpdateTechnicianRequest>,
) -> Result<Json<Technician>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_catalog_technicians",
        "No tienes permiso para modificar técnicos en Catálogos Maestros.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let before_tech = sqlx::query_as::<_, (Option<String>, String, Option<Uuid>, Option<Uuid>, Option<String>, String)>(
        "SELECT code, full_name, base_id, contractor_id, default_category_code, crew_role FROM technicians WHERE id = $1"
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("update_technician lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Técnico no encontrado.".to_string()))?;

    let clear_base = payload.clear_base.unwrap_or(false) && payload.base_id.is_none();
    if !auth_user.all_bases {
        if !auth_user.can_access_base(before_tech.2) {
            return Err((StatusCode::FORBIDDEN, "No tienes acceso a la base de este técnico.".to_string()));
        }
        if clear_base {
            return Err((
                StatusCode::FORBIDDEN,
                "Solo los usuarios con acceso a todas las bases pueden desvincular un técnico de su base.".to_string(),
            ));
        }
        if let Some(new_bid) = payload.base_id
            && !auth_user.can_access_base(Some(new_bid)) {
                return Err((StatusCode::FORBIDDEN, "No puedes mover el técnico a una base fuera de tu alcance.".to_string()));
            }
    }

    let name = payload.full_name.trim().to_uppercase();
    if name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "El nombre completo del técnico es OBLIGATORIO".to_string()));
    }

    let dni = match payload.code {
        Some(c) if !c.trim().is_empty() => c.trim().to_uppercase(),
        _ => return Err((StatusCode::BAD_REQUEST, "El DNI del técnico es OBLIGATORIO para evitar duplicidad".to_string())),
    };

    let contractor_id = match payload.contractor_id {
        Some(cid) => cid,
        None => return Err((StatusCode::BAD_REQUEST, "La Empresa / Proveedor es OBLIGATORIA para el técnico".to_string())),
    };

    // Validar duplicidad de DNI excluyendo este técnico
    let dni_count = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM technicians WHERE code = $1 AND id != $2"
    )
    .bind(&dni)
    .bind(id)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("update_technician check dni", e))?;

    if dni_count > 0 {
        return Err((StatusCode::BAD_REQUEST, format!("Ya existe otro técnico registrado con el DNI '{}'. No se permiten duplicados.", dni)));
    }

    // Validar duplicidad de Nombre excluyendo este técnico
    let name_count = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM technicians WHERE UPPER(TRIM(full_name)) = $1 AND id != $2"
    )
    .bind(&name)
    .bind(id)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("update_technician check name", e))?;

    if name_count > 0 {
        return Err((StatusCode::BAD_REQUEST, format!("Ya existe otro técnico registrado con el nombre '{}'.", name)));
    }

    let default_cat = payload
        .default_category_code
        .as_deref()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty());

    let crew_role = match payload.crew_role.as_deref() {
        Some(raw) => normalize_technician_crew_role(Some(raw))?,
        None => before_tech.5.clone(),
    };

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("update_technician begin tx", e))?;

    // Actualizar técnico
    let update_tech_sql = build_updated_technician_sql(
        r#"
            UPDATE technicians 
            SET code = $1, 
                full_name = $2, 
                contractor_id = $3,
                base_id = CASE WHEN $4 THEN NULL ELSE COALESCE($5, base_id) END,
                phone = COALESCE($6, phone),
                default_category_code = $7,
                crew_role = $8,
                updated_at = NOW()
            WHERE id = $9
            RETURNING id, code, full_name, base_id, contractor_id, phone, crew_role, default_category_code, is_active, status_note, status_changed_at, status_changed_by, status_changed_by_name, created_at, updated_at
        "#,
        &auth_user,
    );
    let updated_tech = sqlx::query_as::<_, Technician>(&update_tech_sql)
        .bind(&dni)
        .bind(&name)
        .bind(contractor_id)
        .bind(clear_base)
        .bind(payload.base_id)
        .bind(payload.phone)
        .bind(default_cat)
        .bind(&crew_role)
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err_with_conflict("update_technician", "Ya existe un técnico con ese DNI o nombre", e))?;

    let details = format!(
        "Se actualizaron los datos del técnico '{}' (Rol {}, DNI {:?}).",
        updated_tech.full_name, updated_tech.crew_role, updated_tech.code
    );
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "CATALOGOS",
            action_type: "TECNICO_EDITADO",
            title: "Técnico actualizado",
            details: Some(&details),
            base_id: updated_tech.base_id,
            target_label: Some(&updated_tech.full_name),
            before_data: Some(serde_json::json!({
                "code": &before_tech.0,
                "full_name": &before_tech.1,
                "base_id": before_tech.2,
                "contractor_id": before_tech.3,
                "default_category_code": &before_tech.4,
                "crew_role": &before_tech.5,
            })),
            after_data: Some(serde_json::json!({
                "code": &updated_tech.code,
                "full_name": &updated_tech.full_name,
                "base_id": updated_tech.base_id,
                "contractor_id": updated_tech.contractor_id,
                "default_category_code": &updated_tech.default_category_code,
                "crew_role": &updated_tech.crew_role,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("update_technician commit", e))?;

    Ok(Json(updated_tech))
}

pub async fn unlink_technician_base(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<Technician>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_catalog_technicians",
        "No tienes permiso para desvincular técnicos en Catálogos Maestros.",
    )?;
    if !auth_user.all_bases {
        return Err((
            StatusCode::FORBIDDEN,
            "Solo los usuarios con acceso a todas las bases pueden desvincular un técnico de su base.".to_string(),
        ));
    }
    let pool = crate::db::require_pool(&pool)?;

    let before_tech = sqlx::query_as::<_, (Option<String>, String, Option<Uuid>)>(
        "SELECT code, full_name, base_id FROM technicians WHERE id = $1"
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("unlink_technician_base lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Técnico no encontrado.".to_string()))?;

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("unlink_technician_base begin tx", e))?;

    let unlink_sql = build_updated_technician_sql(
        r#"
            UPDATE technicians
            SET base_id = NULL,
                updated_at = NOW()
            WHERE id = $1
            RETURNING id, code, full_name, base_id, contractor_id, phone, crew_role, default_category_code, is_active, status_note, status_changed_at, status_changed_by, status_changed_by_name, created_at, updated_at
        "#,
        &auth_user,
    );

    let updated_tech = sqlx::query_as::<_, Technician>(&unlink_sql)
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("unlink_technician_base update", e))?;

    let details = format!(
        "Se desvinculó al técnico '{}' (DNI {}) de su base operativa.",
        updated_tech.full_name,
        updated_tech.code.as_deref().unwrap_or("N/A")
    );
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "CATALOGOS",
            action_type: "TECNICO_BASE_DESVINCULADA",
            title: "Técnico desvinculado de base",
            details: Some(&details),
            base_id: before_tech.2,
            target_label: Some(&updated_tech.full_name),
            before_data: Some(serde_json::json!({
                "base_id": before_tech.2,
            })),
            after_data: Some(serde_json::json!({
                "base_id": serde_json::Value::Null,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("unlink_technician_base commit", e))?;

    Ok(Json(updated_tech))
}

pub async fn set_technician_active_status(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<SetTechnicianActiveStatusRequest>,
) -> Result<Json<Technician>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_manage_catalog_technicians",
        "No tienes permiso para activar o desactivar técnicos en Catálogos Maestros.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let observation = payload.observation.trim().to_string();
    let obs_len = observation.chars().count();
    if obs_len < 5 {
        return Err((
            StatusCode::BAD_REQUEST,
            "La observación es OBLIGATORIA (mínimo 5 caracteres) para activar o desactivar un técnico."
                .to_string(),
        ));
    }
    if obs_len > 500 {
        return Err((
            StatusCode::BAD_REQUEST,
            "La observación no puede superar los 500 caracteres.".to_string(),
        ));
    }

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("set_technician_active_status begin tx", e))?;

    #[derive(sqlx::FromRow)]
    struct BeforeTechStatusRow {
        code: Option<String>,
        full_name: String,
        base_id: Option<Uuid>,
        is_active: bool,
        status_note: Option<String>,
    }

    let before = sqlx::query_as::<_, BeforeTechStatusRow>(
        "SELECT code, full_name, base_id, is_active, status_note FROM technicians WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("set_technician_active_status lookup", e))?;

    let Some(before_row) = before else {
        return Err((StatusCode::NOT_FOUND, "Técnico no encontrado.".to_string()));
    };
    let BeforeTechStatusRow {
        code,
        full_name,
        base_id,
        is_active: was_active,
        status_note: old_note,
    } = before_row;

    if !auth_user.all_bases && !auth_user.can_access_base(base_id) {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes acceso a la base operativa de este técnico.".to_string(),
        ));
    }

    if was_active == payload.is_active {
        return Err((
            StatusCode::BAD_REQUEST,
            if payload.is_active {
                format!("El técnico '{}' ya se encuentra activo.", full_name)
            } else {
                format!("El técnico '{}' ya se encuentra inactivo.", full_name)
            },
        ));
    }

    let open_orders_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM work_orders WHERE scheduled_technician_id = $1 AND NOT is_excluded_from_ense AND resolved_tab = 'ABIERTA'",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("set_technician_active_status open orders", e))?;

    let update_sql = build_updated_technician_sql(
        r#"
            UPDATE technicians
            SET is_active = $1,
                status_note = $2,
                status_changed_at = NOW(),
                status_changed_by = $3,
                status_changed_by_name = $4,
                updated_at = NOW()
            WHERE id = $5
            RETURNING id, code, full_name, base_id, contractor_id, phone, crew_role, default_category_code, is_active, status_note, status_changed_at, status_changed_by, status_changed_by_name, created_at, updated_at
        "#,
        &auth_user,
    );

    let updated_tech = sqlx::query_as::<_, Technician>(&update_sql)
        .bind(payload.is_active)
        .bind(&observation)
        .bind(auth_user.user_id)
        .bind(&auth_user.full_name)
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("set_technician_active_status update", e))?;

    let (action_type, title, details) = if payload.is_active {
        (
            "TECNICO_ACTIVADO",
            "Técnico activado",
            format!(
                "Se activó el técnico '{}' (DNI {}). Observación: {}",
                updated_tech.full_name,
                code.as_deref().unwrap_or("N/A"),
                observation
            ),
        )
    } else {
        (
            "TECNICO_DESACTIVADO",
            "Técnico desactivado",
            format!(
                "Se desactivó el técnico '{}' (DNI {}, {} OT abiertas en campo). Observación: {}",
                updated_tech.full_name,
                code.as_deref().unwrap_or("N/A"),
                open_orders_count,
                observation
            ),
        )
    };

    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "CATALOGOS",
            action_type,
            title,
            details: Some(&details),
            base_id: updated_tech.base_id,
            target_label: Some(&updated_tech.full_name),
            before_data: Some(serde_json::json!({
                "is_active": was_active,
                "status_note": &old_note,
            })),
            after_data: Some(serde_json::json!({
                "is_active": updated_tech.is_active,
                "status_note": &updated_tech.status_note,
                "open_orders_at_change": open_orders_count,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("set_technician_active_status commit", e))?;

    Ok(Json(updated_tech))
}

pub async fn list_jireh_technician_mappings(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<Vec<JirehTechnicianMappingView>>, (StatusCode, String)> {
    require_any_perm(
        &auth_user,
        &["can_view_governance", "can_manage_governance"],
        "No tienes permiso para consultar mapeos de técnicos en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let wo_scope = format!(
        "{} {}",
        auth_user.sql_base_scope_clause("wo.base_id"),
        auth_user.sql_system_scope_clause("wo.source_system")
    );
    let admin_patterns = crate::db::load_admin_origin_patterns(pool.as_ref()).await?;
    let mut dyn_binds = crate::db::DynBindList::starting_at(1);
    let admin_pred = crate::db::build_admin_origin_predicate_sql(
        &admin_patterns,
        &mut dyn_binds,
        "wo_agg.jireh_tech_name",
    );
    let query_str = format!(
        r#"
        WITH wo_agg AS (
            SELECT
                wo.jireh_official_tech AS jireh_tech_name,
                COUNT(*)::int8 AS orders_count,
                STRING_AGG(DISTINCT COALESCE(wo.source_system, 'JIREH'), ', ') AS source_systems,
                STRING_AGG(DISTINCT wo_b.id::text, ',') FILTER (WHERE wo_b.id IS NOT NULL) AS origin_base_ids,
                STRING_AGG(DISTINCT COALESCE(NULLIF(TRIM(wo_b.code), ''), wo_b.name), ', ') FILTER (WHERE wo_b.id IS NOT NULL) AS origin_base_names
            FROM work_orders wo
            LEFT JOIN bases wo_b ON wo_b.id = wo.base_id
            WHERE wo.jireh_official_tech IS NOT NULL
              AND TRIM(wo.jireh_official_tech) != ''
              {}
            GROUP BY wo.jireh_official_tech
        )
        SELECT 
            wo_agg.jireh_tech_name,
            wo_agg.orders_count,
            jtm.id AS mapping_id,
            jtm.technician_id,
            t.full_name AS technician_name,
            c.name AS contractor_name,
            t.base_id,
            b.name AS base_name,
            b.code AS base_code,
            wo_agg.origin_base_ids,
            wo_agg.origin_base_names,
            wo_agg.source_systems
        FROM wo_agg
        LEFT JOIN jireh_technician_mappings jtm ON jtm.jireh_tech_name = wo_agg.jireh_tech_name
        LEFT JOIN technicians t ON t.id = jtm.technician_id
        LEFT JOIN bases b ON b.id = t.base_id
        LEFT JOIN contractors c ON c.id = t.contractor_id
        WHERE NOT ({})
        ORDER BY (jtm.id IS NULL) DESC, wo_agg.orders_count DESC, wo_agg.jireh_tech_name ASC
        "#,
        wo_scope,
        admin_pred
    );

    let mappings = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, JirehTechnicianMappingView>(&query_str),
        dyn_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("list_jireh_technician_mappings", e))?;

    Ok(Json(mappings))
}

pub async fn save_jireh_technician_mapping(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<SaveJirehTechnicianMappingRequest>,
) -> Result<Json<JirehTechnicianMapping>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para homologar técnicos en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let tech_meta = sqlx::query_as::<_, (Option<Uuid>, String)>(
        "SELECT base_id, full_name FROM technicians WHERE id = $1"
    )
    .bind(payload.technician_id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("save_jireh_technician_mapping lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Técnico no encontrado.".to_string()))?;

    if !auth_user.all_bases && !auth_user.can_access_base(tech_meta.0) {
        return Err((StatusCode::FORBIDDEN, "No tienes acceso a la base de este técnico.".to_string()));
    }

    let jireh_tech_name = payload.jireh_tech_name.trim();
    if jireh_tech_name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "El nombre de técnico en JIREH es OBLIGATORIO".to_string()));
    }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("save_jireh_technician_mapping begin tx", e))?;

    let mapping = sqlx::query_as::<_, JirehTechnicianMapping>(
        r#"
        INSERT INTO jireh_technician_mappings (jireh_tech_name, technician_id, updated_at)
        VALUES ($1, $2, CURRENT_TIMESTAMP)
        ON CONFLICT (jireh_tech_name) DO UPDATE
        SET technician_id = EXCLUDED.technician_id, updated_at = CURRENT_TIMESTAMP
        RETURNING id, jireh_tech_name, technician_id, created_at, updated_at
        "#,
    )
    .bind(jireh_tech_name)
    .bind(payload.technician_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("save_jireh_technician_mapping", e))?;

    let details = format!("Se vinculó '{}' -> técnico '{}' ({}).", jireh_tech_name, tech_meta.1, payload.technician_id);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "TECNICO_HOMOLOGADO",
            title: "Técnico externo homologado",
            details: Some(&details),
            base_id: tech_meta.0,
            target_label: Some(jireh_tech_name),
            after_data: Some(serde_json::json!({
                "mapping_id": mapping.id,
                "jireh_tech_name": jireh_tech_name,
                "technician_id": payload.technician_id,
                "technician_name": &tech_meta.1,
            })),
            ..Default::default()
        },
    )
    .await?;

    crate::db::sync_resolved_jireh_tech(&mut *tx, jireh_tech_name, Some(payload.technician_id)).await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("save_jireh_technician_mapping commit", e))?;

    Ok(Json(mapping))
}

pub async fn delete_jireh_technician_mapping(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    axum::extract::Path(id): axum::extract::Path<Uuid>,
) -> Result<StatusCode, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para eliminar mapeos de técnicos en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("delete_jireh_technician_mapping begin tx", e))?;

    let existing = sqlx::query_as::<_, (String, Uuid, Option<Uuid>)>(
        "SELECT jtm.jireh_tech_name, jtm.technician_id, t.base_id FROM jireh_technician_mappings jtm LEFT JOIN technicians t ON t.id = jtm.technician_id WHERE jtm.id = $1"
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("delete_jireh_technician_mapping lookup", e))?;

    sqlx::query("DELETE FROM jireh_technician_mappings WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_jireh_technician_mapping", e))?;

    if let Some((ref name, tech_id, tech_base_id)) = existing {
        let details = format!("Se eliminó el vínculo externo '{}' (técnico {}).", name, tech_id);
        crate::audit::log_actor_event_tx(
            &mut tx,
            &auth_user,
            crate::audit::ActivityEvent {
                module: "GOBERNANZA",
                action_type: "TECNICO_MAPEO_ELIMINADO",
                title: "Homologación de técnico eliminada",
                details: Some(&details),
                base_id: tech_base_id,
                target_label: Some(name),
                before_data: Some(serde_json::json!({
                    "id": id,
                    "jireh_tech_name": name,
                    "technician_id": tech_id,
                })),
                ..Default::default()
            },
        )
        .await?;
    }

    if let Some((ref name, _, _)) = existing {
        crate::db::sync_resolved_jireh_tech(&mut *tx, name, None).await?;
    }

    tx.commit().await.map_err(|e| crate::errors::db_err("delete_jireh_technician_mapping commit", e))?;

    Ok(StatusCode::NO_CONTENT)
}

/// Monitoreo y Rendimiento Operativo en Tiempo Real de Técnicos
const MON_COMPLETED_PRED: &str = "(COALESCE(jos.target_tab, esm.operational_category, '') = 'EJECUTADA' OR UPPER(COALESCE(wo.jireh_official_status, '')) IN ('TERMINADO', 'FINALIZADO', 'CERRADO', 'CONTROL DE CALIDAD', 'REALIZADO', 'LIQUIDADO'))";
const MON_CANCELED_PRED: &str = "(COALESCE(jos.target_tab, esm.operational_category, '') = 'ANULADA' OR UPPER(COALESCE(wo.jireh_official_status, '')) IN ('ANULADO', 'CANCELADO'))";
const MON_OPEN_PRED: &str = "(COALESCE(jos.target_tab, esm.operational_category, 'ABIERTA') = 'ABIERTA' AND UPPER(COALESCE(wo.jireh_official_status, '')) NOT IN ('TERMINADO', 'FINALIZADO', 'CERRADO', 'CONTROL DE CALIDAD', 'REALIZADO', 'LIQUIDADO', 'ANULADO', 'CANCELADO'))";

fn parse_monitoring_date_range(
    month: Option<&str>,
    date_from: Option<&str>,
    date_to: Option<&str>,
) -> (Option<NaiveDate>, Option<NaiveDate>) {
    if let Some(m) = month.filter(|m| !m.trim().is_empty()) {
        let parts: Vec<&str> = m.split('-').collect();
        if parts.len() == 2 {
            let y: i32 = parts[0].parse().unwrap_or(2026);
            let m_num: u32 = parts[1].parse().unwrap_or(1);
            let d_from = NaiveDate::from_ymd_opt(y, m_num, 1);
            let next_month_first = if m_num == 12 {
                NaiveDate::from_ymd_opt(y + 1, 1, 1)
            } else {
                NaiveDate::from_ymd_opt(y, m_num + 1, 1)
            };
            let d_to = next_month_first.and_then(|nmf| nmf.pred_opt());
            return (d_from, d_to);
        }
        return (None, None);
    }
    let d_from = date_from.and_then(|d| NaiveDate::parse_from_str(d.trim(), "%Y-%m-%d").ok());
    let d_to = date_to.and_then(|d| NaiveDate::parse_from_str(d.trim(), "%Y-%m-%d").ok());
    (d_from, d_to)
}

fn build_date_range_sql(expr: &str, from_ph: Option<&str>, to_ph: Option<&str>) -> String {
    let mut sql = String::new();
    if let Some(ph) = from_ph {
        sql.push_str(&format!(" AND {} >= {}", expr, ph));
    }
    if let Some(ph) = to_ph {
        sql.push_str(&format!(" AND {} <= {}", expr, ph));
    }
    sql
}

fn build_monitoring_date_condition(
    date_field: Option<&str>,
    carryover_open: bool,
    from_ph: Option<&str>,
    to_ph: Option<&str>,
) -> String {
    if from_ph.is_none() && to_ph.is_none() {
        return String::new();
    }

    let closed_date_expr = "COALESCE((wo.jireh_completed_at AT TIME ZONE 'UTC')::date, wo.scheduled_date, (wo.updated_at AT TIME ZONE 'UTC')::date)";
    match date_field {
        Some("scheduled") => build_date_range_sql("wo.scheduled_date", from_ph, to_ph),
        Some("completed") => build_date_range_sql("(wo.jireh_completed_at AT TIME ZONE 'UTC')::date", from_ph, to_ph),
        Some("registered") => build_date_range_sql("(wo.origin_registered_at AT TIME ZONE 'UTC')::date", from_ph, to_ph),
        _ => {
            // Opción A en Monitoreo de Técnicos (las anuladas no entran en este monitoreo):
            // - Ejecutadas: por fecha operativa de cierre/liquidación dentro del rango.
            // - Abiertas (solo con técnico ORDEXA): en "Hoy" (carryover_open=true) arrastra pendientes
            //   no cerradas con scheduled_date <= hoy (o NULL); en períodos cerrados usa scheduled_date exacta.
            let closed_cond = build_date_range_sql(closed_date_expr, from_ph, to_ph);
            let open_cond = if carryover_open {
                match to_ph {
                    Some(ph) => format!(" AND (wo.scheduled_date IS NULL OR wo.scheduled_date <= {})", ph),
                    None => String::new(),
                }
            } else {
                build_date_range_sql("wo.scheduled_date", from_ph, to_ph)
            };
            format!(
                " AND (({}{}) OR ({}{}))",
                MON_COMPLETED_PRED, closed_cond, MON_OPEN_PRED, open_cond
            )
        }
    }
}

pub async fn get_technicians_realtime_tracking(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<TechnicianOpsFilterParams>,
) -> Result<Json<TechnicianOpsRealtimeResponse>, (StatusCode, String)> {
    require_any_perm(
        &auth_user,
        &[
            "can_view_technicians_monitor",
            "can_view_dashboard",
            "can_view_catalogs_masters",
            "can_view_catalog_technicians",
            "can_manage_catalog_technicians",
        ],
        "No tienes permiso para ver el Monitoreo de Técnicos.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    // 1. Parsear filtros de fecha
    let (date_from, date_to) = parse_monitoring_date_range(
        params.month.as_deref(),
        params.date_from.as_deref(),
        params.date_to.as_deref(),
    );
    let carryover_open = params.carryover_open.unwrap_or(false);
    let wo_date_condition = build_monitoring_date_condition(
        params.date_field.as_deref(),
        carryover_open,
        date_from.map(|_| "$1"),
        date_to.map(|_| "$2"),
    );

    let only_mapped_condition = if params.only_mapped.unwrap_or(false) {
        "AND EXISTS (SELECT 1 FROM jireh_technician_mappings jtm WHERE jtm.technician_id = t.id)"
    } else {
        ""
    };
    let tech_base_scope = auth_user.sql_base_scope_clause("t.base_id");
    let mut dyn_binds = crate::db::DynBindList::starting_at(4);
    let master_tech_base_clause =
        build_base_clause(&mut dyn_binds, params.bases.as_deref(), params.base_mode.as_deref(), None);
    let local_base_clause = build_uuid_list_clause(
        &mut dyn_binds,
        "t.base_id",
        false,
        params.filter_bases.as_deref(),
        params.base_id,
        params.filter_base_mode.as_deref(),
    );
    let contractor_clause = build_uuid_list_clause(
        &mut dyn_binds,
        "t.contractor_id",
        true,
        params.contractors.as_deref(),
        params.contractor_id,
        params.contractor_mode.as_deref(),
    );
    let technician_clause = build_uuid_list_clause(
        &mut dyn_binds,
        "t.id",
        false,
        params.technicians.as_deref(),
        params.technician_id,
        params.technician_mode.as_deref(),
    );
    let wo_base_scope = format!(
        "{} {}",
        auth_user.sql_base_scope_clause("wo.base_id"),
        auth_user.sql_system_scope_clause("wo.source_system")
    );

    let search_pattern = params
        .search
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", crate::db::escape_ilike_pattern(s)));

    let admin_patterns = crate::db::load_admin_origin_patterns(pool.as_ref()).await?;
    let admin_jtm_pred = crate::db::build_admin_origin_predicate_sql(
        &admin_patterns,
        &mut dyn_binds,
        "jtm2.jireh_tech_name",
    );

    let query_str = format!(
        r#"
        WITH target_techs AS (
            SELECT
                t.id,
                t.code,
                t.full_name,
                t.phone,
                t.is_active,
                t.base_id,
                COALESCE(b.name, 'Sin Base Asignada') AS base_name,
                b.code AS base_code,
                t.contractor_id,
                COALESCE(c.name, 'Empresa Propia') AS contractor_name
            FROM technicians t
            LEFT JOIN bases b ON b.id = t.base_id
            LEFT JOIN contractors c ON c.id = t.contractor_id
            WHERE t.crew_role = 'LIDER'
              AND ($3::text IS NULL OR (t.full_name ILIKE $3 OR t.code ILIKE $3))
              {}
              {}
              {}
              {}
              {}
              {}
        ),
        jtm_norm AS (
            SELECT DISTINCT
                jtm2.technician_id,
                UPPER(TRIM(jtm2.jireh_tech_name)) AS norm_name
            FROM jireh_technician_mappings jtm2
            JOIN target_techs tt ON tt.id = jtm2.technician_id
            WHERE NULLIF(TRIM(jtm2.jireh_tech_name), '') IS NOT NULL
              AND NOT ({})
        ),
        wo_links AS (
            SELECT
                wo.scheduled_technician_id AS tech_id,
                {} AS is_open,
                {} AS is_completed
            FROM work_orders wo
            JOIN target_techs tt ON tt.id = wo.scheduled_technician_id
            LEFT JOIN external_status_mappings esm
                 ON UPPER(TRIM(esm.source_system)) = UPPER(TRIM(COALESCE(wo.source_system, 'JIREH_SPS')))
                AND UPPER(TRIM(esm.external_status_name)) = UPPER(TRIM(wo.jireh_official_status))
            LEFT JOIN jantrar_order_statuses jos ON jos.id = esm.jantrar_status_id
            WHERE NOT wo.is_excluded_from_ense
              AND NOT ({})
              AND ({} OR {})
              {}
              {}
            UNION ALL
            SELECT
                jtm.technician_id AS tech_id,
                FALSE AS is_open,
                {} AS is_completed
            FROM work_orders wo
            JOIN jtm_norm jtm ON jtm.norm_name = UPPER(TRIM(wo.jireh_official_tech))
            LEFT JOIN external_status_mappings esm
                 ON UPPER(TRIM(esm.source_system)) = UPPER(TRIM(COALESCE(wo.source_system, 'JIREH_SPS')))
                AND UPPER(TRIM(esm.external_status_name)) = UPPER(TRIM(wo.jireh_official_status))
            LEFT JOIN jantrar_order_statuses jos ON jos.id = esm.jantrar_status_id
            WHERE NOT wo.is_excluded_from_ense
              AND NULLIF(TRIM(wo.jireh_official_tech), '') IS NOT NULL
              AND jtm.technician_id IS DISTINCT FROM wo.scheduled_technician_id
              AND {}
              AND NOT ({})
              {}
              {}
        ),
        tech_counts AS (
            SELECT
                wl.tech_id,
                COUNT(*)::int8 AS total_orders,
                COUNT(*) FILTER (WHERE wl.is_open)::int8 AS open_orders,
                COUNT(*) FILTER (WHERE wl.is_completed)::int8 AS completed_orders,
                0::int8 AS canceled_orders
            FROM wo_links wl
            GROUP BY wl.tech_id
        ),
        mapped_names AS (
            SELECT
                jtm.technician_id,
                string_agg(DISTINCT jtm.jireh_tech_name, ', ') AS mapped_system_names
            FROM jireh_technician_mappings jtm
            JOIN target_techs tt ON tt.id = jtm.technician_id
            GROUP BY jtm.technician_id
        )
        SELECT
            tt.id,
            tt.code,
            tt.full_name,
            tt.phone,
            tt.is_active,
            tt.base_id,
            tt.base_name,
            tt.base_code,
            tt.contractor_id,
            tt.contractor_name,
            mn.mapped_system_names,
            COALESCE(tc.total_orders, 0)::int8 AS total_orders,
            COALESCE(tc.open_orders, 0)::int8 AS open_orders,
            COALESCE(tc.completed_orders, 0)::int8 AS completed_orders,
            0::int8 AS canceled_orders
        FROM target_techs tt
        LEFT JOIN tech_counts tc ON tc.tech_id = tt.id
        LEFT JOIN mapped_names mn ON mn.technician_id = tt.id
        ORDER BY total_orders DESC, open_orders DESC, tt.full_name ASC
        "#,
        only_mapped_condition,
        tech_base_scope,
        master_tech_base_clause,
        local_base_clause,
        contractor_clause,
        technician_clause,
        admin_jtm_pred,
        MON_OPEN_PRED,
        MON_COMPLETED_PRED,
        MON_CANCELED_PRED,
        MON_OPEN_PRED,
        MON_COMPLETED_PRED,
        wo_date_condition,
        wo_base_scope,
        MON_COMPLETED_PRED,
        MON_COMPLETED_PRED,
        MON_CANCELED_PRED,
        wo_date_condition,
        wo_base_scope
    );

    let rows = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, TechnicianOpsCardRow>(&query_str)
            .bind(date_from)
            .bind(date_to)
            .bind(&search_pattern),
        dyn_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_technicians_realtime_tracking", e))?;

    // 2. Procesar cards y calcular métricas
    let only_with_orders = params.only_with_orders.unwrap_or(false);
    let mut technicians: Vec<TechnicianOpsCard> = Vec::new();
    let mut total_orders: i64 = 0;
    let mut total_open: i64 = 0;
    let mut total_completed: i64 = 0;
    let mut total_canceled: i64 = 0;
    let mut active_technicians_count: i64 = 0;

    let mut contractor_map: HashMap<Option<Uuid>, ContractorOpsSummary> = HashMap::new();

    for r in rows {
        if !r.is_active && r.total_orders == 0 {
            continue;
        }
        let mapped_names: Vec<String> = r.mapped_system_names
            .as_deref()
            .map(|s| s.split(',').map(|name| name.trim().to_string()).filter(|name| !name.is_empty()).collect())
            .unwrap_or_default();

        let rate = if r.total_orders > 0 {
            ((r.completed_orders as f64 / r.total_orders as f64) * 100.0).round()
        } else {
            0.0
        };

        if r.total_orders > 0 {
            active_technicians_count += 1;
        }

        total_orders += r.total_orders;
        total_open += r.open_orders;
        total_completed += r.completed_orders;
        total_canceled += r.canceled_orders;

        // Acumular por contratista
        let entry = contractor_map.entry(r.contractor_id).or_insert_with(|| ContractorOpsSummary {
            contractor_id: r.contractor_id,
            contractor_name: r.contractor_name.clone().unwrap_or_else(|| "Empresa Propia".to_string()),
            technicians_count: 0,
            active_technicians_count: 0,
            total_orders: 0,
            open_orders: 0,
            completed_orders: 0,
            canceled_orders: 0,
            completion_rate: 0.0,
        });
        entry.technicians_count += 1;
        if r.total_orders > 0 {
            entry.active_technicians_count += 1;
        }
        entry.total_orders += r.total_orders;
        entry.open_orders += r.open_orders;
        entry.completed_orders += r.completed_orders;
        entry.canceled_orders += r.canceled_orders;

        if !only_with_orders || r.total_orders > 0 {
            technicians.push(TechnicianOpsCard {
                id: r.id,
                code: r.code,
                full_name: r.full_name,
                phone: r.phone,
                is_active: r.is_active,
                base_id: r.base_id,
                base_name: r.base_name,
                base_code: r.base_code,
                contractor_id: r.contractor_id,
                contractor_name: r.contractor_name,
                mapped_system_names: mapped_names,
                total_orders: r.total_orders,
                open_orders: r.open_orders,
                completed_orders: r.completed_orders,
                canceled_orders: r.canceled_orders,
                completion_rate: rate,
            });
        }
    }

    // Calcular tasa de contratistas
    let mut contractors: Vec<ContractorOpsSummary> = contractor_map.into_values().map(|mut c| {
        c.completion_rate = if c.total_orders > 0 {
            ((c.completed_orders as f64 / c.total_orders as f64) * 100.0).round()
        } else {
            0.0
        };
        c
    }).collect();
    contractors.sort_by(|a, b| b.total_orders.cmp(&a.total_orders).then_with(|| a.contractor_name.cmp(&b.contractor_name)));

    let global_completion_rate = if total_orders > 0 {
        ((total_completed as f64 / total_orders as f64) * 100.0).round()
    } else {
        0.0
    };

    let total_technicians_count = technicians.len() as i64;

    Ok(Json(TechnicianOpsRealtimeResponse {
        kpis: TechnicianOpsKpis {
            total_orders,
            open_orders: total_open,
            completed_orders: total_completed,
            canceled_orders: total_canceled,
            completion_rate: global_completion_rate,
            active_technicians_count,
            total_technicians_count,
        },
        contractors,
        technicians,
    }))
}

/// Obtener listado detallado de órdenes asignadas / operadas por un técnico específico
pub async fn get_technician_orders(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Query(params): Query<TechnicianOrdersQueryParams>,
) -> Result<Json<Vec<WorkOrder>>, (StatusCode, String)> {
    require_any_perm(
        &auth_user,
        &[
            "can_view_technicians_monitor",
            "can_view_dashboard",
            "can_view_catalogs_masters",
            "can_view_catalog_technicians",
            "can_manage_catalog_technicians",
        ],
        "No tienes permiso para consultar órdenes de técnicos.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    if !auth_user.all_bases {
        let tech_bid = sqlx::query_scalar::<_, Option<Uuid>>("SELECT base_id FROM technicians WHERE id = $1")
            .bind(id)
            .fetch_optional(pool.as_ref())
            .await
            .map_err(|e| crate::errors::db_err("get_technician_orders check base", e))?
            .ok_or_else(|| (StatusCode::NOT_FOUND, "Técnico no encontrado.".to_string()))?;
        if !auth_user.can_access_base(tech_bid) {
            return Err((StatusCode::FORBIDDEN, "No tienes acceso a las órdenes de esta base.".to_string()));
        }
    }

    let (date_from, date_to) = parse_monitoring_date_range(
        params.month.as_deref(),
        params.date_from.as_deref(),
        params.date_to.as_deref(),
    );
    let carryover_open = params.carryover_open.unwrap_or(false);
    let date_condition = build_monitoring_date_condition(
        params.date_field.as_deref(),
        carryover_open,
        date_from.map(|_| "$2"),
        date_to.map(|_| "$3"),
    );

    let status_condition = match params.status_filter.as_deref() {
        Some("open") => format!("AND {}", MON_OPEN_PRED),
        Some("completed") => format!("AND {}", MON_COMPLETED_PRED),
        Some("canceled") => "AND FALSE".to_string(),
        _ => String::new(),
    };

    let admin_patterns = crate::db::load_admin_origin_patterns(pool.as_ref()).await?;
    let mut jtm_binds = crate::db::DynBindList::starting_at(2);
    let admin_jtm_pred = crate::db::build_admin_origin_predicate_sql(
        &admin_patterns,
        &mut jtm_binds,
        "jireh_tech_name",
    );
    let jtm_sql = format!(
        "SELECT DISTINCT UPPER(TRIM(jireh_tech_name)) FROM jireh_technician_mappings WHERE technician_id = $1 AND NULLIF(TRIM(jireh_tech_name), '') IS NOT NULL AND NOT ({})",
        admin_jtm_pred
    );
    let jtm_names: Vec<String> = crate::db::apply_dyn_binds_scalar(
        sqlx::query_scalar(&jtm_sql).bind(id),
        jtm_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_technician_orders load jtm", e))?;

    let mut dyn_binds = crate::db::DynBindList::starting_at(7);
    let wo_scope = format!(
        "{} {} {}",
        build_base_clause(&mut dyn_binds, params.bases.as_deref(), params.base_mode.as_deref(), None),
        auth_user.sql_base_scope_clause("wo.base_id"),
        auth_user.sql_system_scope_clause("wo.source_system")
    );
    let tech_match_clause = if jtm_names.is_empty() {
        "wo.scheduled_technician_id = $1".to_string()
    } else {
        let jtm_ph = dyn_binds.push_text_vec(jtm_names);
        format!(
            "(wo.scheduled_technician_id = $1 OR ({} AND NOT ({}) AND NULLIF(TRIM(wo.jireh_official_tech), '') IS NOT NULL AND UPPER(TRIM(wo.jireh_official_tech)) = ANY({}::text[])))",
            MON_COMPLETED_PRED, MON_CANCELED_PRED, jtm_ph
        )
    };
    let admin_origin_select = crate::db::build_admin_origin_predicate_sql(
        &admin_patterns,
        &mut dyn_binds,
        "wo.jireh_official_tech",
    );
    let search_pattern = params
        .search
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", crate::db::escape_ilike_pattern(s)));
    let limit = params.limit.unwrap_or(200).clamp(1, 500);
    let offset = params.offset.unwrap_or(0).max(0);

    let query_str = format!(
        r#"
        SELECT 
            wo.id, wo.internal_number, wo.customer_code, wo.sequential, wo.customer_name,
            wo.phone_primary, wo.phone_secondary, wo.identification, wo.equipment_details,
            wo.nap, wo.poste, wo.order_reason, wo.origin_notes,
            wo.base_id, b.name AS base_name, b.code AS base_code, wo.sector, wo.colonia,
            COALESCE(sec.name, wo.sectorization) AS sectorization,
            wo.address_detail, wo.order_type, wo.plan_name, wo.origin_registered_at,
            wo.origin_visit_date, wo.jireh_completed_at, wo.jireh_official_status,
            wo.jireh_official_tech, wo.scheduled_date, wo.scheduled_technician_id,
            t.full_name AS scheduled_technician_name, t.code AS scheduled_technician_code,
            jt.id AS jireh_mapped_technician_id,
            jt.full_name AS jireh_mapped_technician_name,
            jtc.name AS jireh_mapped_contractor_name,
            wo.mct_status_id, ms.name AS mct_status_name, ms.code AS mct_status_code,
            ms.color_hex AS mct_status_color, wo.priority_level,
            wo.is_excluded_from_ense, wo.exclusion_reason, wo.excluded_at,
            wo.source_system,
            wo.counts_toward_quota,
            wo.quota_exempt_reason,
            wo.version,
            ({}) AS is_admin_origin_tech,
            COALESCE(jos.target_tab, esm.operational_category) AS operational_category,
            jos.name AS jantrar_status_name,
            jos.color_hex AS jantrar_status_color,
            (CASE 
                WHEN UPPER(COALESCE(wo.jireh_official_status, '')) IN ('TERMINADO', 'FINALIZADO', 'REALIZADO', 'LIQUIDADO') OR ms.code = 'CERRADA_CONFIRMADA' THEN
                    GREATEST(0, (COALESCE(wo.jireh_completed_at::date, wo.updated_at::date, CURRENT_DATE) - COALESCE(wo.origin_registered_at::date, wo.created_at::date)))
                ELSE
                    GREATEST(0, (CURRENT_DATE - COALESCE(wo.origin_registered_at::date, wo.created_at::date)))
            END)::int AS days_elapsed,
            wo.created_at, wo.updated_at
        FROM work_orders wo
        LEFT JOIN external_status_mappings esm 
             ON UPPER(TRIM(esm.source_system)) = UPPER(TRIM(COALESCE(wo.source_system, 'JIREH_SPS')))
            AND UPPER(TRIM(esm.external_status_name)) = UPPER(TRIM(wo.jireh_official_status))
        LEFT JOIN jantrar_order_statuses jos ON jos.id = esm.jantrar_status_id
        LEFT JOIN bases b ON b.id = wo.base_id
        LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
        LEFT JOIN technicians t ON t.id = wo.scheduled_technician_id
        LEFT JOIN jireh_technician_mappings jtm ON jtm.jireh_tech_name = wo.jireh_official_tech
        LEFT JOIN technicians jt ON jt.id = jtm.technician_id
        LEFT JOIN contractors jtc ON jtc.id = jt.contractor_id
        LEFT JOIN jireh_colonia_sectors jcs ON UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(wo.colonia))
        LEFT JOIN sectors sec ON sec.id = jcs.sector_id
        WHERE NOT wo.is_excluded_from_ense
          AND NOT ({})
          AND ({} OR {})
          AND {}
          {}
          {}
          {}
          AND ($4::text IS NULL OR (
              wo.customer_code ILIKE $4 ESCAPE '\' OR 
              wo.customer_name ILIKE $4 ESCAPE '\' OR 
              wo.address_detail ILIKE $4 ESCAPE '\' OR 
              wo.colonia ILIKE $4 ESCAPE '\' OR 
              wo.order_type ILIKE $4 ESCAPE '\' OR
              wo.origin_notes ILIKE $4 ESCAPE '\'
          ))
        ORDER BY 
            ({}) DESC,
            COALESCE(wo.scheduled_date, (wo.jireh_completed_at AT TIME ZONE 'UTC')::date, (wo.origin_registered_at AT TIME ZONE 'UTC')::date, (wo.created_at AT TIME ZONE 'UTC')::date) DESC,
            wo.internal_number DESC
        LIMIT $5 OFFSET $6
        "#,
        admin_origin_select,
        MON_CANCELED_PRED,
        MON_OPEN_PRED,
        MON_COMPLETED_PRED,
        tech_match_clause,
        date_condition,
        status_condition,
        wo_scope,
        MON_OPEN_PRED
    );

    let orders = crate::db::apply_dyn_binds_as(
        sqlx::query_as::<_, WorkOrder>(&query_str)
            .bind(id)
            .bind(date_from)
            .bind(date_to)
            .bind(&search_pattern)
            .bind(limit)
            .bind(offset),
        dyn_binds.values(),
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_technician_orders", e))?;

    Ok(Json(orders))
}

#[derive(sqlx::FromRow)]
struct TechDependencyMetaRow {
    full_name: String,
    code: Option<String>,
    base_id: Option<Uuid>,
    base_name: Option<String>,
    is_active: bool,
    crew_role: String,
}

pub async fn get_technician_dependencies(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<TechnicianDependenciesReport>, (StatusCode, String)> {
    require_any_perm(
        &auth_user,
        &["can_view_catalog_technicians", "can_manage_catalog_technicians"],
        "No tienes permiso para consultar los vínculos operativos de técnicos.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let tech = sqlx::query_as::<_, TechDependencyMetaRow>(
        r#"
        SELECT t.full_name, t.code, t.base_id, b.name AS base_name, t.is_active, t.crew_role
        FROM technicians t
        LEFT JOIN bases b ON b.id = t.base_id
        WHERE t.id = $1
        "#,
    )
    .bind(id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_technician_dependencies lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Técnico no encontrado.".to_string()))?;

    if !auth_user.all_bases && !auth_user.can_access_base(tech.base_id) {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes acceso a la base operativa de este técnico.".to_string(),
        ));
    }

    let wo_scope = build_technician_wo_scope(&auth_user);

    let counts_sql = format!(
        r#"
        SELECT
            COUNT(*) FILTER (WHERE wo.scheduled_technician_id = $1 AND TRUE {wo_scope})::BIGINT AS scheduled_in_scope,
            COUNT(*) FILTER (
                WHERE (
                    wo.resolved_jireh_tech_id = $1
                    OR EXISTS (
                        SELECT 1 FROM jireh_technician_mappings jtm
                        WHERE jtm.technician_id = $1
                          AND UPPER(TRIM(jtm.jireh_tech_name)) = UPPER(TRIM(COALESCE(wo.jireh_official_tech, '')))
                    )
                )
                AND TRUE {wo_scope}
            )::BIGINT AS jireh_in_scope,
            COUNT(*) FILTER (
                WHERE (
                    wo.scheduled_technician_id = $1
                    OR wo.resolved_jireh_tech_id = $1
                    OR EXISTS (
                        SELECT 1 FROM jireh_technician_mappings jtm
                        WHERE jtm.technician_id = $1
                          AND UPPER(TRIM(jtm.jireh_tech_name)) = UPPER(TRIM(COALESCE(wo.jireh_official_tech, '')))
                    )
                )
                AND NOT (TRUE {wo_scope})
            )::BIGINT AS hidden_out_of_scope
        FROM work_orders wo
        WHERE wo.scheduled_technician_id = $1
           OR wo.resolved_jireh_tech_id = $1
           OR EXISTS (
               SELECT 1 FROM jireh_technician_mappings jtm
               WHERE jtm.technician_id = $1
                 AND UPPER(TRIM(jtm.jireh_tech_name)) = UPPER(TRIM(COALESCE(wo.jireh_official_tech, '')))
           )
        "#
    );
    let (scheduled_orders_count, jireh_linked_orders_count, hidden_scope_orders_count) =
        sqlx::query_as::<_, (i64, i64, i64)>(&counts_sql)
            .bind(id)
            .fetch_one(pool.as_ref())
            .await
            .map_err(|e| crate::errors::db_err("get_technician_dependencies order counts", e))?;

    let orders_sql = format!(
        r#"
        SELECT
            wo.id,
            wo.customer_code,
            wo.sequential,
            wo.customer_name,
            wo.source_system,
            b.name AS base_name,
            CASE
                WHEN wo.is_excluded_from_ense THEN 'Fuera de Área'
                WHEN wo.resolved_tab = 'EJECUTADA' OR COALESCE(ms.code, '') = 'CERRADA_CONFIRMADA' THEN 'OT ejecutadas'
                WHEN wo.resolved_tab = 'ANULADA' THEN 'Anuladas'
                WHEN wo.resolved_tab = 'ABIERTA' AND wo.scheduled_technician_id IS NOT NULL THEN 'OT con técnicos'
                WHEN wo.resolved_tab = 'ABIERTA' THEN 'Abiertas'
                ELSE COALESCE(wo.resolved_tab, 'Todas')
            END AS tab_bucket,
            wo.resolved_tab,
            wo.is_excluded_from_ense,
            wo.jireh_official_status,
            wo.jireh_official_tech,
            wo.scheduled_date,
            wo.scheduled_technician_id,
            st.full_name AS scheduled_technician_name,
            wo.resolved_jireh_tech_id,
            CASE
                WHEN wo.scheduled_technician_id = $1
                 AND (
                    wo.resolved_jireh_tech_id = $1
                    OR EXISTS (
                        SELECT 1 FROM jireh_technician_mappings jtm
                        WHERE jtm.technician_id = $1
                          AND UPPER(TRIM(jtm.jireh_tech_name)) = UPPER(TRIM(COALESCE(wo.jireh_official_tech, '')))
                    )
                 )
                THEN 'AMBOS'
                WHEN wo.scheduled_technician_id = $1 THEN 'PROGRAMADO'
                ELSE 'HOMOLOGADO_JIREH'
            END AS link_type
        FROM work_orders wo
        LEFT JOIN bases b ON b.id = wo.base_id
        LEFT JOIN technicians st ON st.id = wo.scheduled_technician_id
        LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
        WHERE (
            wo.scheduled_technician_id = $1
            OR wo.resolved_jireh_tech_id = $1
            OR EXISTS (
                SELECT 1 FROM jireh_technician_mappings jtm
                WHERE jtm.technician_id = $1
                  AND UPPER(TRIM(jtm.jireh_tech_name)) = UPPER(TRIM(COALESCE(wo.jireh_official_tech, '')))
            )
        )
        {wo_scope}
        ORDER BY
            CASE WHEN wo.resolved_tab = 'ABIERTA' AND NOT wo.is_excluded_from_ense THEN 0 ELSE 1 END ASC,
            CASE WHEN wo.scheduled_technician_id = $1 THEN 0 ELSE 1 END ASC,
            COALESCE(wo.scheduled_date, wo.order_date, wo.created_at::date) DESC
        LIMIT 200
        "#
    );
    let orders = sqlx::query_as::<_, TechnicianDependencyOrder>(&orders_sql)
        .bind(id)
        .fetch_all(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("get_technician_dependencies orders", e))?;

    let route_sql = format!(
        r#"
        SELECT
            trh.id,
            trh.work_order_id,
            CASE WHEN TRUE {wo_scope} THEN wo.customer_code ELSE NULL END AS customer_code,
            CASE WHEN TRUE {wo_scope} THEN wo.sequential ELSE NULL END AS sequential,
            CASE WHEN TRUE {wo_scope} THEN wo.customer_name ELSE 'Orden en ámbito restringido' END AS customer_name,
            CASE WHEN TRUE {wo_scope} THEN wo.source_system ELSE NULL END AS source_system,
            CASE
                WHEN NOT (TRUE {wo_scope}) THEN 'Ámbito restringido'
                WHEN wo.is_excluded_from_ense THEN 'Fuera de Área'
                WHEN wo.resolved_tab = 'EJECUTADA' OR COALESCE(ms.code, '') = 'CERRADA_CONFIRMADA' THEN 'OT ejecutadas'
                WHEN wo.resolved_tab = 'ANULADA' THEN 'Anuladas'
                WHEN wo.resolved_tab = 'ABIERTA' AND wo.scheduled_technician_id IS NOT NULL THEN 'OT con técnicos'
                WHEN wo.resolved_tab = 'ABIERTA' THEN 'Abiertas'
                ELSE COALESCE(wo.resolved_tab, 'Todas')
            END AS tab_bucket,
            trh.route_date,
            trh.outcome,
            trh.mct_label_snapshot,
            trh.is_valid,
            NOT (TRUE {wo_scope}) AS masked_scope
        FROM technician_route_history trh
        JOIN work_orders wo ON wo.id = trh.work_order_id
        LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
        WHERE trh.technician_id = $1
        ORDER BY trh.route_date DESC, trh.created_at DESC
        LIMIT 100
        "#
    );
    let route_history = sqlx::query_as::<_, TechnicianRouteDependency>(&route_sql)
        .bind(id)
        .fetch_all(pool.as_ref())
        .await
        .map_err(|e| crate::errors::db_err("get_technician_dependencies routes", e))?;

    let route_history_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM technician_route_history WHERE technician_id = $1",
    )
    .bind(id)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_technician_dependencies route count", e))?;

    let daily_assignments = sqlx::query_as::<_, TechnicianDailyDependency>(
        r#"
        SELECT
            tda.id,
            tda.work_date,
            tda.assigned_category_code,
            tda.role_source,
            tda.adjusted_quota,
            tda.shortage_justified,
            tda.shortage_justification_note
        FROM technician_daily_assignments tda
        WHERE tda.technician_id = $1
          AND (
              tda.role_source <> 'FREE'
              OR NULLIF(TRIM(COALESCE(tda.assigned_category_code, '')), '') IS NOT NULL
              OR tda.adjusted_quota IS NOT NULL
              OR tda.shortage_justified = TRUE
              OR EXISTS (
                  SELECT 1 FROM technician_route_history trh
                  WHERE trh.technician_id = tda.technician_id
                    AND trh.route_date = tda.work_date
              )
          )
        ORDER BY tda.work_date DESC
        LIMIT 100
        "#,
    )
    .bind(id)
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_technician_dependencies daily", e))?;

    let (daily_assignments_count, cleanable_free_daily_count) = sqlx::query_as::<_, (i64, i64)>(
        r#"
        SELECT
            COUNT(*) FILTER (
                WHERE tda.role_source <> 'FREE'
                   OR NULLIF(TRIM(COALESCE(tda.assigned_category_code, '')), '') IS NOT NULL
                   OR tda.adjusted_quota IS NOT NULL
                   OR tda.shortage_justified = TRUE
                   OR EXISTS (
                       SELECT 1 FROM technician_route_history trh
                       WHERE trh.technician_id = tda.technician_id
                         AND trh.route_date = tda.work_date
                   )
            )::BIGINT AS real_daily_cnt,
            COUNT(*) FILTER (
                WHERE tda.role_source = 'FREE'
                  AND NULLIF(TRIM(COALESCE(tda.assigned_category_code, '')), '') IS NULL
                  AND tda.adjusted_quota IS NULL
                  AND tda.shortage_justified = FALSE
                  AND NOT EXISTS (
                      SELECT 1 FROM technician_route_history trh
                      WHERE trh.technician_id = tda.technician_id
                        AND trh.route_date = tda.work_date
                  )
            )::BIGINT AS free_empty_cnt
        FROM technician_daily_assignments tda
        WHERE tda.technician_id = $1
        "#,
    )
    .bind(id)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_technician_dependencies daily counts", e))?;

    let checklists = sqlx::query_as::<_, TechnicianChecklistDependency>(
        r#"
        SELECT
            ci.id,
            ci.template_name_snapshot,
            ci.inspection_date,
            ci.result_status,
            ci.score_pct::DOUBLE PRECISION AS score_pct,
            CASE
                WHEN ci.technician_id = $1 THEN 'TITULAR'
                ELSE 'AUXILIAR'
            END AS role_in_checklist
        FROM checklist_inspections ci
        WHERE ci.technician_id = $1
           OR EXISTS (
               SELECT 1 FROM checklist_inspection_assistants cia
               WHERE cia.inspection_id = ci.id
                 AND cia.technician_id = $1
           )
        ORDER BY ci.inspection_date DESC, ci.created_at DESC
        LIMIT 100
        "#,
    )
    .bind(id)
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_technician_dependencies checklists", e))?;

    let checklists_count: i64 = sqlx::query_scalar(
        r#"
        SELECT (
            (SELECT COUNT(*) FROM checklist_inspections WHERE technician_id = $1)
            + (SELECT COUNT(*) FROM checklist_inspection_assistants WHERE technician_id = $1)
        )
        "#,
    )
    .bind(id)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_technician_dependencies checklist count", e))?;

    let jireh_mappings = sqlx::query_as::<_, TechnicianJirehMappingDependency>(
        r#"
        SELECT
            jtm.id,
            jtm.jireh_tech_name,
            COALESCE(
                (
                    SELECT COUNT(*)::BIGINT
                    FROM work_orders wo
                    WHERE UPPER(TRIM(COALESCE(wo.jireh_official_tech, ''))) = UPPER(TRIM(jtm.jireh_tech_name))
                ),
                0
            ) AS linked_orders_count
        FROM jireh_technician_mappings jtm
        WHERE jtm.technician_id = $1
        ORDER BY linked_orders_count DESC, jtm.jireh_tech_name ASC
        "#,
    )
    .bind(id)
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_technician_dependencies jtm", e))?;

    let jireh_mappings_count = jireh_mappings.len() as i64;

    let mut blocking_reasons: Vec<String> = Vec::new();
    if route_history_count > 0 {
        blocking_reasons.push(format!(
            "Registra {route_history_count} evento(s) en historial diario de rutas (protegido por integridad)."
        ));
    }
    if daily_assignments_count > 0 {
        blocking_reasons.push(format!(
            "Registra {daily_assignments_count} turno(s) o ajuste(s) de cuota diaria (protegido por integridad)."
        ));
    }
    if checklists_count > 0 {
        blocking_reasons.push(format!(
            "Registra {checklists_count} auditoría(s) o checklist(s) aplicado(s) (protegido para trazabilidad)."
        ));
    }
    if hidden_scope_orders_count > 0 && !auth_user.all_systems {
        blocking_reasons.push(format!(
            "Tiene {hidden_scope_orders_count} orden(es) vinculada(s) en sistemas o bases fuera de tu alcance."
        ));
    }

    let can_delete = route_history_count == 0
        && daily_assignments_count == 0
        && checklists_count == 0
        && (auth_user.all_systems || hidden_scope_orders_count == 0);

    Ok(Json(TechnicianDependenciesReport {
        technician_id: id,
        full_name: tech.full_name,
        code: tech.code,
        is_active: tech.is_active,
        crew_role: tech.crew_role,
        base_name: tech.base_name,
        can_delete,
        blocking_reasons,
        scheduled_orders_count,
        jireh_linked_orders_count,
        route_history_count,
        daily_assignments_count,
        cleanable_free_daily_count,
        checklists_count,
        jireh_mappings_count,
        hidden_scope_orders_count,
        orders,
        route_history,
        daily_assignments,
        checklists,
        jireh_mappings,
    }))
}

pub async fn sync_technician_jireh_links(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<SyncTechJirehLinksResponse>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "Solo usuarios de Gerencia / Gobernanza Global pueden limpiar vínculos JIREH residuales.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("sync_technician_jireh_links begin tx", e))?;

    let tech_meta = sqlx::query_as::<_, (String, Option<Uuid>)>(
        "SELECT full_name, base_id FROM technicians WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("sync_technician_jireh_links lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Técnico no encontrado.".to_string()))?;

    let res = sqlx::query(
        r#"
        UPDATE work_orders wo
        SET resolved_jireh_tech_id = NULL
        WHERE wo.resolved_jireh_tech_id = $1
          AND NOT EXISTS (
              SELECT 1 FROM jireh_technician_mappings jtm
              WHERE jtm.technician_id = $1
                AND UPPER(TRIM(jtm.jireh_tech_name)) = UPPER(TRIM(COALESCE(wo.jireh_official_tech, '')))
          )
        "#,
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("sync_technician_jireh_links update", e))?;

    let cleared = res.rows_affected() as i64;
    if cleared > 0 {
        let details = format!(
            "Se limpiaron {} referencia(s) residuales de JIREH apuntando al técnico '{}'.",
            cleared, tech_meta.0
        );
        crate::audit::log_actor_event_tx(
            &mut tx,
            &auth_user,
            crate::audit::ActivityEvent {
                module: "GOBERNANZA",
                action_type: "TECNICO_JIREH_HUERFANO_LIMPIO",
                title: "Vínculo JIREH residual sincronizado",
                details: Some(&details),
                base_id: tech_meta.1,
                target_label: Some(&tech_meta.0),
                ..Default::default()
            },
        )
        .await?;
    }

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("sync_technician_jireh_links commit", e))?;

    let message = if cleared == 0 {
        "No había referencias residuales pendientes de limpiar.".to_string()
    } else {
        format!(
            "Se limpiaron {} vínculo(s) JIREH residuales de {}. Las órdenes y sus bitácoras permanecen intactas.",
            cleared, tech_meta.0
        )
    };

    Ok(Json(SyncTechJirehLinksResponse {
        cleared_orders_count: cleared,
        message,
    }))
}

pub async fn governance_delete_technician(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<GovernanceDeleteTechnicianRequest>,
) -> Result<Json<GovernanceDeleteTechnicianResponse>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "Solo usuarios de Gerencia / Gobernanza Global pueden ejecutar la depuración y eliminación definitiva de técnicos.",
    )?;

    let clean_reason = payload.reason.trim();
    if clean_reason.chars().count() < 5 {
        return Err((
            StatusCode::BAD_REQUEST,
            "Debes ingresar un motivo de eliminación de al menos 5 caracteres.".to_string(),
        ));
    }
    if clean_reason.chars().count() > 500 {
        return Err((
            StatusCode::BAD_REQUEST,
            "El motivo de eliminación no debe exceder 500 caracteres.".to_string(),
        ));
    }

    let pool = crate::db::require_pool(&pool)?;

    super::settings::verify_gerente_password_or_log(
        pool.as_ref(),
        &auth_user,
        &payload.confirm_password,
        super::settings::GerenteAuthCheckOpts {
            empty_error_msg: "Debes ingresar tu contraseña actual para confirmar la eliminación definitiva.",
            reject_action_type: "TECNICO_PURGA_RECHAZADA",
            reject_title: "Contraseña inválida al intentar eliminar técnico por Gobernanza",
            reject_details: "El usuario de Gerencia intentó eliminar definitivamente un técnico, pero la contraseña ingresada no coincidió.",
            incorrect_error_msg: "La contraseña ingresada es incorrecta. La eliminación fue cancelada.",
        },
    )
    .await?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("governance_delete_technician begin tx", e))?;

    let tech_row = sqlx::query_as::<_, (Option<String>, String, Option<Uuid>, Option<Uuid>, String, bool)>(
        "SELECT code, full_name, base_id, contractor_id, crew_role, is_active FROM technicians WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("governance_delete_technician lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Técnico no encontrado.".to_string()))?;

    let (tech_code, tech_name, tech_base_id, tech_contractor_id, tech_crew_role, tech_was_active) = tech_row;

    let checklist_history_count: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM checklist_inspections WHERE technician_id = $1) + (SELECT COUNT(*) FROM checklist_inspection_assistants WHERE technician_id = $1)",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("governance_delete_technician checklists", e))?;

    if checklist_history_count > 0 {
        return Err((
            StatusCode::CONFLICT,
            format!(
                "Este técnico registra {} auditoría(s)/checklist(s) protegidas por trazabilidad. Para no alterar auditorías históricas, desactívalo en lugar de eliminarlo.",
                checklist_history_count
            ),
        ));
    }

    #[derive(sqlx::FromRow, serde::Serialize)]
    struct RouteArchiveRow {
        id: Uuid,
        work_order_id: Uuid,
        customer_code: Option<String>,
        sequential: Option<String>,
        route_date: NaiveDate,
        outcome: String,
        mct_label_snapshot: Option<String>,
        notes: Option<String>,
        is_valid: bool,
    }

    let route_archive = sqlx::query_as::<_, RouteArchiveRow>(
        r#"
        SELECT
            trh.id, trh.work_order_id, wo.customer_code, wo.sequential,
            trh.route_date, trh.outcome, trh.mct_label_snapshot, trh.notes, trh.is_valid
        FROM technician_route_history trh
        LEFT JOIN work_orders wo ON wo.id = trh.work_order_id
        WHERE trh.technician_id = $1
        ORDER BY trh.route_date DESC, trh.created_at DESC
        "#,
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("governance_delete_technician route archive", e))?;

    #[derive(sqlx::FromRow, serde::Serialize)]
    struct DailyArchiveRow {
        id: Uuid,
        work_date: NaiveDate,
        assigned_category_code: Option<String>,
        role_source: String,
        adjusted_quota: Option<i32>,
        shortage_justified: bool,
        shortage_justification_note: Option<String>,
    }

    let daily_archive = sqlx::query_as::<_, DailyArchiveRow>(
        r#"
        SELECT
            id, work_date, assigned_category_code, role_source,
            adjusted_quota, shortage_justified, shortage_justification_note
        FROM technician_daily_assignments
        WHERE technician_id = $1
        ORDER BY work_date DESC
        "#,
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("governance_delete_technician daily archive", e))?;

    let jireh_mapping_names: Vec<String> = sqlx::query_scalar(
        "SELECT jireh_tech_name FROM jireh_technician_mappings WHERE technician_id = $1 ORDER BY jireh_tech_name ASC",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("governance_delete_technician jtm", e))?;

    let unlinked_sched = sqlx::query(
        "UPDATE work_orders SET scheduled_technician_id = NULL WHERE scheduled_technician_id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("governance_delete_technician unlink sched", e))?
    .rows_affected() as i64;

    let cleared_jireh = sqlx::query(
        "UPDATE work_orders SET resolved_jireh_tech_id = NULL WHERE resolved_jireh_tech_id = $1",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("governance_delete_technician unlink jireh", e))?
    .rows_affected() as i64;

    let removed_jireh_mappings = sqlx::query("DELETE FROM jireh_technician_mappings WHERE technician_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("governance_delete_technician delete jtm", e))?
        .rows_affected() as i64;

    let archived_route_events = sqlx::query("DELETE FROM technician_route_history WHERE technician_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("governance_delete_technician delete routes", e))?
        .rows_affected() as i64;

    let archived_daily_assignments = sqlx::query("DELETE FROM technician_daily_assignments WHERE technician_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("governance_delete_technician delete daily", e))?
        .rows_affected() as i64;

    sqlx::query("DELETE FROM technicians WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("governance_delete_technician delete tech", e))?;

    let details = format!(
        "Eliminación definitiva por Gobernanza de '{}' (DNI: {}). Motivo: {}. OTs prog. desvinculadas: {}, vínculos JIREH limpiados: {}, rutas respaldadas en log: {}, turnos respaldados: {}, mapeos JIREH: {}. Todas las bitácoras de OTs y logs previos permanecen intactos.",
        tech_name,
        tech_code.as_deref().unwrap_or("SIN DNI"),
        clean_reason,
        unlinked_sched,
        cleared_jireh,
        archived_route_events,
        archived_daily_assignments,
        removed_jireh_mappings,
    );

    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "TECNICO_PURGADO_GOBERNANZA",
            title: "Técnico eliminado definitivamente por Gobernanza",
            details: Some(&details),
            base_id: tech_base_id,
            target_label: Some(&tech_name),
            before_data: Some(serde_json::json!({
                "id": id,
                "code": &tech_code,
                "full_name": &tech_name,
                "base_id": tech_base_id,
                "contractor_id": tech_contractor_id,
                "crew_role": &tech_crew_role,
                "is_active": tech_was_active,
                "reason": clean_reason,
                "jireh_mappings": jireh_mapping_names,
                "route_history_snapshot": route_archive,
                "daily_assignments_snapshot": daily_archive,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("governance_delete_technician commit", e))?;

    Ok(Json(GovernanceDeleteTechnicianResponse {
        success: true,
        technician_id: id,
        full_name: tech_name.clone(),
        unlinked_scheduled_orders: unlinked_sched,
        cleared_jireh_links: cleared_jireh,
        archived_route_events,
        archived_daily_assignments,
        removed_jireh_mappings,
        message: format!(
            "Técnico '{}' eliminado definitivamente. Todas las órdenes, bitácoras y menciones previas permanecen intactas y el detalle de rutas/turnos quedó archivado en Logs de Actividad.",
            tech_name
        ),
    }))
}

#[derive(sqlx::FromRow)]
struct TechAvailMetaRow {
    technician_id: Uuid,
    full_name: String,
    code: Option<String>,
    base_id: Option<Uuid>,
    base_name: String,
    contractor_id: Option<Uuid>,
    contractor_name: Option<String>,
    allow_mixed_categories: bool,
    allow_mct_exceptions: bool,
    default_daily_limit: Option<i32>,
    default_category_code: Option<String>,
    warranty_category_codes: Vec<String>,
}

#[derive(sqlx::FromRow)]
struct DailyAssignDbRow {
    technician_id: Uuid,
    assigned_category_code: Option<String>,
    role_source: String,
}

#[derive(sqlx::FromRow)]
struct DayOrderCatCountRow {
    technician_id: Uuid,
    category_code: String,
    category_name: String,
    counted_cnt: i64,
    exempt_cnt: i64,
    executed_cnt: i64,
}

async fn query_technicians_daily_availability(
    pool: &PgPool,
    auth_user: &AuthenticatedUser,
    work_date: NaiveDate,
    only_tech_id: Option<Uuid>,
) -> Result<Vec<TechnicianDailyAvailability>, (StatusCode, String)> {
    let tech_base_clause = auth_user.sql_base_scope_clause("t.base_id");
    let wo_scope_clause = format!(
        "{} {}",
        auth_user.sql_base_scope_clause("wo.base_id"),
        auth_user.sql_system_scope_clause("wo.source_system")
    );
    let techs_sql = format!(
        r#"
        SELECT
            t.id AS technician_id,
            t.full_name,
            t.code,
            t.base_id,
            COALESCE(b.name, 'Sin Base Asignada') AS base_name,
            t.contractor_id,
            c.name AS contractor_name,
            COALESCE(c.allow_mixed_categories, TRUE) AS allow_mixed_categories,
            COALESCE(c.allow_mct_exceptions, TRUE) AS allow_mct_exceptions,
            c.default_daily_limit,
            t.default_category_code,
            COALESCE(c.warranty_category_codes, '{{}}') AS warranty_category_codes
        FROM technicians t
        LEFT JOIN bases b ON b.id = t.base_id
        LEFT JOIN contractors c ON c.id = t.contractor_id
        WHERE t.is_active = TRUE
          AND t.crew_role = 'LIDER'
          AND ($1::uuid IS NULL OR t.id = $1)
          {}
        ORDER BY t.full_name ASC
        "#,
        tech_base_clause
    );
    let techs = sqlx::query_as::<_, TechAvailMetaRow>(&techs_sql)
        .bind(only_tech_id)
        .fetch_all(pool)
        .await
        .map_err(|e| crate::errors::db_err("query_technicians_daily_availability techs", e))?;

    let limits = sqlx::query_as::<_, ContractorCategoryLimit>(
        r#"
        SELECT
            ccl.id,
            ccl.contractor_id,
            ccl.category_code,
            COALESCE(os.name, ccl.category_code) AS category_name,
            ccl.daily_max_orders
        FROM contractor_category_limits ccl
        LEFT JOIN operation_subcategories os ON UPPER(TRIM(os.code)) = UPPER(TRIM(ccl.category_code))
        ORDER BY COALESCE(os.name, ccl.category_code) ASC
        "#,
    )
    .fetch_all(pool)
    .await
    .map_err(|e| crate::errors::db_err("query_technicians_daily_availability limits", e))?;

    let mut limits_by_contractor: HashMap<Uuid, Vec<ContractorCategoryLimit>> = HashMap::new();
    for l in limits {
        limits_by_contractor.entry(l.contractor_id).or_default().push(l);
    }

    let mut groups_by_contractor =
        crate::routes::companies::load_quota_groups_map(pool, None).await?;

    let subcats: Vec<(String, String)> = sqlx::query_as(
        "SELECT UPPER(TRIM(code)) AS code, name FROM operation_subcategories",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| crate::errors::db_err("query_technicians_daily_availability subcats", e))?;
    let subcat_names: HashMap<String, String> = subcats.into_iter().collect();

    let daily_rows = sqlx::query_as::<_, DailyAssignDbRow>(
        r#"
        SELECT technician_id, assigned_category_code, role_source
        FROM technician_daily_assignments
        WHERE work_date = $1
          AND ($2::uuid IS NULL OR technician_id = $2)
        "#,
    )
    .bind(work_date)
    .bind(only_tech_id)
    .fetch_all(pool)
    .await
    .map_err(|e| crate::errors::db_err("query_technicians_daily_availability daily_rows", e))?;
    let daily_map: HashMap<Uuid, DailyAssignDbRow> = daily_rows
        .into_iter()
        .map(|r| (r.technician_id, r))
        .collect();

    let count_sql = format!(
        r#"
        WITH day_orders AS (
            SELECT
                trh.technician_id,
                trh.work_order_id,
                COALESCE(trh.counts_toward_quota, TRUE) AS counts_toward_quota
            FROM technician_route_history trh
            JOIN work_orders wo ON wo.id = trh.work_order_id
            WHERE trh.is_valid = TRUE
              AND trh.route_date = $1
              AND NOT wo.is_excluded_from_ense
              AND ($2::uuid IS NULL OR trh.technician_id = $2)
              {}
            UNION ALL
            SELECT
                wo.scheduled_technician_id AS technician_id,
                wo.id AS work_order_id,
                COALESCE(wo.counts_toward_quota, TRUE) AS counts_toward_quota
            FROM work_orders wo
            WHERE NOT wo.is_excluded_from_ense
              AND wo.scheduled_technician_id IS NOT NULL
              AND wo.scheduled_date = $1
              AND ($2::uuid IS NULL OR wo.scheduled_technician_id = $2)
              {}
              AND NOT EXISTS (
                  SELECT 1 FROM technician_route_history trh2
                  WHERE trh2.work_order_id = wo.id
                    AND trh2.technician_id = wo.scheduled_technician_id
                    AND trh2.route_date = wo.scheduled_date
              )
        )
        SELECT
            d.technician_id,
            UPPER(TRIM(COALESCE(NULLIF(TRIM(otc.operation_category), ''), 'SIN_CATEGORIA'))) AS category_code,
            COALESCE(os.name, NULLIF(TRIM(otc.operation_category), ''), 'Sin Clasificar') AS category_name,
            COUNT(*) FILTER (WHERE d.counts_toward_quota)::bigint AS counted_cnt,
            COUNT(*) FILTER (WHERE NOT d.counts_toward_quota)::bigint AS exempt_cnt,
            COUNT(*) FILTER (
                WHERE COALESCE(jos.target_tab, esm.operational_category) = 'EJECUTADA'
                   OR UPPER(COALESCE(wo.jireh_official_status, '')) IN ('TERMINADO', 'FINALIZADO', 'CERRADO', 'CONTROL DE CALIDAD', 'REALIZADO', 'LIQUIDADO')
            )::bigint AS executed_cnt
        FROM day_orders d
        JOIN work_orders wo ON wo.id = d.work_order_id
        LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.name)) = UPPER(TRIM(wo.order_type))
        LEFT JOIN operation_subcategories os ON UPPER(TRIM(os.code)) = UPPER(TRIM(otc.operation_category))
        LEFT JOIN external_status_mappings esm
             ON UPPER(TRIM(esm.source_system)) = UPPER(TRIM(COALESCE(wo.source_system, 'JIREH_SPS')))
            AND UPPER(TRIM(esm.external_status_name)) = UPPER(TRIM(wo.jireh_official_status))
        LEFT JOIN jantrar_order_statuses jos ON jos.id = esm.jantrar_status_id
        GROUP BY 1, 2, 3
        ORDER BY counted_cnt DESC
        "#,
        wo_scope_clause, wo_scope_clause
    );
    let count_rows = sqlx::query_as::<_, DayOrderCatCountRow>(&count_sql)
        .bind(work_date)
        .bind(only_tech_id)
        .fetch_all(pool)
        .await
        .map_err(|e| crate::errors::db_err("query_technicians_daily_availability counts", e))?;

    let mut counts_by_tech: HashMap<Uuid, Vec<DayOrderCatCountRow>> = HashMap::new();
    for cr in count_rows {
        counts_by_tech.entry(cr.technician_id).or_default().push(cr);
    }

    // Órdenes abiertas previas sin cerrar en origen (Sección 6: advertencia preventiva no bloqueante)
    #[derive(sqlx::FromRow)]
    struct PriorOpenDbRow {
        technician_id: Uuid,
        id: Uuid,
        customer_code: String,
        sequential: Option<String>,
        customer_name: Option<String>,
        order_type: String,
        scheduled_date: Option<NaiveDate>,
        total_prior_open: i64,
        oldest_date: Option<NaiveDate>,
        rn: i64,
    }

    let prior_sql = format!(
        r#"
        WITH raw_prior AS (
            SELECT
                wo.scheduled_technician_id AS technician_id,
                wo.id,
                wo.customer_code,
                wo.sequential,
                wo.customer_name,
                wo.order_type,
                wo.scheduled_date,
                COUNT(*) OVER (PARTITION BY wo.scheduled_technician_id)::bigint AS total_prior_open,
                MIN(COALESCE(wo.scheduled_date, wo.order_date)) OVER (PARTITION BY wo.scheduled_technician_id) AS oldest_date,
                ROW_NUMBER() OVER (
                    PARTITION BY wo.scheduled_technician_id
                    ORDER BY COALESCE(wo.scheduled_date, wo.order_date) ASC, wo.customer_code ASC
                )::bigint AS rn
            FROM work_orders wo
            WHERE NOT wo.is_excluded_from_ense
              AND wo.resolved_tab = 'ABIERTA'
              AND wo.scheduled_technician_id IS NOT NULL
              AND wo.scheduled_date IS NOT NULL
              AND wo.scheduled_date < $1
              AND ($2::uuid IS NULL OR wo.scheduled_technician_id = $2)
              {}
        )
        SELECT * FROM raw_prior WHERE rn <= 5
        "#,
        wo_scope_clause
    );
    let prior_open_rows = sqlx::query_as::<_, PriorOpenDbRow>(&prior_sql)
        .bind(work_date)
        .bind(only_tech_id)
        .fetch_all(pool)
        .await
        .map_err(|e| crate::errors::db_err("query_technicians_daily_availability prior_open", e))?;

    let mut prior_open_by_tech: HashMap<Uuid, (i64, Option<NaiveDate>, Vec<PriorOpenOrderHint>)> =
        HashMap::new();
    for pr in prior_open_rows {
        let _ = pr.rn;
        let entry = prior_open_by_tech
            .entry(pr.technician_id)
            .or_insert((pr.total_prior_open, pr.oldest_date, Vec::new()));
        entry.2.push(PriorOpenOrderHint {
            id: pr.id,
            customer_code: pr.customer_code,
            sequential: pr.sequential,
            customer_name: pr.customer_name,
            order_type: pr.order_type,
            scheduled_date: pr.scheduled_date,
        });
    }

    let mut out = Vec::with_capacity(techs.len());
    for t in techs {
        let cat_limits = t
            .contractor_id
            .and_then(|cid| limits_by_contractor.get(&cid))
            .cloned()
            .unwrap_or_default();
        let quota_groups = t
            .contractor_id
            .and_then(|cid| groups_by_contractor.get(&cid))
            .cloned()
            .unwrap_or_default();

        let limit_lookup: HashMap<String, i32> = cat_limits
            .iter()
            .map(|l| (l.category_code.trim().to_uppercase(), l.daily_max_orders))
            .collect();

        let tech_day_rows = counts_by_tech.remove(&t.technician_id).unwrap_or_default();
        let current_assigned_count: i64 = tech_day_rows.iter().map(|r| r.counted_cnt).sum();
        let exempt_assigned_count: i64 = tech_day_rows.iter().map(|r| r.exempt_cnt).sum();
        let current_executed_count: i64 = tech_day_rows.iter().map(|r| r.executed_cnt).sum();

        let category_counts: Vec<TechnicianCategoryCount> = tech_day_rows
            .iter()
            .filter(|r| r.counted_cnt > 0)
            .map(|r| {
                let grp = crate::routes::companies::resolve_quota_group_for_category(
                    &r.category_code,
                    &quota_groups,
                );
                let cap = grp
                    .map(|g| g.daily_max_orders)
                    .or_else(|| limit_lookup.get(&r.category_code).copied())
                    .or(t.default_daily_limit);
                TechnicianCategoryCount {
                    category_code: r.category_code.clone(),
                    category_name: r.category_name.clone(),
                    count: r.counted_cnt,
                    daily_max_orders: cap,
                }
            })
            .collect();

        let explicit = daily_map.get(&t.technician_id);
        let mut assigned_code = explicit
            .and_then(|d| d.assigned_category_code.as_ref())
            .map(|s| s.trim().to_uppercase())
            .filter(|s| !s.is_empty());
        let mut role_source = if assigned_code.is_some() {
            explicit.map(|d| d.role_source.clone()).unwrap_or_else(|| "AUTO_FIRST_ORDER".to_string())
        } else {
            "FREE".to_string()
        };

        if !quota_groups.is_empty() {
            if let Some(ref ac) = assigned_code {
                if !quota_groups.iter().any(|g| g.code.to_uppercase() == *ac)
                    && let Some(g) = crate::routes::companies::resolve_quota_group_for_category(ac, &quota_groups) {
                        assigned_code = Some(g.code.clone());
                    }
            } else if !t.allow_mixed_categories {
                let mut distinct_groups: std::collections::HashSet<String> = std::collections::HashSet::new();
                for r in tech_day_rows.iter().filter(|r| r.counted_cnt > 0) {
                    if let Some(g) = crate::routes::companies::resolve_quota_group_for_category(&r.category_code, &quota_groups) {
                        distinct_groups.insert(g.code.clone());
                    }
                }
                if distinct_groups.len() == 1 {
                    assigned_code = distinct_groups.into_iter().next();
                    role_source = "AUTO_FIRST_ORDER".to_string();
                }
            }
        } else if assigned_code.is_none() && !t.allow_mixed_categories {
            let known_cats: Vec<&DayOrderCatCountRow> = tech_day_rows
                .iter()
                .filter(|r| r.counted_cnt > 0 && r.category_code != "SIN_CATEGORIA")
                .collect();
            if known_cats.len() == 1 {
                assigned_code = Some(known_cats[0].category_code.clone());
                role_source = "AUTO_FIRST_ORDER".to_string();
            }
        }

        let matched_group = assigned_code
            .as_ref()
            .and_then(|ac| quota_groups.iter().find(|g| g.code.to_uppercase() == *ac));

        let assigned_category_name = matched_group
            .map(|g| g.name.clone())
            .or_else(|| {
                assigned_code
                    .as_ref()
                    .map(|c| subcat_names.get(c).cloned().unwrap_or_else(|| c.clone()))
            });

        let contract_daily_limit = matched_group
            .map(|g| g.daily_max_orders)
            .or_else(|| {
                assigned_code
                    .as_ref()
                    .and_then(|c| limit_lookup.get(c).copied())
            })
            .or(t.default_daily_limit);

        let (prior_open_orders_count, oldest_prior_open_date, prior_open_sample) =
            prior_open_by_tech
                .remove(&t.technician_id)
                .unwrap_or((0, None, Vec::new()));

        out.push(TechnicianDailyAvailability {
            technician_id: t.technician_id,
            full_name: t.full_name,
            code: t.code,
            base_id: t.base_id,
            base_name: t.base_name,
            contractor_id: t.contractor_id,
            contractor_name: t.contractor_name,
            allow_mixed_categories: t.allow_mixed_categories,
            allow_mct_exceptions: t.allow_mct_exceptions,
            default_category_code: t.default_category_code,
            warranty_category_codes: t.warranty_category_codes,
            quota_groups,
            work_date,
            assigned_category_code: assigned_code,
            assigned_category_name,
            role_source,
            contract_daily_limit,
            current_assigned_count,
            exempt_assigned_count,
            current_executed_count,
            can_change_role_manually: current_assigned_count == 0,
            category_limits: cat_limits,
            category_counts,
            prior_open_orders_count,
            oldest_prior_open_date,
            prior_open_sample,
        });
    }

    let _ = &mut groups_by_contractor;
    Ok(out)
}

pub async fn get_technicians_daily_availability(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Query(params): Query<TechnicianDailyAvailabilityQuery>,
) -> Result<Json<Vec<TechnicianDailyAvailability>>, (StatusCode, String)> {
    require_any_perm(
        &auth_user,
        &[
            "can_view_technicians_monitor",
            "can_view_dashboard",
            "can_manage_catalog_technicians",
        ],
        "No tienes permiso para consultar la disponibilidad diaria de técnicos.",
    )?;
    let pool = crate::db::require_pool(&pool)?;
    let work_date = params.date.unwrap_or_else(|| chrono::Utc::now().date_naive());
    let list = query_technicians_daily_availability(pool.as_ref(), &auth_user, work_date, None).await?;
    Ok(Json(list))
}

pub async fn set_technician_daily_role(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(id): Path<Uuid>,
    Json(payload): Json<SetTechnicianDailyRoleRequest>,
) -> Result<Json<TechnicianDailyAvailability>, (StatusCode, String)> {
    require_any_perm(
        &auth_user,
        &[
            "can_view_technicians_monitor",
            "can_manage_catalog_technicians",
            "can_view_dashboard_technicians",
        ],
        "No tienes permiso para configurar turnos diarios de técnicos.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    if !auth_user.all_bases {
        let tech_bid = sqlx::query_scalar::<_, Option<Uuid>>("SELECT base_id FROM technicians WHERE id = $1")
            .bind(id)
            .fetch_optional(pool.as_ref())
            .await
            .map_err(|e| crate::errors::db_err("get_technician_orders check base", e))?
            .ok_or_else(|| (StatusCode::NOT_FOUND, "Técnico no encontrado".to_string()))?;
        if !auth_user.can_access_base(tech_bid) {
            return Err((StatusCode::FORBIDDEN, "No tienes acceso a la base de este técnico.".to_string()));
        }
    }

    let mut current_list = query_technicians_daily_availability(pool.as_ref(), &auth_user, payload.work_date, Some(id)).await?;
    let current = current_list
        .pop()
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Técnico no encontrado".to_string()))?;

    if !auth_user.can_access_base(current.base_id) {
        return Err((StatusCode::FORBIDDEN, "No tienes acceso a la base de este técnico.".to_string()));
    }

    let new_code = payload
        .category_code
        .as_deref()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| !s.is_empty());

    if !current.allow_mixed_categories
        && let Some(ref target) = new_code {
            let incompatible: i64 = current
                .category_counts
                .iter()
                .filter(|c| {
                    if !current.quota_groups.is_empty() {
                        let c_grp = crate::routes::companies::resolve_quota_group_for_category(
                            &c.category_code,
                            &current.quota_groups,
                        )
                        .map(|g| g.code.to_uppercase());
                        c_grp.as_deref() != Some(target.as_str())
                    } else {
                        c.category_code != *target && c.category_code != "SIN_CATEGORIA"
                    }
                })
                .map(|c| c.count)
                .sum();
            if incompatible > 0 {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!(
                        "{} ya tiene {} órdenes de otro grupo/tipo el {}. Desasígnalas antes de cambiar su turno del día.",
                        current.full_name, incompatible, payload.work_date
                    ),
                ));
            }
        }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("set_technician_daily_role begin tx", e))?;

    if let Some(ref code) = new_code {
        sqlx::query(
            r#"
            INSERT INTO technician_daily_assignments (technician_id, work_date, assigned_category_code, role_source)
            VALUES ($1, $2, $3, 'MCT_MANUAL')
            ON CONFLICT (technician_id, work_date)
            DO UPDATE SET
                assigned_category_code = EXCLUDED.assigned_category_code,
                role_source = 'MCT_MANUAL',
                updated_at = CURRENT_TIMESTAMP
            "#,
        )
        .bind(id)
        .bind(payload.work_date)
        .bind(code)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("set_technician_daily_role upsert", e))?;
    } else {
        sqlx::query(
            r#"
            UPDATE technician_daily_assignments
            SET assigned_category_code = NULL,
                role_source = 'FREE',
                updated_at = CURRENT_TIMESTAMP
            WHERE technician_id = $1 AND work_date = $2
            "#,
        )
        .bind(id)
        .bind(payload.work_date)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("set_technician_daily_role clear", e))?;
    }

    let title = format!("Turno Diario de Técnico: {}", current.full_name);
    let details = format!(
        "Fecha: {} · Rol asignado: {}",
        payload.work_date,
        new_code.as_deref().unwrap_or("LIBRE / AUTOMÁTICO")
    );
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "TECNICOS",
            action_type: "TECNICO_ROL_DIARIO",
            title: &title,
            details: Some(&details),
            base_id: current.base_id,
            target_label: Some(&current.full_name),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("set_technician_daily_role commit", e))?;

    let mut refreshed = query_technicians_daily_availability(pool.as_ref(), &auth_user, payload.work_date, Some(id)).await?;
    refreshed
        .pop()
        .ok_or_else(|| (StatusCode::NOT_FOUND, "Técnico no encontrado".to_string()))
        .map(Json)
}

#[cfg(test)]
mod tests {
    use super::{build_nullable_uuid_filter_clause, normalize_technician_crew_role};
    use uuid::Uuid;

    #[test]
    fn normalizes_technician_crew_role_strictly() {
        assert_eq!(normalize_technician_crew_role(None).unwrap(), "LIDER");
        assert_eq!(normalize_technician_crew_role(Some("  ")).unwrap(), "LIDER");
        assert_eq!(normalize_technician_crew_role(Some("lider")).unwrap(), "LIDER");
        assert_eq!(normalize_technician_crew_role(Some(" auxiliar ")).unwrap(), "AUXILIAR");
        assert!(normalize_technician_crew_role(Some("SUPERVISOR")).is_err());
    }

    #[test]
    fn builds_nullable_uuid_filter_clauses_for_include_and_exclude_modes() {
        let mut binds = crate::db::DynBindList::starting_at(1);
        let u1 = Uuid::from_u128(11);

        let inc_null_only =
            build_nullable_uuid_filter_clause(&mut binds, "t.base_id", Some("SIN_BASE"), Some("include"), "SIN_BASE");
        assert_eq!(inc_null_only, "AND t.base_id IS NULL");

        let exc_null_only =
            build_nullable_uuid_filter_clause(&mut binds, "t.base_id", Some("SIN_BASE"), Some("exclude"), "SIN_BASE");
        assert_eq!(exc_null_only, "AND t.base_id IS NOT NULL");

        let inc_mixed = build_nullable_uuid_filter_clause(
            &mut binds,
            "t.base_id",
            Some(&format!("SIN_BASE,{u1}")),
            Some("include"),
            "SIN_BASE",
        );
        assert_eq!(inc_mixed, "AND (t.base_id IS NULL OR t.base_id = ANY($1::uuid[]))");

        let exc_uuid_only = build_nullable_uuid_filter_clause(
            &mut binds,
            "t.base_id",
            Some(&u1.to_string()),
            Some("exclude"),
            "SIN_BASE",
        );
        assert_eq!(exc_uuid_only, "AND (t.base_id IS NULL OR NOT (t.base_id = ANY($2::uuid[])))");
    }
}
