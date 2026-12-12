-- 0005_technicians_and_details.sql
-- JANTRAR: Semilla inicial de técnicos de ENSE y campos adicionales para la ficha detallada

-- 1. Agregar campos enriquecidos para la Ficha Técnica de la OT (si no existen)
ALTER TABLE work_orders
ADD COLUMN IF NOT EXISTS identification VARCHAR(50),
ADD COLUMN IF NOT EXISTS equipment_details TEXT,
ADD COLUMN IF NOT EXISTS nap VARCHAR(100),
ADD COLUMN IF NOT EXISTS poste VARCHAR(100),
ADD COLUMN IF NOT EXISTS origin_notes TEXT;

-- 2. Poblar técnicos identificados en la operación de ENSE
DO $$
DECLARE
    v_sps_id UUID;
    v_contractor_id UUID;
BEGIN
    SELECT id INTO v_sps_id FROM bases WHERE code = 'SPS' LIMIT 1;
    SELECT id INTO v_contractor_id FROM contractors WHERE name ILIKE '%Personal Interno%' LIMIT 1;

    IF v_sps_id IS NOT NULL AND v_contractor_id IS NOT NULL THEN
        INSERT INTO technicians (code, full_name, base_id, contractor_id, is_active) VALUES
            ('TEC-001', 'BENEDITH EDEN NATHSON EDUARDO', v_sps_id, v_contractor_id, TRUE),
            ('TEC-002', 'MENDEZ GOMEZ BRAYAN OMAR', v_sps_id, v_contractor_id, TRUE),
            ('TEC-003', 'SANCHEZ RIVERA JONATHAN DAVID', v_sps_id, v_contractor_id, TRUE),
            ('TEC-004', 'NARVAEZ GUARDADO ALLAN JOSE', v_sps_id, v_contractor_id, TRUE),
            ('TEC-005', 'ARAUZ BRIONES AUGUSTO RENE', v_sps_id, v_contractor_id, TRUE),
            ('TEC-006', 'CASTILLO HERNANDEZ CRISTHIAN EDUARDO', v_sps_id, v_contractor_id, TRUE),
            ('TEC-007', 'MARTINEZ SANCHEZ EBER JOEL', v_sps_id, v_contractor_id, TRUE),
            ('TEC-008', 'LOPEZ PERDOMO JORGE ALBERTO', v_sps_id, v_contractor_id, TRUE),
            ('TEC-009', 'SALGUERO TEJADA ANDERSON EMANUEL', v_sps_id, v_contractor_id, TRUE),
            ('TEC-010', 'HERRERA HERNANDEZ LUIS FERNANDO', v_sps_id, v_contractor_id, TRUE),
            ('TEC-011', 'PAZ BUESO DAUBRIN YEXEL', v_sps_id, v_contractor_id, TRUE)
        ON CONFLICT (code) DO UPDATE SET
            full_name = EXCLUDED.full_name,
            is_active = TRUE;
    END IF;
END $$;
