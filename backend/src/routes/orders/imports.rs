use axum::{
    extract::{Multipart, State},
    http::StatusCode,
    Extension, Json,
};
use chrono::{NaiveDate, Utc};
use sqlx::PgPool;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tracing::{error, info};
use uuid::Uuid;

use crate::auth::{require_perm, AuthenticatedUser};

use crate::models::{
    BatchExcludePreviewOrdersRequest, CommitImportRequest, ExternalSystem, FieldDiff,
    ImportPreviewNewOrder, ImportPreviewResponse, ImportPreviewUpdatedOrder, ImportSummary,
    LastSweepInfo, OrderTypeConfig, SkippedOrderTypeSummary, SystemColumnMapping,
    SystemSweepSummary,
};
use crate::services::jireh_parser::ParsedJirehOrder;
use super::scope::*;

async fn parse_uploaded_orders_multipart(
    pool: &PgPool,
    auth_user: &AuthenticatedUser,
    mut multipart: Multipart,
    context_label: &str,
) -> Result<(String, ExternalSystem, Vec<ParsedJirehOrder>), (StatusCode, String)> {
    let mut file_name = String::from("desconocido.xlsx");
    let mut file_bytes: Option<Vec<u8>> = None;
    let mut requested_system_code: Option<String> = None;

    while let Some(field) = multipart.next_field().await.map_err(|e| {
        crate::errors::bad_request_err(
            &format!("{context_label} multipart"),
            "Formato multipart inválido.",
            e,
        )
    })? {
        let name = field.name().unwrap_or("").to_string();
        if name == "system_code" || name == "system" {
            if let Ok(text) = field.text().await {
                let trimmed = text.trim().to_string();
                if !trimmed.is_empty() && trimmed != "AUTO" {
                    requested_system_code = Some(trimmed);
                }
            }
        } else if name == "file" || name == "archivo" {
            if let Some(fname) = field.file_name() {
                file_name = fname.to_string();
            }
            let bytes = field.bytes().await.map_err(|e| {
                crate::errors::bad_request_err(
                    &format!("{context_label} read bytes"),
                    "Error al leer el archivo adjunto.",
                    e,
                )
            })?;
            file_bytes = Some(bytes.to_vec());
        }
    }

    let bytes = file_bytes.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            "No se envió ningún archivo en el campo 'file'".to_string(),
        )
    })?;

    crate::services::jireh_parser::validate_excel_upload(Some(&file_name), &bytes)
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?;

    info!("{context_label}: procesando archivo {}", file_name);

    let systems = sqlx::query_as::<_, ExternalSystem>(
        "SELECT id, code, name, description, is_default, is_active, created_at, updated_at FROM external_systems WHERE is_active = true ORDER BY name",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| crate::errors::db_err(&format!("{context_label} load systems"), e))?;

    let all_mappings = sqlx::query_as::<_, SystemColumnMapping>(
        "SELECT id, system_id, source_column_name, target_field_key, is_required, created_at, updated_at FROM system_column_mappings",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| crate::errors::db_err(&format!("{context_label} load mappings"), e))?;

    let mut mappings_by_system: HashMap<Uuid, Vec<SystemColumnMapping>> = HashMap::new();
    for m in all_mappings {
        mappings_by_system.entry(m.system_id).or_default().push(m);
    }

    let systems_with_mappings: Vec<(ExternalSystem, Vec<SystemColumnMapping>)> = systems
        .into_iter()
        .filter(|s| auth_user.can_access_system_code(Some(&s.code)))
        .map(|s| {
            let m = mappings_by_system.remove(&s.id).unwrap_or_default();
            (s, m)
        })
        .collect();

    if systems_with_mappings.is_empty() {
        return Err((
            StatusCode::FORBIDDEN,
            "No tienes sistemas externos autorizados para importar órdenes.".to_string(),
        ));
    }

    let (target_system, parsed_orders) = if let Some(ref req_code) = requested_system_code {
        let (sys, mappings) = systems_with_mappings
            .into_iter()
            .find(|(s, _)| s.code.eq_ignore_ascii_case(req_code))
            .ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    format!("El sistema de origen '{}' no existe o está inactivo.", req_code),
                )
            })?;
        let orders = crate::services::jireh_parser::parse_excel_with_mappings_blocking(
            bytes,
            sys.code.clone(),
            sys.name.clone(),
            mappings,
        )
        .await?;
        (sys, orders)
    } else {
        crate::services::jireh_parser::detect_and_parse_auto_blocking(bytes, systems_with_mappings)
            .await?
    };

    Ok((file_name, target_system, parsed_orders))
}

pub async fn import_orders(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    multipart: Multipart,
) -> Result<Json<ImportSummary>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_import",
        "No tienes permiso para acceder al módulo de Ingestión de Órdenes.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let (file_name, target_system, parsed_orders) =
        parse_uploaded_orders_multipart(pool.as_ref(), &auth_user, multipart, "import_orders").await?;

    info!("Filas parseadas desde Excel con sistema {}: {}", target_system.code, parsed_orders.len());

    // Cargar mapeos vigentes de sucursales a bases internas (estrictamente por sistema)
    let base_mappings = load_branch_base_mappings(pool.as_ref()).await?;

    // Pre-validación de claves y alcance territorial/sistema antes de abrir transacción
    let target_sys_upper = normalize_wo_system(Some(&target_system.code));
    let mut scope_items: Vec<(String, String, String, Option<Uuid>)> = Vec::with_capacity(parsed_orders.len());
    for order in &parsed_orders {
        let (sys, cust, seq) = normalize_wo_key(Some(&target_sys_upper), &order.customer_code, order.sequential.as_deref())?;
        let norm_sucursal = normalize_wo_branch(&order.sucursal);
        let base_id = base_mappings.get(&(sys.clone(), norm_sucursal)).copied();
        scope_items.push((sys, cust, seq, base_id));
    }
    validate_import_batch_scope(pool.as_ref(), &auth_user, &scope_items).await?;

    // Cargar catálogo de tipos de orden y aplicabilidad a ENSE
    let type_configs = sqlx::query_as::<_, OrderTypeConfig>(
        "SELECT id, name, is_ense_applicable, operation_category, description, created_at, updated_at FROM order_type_configs",
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("import_orders load order_type_configs", e))?;

    let mut type_map: HashMap<String, bool> = type_configs
        .into_iter()
        .map(|tc| (tc.name.trim().to_uppercase(), tc.is_ense_applicable))
        .collect();

    // Cargar situación por defecto y mapeos de estados externos
    let default_status_id = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM mct_tracking_statuses WHERE code = 'POR_PROGRAMAR' LIMIT 1",
    )
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("import_orders default_status_id", e))?;

    let can_seed_catalogs = auth_user.all_bases
        && auth_user.all_systems
        && auth_user.has_perm("can_manage_catalog_order_types");

    let mut imported_new = 0;
    let mut updated = 0;
    let mut skipped_non_ense = 0;
    let mut errors = Vec::new();

    let mut tx = pool.begin().await.map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Error iniciando transacción de importación.".to_string(),
        )
    })?;

    for (order, (norm_sys, norm_cust, seq_val, pre_base_id)) in parsed_orders.iter().zip(scope_items) {
        let norm_order_type = order.order_type.trim().to_uppercase();

        // 1. Filtrado de tipo de orden para ENSE:
        let is_applicable = match type_map.get(&norm_order_type) {
            Some(&applicable) => applicable,
            None => {
                let is_ense = false;
                if can_seed_catalogs && !norm_order_type.is_empty()
                    && let Ok(mut sp) = sqlx::Acquire::begin(&mut *tx).await {
                        let res = sqlx::query!(
                            r#"
                            INSERT INTO order_type_configs (name, is_ense_applicable, description)
                            VALUES ($1, $2, 'Detectado automáticamente en importación JIREH (Otro Depto)')
                            ON CONFLICT (name) DO NOTHING
                            "#,
                            norm_order_type,
                            is_ense
                        )
                        .execute(&mut *sp)
                        .await;
                        if res.is_ok() {
                            let _ = sp.commit().await;
                        }
                    }
                type_map.insert(norm_order_type.clone(), is_ense);
                is_ense
            }
        };

        if !is_applicable {
            skipped_non_ense += 1;
            continue; // Se descarta: NO entra a la base de datos de ENSE
        }

        // 2. Encontrar base_id según mapeo oficial de sucursales en jireh_base_mappings
        let norm_sucursal = normalize_wo_branch(&order.sucursal);
        if !norm_sucursal.is_empty() && auth_user.all_bases && auth_user.all_systems
            && let Ok(mut sp) = sqlx::Acquire::begin(&mut *tx).await
                && sqlx::query(
                    r#"
                    INSERT INTO jireh_base_mappings (source_system, jireh_branch_name, base_id)
                    VALUES ($1, $2, NULL)
                    ON CONFLICT (source_system, jireh_branch_name) DO NOTHING
                    "#,
                )
                .bind(&norm_sys)
                .bind(&norm_sucursal)
                .execute(&mut *sp)
                .await
                .is_ok()
                {
                    let _ = sp.commit().await;
                }

        let base_id = pre_base_id;
        let reg_at = order.fecha_registro.as_deref().and_then(parse_flexible_datetime);
        let visit_date = order.fecha_visita.as_deref().and_then(parse_flexible_date);
        let comp_at = order.fecha_fin.as_deref().and_then(parse_flexible_datetime);

        let mut sp = match sqlx::Acquire::begin(&mut *tx).await {
            Ok(sp) => sp,
            Err(e) => {
                error!("Error creando savepoint en import_orders: {}", e);
                errors.push(format!("OT {}: no se pudo iniciar el punto de guardado.", norm_cust));
                continue;
            }
        };

        let query_res = sqlx::query!(
            r#"
            INSERT INTO work_orders (
                customer_code, sequential, customer_name, base_id, sector, colonia, sectorization,
                address_detail, order_type, plan_name, origin_registered_at, origin_visit_date,
                jireh_completed_at, jireh_official_status, jireh_official_tech, mct_status_id,
                priority_level, identification, phone_primary, equipment_details, nap, poste,
                order_reason, origin_notes, jireh_sucursal, source_system, updated_at
            )
            VALUES (
                $1, $2, $3, $4, $5, $6, NULL,
                $7, $8, $9, $10, $11, $12, $13, $14, $15, 3, $16, $17, $18, $19, $20, $21, $22, $23, $24, CURRENT_TIMESTAMP
            )
            ON CONFLICT (source_system, customer_code, sequential) DO UPDATE SET
                customer_name = EXCLUDED.customer_name,
                base_id = COALESCE(EXCLUDED.base_id, work_orders.base_id),
                jireh_sucursal = COALESCE(EXCLUDED.jireh_sucursal, work_orders.jireh_sucursal),
                sector = EXCLUDED.sector,
                colonia = EXCLUDED.colonia,
                sectorization = COALESCE(work_orders.sectorization, EXCLUDED.sectorization),
                address_detail = EXCLUDED.address_detail,
                order_type = EXCLUDED.order_type,
                plan_name = EXCLUDED.plan_name,
                origin_registered_at = COALESCE(EXCLUDED.origin_registered_at, work_orders.origin_registered_at),
                origin_visit_date = COALESCE(EXCLUDED.origin_visit_date, work_orders.origin_visit_date),
                jireh_completed_at = COALESCE(EXCLUDED.jireh_completed_at, work_orders.jireh_completed_at),
                jireh_official_status = EXCLUDED.jireh_official_status,
                jireh_official_tech = EXCLUDED.jireh_official_tech,
                identification = COALESCE(EXCLUDED.identification, work_orders.identification),
                phone_primary = COALESCE(EXCLUDED.phone_primary, work_orders.phone_primary),
                equipment_details = COALESCE(EXCLUDED.equipment_details, work_orders.equipment_details),
                nap = COALESCE(EXCLUDED.nap, work_orders.nap),
                poste = COALESCE(EXCLUDED.poste, work_orders.poste),
                order_reason = COALESCE(EXCLUDED.order_reason, work_orders.order_reason),
                origin_notes = COALESCE(EXCLUDED.origin_notes, work_orders.origin_notes),
                updated_at = CURRENT_TIMESTAMP
            RETURNING (xmax = 0) AS is_new
            "#,
            norm_cust,
            seq_val,
            order.customer_name,
            base_id,
            order.sector,
            order.barrio,
            order.direccion,
            order.order_type,
            order.plan_name,
            reg_at,
            visit_date,
            comp_at,
            order.estado,
            order.tecnico,
            default_status_id,
            order.identification,
            order.phone_primary,
            order.equipment_details,
            order.nap,
            order.poste,
            order.order_reason,
            order.origin_notes,
            norm_sucursal,
            norm_sys
        )
        .fetch_one(&mut *sp)
        .await;

        match query_res {
            Ok(record) => {
                if let Err(e) = sp.commit().await {
                    error!("Error liberando savepoint en import_orders: {}", e);
                    errors.push(format!("OT {}: no se pudo confirmar el registro.", norm_cust));
                } else if record.is_new.unwrap_or(true) {
                    imported_new += 1;
                } else {
                    updated += 1;
                }
            }
            Err(e) => {
                error!("Error insertando OT {}: {}", norm_cust, e);
                let _ = sp.rollback().await;
                errors.push(format!("OT {}: no pudo ser guardada por validación de integridad.", norm_cust));
            }
        }
    }

    // Registrar lote de importación y auditoría dentro de la misma transacción
    crate::db::sync_resolved_jireh_techs_all(&mut *tx).await?;
    let total_rows = parsed_orders.len();
    sqlx::query!(
        r#"
        INSERT INTO import_batches (file_name, user_id, source_system, total_records, new_records, updated_records, error_count, status)
        VALUES ($1, $2, $3, $4, $5, $6, $7, 'COMPLETADO')
        "#,
        file_name,
        auth_user.user_id,
        target_system.code,
        total_rows as i32,
        imported_new as i32,
        updated as i32,
        errors.len() as i32
    )
    .execute(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("import_orders insert import_batches", e))?;

    let import_details = format!(
        "Archivo: '{}' · Sistema: {} · Filas: {} · Nuevas: {} · Actualizadas: {} · Omitidas Fuera de Área: {} · Errores: {}",
        file_name,
        target_system.code,
        total_rows,
        imported_new,
        updated,
        skipped_non_ense,
        errors.len()
    );
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "IMPORTACION",
            action_type: "IMPORTACION_LOTE",
            title: "Importación de lote de órdenes ejecutada",
            details: Some(&import_details),
            source_system: Some(&target_system.code),
            target_label: Some(&file_name),
            after_data: Some(serde_json::json!({
                "file_name": &file_name,
                "source_system": &target_system.code,
                "total_rows": total_rows,
                "imported_new": imported_new,
                "updated": updated,
                "skipped_non_ense": skipped_non_ense,
                "error_count": errors.len(),
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("import_orders commit tx", e))?;

    Ok(Json(ImportSummary {
        file_name,
        total_rows,
        imported_new,
        updated,
        skipped_non_ense,
        errors,
    }))
}

fn is_final_order_status(status: Option<&str>) -> bool {
    match status.map(|s| s.trim().to_uppercase()) {
        Some(ref s) => {
            s == "TERMINADO" || s == "FINALIZADO" || s == "REALIZADO" || s == "LIQUIDADO" || s == "CERRADO"
        }
        None => false,
    }
}

fn check_field_diff(
    key: &str,
    label: &str,
    old: Option<&str>,
    new: Option<&str>,
    diffs: &mut Vec<FieldDiff>,
) {
    let clean_old = old.map(|s| s.trim()).filter(|s| !s.is_empty());
    let clean_new = new.map(|s| s.trim()).filter(|s| !s.is_empty());

    match (clean_old, clean_new) {
        (None, None) => {}
        (Some(o), Some(n)) => {
            if o != n {
                diffs.push(FieldDiff {
                    field_key: key.to_string(),
                    field_label: label.to_string(),
                    old_value: Some(o.to_string()),
                    new_value: Some(n.to_string()),
                });
            }
        }
        (None, Some(n)) => {
            diffs.push(FieldDiff {
                field_key: key.to_string(),
                field_label: label.to_string(),
                old_value: None,
                new_value: Some(n.to_string()),
            });
        }
        (Some(o), None) => {
            if key == "jireh_official_status" || key == "jireh_official_tech" {
                diffs.push(FieldDiff {
                    field_key: key.to_string(),
                    field_label: label.to_string(),
                    old_value: Some(o.to_string()),
                    new_value: None,
                });
            }
        }
    }
}

pub async fn preview_import_orders(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    multipart: Multipart,
) -> Result<Json<ImportPreviewResponse>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_import",
        "No tienes permiso para previsualizar importaciones de órdenes.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let (file_name, target_system, parsed_orders) =
        parse_uploaded_orders_multipart(pool.as_ref(), &auth_user, multipart, "preview_import_orders").await?;

    // Cargar mapeos de sucursales estrictamente por sistema para filtrar alcance territorial en vista previa
    let preview_base_mappings = load_branch_base_mappings(pool.as_ref()).await?;

    // Cargar catálogo de tipos de orden y aplicabilidad a ENSE
    let type_configs = sqlx::query_as::<_, OrderTypeConfig>(
        "SELECT id, name, is_ense_applicable, operation_category, description, created_at, updated_at FROM order_type_configs",
    )
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("preview_import_orders type_configs", e))?;

    let mut type_map: HashMap<String, bool> = type_configs
        .iter()
        .map(|tc| (tc.name.trim().to_uppercase(), tc.is_ense_applicable))
        .collect();

    let type_id_map: HashMap<String, Uuid> = type_configs
        .iter()
        .map(|tc| (tc.name.trim().to_uppercase(), tc.id))
        .collect();

    let target_sys_upper = normalize_wo_system(Some(&target_system.code));
    let mut scoped_parsed_orders: Vec<ParsedJirehOrder> = Vec::with_capacity(parsed_orders.len());
    for mut order in parsed_orders {
        order.customer_code = order.customer_code.trim().to_string();
        if order.customer_code.is_empty() {
            continue;
        }
        let norm_sucursal = normalize_wo_branch(&order.sucursal);
        let resolved_base_id = preview_base_mappings
            .get(&(target_sys_upper.clone(), norm_sucursal))
            .copied();
        if !auth_user.all_bases && !auth_user.can_access_base(resolved_base_id) {
            continue;
        }
        let norm_order_type = order.order_type.trim().to_uppercase();
        if !norm_order_type.is_empty() && !type_map.contains_key(&norm_order_type) {
            type_map.insert(norm_order_type, false);
        }
        scoped_parsed_orders.push(order);
    }

    let total_rows = scoped_parsed_orders.len();
    let all_scoped_codes: Vec<String> = {
        let mut set = HashSet::new();
        scoped_parsed_orders
            .iter()
            .filter_map(|o| {
                let c = o.customer_code.trim().to_string();
                if set.insert(c.clone()) { Some(c) } else { None }
            })
            .collect()
    };
    let existing_version_rows: Vec<(String, String, i32)> = if !all_scoped_codes.is_empty() {
        let base_scope_sql = auth_user.sql_base_scope_clause("base_id");
        let ver_sql = format!(
            r#"
            SELECT TRIM(customer_code), COALESCE(NULLIF(TRIM(sequential), ''), '000000000'), version
            FROM work_orders
            WHERE UPPER(TRIM(COALESCE(NULLIF(TRIM(source_system), ''), 'JIREH_SPS'))) = $1
              AND TRIM(customer_code) = ANY($2)
              {}
            "#,
            base_scope_sql
        );
        sqlx::query_as(&ver_sql)
            .bind(&target_sys_upper)
            .bind(&all_scoped_codes)
            .fetch_all(pool.as_ref())
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let existing_version_map: HashMap<(String, String), i32> = existing_version_rows
        .into_iter()
        .map(|(c, s, v)| ((c, s), v))
        .collect();
    let mut skipped_non_ense = 0;
    let mut ense_orders: Vec<ParsedJirehOrder> = Vec::new();
    let mut non_ense_orders: Vec<ImportPreviewNewOrder> = Vec::new();
    let mut skipped_types_count: HashMap<String, usize> = HashMap::new();

    for order in scoped_parsed_orders {
        let norm_order_type = order.order_type.trim().to_uppercase();
        let is_applicable = type_map.get(&norm_order_type).copied().unwrap_or(false);
        if !is_applicable {
            skipped_non_ense += 1;
            *skipped_types_count.entry(norm_order_type.clone()).or_insert(0) += 1;
            let seq = order
                .sequential
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("000000000")
                .to_string();
            let existing_ver = existing_version_map
                .get(&(order.customer_code.trim().to_string(), seq.clone()))
                .copied();
            non_ense_orders.push(ImportPreviewNewOrder {
                customer_code: order.customer_code.clone(),
                sequential: seq,
                customer_name: order.customer_name.clone(),
                order_type: order.order_type.clone(),
                sucursal: order.sucursal.clone(),
                estado: order.estado.clone(),
                tecnico: order.tecnico.clone(),
                sector: order.sector.clone(),
                barrio: order.barrio.clone(),
                plan_name: order.plan_name.clone(),
                fecha_registro: order.fecha_registro.clone(),
                fecha_fin: order.fecha_fin.clone(),
                origin_notes: order.origin_notes.clone(),
                order_reason: order.order_reason.clone(),
                requires_fecha_fin: false,
                source_system: target_system.code.clone(),
                existing_order_version: existing_ver,
                raw_order: order,
            });
        } else {
            ense_orders.push(order);
        }
    }

    let mut skipped_types = Vec::new();
    for (t_name, count) in skipped_types_count {
        skipped_types.push(SkippedOrderTypeSummary {
            type_id: type_id_map.get(&t_name).copied(),
            name: t_name,
            count,
        });
    }
    skipped_types.sort_by_key(|item| std::cmp::Reverse(item.count));

    let customer_codes: Vec<String> = ense_orders
        .iter()
        .map(|o| o.customer_code.trim().to_string())
        .collect();

    #[derive(sqlx::FromRow)]
    struct ExistingWorkOrderRow {
        pub customer_code: String,
        pub sequential: String,
        pub jireh_official_status: Option<String>,
        pub jireh_official_tech: Option<String>,
        pub jireh_completed_at: Option<chrono::DateTime<Utc>>,
    }

    let existing_rows: Vec<ExistingWorkOrderRow> = if !customer_codes.is_empty() {
        let base_scope_sql = auth_user.sql_base_scope_clause("base_id");
        let existing_sql = format!(
            r#"
            SELECT
                customer_code, sequential,
                jireh_official_status, jireh_official_tech,
                jireh_completed_at
            FROM work_orders
            WHERE UPPER(TRIM(COALESCE(NULLIF(TRIM(source_system), ''), 'JIREH_SPS'))) = $1
              AND TRIM(customer_code) = ANY($2)
              {}
            "#,
            base_scope_sql
        );
        sqlx::query_as::<_, ExistingWorkOrderRow>(&existing_sql)
            .bind(&target_sys_upper)
            .bind(&customer_codes)
            .fetch_all(pool.as_ref())
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let mut existing_map: HashMap<(String, String), ExistingWorkOrderRow> = HashMap::new();
    for row in existing_rows {
        let norm_seq = row.sequential.trim();
        let seq_key = if norm_seq.is_empty() { "000000000".to_string() } else { norm_seq.to_string() };
        existing_map.insert((row.customer_code.trim().to_string(), seq_key), row);
    }

    let mut unchanged_count = 0;
    let mut new_orders = Vec::new();
    let mut updated_orders = Vec::new();

    for mut order in ense_orders {
        let seq = order
            .sequential
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("000000000")
            .to_string();
        let key = (order.customer_code.trim().to_string(), seq.clone());

        let is_final = is_final_order_status(order.estado.as_deref());
        let has_incoming_fecha_fin = order.fecha_fin.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false);

        if let Some(existing) = existing_map.get(&key) {
            let mut diffs: Vec<FieldDiff> = Vec::new();

            // Si la orden ya tiene fecha_fin registrada en base de datos y el archivo entrante viene sin ella,
            // preservamos la fecha fin del sistema para no sobreescribirla ni volver a solicitarla al operador.
            if !has_incoming_fecha_fin && existing.jireh_completed_at.is_some() {
                order.fecha_fin = existing.jireh_completed_at.map(|dt| dt.format("%Y-%m-%d %H:%M:%S").to_string());
            }

            // Solo requiere fecha fin si es estado finalizado, NO viene en el archivo y TAMPOCO existe en el sistema
            let requires_fecha_fin = is_final && !has_incoming_fecha_fin && existing.jireh_completed_at.is_none();

            // Solo evaluamos: Cambio de Técnico, Estado JIREH y Fecha Fin (los demás campos no requieren validación)
            check_field_diff("jireh_official_tech", "Técnico JIREH", existing.jireh_official_tech.as_deref(), order.tecnico.as_deref(), &mut diffs);
            check_field_diff("jireh_official_status", "Estado JIREH", existing.jireh_official_status.as_deref(), order.estado.as_deref(), &mut diffs);

            let parsed_new_comp = order.fecha_fin.as_deref().and_then(parse_flexible_datetime);
            match (existing.jireh_completed_at, parsed_new_comp) {
                (Some(old_dt), Some(new_dt)) => {
                    let diff_secs = (old_dt.timestamp() - new_dt.timestamp()).abs();
                    if diff_secs > 60 {
                        diffs.push(FieldDiff {
                            field_key: "jireh_completed_at".to_string(),
                            field_label: "Fecha Liquidación".to_string(),
                            old_value: Some(old_dt.format("%Y-%m-%d %H:%M").to_string()),
                            new_value: Some(new_dt.format("%Y-%m-%d %H:%M").to_string()),
                        });
                    }
                }
                (None, Some(new_dt)) => {
                    diffs.push(FieldDiff {
                        field_key: "jireh_completed_at".to_string(),
                        field_label: "Fecha Liquidación".to_string(),
                        old_value: None,
                        new_value: Some(new_dt.format("%Y-%m-%d %H:%M").to_string()),
                    });
                }
                _ => {}
            }

            if requires_fecha_fin {
                diffs.push(FieldDiff {
                    field_key: "fecha_fin_requerida".to_string(),
                    field_label: "Fecha Fin (Obligatoria por Estado Finalizado)".to_string(),
                    old_value: existing.jireh_completed_at.map(|dt| dt.format("%Y-%m-%d %H:%M").to_string()),
                    new_value: Some("Sin fecha fin en JIREH - Ingrese fecha para aprobar".to_string()),
                });
            }

            if diffs.is_empty() && !requires_fecha_fin {
                unchanged_count += 1;
            } else {
                let existing_ver = existing_version_map
                    .get(&(order.customer_code.trim().to_string(), seq.clone()))
                    .copied();
                updated_orders.push(ImportPreviewUpdatedOrder {
                    customer_code: order.customer_code.clone(),
                    sequential: seq,
                    customer_name: order.customer_name.clone(),
                    order_type: order.order_type.clone(),
                    sucursal: order.sucursal.clone(),
                    changes: diffs,
                    requires_fecha_fin,
                    source_system: target_system.code.clone(),
                    existing_order_version: existing_ver,
                    raw_order: order,
                });
            }
        } else {
            let requires_fecha_fin = is_final && !has_incoming_fecha_fin;
            new_orders.push(ImportPreviewNewOrder {
                customer_code: order.customer_code.clone(),
                sequential: seq,
                customer_name: order.customer_name.clone(),
                order_type: order.order_type.clone(),
                sucursal: order.sucursal.clone(),
                estado: order.estado.clone(),
                tecnico: order.tecnico.clone(),
                sector: order.sector.clone(),
                barrio: order.barrio.clone(),
                plan_name: order.plan_name.clone(),
                fecha_registro: order.fecha_registro.clone(),
                fecha_fin: order.fecha_fin.clone(),
                origin_notes: order.origin_notes.clone(),
                order_reason: order.order_reason.clone(),
                requires_fecha_fin,
                source_system: target_system.code.clone(),
                existing_order_version: None,
                raw_order: order,
            });
        }
    }

    Ok(Json(ImportPreviewResponse {
        file_name,
        system_code: target_system.code,
        system_name: target_system.name,
        total_rows,
        skipped_non_ense,
        unchanged_count,
        new_orders,
        updated_orders,
        non_ense_orders,
        skipped_types,
    }))
}

struct ResolvedOrderSlot<'a> {
    order: &'a ParsedJirehOrder,
    target_system: String,
    customer_code: String,
    seq_val: String,
    norm_sucursal: String,
    base_id: Option<Uuid>,
    reg_at: Option<chrono::DateTime<Utc>>,
    visit_date: Option<NaiveDate>,
    comp_at: Option<chrono::DateTime<Utc>>,
    resolved_tab: String,
    resolved_category: Option<String>,
    resolved_sector_id: Option<Uuid>,
    resolved_jireh_tech_id: Option<Uuid>,
}

struct CommitLookupCatalogs {
    base_mappings: HashMap<(String, String), Uuid>,
    order_type_applicable: HashMap<String, bool>,
    status_tab_mappings: HashMap<(String, String), String>,
    cat_mappings: HashMap<String, String>,
    colonia_sector_mappings: HashMap<String, Uuid>,
    tech_mappings: HashMap<String, Uuid>,
}

async fn load_commit_lookup_catalogs(pool: &PgPool) -> Result<CommitLookupCatalogs, (StatusCode, String)> {
    let base_mappings = load_branch_base_mappings(pool).await?;

    // Cargar catálogo de tipos de orden para impedir el contrabando de tipos no aplicables a ENSE
    let order_type_rows = sqlx::query_as::<_, (String, bool)>(
        "SELECT UPPER(TRIM(name)), is_ense_applicable FROM order_type_configs",
    )
    .fetch_all(pool)
    .await
    .map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Error cargando catálogo de tipos de orden.".to_string(),
        )
    })?;
    let order_type_applicable: HashMap<String, bool> = order_type_rows.into_iter().collect();

    // Cargar catálogos ligeros para pre-resolver columnas materializadas en memoria (0 queries extras por OT)
    let status_tab_mappings = load_status_tab_mappings(pool).await;

    let order_cat_rows = sqlx::query_as::<_, (String, Option<String>)>(
        "SELECT UPPER(TRIM(name)), operation_category FROM order_type_configs WHERE operation_category IS NOT NULL",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    let mut cat_mappings: HashMap<String, String> = HashMap::new();
    for (ot_name, cat_opt) in order_cat_rows {
        if let Some(cat_val) = cat_opt.map(|s| s.trim().to_uppercase()).filter(|s| !s.is_empty()) {
            cat_mappings.insert(ot_name, cat_val);
        }
    }

    let colonia_sec_rows = sqlx::query_as::<_, (String, Uuid)>(
        "SELECT UPPER(TRIM(colonia_name)), sector_id FROM jireh_colonia_sectors",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    let mut colonia_sector_mappings: HashMap<String, Uuid> = HashMap::new();
    for (col_name, sec_id) in colonia_sec_rows {
        colonia_sector_mappings.insert(col_name, sec_id);
    }

    let tech_map_rows = sqlx::query_as::<_, (String, Uuid)>(
        "SELECT UPPER(TRIM(jireh_tech_name)), technician_id FROM jireh_technician_mappings",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    let mut tech_mappings: HashMap<String, Uuid> = HashMap::new();
    for (j_name, t_id) in tech_map_rows {
        tech_mappings.insert(j_name, t_id);
    }

    Ok(CommitLookupCatalogs {
        base_mappings,
        order_type_applicable,
        status_tab_mappings,
        cat_mappings,
        colonia_sector_mappings,
        tech_mappings,
    })
}

async fn ensure_unmapped_import_placeholders(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    unique_branches: HashSet<(String, String)>,
    unique_statuses: HashSet<(String, String)>,
) {
    for (sys, branch) in unique_branches {
        if let Ok(mut sp) = sqlx::Acquire::begin(&mut **tx).await
            && sqlx::query(
                r#"
                INSERT INTO jireh_base_mappings (source_system, jireh_branch_name, base_id)
                VALUES ($1, $2, NULL)
                ON CONFLICT (source_system, jireh_branch_name) DO NOTHING
                "#,
            )
            .bind(&sys)
            .bind(&branch)
            .execute(&mut *sp)
            .await
            .is_ok()
        {
            let _ = sp.commit().await;
        }
    }

    for (sys, status_name) in unique_statuses {
        if let Ok(mut sp) = sqlx::Acquire::begin(&mut **tx).await
            && sqlx::query(
                r#"
                INSERT INTO external_status_mappings (source_system, external_status_name, mct_status_id)
                VALUES ($1, $2, NULL)
                ON CONFLICT (source_system, external_status_name) DO NOTHING
                "#,
            )
            .bind(&sys)
            .bind(&status_name)
            .execute(&mut *sp)
            .await
            .is_ok()
        {
            let _ = sp.commit().await;
        }
    }
}

type NormalizedImportOrderTuple<'a> = (&'a ParsedJirehOrder, (String, String, String, Option<Uuid>));

fn build_commit_chunk_slots<'a>(
    chunk: &'a [NormalizedImportOrderTuple<'a>],
    catalogs: &CommitLookupCatalogs,
) -> Vec<ResolvedOrderSlot<'a>> {
    let mut dedup_slots: Vec<ResolvedOrderSlot<'a>> = Vec::with_capacity(chunk.len());
    let mut key_to_slot: HashMap<(String, String, String), usize> = HashMap::with_capacity(chunk.len());

    for (order, (target_system, norm_cust, seq_val, base_id)) in chunk {
        let norm_sucursal = normalize_wo_branch(&order.sucursal);
        let reg_at = order.fecha_registro.as_deref().and_then(parse_flexible_datetime);
        let visit_date = order.fecha_visita.as_deref().and_then(parse_flexible_date);
        let comp_at = order.fecha_fin.as_deref().and_then(parse_flexible_datetime);

        let norm_status = order.estado.as_deref().unwrap_or("").trim().to_uppercase();
        let resolved_tab = resolve_order_tab(&catalogs.status_tab_mappings, target_system, &norm_status);

        let resolved_category = catalogs
            .cat_mappings
            .get(&order.order_type.trim().to_uppercase())
            .cloned();
        let resolved_sector_id = order
            .barrio
            .as_deref()
            .map(|b| b.trim().to_uppercase())
            .and_then(|b| catalogs.colonia_sector_mappings.get(&b).copied());
        let resolved_jireh_tech_id = order
            .tecnico
            .as_deref()
            .map(|t| t.trim().to_uppercase())
            .and_then(|t| catalogs.tech_mappings.get(&t).copied());

        let slot = ResolvedOrderSlot {
            order,
            target_system: target_system.clone(),
            customer_code: norm_cust.clone(),
            seq_val: seq_val.clone(),
            norm_sucursal,
            base_id: *base_id,
            reg_at,
            visit_date,
            comp_at,
            resolved_tab,
            resolved_category,
            resolved_sector_id,
            resolved_jireh_tech_id,
        };

        let dedup_key = (target_system.clone(), norm_cust.clone(), seq_val.clone());
        if let Some(&existing_idx) = key_to_slot.get(&dedup_key) {
            dedup_slots[existing_idx] = slot;
        } else {
            key_to_slot.insert(dedup_key, dedup_slots.len());
            dedup_slots.push(slot);
        }
    }

    dedup_slots
}

async fn upsert_commit_orders_chunk(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    auth_user: &AuthenticatedUser,
    file_name: &str,
    dedup_slots: Vec<ResolvedOrderSlot<'_>>,
    imported_new: &mut usize,
    updated: &mut usize,
    errors: &mut Vec<String>,
) {
    if dedup_slots.is_empty() {
        return;
    }

    let n = dedup_slots.len();
    let mut customer_codes: Vec<String> = Vec::with_capacity(n);
    let mut sequentials: Vec<String> = Vec::with_capacity(n);
    let mut customer_names: Vec<String> = Vec::with_capacity(n);
    let mut base_ids: Vec<Option<Uuid>> = Vec::with_capacity(n);
    let mut sectors: Vec<Option<String>> = Vec::with_capacity(n);
    let mut colonias: Vec<Option<String>> = Vec::with_capacity(n);
    let mut address_details: Vec<Option<String>> = Vec::with_capacity(n);
    let mut order_types: Vec<String> = Vec::with_capacity(n);
    let mut plan_names: Vec<Option<String>> = Vec::with_capacity(n);
    let mut reg_ats: Vec<Option<chrono::DateTime<Utc>>> = Vec::with_capacity(n);
    let mut visit_dates: Vec<Option<NaiveDate>> = Vec::with_capacity(n);
    let mut comp_ats: Vec<Option<chrono::DateTime<Utc>>> = Vec::with_capacity(n);
    let mut official_statuses: Vec<Option<String>> = Vec::with_capacity(n);
    let mut official_techs: Vec<Option<String>> = Vec::with_capacity(n);
    let mut identifications: Vec<Option<String>> = Vec::with_capacity(n);
    let mut phone_primaries: Vec<Option<String>> = Vec::with_capacity(n);
    let mut equipment_details: Vec<Option<String>> = Vec::with_capacity(n);
    let mut naps: Vec<Option<String>> = Vec::with_capacity(n);
    let mut postes: Vec<Option<String>> = Vec::with_capacity(n);
    let mut order_reasons: Vec<Option<String>> = Vec::with_capacity(n);
    let mut origin_notes: Vec<Option<String>> = Vec::with_capacity(n);
    let mut jireh_sucursales: Vec<String> = Vec::with_capacity(n);
    let mut source_systems: Vec<String> = Vec::with_capacity(n);
    let mut resolved_tabs: Vec<String> = Vec::with_capacity(n);
    let mut resolved_categories: Vec<Option<String>> = Vec::with_capacity(n);
    let mut resolved_sector_ids: Vec<Option<Uuid>> = Vec::with_capacity(n);
    let mut resolved_jireh_tech_ids: Vec<Option<Uuid>> = Vec::with_capacity(n);

    for s in dedup_slots {
        customer_codes.push(s.customer_code);
        sequentials.push(s.seq_val);
        customer_names.push(s.order.customer_name.clone());
        base_ids.push(s.base_id);
        sectors.push(s.order.sector.clone());
        colonias.push(s.order.barrio.clone());
        address_details.push(s.order.direccion.clone());
        order_types.push(s.order.order_type.clone());
        plan_names.push(s.order.plan_name.clone());
        reg_ats.push(s.reg_at);
        visit_dates.push(s.visit_date);
        comp_ats.push(s.comp_at);
        official_statuses.push(s.order.estado.clone());
        official_techs.push(s.order.tecnico.clone());
        identifications.push(s.order.identification.clone());
        phone_primaries.push(s.order.phone_primary.clone());
        equipment_details.push(s.order.equipment_details.clone());
        naps.push(s.order.nap.clone());
        postes.push(s.order.poste.clone());
        order_reasons.push(s.order.order_reason.clone());
        origin_notes.push(s.order.origin_notes.clone());
        jireh_sucursales.push(s.norm_sucursal);
        source_systems.push(s.target_system);
        resolved_tabs.push(s.resolved_tab);
        resolved_categories.push(s.resolved_category);
        resolved_sector_ids.push(s.resolved_sector_id);
        resolved_jireh_tech_ids.push(s.resolved_jireh_tech_id);
    }

    #[derive(sqlx::FromRow)]
    struct PreImportOrderSnapshot {
        source_system: Option<String>,
        customer_code: String,
        sequential: Option<String>,
        jireh_official_status: Option<String>,
        resolved_tab: String,
        jireh_official_tech: Option<String>,
    }

    let pre_rows: Vec<PreImportOrderSnapshot> = sqlx::query_as(
        r#"
        SELECT wo.source_system, wo.customer_code, wo.sequential,
               wo.jireh_official_status, wo.resolved_tab, wo.jireh_official_tech
        FROM work_orders wo
        INNER JOIN UNNEST($1::text[], $2::text[], $3::text[]) AS k(source_system, customer_code, sequential)
                ON wo.source_system = k.source_system
               AND wo.customer_code = k.customer_code
               AND wo.sequential = k.sequential
        "#,
    )
    .bind(&source_systems)
    .bind(&customer_codes)
    .bind(&sequentials)
    .fetch_all(&mut **tx)
    .await
    .unwrap_or_default();

    let mut pre_map: HashMap<(String, String, String), PreImportOrderSnapshot> =
        HashMap::with_capacity(pre_rows.len());
    for pr in pre_rows {
        let sys = pr.source_system.clone().unwrap_or_default();
        let seq = pr.sequential.clone().unwrap_or_default();
        pre_map.insert((sys, pr.customer_code.clone(), seq), pr);
    }

    #[derive(sqlx::FromRow)]
    struct PostImportOrderRow {
        id: Uuid,
        source_system: Option<String>,
        customer_code: String,
        sequential: Option<String>,
        jireh_official_status: Option<String>,
        resolved_tab: String,
        jireh_official_tech: Option<String>,
        inserted_new: bool,
    }

    let bulk_res = async {
        let mut sp = sqlx::Acquire::begin(&mut **tx).await?;
        let rows = sqlx::query_as::<_, PostImportOrderRow>(
            r#"
            INSERT INTO work_orders (
                customer_code, sequential, customer_name, base_id, sector, colonia, sectorization,
                address_detail, order_type, plan_name, origin_registered_at, origin_visit_date,
                jireh_completed_at, jireh_official_status, jireh_official_tech, mct_status_id,
                priority_level, identification, phone_primary, equipment_details, nap, poste,
                order_reason, origin_notes, jireh_sucursal, source_system,
                resolved_tab, resolved_category, resolved_sector_id, resolved_jireh_tech_id,
                updated_at
            )
            SELECT
                u.customer_code, u.sequential, u.customer_name, u.base_id, u.sector, u.colonia, NULL,
                u.address_detail, u.order_type, u.plan_name, u.origin_registered_at, u.origin_visit_date,
                u.jireh_completed_at, u.jireh_official_status, u.jireh_official_tech, NULL,
                3, u.identification, u.phone_primary, u.equipment_details, u.nap, u.poste,
                u.order_reason, u.origin_notes, u.jireh_sucursal, u.source_system,
                u.resolved_tab, u.resolved_category, u.resolved_sector_id, u.resolved_jireh_tech_id,
                CURRENT_TIMESTAMP
            FROM UNNEST(
                $1::text[], $2::text[], $3::text[], $4::uuid[], $5::text[], $6::text[],
                $7::text[], $8::text[], $9::text[], $10::timestamptz[], $11::date[], $12::timestamptz[],
                $13::text[], $14::text[], $15::text[], $16::text[], $17::text[], $18::text[],
                $19::text[], $20::text[], $21::text[], $22::text[], $23::text[],
                $24::text[], $25::text[], $26::uuid[], $27::uuid[]
            ) AS u(
                customer_code, sequential, customer_name, base_id, sector, colonia,
                address_detail, order_type, plan_name, origin_registered_at, origin_visit_date, jireh_completed_at,
                jireh_official_status, jireh_official_tech, identification, phone_primary, equipment_details, nap,
                poste, order_reason, origin_notes, jireh_sucursal, source_system,
                resolved_tab, resolved_category, resolved_sector_id, resolved_jireh_tech_id
            )
            ON CONFLICT (source_system, customer_code, sequential) DO UPDATE SET
                customer_name = EXCLUDED.customer_name,
                base_id = COALESCE(EXCLUDED.base_id, work_orders.base_id),
                jireh_sucursal = COALESCE(EXCLUDED.jireh_sucursal, work_orders.jireh_sucursal),
                sector = EXCLUDED.sector,
                colonia = EXCLUDED.colonia,
                address_detail = EXCLUDED.address_detail,
                order_type = EXCLUDED.order_type,
                plan_name = EXCLUDED.plan_name,
                origin_registered_at = COALESCE(EXCLUDED.origin_registered_at, work_orders.origin_registered_at),
                origin_visit_date = COALESCE(EXCLUDED.origin_visit_date, work_orders.origin_visit_date),
                jireh_completed_at = COALESCE(EXCLUDED.jireh_completed_at, work_orders.jireh_completed_at),
                jireh_official_status = EXCLUDED.jireh_official_status,
                jireh_official_tech = EXCLUDED.jireh_official_tech,
                mct_status_id = work_orders.mct_status_id,
                identification = COALESCE(EXCLUDED.identification, work_orders.identification),
                phone_primary = COALESCE(EXCLUDED.phone_primary, work_orders.phone_primary),
                equipment_details = COALESCE(EXCLUDED.equipment_details, work_orders.equipment_details),
                nap = COALESCE(EXCLUDED.nap, work_orders.nap),
                poste = COALESCE(EXCLUDED.poste, work_orders.poste),
                order_reason = COALESCE(EXCLUDED.order_reason, work_orders.order_reason),
                origin_notes = COALESCE(EXCLUDED.origin_notes, work_orders.origin_notes),
                resolved_tab = EXCLUDED.resolved_tab,
                resolved_category = COALESCE(EXCLUDED.resolved_category, work_orders.resolved_category),
                resolved_sector_id = COALESCE(EXCLUDED.resolved_sector_id, work_orders.resolved_sector_id),
                resolved_jireh_tech_id = EXCLUDED.resolved_jireh_tech_id,
                updated_at = CURRENT_TIMESTAMP
            RETURNING id, source_system, customer_code, sequential, jireh_official_status, resolved_tab, jireh_official_tech, (xmax = 0) AS inserted_new
            "#,
        )
        .bind(&customer_codes)
        .bind(&sequentials)
        .bind(&customer_names)
        .bind(&base_ids)
        .bind(&sectors)
        .bind(&colonias)
        .bind(&address_details)
        .bind(&order_types)
        .bind(&plan_names)
        .bind(&reg_ats)
        .bind(&visit_dates)
        .bind(&comp_ats)
        .bind(&official_statuses)
        .bind(&official_techs)
        .bind(&identifications)
        .bind(&phone_primaries)
        .bind(&equipment_details)
        .bind(&naps)
        .bind(&postes)
        .bind(&order_reasons)
        .bind(&origin_notes)
        .bind(&jireh_sucursales)
        .bind(&source_systems)
        .bind(&resolved_tabs)
        .bind(&resolved_categories)
        .bind(&resolved_sector_ids)
        .bind(&resolved_jireh_tech_ids)
        .fetch_all(&mut *sp)
        .await?;
        sp.commit().await?;
        Ok::<Vec<PostImportOrderRow>, sqlx::Error>(rows)
    }
    .await;

    match bulk_res {
        Ok(rows) => {
            let batch_new = rows.iter().filter(|r| r.inserted_new).count();
            *imported_new += batch_new;
            *updated += rows.len().saturating_sub(batch_new);

            let mut log_order_ids: Vec<Uuid> = Vec::new();
            let mut log_actions: Vec<String> = Vec::new();
            let mut log_titles: Vec<String> = Vec::new();
            let mut log_notes: Vec<String> = Vec::new();

            for row in rows {
                let sys_lbl = row.source_system.as_deref().unwrap_or("ORIGEN");
                let new_st = row.jireh_official_status.as_deref().unwrap_or("Sin estado").trim();
                let new_tech = row.jireh_official_tech.as_deref().unwrap_or("").trim();

                if row.inserted_new {
                    log_order_ids.push(row.id);
                    log_actions.push("IMPORTACION_INGRESO".to_string());
                    log_titles.push(format!("Ingresada desde {}", file_name));
                    let tech_part = if new_tech.is_empty() {
                        String::new()
                    } else {
                        format!(" · Técnico origen: {}", new_tech)
                    };
                    log_notes.push(format!(
                        "Sistema: {} · Estado inicial: {} ({}){}",
                        sys_lbl, new_st, row.resolved_tab, tech_part
                    ));
                } else {
                    let key = (
                        row.source_system.clone().unwrap_or_default(),
                        row.customer_code.clone(),
                        row.sequential.clone().unwrap_or_default(),
                    );
                    if let Some(prev) = pre_map.get(&key) {
                        let old_st = prev.jireh_official_status.as_deref().unwrap_or("Sin estado").trim();
                        let old_tech = prev.jireh_official_tech.as_deref().unwrap_or("").trim();
                        let status_changed = !old_st.eq_ignore_ascii_case(new_st)
                            || prev.resolved_tab != row.resolved_tab;
                        let tech_changed = !old_tech.eq_ignore_ascii_case(new_tech);

                        if status_changed {
                            log_order_ids.push(row.id);
                            log_actions.push("IMPORTACION_ESTADO".to_string());
                            log_titles.push(format!("Estado actualizado: {} → {}", new_st, row.resolved_tab));
                            let tech_note = if tech_changed && !new_tech.is_empty() {
                                format!(" · Técnico origen: {}", new_tech)
                            } else {
                                String::new()
                            };
                            log_notes.push(format!(
                                "Importación: {} ({}) · Anterior: {} ({}) → Nuevo: {} ({}){}",
                                file_name,
                                sys_lbl,
                                old_st,
                                prev.resolved_tab,
                                new_st,
                                row.resolved_tab,
                                tech_note
                            ));
                        } else if tech_changed {
                            log_order_ids.push(row.id);
                            log_actions.push("IMPORTACION_TECNICO".to_string());
                            log_titles.push("Técnico origen actualizado en importación".to_string());
                            log_notes.push(format!(
                                "Importación: {} ({}) · '{}' → '{}'",
                                file_name,
                                sys_lbl,
                                if old_tech.is_empty() { "Sin técnico" } else { old_tech },
                                if new_tech.is_empty() { "Sin técnico" } else { new_tech }
                            ));
                        }
                    }
                }
            }

            if !log_order_ids.is_empty()
                && let Ok(mut sp_log) = sqlx::Acquire::begin(&mut **tx).await
                && sqlx::query(
                    r#"
                    INSERT INTO work_order_logs (work_order_id, user_id, action_type, title, notes)
                    SELECT u.wo_id, $1, u.act, u.title, u.notes
                    FROM UNNEST($2::uuid[], $3::text[], $4::text[], $5::text[]) AS u(wo_id, act, title, notes)
                    "#,
                )
                .bind(auth_user.user_id)
                .bind(&log_order_ids)
                .bind(&log_actions)
                .bind(&log_titles)
                .bind(&log_notes)
                .execute(&mut *sp_log)
                .await
                .is_ok()
            {
                let _ = sp_log.commit().await;
            }
        }
        Err(e) => {
            error!("Error en bulk UNNEST commit: {}", e);
            errors.push(format!("Lote de {} OTs: no pudo confirmarse por validación de integridad.", n));
        }
    }
}

pub async fn commit_import_orders(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<CommitImportRequest>,
) -> Result<Json<ImportSummary>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_view_import",
        "No tienes permiso para confirmar importaciones de órdenes.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let catalogs = load_commit_lookup_catalogs(pool.as_ref()).await?;

    if payload.orders.is_empty() && payload.record_batch == Some(false) {
        return Err((
            StatusCode::BAD_REQUEST,
            "No se enviaron órdenes para confirmar en el lote.".to_string(),
        ));
    }

    // Pre-validación integral (sistema, base territorial, tipos de orden y alcance de OTs existentes)
    let mut unique_branches: HashSet<(String, String)> = HashSet::new();
    let mut unique_statuses: HashSet<(String, String)> = HashSet::new();
    let mut normalized_items: Vec<(String, String, String, Option<Uuid>)> =
        Vec::with_capacity(payload.orders.len());

    for order in &payload.orders {
        let (target_system, norm_cust, seq_val) = normalize_wo_key(
            order.source_system.as_deref(),
            &order.customer_code,
            order.sequential.as_deref(),
        )?;
        let norm_order_type = order.order_type.trim().to_uppercase();
        if norm_order_type.is_empty() {
            return Err((
                StatusCode::UNPROCESSABLE_ENTITY,
                "Una o más órdenes no especifican un tipo de orden válido.".to_string(),
            ));
        }
        match catalogs.order_type_applicable.get(&norm_order_type) {
            Some(true) => {}
            Some(false) => {
                return Err((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    format!(
                        "El tipo de orden '{}' está marcado como Fuera de Área y no puede confirmarse como orden operativa.",
                        order.order_type.trim()
                    ),
                ));
            }
            None => {
                return Err((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    format!(
                        "El tipo de orden '{}' no está habilitado en el catálogo operativo. Habilítalo desde vista previa antes de importar.",
                        order.order_type.trim()
                    ),
                ));
            }
        }

        let norm_sucursal = normalize_wo_branch(&order.sucursal);
        let base_id = catalogs.base_mappings.get(&(target_system.clone(), norm_sucursal.clone())).copied();
        if !norm_sucursal.is_empty() {
            unique_branches.insert((target_system.clone(), norm_sucursal));
        }
        let norm_status = order.estado.as_deref().unwrap_or("").trim().to_uppercase();
        if !norm_status.is_empty() {
            unique_statuses.insert((target_system.clone(), norm_status));
        }
        normalized_items.push((target_system, norm_cust, seq_val, base_id));
    }

    validate_import_batch_scope(pool.as_ref(), &auth_user, &normalized_items).await?;

    let mut imported_new = 0;
    let mut updated = 0;
    let mut errors = Vec::new();

    let mut tx = pool.begin().await.map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Error iniciando transacción de confirmación.".to_string(),
        )
    })?;

    if auth_user.all_bases && auth_user.all_systems {
        ensure_unmapped_import_placeholders(&mut tx, unique_branches, unique_statuses).await;
    }

    const BULK_CHUNK_SIZE: usize = 500;
    let combined_orders: Vec<NormalizedImportOrderTuple<'_>> = payload
        .orders
        .iter()
        .zip(normalized_items)
        .collect();
    for chunk in combined_orders.chunks(BULK_CHUNK_SIZE) {
        let dedup_slots = build_commit_chunk_slots(chunk, &catalogs);
        upsert_commit_orders_chunk(
            &mut tx,
            &auth_user,
            &payload.file_name,
            dedup_slots,
            &mut imported_new,
            &mut updated,
            &mut errors,
        )
        .await;
    }

    let total_rows = payload.orders.len();
    if payload.record_batch.unwrap_or(true) {
        let (batch_source_system, rec_total, rec_new, rec_updated, rec_err) = if !payload.orders.is_empty() {
            let derived_sys = normalize_wo_system(payload.orders.first().and_then(|o| o.source_system.as_deref()));
            (
                derived_sys,
                total_rows as i32,
                imported_new as i32,
                updated as i32,
                errors.len() as i32,
            )
        } else {
            let summary_sys = normalize_wo_system(payload.batch_source_system.as_deref());
            if !auth_user.can_access_system_code(Some(&summary_sys)) {
                return Err((
                    StatusCode::FORBIDDEN,
                    "No tienes permiso para registrar lotes en ese sistema externo.".to_string(),
                ));
            }
            let rt = payload.batch_total_records.unwrap_or(0).max(0);
            let rn = payload.batch_new_records.unwrap_or(0).clamp(0, rt);
            let ru = payload.batch_updated_records.unwrap_or(0).clamp(0, rt.saturating_sub(rn));
            let re = payload.batch_error_count.unwrap_or(0).max(0);
            (summary_sys, rt, rn, ru, re)
        };

        sqlx::query(
            r#"
            INSERT INTO import_batches (file_name, user_id, source_system, total_records, new_records, updated_records, error_count, status)
            VALUES ($1, $2, $3, $4, $5, $6, $7, 'COMPLETADO')
            "#,
        )
        .bind(&payload.file_name)
        .bind(auth_user.user_id)
        .bind(&batch_source_system)
        .bind(rec_total)
        .bind(rec_new)
        .bind(rec_updated)
        .bind(rec_err)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("commit_import_orders insert import_batches", e))?;

        let batch_details = format!(
            "Archivo: {} · Total: {} | Nuevas: {} | Actualizadas: {} | Errores: {}",
            payload.file_name, rec_total, rec_new, rec_updated, rec_err
        );
        let batch_title = format!("Importación de Archivo ({})", batch_source_system);
        crate::audit::log_actor_event_tx(
            &mut tx,
            &auth_user,
            crate::audit::ActivityEvent {
                module: "IMPORTACION",
                action_type: "IMPORTACION_LOTE",
                title: &batch_title,
                details: Some(&batch_details),
                source_system: Some(&batch_source_system),
                target_label: Some(&payload.file_name),
                ..Default::default()
            },
        )
        .await?;
    }

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("commit_import_orders commit tx", e))?;

    Ok(Json(ImportSummary {
        file_name: payload.file_name,
        total_rows,
        imported_new,
        updated,
        skipped_non_ense: 0,
        errors,
    }))
}

pub async fn get_last_sweep(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<Option<LastSweepInfo>>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    let sys_clause = auth_user.sql_system_scope_clause("source_system");
    let query_str = format!(
        r#"
        SELECT id, file_name, source_system, total_records, new_records, updated_records, created_at
        FROM import_batches
        WHERE TRUE {}
        ORDER BY created_at DESC
        LIMIT 1
        "#,
        sys_clause
    );
    let row = sqlx::query_as::<_, LastSweepInfo>(&query_str)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_last_sweep", e))?;

    Ok(Json(row))
}

pub async fn get_sweeps_by_system(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<Vec<SystemSweepSummary>>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    let base_clause = auth_user.sql_base_scope_clause("base_id");
    let sys_clause = if auth_user.all_systems {
        String::new()
    } else if auth_user.allowed_system_ids.is_empty() {
        "WHERE FALSE".to_string()
    } else {
        let ids: Vec<String> = auth_user
            .allowed_system_ids
            .iter()
            .map(|id| format!("'{}'::uuid", id))
            .collect();
        format!("WHERE s.id IN ({})", ids.join(", "))
    };

    let query_str = format!(
        r#"
        SELECT 
            s.id AS system_id,
            s.code AS system_code,
            s.name AS system_name,
            s.is_active,
            COALESCE((SELECT COUNT(*) FROM work_orders WHERE source_system = s.code {}), 0)::bigint AS orders_count,
            ib.id AS batch_id,
            ib.file_name,
            ib.total_records,
            ib.new_records,
            ib.updated_records,
            ib.created_at AS last_sweep_at
        FROM external_systems s
        LEFT JOIN LATERAL (
            SELECT id, file_name, total_records, new_records, updated_records, created_at
            FROM import_batches
            WHERE source_system = s.code
            ORDER BY created_at DESC
            LIMIT 1
        ) ib ON true
        {}
        ORDER BY s.name ASC
        "#,
        base_clause, sys_clause
    );
    let rows = sqlx::query_as::<_, SystemSweepSummary>(&query_str)
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_sweeps_by_system", e))?;

    Ok(Json(rows))
}

pub async fn batch_exclude_preview_orders(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<BatchExcludePreviewOrdersRequest>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    require_perm(
        &auth_user,
        "can_move_out_of_ense",
        "No tienes permiso para trasladar órdenes Fuera de Área.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    if payload.orders.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "No se enviaron órdenes para trasladar".to_string(),
        ));
    }

    for order in &payload.orders {
        if !auth_user.can_access_system_code(order.source_system.as_deref()) {
            return Err((
                StatusCode::FORBIDDEN,
                "No tienes permiso para trasladar órdenes de sistemas externos fuera de tu alcance.".to_string(),
            ));
        }
    }

    let base_mappings = load_branch_base_mappings(pool.as_ref()).await?;

    let mut prepared_items: Vec<(String, String, String, Option<Uuid>)> =
        Vec::with_capacity(payload.orders.len());
    for order in &payload.orders {
        let (target_system, norm_cust, seq_val) = normalize_wo_key(
            order.source_system.as_deref(),
            &order.customer_code,
            order.sequential.as_deref(),
        )?;
        let norm_sucursal = normalize_wo_branch(&order.sucursal);
        let base_id: Option<Uuid> = base_mappings.get(&(target_system.clone(), norm_sucursal)).copied();
        prepared_items.push((target_system, norm_cust, seq_val, base_id));
    }
    validate_import_batch_scope(pool.as_ref(), &auth_user, &prepared_items).await?;

    let mut tx = pool.begin().await.map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Error iniciando transacción de exclusión.".to_string(),
        )
    })?;

    lock_and_validate_preview_orders(
        &mut tx,
        &prepared_items,
        payload.expected_versions.as_ref(),
        true,
    )
    .await?;

    let reason_val = if payload.reason.trim().is_empty() {
        "Fuera de Área (Trasladada en importación)".to_string()
    } else {
        payload.reason.trim().to_string()
    };

    let mut moved_count = 0;

    for (order, (target_system, norm_cust, seq_val, base_id)) in payload.orders.iter().zip(prepared_items) {
        let norm_sucursal = normalize_wo_branch(&order.sucursal);
        let reg_at = order.fecha_registro.as_deref().and_then(parse_flexible_datetime);
        let visit_date = order.fecha_visita.as_deref().and_then(parse_flexible_date);
        let comp_at = order.fecha_fin.as_deref().and_then(parse_flexible_datetime);

        let mut sp = sqlx::Acquire::begin(&mut *tx).await.map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Error creando punto de guardado en traslado.".to_string(),
            )
        })?;

        let order_res: Result<Uuid, sqlx::Error> = sqlx::query_scalar(
            r#"
            INSERT INTO work_orders (
                customer_code, sequential, customer_name, base_id, sector, colonia, sectorization,
                address_detail, order_type, plan_name, origin_registered_at, origin_visit_date,
                jireh_completed_at, jireh_official_status, jireh_official_tech, mct_status_id,
                priority_level, identification, phone_primary, equipment_details, nap, poste,
                order_reason, origin_notes, jireh_sucursal, source_system,
                is_excluded_from_ense, exclusion_reason, excluded_at, updated_at
            )
            VALUES (
                $1, $2, $3, $4, $5, $6, NULL,
                $7, $8, $9, $10, $11, $12, $13, $14, NULL, 3, $15, $16, $17, $18, $19, $20, $21, $22, $23,
                TRUE, $24, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP
            )
            ON CONFLICT (source_system, customer_code, sequential) DO UPDATE SET
                is_excluded_from_ense = TRUE,
                exclusion_reason = $24,
                excluded_at = CURRENT_TIMESTAMP,
                updated_at = CURRENT_TIMESTAMP
            RETURNING id
            "#,
        )
        .bind(&norm_cust)
        .bind(&seq_val)
        .bind(&order.customer_name)
        .bind(base_id)
        .bind(&order.sector)
        .bind(&order.barrio)
        .bind(&order.direccion)
        .bind(&order.order_type)
        .bind(&order.plan_name)
        .bind(reg_at)
        .bind(visit_date)
        .bind(comp_at)
        .bind(&order.estado)
        .bind(&order.tecnico)
        .bind(&order.identification)
        .bind(&order.phone_primary)
        .bind(&order.equipment_details)
        .bind(&order.nap)
        .bind(&order.poste)
        .bind(&order.order_reason)
        .bind(&order.origin_notes)
        .bind(&norm_sucursal)
        .bind(&target_system)
        .bind(&reason_val)
        .fetch_one(&mut *sp)
        .await;

        match order_res {
            Ok(rec_id) => {
                let _ = sqlx::query!(
                    r#"
                    INSERT INTO work_order_logs (work_order_id, user_id, action_type, title, notes)
                    VALUES ($1, $2, 'EXCLUSION_IMPORT', 'Trasladada fuera de ENSE en importación', $3)
                    "#,
                    rec_id,
                    auth_user.user_id,
                    reason_val
                )
                .execute(&mut *sp)
                .await;
                if sp.commit().await.is_ok() {
                    moved_count += 1;
                }
            }
            Err(e) => {
                error!("Error excluyendo orden preview {}: {}", norm_cust, e);
                let _ = sp.rollback().await;
            }
        }
    }

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("batch_exclude_preview_orders commit", e))?;

    Ok(Json(serde_json::json!({
        "success": true,
        "moved_count": moved_count
    })))
}
