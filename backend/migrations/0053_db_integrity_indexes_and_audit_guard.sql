-- Migración 0053: Integridad referencial (AUD-DB-03), optimización de índices y protección append-only de auditoría
-- Conserva el 100% de los registros existentes y no modifica migraciones históricas.

-- 1. Índices faltantes para consultas frecuentes, Joins y planes sin Seq Scan innecesario
CREATE INDEX IF NOT EXISTS idx_wologs_user_id
    ON work_order_logs(user_id)
    WHERE user_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_wo_customer_code_norm
    ON work_orders(UPPER(TRIM(customer_code)));

CREATE INDEX IF NOT EXISTS idx_trh_tech_date
    ON technician_route_history(technician_id, route_date);

CREATE INDEX IF NOT EXISTS idx_outside_ense_req_wo
    ON outside_ense_requests(work_order_id);

CREATE INDEX IF NOT EXISTS idx_technicians_base_active
    ON technicians(base_id, is_active);

-- 2. Depuración de índices redundantes (cubiertos por índices únicos compuestos o idénticos existentes)
DROP INDEX IF EXISTS idx_esm_lookup;
DROP INDEX IF EXISTS idx_esm_source_system;
DROP INDEX IF EXISTS idx_jbm_source_system;
DROP INDEX IF EXISTS idx_wo_source_system;
DROP INDEX IF EXISTS idx_colonia_locations_name;
DROP INDEX IF EXISTS idx_tech_daily_assign_tech_date;

-- 3. Endurecer claves foráneas que tenían CASCADE destructivo hacia tablas operativas/históricas críticas
ALTER TABLE sectors
    DROP CONSTRAINT IF EXISTS sectors_base_id_fkey;
ALTER TABLE sectors
    ADD CONSTRAINT sectors_base_id_fkey
    FOREIGN KEY (base_id) REFERENCES bases(id) ON DELETE RESTRICT;

ALTER TABLE outside_ense_requests
    DROP CONSTRAINT IF EXISTS outside_ense_requests_requested_by_user_id_fkey;
ALTER TABLE outside_ense_requests
    ADD CONSTRAINT outside_ense_requests_requested_by_user_id_fkey
    FOREIGN KEY (requested_by_user_id) REFERENCES users(id) ON DELETE RESTRICT;

ALTER TABLE technician_route_history
    DROP CONSTRAINT IF EXISTS technician_route_history_technician_id_fkey;
ALTER TABLE technician_route_history
    ADD CONSTRAINT technician_route_history_technician_id_fkey
    FOREIGN KEY (technician_id) REFERENCES technicians(id) ON DELETE RESTRICT;

ALTER TABLE technician_daily_assignments
    DROP CONSTRAINT IF EXISTS technician_daily_assignments_technician_id_fkey;
ALTER TABLE technician_daily_assignments
    ADD CONSTRAINT technician_daily_assignments_technician_id_fkey
    FOREIGN KEY (technician_id) REFERENCES technicians(id) ON DELETE RESTRICT;

-- 4. Protección append-only sobre system_activity_logs:
--    - Bloquea DELETE y TRUNCATE siempre.
--    - Bloquea UPDATE de cualquier dato histórico/actor/payload/timestamp.
--    - Permite únicamente la desvinculación automática a NULL de (user_id, work_order_id, base_id)
--      originada por llaves foráneas ON DELETE SET NULL sin alterar ningún otro campo.
CREATE OR REPLACE FUNCTION fn_guard_system_activity_logs_immutable()
RETURNS TRIGGER AS $$
BEGIN
    IF TG_OP = 'DELETE' OR TG_OP = 'TRUNCATE' THEN
        RAISE EXCEPTION 'system_activity_logs es append-only: no se permite eliminar ni truncar registros de auditoría'
            USING ERRCODE = '42501';
    END IF;

    IF TG_OP = 'UPDATE' THEN
        IF (
            NEW.id,
            NEW.source_log_id,
            NEW.actor_username,
            NEW.actor_full_name,
            NEW.actor_role_name,
            NEW.module,
            NEW.action_type,
            NEW.title,
            NEW.details,
            NEW.customer_code,
            NEW.order_sequential,
            NEW.source_system,
            NEW.target_label,
            NEW.created_at,
            NEW.outcome,
            NEW.correlation_id,
            NEW.before_data,
            NEW.after_data
        ) IS DISTINCT FROM (
            OLD.id,
            OLD.source_log_id,
            OLD.actor_username,
            OLD.actor_full_name,
            OLD.actor_role_name,
            OLD.module,
            OLD.action_type,
            OLD.title,
            OLD.details,
            OLD.customer_code,
            OLD.order_sequential,
            OLD.source_system,
            OLD.target_label,
            OLD.created_at,
            OLD.outcome,
            OLD.correlation_id,
            OLD.before_data,
            OLD.after_data
        )
        OR (NEW.user_id IS DISTINCT FROM OLD.user_id AND NOT (OLD.user_id IS NOT NULL AND NEW.user_id IS NULL))
        OR (NEW.work_order_id IS DISTINCT FROM OLD.work_order_id AND NOT (OLD.work_order_id IS NOT NULL AND NEW.work_order_id IS NULL))
        OR (NEW.base_id IS DISTINCT FROM OLD.base_id AND NOT (OLD.base_id IS NOT NULL AND NEW.base_id IS NULL))
        THEN
            RAISE EXCEPTION 'system_activity_logs es inmutable: no se permite modificar registros de auditoría'
                USING ERRCODE = '42501';
        END IF;

        RETURN NEW;
    END IF;

    RETURN NULL;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_guard_system_activity_logs_immutable ON system_activity_logs;
CREATE TRIGGER trg_guard_system_activity_logs_immutable
    BEFORE UPDATE OR DELETE ON system_activity_logs
    FOR EACH ROW
    EXECUTE FUNCTION fn_guard_system_activity_logs_immutable();

DROP TRIGGER IF EXISTS trg_guard_system_activity_logs_truncate ON system_activity_logs;
CREATE TRIGGER trg_guard_system_activity_logs_truncate
    BEFORE TRUNCATE ON system_activity_logs
    FOR EACH STATEMENT
    EXECUTE FUNCTION fn_guard_system_activity_logs_immutable();
