-- ORDEXA v71: Trazabilidad de activación y desactivación de técnicos con observación obligatoria
ALTER TABLE technicians
    ADD COLUMN IF NOT EXISTS status_note VARCHAR(500),
    ADD COLUMN IF NOT EXISTS status_changed_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS status_changed_by UUID REFERENCES users(id) ON DELETE SET NULL,
    ADD COLUMN IF NOT EXISTS status_changed_by_name VARCHAR(150);
