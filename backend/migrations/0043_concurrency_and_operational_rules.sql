-- ============================================================================
-- MIGRACIÓN 0043: CONTROL DE CONCURRENCIA OPTIMISTA Y REGLAS OPERATIVAS
-- Sección 6 (Discrepancia Técnico), Sección 8 (Colas Administrativas MCT),
-- Sección 10 (Prevención de sobrescritura silenciosa con versionado en work_orders)
-- ============================================================================

-- 1. Control optimista de versiones en work_orders
ALTER TABLE work_orders
    ADD COLUMN IF NOT EXISTS version INTEGER NOT NULL DEFAULT 1;

CREATE OR REPLACE FUNCTION bump_work_order_version()
RETURNS TRIGGER AS $$
BEGIN
    IF (
        NEW.scheduled_technician_id IS DISTINCT FROM OLD.scheduled_technician_id
        OR NEW.scheduled_date IS DISTINCT FROM OLD.scheduled_date
        OR NEW.mct_status_id IS DISTINCT FROM OLD.mct_status_id
        OR NEW.priority_level IS DISTINCT FROM OLD.priority_level
        OR NEW.is_excluded_from_ense IS DISTINCT FROM OLD.is_excluded_from_ense
        OR NEW.exclusion_reason IS DISTINCT FROM OLD.exclusion_reason
        OR NEW.jireh_official_status IS DISTINCT FROM OLD.jireh_official_status
        OR NEW.jireh_official_tech IS DISTINCT FROM OLD.jireh_official_tech
        OR NEW.resolved_tab IS DISTINCT FROM OLD.resolved_tab
        OR NEW.counts_toward_quota IS DISTINCT FROM OLD.counts_toward_quota
        OR NEW.quota_exempt_reason IS DISTINCT FROM OLD.quota_exempt_reason
    ) THEN
        NEW.version := COALESCE(OLD.version, 1) + 1;
        NEW.updated_at := CURRENT_TIMESTAMP;
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_work_orders_bump_version ON work_orders;
CREATE TRIGGER trg_work_orders_bump_version
    BEFORE UPDATE ON work_orders
    FOR EACH ROW
    EXECUTE FUNCTION bump_work_order_version();

-- 2. Catálogo parametrizable de colas administrativas de Mesa de Control (Sección 8)
-- Estas asignaciones de origen no representan técnicos de campo reales.
CREATE TABLE IF NOT EXISTS origin_admin_queue_patterns (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    pattern VARCHAR(120) UNIQUE NOT NULL,
    match_mode VARCHAR(20) NOT NULL DEFAULT 'CONTAINS' CHECK (match_mode IN ('EXACT', 'CONTAINS', 'PREFIX')),
    description TEXT,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

INSERT INTO origin_admin_queue_patterns (pattern, match_mode, description) VALUES
    ('MESA DE CONTROL', 'CONTAINS', 'Asignación administrativa genérica a Mesa de Control en sistema de origen'),
    ('MCT CNB', 'CONTAINS', 'Cola administrativa MCT de Cablenet'),
    ('MONITOREO CNB', 'CONTAINS', 'Cola de monitoreo operativo sin técnico en campo'),
    ('MCT ', 'PREFIX', 'Prefijo administrativo de Mesa de Control'),
    ('COORDINACION ENSE', 'CONTAINS', 'Cola administrativa de coordinación ENSE')
ON CONFLICT (pattern) DO NOTHING;

CREATE OR REPLACE FUNCTION is_administrative_origin_tech(raw_name TEXT)
RETURNS BOOLEAN AS $$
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
$$ LANGUAGE plpgsql STABLE;
