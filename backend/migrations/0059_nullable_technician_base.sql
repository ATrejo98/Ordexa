-- 0059_nullable_technician_base.sql
-- Permite desvincular un técnico de campo de su base operativa (base_id NULL)
-- para facilitar su reasignación o la limpieza/eliminación de bases sin perder historial.

ALTER TABLE technicians
    ALTER COLUMN base_id DROP NOT NULL;
