-- Migración 0041: Bitácora Global de Actividad por Agentes y Permiso Modular can_view_activity_logs

CREATE TABLE IF NOT EXISTS system_activity_logs (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    source_log_id UUID UNIQUE,
    user_id UUID REFERENCES users(id) ON DELETE SET NULL,
    actor_username VARCHAR(80),
    actor_full_name VARCHAR(150),
    actor_role_name VARCHAR(120),
    module VARCHAR(40) NOT NULL,
    action_type VARCHAR(60) NOT NULL,
    title VARCHAR(200) NOT NULL,
    details TEXT,
    work_order_id UUID REFERENCES work_orders(id) ON DELETE SET NULL,
    customer_code VARCHAR(100),
    order_sequential VARCHAR(50),
    base_id UUID REFERENCES bases(id) ON DELETE SET NULL,
    source_system VARCHAR(50),
    target_label VARCHAR(200),
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_sys_logs_created_at
    ON system_activity_logs(created_at DESC);

CREATE INDEX IF NOT EXISTS idx_sys_logs_user_created
    ON system_activity_logs(user_id, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_sys_logs_module_created
    ON system_activity_logs(module, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_sys_logs_base_created
    ON system_activity_logs(base_id, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_sys_logs_wo
    ON system_activity_logs(work_order_id, created_at DESC)
    WHERE work_order_id IS NOT NULL;

CREATE OR REPLACE FUNCTION fn_classify_wolog_module(p_action VARCHAR)
RETURNS VARCHAR AS $$
BEGIN
    IF p_action IN (
        'TRASLADO_FUERA_ENSE',
        'REINCORPORACION_ENSE',
        'EXCLUSION_IMPORT',
        'SOLICITUD_FUERA_ENSE',
        'RECHAZO_FUERA_ENSE',
        'CANCELACION_SOLICITUD_FUERA_ENSE'
    ) THEN
        RETURN 'FUERA_ENSE';
    ELSIF p_action IN (
        'IMPORTACION_INGRESO',
        'IMPORTACION_ESTADO',
        'IMPORTACION_TECNICO'
    ) THEN
        RETURN 'IMPORTACION';
    ELSE
        RETURN 'ORDENES';
    END IF;
END;
$$ LANGUAGE plpgsql IMMUTABLE;

CREATE OR REPLACE FUNCTION fn_mirror_work_order_log_to_system_logs()
RETURNS TRIGGER AS $$
DECLARE
    v_username VARCHAR(80);
    v_full_name VARCHAR(150);
    v_role_name VARCHAR(120);
    v_customer_code VARCHAR(100);
    v_seq VARCHAR(50);
    v_customer_name VARCHAR(200);
    v_base_id UUID;
    v_source_system VARCHAR(50);
BEGIN
    IF NEW.user_id IS NOT NULL THEN
        SELECT u.username, u.full_name, r.name
        INTO v_username, v_full_name, v_role_name
        FROM users u
        LEFT JOIN roles r ON r.id = u.role_id
        WHERE u.id = NEW.user_id;
    END IF;

    SELECT wo.customer_code, wo.sequential, wo.customer_name, wo.base_id, wo.source_system
    INTO v_customer_code, v_seq, v_customer_name, v_base_id, v_source_system
    FROM work_orders wo
    WHERE wo.id = NEW.work_order_id;

    INSERT INTO system_activity_logs (
        source_log_id,
        user_id,
        actor_username,
        actor_full_name,
        actor_role_name,
        module,
        action_type,
        title,
        details,
        work_order_id,
        customer_code,
        order_sequential,
        base_id,
        source_system,
        target_label,
        created_at
    )
    VALUES (
        NEW.id,
        NEW.user_id,
        v_username,
        COALESCE(v_full_name, 'Sistema JANTRAR'),
        v_role_name,
        fn_classify_wolog_module(NEW.action_type),
        NEW.action_type,
        NEW.title,
        NEW.notes,
        NEW.work_order_id,
        v_customer_code,
        v_seq,
        v_base_id,
        v_source_system,
        v_customer_name,
        NEW.created_at
    )
    ON CONFLICT (source_log_id) DO NOTHING;

    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_mirror_work_order_log ON work_order_logs;
CREATE TRIGGER trg_mirror_work_order_log
    AFTER INSERT ON work_order_logs
    FOR EACH ROW
    EXECUTE FUNCTION fn_mirror_work_order_log_to_system_logs();

-- Backfill histórico de bitácoras de órdenes existentes
INSERT INTO system_activity_logs (
    source_log_id,
    user_id,
    actor_username,
    actor_full_name,
    actor_role_name,
    module,
    action_type,
    title,
    details,
    work_order_id,
    customer_code,
    order_sequential,
    base_id,
    source_system,
    target_label,
    created_at
)
SELECT
    l.id,
    l.user_id,
    u.username,
    COALESCE(u.full_name, 'Sistema JANTRAR'),
    r.name,
    fn_classify_wolog_module(l.action_type),
    l.action_type,
    l.title,
    l.notes,
    l.work_order_id,
    wo.customer_code,
    wo.sequential,
    wo.base_id,
    wo.source_system,
    wo.customer_name,
    l.created_at
FROM work_order_logs l
LEFT JOIN users u ON u.id = l.user_id
LEFT JOIN roles r ON r.id = u.role_id
LEFT JOIN work_orders wo ON wo.id = l.work_order_id
ON CONFLICT (source_log_id) DO NOTHING;

-- Backfill histórico de lotes de importación existentes
INSERT INTO system_activity_logs (
    source_log_id,
    user_id,
    actor_username,
    actor_full_name,
    actor_role_name,
    module,
    action_type,
    title,
    details,
    source_system,
    target_label,
    created_at
)
SELECT
    ib.id,
    ib.user_id,
    u.username,
    COALESCE(u.full_name, 'Sistema JANTRAR'),
    r.name,
    'IMPORTACION',
    'IMPORTACION_LOTE',
    'Importación de Archivo (' || ib.source_system || ')',
    'Archivo: ' || ib.file_name || ' · Total: ' || ib.total_records || ' | Nuevas: ' || ib.new_records || ' | Actualizadas: ' || ib.updated_records || ' | Errores: ' || ib.error_count,
    ib.source_system,
    ib.file_name,
    ib.created_at
FROM import_batches ib
LEFT JOIN users u ON u.id = ib.user_id
LEFT JOIN roles r ON r.id = u.role_id
ON CONFLICT (source_log_id) DO NOTHING;

-- Sembrar permiso modular can_view_activity_logs sin sobrescribir configuraciones existentes
UPDATE roles
SET permissions = jsonb_set(
    COALESCE(permissions, '{}'::jsonb),
    '{can_view_activity_logs}',
    to_jsonb(hierarchy_rank >= 80),
    TRUE
)
WHERE NOT (COALESCE(permissions, '{}'::jsonb) ? 'can_view_activity_logs');
