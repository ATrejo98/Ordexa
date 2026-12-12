-- Migración 0049: Corrección definitiva de unicidad por (source_system, customer_code, sequential)
-- Hallazgo AUD-DB-01:
-- La migración 0022 intentó retirar la restricción heredada de 0002 mediante
-- "DROP INDEX IF EXISTS idx_work_orders_code_seq;", dejando activa uq_wo_customer_seq UNIQUE (customer_code, sequential).
-- Esta migración corrige la estructura de forma compatible tanto con bases existentes como nuevas.

-- 1. Asegurar consistencia en sequential y default uniforme de source_system
UPDATE work_orders
SET sequential = '000000000'
WHERE sequential IS NULL OR TRIM(sequential) = '';

ALTER TABLE work_orders
    ALTER COLUMN sequential SET DEFAULT '000000000',
    ALTER COLUMN sequential SET NOT NULL;

ALTER TABLE work_orders
    ALTER COLUMN source_system SET DEFAULT 'JIREH_SPS';

-- 2. Retirar la restricción global heredada (sin sistema) que bloqueaba múltiples sistemas
ALTER TABLE work_orders
    DROP CONSTRAINT IF EXISTS uq_wo_customer_seq;

DROP INDEX IF EXISTS uq_wo_customer_seq;

-- 3. Formalizar la regla de unicidad por sistema origen como restricción nominal
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conrelid = 'work_orders'::regclass
          AND conname = 'uq_wo_system_customer_seq'
    ) THEN
        IF EXISTS (
            SELECT 1
            FROM pg_indexes
            WHERE schemaname = 'public'
              AND tablename = 'work_orders'
              AND indexname = 'idx_work_orders_system_code_seq'
        ) THEN
            ALTER TABLE work_orders
            ADD CONSTRAINT uq_wo_system_customer_seq
            UNIQUE USING INDEX idx_work_orders_system_code_seq;
        ELSE
            ALTER TABLE work_orders
            ADD CONSTRAINT uq_wo_system_customer_seq
            UNIQUE (source_system, customer_code, sequential);
        END IF;
    END IF;
END $$;
