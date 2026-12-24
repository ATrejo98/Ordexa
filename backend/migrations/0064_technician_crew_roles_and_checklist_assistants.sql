-- Roles operativos de técnicos (LÍDER vs AUXILIAR) y acompañantes de cuadrilla en Checklists

ALTER TABLE technicians
    ADD COLUMN IF NOT EXISTS crew_role VARCHAR(20) NOT NULL DEFAULT 'LIDER';

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint WHERE conname = 'chk_technicians_crew_role'
    ) THEN
        ALTER TABLE technicians
            ADD CONSTRAINT chk_technicians_crew_role CHECK (crew_role IN ('LIDER', 'AUXILIAR'));
    END IF;
END $$;

CREATE INDEX IF NOT EXISTS idx_technicians_crew_role_active
    ON technicians (crew_role, is_active);

-- Regla por plantilla para habilitar selección de auxiliares de cuadrilla (0..N)
ALTER TABLE checklist_templates
    ADD COLUMN IF NOT EXISTS allow_assistants BOOLEAN NOT NULL DEFAULT TRUE;

-- Acompañantes (auxiliares / cuadrilla) presentes en una inspección de checklist
CREATE TABLE IF NOT EXISTS checklist_inspection_assistants (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    inspection_id UUID NOT NULL REFERENCES checklist_inspections(id) ON DELETE CASCADE,
    technician_id UUID REFERENCES technicians(id) ON DELETE SET NULL,
    technician_name_snapshot VARCHAR(160) NOT NULL,
    crew_role_snapshot VARCHAR(20) NOT NULL DEFAULT 'AUXILIAR',
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE UNIQUE INDEX IF NOT EXISTS uq_checklist_insp_assistants_pair
    ON checklist_inspection_assistants (inspection_id, technician_id)
    WHERE technician_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_checklist_insp_assistants_insp
    ON checklist_inspection_assistants (inspection_id, created_at ASC);

CREATE INDEX IF NOT EXISTS idx_checklist_insp_assistants_tech
    ON checklist_inspection_assistants (technician_id)
    WHERE technician_id IS NOT NULL;

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'jantrar_app') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE checklist_inspection_assistants TO jantrar_app;
    END IF;
END $$;
