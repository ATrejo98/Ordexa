-- ORDEXA v69: Control de ausencias en Checklists
-- 1. Interruptor por plantilla: allow_absent_zero (ej. Presentación Personal / Orden y Limpieza = TRUE; Herramientas = FALSE)
-- 2. Soporte de resultado 'AUSENTE' (0%) y estado de ítem 'absent' sin exigir fotos/cantidades cuando el técnico evaluado faltó
-- 3. Registro de asistencia por auxiliar en cuadrilla (PRESENTE / AUSENTE + motivo opcional)

ALTER TABLE checklist_templates
    ADD COLUMN IF NOT EXISTS allow_absent_zero BOOLEAN NOT NULL DEFAULT FALSE;

ALTER TABLE checklist_inspections
    ADD COLUMN IF NOT EXISTS allow_absent_zero_snapshot BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN IF NOT EXISTS is_absent BOOLEAN NOT NULL DEFAULT FALSE;

DO $$
DECLARE
    c_name TEXT;
BEGIN
    SELECT con.conname INTO c_name
    FROM pg_constraint con
    JOIN pg_class rel ON rel.oid = con.conrelid
    WHERE rel.relname = 'checklist_inspections'
      AND con.contype = 'c'
      AND pg_get_constraintdef(con.oid) ILIKE '%result_status%';

    IF c_name IS NOT NULL THEN
        EXECUTE format('ALTER TABLE checklist_inspections DROP CONSTRAINT %I', c_name);
    END IF;
END $$;

ALTER TABLE checklist_inspections
    ADD CONSTRAINT checklist_inspections_result_status_check
    CHECK (result_status IN ('APROBADO', 'APROBADO_OBS', 'BAJO_META', 'REPROBADO_CRITICO', 'AUSENTE'));

DO $$
DECLARE
    c_name TEXT;
BEGIN
    SELECT con.conname INTO c_name
    FROM pg_constraint con
    JOIN pg_class rel ON rel.oid = con.conrelid
    WHERE rel.relname = 'checklist_inspection_answers'
      AND con.contype = 'c'
      AND pg_get_constraintdef(con.oid) ILIKE '%state%';

    IF c_name IS NOT NULL THEN
        EXECUTE format('ALTER TABLE checklist_inspection_answers DROP CONSTRAINT %I', c_name);
    END IF;
END $$;

ALTER TABLE checklist_inspection_answers
    ADD CONSTRAINT checklist_inspection_answers_state_check
    CHECK (state IN ('pass', 'minor', 'obs', 'fail', 'na', 'absent'));

ALTER TABLE checklist_inspection_assistants
    ADD COLUMN IF NOT EXISTS attendance_status VARCHAR(16) NOT NULL DEFAULT 'PRESENTE',
    ADD COLUMN IF NOT EXISTS absence_note VARCHAR(250);

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint WHERE conname = 'chk_checklist_insp_assistants_attendance'
    ) THEN
        ALTER TABLE checklist_inspection_assistants
            ADD CONSTRAINT chk_checklist_insp_assistants_attendance
            CHECK (attendance_status IN ('PRESENTE', 'AUSENTE'));
    END IF;
END $$;
