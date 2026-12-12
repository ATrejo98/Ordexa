-- Migración 0033: Geometría GeoJSON / Colores para Sectores y Coordenadas de Colonias para Mapa Cobertura
ALTER TABLE sectors
    ADD COLUMN IF NOT EXISTS color_hex VARCHAR(20) NOT NULL DEFAULT '#0080FF',
    ADD COLUMN IF NOT EXISTS fill_opacity DOUBLE PRECISION NOT NULL DEFAULT 0.35,
    ADD COLUMN IF NOT EXISTS polygon_geojson JSONB;

CREATE TABLE IF NOT EXISTS colonia_locations (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    colonia_name VARCHAR(255) NOT NULL UNIQUE,
    base_id UUID REFERENCES bases(id) ON DELETE SET NULL,
    latitude DOUBLE PRECISION NOT NULL,
    longitude DOUBLE PRECISION NOT NULL,
    source VARCHAR(50) NOT NULL DEFAULT 'MANUAL',
    created_at TIMESTAMP WITH TIME ZONE DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMP WITH TIME ZONE DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_colonia_locations_name ON colonia_locations(colonia_name);
CREATE INDEX IF NOT EXISTS idx_colonia_locations_base ON colonia_locations(base_id);
