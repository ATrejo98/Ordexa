-- Migración 0021: Sistemas de Origen Externos y Mapeo Dinámico de Columnas
-- Permite que JANTRAR sea multisistema (JIREH, ISP, etc.) con columnas dinámicas

CREATE TABLE IF NOT EXISTS external_systems (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code VARCHAR(50) UNIQUE NOT NULL,
    name VARCHAR(100) NOT NULL,
    description TEXT,
    is_default BOOLEAN NOT NULL DEFAULT false,
    is_active BOOLEAN NOT NULL DEFAULT true,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS system_column_mappings (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    system_id UUID NOT NULL REFERENCES external_systems(id) ON DELETE CASCADE,
    source_column_name VARCHAR(150) NOT NULL,
    target_field_key VARCHAR(100) NOT NULL,
    is_required BOOLEAN NOT NULL DEFAULT false,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT uq_system_target_field UNIQUE (system_id, target_field_key)
);

CREATE INDEX IF NOT EXISTS idx_scm_system_id ON system_column_mappings(system_id);

-- Agregar columna source_system a work_orders
ALTER TABLE work_orders ADD COLUMN IF NOT EXISTS source_system VARCHAR(50) NOT NULL DEFAULT 'JIREH';
CREATE INDEX IF NOT EXISTS idx_wo_source_system ON work_orders(source_system);

-- Insertar JIREH como sistema predeterminado si no existe
INSERT INTO external_systems (id, code, name, description, is_default, is_active)
VALUES (
    '00000000-0000-0000-0000-000000000001',
    'JIREH',
    'JIREH',
    'Sistema de gestión y reportes operativo predeterminado de JIREH',
    true,
    true
) ON CONFLICT (code) DO NOTHING;

-- Insertar mapeos estándar para JIREH
INSERT INTO system_column_mappings (system_id, source_column_name, target_field_key, is_required)
VALUES 
    ('00000000-0000-0000-0000-000000000001', 'Código', 'customer_code', true),
    ('00000000-0000-0000-0000-000000000001', 'Secuencial', 'sequential', false),
    ('00000000-0000-0000-0000-000000000001', 'Cliente', 'customer_name', true),
    ('00000000-0000-0000-0000-000000000001', 'Tipo de orden', 'order_type', true),
    ('00000000-0000-0000-0000-000000000001', 'Motivo', 'order_reason', false),
    ('00000000-0000-0000-0000-000000000001', 'Sucursal', 'sucursal', true),
    ('00000000-0000-0000-0000-000000000001', 'Barrio', 'colonia', false),
    ('00000000-0000-0000-0000-000000000001', 'Sector', 'sector', false),
    ('00000000-0000-0000-0000-000000000001', 'Direccion', 'direccion', false),
    ('00000000-0000-0000-0000-000000000001', 'Fecha de registro', 'fecha_registro', true),
    ('00000000-0000-0000-0000-000000000001', 'Fecha fin', 'fecha_fin', false),
    ('00000000-0000-0000-0000-000000000001', 'Fecha de visita', 'fecha_visita', false),
    ('00000000-0000-0000-0000-000000000001', 'Estado', 'estado', true),
    ('00000000-0000-0000-0000-000000000001', 'Tecnico', 'tecnico', false),
    ('00000000-0000-0000-0000-000000000001', 'Telefono', 'phone_primary', false),
    ('00000000-0000-0000-0000-000000000001', 'Telefono2', 'phone_secondary', false),
    ('00000000-0000-0000-0000-000000000001', 'Identificacion', 'identification', false),
    ('00000000-0000-0000-0000-000000000001', 'Plan', 'plan_name', false),
    ('00000000-0000-0000-0000-000000000001', 'Equipos', 'equipment_details', false),
    ('00000000-0000-0000-0000-000000000001', 'NAP', 'nap', false),
    ('00000000-0000-0000-0000-000000000001', 'Poste', 'poste', false),
    ('00000000-0000-0000-0000-000000000001', 'Observaciones', 'origin_notes', false)
ON CONFLICT (system_id, target_field_key) DO NOTHING;
