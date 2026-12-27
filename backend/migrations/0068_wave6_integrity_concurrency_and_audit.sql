-- Migración 0068 (Oleada 6): Integridad referencial en Checklists (ON DELETE RESTRICT),
-- bloqueo optimista (version) e inmutabilidad append-only de checklist_inspection_logs.
-- No modifica migraciones históricas y preserva el 100% de los datos existentes.

-- 1. Endurecer FK checklist_inspections.technician_id: impedir borrado en cascada del historial
DO $$
DECLARE
    fk_name TEXT;
BEGIN
    SELECT tc.constraint_name INTO fk_name
    FROM information_schema.table_constraints tc
    JOIN information_schema.key_column_usage kcu
      ON tc.constraint_name = kcu.constraint_name
     AND tc.table_schema = kcu.table_schema
    JOIN information_schema.constraint_column_usage ccu
      ON tc.constraint_name = ccu.constraint_name
     AND tc.table_schema = ccu.table_schema
    WHERE tc.table_schema = 'public'
      AND tc.table_name = 'checklist_inspections'
      AND tc.constraint_type = 'FOREIGN KEY'
      AND kcu.column_name = 'technician_id'
      AND ccu.table_name = 'technicians'
    LIMIT 1;

    IF fk_name IS NOT NULL THEN
        EXECUTE format('ALTER TABLE checklist_inspections DROP CONSTRAINT %I', fk_name);
    END IF;
END $$;

ALTER TABLE checklist_inspections
    ADD CONSTRAINT checklist_inspections_technician_id_fkey
    FOREIGN KEY (technician_id) REFERENCES technicians(id) ON DELETE RESTRICT;

-- 2. Control de concurrencia optimista (version) en checklist_inspections
ALTER TABLE checklist_inspections
    ADD COLUMN IF NOT EXISTS version INTEGER NOT NULL DEFAULT 1;

CREATE OR REPLACE FUNCTION fn_bump_checklist_inspection_version()
RETURNS TRIGGER AS $$
BEGIN
    NEW.version := COALESCE(OLD.version, 1) + 1;
    NEW.updated_at := CURRENT_TIMESTAMP;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_checklist_inspections_bump_version ON checklist_inspections;
CREATE TRIGGER trg_checklist_inspections_bump_version
    BEFORE UPDATE ON checklist_inspections
    FOR EACH ROW
    EXECUTE FUNCTION fn_bump_checklist_inspection_version();

-- 3. Protección append-only sobre checklist_inspection_logs (AUD-SEC-15):
--    - Bloquea UPDATE y TRUNCATE incondicionalmente.
--    - Bloquea DELETE directo sobre filas de bitácora (solo permite cascada legítima
--      cuando la fila padre en checklist_inspections ya fue eliminada en borrador/restauración).
CREATE OR REPLACE FUNCTION fn_guard_checklist_inspection_logs_immutable()
RETURNS TRIGGER AS $$
BEGIN
    IF TG_OP = 'UPDATE' THEN
        RAISE EXCEPTION 'checklist_inspection_logs es inmutable: no se permite modificar registros de bitácora'
            USING ERRCODE = '42501';
    END IF;

    IF TG_OP = 'TRUNCATE' THEN
        RAISE EXCEPTION 'checklist_inspection_logs es append-only: no se permite truncar registros de bitácora'
            USING ERRCODE = '42501';
    END IF;

    IF TG_OP = 'DELETE' THEN
        IF EXISTS (SELECT 1 FROM checklist_inspections ci WHERE ci.id = OLD.inspection_id) THEN
            RAISE EXCEPTION 'checklist_inspection_logs es append-only: no se permite eliminar registros de bitácora directamente'
                USING ERRCODE = '42501';
        END IF;
        RETURN OLD;
    END IF;

    RETURN NULL;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_guard_checklist_inspection_logs_immutable ON checklist_inspection_logs;
CREATE TRIGGER trg_guard_checklist_inspection_logs_immutable
    BEFORE UPDATE OR DELETE ON checklist_inspection_logs
    FOR EACH ROW
    EXECUTE FUNCTION fn_guard_checklist_inspection_logs_immutable();

DROP TRIGGER IF EXISTS trg_guard_checklist_inspection_logs_truncate ON checklist_inspection_logs;
CREATE TRIGGER trg_guard_checklist_inspection_logs_truncate
    BEFORE TRUNCATE ON checklist_inspection_logs
    FOR EACH STATEMENT
    EXECUTE FUNCTION fn_guard_checklist_inspection_logs_immutable();

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'jantrar_app') THEN
        REVOKE UPDATE, DELETE, TRUNCATE ON TABLE public.checklist_inspection_logs FROM jantrar_app;
        GRANT SELECT, INSERT ON TABLE public.checklist_inspection_logs TO jantrar_app;
    END IF;
END $$;
