-- ============================================================================
-- MIGRACION 0035: INDICES PARCIALES ADICIONALES PARA HOTPATHS (100K+ OT)
-- Totalmente aditiva, cero perdida de datos.
-- ============================================================================

-- 1. Acelera verificacion de sucursales no vinculadas en list_orders (~0.02 ms cuando es 0)
CREATE INDEX IF NOT EXISTS idx_wo_unlinked_base
    ON work_orders (id)
    WHERE base_id IS NULL AND NOT is_excluded_from_ense;

-- 2. Indice cubriente para detectar estados externos no mapeados sin escanear toda la tabla
CREATE INDEX IF NOT EXISTS idx_wo_ense_sys_status
    ON work_orders (
        COALESCE(NULLIF(TRIM(source_system), ''), 'JIREH_SPS'),
        UPPER(TRIM(jireh_official_status))
    )
    WHERE NOT is_excluded_from_ense;

-- 3. Indice funcional para productividad diaria de tecnicos (rango de fecha de cierre/ejecucion)
CREATE INDEX IF NOT EXISTS idx_wo_executed_activity_date
    ON work_orders (
        COALESCE(
            (jireh_completed_at AT TIME ZONE 'UTC')::date,
            scheduled_date,
            (updated_at AT TIME ZONE 'UTC')::date
        )
    )
    WHERE NOT is_excluded_from_ense AND resolved_tab = 'EJECUTADA';

-- 4. Indice parcial para ruta programada diaria
CREATE INDEX IF NOT EXISTS idx_wo_scheduled_date_active
    ON work_orders (scheduled_date, scheduled_technician_id)
    WHERE NOT is_excluded_from_ense AND scheduled_technician_id IS NOT NULL;

ANALYZE work_orders;
