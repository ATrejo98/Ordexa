-- Rollback controlado de la migración 0055_performance_indexes_and_catalog_optimization.sql (Sub-oleada 5B)
-- Ejecutar con rol de migraciones / propietario de esquema (jantrar_migrator o superusuario).
-- IMPORTANTE: También revertir el binario de backend a la versión previa a 5B (checkpoint 2dff8b0) si se opera
-- con RUN_MIGRATIONS_ON_STARTUP=false, ya que verify_migrations_applied exige v55 si el binario la incluye.

BEGIN;

-- 1. Eliminar índices agregados en 0055
DROP INDEX IF EXISTS public.idx_otc_name_upper_trim;
DROP INDEX IF EXISTS public.idx_jcs_colonia_upper_trim;
DROP INDEX IF EXISTS public.idx_esm_sys_status_upper_trim;
DROP INDEX IF EXISTS public.idx_esm_jantrar_status;
DROP INDEX IF EXISTS public.idx_jtm_jireh_name_upper_trim;
DROP INDEX IF EXISTS public.idx_colonia_locations_upper_trim;
DROP INDEX IF EXISTS public.idx_jbm_sys_branch_upper_trim;
DROP INDEX IF EXISTS public.idx_wo_pendientes_fifo;
DROP INDEX IF EXISTS public.idx_wo_pendientes_base_fifo;
DROP INDEX IF EXISTS public.idx_wo_programadas_fifo;
DROP INDEX IF EXISTS public.idx_wo_programadas_base_fifo;

-- 2. Restaurar índices previos removidos en 0055 exactamente como existían en 0054
CREATE INDEX IF NOT EXISTS idx_jcs_colonia_name
    ON public.jireh_colonia_sectors USING btree (colonia_name);

CREATE INDEX IF NOT EXISTS idx_jtm_jireh_name
    ON public.jireh_technician_mappings USING btree (jireh_tech_name);

CREATE INDEX IF NOT EXISTS idx_work_orders_source_system
    ON public.work_orders USING btree (source_system);

CREATE INDEX IF NOT EXISTS idx_work_orders_is_excluded_from_ense
    ON public.work_orders USING btree (is_excluded_from_ense);

CREATE INDEX IF NOT EXISTS idx_wo_ense_order_type_upper
    ON public.work_orders USING btree (UPPER(TRIM(order_type)))
    WHERE (NOT is_excluded_from_ense);

-- 3. Restaurar definición PL/pgSQL previa de is_administrative_origin_tech(TEXT) (0043)
CREATE OR REPLACE FUNCTION public.is_administrative_origin_tech(raw_name TEXT)
RETURNS BOOLEAN
LANGUAGE plpgsql
STABLE
AS $$
DECLARE
    norm TEXT := UPPER(TRIM(COALESCE(raw_name, '')));
BEGIN
    IF norm = '' THEN
        RETURN FALSE;
    END IF;

    RETURN EXISTS (
        SELECT 1
        FROM origin_admin_queue_patterns p
        WHERE p.is_active = TRUE
          AND (
              (p.match_mode = 'EXACT' AND norm = UPPER(TRIM(p.pattern)))
              OR (p.match_mode = 'PREFIX' AND norm LIKE UPPER(TRIM(p.pattern)) || '%')
              OR (p.match_mode = 'CONTAINS' AND POSITION(UPPER(TRIM(p.pattern)) IN norm) > 0)
          )
    );
END;
$$;

-- 4. Remover registro de migración 55 si existe
DELETE FROM public._sqlx_migrations WHERE version = 55;

COMMIT;

ANALYZE public.order_type_configs;
ANALYZE public.jireh_colonia_sectors;
ANALYZE public.external_status_mappings;
ANALYZE public.jireh_technician_mappings;
ANALYZE public.colonia_locations;
ANALYZE public.jireh_base_mappings;
ANALYZE public.origin_admin_queue_patterns;
ANALYZE public.work_orders;
