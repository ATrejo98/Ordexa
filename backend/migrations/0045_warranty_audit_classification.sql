-- Auditoría real de Garantías vs. Causas Externas / Garantías Ocultas por Reincidencia
-- Permite clasificar órdenes basadas en categorías del catálogo JANTRAR:
--  - SIN_REVISAR: usa comportamiento nominal del catálogo JANTRAR
--  - CONFIRMADA: OT de categoría Garantía verificada como responsabilidad técnica / proveedor (exenta de cupo computable)
--  - NO_APLICA: OT creada como Garantía cuya causa fue ajena al proveedor (descontabilizada de garantías y sumada al técnico/proveedor)
--  - GARANTIA_OCULTA: OT creada como Reparación u otra categoría, detectada/confirmada como garantía real por trabajo previo deficiente (sumada a garantías y descontada de cupo computable)
--  - DESCARTADA_SOSPECHA: OT sospechosa por reincidencia revisada y validada como trabajo normal independiente

ALTER TABLE work_orders
  ADD COLUMN IF NOT EXISTS warranty_audit_status VARCHAR(40) NOT NULL DEFAULT 'SIN_REVISAR',
  ADD COLUMN IF NOT EXISTS warranty_audit_notes TEXT,
  ADD COLUMN IF NOT EXISTS warranty_audited_at TIMESTAMPTZ,
  ADD COLUMN IF NOT EXISTS warranty_audited_by UUID REFERENCES users(id) ON DELETE SET NULL;

DO $$
BEGIN
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint WHERE conname = 'chk_work_orders_warranty_audit_status'
  ) THEN
    ALTER TABLE work_orders
      ADD CONSTRAINT chk_work_orders_warranty_audit_status
      CHECK (warranty_audit_status IN ('SIN_REVISAR', 'CONFIRMADA', 'NO_APLICA', 'GARANTIA_OCULTA', 'DESCARTADA_SOSPECHA'));
  END IF;
END $$;

CREATE INDEX IF NOT EXISTS idx_work_orders_warranty_audit_status
  ON work_orders (warranty_audit_status)
  WHERE warranty_audit_status <> 'SIN_REVISAR';

-- Sincronizar registros históricos que ya fueron marcados en despacho como garantía exenta
UPDATE work_orders
SET warranty_audit_status = 'CONFIRMADA'
WHERE warranty_audit_status = 'SIN_REVISAR'
  AND counts_toward_quota = FALSE
  AND UPPER(TRIM(COALESCE(resolved_category, ''))) = 'GARANTIA_DE_SERVICIOS';

UPDATE work_orders
SET warranty_audit_status = 'GARANTIA_OCULTA'
WHERE warranty_audit_status = 'SIN_REVISAR'
  AND counts_toward_quota = FALSE
  AND UPPER(TRIM(COALESCE(resolved_category, ''))) <> 'GARANTIA_DE_SERVICIOS'
  AND UPPER(COALESCE(quota_exempt_reason, '')) LIKE '%GARANTIA%';

-- Actualizar trigger optimista de versión (0043) para incluir cambios de auditoría de garantía
CREATE OR REPLACE FUNCTION bump_work_order_version()
RETURNS TRIGGER AS $$
BEGIN
    IF (
        NEW.scheduled_technician_id IS DISTINCT FROM OLD.scheduled_technician_id
        OR NEW.scheduled_date IS DISTINCT FROM OLD.scheduled_date
        OR NEW.mct_status_id IS DISTINCT FROM OLD.mct_status_id
        OR NEW.priority_level IS DISTINCT FROM OLD.priority_level
        OR NEW.is_excluded_from_ense IS DISTINCT FROM OLD.is_excluded_from_ense
        OR NEW.exclusion_reason IS DISTINCT FROM OLD.exclusion_reason
        OR NEW.jireh_official_status IS DISTINCT FROM OLD.jireh_official_status
        OR NEW.jireh_official_tech IS DISTINCT FROM OLD.jireh_official_tech
        OR NEW.resolved_tab IS DISTINCT FROM OLD.resolved_tab
        OR NEW.counts_toward_quota IS DISTINCT FROM OLD.counts_toward_quota
        OR NEW.quota_exempt_reason IS DISTINCT FROM OLD.quota_exempt_reason
        OR NEW.warranty_audit_status IS DISTINCT FROM OLD.warranty_audit_status
    ) THEN
        NEW.version := COALESCE(OLD.version, 1) + 1;
        NEW.updated_at := CURRENT_TIMESTAMP;
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;
