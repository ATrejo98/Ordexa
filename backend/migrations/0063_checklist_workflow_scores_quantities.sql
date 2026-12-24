-- ORDEXA v63: Ciclo de vida formal de auditorías (EN_CURSO / FINALIZADA / REABIERTA),
-- solicitudes de reapertura por Jefatura/Gerencia, logs dedicados por inspección y control opcional de cantidades.

ALTER TABLE checklist_templates
    ADD COLUMN IF NOT EXISTS track_quantities BOOLEAN NOT NULL DEFAULT FALSE;

ALTER TABLE checklist_items
    ADD COLUMN IF NOT EXISTS expected_quantity INTEGER NOT NULL DEFAULT 1
    CHECK (expected_quantity BETWEEN 0 AND 9999);

ALTER TABLE checklist_inspections
    ADD COLUMN IF NOT EXISTS workflow_status VARCHAR(24) NOT NULL DEFAULT 'FINALIZADA'
        CHECK (workflow_status IN ('EN_CURSO', 'FINALIZADA', 'REABIERTA')),
    ADD COLUMN IF NOT EXISTS started_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    ADD COLUMN IF NOT EXISTS concluded_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS concluded_by UUID REFERENCES users(id) ON DELETE SET NULL,
    ADD COLUMN IF NOT EXISTS concluded_by_name VARCHAR(160),
    ADD COLUMN IF NOT EXISTS reopen_request_status VARCHAR(24)
        CHECK (reopen_request_status IS NULL OR reopen_request_status IN ('PENDIENTE', 'APROBADA', 'RECHAZADA')),
    ADD COLUMN IF NOT EXISTS reopen_requested_by UUID REFERENCES users(id) ON DELETE SET NULL,
    ADD COLUMN IF NOT EXISTS reopen_requested_by_name VARCHAR(160),
    ADD COLUMN IF NOT EXISTS reopen_requested_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS reopen_request_reason TEXT,
    ADD COLUMN IF NOT EXISTS reopen_reviewed_by UUID REFERENCES users(id) ON DELETE SET NULL,
    ADD COLUMN IF NOT EXISTS reopen_reviewed_by_name VARCHAR(160),
    ADD COLUMN IF NOT EXISTS reopen_reviewed_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS reopen_review_note TEXT;

UPDATE checklist_inspections
SET
    concluded_at = COALESCE(concluded_at, updated_at, created_at),
    concluded_by = COALESCE(concluded_by, inspector_user_id),
    concluded_by_name = COALESCE(concluded_by_name, inspector_name_snapshot)
WHERE workflow_status = 'FINALIZADA'
  AND concluded_at IS NULL;

ALTER TABLE checklist_inspection_answers
    ADD COLUMN IF NOT EXISTS expected_quantity INTEGER,
    ADD COLUMN IF NOT EXISTS actual_quantity INTEGER,
    ADD COLUMN IF NOT EXISTS quantity_diff INTEGER;

CREATE TABLE IF NOT EXISTS checklist_inspection_logs (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    inspection_id UUID NOT NULL REFERENCES checklist_inspections(id) ON DELETE CASCADE,
    action_type VARCHAR(40) NOT NULL,
    title VARCHAR(200) NOT NULL,
    details TEXT,
    actor_user_id UUID REFERENCES users(id) ON DELETE SET NULL,
    actor_name VARCHAR(160) NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_checklist_inspections_workflow
    ON checklist_inspections (workflow_status, reopen_request_status, inspection_date DESC);

CREATE INDEX IF NOT EXISTS idx_checklist_inspections_dedup_lookup
    ON checklist_inspections (technician_id, template_id, inspection_date)
    WHERE template_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_checklist_insp_logs_insp
    ON checklist_inspection_logs (inspection_id, created_at DESC);

-- Garantiza evento inicial en la bitácora de auditorías existentes previas a v63
INSERT INTO checklist_inspection_logs (
    inspection_id, action_type, title, details, actor_user_id, actor_name, created_at
)
SELECT
    ci.id,
    'AUDITORIA_CONCLUIDA',
    'Auditoría finalizada (registro previo)',
    ci.template_name_snapshot || ' · Puntaje registrado: ' || ROUND(ci.score_pct, 1)::TEXT || '%',
    ci.inspector_user_id,
    ci.inspector_name_snapshot,
    COALESCE(ci.concluded_at, ci.created_at)
FROM checklist_inspections ci
WHERE NOT EXISTS (
    SELECT 1 FROM checklist_inspection_logs l WHERE l.inspection_id = ci.id
);

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'jantrar_app') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE checklist_inspection_logs TO jantrar_app;
    END IF;
END $$;
