-- Oleada 3 / Obs 1.2: Separar permiso de solo consulta (can_view_governance) y administración global (can_manage_governance).
-- Mantiene los privilegios actuales exclusivos de GERENCIA_ENSE (hierarchy_rank >= 100) sin conceder nuevos permisos a roles existentes.

UPDATE roles
SET permissions = permissions || '{"can_manage_governance": true}'::jsonb,
    updated_at = CURRENT_TIMESTAMP
WHERE hierarchy_rank >= 100
  AND COALESCE((permissions->>'can_view_governance')::boolean, FALSE) = TRUE
  AND NOT (permissions ? 'can_manage_governance');

UPDATE roles
SET permissions = permissions || '{"can_manage_governance": false}'::jsonb,
    updated_at = CURRENT_TIMESTAMP
WHERE NOT (permissions ? 'can_manage_governance');
