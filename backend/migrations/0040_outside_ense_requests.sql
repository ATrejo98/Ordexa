-- Migración 0040: Flujo de Solicitudes y Aprobación para Traslado Fuera de Área ENSE

CREATE TABLE IF NOT EXISTS outside_ense_requests (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    batch_id UUID NOT NULL,
    work_order_id UUID NOT NULL REFERENCES work_orders(id) ON DELETE CASCADE,
    requested_by_user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    request_reason TEXT NOT NULL,
    status VARCHAR(20) NOT NULL DEFAULT 'PENDING'
        CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED', 'CANCELLED')),
    reviewed_by_user_id UUID REFERENCES users(id) ON DELETE SET NULL,
    review_note TEXT,
    reviewed_at TIMESTAMPTZ,
    requester_seen_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- Evita solicitudes duplicadas activas sobre la misma OT mientras siga pendiente
CREATE UNIQUE INDEX IF NOT EXISTS idx_outside_ense_req_unique_pending_order
    ON outside_ense_requests(work_order_id)
    WHERE status = 'PENDING';

CREATE INDEX IF NOT EXISTS idx_outside_ense_req_status_created
    ON outside_ense_requests(status, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_outside_ense_req_requester_unseen
    ON outside_ense_requests(requested_by_user_id, status)
    WHERE requester_seen_at IS NULL AND status IN ('APPROVED', 'REJECTED');
