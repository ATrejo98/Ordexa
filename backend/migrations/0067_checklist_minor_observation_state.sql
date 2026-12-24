-- ORDEXA v67: Agrega nivel intermedio 'minor' (Obs. leve = 80%) entre Cumple parcial (50%) y Cumple (100%)
-- Mantiene intactas las auditorías existentes y registra el conteo minor_count por inspección.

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
    CHECK (state IN ('pass', 'minor', 'obs', 'fail', 'na'));

ALTER TABLE checklist_inspections
    ADD COLUMN IF NOT EXISTS minor_count INTEGER NOT NULL DEFAULT 0;
