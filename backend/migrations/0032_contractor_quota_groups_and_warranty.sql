-- Bolsas / Grupos Operativos de Capacidad por Empresa (p. ej. Instalaciones=5, Todo en Uno=7)
-- y soporte de Garantías exentas condicionales según responsabilidad del proveedor.

ALTER TABLE contractors
  ADD COLUMN IF NOT EXISTS warranty_category_codes TEXT[] NOT NULL DEFAULT '{}';

CREATE TABLE IF NOT EXISTS contractor_quota_groups (
  id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
  contractor_id UUID NOT NULL REFERENCES contractors(id) ON DELETE CASCADE,
  code VARCHAR(80) NOT NULL,
  name VARCHAR(150) NOT NULL,
  daily_max_orders INTEGER NOT NULL CHECK (daily_max_orders > 0),
  category_codes TEXT[] NOT NULL DEFAULT '{}',
  is_catch_all BOOLEAN NOT NULL DEFAULT FALSE,
  sort_order INTEGER NOT NULL DEFAULT 0,
  created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
  updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
  UNIQUE (contractor_id, code)
);

CREATE INDEX IF NOT EXISTS idx_contractor_quota_groups_contractor
  ON contractor_quota_groups (contractor_id, sort_order);

ALTER TABLE work_orders
  ADD COLUMN IF NOT EXISTS counts_toward_quota BOOLEAN NOT NULL DEFAULT TRUE,
  ADD COLUMN IF NOT EXISTS quota_exempt_reason VARCHAR(80);

ALTER TABLE technician_route_history
  ADD COLUMN IF NOT EXISTS counts_toward_quota BOOLEAN NOT NULL DEFAULT TRUE,
  ADD COLUMN IF NOT EXISTS quota_exempt_reason VARCHAR(80);

-- Semilla contractual para Optical Prescision si existe en catálogo:
-- Grupo 1: Instalaciones (5/día) -> INSTALACION, REINSTALACION
-- Grupo 2: Todo en Uno (7/día, Catch-All para Reparación, Retiro, Adición, Traslado y resto)
-- Garantía (GARANTIA_DE_SERVICIOS) marcada como exenta si es atribuible al proveedor.
UPDATE contractors
SET allow_mixed_categories = FALSE,
    allow_mct_exceptions = TRUE,
    warranty_category_codes = ARRAY['GARANTIA_DE_SERVICIOS']
WHERE UPPER(TRIM(name)) LIKE 'OPTICAL%';

INSERT INTO contractor_quota_groups (
  contractor_id, code, name, daily_max_orders, category_codes, is_catch_all, sort_order
)
SELECT
  c.id,
  g.code,
  g.name,
  g.daily_max_orders,
  g.category_codes,
  g.is_catch_all,
  g.sort_order
FROM contractors c
CROSS JOIN (
  VALUES
    ('INSTALACIONES', 'Instalaciones y Reinstalaciones', 5, ARRAY['INSTALACION', 'REINSTALACION']::text[], FALSE, 1),
    ('TODO_EN_UNO', 'Todo en Uno (Reparaciones, Retiros, Adiciones)', 7, ARRAY['REPARACION', 'DESCONEXION_POR_RETIRO', 'ADICION', 'TRASLADO']::text[], TRUE, 2)
) AS g(code, name, daily_max_orders, category_codes, is_catch_all, sort_order)
WHERE UPPER(TRIM(c.name)) LIKE 'OPTICAL%'
ON CONFLICT (contractor_id, code) DO NOTHING;

-- Migrar registros históricos existentes que quedaron con código individual (ej. INSTALACION o REPARACION)
-- hacia el código del grupo en empresas que tienen grupos configurados, preservando integridad.
UPDATE technician_daily_assignments tda
SET assigned_category_code = qg.code
FROM technicians t
JOIN contractor_quota_groups qg ON qg.contractor_id = t.contractor_id
WHERE t.id = tda.technician_id
  AND tda.assigned_category_code IS NOT NULL
  AND UPPER(TRIM(tda.assigned_category_code)) = ANY(qg.category_codes)
  AND UPPER(TRIM(tda.assigned_category_code)) <> qg.code;
