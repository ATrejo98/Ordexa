-- 0008_remove_sectorization_and_enhance_companies.sql
-- JANTRAR: Eliminar tablas de sectorización previa y enriquecer catálogo de empresas/proveedores

-- 1. Eliminar tablas de sectorización previa para reiniciar cuando se diseñe la nueva implementación
DROP TABLE IF EXISTS neighborhood_sectors CASCADE;
DROP TABLE IF EXISTS sector_adjacencies CASCADE;

-- Limpiar sectorización en work_orders a NULL
UPDATE work_orders SET sectorization = NULL;

-- 2. Asegurar empresas / proveedores de ejemplo
INSERT INTO contractors (name, is_active)
VALUES 
    ('Personal Interno Cablenet/Multicables', TRUE),
    ('Contratista ENSE - Grupo A', TRUE),
    ('Proveedor Externo de Servicios', TRUE)
ON CONFLICT (name) DO UPDATE SET is_active = TRUE;
