-- Amplía el límite máximo de fotografías por plantilla de checklist (0..30)
-- para soportar auditorías con múltiples ítems de fotografía obligatoria individual.

DO $$
DECLARE
    r RECORD;
BEGIN
    FOR r IN
        SELECT conname
        FROM pg_constraint
        WHERE conrelid = 'checklist_templates'::regclass
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%max_photos%'
    LOOP
        EXECUTE format('ALTER TABLE checklist_templates DROP CONSTRAINT %I', r.conname);
    END LOOP;

    ALTER TABLE checklist_templates
        ADD CONSTRAINT chk_checklist_templates_max_photos
        CHECK (max_photos BETWEEN 0 AND 30);
END $$;
