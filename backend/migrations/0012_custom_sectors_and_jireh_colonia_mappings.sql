-- Migración 0012: Catálogo de Sectores Personalizados y Vinculación de Colonias de JIREH
CREATE TABLE IF NOT EXISTS sectors (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name VARCHAR(150) NOT NULL UNIQUE,
    code VARCHAR(50),
    description TEXT,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMP WITH TIME ZONE DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMP WITH TIME ZONE DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS jireh_colonia_sectors (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    colonia_name VARCHAR(255) NOT NULL UNIQUE,
    sector_id UUID NOT NULL REFERENCES sectors(id) ON DELETE CASCADE,
    created_at TIMESTAMP WITH TIME ZONE DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMP WITH TIME ZONE DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_jcs_sector_id ON jireh_colonia_sectors(sector_id);
CREATE INDEX IF NOT EXISTS idx_jcs_colonia_name ON jireh_colonia_sectors(colonia_name);
CREATE INDEX IF NOT EXISTS idx_wo_colonia_upper ON work_orders(UPPER(TRIM(colonia)));
