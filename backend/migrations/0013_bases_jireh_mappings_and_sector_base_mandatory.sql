-- Migración 0013: Bases / Sucursales JIREH Mappings y Base Obligatoria en Sectores

-- 1. Columna jireh_sucursal en work_orders para almacenar la sucursal original de JIREH
ALTER TABLE work_orders ADD COLUMN IF NOT EXISTS jireh_sucursal TEXT;

-- Backfill jireh_sucursal de las órdenes existentes a partir del nombre de la base actual
UPDATE work_orders wo
SET jireh_sucursal = b.name
FROM bases b
WHERE b.id = wo.base_id AND (wo.jireh_sucursal IS NULL OR wo.jireh_sucursal = '');

-- 2. Tabla de mapeo de sucursales de JIREH a nuestras bases propias
CREATE TABLE IF NOT EXISTS jireh_base_mappings (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    jireh_branch_name VARCHAR(255) NOT NULL UNIQUE,
    base_id UUID NOT NULL REFERENCES bases(id) ON DELETE CASCADE,
    created_at TIMESTAMP WITH TIME ZONE DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMP WITH TIME ZONE DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_jbm_base_id ON jireh_base_mappings(base_id);
CREATE INDEX IF NOT EXISTS idx_jbm_branch_name ON jireh_base_mappings(jireh_branch_name);

-- 3. Semilla inicial de mapeo para las bases existentes
INSERT INTO jireh_base_mappings (jireh_branch_name, base_id)
SELECT UPPER(TRIM(name)), id FROM bases
ON CONFLICT (jireh_branch_name) DO NOTHING;

INSERT INTO jireh_base_mappings (jireh_branch_name, base_id)
SELECT UPPER(TRIM(code)), id FROM bases
ON CONFLICT (jireh_branch_name) DO NOTHING;

-- 4. Agregar base_id obligatoria a sectors
ALTER TABLE sectors ADD COLUMN IF NOT EXISTS base_id UUID REFERENCES bases(id) ON DELETE CASCADE;

-- Backfill base_id para los sectores existentes
UPDATE sectors
SET base_id = (SELECT id FROM bases WHERE code = 'COF' LIMIT 1)
WHERE name ILIKE '%COFRADIA%' AND base_id IS NULL;

UPDATE sectors
SET base_id = (SELECT id FROM bases WHERE code = 'SPS' LIMIT 1)
WHERE base_id IS NULL;

-- Establecer base_id NOT NULL en sectors
ALTER TABLE sectors ALTER COLUMN base_id SET NOT NULL;

CREATE INDEX IF NOT EXISTS idx_sectors_base_id ON sectors(base_id);
