-- Paso 2: Permisos granulares modulares por nivel de acceso y aislamiento de Sistemas Externos por usuario

ALTER TABLE users
    ADD COLUMN IF NOT EXISTS all_systems BOOLEAN NOT NULL DEFAULT TRUE;

CREATE TABLE IF NOT EXISTS user_systems (
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    system_id UUID NOT NULL REFERENCES external_systems(id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (user_id, system_id)
);

CREATE INDEX IF NOT EXISTS idx_user_systems_user_id ON user_systems(user_id);

-- Restaurar/asegurar los niveles operativos estándar de ENSE / MCT si no existen (sin pisar ediciones previas)
INSERT INTO roles (
    code,
    name,
    description,
    department,
    company_scope,
    hierarchy_rank,
    color_hex,
    can_view_security_module,
    can_manage_roles,
    can_manage_users,
    can_assign_bases,
    is_system,
    is_active,
    permissions
)
VALUES
(
    'SUPERVISOR_MCT',
    'Supervisor de Mesa de Control de Trabajo',
    'Supervisión operativa de Oficiales MCT: Dashboard estadístico, Mapa editable, Monitoreo de Técnicos y traslado Fuera de ENSE dentro de sus bases y sistemas asignados.',
    'Mesa de Control de Trabajo (MCT)',
    'Cablenet / ENSE',
    50,
    '#F59E0B',
    FALSE,
    FALSE,
    FALSE,
    FALSE,
    FALSE,
    TRUE,
    '{
        "can_view_dashboard": true,
        "can_view_import": true,
        "can_view_technicians_monitor": true,
        "can_view_coverage_map": true,
        "can_edit_coverage_map": true,
        "can_move_out_of_ense": true,
        "can_view_catalogs_masters": false,
        "can_view_governance": false
    }'::jsonb
),
(
    'OFICIAL_MCT',
    'Oficial de Mesa de Control de Trabajo',
    'Operación diaria en Centro de Control MCT: seguimiento, programación, ingestión y consulta de Mapa de Cobertura en modo solo lectura.',
    'Mesa de Control de Trabajo (MCT)',
    'Cablenet / ENSE',
    30,
    '#10B981',
    FALSE,
    FALSE,
    FALSE,
    FALSE,
    FALSE,
    TRUE,
    '{
        "can_view_dashboard": false,
        "can_view_import": true,
        "can_view_technicians_monitor": true,
        "can_view_coverage_map": true,
        "can_edit_coverage_map": false,
        "can_move_out_of_ense": false,
        "can_view_catalogs_masters": false,
        "can_view_governance": false
    }'::jsonb
)
ON CONFLICT (code) DO NOTHING;

-- Poblar matriz modular por defecto según rango jerárquico sin sobreescribir llaves ya definidas
UPDATE roles
SET permissions = CASE
    WHEN hierarchy_rank >= 80 THEN '{
        "can_view_dashboard": true,
        "can_view_import": true,
        "can_view_technicians_monitor": true,
        "can_view_coverage_map": true,
        "can_edit_coverage_map": true,
        "can_move_out_of_ense": true,
        "can_view_catalogs_masters": true,
        "can_view_governance": true
    }'::jsonb
    WHEN hierarchy_rank >= 50 THEN '{
        "can_view_dashboard": true,
        "can_view_import": true,
        "can_view_technicians_monitor": true,
        "can_view_coverage_map": true,
        "can_edit_coverage_map": true,
        "can_move_out_of_ense": true,
        "can_view_catalogs_masters": false,
        "can_view_governance": false
    }'::jsonb
    ELSE '{
        "can_view_dashboard": false,
        "can_view_import": true,
        "can_view_technicians_monitor": true,
        "can_view_coverage_map": true,
        "can_edit_coverage_map": false,
        "can_move_out_of_ense": false,
        "can_view_catalogs_masters": false,
        "can_view_governance": false
    }'::jsonb
END || COALESCE(permissions, '{}'::jsonb);
