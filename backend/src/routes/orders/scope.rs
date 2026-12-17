use axum::http::StatusCode;
use chrono::{NaiveDate, NaiveDateTime, Utc};
use sqlx::PgPool;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

use crate::auth::AuthenticatedUser;

pub(super) fn parse_flexible_datetime(s: &str) -> Option<chrono::DateTime<Utc>> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }

    if let Ok(dt) = NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S") {
        return Some(dt.and_utc());
    }
    if let Ok(dt) = NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M") {
        return Some(dt.and_utc());
    }
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return d.and_hms_opt(0, 0, 0).map(|dt| dt.and_utc());
    }
    if let Ok(dt) = NaiveDateTime::parse_from_str(s, "%d/%m/%Y %H:%M:%S") {
        return Some(dt.and_utc());
    }
    if let Ok(dt) = NaiveDateTime::parse_from_str(s, "%d/%m/%Y %H:%M") {
        return Some(dt.and_utc());
    }
    if let Ok(d) = NaiveDate::parse_from_str(s, "%d/%m/%Y") {
        return d.and_hms_opt(0, 0, 0).map(|dt| dt.and_utc());
    }
    None
}

pub(super) fn parse_flexible_date(s: &str) -> Option<NaiveDate> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Some(d);
    }
    if let Ok(dt) = NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S") {
        return Some(dt.date());
    }
    if let Ok(dt) = NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M") {
        return Some(dt.date());
    }
    if let Ok(d) = NaiveDate::parse_from_str(s, "%d/%m/%Y") {
        return Some(d);
    }
    if let Ok(dt) = NaiveDateTime::parse_from_str(s, "%d/%m/%Y %H:%M:%S") {
        return Some(dt.date());
    }
    if let Ok(dt) = NaiveDateTime::parse_from_str(s, "%d/%m/%Y %H:%M") {
        return Some(dt.date());
    }
    None
}

pub(super) async fn ensure_orders_in_user_scope_conn(
    conn: &mut sqlx::PgConnection,
    auth_user: &AuthenticatedUser,
    order_ids: &[Uuid],
) -> Result<(), (StatusCode, String)> {
    if (auth_user.all_bases && auth_user.all_systems) || order_ids.is_empty() {
        return Ok(());
    }
    if !auth_user.all_bases {
        if auth_user.allowed_base_ids.is_empty() {
            return Err((
                StatusCode::FORBIDDEN,
                "Tu cuenta no tiene bases territoriales asignadas para operar órdenes.".to_string(),
            ));
        }
        let unauthorized = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM work_orders WHERE id = ANY($1) AND (base_id IS NULL OR NOT (base_id = ANY($2)))",
        )
        .bind(order_ids)
        .bind(&auth_user.allowed_base_ids)
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| crate::errors::db_err("ensure_orders_in_user_scope base check", e))?;

        if unauthorized > 0 {
            return Err((
                StatusCode::FORBIDDEN,
                "No tienes acceso para gestionar órdenes de bases fuera de tu alcance asignado."
                    .to_string(),
            ));
        }
    }
    if !auth_user.all_systems {
        if auth_user.allowed_system_codes.is_empty() {
            return Err((
                StatusCode::FORBIDDEN,
                "Tu cuenta no tiene sistemas externos asignados para operar órdenes.".to_string(),
            ));
        }
        let unauthorized_sys = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM work_orders WHERE id = ANY($1) AND NOT (UPPER(TRIM(COALESCE(NULLIF(TRIM(source_system), ''), 'JIREH_SPS'))) = ANY($2))",
        )
        .bind(order_ids)
        .bind(&auth_user.allowed_system_codes)
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| crate::errors::db_err("ensure_orders_in_user_scope system check", e))?;

        if unauthorized_sys > 0 {
            return Err((
                StatusCode::FORBIDDEN,
                "No tienes acceso para gestionar órdenes de sistemas externos fuera de tu alcance asignado."
                    .to_string(),
            ));
        }
    }
    Ok(())
}

pub(super) async fn ensure_orders_in_user_scope(
    pool: &PgPool,
    auth_user: &AuthenticatedUser,
    order_ids: &[Uuid],
) -> Result<(), (StatusCode, String)> {
    if (auth_user.all_bases && auth_user.all_systems) || order_ids.is_empty() {
        return Ok(());
    }
    let mut conn = pool
        .acquire()
        .await
        .map_err(|e| crate::errors::db_err("ensure_orders_in_user_scope acquire", e))?;
    ensure_orders_in_user_scope_conn(&mut conn, auth_user, order_ids).await
}

pub(super) fn normalize_wo_system(source_system: Option<&str>) -> String {
    source_system
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("JIREH_SPS")
        .to_ascii_uppercase()
}

pub(super) fn normalize_wo_branch(sucursal: &str) -> String {
    sucursal
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase()
}

pub(super) fn normalize_wo_key(
    source_system: Option<&str>,
    customer_code: &str,
    sequential: Option<&str>,
) -> Result<(String, String, String), (StatusCode, String)> {
    let sys = normalize_wo_system(source_system);
    let cust = customer_code.trim().to_string();
    if cust.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Una o más órdenes tienen código de cliente vacío o inválido.".to_string(),
        ));
    }
    let seq = sequential
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("000000000")
        .to_string();
    Ok((sys, cust, seq))
}

/// Validates upfront that every incoming order key and resolved branch belongs
/// to the authenticated user's system and base scope, and does not overwrite an
/// existing database order owned by an unauthorized base.
pub(super) async fn validate_import_batch_scope(
    pool: &PgPool,
    auth_user: &AuthenticatedUser,
    items: &[(String, String, String, Option<Uuid>)],
) -> Result<(), (StatusCode, String)> {
    if items.is_empty() {
        return Ok(());
    }

    for (sys, _cust, _seq, resolved_base_id) in items {
        if !auth_user.can_access_system_code(Some(sys)) {
            return Err((
                StatusCode::FORBIDDEN,
                format!(
                    "No tienes permiso para operar órdenes del sistema externo '{}'.",
                    sys
                ),
            ));
        }
        if !auth_user.all_bases && !auth_user.can_access_base(*resolved_base_id) {
            return Err((
                StatusCode::FORBIDDEN,
                "La carga contiene órdenes de una sucursal sin base asignada o de una base fuera de tu alcance.".to_string(),
            ));
        }
    }

    if !auth_user.all_bases {
        let mut sys_col: Vec<String> = Vec::with_capacity(items.len());
        let mut cust_col: Vec<String> = Vec::with_capacity(items.len());
        let mut seq_col: Vec<String> = Vec::with_capacity(items.len());
        for (s, c, q, _) in items {
            sys_col.push(s.clone());
            cust_col.push(c.clone());
            seq_col.push(q.clone());
        }

        let existing_bases: Vec<Option<Uuid>> = sqlx::query_scalar(
            r#"
            SELECT wo.base_id
            FROM work_orders wo
            INNER JOIN UNNEST($1::text[], $2::text[], $3::text[]) AS k(source_system, customer_code, sequential)
                    ON UPPER(TRIM(COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH_SPS'))) = k.source_system
                   AND TRIM(wo.customer_code) = k.customer_code
                   AND COALESCE(NULLIF(TRIM(wo.sequential), ''), '000000000') = k.sequential
            "#,
        )
        .bind(&sys_col)
        .bind(&cust_col)
        .bind(&seq_col)
        .fetch_all(pool)
        .await
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Error validando alcance territorial de las órdenes.".to_string()))?;

        for existing_base_id in existing_bases {
            if !auth_user.can_access_base(existing_base_id) {
                return Err((
                    StatusCode::FORBIDDEN,
                    "Una o más órdenes ya pertenecen a una base territorial fuera de tu alcance.".to_string(),
                ));
            }
        }
    }

    Ok(())
}

pub(super) fn build_tech_completion_status_sql(admin_pred_sql: &str, include_jt_fallback: bool) -> String {
    let jt_expr = if include_jt_fallback {
        "COALESCE(wo.resolved_jireh_tech_id, jt.id)"
    } else {
        "wo.resolved_jireh_tech_id"
    };
    format!(
        r#"CASE
    WHEN wo.resolved_tab NOT IN ('ABIERTA', 'EJECUTADA') THEN NULL
    WHEN wo.scheduled_technician_id IS NULL THEN NULL
    WHEN NULLIF(TRIM(wo.jireh_official_tech), '') IS NULL THEN
        CASE WHEN wo.resolved_tab = 'EJECUTADA' THEN 'NO_ORIGIN_TECH' ELSE NULL END
    WHEN ({admin_pred_sql}) THEN
        CASE WHEN wo.resolved_tab = 'EJECUTADA' THEN 'ADMIN_ORIGIN' ELSE NULL END
    WHEN (
        {jt_expr} IS NOT NULL
        AND {jt_expr} = wo.scheduled_technician_id
    ) OR (
        UPPER(TRIM(wo.jireh_official_tech)) = UPPER(TRIM(COALESCE(t.full_name, '')))
    ) THEN 'MATCH'
    WHEN {jt_expr} IS NOT NULL
         AND {jt_expr} <> wo.scheduled_technician_id
    THEN 'MISMATCH'
    ELSE
        CASE WHEN wo.resolved_tab = 'EJECUTADA' THEN 'UNLINKED' ELSE NULL END
END"#
    )
}

pub(super) const TECH_MISMATCH_FILTER_SQL: &str = r#"NOT wo.is_excluded_from_ense
    AND wo.resolved_tab = 'EJECUTADA'
    AND wo.scheduled_technician_id IS NOT NULL
    AND NOT (
        (
            wo.resolved_jireh_tech_id IS NOT NULL
            AND wo.resolved_jireh_tech_id = wo.scheduled_technician_id
        ) OR (
            NULLIF(TRIM(wo.jireh_official_tech), '') IS NOT NULL
            AND UPPER(TRIM(wo.jireh_official_tech)) = UPPER(TRIM(COALESCE(t.full_name, '')))
        )
    )"#;

/// Filtro SQL para discrepancias activas en `OT con técnicos`: técnico de origen homologado
/// (no administrativo) distinto al asignado internamente en ORDEXA.
pub(super) fn build_scheduled_tech_mismatch_filter_sql(admin_pred_sql: &str) -> String {
    format!(
        r#"NOT wo.is_excluded_from_ense
    AND wo.resolved_tab = 'ABIERTA'
    AND wo.scheduled_technician_id IS NOT NULL
    AND NULLIF(TRIM(wo.jireh_official_tech), '') IS NOT NULL
    AND NOT ({admin_pred_sql})
    AND wo.resolved_jireh_tech_id IS NOT NULL
    AND wo.resolved_jireh_tech_id <> wo.scheduled_technician_id
    AND UPPER(TRIM(wo.jireh_official_tech)) <> UPPER(TRIM(COALESCE(t.full_name, '')))"#
    )
}

pub(super) fn require_expected_version(
    expected_version: Option<i32>,
) -> Result<i32, (StatusCode, String)> {
    expected_version.ok_or_else(|| {
        (
            StatusCode::PRECONDITION_REQUIRED,
            "Se requiere la versión actual de la orden (expected_version) para confirmar esta operación. Actualiza la vista e inténtalo de nuevo.".to_string(),
        )
    })
}

pub(super) fn require_expected_versions_map(
    order_ids: &[Uuid],
    expected_map: Option<&HashMap<Uuid, i32>>,
) -> Result<Vec<(Uuid, i32)>, (StatusCode, String)> {
    if order_ids.is_empty() {
        return Ok(Vec::new());
    }
    let map = expected_map.ok_or_else(|| {
        (
            StatusCode::PRECONDITION_REQUIRED,
            "Se requieren las versiones esperadas (expected_versions) para validar concurrencia en lote. Actualiza la vista e inténtalo de nuevo.".to_string(),
        )
    })?;
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(order_ids.len());
    for id in order_ids {
        if !seen.insert(*id) {
            continue;
        }
        let ver = map.get(id).copied().ok_or_else(|| {
            (
                StatusCode::PRECONDITION_REQUIRED,
                "Falta expected_versions para una o más órdenes seleccionadas. Actualiza la vista e inténtalo de nuevo.".to_string(),
            )
        })?;
        out.push((*id, ver));
    }
    Ok(out)
}

pub(super) fn preview_order_version_key(source_system: &str, customer_code: &str, sequential: &str) -> String {
    format!(
        "{}|{}|{}",
        source_system.trim().to_uppercase(),
        customer_code.trim(),
        sequential.trim()
    )
}

pub(super) async fn lock_and_validate_preview_orders(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    prepared_items: &[(String, String, String, Option<Uuid>)],
    expected_versions: Option<&HashMap<String, i32>>,
    reject_already_excluded: bool,
) -> Result<(), (StatusCode, String)> {
    let expected_map = expected_versions.ok_or_else(|| {
        (
            StatusCode::PRECONDITION_REQUIRED,
            "Se requiere expected_versions para validar concurrencia en operaciones de vista previa.".to_string(),
        )
    })?;

    let mut sorted_keys: Vec<String> = prepared_items
        .iter()
        .map(|(sys, cust, seq, _)| preview_order_version_key(sys, cust, seq))
        .collect();
    sorted_keys.sort();
    sorted_keys.dedup();

    for key in &sorted_keys {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
            .bind(key)
            .execute(&mut **tx)
            .await
            .map_err(|e| crate::errors::db_err("lock_and_validate_preview_orders lock", e))?;
    }

    let mut checked_keys: HashSet<String> = HashSet::new();
    for (sys, cust, seq, _) in prepared_items {
        let key = preview_order_version_key(sys, cust, seq);
        if !checked_keys.insert(key.clone()) {
            continue;
        }
        let existing: Option<(i32, bool)> = sqlx::query_as(
            r#"
            SELECT version, is_excluded_from_ense
            FROM work_orders
            WHERE UPPER(TRIM(COALESCE(NULLIF(TRIM(source_system), ''), 'JIREH_SPS'))) = $1
              AND TRIM(customer_code) = $2
              AND COALESCE(NULLIF(TRIM(sequential), ''), '000000000') = $3
            FOR UPDATE
            "#,
        )
        .bind(sys)
        .bind(cust)
        .bind(seq)
        .fetch_optional(&mut **tx)
        .await
        .map_err(|e| crate::errors::db_err("lock_and_validate_preview_orders fetch", e))?;

        let expected_v = expected_map.get(&key).copied();
        match existing {
            Some((actual_ver, already_excluded)) => {
                if expected_v != Some(actual_ver) {
                    return Err((
                        StatusCode::CONFLICT,
                        format!(
                            "Conflicto de concurrencia en OT #{} ({}): la orden ya existe o fue modificada por otro usuario mientras revisabas la importación. Vuelve a generar la vista previa.",
                            cust, seq
                        ),
                    ));
                }
                if reject_already_excluded && already_excluded {
                    return Err((
                        StatusCode::CONFLICT,
                        format!(
                            "La OT #{} ({}) ya fue enviada a Fuera de Área por otro usuario. Actualiza la vista previa.",
                            cust, seq
                        ),
                    ));
                }
            }
            None => {
                if expected_v.is_some() {
                    return Err((
                        StatusCode::CONFLICT,
                        format!(
                            "Conflicto de concurrencia en OT #{} ({}): la orden fue eliminada antes de completar la acción. Actualiza la vista previa.",
                            cust, seq
                        ),
                    ));
                }
            }
        }
    }

    Ok(())
}

pub(super) async fn assert_orders_optimistic_versions(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    expected_versions: &[(Uuid, i32)],
) -> Result<(), (StatusCode, String)> {
    if expected_versions.is_empty() {
        return Ok(());
    }

    let ids: Vec<Uuid> = expected_versions.iter().map(|(id, _)| *id).collect();
    let expected_map: HashMap<Uuid, i32> = expected_versions.iter().copied().collect();

    #[derive(sqlx::FromRow)]
    struct LockVersionRow {
        id: Uuid,
        customer_code: String,
        sequential: Option<String>,
        version: i32,
        last_actor: Option<String>,
    }

    let rows = sqlx::query_as::<_, LockVersionRow>(
        r#"
        SELECT
            wo.id,
            wo.customer_code,
            wo.sequential,
            wo.version,
            last_log.actor_name AS last_actor
        FROM work_orders wo
        LEFT JOIN LATERAL (
            SELECT COALESCE(u.full_name, u.username) AS actor_name
            FROM work_order_logs wol
            LEFT JOIN users u ON u.id = wol.user_id
            WHERE wol.work_order_id = wo.id
            ORDER BY wol.created_at DESC
            LIMIT 1
        ) last_log ON true
        WHERE wo.id = ANY($1)
        ORDER BY wo.id ASC
        FOR UPDATE OF wo
        "#,
    )
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| crate::errors::db_err("assert_orders_optimistic_versions", e))?;

    let mut found_ids: HashSet<Uuid> = HashSet::new();
    let mut conflicts: Vec<(String, Option<String>)> = Vec::new();

    for r in rows {
        found_ids.insert(r.id);
        if let Some(&expected_v) = expected_map.get(&r.id)
            && r.version != expected_v {
                let label = if let Some(ref seq) = r.sequential {
                    format!("#{} (Ticket {})", r.customer_code, seq)
                } else {
                    format!("#{}", r.customer_code)
                };
                conflicts.push((label, r.last_actor));
            }
    }

    if found_ids.len() != expected_map.len() {
        return Err((
            StatusCode::CONFLICT,
            "Una o más órdenes ya no existen o fueron eliminadas por otro usuario. Actualiza la vista antes de continuar.".to_string(),
        ));
    }

    if !conflicts.is_empty() {
        if conflicts.len() == 1 {
            let (label, actor) = &conflicts[0];
            let by_txt = actor
                .as_deref()
                .map(|a| format!(" por {}", a))
                .unwrap_or_default();
            return Err((
                StatusCode::CONFLICT,
                format!(
                    "Conflicto de edición simultánea en OT {}: fue modificada recientemente{}. Se actualizarán los datos actuales antes de reintentar.",
                    label, by_txt
                ),
            ));
        } else {
            let preview: Vec<String> = conflicts.iter().take(4).map(|(l, _)| l.clone()).collect();
            let extra = if conflicts.len() > 4 {
                format!(" (+{} más)", conflicts.len() - 4)
            } else {
                String::new()
            };
            return Err((
                StatusCode::CONFLICT,
                format!(
                    "Conflicto de edición simultánea en {} órdenes ({}{}): otro agente las modificó antes que tú. Actualiza los datos antes de reintentar.",
                    conflicts.len(),
                    preview.join(", "),
                    extra
                ),
            ));
        }
    }

    Ok(())
}

pub(super) fn compute_excluded_snapshot_hash(pairs: &[(Uuid, i32)]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    for (idx, (id, version)) in pairs.iter().enumerate() {
        if idx > 0 {
            hasher.update(b"|");
        }
        hasher.update(id.to_string().as_bytes());
        hasher.update(b":");
        hasher.update(version.to_string().as_bytes());
    }
    hex::encode(hasher.finalize())
}

pub(super) async fn load_branch_base_mappings(
    pool: &PgPool,
) -> Result<HashMap<(String, String), Uuid>, (StatusCode, String)> {
    let rows = sqlx::query_as::<_, (String, String, Option<Uuid>)>(
        "SELECT UPPER(TRIM(COALESCE(NULLIF(TRIM(source_system), ''), 'JIREH_SPS'))), UPPER(TRIM(jireh_branch_name)), base_id FROM jireh_base_mappings WHERE base_id IS NOT NULL",
    )
    .fetch_all(pool)
    .await
    .map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Error cargando mapeos de sucursales.".to_string(),
        )
    })?;

    let mut base_mappings: HashMap<(String, String), Uuid> = HashMap::new();
    for (sys, branch, bid_opt) in rows {
        if let Some(bid) = bid_opt {
            base_mappings.insert((sys, branch), bid);
        }
    }
    Ok(base_mappings)
}

pub(super) async fn load_status_tab_mappings(pool: &PgPool) -> HashMap<(String, String), String> {
    let rows = sqlx::query_as::<_, (String, String, Option<String>)>(
        r#"
        SELECT
            UPPER(TRIM(esm.source_system)),
            UPPER(TRIM(esm.external_status_name)),
            COALESCE(jos.target_tab, esm.operational_category)
        FROM external_status_mappings esm
        LEFT JOIN jantrar_order_statuses jos ON jos.id = esm.jantrar_status_id
        "#,
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();

    let mut mappings: HashMap<(String, String), String> = HashMap::new();
    for (sys, st, tab_opt) in rows {
        if let Some(tab_val) = tab_opt.map(|s| s.trim().to_uppercase()).filter(|s| !s.is_empty()) {
            mappings.insert((sys, st), tab_val);
        }
    }
    mappings
}

pub(super) fn resolve_order_tab(
    status_tab_mappings: &HashMap<(String, String), String>,
    sys_upper: &str,
    norm_status: &str,
) -> String {
    if let Some(mapped) = status_tab_mappings.get(&(sys_upper.to_string(), norm_status.to_string())) {
        return mapped.clone();
    }
    if matches!(norm_status, "TERMINADO" | "FINALIZADO" | "REALIZADO" | "LIQUIDADO") {
        "EJECUTADA".to_string()
    } else if matches!(norm_status, "ANULADO" | "CANCELADO") {
        "ANULADA".to_string()
    } else {
        "ABIERTA".to_string()
    }
}
