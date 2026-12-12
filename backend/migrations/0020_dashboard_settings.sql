-- Migración 0020: Configuración de Dashboard y analítica
CREATE TABLE IF NOT EXISTS dashboard_settings (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    default_top_limit INT NOT NULL DEFAULT 10,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

INSERT INTO dashboard_settings (id, default_top_limit)
SELECT 'b0000000-0000-0000-0000-000000000001'::uuid, 10
WHERE NOT EXISTS (SELECT 1 FROM dashboard_settings);
