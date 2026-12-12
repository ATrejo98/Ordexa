-- 0001_initial_schema.sql
-- JANTRAR: Esquema inicial de base de datos

-- Extensiones necesarias
CREATE EXTENSION IF NOT EXISTS "uuid-ossp";

-- 1. Catálogo de Bases Operativas
CREATE TABLE IF NOT EXISTS bases (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    code VARCHAR(50) UNIQUE NOT NULL,
    name VARCHAR(100) NOT NULL,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- Semilla de bases operativas según directrices funcionales
INSERT INTO bases (code, name) VALUES
    ('SPS', 'San Pedro Sula'),
    ('COF', 'Cofradía'),
    ('CHO', 'Choloma'),
    ('PTC', 'Puerto Cortés'),
    ('BIJ', 'Bijao')
ON CONFLICT (code) DO NOTHING;

-- 2. Catálogo de Contratistas / Empresas Técnicas
CREATE TABLE IF NOT EXISTS contractors (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    name VARCHAR(150) UNIQUE NOT NULL,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- Contratista interno por defecto
INSERT INTO contractors (name) VALUES
    ('Personal Interno Cablenet/Multicables')
ON CONFLICT (name) DO NOTHING;

-- 3. Roles del Sistema
CREATE TABLE IF NOT EXISTS roles (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    code VARCHAR(50) UNIQUE NOT NULL,
    name VARCHAR(100) NOT NULL,
    description TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

INSERT INTO roles (code, name, description) VALUES
    ('ADMIN', 'Administrador', 'Control total de la plataforma y catálogos'),
    ('GERENCIA_ENSE', 'Gerencia de ENSE', 'Visualización de indicadores gerenciales y reportes'),
    ('JEFATURA_ENSE', 'Jefatura de ENSE', 'Supervisión y control operacional'),
    ('SUPERVISOR_MCT', 'Supervisor de MCT', 'Supervisión de mesa de control y reprogramaciones'),
    ('AGENTE_MCT', 'Agente de MCT', 'Operación diaria: importación, programación y seguimiento'),
    ('CONSULTA', 'Usuario de Consulta', 'Acceso de solo lectura')
ON CONFLICT (code) DO NOTHING;

-- 4. Usuarios
CREATE TABLE IF NOT EXISTS users (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    username VARCHAR(100) UNIQUE NOT NULL,
    full_name VARCHAR(150) NOT NULL,
    email VARCHAR(150) UNIQUE,
    password_hash VARCHAR(255) NOT NULL,
    role_id UUID NOT NULL REFERENCES roles(id),
    base_id UUID REFERENCES bases(id),
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- 5. Catálogo de Situaciones de Seguimiento Operativo MCT
CREATE TABLE IF NOT EXISTS mct_tracking_statuses (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    code VARCHAR(50) UNIQUE NOT NULL,
    name VARCHAR(100) NOT NULL,
    color_hex VARCHAR(10) NOT NULL DEFAULT '#64748B',
    is_final BOOLEAN NOT NULL DEFAULT FALSE,
    sort_order INT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

INSERT INTO mct_tracking_statuses (code, name, color_hex, is_final, sort_order) VALUES
    ('POR_PROGRAMAR', 'Por Programar', '#F59E0B', FALSE, 10),
    ('PROGRAMADA', 'Programada', '#3B82F6', FALSE, 20),
    ('CLIENTE_CONTACTADO', 'Cliente Contactado', '#8B5CF6', FALSE, 30),
    ('EN_RUTA', 'En Ruta / Atención', '#06B6D4', FALSE, 40),
    ('IMPEDIMENTO', 'Impedimento / Sin Acceso', '#EF4444', FALSE, 50),
    ('REPROGRAMADA', 'Reprogramada', '#F97316', FALSE, 60),
    ('ATENCION_REPORTADA', 'Atención Reportada por Técnico', '#10B981', FALSE, 70),
    ('PENDIENTE_CIERRE_JIREH', 'Pendiente Cierre en JIREH', '#6366F1', FALSE, 80),
    ('CERRADA_CONFIRMADA', 'Cerrada y Confirmada', '#059669', TRUE, 90)
ON CONFLICT (code) DO NOTHING;

-- 6. Catálogo de Técnicos y Cuadrillas
CREATE TABLE IF NOT EXISTS technicians (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    code VARCHAR(50) UNIQUE,
    full_name VARCHAR(150) NOT NULL,
    base_id UUID NOT NULL REFERENCES bases(id),
    contractor_id UUID REFERENCES contractors(id),
    phone VARCHAR(50),
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- 7. Lotes de Importación (Historial de cargas JIREH / ISP)
CREATE TABLE IF NOT EXISTS import_batches (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    user_id UUID REFERENCES users(id),
    file_name VARCHAR(255) NOT NULL,
    source_system VARCHAR(50) NOT NULL DEFAULT 'JIREH',
    total_records INT NOT NULL DEFAULT 0,
    new_records INT NOT NULL DEFAULT 0,
    updated_records INT NOT NULL DEFAULT 0,
    error_count INT NOT NULL DEFAULT 0,
    status VARCHAR(50) NOT NULL DEFAULT 'COMPLETADO',
    details JSONB,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- 8. Órdenes de Trabajo (Entidad Central del Dominio)
CREATE TABLE IF NOT EXISTS work_orders (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    internal_number BIGSERIAL UNIQUE NOT NULL,
    
    -- Identificación en sistema de origen
    customer_code VARCHAR(100) NOT NULL,
    sequential VARCHAR(50),
    customer_name VARCHAR(255),
    phone_primary VARCHAR(50),
    phone_secondary VARCHAR(50),
    
    -- Ubicación
    base_id UUID NOT NULL REFERENCES bases(id),
    sector VARCHAR(100),
    colonia VARCHAR(150),
    address_detail TEXT,
    
    -- Clasificación de la orden
    order_type VARCHAR(100) NOT NULL,
    order_reason VARCHAR(150),
    origin_registered_at TIMESTAMPTZ,
    
    -- Datos Oficiales de Origen (JIREH / ISP)
    jireh_official_status VARCHAR(100),
    jireh_official_tech VARCHAR(150),
    jireh_completed_at TIMESTAMPTZ,
    
    -- Programación Operativa en JANTRAR
    scheduled_date DATE,
    scheduled_technician_id UUID REFERENCES technicians(id),
    
    -- Seguimiento Interno de MCT
    mct_status_id UUID REFERENCES mct_tracking_statuses(id),
    priority_level INT NOT NULL DEFAULT 3, -- 1=Urgente, 2=Alta, 3=Normal, 4=Baja
    
    -- Lote de actualización y auditoría
    last_import_batch_id UUID REFERENCES import_batches(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_wo_base ON work_orders(base_id);
CREATE INDEX IF NOT EXISTS idx_wo_scheduled_date ON work_orders(scheduled_date);
CREATE INDEX IF NOT EXISTS idx_wo_tech ON work_orders(scheduled_technician_id);
CREATE INDEX IF NOT EXISTS idx_wo_mct_status ON work_orders(mct_status_id);
CREATE INDEX IF NOT EXISTS idx_wo_customer_seq ON work_orders(customer_code, sequential);

-- 9. Referencias a Sistemas Externos (Desacoplamiento JIREH -> ISP)
CREATE TABLE IF NOT EXISTS external_order_references (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    work_order_id UUID NOT NULL REFERENCES work_orders(id) ON DELETE CASCADE,
    source_system VARCHAR(50) NOT NULL DEFAULT 'JIREH',
    external_customer_code VARCHAR(100) NOT NULL,
    external_sequential VARCHAR(50) NOT NULL,
    raw_payload JSONB,
    first_seen_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    last_seen_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT uq_external_ref UNIQUE(source_system, external_customer_code, external_sequential)
);

-- 10. Bitácora de Gestiones e Historial (Inmutable)
CREATE TABLE IF NOT EXISTS work_order_logs (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    work_order_id UUID NOT NULL REFERENCES work_orders(id) ON DELETE CASCADE,
    user_id UUID REFERENCES users(id),
    action_type VARCHAR(50) NOT NULL, -- 'GESTION_MCT', 'PROGRAMACION', 'CAMBIO_SITUACION', 'ACTUALIZACION_ORIGEN'
    title VARCHAR(150) NOT NULL,
    notes TEXT,
    previous_state JSONB,
    new_state JSONB,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_wologs_order ON work_order_logs(work_order_id, created_at DESC);
