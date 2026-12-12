-- Migración 0011: Tabla de mapeo y vinculación entre técnicos de JIREH y técnicos del catálogo propio de JANTRAR
CREATE TABLE IF NOT EXISTS jireh_technician_mappings (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    jireh_tech_name VARCHAR(255) NOT NULL UNIQUE,
    technician_id UUID NOT NULL REFERENCES technicians(id) ON DELETE CASCADE,
    created_at TIMESTAMP WITH TIME ZONE DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMP WITH TIME ZONE DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_jtm_tech_id ON jireh_technician_mappings(technician_id);
CREATE INDEX IF NOT EXISTS idx_jtm_jireh_name ON jireh_technician_mappings(jireh_tech_name);
