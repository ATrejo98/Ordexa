-- 1. Agregar columna target_tab a mct_tracking_statuses
ALTER TABLE mct_tracking_statuses 
ADD COLUMN IF NOT EXISTS target_tab VARCHAR(50) NOT NULL DEFAULT 'ABIERTA';

-- 2. Asegurar que existan los estados base y actualizar sus target_tab
INSERT INTO mct_tracking_statuses (code, name, color_hex, is_final, sort_order, target_tab) VALUES
    ('POR_PROGRAMAR', 'Por Programar', '#F59E0B', FALSE, 10, 'ABIERTA'),
    ('PROGRAMADA', 'Asignada a Técnico', '#3B82F6', FALSE, 20, 'EN_EJECUCION'),
    ('EN_RUTA', 'En Ruta / Atención', '#06B6D4', FALSE, 40, 'EN_EJECUCION'),
    ('REPROGRAMADA', 'Reprogramada por Cliente', '#8B5CF6', FALSE, 60, 'ABIERTA'),
    ('CONTROL_CALIDAD', 'Control de Calidad / Auditoría', '#6366F1', FALSE, 75, 'EJECUTADA'),
    ('CERRADA_CONFIRMADA', 'Cerrada y Confirmada', '#059669', TRUE, 90, 'EJECUTADA'),
    ('ANULADA', 'Anulada por Sistema', '#EF4444', TRUE, 100, 'ANULADA')
ON CONFLICT (code) DO UPDATE
SET target_tab = EXCLUDED.target_tab;

-- Actualizar target_tab de los estados existentes según su rol
UPDATE mct_tracking_statuses SET target_tab = 'ABIERTA' WHERE code IN ('POR_PROGRAMAR', 'CLIENTE_CONTACTADO', 'IMPEDIMENTO', 'REPROGRAMADA');
UPDATE mct_tracking_statuses SET target_tab = 'EN_EJECUCION' WHERE code IN ('PROGRAMADA', 'EN_RUTA');
UPDATE mct_tracking_statuses SET target_tab = 'EJECUTADA' WHERE code IN ('ATENCION_REPORTADA', 'PENDIENTE_CIERRE_JIREH', 'CERRADA_CONFIRMADA', 'CONTROL_CALIDAD');
UPDATE mct_tracking_statuses SET target_tab = 'ANULADA' WHERE code IN ('ANULADA');

-- 3. Crear tabla de mapeo de estados externos multisistema
CREATE TABLE IF NOT EXISTS external_status_mappings (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    source_system VARCHAR(100) NOT NULL,
    external_status_name VARCHAR(150) NOT NULL,
    mct_status_id UUID REFERENCES mct_tracking_statuses(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT uq_source_system_status UNIQUE (source_system, external_status_name)
);

CREATE INDEX IF NOT EXISTS idx_esm_source_system ON external_status_mappings(source_system);
CREATE INDEX IF NOT EXISTS idx_esm_mct_status ON external_status_mappings(mct_status_id);

-- 4. Poblar external_status_mappings con los estados existentes en work_orders
INSERT INTO external_status_mappings (source_system, external_status_name, mct_status_id)
SELECT DISTINCT 
    COALESCE(NULLIF(TRIM(wo.source_system), ''), 'JIREH'),
    REGEXP_REPLACE(UPPER(TRIM(wo.jireh_official_status)), '\s+', ' ', 'g'),
    NULL::UUID
FROM work_orders wo
WHERE wo.jireh_official_status IS NOT NULL AND TRIM(wo.jireh_official_status) != ''
ON CONFLICT (source_system, external_status_name) DO NOTHING;

-- 5. Vincular automáticamente los estados conocidos por defecto:
-- JIREH
UPDATE external_status_mappings
SET mct_status_id = (SELECT id FROM mct_tracking_statuses WHERE code = 'POR_PROGRAMAR')
WHERE UPPER(TRIM(source_system)) = 'JIREH_SPS' AND UPPER(TRIM(external_status_name)) = 'PENDIENTE';

UPDATE external_status_mappings
SET mct_status_id = (SELECT id FROM mct_tracking_statuses WHERE code = 'CERRADA_CONFIRMADA')
WHERE UPPER(TRIM(source_system)) = 'JIREH_SPS' AND UPPER(TRIM(external_status_name)) = 'TERMINADO';

UPDATE external_status_mappings
SET mct_status_id = (SELECT id FROM mct_tracking_statuses WHERE code = 'ANULADA')
WHERE UPPER(TRIM(source_system)) = 'JIREH_SPS' AND UPPER(TRIM(external_status_name)) = 'ANULADO';

-- ISP
UPDATE external_status_mappings
SET mct_status_id = (SELECT id FROM mct_tracking_statuses WHERE code = 'POR_PROGRAMAR')
WHERE UPPER(TRIM(source_system)) = 'ISP_CHL' AND UPPER(TRIM(external_status_name)) = 'ABIERTO';

UPDATE external_status_mappings
SET mct_status_id = (SELECT id FROM mct_tracking_statuses WHERE code = 'PROGRAMADA')
WHERE UPPER(TRIM(source_system)) = 'ISP_CHL' AND UPPER(TRIM(external_status_name)) = 'EN PROCESO';

UPDATE external_status_mappings
SET mct_status_id = (SELECT id FROM mct_tracking_statuses WHERE code = 'CONTROL_CALIDAD')
WHERE UPPER(TRIM(source_system)) = 'ISP_CHL' AND UPPER(TRIM(external_status_name)) = 'CONTROL DE CALIDAD';

UPDATE external_status_mappings
SET mct_status_id = (SELECT id FROM mct_tracking_statuses WHERE code = 'CERRADA_CONFIRMADA')
WHERE UPPER(TRIM(source_system)) = 'ISP_CHL' AND UPPER(TRIM(external_status_name)) = 'CERRADO';

-- 6. Sincronizar work_orders con los mct_status_id de external_status_mappings
UPDATE work_orders wo
SET mct_status_id = esm.mct_status_id
FROM external_status_mappings esm
WHERE UPPER(TRIM(COALESCE(wo.source_system, 'JIREH'))) = UPPER(TRIM(esm.source_system))
  AND UPPER(TRIM(wo.jireh_official_status)) = UPPER(TRIM(esm.external_status_name))
  AND esm.mct_status_id IS NOT NULL;
