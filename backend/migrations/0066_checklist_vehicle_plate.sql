-- Placa / Vehículo opcional por inspección de checklist (ficha imprimible y control en campo)
ALTER TABLE checklist_inspections
    ADD COLUMN IF NOT EXISTS vehicle_plate VARCHAR(80);
