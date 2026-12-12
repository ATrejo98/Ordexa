-- Migración 0027: Clasificación Operativa de Estados de Origen en Gobernanza / Ámbito Estratégico

-- 1. Agregar operational_category a external_status_mappings
ALTER TABLE external_status_mappings 
ADD COLUMN IF NOT EXISTS operational_category VARCHAR(50) DEFAULT NULL;

-- 2. Poblar operational_category para los estados existentes
UPDATE external_status_mappings
SET operational_category = 'ABIERTA'
WHERE UPPER(TRIM(source_system)) = 'JIREH_SPS' AND UPPER(TRIM(external_status_name)) = 'PENDIENTE';

UPDATE external_status_mappings
SET operational_category = 'EJECUTADA'
WHERE UPPER(TRIM(source_system)) = 'JIREH_SPS' AND UPPER(TRIM(external_status_name)) = 'TERMINADO';

UPDATE external_status_mappings
SET operational_category = 'ANULADA'
WHERE UPPER(TRIM(source_system)) = 'JIREH_SPS' AND UPPER(TRIM(external_status_name)) = 'ANULADO';

UPDATE external_status_mappings
SET operational_category = 'ABIERTA'
WHERE UPPER(TRIM(source_system)) = 'ISP_CHL' AND UPPER(TRIM(external_status_name)) IN ('ABIERTO', 'EN PROCESO');

UPDATE external_status_mappings
SET operational_category = 'EJECUTADA'
WHERE UPPER(TRIM(source_system)) = 'ISP_CHL' AND UPPER(TRIM(external_status_name)) IN ('CONTROL DE CALIDAD', 'CERRADO');

-- 3. Crear índice para optimizar las consultas de filtrado por pestañas operativas
CREATE INDEX IF NOT EXISTS idx_esm_lookup ON external_status_mappings(source_system, external_status_name);
