-- 0058_clean_initial_tenant_defaults.sql
-- Garantiza que toda instalación nueva/en blanco de ORDEXA inicie sin residuos de JIREH,
-- sucursales locales ni colas heredadas de una sola empresa, conservando intacta cualquier
-- instalación que ya tenga datos operativos o catálogos personalizados.
DO $$
DECLARE
    v_has_orders BOOLEAN;
    v_has_batches BOOLEAN;
    v_has_techs BOOLEAN;
    v_has_contractors BOOLEAN;
    v_has_sectors BOOLEAN;
    v_has_status_maps BOOLEAN;
    v_has_custom_systems BOOLEAN;
    v_has_custom_bases BOOLEAN;
    v_has_logos BOOLEAN;
BEGIN
    SELECT EXISTS (SELECT 1 FROM work_orders) INTO v_has_orders;
    SELECT EXISTS (SELECT 1 FROM import_batches) INTO v_has_batches;
    SELECT EXISTS (SELECT 1 FROM technicians) INTO v_has_techs;
    SELECT EXISTS (SELECT 1 FROM contractors) INTO v_has_contractors;
    SELECT EXISTS (SELECT 1 FROM sectors) INTO v_has_sectors;
    SELECT EXISTS (SELECT 1 FROM external_status_mappings) INTO v_has_status_maps;
    SELECT EXISTS (
        SELECT 1
        FROM external_systems
        WHERE id <> '00000000-0000-0000-0000-000000000001'::uuid
    ) INTO v_has_custom_systems;
    SELECT EXISTS (
        SELECT 1
        FROM bases
        WHERE code NOT IN ('SPS', 'COF', 'CHO', 'PTC', 'BIJ')
    ) INTO v_has_custom_bases;
    SELECT EXISTS (SELECT 1 FROM brand_logos) INTO v_has_logos;

    IF NOT v_has_orders
       AND NOT v_has_batches
       AND NOT v_has_techs
       AND NOT v_has_contractors
       AND NOT v_has_sectors
       AND NOT v_has_status_maps
       AND NOT v_has_custom_systems
       AND NOT v_has_custom_bases
       AND NOT v_has_logos
    THEN
        DELETE FROM jireh_colonia_sectors;
        DELETE FROM colonia_locations;
        DELETE FROM system_column_mappings
        WHERE system_id = '00000000-0000-0000-0000-000000000001'::uuid;
        DELETE FROM external_systems
        WHERE id = '00000000-0000-0000-0000-000000000001'::uuid;
        DELETE FROM jireh_base_mappings;
        DELETE FROM bases
        WHERE code IN ('SPS', 'COF', 'CHO', 'PTC', 'BIJ');
        DELETE FROM order_type_configs;
        DELETE FROM origin_admin_queue_patterns
        WHERE pattern IN ('MCT CNB', 'MONITOREO CNB', 'COORDINACION ENSE');
        DELETE FROM mct_tracking_statuses
        WHERE code = 'PENDIENTE_CIERRE_JIREH';

        UPDATE roles
        SET name = 'Gerencia General',
            description = 'Dirección operativa y control total de módulos, usuarios, sedes e integraciones.',
            department = 'Dirección Operativa',
            company_scope = 'Operación Global'
        WHERE code = 'GERENCIA_ENSE';

        UPDATE roles
        SET name = 'Jefatura de Operaciones',
            description = 'Jefatura operativa y supervisión directa de despacho, programación y control de órdenes.',
            department = 'Operaciones',
            company_scope = 'Operación Global'
        WHERE code = 'JEFATURA_ENSE';

        UPDATE roles
        SET name = 'Supervisor Operativo',
            description = 'Supervisión de despachadores y monitoreo en campo, alertas y reprogramaciones en las bases asignadas.',
            department = 'Centro de Control',
            company_scope = 'Operación'
        WHERE code = 'SUPERVISOR_MCT';

        UPDATE roles
        SET name = 'Operador de Despacho',
            description = 'Operación diaria en Centro de Control: programación, seguimiento y bitácoras en las bases permitidas.',
            department = 'Centro de Control',
            company_scope = 'Operación'
        WHERE code = 'OFICIAL_MCT';
    END IF;
END $$;
