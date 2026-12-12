-- Migración 0052: Fortalecimiento de Auditoría del Sistema (AUD-SEC-15) y Rendimiento de Bitácora
-- Conserva 100% de los registros históricos sin alterar migraciones previas.
-- Recomendación operativa de producción: ejecutar la aplicación con un rol PostgreSQL de privilegios mínimos
-- (SELECT, INSERT sobre system_activity_logs, sin UPDATE ni DELETE) separado del rol de migraciones.

ALTER TABLE system_activity_logs
    ADD COLUMN IF NOT EXISTS outcome VARCHAR(20) NOT NULL DEFAULT 'SUCCESS',
    ADD COLUMN IF NOT EXISTS correlation_id VARCHAR(64),
    ADD COLUMN IF NOT EXISTS before_data JSONB,
    ADD COLUMN IF NOT EXISTS after_data JSONB;

CREATE INDEX IF NOT EXISTS idx_sys_logs_action_created
    ON system_activity_logs(action_type, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_sys_logs_outcome_created
    ON system_activity_logs(outcome, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_sys_logs_corr_id
    ON system_activity_logs(correlation_id)
    WHERE correlation_id IS NOT NULL;
