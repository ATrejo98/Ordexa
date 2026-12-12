-- Migración 0022: Clave única compuesta por (source_system, customer_code, sequential)
-- Esto permite que diferentes sistemas externos (JIREH, ISP, etc.) puedan coexistir sin colisionar
-- incluso si comparten códigos numéricos similares.

DROP INDEX IF EXISTS idx_work_orders_code_seq;

CREATE UNIQUE INDEX IF NOT EXISTS idx_work_orders_system_code_seq 
ON work_orders(source_system, customer_code, sequential);

-- Asegurar índice de búsqueda rápida por sistema de origen
CREATE INDEX IF NOT EXISTS idx_work_orders_source_system 
ON work_orders(source_system);
