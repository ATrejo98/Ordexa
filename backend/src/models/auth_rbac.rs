use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// === PASO 1: RBAC MODULAR, NIVELES DE ACCESO, USUARIOS Y AUTENTICACION ===

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct BaseSummary {
    pub id: Uuid,
    pub code: String,
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct SystemSummary {
    pub id: Uuid,
    pub code: String,
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow, Clone)]
pub struct AccessLevel {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    pub department: String,
    pub company_scope: String,
    pub hierarchy_rank: i32,
    pub color_hex: String,
    pub can_view_security_module: bool,
    pub can_manage_roles: bool,
    pub can_manage_users: bool,
    pub can_assign_bases: bool,
    pub is_system: bool,
    pub is_active: bool,
    pub permissions: serde_json::Value,
    #[sqlx(default)]
    pub users_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct CreateAccessLevelRequest {
    pub code: Option<String>,
    pub name: String,
    pub description: Option<String>,
    pub department: Option<String>,
    pub company_scope: Option<String>,
    pub hierarchy_rank: i32,
    pub color_hex: Option<String>,
    pub can_view_security_module: Option<bool>,
    pub can_manage_roles: Option<bool>,
    pub can_manage_users: Option<bool>,
    pub can_assign_bases: Option<bool>,
    pub is_active: Option<bool>,
    pub permissions: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateAccessLevelRequest {
    pub code: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub department: Option<String>,
    pub company_scope: Option<String>,
    pub hierarchy_rank: Option<i32>,
    pub color_hex: Option<String>,
    pub can_view_security_module: Option<bool>,
    pub can_manage_roles: Option<bool>,
    pub can_manage_users: Option<bool>,
    pub can_assign_bases: Option<bool>,
    pub is_active: Option<bool>,
    pub permissions: Option<serde_json::Value>,
}

#[derive(Debug, Serialize, Clone)]
pub struct UserAccountView {
    pub id: Uuid,
    pub username: String,
    pub full_name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub job_title: Option<String>,
    pub department: String,
    pub role_id: Uuid,
    pub role_code: String,
    pub role_name: String,
    pub role_color_hex: String,
    pub hierarchy_rank: i32,
    pub all_bases: bool,
    pub assigned_bases: Vec<BaseSummary>,
    pub all_systems: bool,
    pub assigned_systems: Vec<SystemSummary>,
    pub is_active: bool,
    pub must_change_password: bool,
    pub active_sessions_count: i64,
    pub last_login_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct CreateUserRequest {
    pub username: String,
    pub full_name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub job_title: Option<String>,
    pub department: Option<String>,
    pub password: String,
    pub role_id: Uuid,
    pub all_bases: bool,
    pub base_ids: Vec<Uuid>,
    pub all_systems: Option<bool>,
    pub system_ids: Option<Vec<Uuid>>,
    pub is_active: Option<bool>,
    pub must_change_password: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateUserRequest {
    pub username: Option<String>,
    pub full_name: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub job_title: Option<String>,
    pub department: Option<String>,
    pub new_password: Option<String>,
    pub role_id: Option<Uuid>,
    pub all_bases: Option<bool>,
    pub base_ids: Option<Vec<Uuid>>,
    pub all_systems: Option<bool>,
    pub system_ids: Option<Vec<Uuid>>,
    pub is_active: Option<bool>,
    pub must_change_password: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct BootstrapStatusResponse {
    pub needs_setup: bool,
    pub bootstrap_role_name: String,
}

#[derive(Debug, Deserialize)]
pub struct BootstrapGerenteRequest {
    pub username: String,
    pub full_name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub remember_session: bool,
}

#[derive(Debug, Deserialize)]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Debug, Deserialize)]
pub struct UpdateUserPreferencesRequest {
    pub theme_id: Option<String>,
    pub theme_mode: Option<String>,
    pub orders_tab_order: Option<Vec<String>>,
    pub dashboard_tab_order: Option<Vec<String>>,
}

#[derive(Debug, Serialize, Clone)]
pub struct AuthUserProfile {
    pub id: Uuid,
    pub username: String,
    pub full_name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub job_title: Option<String>,
    pub department: String,
    pub role_id: Uuid,
    pub role_code: String,
    pub role_name: String,
    pub role_color_hex: String,
    pub hierarchy_rank: i32,
    pub can_view_security_module: bool,
    pub can_manage_roles: bool,
    pub can_manage_users: bool,
    pub can_assign_bases: bool,
    pub all_bases: bool,
    pub allowed_bases: Vec<BaseSummary>,
    pub all_systems: bool,
    pub allowed_systems: Vec<SystemSummary>,
    pub must_change_password: bool,
    pub theme_id: String,
    pub theme_mode: String,
    pub orders_tab_order: Vec<String>,
    pub dashboard_tab_order: Vec<String>,
    pub permissions: serde_json::Value,
}

#[derive(Debug, Serialize)]
pub struct LoginResponse {
    pub expires_at: DateTime<Utc>,
    pub user: AuthUserProfile,
}

