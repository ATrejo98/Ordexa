-- Reglas contractuales por Empresa / Proveedor, topes diarios por subclasificación JANTRAR
-- y registro diario de turno operativo / justificación por baja demanda en Dashboard Estadístico.

ALTER TABLE contractors
  ADD COLUMN IF NOT EXISTS allow_mixed_categories BOOLEAN NOT NULL DEFAULT TRUE,
  ADD COLUMN IF NOT EXISTS allow_mct_exceptions BOOLEAN NOT NULL DEFAULT TRUE,
  ADD COLUMN IF NOT EXISTS default_daily_limit INTEGER;

ALTER TABLE technicians
  ADD COLUMN IF NOT EXISTS default_category_code VARCHAR(100);

CREATE TABLE IF NOT EXISTS contractor_category_limits (
  id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
  contractor_id UUID NOT NULL REFERENCES contractors(id) ON DELETE CASCADE,
  category_code VARCHAR(100) NOT NULL,
  daily_max_orders INTEGER NOT NULL CHECK (daily_max_orders > 0),
  created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
  updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
  UNIQUE (contractor_id, category_code)
);

CREATE INDEX IF NOT EXISTS idx_contractor_category_limits_contractor
  ON contractor_category_limits (contractor_id);

CREATE TABLE IF NOT EXISTS technician_daily_assignments (
  id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
  technician_id UUID NOT NULL REFERENCES technicians(id) ON DELETE CASCADE,
  work_date DATE NOT NULL,
  assigned_category_code VARCHAR(100),
  role_source VARCHAR(30) NOT NULL DEFAULT 'AUTO_FIRST_ORDER',
  adjusted_quota INTEGER CHECK (adjusted_quota IS NULL OR adjusted_quota >= 0),
  shortage_justified BOOLEAN NOT NULL DEFAULT FALSE,
  shortage_justification_note TEXT,
  justified_at TIMESTAMPTZ,
  created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
  updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
  UNIQUE (technician_id, work_date)
);

CREATE INDEX IF NOT EXISTS idx_tech_daily_assign_tech_date
  ON technician_daily_assignments (technician_id, work_date);

-- Configuración contractual inicial para Optical Prescision si existe en el catálogo
UPDATE contractors
SET allow_mixed_categories = FALSE,
    allow_mct_exceptions = TRUE
WHERE UPPER(TRIM(name)) LIKE 'OPTICAL%';

INSERT INTO contractor_category_limits (contractor_id, category_code, daily_max_orders)
SELECT c.id, v.category_code, v.daily_max_orders
FROM contractors c
CROSS JOIN (
  VALUES
    ('INSTALACION', 5),
    ('REPARACION', 7)
) AS v(category_code, daily_max_orders)
WHERE UPPER(TRIM(c.name)) LIKE 'OPTICAL%'
ON CONFLICT (contractor_id, category_code) DO NOTHING;

-- Backfill seguro de turnos diarios existentes desde historial de ruta válido / programación activa
-- Solo cuando un técnico tuvo órdenes de una única subclasificación conocida en esa fecha
WITH tech_day_cats AS (
  SELECT
    trh.technician_id,
    trh.route_date AS work_date,
    UPPER(TRIM(otc.operation_category)) AS cat_code
  FROM technician_route_history trh
  JOIN work_orders wo ON wo.id = trh.work_order_id
  LEFT JOIN order_type_configs otc ON UPPER(TRIM(otc.name)) = UPPER(TRIM(wo.order_type))
  WHERE trh.is_valid = TRUE
    AND otc.operation_category IS NOT NULL
    AND TRIM(otc.operation_category) <> ''
),
dominant_cats AS (
  SELECT
    technician_id,
    work_date,
    MIN(cat_code) AS chosen_cat,
    COUNT(DISTINCT cat_code) AS cat_count
  FROM tech_day_cats
  GROUP BY technician_id, work_date
)
INSERT INTO technician_daily_assignments (technician_id, work_date, assigned_category_code, role_source)
SELECT
  technician_id,
  work_date,
  CASE WHEN cat_count = 1 THEN chosen_cat ELSE NULL END,
  'AUTO_FIRST_ORDER'
FROM dominant_cats
ON CONFLICT (technician_id, work_date) DO NOTHING;
