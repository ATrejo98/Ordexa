-- Migración 0010: Resetear catálogos de técnicos y empresas a 0 para inicialización limpia por el usuario

-- 1. Desvincular técnicos de prueba de cualquier orden de trabajo
UPDATE work_orders SET scheduled_technician_id = NULL;

-- 2. Limpiar técnicos de semilla
DELETE FROM technicians;

-- 3. Limpiar contratistas/empresas de semilla
DELETE FROM contractors;
