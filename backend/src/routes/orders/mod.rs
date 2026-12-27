mod dispatch;
mod exclusions;
mod field_visibility;
mod imports;
mod logs;
mod queries;
mod scope;

pub use dispatch::{
    batch_schedule_orders, batch_unassign_orders, batch_update_priority, update_order_mct_status,
    update_order_priority, update_order_warranty_audit,
};
pub use exclusions::{
    acknowledge_outside_ense_decisions, approve_outside_ense_request, batch_delete_orders,
    batch_exclude_from_ense, batch_review_outside_ense_requests, cancel_outside_ense_request,
    create_outside_ense_requests, delete_all_excluded_orders, delete_order,
    list_outside_ense_requests, reject_outside_ense_request, request_exclude_preview_orders,
};
pub use field_visibility::{export_field_visibility_excel, get_field_visibility};
pub use imports::{
    batch_exclude_preview_orders, commit_import_orders, get_last_sweep, get_sweeps_by_system,
    import_orders, preview_import_orders,
};
pub use logs::{add_order_log, get_order_logs_summary, list_order_logs};
pub use queries::{
    get_mct_alerts, get_order_by_id, get_order_categories_summary, list_orders,
    lookup_order_versions,
};

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Extension, Json, extract::State};
    use std::collections::HashMap;
    use uuid::Uuid;
    use crate::auth::AuthenticatedUser;
    use crate::models::BatchExcludePreviewOrdersRequest;
    use crate::auth::normalized_permissions;
    use crate::services::jireh_parser::ParsedJirehOrder;

    #[tokio::test]
    async fn coexists_same_customer_and_sequential_across_systems_after_0049() {
        let Some(pool) = crate::db::try_connect_test_pool().await else {
            return;
        };

        // Aplicar migraciones pendientes (incluye 0049 en entorno dev)
        crate::db::run_migrations(pool.as_ref())
            .await
            .expect("migrations must succeed");

        let real_user_id = sqlx::query_scalar::<_, Uuid>("SELECT id FROM users ORDER BY created_at ASC LIMIT 1")
            .fetch_optional(pool.as_ref())
            .await
            .ok()
            .flatten();
        let Some(actor_uid) = real_user_id else {
            return;
        };

        let code = "AUDTEST999";
        let seq = "888777";
        let _ = sqlx::query("DELETE FROM work_orders WHERE customer_code = $1 AND sequential = $2")
            .bind(code)
            .bind(seq)
            .execute(pool.as_ref())
            .await;

        let id_a = sqlx::query_scalar::<_, Uuid>(
            r#"
            INSERT INTO work_orders (customer_code, sequential, customer_name, order_type, source_system)
            VALUES ($1, $2, 'CLIENTE PRUEBA A', 'INSTALACION', 'SYSTESTA')
            RETURNING id
            "#,
        )
        .bind(code)
        .bind(seq)
        .fetch_one(pool.as_ref())
        .await
        .expect("insert SYSTESTA order");

        let caller = AuthenticatedUser {
            session_id: Uuid::new_v4(),
            user_id: actor_uid,
            username: "AUDITTEST".to_string(),
            full_name: "Audit Test".to_string(),
            role_id: Uuid::new_v4(),
            role_code: "GERENCIA_ENSE".to_string(),
            role_name: "Gerente".to_string(),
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
            permissions: normalized_permissions(100, &serde_json::json!({})),
            resolved_flags: None,
        };

        let res = batch_exclude_preview_orders(
            State(Some(pool.clone())),
            Extension(caller),
            Json(BatchExcludePreviewOrdersRequest {
                orders: vec![ParsedJirehOrder {
                    customer_code: code.to_string(),
                    sequential: Some(seq.to_string()),
                    customer_name: "CLIENTE PRUEBA B".to_string(),
                    sucursal: "SPS".to_string(),
                    sector: None,
                    barrio: None,
                    direccion: None,
                    order_type: "INSTALACION".to_string(),
                    plan_name: None,
                    fecha_registro: None,
                    fecha_visita: None,
                    fecha_fin: None,
                    estado: None,
                    tecnico: None,
                    identification: None,
                    phone_primary: None,
                    phone_secondary: None,
                    equipment_details: None,
                    nap: None,
                    poste: None,
                    order_reason: None,
                    origin_notes: None,
                    source_system: Some("SYSTESTB".to_string()),
                }],
                reason: "Prueba aislamiento multisistema".to_string(),
                expected_versions: Some(HashMap::new()),
            }),
        )
        .await;

        let count_rows = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM work_orders WHERE customer_code = $1 AND sequential = $2",
        )
        .bind(code)
        .bind(seq)
        .fetch_one(pool.as_ref())
        .await
        .unwrap_or(0);

        let a_excluded = sqlx::query_scalar::<_, bool>(
            "SELECT is_excluded_from_ense FROM work_orders WHERE id = $1",
        )
        .bind(id_a)
        .fetch_optional(pool.as_ref())
        .await
        .ok()
        .flatten()
        .unwrap_or(true);

        let _ = sqlx::query("DELETE FROM work_orders WHERE customer_code = $1 AND sequential = $2")
            .bind(code)
            .bind(seq)
            .execute(pool.as_ref())
            .await;

        assert!(res.is_ok(), "Exclusión en SYSTESTB falló: {:?}", res.err());
        assert_eq!(count_rows, 2, "Deben coexistir órdenes homónimas de SYSTESTA y SYSTESTB");
        assert!(!a_excluded, "SYSTESTA no debe ser sobrescrita al excluir SYSTESTB");
    }
}
