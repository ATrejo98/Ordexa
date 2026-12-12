-- Migración 0017: Soporte para trasladar y excluir órdenes que no corresponden a ENSE
ALTER TABLE work_orders 
ADD COLUMN IF NOT EXISTS is_excluded_from_ense BOOLEAN NOT NULL DEFAULT FALSE,
ADD COLUMN IF NOT EXISTS exclusion_reason TEXT,
ADD COLUMN IF NOT EXISTS excluded_at TIMESTAMPTZ;

CREATE INDEX IF NOT EXISTS idx_work_orders_is_excluded_from_ense ON work_orders(is_excluded_from_ense);
