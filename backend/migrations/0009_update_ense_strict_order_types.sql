-- Migración 0009: Ajustar tipos de orden ENSE estrictamente según la matriz oficial de JIREH provista por MCT

-- 1. Primero, marcar todos los tipos de orden como NO aplicables a ENSE (Otro Depto)
UPDATE order_type_configs SET is_ense_applicable = false;

-- 2. Habilitar únicamente los 22 tipos oficiales de ENSE
UPDATE order_type_configs 
SET is_ense_applicable = true 
WHERE UPPER(TRIM(name)) IN (
    'INSTALACION',
    'RETIRO POR TRASLADO',
    'TRASLADO EXTERNO',
    'REPARACION DE INTERNET & CABLE',
    'REPARACION DE INTERNET',
    'REPARACION DE CABLE',
    'CAMBIO DE EQUIPO',
    'ADICIONAL',
    'RECUPERACION',
    'RETIRO INTERNET + CATV',
    'RETIRO SOLO INTERNET',
    'RETIRO CABLE',
    'REINSTALACION',
    'REPARACION CAJA DIGITAL',
    'CAMBIOS PARAMETROS ONU',
    'REPARACION - REVISION MINISTRA / NET TV',
    'REPARACION - REVISION IPTV ASTV / SMARTERS',
    'GARANTIA',
    'TRASLADO INTERNO',
    'REPARACION MINI UPS',
    'ADICIONAL REPETIDOR',
    'REPARACION DOMICILIARIA'
);

-- 3. Insertar o asegurar los tipos de "Otro Depto" que pudieran faltar
INSERT INTO order_type_configs (name, is_ense_applicable, description)
VALUES
    ('CAMBIO DE RED', false, 'Otro Depto'),
    ('CAMBIO DE ANCHO DE BANDA', false, 'Otro Depto'),
    ('CAMBIO DE CONTRASENA', false, 'Otro Depto'),
    ('OTROS', false, 'Otro Depto'),
    ('PRUEBA JIREH', false, 'Otro Depto'),
    ('CORTE EQUIPO', false, 'Otro Depto'),
    ('RECONEXION EQUIPO', false, 'Otro Depto'),
    ('SUSPENCION DE SERVICIOS TEMPORAL', false, 'Otro Depto'),
    ('REPARACION RED FTTH - ZONA 1', false, 'Otro Depto'),
    ('REPARACION RED FTTH - ZONA 2', false, 'Otro Depto'),
    ('REPARACION RED FTTH - ZONA 3', false, 'Otro Depto'),
    ('REPARACION HUBS', false, 'Otro Depto'),
    ('MANTENIMIENTO PREVENTIVO HUBS', false, 'Otro Depto'),
    ('MANTENIMIENTO CORRECTIVO HUBS', false, 'Otro Depto'),
    ('MANTENIMIENTO UPS HUBS', false, 'Otro Depto'),
    ('MANTENIMIENTO GENERADOR ELECTRICO', false, 'Otro Depto'),
    ('MANTENIMIENTO RED FTTH - ZONA 1', false, 'Otro Depto'),
    ('MANTENIMIENTO RED FTTH - ZONA 2', false, 'Otro Depto'),
    ('MANTENIMIENTO RED FTTH - ZONA 3', false, 'Otro Depto'),
    ('EXPANCION DE RED FTTH', false, 'Otro Depto'),
    ('ESTUDIO DE COBERTURA FTTH', false, 'Otro Depto'),
    ('NUEVO PROYECTO FTTH', false, 'Otro Depto'),
    ('RETIRO RED HFC', false, 'Otro Depto'),
    ('MAPEO DE RED FTTH', false, 'Otro Depto'),
    ('PATROCINIOS', false, 'Otro Depto'),
    ('AUDITORIA DE REDES', false, 'Otro Depto'),
    ('SABOTAJE/CORTE DE FIBRA', false, 'Otro Depto'),
    ('MANT. OTRA EMPRESA/ENEE', false, 'Otro Depto'),
    ('ACCIDENTE VEHICULAR', false, 'Otro Depto'),
    ('INCENDIO', false, 'Otro Depto'),
    ('ROEDOR', false, 'Otro Depto'),
    ('ATENUACIONES', false, 'Otro Depto'),
    ('HILO QUEBRADO', false, 'Otro Depto'),
    ('CAMBIO DE NAP/CIERRE', false, 'Otro Depto'),
    ('AUDITORÍA Y REORDENAMIENTO', false, 'Otro Depto'),
    ('CAMBIO DE PLC', false, 'Otro Depto'),
    ('CAMBIO DE POSTES PROPIOS', false, 'Otro Depto'),
    ('CERTIFICACIONES', false, 'Otro Depto'),
    ('LEVANTAMIENTO DE NAP/CIERRE/RESERVA', false, 'Otro Depto'),
    ('MANT. RUTA TRONCAL', false, 'Otro Depto'),
    ('MIGRACIÓN DE CLIENTES', false, 'Otro Depto'),
    ('AUDITORIA DE NAP', false, 'Otro Depto'),
    ('LEVANTAMIENTO PARA PLANO', false, 'Otro Depto'),
    ('RECUPERACIÓN DE MATERIALES', false, 'Otro Depto'),
    ('RECONEXION', false, 'Otro Depto')
ON CONFLICT (name) DO UPDATE SET is_ense_applicable = EXCLUDED.is_ense_applicable;
