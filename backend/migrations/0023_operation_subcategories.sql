-- Migración 0023: Catálogo dinámico de subclasificaciones operativas para labores / tipos de orden

CREATE TABLE IF NOT EXISTS operation_subcategories (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    code VARCHAR(50) UNIQUE NOT NULL,
    name VARCHAR(100) NOT NULL,
    color VARCHAR(50) NOT NULL DEFAULT '#0080FF',
    description TEXT,
    created_at TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- Índices de consulta rápida
CREATE INDEX IF NOT EXISTS idx_operation_subcategories_code ON operation_subcategories(code);

-- Semilla inicial con las categorías existentes
INSERT INTO operation_subcategories (code, name, color, description)
VALUES 
    ('INSTALACION', 'Instalación', '#0080FF', 'Nuevos servicios y altas operativas de clientes'),
    ('REPARACION', 'Reparación', '#F59E0B', 'Atención de fallas técnicas, averías y cortes de servicio'),
    ('ADICION', 'Adición', '#8B5CF6', 'Ampliaciones de paquetes, equipos adicionales y servicios extras'),
    ('TRASLADO', 'Traslado', '#06B6D4', 'Cambios de domicilio y reubicación de servicios'),
    ('RETIRO', 'Retiro', '#F43F5E', 'Desconexiones, recuperaciones y bajas de servicio'),
    ('OTRO', 'Otro', '#64748B', 'Labores administrativas y misceláneas sin clasificación específica')
ON CONFLICT (code) DO NOTHING;
