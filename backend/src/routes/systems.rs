use axum::{
    extract::{Multipart, Path, State},
    http::StatusCode,
    response::Json,
    Extension,
};
use calamine::{open_workbook_auto_from_rs, Data, Reader};
use sqlx::PgPool;
use std::io::Cursor;
use std::sync::Arc;
use uuid::Uuid;

use crate::auth::{require_any_perm, require_governance_admin, AuthenticatedUser};

use crate::models::{
    CreateExternalSystemRequest, DetectHeadersResponse, ExternalSystem,
    SaveSystemColumnMappingsRequest, SuggestedMapping, SystemColumnMapping,
    TargetFieldDefinition, UpdateExternalSystemRequest,
};

pub fn get_standard_target_fields() -> Vec<TargetFieldDefinition> {
    vec![
        TargetFieldDefinition {
            key: "customer_code".to_string(),
            label: "Código de Cliente / Abonado".to_string(),
            description: "Identificador único o número de contrato del cliente en la empresa".to_string(),
            category: "identificacion".to_string(),
            is_required: true,
            example_hint: "Ej: 14205, C-8892, 00213".to_string(),
        },
        TargetFieldDefinition {
            key: "customer_name".to_string(),
            label: "Nombre del Cliente / Titular".to_string(),
            description: "Nombre y apellido o razón social del cliente abonado".to_string(),
            category: "identificacion".to_string(),
            is_required: true,
            example_hint: "Ej: JUAN CARLOS PEREZ, COMERCIAL XYZ".to_string(),
        },
        TargetFieldDefinition {
            key: "order_type".to_string(),
            label: "Tipo de Orden / Labor".to_string(),
            description: "Tipo de trabajo técnico a realizar (Instalación, Reparación, Retiro, Traslado, etc.)".to_string(),
            category: "operativa".to_string(),
            is_required: true,
            example_hint: "Ej: INSTALACION DE INTERNET, REPARACION FIBRA".to_string(),
        },
        TargetFieldDefinition {
            key: "estado".to_string(),
            label: "Estado Oficial en Origen".to_string(),
            description: "Estado de la orden según el sistema externo (PENDIENTE, TERMINADO, ANULADO, etc.)".to_string(),
            category: "operativa".to_string(),
            is_required: true,
            example_hint: "Ej: PENDIENTE, REALIZADO, EN PROCESO".to_string(),
        },
        TargetFieldDefinition {
            key: "fecha_registro".to_string(),
            label: "Fecha de Registro / Creación".to_string(),
            description: "Fecha y hora cuando la orden fue ingresada o creada en el sistema origen".to_string(),
            category: "fechas".to_string(),
            is_required: true,
            example_hint: "Ej: 2026-10-15 09:30:00 o 15/10/2026".to_string(),
        },
        TargetFieldDefinition {
            key: "sucursal".to_string(),
            label: "Sucursal / Base en Origen".to_string(),
            description: "Nombre de la sucursal, ciudad o base donde se ejecutará el trabajo".to_string(),
            category: "ubicacion".to_string(),
            is_required: true,
            example_hint: "Ej: SEDE NORTE, SEDE CENTRAL, SEDE SUR".to_string(),
        },
        TargetFieldDefinition {
            key: "sequential".to_string(),
            label: "Ticket / Secuencial".to_string(),
            description: "Número estandarizado de ticket, secuencial o folio de seguimiento de la orden".to_string(),
            category: "identificacion".to_string(),
            is_required: false,
            example_hint: "Ej: 000001837, TK-9941".to_string(),
        },
        TargetFieldDefinition {
            key: "order_reason".to_string(),
            label: "Motivo de la Orden".to_string(),
            description: "Subclasificación o razón detallada del problema o servicio".to_string(),
            category: "operativa".to_string(),
            is_required: false,
            example_hint: "Ej: INTERNET LENTO, FIBRA ATENUADA, CORTE FISICO".to_string(),
        },
        TargetFieldDefinition {
            key: "colonia".to_string(),
            label: "Barrio / Colonia".to_string(),
            description: "Nombre de la colonia, barrio o vecindario donde reside el cliente".to_string(),
            category: "ubicacion".to_string(),
            is_required: false,
            example_hint: "Ej: COL. EL ZAPOTAL, B° EL CENTRO".to_string(),
        },
        TargetFieldDefinition {
            key: "sector".to_string(),
            label: "Sector / Zona".to_string(),
            description: "Sector geográfico o cuadrante asignado en el sistema origen".to_string(),
            category: "ubicacion".to_string(),
            is_required: false,
            example_hint: "Ej: SECTOR RIVERA HERNANDEZ, NOR-ESTE".to_string(),
        },
        TargetFieldDefinition {
            key: "direccion".to_string(),
            label: "Dirección Completa".to_string(),
            description: "Dirección física detallada, bloque, casa y referencias".to_string(),
            category: "ubicacion".to_string(),
            is_required: false,
            example_hint: "Ej: Bloque B Casa 12, frente al parque".to_string(),
        },
        TargetFieldDefinition {
            key: "fecha_fin".to_string(),
            label: "Fecha Fin / Culminación".to_string(),
            description: "Fecha y hora cuando la orden fue liquidada o concluida. Congela el cálculo de SLA.".to_string(),
            category: "fechas".to_string(),
            is_required: false,
            example_hint: "Ej: 2026-10-18 16:45:00 o 18/10/2026".to_string(),
        },
        TargetFieldDefinition {
            key: "fecha_visita".to_string(),
            label: "Fecha de Visita Programada".to_string(),
            description: "Fecha acordada para la visita técnica".to_string(),
            category: "fechas".to_string(),
            is_required: false,
            example_hint: "Ej: 2026-10-16".to_string(),
        },
        TargetFieldDefinition {
            key: "tecnico".to_string(),
            label: "Técnico Oficial en Origen".to_string(),
            description: "Nombre del técnico o cuadrilla asignado en el sistema externo".to_string(),
            category: "operativa".to_string(),
            is_required: false,
            example_hint: "Ej: CARLOS MENDOZA, CUADRILLA 4".to_string(),
        },
        TargetFieldDefinition {
            key: "phone_primary".to_string(),
            label: "Teléfono Principal".to_string(),
            description: "Número telefónico principal de contacto del cliente".to_string(),
            category: "identificacion".to_string(),
            is_required: false,
            example_hint: "Ej: 9988-7766".to_string(),
        },
        TargetFieldDefinition {
            key: "phone_secondary".to_string(),
            label: "Teléfono Secundario".to_string(),
            description: "Número telefónico alternativo".to_string(),
            category: "identificacion".to_string(),
            is_required: false,
            example_hint: "Ej: 2550-1234".to_string(),
        },
        TargetFieldDefinition {
            key: "identification".to_string(),
            label: "Identificación / DNI / RTN".to_string(),
            description: "Documento nacional de identificación o registro tributario".to_string(),
            category: "identificacion".to_string(),
            is_required: false,
            example_hint: "Ej: 0501-1990-12345".to_string(),
        },
        TargetFieldDefinition {
            key: "plan_name".to_string(),
            label: "Plan / Servicio Contratado".to_string(),
            description: "Nombre o velocidad del plan de internet/televisión/telefonía".to_string(),
            category: "red_y_equipos".to_string(),
            is_required: false,
            example_hint: "Ej: PLAN 100 MEGAS FIBRA, RESIDENCIAL 50M".to_string(),
        },
        TargetFieldDefinition {
            key: "equipment_details".to_string(),
            label: "Equipos (ONU / MAC / Serie)".to_string(),
            description: "Detalle de los equipos asignados al cliente (marca, modelo, MAC, serial)".to_string(),
            category: "red_y_equipos".to_string(),
            is_required: false,
            example_hint: "Ej: ONU HUAWEI HG8245H, MAC: A4:72:95...".to_string(),
        },
        TargetFieldDefinition {
            key: "nap".to_string(),
            label: "Caja NAP / Mufa".to_string(),
            description: "Identificador de la caja NAP o punto de distribución de fibra óptica".to_string(),
            category: "red_y_equipos".to_string(),
            is_required: false,
            example_hint: "Ej: NAP-04-SPS, CAJA 12 PUERTO 3".to_string(),
        },
        TargetFieldDefinition {
            key: "poste".to_string(),
            label: "Poste / Soporte de Red".to_string(),
            description: "Número o referencia del poste de tendido eléctrico o de telecomunicaciones".to_string(),
            category: "red_y_equipos".to_string(),
            is_required: false,
            example_hint: "Ej: P-1029, POSTE ENEE 449".to_string(),
        },
        TargetFieldDefinition {
            key: "origin_notes".to_string(),
            label: "Observaciones / Bitácora de Origen".to_string(),
            description: "Comentarios, bitácora o notas ingresadas por atención al cliente o despacho".to_string(),
            category: "operativa".to_string(),
            is_required: false,
            example_hint: "Ej: Cliente reporta LOS parpadeando en rojo desde ayer".to_string(),
        },
    ]
}

pub async fn get_systems(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<Vec<ExternalSystem>>, (StatusCode, String)> {
    let pool = crate::db::require_pool(&pool)?;

    let base_clause = auth_user.sql_base_scope_clause("wo.base_id");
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

    let sql = format!(
        r#"
        SELECT 
            s.id,
            s.code,
            s.name,
            s.description,
            s.is_default,
            s.is_active,
            (SELECT COUNT(*)::bigint FROM system_column_mappings m WHERE m.system_id = s.id) AS mapped_columns_count,
            (SELECT COUNT(*)::bigint FROM work_orders wo WHERE wo.source_system = s.code {base_clause}) AS orders_count,
            s.detected_headers,
            s.created_at,
            s.updated_at
        FROM external_systems s
        {sys_clause}
        ORDER BY s.name ASC
        "#,
        base_clause = base_clause,
        sys_clause = sys_clause
    );

    let systems = sqlx::query_as::<_, ExternalSystem>(&sql)
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_systems", e))?;

    Ok(Json(systems))
}

pub async fn create_system(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Json(payload): Json<CreateExternalSystemRequest>,
) -> Result<Json<ExternalSystem>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para configurar sistemas externos en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let clean_code = payload.code.trim().to_uppercase().replace(' ', "_");
    if clean_code.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "El código del sistema es obligatorio".to_string()));
    }
    let clean_name = payload.name.trim().to_string();
    if clean_name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "El nombre del sistema es obligatorio".to_string()));
    }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("create_system begin tx", e))?;

    let system = sqlx::query_as::<_, ExternalSystem>(
        r#"
        INSERT INTO external_systems (code, name, description, is_default, is_active, detected_headers)
        VALUES ($1, $2, $3, false, true, '[]'::jsonb)
        RETURNING id, code, name, description, is_default, is_active, 0::bigint as mapped_columns_count, 0::bigint as orders_count, detected_headers, created_at, updated_at
        "#,
    )
    .bind(&clean_code)
    .bind(&clean_name)
    .bind(payload.description.as_deref().map(|s| s.trim()))
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err_with_conflict("create_system", "Ya existe un sistema externo con ese código", e))?;

    let details = format!("Se registró el sistema externo '{}' ({}).", system.name, system.code);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "SISTEMA_CREADO",
            title: "Sistema externo creado",
            details: Some(&details),
            source_system: Some(&system.code),
            target_label: Some(&system.code),
            after_data: Some(serde_json::json!({
                "id": system.id,
                "code": &system.code,
                "name": &system.name,
                "description": &system.description,
                "is_active": system.is_active,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("create_system commit", e))?;

    Ok(Json(system))
}

pub async fn update_system(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(system_id): Path<Uuid>,
    Json(payload): Json<UpdateExternalSystemRequest>,
) -> Result<Json<ExternalSystem>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para editar sistemas externos en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let clean_name = payload.name.trim().to_string();
    if clean_name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "El nombre del sistema no puede estar vacío".to_string()));
    }

    let before_sys = sqlx::query_as::<_, (String, String, Option<String>, bool)>(
        "SELECT code, name, description, is_active FROM external_systems WHERE id = $1"
    )
    .bind(system_id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("update_system lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Sistema externo no encontrado".to_string()))?;

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("update_system begin tx", e))?;

    let system = sqlx::query_as::<_, ExternalSystem>(
        r#"
        UPDATE external_systems
        SET name = $1,
            description = $2,
            is_active = COALESCE($3, is_active),
            updated_at = CURRENT_TIMESTAMP
        WHERE id = $4
        RETURNING id, code, name, description, is_default, is_active, 
                  (SELECT COUNT(*) FROM system_column_mappings WHERE system_id = $4)::bigint AS mapped_columns_count,
                  (SELECT COUNT(*) FROM work_orders WHERE source_system = external_systems.code)::bigint AS orders_count,
                  detected_headers,
                  created_at, updated_at
        "#,
    )
    .bind(&clean_name)
    .bind(payload.description.as_deref().map(|s| s.trim()))
    .bind(payload.is_active)
    .bind(system_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| crate::errors::db_err("update_system", e))?;

    let details = format!("Se actualizó el sistema externo '{}' ({}).", system.name, system.code);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "SISTEMA_EDITADO",
            title: "Sistema externo actualizado",
            details: Some(&details),
            source_system: Some(&system.code),
            target_label: Some(&system.code),
            before_data: Some(serde_json::json!({
                "code": &before_sys.0,
                "name": &before_sys.1,
                "description": &before_sys.2,
                "is_active": before_sys.3,
            })),
            after_data: Some(serde_json::json!({
                "code": &system.code,
                "name": &system.name,
                "description": &system.description,
                "is_active": system.is_active,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("update_system commit", e))?;

    Ok(Json(system))
}

pub async fn delete_system(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(system_id): Path<Uuid>,
) -> Result<StatusCode, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para eliminar sistemas externos en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let system = sqlx::query_as::<_, ExternalSystem>(
        "SELECT id, code, name, description, is_default, is_active, 0::bigint AS mapped_columns_count, 0::bigint AS orders_count, detected_headers, created_at, updated_at FROM external_systems WHERE id = $1",
    )
    .bind(system_id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_system lookup", e))?
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Sistema no encontrado".to_string()))?;

    // Verificar si existen órdenes asociadas a este sistema
    let orders_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM work_orders WHERE source_system = $1",
    )
    .bind(&system.code)
    .fetch_one(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("delete_system check orders", e))?;

    if orders_count > 0 {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "No se puede eliminar el sistema '{}' porque tiene {} orden(es) registradas en la base de datos.",
                system.name, orders_count
            ),
        ));
    }

    let mut tx = pool.begin().await.map_err(|e| crate::errors::db_err("delete_system begin tx", e))?;

    // Limpiar catálogos asociados a este sistema de forma atómica si no tiene órdenes
    sqlx::query("DELETE FROM external_status_mappings WHERE source_system = $1")
        .bind(&system.code)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_system clean status mappings", e))?;

    sqlx::query("DELETE FROM jireh_base_mappings WHERE source_system = $1")
        .bind(&system.code)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_system clean base mappings", e))?;

    sqlx::query("DELETE FROM import_batches WHERE source_system = $1")
        .bind(&system.code)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_system clean import batches", e))?;

    sqlx::query("DELETE FROM external_systems WHERE id = $1")
        .bind(system_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("delete_system", e))?;

    let details = format!("Se eliminó el sistema externo '{}' ({}).", system.name, system.code);
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "SISTEMA_ELIMINADO",
            title: "Sistema externo eliminado",
            details: Some(&details),
            source_system: Some(&system.code),
            target_label: Some(&system.code),
            before_data: Some(serde_json::json!({
                "id": system.id,
                "code": &system.code,
                "name": &system.name,
                "description": &system.description,
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit().await.map_err(|e| crate::errors::db_err("delete_system commit", e))?;

    Ok(StatusCode::NO_CONTENT)
}

pub async fn get_system_mappings(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(system_id): Path<Uuid>,
) -> Result<Json<Vec<SystemColumnMapping>>, (StatusCode, String)> {
    require_any_perm(
        &auth_user,
        &["can_view_governance", "can_manage_governance"],
        "No tienes permiso para consultar mapeos de Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let mappings = sqlx::query_as::<_, SystemColumnMapping>(
        r#"
        SELECT id, system_id, source_column_name, target_field_key, is_required, created_at, updated_at
        FROM system_column_mappings
        WHERE system_id = $1
        ORDER BY target_field_key ASC
        "#,
    )
    .bind(system_id)
    .fetch_all(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("get_system_mappings", e))?;

    Ok(Json(mappings))
}

pub async fn save_system_mappings(
    State(pool): State<Option<Arc<PgPool>>>,
    Extension(auth_user): Extension<AuthenticatedUser>,
    Path(system_id): Path<Uuid>,
    Json(payload): Json<SaveSystemColumnMappingsRequest>,
) -> Result<Json<Vec<SystemColumnMapping>>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para modificar mapeos de columnas en Gobernanza.",
    )?;
    let pool = crate::db::require_pool(&pool)?;

    let sys_code: Option<String> = sqlx::query_scalar(
        "SELECT code FROM external_systems WHERE id = $1"
    )
    .bind(system_id)
    .fetch_optional(pool.as_ref())
    .await
    .map_err(|e| crate::errors::db_err("save_system_mappings lookup", e))?;

    let sys_code = sys_code.ok_or_else(|| {
        (StatusCode::NOT_FOUND, "Sistema externo no encontrado".to_string())
    })?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| crate::errors::db_err("save_system_mappings begin tx", e))?;

    // Borrar mapeos actuales del sistema
    sqlx::query("DELETE FROM system_column_mappings WHERE system_id = $1")
        .bind(system_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("save_system_mappings clear previous", e))?;

    let mut inserted = Vec::new();
    let mut mapped_cols: Vec<String> = Vec::new();
    for item in payload.mappings {
        let clean_col = item.source_column_name.trim().to_string();
        let clean_key = item.target_field_key.trim().to_string();
        if clean_col.is_empty() || clean_key.is_empty() {
            continue;
        }

        let m = sqlx::query_as::<_, SystemColumnMapping>(
            r#"
            INSERT INTO system_column_mappings (system_id, source_column_name, target_field_key, is_required)
            VALUES ($1, $2, $3, $4)
            RETURNING id, system_id, source_column_name, target_field_key, is_required, created_at, updated_at
            "#,
        )
        .bind(system_id)
        .bind(&clean_col)
        .bind(&clean_key)
        .bind(item.is_required.unwrap_or(false))
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| crate::errors::db_err("save_system_mappings insert item", e))?;

        mapped_cols.push(clean_col);
        inserted.push(m);
    }

    // Persistir encabezados detectados en external_systems
    let mut final_headers = payload.detected_headers.unwrap_or_default();
    for c in mapped_cols {
        if !final_headers.contains(&c) {
            final_headers.push(c);
        }
    }
    if !final_headers.is_empty() {
        let headers_val = serde_json::to_value(&final_headers).unwrap_or(serde_json::json!([]));
        sqlx::query("UPDATE external_systems SET detected_headers = $1, updated_at = CURRENT_TIMESTAMP WHERE id = $2")
            .bind(headers_val)
            .bind(system_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| crate::errors::db_err("save_system_mappings update headers", e))?;
    }

    let details = format!(
        "Se guardaron {} mapeo(s) de columnas para el sistema externo '{}'.",
        inserted.len(),
        sys_code
    );
    crate::audit::log_actor_event_tx(
        &mut tx,
        &auth_user,
        crate::audit::ActivityEvent {
            module: "GOBERNANZA",
            action_type: "SISTEMA_MAPEO_COLUMNAS",
            title: "Mapeo de columnas de sistema actualizado",
            details: Some(&details),
            source_system: Some(&sys_code),
            target_label: Some(&sys_code),
            after_data: Some(serde_json::json!({
                "system_id": system_id,
                "system_code": &sys_code,
                "mapped_count": inserted.len(),
            })),
            ..Default::default()
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| crate::errors::db_err("save_system_mappings commit", e))?;

    Ok(Json(inserted))
}

pub async fn get_target_fields(
    Extension(auth_user): Extension<AuthenticatedUser>,
) -> Result<Json<Vec<TargetFieldDefinition>>, (StatusCode, String)> {
    require_any_perm(
        &auth_user,
        &["can_view_governance", "can_manage_governance"],
        "No tienes permiso para consultar los campos destino de sistemas externos.",
    )?;
    Ok(Json(get_standard_target_fields()))
}

fn normalize_col(s: &str) -> String {
    s.trim()
        .to_lowercase()
        .replace('á', "a")
        .replace('é', "e")
        .replace('í', "i")
        .replace('ó', "o")
        .replace('ú', "u")
        .replace('ñ', "n")
        .replace(['_', '-', '.', ':', '/'], " ")
}

pub async fn detect_excel_headers(
    Extension(auth_user): Extension<AuthenticatedUser>,
    mut multipart: Multipart,
) -> Result<Json<DetectHeadersResponse>, (StatusCode, String)> {
    require_governance_admin(
        &auth_user,
        "No tienes permiso para detectar encabezados en Gobernanza.",
    )?;
    let mut file_bytes: Option<Vec<u8>> = None;
    let mut file_name = "archivo.xlsx".to_string();

    while let Ok(Some(field)) = multipart.next_field().await {
        if field.name() == Some("file") {
            if let Some(name) = field.file_name() {
                file_name = name.to_string();
            }
            let data = field
                .bytes()
                .await
                .map_err(|e| crate::errors::bad_request_err("detect_excel_headers read multipart", "Error al leer el archivo adjunto.", e))?;
            file_bytes = Some(data.to_vec());
            break;
        }
    }

    let bytes = file_bytes.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            "No se recibió ningún archivo en la petición".to_string(),
        )
    })?;

    crate::services::jireh_parser::validate_excel_upload(Some(&file_name), &bytes)
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?;

    let permit = crate::services::jireh_parser::acquire_excel_parse_permit().await?;
    let resp = tokio::task::spawn_blocking(move || -> Result<DetectHeadersResponse, (StatusCode, String)> {
        let _permit = permit;
        let cursor = Cursor::new(bytes);
        let mut workbook = open_workbook_auto_from_rs(cursor)
            .map_err(|e| crate::errors::bad_request_err("detect_excel_headers open workbook", "No se pudo abrir el archivo de hoja de cálculo.", e))?;

        let sheet_names = workbook.sheet_names();
        if sheet_names.is_empty() {
            return Err((StatusCode::BAD_REQUEST, "El archivo no contiene hojas de cálculo".to_string()));
        }

        let first_sheet = sheet_names[0].clone();
        let range = workbook
            .worksheet_range(&first_sheet)
            .map_err(|e| crate::errors::bad_request_err("detect_excel_headers worksheet_range", "No se pudo leer la hoja del archivo.", e))?;
        crate::services::jireh_parser::validate_excel_worksheet_dimensions(sheet_names.len(), &range)
            .map_err(|e| (StatusCode::BAD_REQUEST, e))?;

        let mut detected_headers = Vec::new();
        let mut header_row_idx = 0;

        // Buscar la fila de encabezados examinando hasta las primeras 15 filas
        for (idx, row) in range.rows().enumerate().take(15) {
            let non_empty_cells: Vec<String> = row
                .iter()
                .map(|c| match c {
                    Data::String(s) => s.trim().to_string(),
                    Data::Float(f) => format!("{:.0}", f),
                    Data::Int(i) => format!("{}", i),
                    _ => String::new(),
                })
                .filter(|s| !s.is_empty())
                .collect();

            // Si encontramos una fila con al menos 3 textos que no sean puras fechas/números, es la cabecera
            if non_empty_cells.len() >= 3 {
                header_row_idx = idx;
                for cell in row.iter() {
                    let cell_str = match cell {
                        Data::String(s) => s.trim().to_string(),
                        Data::Float(f) => format!("{:.0}", f),
                        Data::Int(i) => format!("{}", i),
                        _ => String::new(),
                    };
                    if !cell_str.is_empty() {
                        detected_headers.push(cell_str);
                    }
                }
                break;
            }
        }

        if detected_headers.is_empty() {
            return Err((
                StatusCode::BAD_REQUEST,
                "No se pudieron detectar encabezados válidos en el archivo proporcionado.".to_string(),
            ));
        }

        // Calcular sugerencias automáticas de mapeo
        let target_fields = get_standard_target_fields();
        let mut suggested = Vec::new();

        for target in target_fields {
            let mut best_match: Option<(String, f32)> = None;

            for header in &detected_headers {
                let h_norm = normalize_col(header);
                let score = match target.key.as_str() {
                    "customer_code" => {
                        if h_norm == "codigo" || h_norm == "cod" || h_norm == "abonado" || h_norm == "contrato" || h_norm == "codigo cliente" || h_norm == "cod cliente" {
                            1.0
                        } else if h_norm.contains("codigo") || h_norm.contains("abonado") || h_norm.contains("cuenta") {
                            0.85
                        } else {
                            0.0
                        }
                    }
                    "customer_name" => {
                        if h_norm == "cliente" || h_norm == "nombre" || h_norm == "nombre cliente" || h_norm == "nom cliente" || h_norm == "titular" {
                            1.0
                        } else if h_norm.contains("cliente") || h_norm.contains("titular") || h_norm.contains("suscriptor") {
                            0.85
                        } else {
                            0.0
                        }
                    }
                    "sequential" => {
                        if h_norm == "secuencial" || h_norm == "secuencia" || h_norm == "folio" || h_norm == "ticket" || h_norm == "num ot" || h_norm == "numero ot" {
                            1.0
                        } else if h_norm.contains("sec") || h_norm.contains("folio") || h_norm.contains("ticket") {
                            0.8
                        } else {
                            0.0
                        }
                    }
                    "order_type" => {
                        if h_norm == "tipo de orden" || h_norm == "tipo orden" || h_norm == "tipo servicio" || h_norm == "trabajo" || h_norm == "tipo" {
                            1.0
                        } else if h_norm.contains("tipo") || h_norm.contains("labor") || h_norm.contains("servicio") {
                            0.8
                        } else {
                            0.0
                        }
                    }
                    "order_reason" => {
                        if h_norm == "motivo" || h_norm == "motivo orden" || h_norm == "asunto" || h_norm == "concepto" || h_norm == "falla" {
                            1.0
                        } else if h_norm.contains("motivo") || h_norm.contains("asunto") || h_norm.contains("problema") {
                            0.8
                        } else {
                            0.0
                        }
                    }
                    "estado" => {
                        if h_norm == "estado" || h_norm == "status" || h_norm == "estatus" || h_norm == "situacion" {
                            1.0
                        } else if h_norm.contains("estado") || h_norm.contains("status") {
                            0.85
                        } else {
                            0.0
                        }
                    }
                    "sucursal" => {
                        if h_norm == "sucursal" || h_norm == "agencia" || h_norm == "base" || h_norm == "ciudad" || h_norm == "sede" {
                            1.0
                        } else if h_norm.contains("sucursal") || h_norm.contains("base") || h_norm.contains("agencia") {
                            0.85
                        } else {
                            0.0
                        }
                    }
                    "colonia" => {
                        if h_norm == "barrio" || h_norm == "colonia" || h_norm == "colonia barrio" || h_norm == "comunidad" || h_norm == "vecindario" {
                            1.0
                        } else if h_norm.contains("barrio") || h_norm.contains("colonia") {
                            0.85
                        } else {
                            0.0
                        }
                    }
                    "sector" => {
                        if h_norm == "sector" || h_norm == "zona" || h_norm == "distrito" || h_norm == "cuadrante" {
                            1.0
                        } else if h_norm.contains("sector") || h_norm.contains("zona") {
                            0.8
                        } else {
                            0.0
                        }
                    }
                    "direccion" => {
                        if h_norm == "direccion" || h_norm == "domicilio" || h_norm == "direccion cliente" {
                            1.0
                        } else if h_norm.contains("direccion") || h_norm.contains("domicilio") {
                            0.85
                        } else {
                            0.0
                        }
                    }
                    "fecha_registro" => {
                        if h_norm == "fecha de registro" || h_norm == "fecha registro" || h_norm == "fec registro" || h_norm == "fecha creacion" || h_norm == "creacion" || h_norm == "fec reg" {
                            1.0
                        } else if h_norm.contains("registro") || h_norm.contains("crea") || h_norm.contains("apertura") {
                            0.8
                        } else {
                            0.0
                        }
                    }
                    "fecha_fin" => {
                        if h_norm == "fecha fin" || h_norm == "fecha final" || h_norm == "fecha cierre" || h_norm == "fec fin" || h_norm == "culminacion" || h_norm == "fecha liquidacion" {
                            1.0
                        } else if h_norm.contains("fin") || h_norm.contains("cierre") || h_norm.contains("culmina") || h_norm.contains("liquid") {
                            0.85
                        } else {
                            0.0
                        }
                    }
                    "fecha_visita" => {
                        if h_norm == "fecha de visita" || h_norm == "fecha visita" || h_norm == "cita" || h_norm == "fecha cita" {
                            1.0
                        } else if h_norm.contains("visita") || h_norm.contains("cita") {
                            0.85
                        } else {
                            0.0
                        }
                    }
                    "tecnico" => {
                        if h_norm == "tecnico" || h_norm == "cuadrilla" || h_norm == "responsable" || h_norm == "operario" {
                            1.0
                        } else if h_norm.contains("tecnico") || h_norm.contains("cuadrilla") {
                            0.85
                        } else {
                            0.0
                        }
                    }
                    "phone_primary" => {
                        if h_norm == "telefono" || h_norm == "celular" || h_norm == "movil" || h_norm == "tel" || h_norm == "telefono 1" {
                            1.0
                        } else if h_norm.contains("telefono") || h_norm.contains("celular") || h_norm.contains("movil") {
                            0.8
                        } else {
                            0.0
                        }
                    }
                    "phone_secondary" => {
                        if h_norm == "telefono2" || h_norm == "telefono 2" || h_norm == "celular2" || h_norm == "tel2" {
                            1.0
                        } else {
                            0.0
                        }
                    }
                    "identification" => {
                        if h_norm == "identificacion" || h_norm == "dni" || h_norm == "cedula" || h_norm == "rtn" || h_norm == "identidad" {
                            1.0
                        } else if h_norm.contains("ident") || h_norm.contains("dni") || h_norm.contains("rtn") {
                            0.85
                        } else {
                            0.0
                        }
                    }
                    "plan_name" => {
                        if h_norm == "plan" || h_norm == "plan contratado" || h_norm == "paquete" || h_norm == "velocidad" || h_norm == "producto" {
                            1.0
                        } else if h_norm.contains("plan") || h_norm.contains("paquete") {
                            0.85
                        } else {
                            0.0
                        }
                    }
                    "equipment_details" => {
                        if h_norm == "equipos" || h_norm == "equipo" || h_norm == "onu" || h_norm == "mac" || h_norm == "serial" || h_norm == "serie" {
                            1.0
                        } else if h_norm.contains("equipo") || h_norm.contains("onu") || h_norm.contains("mac") || h_norm.contains("serie") {
                            0.85
                        } else {
                            0.0
                        }
                    }
                    "nap" => {
                        if h_norm == "nap" || h_norm == "caja nap" || h_norm == "caja" || h_norm == "splitter" {
                            1.0
                        } else if h_norm.contains("nap") {
                            0.85
                        } else {
                            0.0
                        }
                    }
                    "poste" => {
                        if h_norm == "poste" || h_norm == "soporte" || h_norm == "poste enee" {
                            1.0
                        } else if h_norm.contains("poste") {
                            0.85
                        } else {
                            0.0
                        }
                    }
                    "origin_notes" => {
                        if h_norm == "observaciones" || h_norm == "notas" || h_norm == "comentarios" || h_norm == "detalle" || h_norm == "bitacora" {
                            1.0
                        } else if h_norm.contains("observa") || h_norm.contains("nota") || h_norm.contains("comentario") {
                            0.85
                        } else {
                            0.0
                        }
                    }
                    _ => 0.0,
                };

                if score > 0.0 {
                    if let Some((_, current_score)) = &best_match {
                        if score > *current_score {
                            best_match = Some((header.clone(), score));
                        }
                    } else {
                        best_match = Some((header.clone(), score));
                    }
                }
            }

            if let Some((matched_col, conf)) = best_match {
                suggested.push(SuggestedMapping {
                    target_field_key: target.key,
                    matched_source_column: matched_col,
                    confidence: conf,
                });
            }
        }

        Ok(DetectHeadersResponse {
            file_name,
            detected_header_row: header_row_idx,
            total_columns: detected_headers.len(),
            headers: detected_headers,
            suggested_mappings: suggested,
        })
    })
    .await
    .map_err(|e| crate::errors::internal_err("detect_excel_headers_spawn", e))??;

    Ok(Json(resp))
}
