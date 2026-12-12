-- Migración 0015: Claridad de terminología en estados MCT
-- 1. Actualizar 'PROGRAMADA' a 'Asignada a Técnico' para evitar confusión con fechas reprogramadas
UPDATE mct_tracking_statuses
SET name = 'Asignada a Técnico'
WHERE code = 'PROGRAMADA';

-- 2. Actualizar 'REPROGRAMADA' a 'Reprogramada por Cliente' con color violeta distintivo
UPDATE mct_tracking_statuses
SET name = 'Reprogramada por Cliente',
    color_hex = '#8B5CF6'
WHERE code = 'REPROGRAMADA';
