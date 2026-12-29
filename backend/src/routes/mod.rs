mod auth;
mod backup;
mod bases;
mod branding;
mod checklists;
mod companies;
mod dashboard;
mod filters;
mod health;
mod logs;
mod order_types;
mod orders;
mod roles;
mod sectors;
mod settings;
mod statuses;
mod systems;
mod technicians;
mod users;

use axum::{
    extract::DefaultBodyLimit,
    middleware,
    routing::{delete, get, post, put},
    Extension, Router,
};
use sqlx::PgPool;
use std::sync::Arc;

use crate::auth::LoginRateLimiter;
use crate::config::Config;

pub const GLOBAL_JSON_BODY_LIMIT: usize = 4 * 1024 * 1024; // 4 MiB por defecto
pub const BULK_COMMIT_BODY_LIMIT: usize = 32 * 1024 * 1024; // 32 MiB lotes JSON importación
pub const MULTIPART_UPLOAD_BODY_LIMIT: usize = 150 * 1024 * 1024; // 150 MiB carga Excel/KML
pub const BRAND_LOGO_UPLOAD_BODY_LIMIT: usize = 6 * 1024 * 1024; // 6 MiB carga logo + variantes PWA
pub const CHECKLIST_INSPECTION_UPLOAD_BODY_LIMIT: usize = 40 * 1024 * 1024; // 40 MiB inspección + hasta 30 fotos WebP/JPEG
pub const BACKUP_STATE_UPLOAD_BODY_LIMIT: usize = 100 * 1024 * 1024; // 100 MiB respaldo portátil ZIP

pub fn create_router_with_config(pool: Option<Arc<PgPool>>, config: Config) -> Router {
    let rate_limiter = Arc::new(LoginRateLimiter::new());
    let geocode_service = Arc::new(crate::services::geocode::GeocodeService::new());
    let public_routes = Router::new()
        .route("/api/health", get(health::health_handler))
        .route("/api/health/live", get(health::health_live_handler))
        .route("/api/health/ready", get(health::health_ready_handler))
        .route("/api/branding/active", get(branding::get_active_branding))
        .route("/api/branding/manifest.webmanifest", get(branding::get_branding_manifest))
        .route("/manifest.webmanifest", get(branding::get_branding_manifest))
        .route("/api/branding/icon/{variant}", get(branding::get_branding_icon))
        .route("/api/auth/bootstrap-status", get(auth::bootstrap_status))
        .route("/api/auth/bootstrap", post(auth::bootstrap_gerente))
        .route("/api/auth/login", post(auth::login));

    let protected_routes = Router::new()
        .route("/api/auth/me", get(auth::me))
        .route("/api/auth/logout", post(auth::logout))
        .route("/api/auth/activity", post(auth::touch_session_activity))
        .route("/api/auth/change-password", put(auth::change_password))
        .route("/api/auth/preferences", put(auth::update_preferences))
        .route("/api/roles", get(roles::list_roles).post(roles::create_role))
        .route("/api/roles/{id}", put(roles::update_role).delete(roles::delete_role))
        .route("/api/users", get(users::list_users).post(users::create_user))
        .route("/api/users/{id}", put(users::update_user).delete(users::delete_user))
        .route("/api/bases", get(bases::list_bases).post(bases::create_base))
        .route("/api/bases/{id}", delete(bases::delete_base).put(bases::update_base))
        .route("/api/bases/jireh-mappings", get(bases::list_jireh_base_mappings).post(bases::save_jireh_base_mapping))
        .route("/api/bases/jireh-mappings/{id}", delete(bases::delete_jireh_base_mapping))
        .route("/api/bases/jireh-mappings/{id}/unlink", post(bases::unlink_jireh_base_mapping))
        .route("/api/statuses", get(statuses::list_statuses).post(statuses::create_status))
        .route("/api/statuses/{id}", delete(statuses::delete_status).put(statuses::update_status))
        .route("/api/jantrar-statuses", get(statuses::list_jantrar_statuses).post(statuses::create_jantrar_status))
        .route("/api/jantrar-statuses/{id}", put(statuses::update_jantrar_status).delete(statuses::delete_jantrar_status))
        .route("/api/status-mappings", get(statuses::list_status_mappings).post(statuses::save_status_mapping))
        .route("/api/status-mappings/{id}", delete(statuses::delete_status_mapping))
        .route("/api/status-mappings/purge-unused", post(statuses::purge_unused_status_mappings))
        .route("/api/companies", get(companies::list_companies).post(companies::create_company))
        .route("/api/companies/{id}", delete(companies::delete_company))
        .route("/api/companies/{id}/rules", put(companies::update_company_rules))
        .route("/api/order-types", get(order_types::list_order_types))
        .route("/api/order-types/enable-by-name", post(order_types::enable_order_type_by_name))
        .route("/api/order-types/batch-delete", post(order_types::batch_delete_order_types))
        .route("/api/order-types/purge-unused", post(order_types::purge_unused_order_types))
        .route("/api/order-types/subcategories", get(order_types::list_subcategories).post(order_types::create_subcategory))
        .route("/api/order-types/subcategories/{id}", put(order_types::update_subcategory).delete(order_types::delete_subcategory))
        .route("/api/order-types/{id}", put(order_types::update_order_type).delete(order_types::delete_order_type))
        .route("/api/order-types/{id}/category", put(order_types::update_order_type_category))
        .route("/api/order-types/{id}/unified-type", put(order_types::update_order_type_unified_type))
        .route("/api/technicians/jireh-mappings", get(technicians::list_jireh_technician_mappings).post(technicians::save_jireh_technician_mapping))
        .route("/api/technicians/jireh-mappings/{id}", delete(technicians::delete_jireh_technician_mapping))
        .route("/api/technicians/realtime-tracking", get(technicians::get_technicians_realtime_tracking))
        .route("/api/technicians/daily-availability", get(technicians::get_technicians_daily_availability))
        .route("/api/technicians/export-excel", get(technicians::export_technicians_excel))
        .route("/api/technicians", get(technicians::list_technicians).post(technicians::create_technician))
        .route("/api/technicians/{id}", delete(technicians::delete_technician).put(technicians::update_technician))
        .route("/api/technicians/{id}/status", post(technicians::set_technician_active_status))
        .route("/api/technicians/{id}/unlink-base", post(technicians::unlink_technician_base))
        .route("/api/technicians/{id}/daily-role", put(technicians::set_technician_daily_role))
        .route("/api/technicians/{id}/orders", get(technicians::get_technician_orders))
        .route("/api/technicians/{id}/dependencies", get(technicians::get_technician_dependencies))
        .route("/api/technicians/{id}/sync-jireh-links", post(technicians::sync_technician_jireh_links))
        .route("/api/technicians/{id}/governance-delete", post(technicians::governance_delete_technician))
        .route("/api/sectors", get(sectors::list_sectors).post(sectors::create_sector))
        .route(
            "/api/sectors/import-kml",
            post(sectors::import_kml_sectors).layer(DefaultBodyLimit::max(MULTIPART_UPLOAD_BODY_LIMIT)),
        )
        .route("/api/sectors/docs-kml-files", get(sectors::list_docs_kml_files))
        .route(
            "/api/sectors/import-docs-kml",
            post(sectors::import_docs_kml).layer(DefaultBodyLimit::max(MULTIPART_UPLOAD_BODY_LIMIT)),
        )
        .route("/api/sectors/{id}", delete(sectors::delete_sector).put(sectors::update_sector))
        .route("/api/sectors/{id}/geometry", put(sectors::update_sector_geometry))
        .route("/api/sectors/jireh-mappings", get(sectors::list_jireh_colonia_mappings).post(sectors::save_jireh_colonia_mapping))
        .route("/api/sectors/jireh-mappings/batch", post(sectors::batch_save_jireh_colonia_mappings))
        .route("/api/sectors/jireh-mappings/{id}", delete(sectors::delete_jireh_colonia_mapping))
        .route("/api/map/overview", get(sectors::get_map_overview))
        .route("/api/map/locate-point", get(sectors::locate_map_point))
        .route("/api/map/geocode", post(sectors::geocode_colonia))
        .route("/api/map/colonias/pin", post(sectors::save_colonia_pin))
        .route("/api/map/colonias/pin/{colonia_name}", delete(sectors::delete_colonia_pin))
        .route("/api/map/recalculate-sectors", post(sectors::recalculate_map_sectors))
        .route("/api/orders", get(orders::list_orders))
        .route("/api/orders/versions", post(orders::lookup_order_versions))
        .route("/api/orders/batch-schedule", post(orders::batch_schedule_orders))
        .route("/api/orders/batch-unassign", post(orders::batch_unassign_orders))
        .route("/api/orders/batch-exclude-ense", post(orders::batch_exclude_from_ense))
        .route("/api/orders/batch-delete", post(orders::batch_delete_orders))
        .route("/api/orders/delete-all-excluded", post(orders::delete_all_excluded_orders))
        .route("/api/orders/{id}", get(orders::get_order_by_id).delete(orders::delete_order))
        .route(
            "/api/orders/import",
            post(orders::import_orders).layer(DefaultBodyLimit::max(MULTIPART_UPLOAD_BODY_LIMIT)),
        )
        .route(
            "/api/orders/preview-import",
            post(orders::preview_import_orders).layer(DefaultBodyLimit::max(MULTIPART_UPLOAD_BODY_LIMIT)),
        )
        .route(
            "/api/orders/commit-import",
            post(orders::commit_import_orders).layer(DefaultBodyLimit::max(BULK_COMMIT_BODY_LIMIT)),
        )
        .route("/api/orders/last-sweep", get(orders::get_last_sweep))
        .route("/api/orders/sweeps-by-system", get(orders::get_sweeps_by_system))
        .route("/api/orders/categories-summary", get(orders::get_order_categories_summary))
        .route("/api/orders/mct-alerts", get(orders::get_mct_alerts))
        .route("/api/orders/field-visibility", get(orders::get_field_visibility))
        .route(
            "/api/orders/field-visibility/export-excel",
            get(orders::export_field_visibility_excel),
        )
        .route("/api/orders/batch-priority", post(orders::batch_update_priority))
        .route(
            "/api/orders/exclude-preview",
            post(orders::batch_exclude_preview_orders).layer(DefaultBodyLimit::max(BULK_COMMIT_BODY_LIMIT)),
        )
        .route(
            "/api/orders/request-exclude-preview",
            post(orders::request_exclude_preview_orders).layer(DefaultBodyLimit::max(BULK_COMMIT_BODY_LIMIT)),
        )
        .route(
            "/api/orders/outside-ense-requests",
            get(orders::list_outside_ense_requests).post(orders::create_outside_ense_requests),
        )
        .route(
            "/api/orders/outside-ense-requests/batch-review",
            post(orders::batch_review_outside_ense_requests),
        )
        .route(
            "/api/orders/outside-ense-requests/acknowledge",
            post(orders::acknowledge_outside_ense_decisions),
        )
        .route(
            "/api/orders/outside-ense-requests/{id}/approve",
            post(orders::approve_outside_ense_request),
        )
        .route(
            "/api/orders/outside-ense-requests/{id}/reject",
            post(orders::reject_outside_ense_request),
        )
        .route(
            "/api/orders/outside-ense-requests/{id}/cancel",
            post(orders::cancel_outside_ense_request),
        )
        .route("/api/orders/{id}/mct-status", put(orders::update_order_mct_status))
        .route("/api/orders/{id}/priority", put(orders::update_order_priority))
        .route("/api/orders/{id}/warranty-audit", put(orders::update_order_warranty_audit))
        .route("/api/orders/{id}/summary", get(orders::get_order_logs_summary))
        .route("/api/orders/{id}/logs", get(orders::list_order_logs).post(orders::add_order_log))
        .route("/api/logs", get(logs::list_system_logs))
        .route("/api/dashboard/kpis", get(dashboard::get_dashboard_kpis))
        .route("/api/dashboard/general-stats", get(dashboard::get_dashboard_general_stats))
        .route("/api/dashboard/categories-stats", get(dashboard::get_dashboard_categories_stats))
        .route("/api/dashboard/zones-stats", get(dashboard::get_dashboard_zones_stats))
        .route("/api/dashboard/technicians-productivity", get(dashboard::get_dashboard_technicians_productivity))
        .route("/api/dashboard/technician-day-orders", get(dashboard::get_technician_day_orders))
        .route("/api/dashboard/technician-route-history/{id}", delete(dashboard::discard_technician_route_history))
        .route("/api/dashboard/technician-day-shortage", put(dashboard::justify_technician_day_shortage))
        .route("/api/dashboard/available-months", get(dashboard::get_available_months))
        .route("/api/dashboard/top-neighborhoods-repairs", get(dashboard::get_top_neighborhoods_repairs))
        .route("/api/dashboard/top-oldest-orders", get(dashboard::get_top_oldest_orders))
        .route("/api/dashboard/top-subcategory-types", get(dashboard::get_top_subcategory_types))
        .route("/api/dashboard/orders-drilldown", get(dashboard::get_orders_drilldown))
        .route("/api/dashboard/customer-recurrence", get(dashboard::get_dashboard_customer_recurrence))
        .route("/api/dashboard/export-excel", get(dashboard::export_dashboard_excel))
        .route(
            "/api/checklists/audit-types",
            get(checklists::list_audit_types).post(checklists::create_audit_type),
        )
        .route(
            "/api/checklists/audit-types/{id}",
            put(checklists::update_audit_type).delete(checklists::delete_audit_type),
        )
        .route(
            "/api/checklists/templates",
            get(checklists::list_templates).post(checklists::create_template),
        )
        .route(
            "/api/checklists/templates/{id}",
            put(checklists::update_template).delete(checklists::delete_template),
        )
        .route(
            "/api/checklists/templates/{id}/categories",
            post(checklists::create_category),
        )
        .route(
            "/api/checklists/categories/{id}",
            put(checklists::update_category).delete(checklists::delete_category),
        )
        .route(
            "/api/checklists/categories/{id}/items",
            post(checklists::create_item),
        )
        .route(
            "/api/checklists/items/{id}",
            put(checklists::update_item).delete(checklists::delete_item),
        )
        .route(
            "/api/checklists/inspections",
            get(checklists::list_inspections)
                .post(checklists::create_inspection)
                .layer(DefaultBodyLimit::max(CHECKLIST_INSPECTION_UPLOAD_BODY_LIMIT)),
        )
        .route(
            "/api/checklists/inspections/check-existing",
            get(checklists::check_existing_inspection),
        )
        .route(
            "/api/checklists/inspections/start",
            post(checklists::start_inspection),
        )
        .route(
            "/api/checklists/inspections/reopen-acknowledge",
            post(checklists::acknowledge_checklist_reopen_decisions),
        )
        .route(
            "/api/checklists/inspections/{id}",
            get(checklists::get_inspection_detail).delete(checklists::delete_inspection),
        )
        .route(
            "/api/checklists/inspections/{id}/save",
            post(checklists::save_inspection)
                .layer(DefaultBodyLimit::max(CHECKLIST_INSPECTION_UPLOAD_BODY_LIMIT)),
        )
        .route(
            "/api/checklists/inspections/{id}/request-reopen",
            post(checklists::request_reopen_inspection),
        )
        .route(
            "/api/checklists/inspections/{id}/review-reopen",
            post(checklists::review_reopen_inspection),
        )
        .route(
            "/api/checklists/inspections/{id}/export-excel",
            get(checklists::export_inspection_excel),
        )
        .route(
            "/api/checklists/attachments/{id}",
            get(checklists::get_attachment_image),
        )
        .route(
            "/api/checklists/export-excel",
            get(checklists::export_checklists_excel),
        )
        .route("/api/settings/sla", get(settings::get_sla_settings).put(settings::update_sla_settings))
        .route("/api/settings/dashboard", get(settings::get_dashboard_settings).put(settings::update_dashboard_settings))
        .route("/api/settings/operational-reset", post(settings::execute_operational_reset))
        .route("/api/settings/backup/export", post(backup::export_state_backup))
        .route(
            "/api/settings/backup/inspect",
            post(backup::inspect_state_backup)
                .layer(DefaultBodyLimit::max(BACKUP_STATE_UPLOAD_BODY_LIMIT)),
        )
        .route(
            "/api/settings/backup/restore",
            post(backup::restore_state_backup)
                .layer(DefaultBodyLimit::max(BACKUP_STATE_UPLOAD_BODY_LIMIT)),
        )
        .route("/api/settings/warranty-rules", get(settings::get_warranty_rules_config))
        .route("/api/settings/warranty-rules/policy", put(settings::update_warranty_policy))
        .route("/api/settings/warranty-rules/schemes", axum::routing::post(settings::create_warranty_scheme_rule))
        .route(
            "/api/settings/warranty-rules/schemes/{id}",
            put(settings::update_warranty_scheme_rule).delete(settings::delete_warranty_scheme_rule),
        )
        .route("/api/priorities", get(settings::list_priorities))
        .route("/api/priorities/{level}", put(settings::update_priority))
        .route(
            "/api/branding/logos",
            get(branding::list_brand_logos)
                .post(branding::upload_brand_logo)
                .layer(DefaultBodyLimit::max(BRAND_LOGO_UPLOAD_BODY_LIMIT)),
        )
        .route(
            "/api/branding/logos/deactivate",
            post(branding::deactivate_brand_logos),
        )
        .route("/api/branding/logos/{id}", delete(branding::delete_brand_logo))
        .route(
            "/api/branding/logos/{id}/activate",
            put(branding::activate_brand_logo),
        )
        .route(
            "/api/branding/logos/{id}/image",
            get(branding::get_brand_logo_preview_image),
        )
        .route("/api/systems", get(systems::get_systems).post(systems::create_system))
        .route("/api/systems/{id}", delete(systems::delete_system).put(systems::update_system))
        .route("/api/systems/{id}/mappings", get(systems::get_system_mappings).post(systems::save_system_mappings))
        .route("/api/systems/target-fields", get(systems::get_target_fields))
        .route(
            "/api/systems/detect-headers",
            post(systems::detect_excel_headers).layer(DefaultBodyLimit::max(MULTIPART_UPLOAD_BODY_LIMIT)),
        )
        .route_layer(middleware::from_fn_with_state(pool.clone(), crate::auth::require_auth));

    public_routes
        .merge(protected_routes)
        .layer(Extension(rate_limiter))
        .layer(Extension(geocode_service))
        .layer(Extension(config))
        .layer(DefaultBodyLimit::max(GLOBAL_JSON_BODY_LIMIT))
        .with_state(pool)
}
