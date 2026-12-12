-- ============================================================================
-- MIGRACION 0036: ALERTAS PREVENTIVAS MCT (REPROGRAMACIONES) Y PRIORIDADES
-- Totalmente aditiva, cero perdida de datos.
-- ============================================================================

-- 1. Configuracion de alertas preventivas para reprogramaciones en sla_threshold_settings
ALTER TABLE sla_threshold_settings
    ADD COLUMN IF NOT EXISTS reprogram_alert_enabled BOOLEAN NOT NULL DEFAULT TRUE,
    ADD COLUMN IF NOT EXISTS reprogram_alert_time VARCHAR(5) NOT NULL DEFAULT '14:30',
    ADD COLUMN IF NOT EXISTS reprogram_reminder_minutes INT NOT NULL DEFAULT 40,
    ADD COLUMN IF NOT EXISTS reprogram_sound_enabled BOOLEAN NOT NULL DEFAULT TRUE;

-- 2. Catalogo administrable de niveles de prioridad (alineado con work_orders.priority_level 1..4)
CREATE TABLE IF NOT EXISTS priority_configs (
    level SMALLINT PRIMARY KEY CHECK (level BETWEEN 1 AND 4),
    code VARCHAR(30) UNIQUE NOT NULL,
    name VARCHAR(80) NOT NULL,
    color_hex VARCHAR(10) NOT NULL DEFAULT '#64748B',
    sort_order INT NOT NULL DEFAULT 10,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

INSERT INTO priority_configs (level, code, name, color_hex, sort_order) VALUES
    (1, 'URGENTE', 'Urgente', '#EF4444', 10),
    (2, 'ALTA', 'Alta', '#F59E0B', 20),
    (3, 'NORMAL', 'Normal', '#64748B', 30),
    (4, 'BAJA', 'Baja', '#0EA5E9', 40)
ON CONFLICT (level) DO NOTHING;

-- 3. Indices parciales para consultar alertas de reprogramacion y prioridades en < 1 ms
CREATE INDEX IF NOT EXISTS idx_wo_active_priority
    ON work_orders (priority_level, order_date)
    WHERE NOT is_excluded_from_ense AND resolved_tab = 'ABIERTA' AND priority_level <= 2;

CREATE INDEX IF NOT EXISTS idx_wo_reprogram_alert
    ON work_orders (scheduled_date, mct_status_id)
    WHERE NOT is_excluded_from_ense AND resolved_tab = 'ABIERTA';

CREATE INDEX IF NOT EXISTS idx_wologs_reschedule_title
    ON work_order_logs (work_order_id)
    WHERE title = 'Reprogramación de Fecha';

ANALYZE work_orders;
ANALYZE sla_threshold_settings;
ANALYZE priority_configs;
