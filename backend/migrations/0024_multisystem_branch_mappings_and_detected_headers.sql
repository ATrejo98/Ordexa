-- Migration 0024: Multisystem Branch Mappings and Detected Headers Persistence

-- 1. Agregar detected_headers a external_systems para persistir columnas detectadas del Excel
ALTER TABLE external_systems 
ADD COLUMN IF NOT EXISTS detected_headers JSONB DEFAULT '[]'::jsonb;

-- 2. Adaptar jireh_base_mappings para ser verdaderamente multisistema
ALTER TABLE jireh_base_mappings 
ADD COLUMN IF NOT EXISTS source_system VARCHAR(100) NOT NULL DEFAULT 'JIREH';

-- Permitir que base_id sea NULL para sucursales detectadas pendientes de homologar
ALTER TABLE jireh_base_mappings 
ALTER COLUMN base_id DROP NOT NULL;

-- Actualizar restricción de unicidad para permitir la misma sucursal en distintos sistemas
ALTER TABLE jireh_base_mappings 
DROP CONSTRAINT IF EXISTS jireh_base_mappings_jireh_branch_name_key;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint WHERE conname = 'uq_source_system_branch'
    ) THEN
        ALTER TABLE jireh_base_mappings 
        ADD CONSTRAINT uq_source_system_branch UNIQUE (source_system, jireh_branch_name);
    END IF;
END $$;

CREATE INDEX IF NOT EXISTS idx_jbm_source_system ON jireh_base_mappings(source_system);

-- 3. Poblar sucursales existentes en work_orders hacia jireh_base_mappings
INSERT INTO jireh_base_mappings (source_system, jireh_branch_name, base_id)
SELECT DISTINCT 
    COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH'),
    REGEXP_REPLACE(UPPER(TRIM(wo.jireh_sucursal)), '\s+', ' ', 'g'),
    wo.base_id
FROM work_orders wo
WHERE wo.jireh_sucursal IS NOT NULL AND TRIM(wo.jireh_sucursal) != ''
ON CONFLICT (source_system, jireh_branch_name) DO UPDATE
SET base_id = COALESCE(jireh_base_mappings.base_id, EXCLUDED.base_id);
