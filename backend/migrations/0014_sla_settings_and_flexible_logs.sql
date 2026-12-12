-- Migración 0014: Configuración de Umbrales SLA y Pestañas Activas

CREATE TABLE IF NOT EXISTS sla_threshold_settings (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    green_max_days INT NOT NULL DEFAULT 1,
    yellow_max_days INT NOT NULL DEFAULT 3,
    red_min_days INT NOT NULL DEFAULT 4,
    enabled_tabs TEXT[] NOT NULL DEFAULT ARRAY['pendientes', 'programadas'],
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- Insertar configuración inicial por defecto (0-1 Verde, 2-3 Amarillo, 4+ Rojo)
INSERT INTO sla_threshold_settings (id, green_max_days, yellow_max_days, red_min_days, enabled_tabs)
SELECT 'a0000000-0000-0000-0000-000000000001'::uuid, 1, 3, 4, ARRAY['pendientes', 'programadas']
WHERE NOT EXISTS (SELECT 1 FROM sla_threshold_settings);
