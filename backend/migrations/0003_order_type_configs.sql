-- 0003_order_type_configs.sql
-- JANTRAR: Catálogo y filtros de tipos de orden para aislar operaciones de ENSE de cortes masivos/facturación

CREATE TABLE IF NOT EXISTS order_type_configs (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    name VARCHAR(150) UNIQUE NOT NULL,
    is_ense_applicable BOOLEAN NOT NULL DEFAULT TRUE,
    description TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- Semilla de tipos conocidos con clasificación ENSE / No ENSE
INSERT INTO order_type_configs (name, is_ense_applicable, description) VALUES
    ('TRASLADO INTERNO', TRUE, 'Reubicación interna de equipos u ONU en domicilio del cliente'),
    ('REPARACION DE INTERNET & CABLE', TRUE, 'Atención de fallas técnicas de señal, fibra o cable'),
    ('REPARACION', TRUE, 'Mantenimiento correctivo general de campo'),
    ('TRASLADO EXTERNO', TRUE, 'Mudanza de abonado hacia un nuevo domicilio o sector'),
    ('ADICIONAL', TRUE, 'Instalación de cajas HD o servicios técnicos agregados'),
    ('INSTALACION', TRUE, 'Instalación de nuevo abonado en planta externa'),
    ('REVISION TECNICA', TRUE, 'Inspección técnica o verificación de parámetros de señal'),
    ('CAMBIO DE EQUIPO', TRUE, 'Sustitución de ONU/Router/Caja por daño o actualización'),
    ('MANTENIMIENTO PREVENTIVO', TRUE, 'Trabajos programados de mantenimiento en red'),
    -- Tipos masivos ajenos a ENSE (Cortes de cobranzas, suspensiones por API o sistema financiero)
    ('CORTE POR MORA', FALSE, 'Corte administrativo masivo de cobranzas (No despachar a ENSE)'),
    ('CORTE POR PAGO', FALSE, 'Cortes automáticos por falta de pago (No despachar a ENSE)'),
    ('SUSPENSION', FALSE, 'Suspensión lógica de cuenta por sistema (No despachar a ENSE)'),
    ('SUSPENSION TEMPORAL', FALSE, 'Bloqueo temporal de abonado por sistema (No despachar a ENSE)'),
    ('DESCONEXION AUTOMATICA', FALSE, 'Baja lógica generada por API/Sistema (No despachar a ENSE)'),
    ('RECONEXION POR PAGO', FALSE, 'Reactivación automática tras pago (No despachar a ENSE)')
ON CONFLICT (name) DO NOTHING;

CREATE INDEX IF NOT EXISTS idx_order_type_applicable ON order_type_configs(is_ense_applicable);
