-- 0002_jireh_selected_columns.sql
-- JANTRAR: Columnas seleccionadas para ingestión de JIREH y clave única de sincronización

ALTER TABLE work_orders
ADD COLUMN IF NOT EXISTS plan_name TEXT,
ADD COLUMN IF NOT EXISTS origin_visit_date DATE;

-- Clave única para permitir sincronización e inserción idempotente (UPSERT)
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint WHERE conname = 'uq_wo_customer_seq'
    ) THEN
        ALTER TABLE work_orders ADD CONSTRAINT uq_wo_customer_seq UNIQUE (customer_code, sequential);
    END IF;
END $$;
