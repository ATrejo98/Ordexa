-- 0019_order_types_operation_category.sql
-- Subclasificación operativa de Tipos de Orden JIREH (Instalación, Reparación, Adición, Traslado, etc.)

ALTER TABLE order_type_configs
ADD COLUMN IF NOT EXISTS operation_category VARCHAR(50);

-- Pre-población inicial con categorías estándar de ENSE basadas en nombres oficiales de JIREH
UPDATE order_type_configs
SET operation_category = 'INSTALACION'
WHERE operation_category IS NULL AND (
    name ILIKE '%INSTALA%' OR name ILIKE '%REINSTALA%'
);

UPDATE order_type_configs
SET operation_category = 'REPARACION'
WHERE operation_category IS NULL AND (
    name ILIKE '%REPARA%' OR name ILIKE '%REVISION%' OR name ILIKE '%CAMBIO%' OR name ILIKE '%GARANTIA%'
);

UPDATE order_type_configs
SET operation_category = 'ADICION'
WHERE operation_category IS NULL AND (
    name ILIKE '%ADICION%' OR name ILIKE '%REPETIDOR%'
);

UPDATE order_type_configs
SET operation_category = 'TRASLADO'
WHERE operation_category IS NULL AND (
    name ILIKE '%TRASLAD%'
);

UPDATE order_type_configs
SET operation_category = 'RETIRO'
WHERE operation_category IS NULL AND (
    name ILIKE '%RETIRO%' OR name ILIKE '%RECUPERA%'
);

UPDATE order_type_configs
SET operation_category = 'OTRO'
WHERE operation_category IS NULL AND is_ense_applicable = TRUE;

CREATE INDEX IF NOT EXISTS idx_order_type_op_category ON order_type_configs(operation_category);
