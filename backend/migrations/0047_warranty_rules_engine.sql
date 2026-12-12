-- Migración 0047: Motor Configurable de Reglas y Período de Garantía JANTRAR

CREATE TABLE IF NOT EXISTS warranty_policy_settings (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    default_warranty_days INTEGER NOT NULL DEFAULT 30,
    use_execution_date_anchor BOOLEAN NOT NULL DEFAULT TRUE,
    updated_by_user_id UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

INSERT INTO warranty_policy_settings (default_warranty_days, use_execution_date_anchor)
SELECT 30, TRUE
WHERE NOT EXISTS (SELECT 1 FROM warranty_policy_settings);

CREATE TABLE IF NOT EXISTS warranty_scheme_rules (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    from_category_code TEXT NOT NULL,
    to_category_code TEXT NOT NULL,
    custom_max_days INTEGER NULL,
    require_executed_previous BOOLEAN NOT NULL DEFAULT TRUE,
    priority_order INTEGER NOT NULL DEFAULT 100,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    notes TEXT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT uq_warranty_scheme_from_to UNIQUE (from_category_code, to_category_code)
);

CREATE INDEX IF NOT EXISTS idx_warranty_scheme_rules_priority
    ON warranty_scheme_rules (is_active, priority_order, from_category_code, to_category_code);

INSERT INTO warranty_scheme_rules (
    from_category_code,
    to_category_code,
    custom_max_days,
    require_executed_previous,
    priority_order,
    is_active,
    notes
)
VALUES
    ('REPARACION', 'REPARACION', NULL, TRUE, 10, TRUE, 'Misma falla o reincidencia sobre última reparación ejecutada dentro del período de garantía'),
    ('INSTALACION', 'REPARACION', NULL, TRUE, 20, TRUE, 'Falla posterior a una instalación nueva ejecutada'),
    ('GARANTIA_DE_SERVICIOS', 'REPARACION', NULL, TRUE, 30, TRUE, 'Reincidencia posterior a una garantía de servicio ejecutada'),
    ('TRASLADO', 'REPARACION', NULL, TRUE, 40, TRUE, 'Falla posterior a un traslado ejecutado'),
    ('ADICION', 'REPARACION', 2, TRUE, 50, TRUE, 'Falla inmediata atribuible a una adición de servicio ejecutada (ventana corta)')
ON CONFLICT (from_category_code, to_category_code) DO NOTHING;
