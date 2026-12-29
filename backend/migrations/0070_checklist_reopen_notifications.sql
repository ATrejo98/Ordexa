-- ORDEXA v70: Seguimiento de lectura de resoluciones de reapertura de checklists
ALTER TABLE checklist_inspections
    ADD COLUMN IF NOT EXISTS reopen_requester_seen_at TIMESTAMPTZ;

CREATE INDEX IF NOT EXISTS idx_checklist_insp_reopen_unseen_requester
    ON checklist_inspections (reopen_requested_by, reopen_reviewed_at DESC)
    WHERE reopen_request_status IN ('APROBADA', 'RECHAZADA')
      AND reopen_requester_seen_at IS NULL;

CREATE OR REPLACE FUNCTION fn_bump_checklist_inspection_version()
RETURNS TRIGGER AS $$
BEGIN
    IF NOT (
        OLD.reopen_requester_seen_at IS NULL
        AND NEW.reopen_requester_seen_at IS NOT NULL
        AND (to_jsonb(NEW) - 'updated_at' - 'reopen_requester_seen_at')
            IS NOT DISTINCT FROM (to_jsonb(OLD) - 'updated_at' - 'reopen_requester_seen_at')
    ) THEN
        NEW.version := COALESCE(OLD.version, 1) + 1;
    END IF;
    NEW.updated_at := CURRENT_TIMESTAMP;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;
