-- 0006_relax_column_lengths.sql
-- JANTRAR: Convertir columnas con longitud fija a TEXT para evitar desbordamientos
-- con cadenas de contactos múltiples, números de secuencia y detalles técnicos de JIREH.

ALTER TABLE work_orders
    ALTER COLUMN phone_primary TYPE TEXT,
    ALTER COLUMN phone_secondary TYPE TEXT,
    ALTER COLUMN identification TYPE TEXT,
    ALTER COLUMN sequential TYPE TEXT,
    ALTER COLUMN customer_name TYPE TEXT,
    ALTER COLUMN sector TYPE TEXT,
    ALTER COLUMN colonia TYPE TEXT,
    ALTER COLUMN order_type TYPE TEXT,
    ALTER COLUMN order_reason TYPE TEXT,
    ALTER COLUMN jireh_official_status TYPE TEXT,
    ALTER COLUMN jireh_official_tech TYPE TEXT,
    ALTER COLUMN nap TYPE TEXT,
    ALTER COLUMN poste TYPE TEXT;
