-- Migración 0016: Corrección de tildes en nombres de estados MCT
UPDATE mct_tracking_statuses SET name = 'Asignada a Técnico' WHERE code = 'PROGRAMADA';
UPDATE mct_tracking_statuses SET name = 'En Ruta / Atención' WHERE code = 'EN_RUTA';
UPDATE mct_tracking_statuses SET name = 'Atención Reportada por Técnico' WHERE code = 'ATENCION_REPORTADA';
UPDATE mct_tracking_statuses SET name = 'Reprogramada por Cliente' WHERE code = 'REPROGRAMADA';
