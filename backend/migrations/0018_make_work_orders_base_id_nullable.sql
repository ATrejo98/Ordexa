-- Migración 0018: Permitir base_id nullable en work_orders para órdenes sin base vinculada
ALTER TABLE work_orders ALTER COLUMN base_id DROP NOT NULL;
