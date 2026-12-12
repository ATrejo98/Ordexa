-- Migración 0030: Historial diario de ruta por técnico
-- Registra cada asignación diaria (técnico + OT + fecha) de forma independiente al estado actual
-- para medir productividad real (Ejecutadas vs OTs que anduvo en ruta), diferenciando gestión real
-- (ej. Cliente no responde / Reprogramada) de correcciones administrativas.

CREATE TABLE IF NOT EXISTS technician_route_history (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    work_order_id UUID NOT NULL REFERENCES work_orders(id) ON DELETE CASCADE,
    technician_id UUID NOT NULL REFERENCES technicians(id) ON DELETE CASCADE,
    route_date DATE NOT NULL,
    outcome VARCHAR(30) NOT NULL DEFAULT 'ASSIGNED',
    mct_status_id UUID REFERENCES mct_tracking_statuses(id) ON DELETE SET NULL,
    mct_label_snapshot VARCHAR(120),
    notes TEXT,
    is_valid BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT uq_tech_route_day UNIQUE(work_order_id, technician_id, route_date)
);

CREATE INDEX IF NOT EXISTS idx_trh_date_tech ON technician_route_history(route_date, technician_id) WHERE is_valid = TRUE;
CREATE INDEX IF NOT EXISTS idx_trh_wo ON technician_route_history(work_order_id);

-- Backfill inicial para órdenes actualmente programadas con técnico y fecha
INSERT INTO technician_route_history (
    work_order_id, technician_id, route_date, outcome, mct_status_id, mct_label_snapshot, is_valid
)
SELECT
    wo.id,
    wo.scheduled_technician_id,
    wo.scheduled_date,
    'ASSIGNED',
    wo.mct_status_id,
    ms.name,
    TRUE
FROM work_orders wo
LEFT JOIN mct_tracking_statuses ms ON ms.id = wo.mct_status_id
WHERE wo.scheduled_technician_id IS NOT NULL
  AND wo.scheduled_date IS NOT NULL
  AND NOT wo.is_excluded_from_ense
ON CONFLICT (work_order_id, technician_id, route_date) DO NOTHING;
