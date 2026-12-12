-- Sub-oleada 5B: Optimización de índices en catálogos, paginación FIFO en work_orders y depuración de índices redundantes.
-- Todas las expresiones normalizadas (UPPER/TRIM/COALESCE) conservan intactas las reglas de negocio existentes.
-- Nota operativa (SQLx transactional vs CONCURRENTLY):
-- En sqlx 0.8, las migraciones embebidas corren dentro de una transacción única (`-- no-transaction` envía todo el script
-- por simple-query protocol, donde PostgreSQL igualmente rechaza múltiples CREATE INDEX CONCURRENTLY).
-- Por seguridad atómica esta migración usa IF NOT EXISTS dentro de `--migrate-only`; en producción un DBA puede pre-crear
-- los índices nuevos con CREATE INDEX CONCURRENTLY IF NOT EXISTS antes de ejecutar `backend --migrate-only`.

-- 1. Índices funcionales y cubrientes en catálogos operativos
CREATE INDEX IF NOT EXISTS idx_otc_name_upper_trim
    ON order_type_configs (UPPER(TRIM(name)))
    INCLUDE (is_ense_applicable, operation_category);

CREATE INDEX IF NOT EXISTS idx_jcs_colonia_upper_trim
    ON jireh_colonia_sectors (UPPER(TRIM(colonia_name)), updated_at DESC)
    INCLUDE (sector_id);

DROP INDEX IF EXISTS idx_jcs_colonia_name;

CREATE INDEX IF NOT EXISTS idx_esm_sys_status_upper_trim
    ON external_status_mappings (UPPER(TRIM(source_system)), UPPER(TRIM(external_status_name)))
    INCLUDE (jantrar_status_id, operational_category);

CREATE INDEX IF NOT EXISTS idx_esm_jantrar_status
    ON external_status_mappings (jantrar_status_id)
    WHERE jantrar_status_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_jtm_jireh_name_upper_trim
    ON jireh_technician_mappings (UPPER(TRIM(jireh_tech_name)))
    INCLUDE (technician_id);

DROP INDEX IF EXISTS idx_jtm_jireh_name;

CREATE INDEX IF NOT EXISTS idx_colonia_locations_upper_trim
    ON colonia_locations (UPPER(TRIM(colonia_name)))
    INCLUDE (base_id);

CREATE INDEX IF NOT EXISTS idx_jbm_sys_branch_upper_trim
    ON jireh_base_mappings (
        UPPER(TRIM(COALESCE(NULLIF(TRIM(source_system), ''), 'JIREH_SPS'))),
        UPPER(TRIM(jireh_branch_name))
    )
    INCLUDE (base_id);

-- 2. Depuración de índices redundantes o no utilizables en work_orders
DROP INDEX IF EXISTS idx_work_orders_source_system;
DROP INDEX IF EXISTS idx_work_orders_is_excluded_from_ense;
DROP INDEX IF EXISTS idx_wo_ense_order_type_upper;

-- 3. Índices parciales FIFO (globales y por base) en work_orders (sin INCLUDE redundante para menor huella en escrituras)
CREATE INDEX IF NOT EXISTS idx_wo_pendientes_fifo
    ON work_orders (order_date ASC, COALESCE(origin_registered_at, created_at) ASC, sequential ASC)
    WHERE NOT is_excluded_from_ense AND resolved_tab = 'ABIERTA' AND scheduled_technician_id IS NULL;

CREATE INDEX IF NOT EXISTS idx_wo_pendientes_base_fifo
    ON work_orders (base_id, order_date ASC, COALESCE(origin_registered_at, created_at) ASC, sequential ASC)
    WHERE NOT is_excluded_from_ense AND resolved_tab = 'ABIERTA' AND scheduled_technician_id IS NULL;

CREATE INDEX IF NOT EXISTS idx_wo_programadas_fifo
    ON work_orders (order_date ASC, COALESCE(origin_registered_at, created_at) ASC, sequential ASC)
    WHERE NOT is_excluded_from_ense AND resolved_tab = 'ABIERTA' AND scheduled_technician_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_wo_programadas_base_fifo
    ON work_orders (base_id, order_date ASC, COALESCE(origin_registered_at, created_at) ASC, sequential ASC)
    WHERE NOT is_excluded_from_ense AND resolved_tab = 'ABIERTA' AND scheduled_technician_id IS NOT NULL;

-- 4. Función inline SQL STABLE (evita overhead de frame PL/pgSQL cuando se invoque directamente en SQL)
CREATE OR REPLACE FUNCTION is_administrative_origin_tech(raw_name TEXT)
RETURNS BOOLEAN
LANGUAGE sql
STABLE
AS $$
    SELECT NULLIF(TRIM(COALESCE(raw_name, '')), '') IS NOT NULL
       AND EXISTS (
           SELECT 1
           FROM origin_admin_queue_patterns p
           WHERE p.is_active = TRUE
             AND (
                 (p.match_mode = 'EXACT' AND UPPER(TRIM(raw_name)) = UPPER(TRIM(p.pattern)))
                 OR (p.match_mode = 'PREFIX' AND UPPER(TRIM(raw_name)) LIKE UPPER(TRIM(p.pattern)) || '%')
                 OR (p.match_mode = 'CONTAINS' AND POSITION(UPPER(TRIM(p.pattern)) IN UPPER(TRIM(raw_name))) > 0)
             )
       );
$$;

-- 5. Actualizar estadísticas del planificador tras creación de índices
ANALYZE order_type_configs;
ANALYZE jireh_colonia_sectors;
ANALYZE external_status_mappings;
ANALYZE jireh_technician_mappings;
ANALYZE colonia_locations;
ANALYZE jireh_base_mappings;
ANALYZE origin_admin_queue_patterns;
ANALYZE work_orders;
