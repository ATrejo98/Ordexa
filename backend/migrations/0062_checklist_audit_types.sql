-- ORDEXA: Catálogo dinámico de Tipos de Auditoría para Checklists (patrón Catálogos Maestros / sin datos pre-sembrados)

CREATE TABLE IF NOT EXISTS checklist_audit_types (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code VARCHAR(64) NOT NULL UNIQUE,
    name VARCHAR(100) NOT NULL UNIQUE,
    color VARCHAR(24) NOT NULL DEFAULT '#0080FF',
    description TEXT,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    sort_order INTEGER NOT NULL DEFAULT 50,
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    updated_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

ALTER TABLE checklist_templates
    ADD COLUMN IF NOT EXISTS audit_type_id UUID REFERENCES checklist_audit_types(id) ON DELETE SET NULL;

CREATE INDEX IF NOT EXISTS idx_checklist_templates_audit_type
    ON checklist_templates (audit_type_id);

CREATE INDEX IF NOT EXISTS idx_checklist_audit_types_sort
    ON checklist_audit_types (is_active DESC, sort_order ASC, name ASC);

-- Si la instancia aún conserva plantillas existentes con etiquetas previas, migra únicamente esas etiquetas usadas.
-- Si no existen plantillas (base limpia), no siembra registros predeterminados.
DO $$
DECLARE
    rec RECORD;
    v_audit_id UUID;
BEGIN
    IF EXISTS (SELECT 1 FROM checklist_templates) THEN
        FOR rec IN
            SELECT DISTINCT UPPER(BTRIM(category_tag)) AS tag
            FROM checklist_templates
            WHERE COALESCE(BTRIM(category_tag), '') <> ''
        LOOP
            INSERT INTO checklist_audit_types (code, name, color, sort_order)
            VALUES (
                LEFT(rec.tag, 64),
                CASE rec.tag
                    WHEN 'HERRAMIENTAS' THEN 'Herramientas'
                    WHEN 'EPP' THEN 'EPP y Seguridad'
                    WHEN 'VEHICULO' THEN 'Vehículo'
                    WHEN 'RUTINA' THEN 'Rutina en Campo'
                    WHEN 'GENERAL' THEN 'General'
                    ELSE LEFT(INITCAP(REPLACE(rec.tag, '_', ' ')), 100)
                END,
                CASE rec.tag
                    WHEN 'HERRAMIENTAS' THEN '#0080FF'
                    WHEN 'EPP' THEN '#10b981'
                    WHEN 'VEHICULO' THEN '#f59e0b'
                    WHEN 'RUTINA' THEN '#8b5cf6'
                    ELSE '#64748b'
                END,
                50
            )
            ON CONFLICT DO NOTHING;

            SELECT id INTO v_audit_id
            FROM checklist_audit_types
            WHERE code = LEFT(rec.tag, 64)
            LIMIT 1;

            IF v_audit_id IS NOT NULL THEN
                UPDATE checklist_templates
                SET audit_type_id = v_audit_id
                WHERE UPPER(BTRIM(category_tag)) = rec.tag
                  AND audit_type_id IS NULL;
            END IF;
        END LOOP;
    END IF;
END $$;

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'jantrar_app') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE checklist_audit_types TO jantrar_app;
    END IF;
END $$;
