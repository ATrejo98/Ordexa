-- Oleada 2 / Obs 1.6: Blindar invariantes de normalización sobre la clave compuesta única (source_system, customer_code, sequential)
-- Garantiza que no puedan insertarse filas con espacios sin recortar, cadenas vacías o minúsculas inconsistentes en source_system
-- para evadir uq_wo_system_customer_seq incluso mediante SQL directo.

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conrelid = 'work_orders'::regclass
          AND conname = 'chk_work_orders_source_system_normalized'
    ) THEN
        ALTER TABLE work_orders
            ADD CONSTRAINT chk_work_orders_source_system_normalized
            CHECK (
                TRIM(BOTH FROM source_system) <> ''
                AND source_system::text = UPPER(TRIM(BOTH FROM source_system))
            );
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conrelid = 'work_orders'::regclass
          AND conname = 'chk_work_orders_customer_code_normalized'
    ) THEN
        ALTER TABLE work_orders
            ADD CONSTRAINT chk_work_orders_customer_code_normalized
            CHECK (
                TRIM(BOTH FROM customer_code) <> ''
                AND customer_code::text = TRIM(BOTH FROM customer_code)
            );
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conrelid = 'work_orders'::regclass
          AND conname = 'chk_work_orders_sequential_normalized'
    ) THEN
        ALTER TABLE work_orders
            ADD CONSTRAINT chk_work_orders_sequential_normalized
            CHECK (
                TRIM(BOTH FROM sequential) <> ''
                AND sequential = TRIM(BOTH FROM sequential)
            );
    END IF;
END $$;
