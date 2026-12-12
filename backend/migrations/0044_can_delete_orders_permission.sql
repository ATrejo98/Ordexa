-- Separar el permiso de eliminación permanente de OTs (solo Gerencia por defecto)
-- del permiso operativo de trasladar/reincorporar Fuera de ENSE (Supervisor / Jefatura).

UPDATE roles
SET permissions = jsonb_set(
    COALESCE(permissions, '{}'::jsonb),
    '{can_delete_orders}',
    CASE WHEN hierarchy_rank >= 100 THEN 'true'::jsonb ELSE 'false'::jsonb END,
    TRUE
)
WHERE NOT (COALESCE(permissions, '{}'::jsonb) ? 'can_delete_orders');
