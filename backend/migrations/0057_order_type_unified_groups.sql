-- 0057_order_type_unified_groups.sql
-- Permite homologar distintos tipos de orden de sistemas externos bajo un Tipo Unificado ORDEXA
ALTER TABLE order_type_configs
    ADD COLUMN IF NOT EXISTS unified_type_name VARCHAR(120);

CREATE INDEX IF NOT EXISTS idx_order_type_configs_unified_type
    ON order_type_configs (UPPER(TRIM(unified_type_name)))
    WHERE unified_type_name IS NOT NULL AND TRIM(unified_type_name) <> '';
