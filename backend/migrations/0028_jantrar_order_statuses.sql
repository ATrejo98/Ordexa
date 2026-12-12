-- Migración 0028: Catálogo de Estados de Orden en JANTRAR y Homologación Multisistema
-- Desacoplamiento definitivo de etiquetas MCT (opcionales) y vinculación de estados a pestañas

-- 1. Crear tabla de Estados de Orden oficiales de JANTRAR
CREATE TABLE IF NOT EXISTS jantrar_order_statuses (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code VARCHAR(50) UNIQUE NOT NULL,
    name VARCHAR(100) NOT NULL,
    color_hex VARCHAR(20) NOT NULL DEFAULT '#3B82F6',
    target_tab VARCHAR(50) NOT NULL CHECK (target_tab IN ('ABIERTA', 'EJECUTADA', 'ANULADA')),
    description TEXT,
    is_system BOOLEAN NOT NULL DEFAULT false,
    sort_order INT NOT NULL DEFAULT 10,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- 2. Insertar estados base iniciales de JANTRAR
INSERT INTO jantrar_order_statuses (code, name, color_hex, target_tab, description, is_system, sort_order)
VALUES 
    ('ABIERTA', 'Abierta', '#F59E0B', 'ABIERTA', 'Órdenes en gestión activa pendientes de ejecución', true, 10),
    ('EJECUTADA', 'OT Ejecutada', '#10B981', 'EJECUTADA', 'Órdenes concluidas y liquidadas en campo', true, 20),
    ('ANULADA', 'Anulada', '#EF4444', 'ANULADA', 'Órdenes canceladas o desestimadas por el sistema de origen', true, 30)
ON CONFLICT (code) DO NOTHING;

-- 3. Agregar jantrar_status_id a external_status_mappings
ALTER TABLE external_status_mappings 
ADD COLUMN IF NOT EXISTS jantrar_status_id UUID REFERENCES jantrar_order_statuses(id) ON DELETE SET NULL;

-- 4. Vincular los estados externos existentes con los estados JANTRAR correspondientes
UPDATE external_status_mappings esm
SET jantrar_status_id = jos.id
FROM jantrar_order_statuses jos
WHERE (
    (esm.operational_category = 'ABIERTA' AND jos.code = 'ABIERTA') OR
    (esm.operational_category = 'EJECUTADA' AND jos.code = 'EJECUTADA') OR
    (esm.operational_category = 'ANULADA' AND jos.code = 'ANULADA')
)
AND esm.jantrar_status_id IS NULL;

-- 5. Limpiar todas las etiquetas MCT de las órdenes de trabajo existentes (hacerlas 100% opcionales)
UPDATE work_orders SET mct_status_id = NULL;
