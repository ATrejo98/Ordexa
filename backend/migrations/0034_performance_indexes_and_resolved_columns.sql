-- Migración 0034: Columnas materializadas resueltas, índice trigram GIN e índices compuestos para 150,000+ OTs sin pérdida de datos

CREATE EXTENSION IF NOT EXISTS pg_trgm;

-- 1. Columnas aditivas pre-resueltas (cero borrado ni alteración de datos existentes)
ALTER TABLE work_orders
    ADD COLUMN IF NOT EXISTS resolved_tab VARCHAR(20) NOT NULL DEFAULT 'ABIERTA',
    ADD COLUMN IF NOT EXISTS resolved_category VARCHAR(80),
    ADD COLUMN IF NOT EXISTS resolved_sector_id UUID REFERENCES sectors(id) ON DELETE SET NULL,
    ADD COLUMN IF NOT EXISTS resolved_jireh_tech_id UUID REFERENCES technicians(id) ON DELETE SET NULL,
    ADD COLUMN IF NOT EXISTS order_date DATE,
    ADD COLUMN IF NOT EXISTS search_text TEXT;

-- 2. Trigger puro (sin subconsultas SQL) para mantener order_date y search_text siempre sincronizados al insertar o editar una OT
CREATE OR REPLACE FUNCTION fn_sync_work_order_fast_fields()
RETURNS TRIGGER AS $$
BEGIN
    NEW.order_date := COALESCE(NEW.origin_registered_at::date, NEW.created_at::date, CURRENT_DATE);
    NEW.search_text := CONCAT_WS(' ',
        COALESCE(NEW.customer_code, ''),
        COALESCE(NEW.sequential, ''),
        COALESCE(NEW.customer_name, ''),
        COALESCE(NEW.colonia, ''),
        COALESCE(NEW.sector, ''),
        COALESCE(NEW.sectorization, ''),
        COALESCE(NEW.phone_primary, ''),
        COALESCE(NEW.phone_secondary, ''),
        COALESCE(NEW.identification, ''),
        COALESCE(NEW.jireh_official_tech, ''),
        COALESCE(NEW.origin_notes, ''),
        COALESCE(NEW.order_reason, ''),
        COALESCE(NEW.address_detail, ''),
        COALESCE(NEW.plan_name, ''),
        COALESCE(NEW.equipment_details, ''),
        COALESCE(NEW.nap, ''),
        COALESCE(NEW.poste, '')
    );
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_sync_work_order_fast_fields ON work_orders;
CREATE TRIGGER trg_sync_work_order_fast_fields
    BEFORE INSERT OR UPDATE OF
        customer_code, sequential, customer_name, colonia, sector, sectorization,
        phone_primary, phone_secondary, identification, jireh_official_tech,
        origin_notes, order_reason, address_detail, plan_name, equipment_details,
        nap, poste, origin_registered_at, created_at
    ON work_orders
    FOR EACH ROW
    EXECUTE FUNCTION fn_sync_work_order_fast_fields();

-- 3. Backfill seguro de todos los registros existentes (conserva el 100% de los datos actuales)
UPDATE work_orders wo
SET
    resolved_tab = COALESCE(
        (
            SELECT COALESCE(jos.target_tab, esm.operational_category)
            FROM external_status_mappings esm
            LEFT JOIN jantrar_order_statuses jos ON jos.id = esm.jantrar_status_id
            WHERE UPPER(TRIM(esm.source_system)) = UPPER(TRIM(COALESCE(wo.source_system, 'JIREH_SPS')))
              AND UPPER(TRIM(esm.external_status_name)) = UPPER(TRIM(wo.jireh_official_status))
            LIMIT 1
        ),
        CASE
            WHEN UPPER(COALESCE(wo.jireh_official_status, '')) IN ('TERMINADO', 'FINALIZADO', 'REALIZADO', 'LIQUIDADO') THEN 'EJECUTADA'
            WHEN UPPER(COALESCE(wo.jireh_official_status, '')) IN ('ANULADO', 'CANCELADO') THEN 'ANULADA'
            ELSE 'ABIERTA'
        END
    ),
    resolved_category = (
        SELECT NULLIF(UPPER(TRIM(otc.operation_category)), '')
        FROM order_type_configs otc
        WHERE UPPER(TRIM(otc.name)) = UPPER(TRIM(wo.order_type))
        LIMIT 1
    ),
    resolved_sector_id = COALESCE(
        (
            SELECT jcs.sector_id
            FROM jireh_colonia_sectors jcs
            WHERE UPPER(TRIM(jcs.colonia_name)) = UPPER(TRIM(wo.colonia))
            LIMIT 1
        ),
        (
            SELECT s.id
            FROM sectors s
            WHERE NULLIF(TRIM(wo.sectorization), '') IS NOT NULL
              AND UPPER(TRIM(s.name)) = UPPER(TRIM(wo.sectorization))
            LIMIT 1
        )
    ),
    resolved_jireh_tech_id = (
        SELECT jtm.technician_id
        FROM jireh_technician_mappings jtm
        WHERE UPPER(TRIM(jtm.jireh_tech_name)) = UPPER(TRIM(wo.jireh_official_tech))
        LIMIT 1
    ),
    order_date = COALESCE(wo.origin_registered_at::date, wo.created_at::date, CURRENT_DATE),
    search_text = CONCAT_WS(' ',
        COALESCE(wo.customer_code, ''),
        COALESCE(wo.sequential, ''),
        COALESCE(wo.customer_name, ''),
        COALESCE(wo.colonia, ''),
        COALESCE(wo.sector, ''),
        COALESCE(wo.sectorization, ''),
        COALESCE(wo.phone_primary, ''),
        COALESCE(wo.phone_secondary, ''),
        COALESCE(wo.identification, ''),
        COALESCE(wo.jireh_official_tech, ''),
        COALESCE(wo.origin_notes, ''),
        COALESCE(wo.order_reason, ''),
        COALESCE(wo.address_detail, ''),
        COALESCE(wo.plan_name, ''),
        COALESCE(wo.equipment_details, ''),
        COALESCE(wo.nap, ''),
        COALESCE(wo.poste, '')
    );

-- 4. Índices de alto rendimiento para Mesa de Control, Dashboard, Mapa y Catálogos a 150k+ filas
CREATE INDEX IF NOT EXISTS idx_wo_ense_tab_tech_base_date
    ON work_orders (resolved_tab, scheduled_technician_id, base_id, order_date DESC)
    WHERE NOT is_excluded_from_ense;

CREATE INDEX IF NOT EXISTS idx_wo_ense_base_date
    ON work_orders (base_id, order_date DESC)
    WHERE NOT is_excluded_from_ense;

CREATE INDEX IF NOT EXISTS idx_wo_ense_category_base_date
    ON work_orders (resolved_category, base_id, order_date DESC)
    WHERE NOT is_excluded_from_ense;

CREATE INDEX IF NOT EXISTS idx_wo_ense_sector_base_date
    ON work_orders (resolved_sector_id, base_id, order_date DESC)
    WHERE NOT is_excluded_from_ense;

CREATE INDEX IF NOT EXISTS idx_wo_ense_order_type_upper
    ON work_orders (UPPER(TRIM(order_type)))
    WHERE NOT is_excluded_from_ense;

CREATE INDEX IF NOT EXISTS idx_wo_ense_sucursal_upper
    ON work_orders (UPPER(TRIM(jireh_sucursal)))
    WHERE NOT is_excluded_from_ense;

CREATE INDEX IF NOT EXISTS idx_wo_resolved_jireh_tech
    ON work_orders (resolved_jireh_tech_id)
    WHERE resolved_jireh_tech_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_wo_excluded_only
    ON work_orders (order_date DESC, created_at DESC)
    WHERE is_excluded_from_ense;

CREATE INDEX IF NOT EXISTS idx_wo_search_text_trgm
    ON work_orders USING GIN (search_text gin_trgm_ops);

ANALYZE work_orders;
