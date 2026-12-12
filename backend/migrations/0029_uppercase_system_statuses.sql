-- Migración 0029: Asegurar nombres de estados base del sistema en mayúsculas
UPDATE jantrar_order_statuses SET name = 'ABIERTA' WHERE code = 'ABIERTA';
UPDATE jantrar_order_statuses SET name = 'EJECUTADA' WHERE code = 'EJECUTADA';
UPDATE jantrar_order_statuses SET name = 'ANULADA' WHERE code = 'ANULADA';
