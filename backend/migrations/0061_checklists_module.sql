-- 0061_checklists_module.sql
-- Módulo integral de Checklists e Inspecciones de Técnicos (Herramientas, Vehículos, EPP, Rutinas)
-- Incluye plantillas configurables, categorías, ítems con puntaje e indicadores críticos,
-- inspecciones ejecutadas en campo y anexos fotográficos comprimidos en BD.

CREATE TABLE IF NOT EXISTS checklist_templates (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code VARCHAR(64) NOT NULL UNIQUE,
    name VARCHAR(120) NOT NULL,
    category_tag VARCHAR(60) NOT NULL DEFAULT 'GENERAL',
    description TEXT,
    pass_score_pct INTEGER NOT NULL DEFAULT 85 CHECK (pass_score_pct BETWEEN 1 AND 100),
    max_photos INTEGER NOT NULL DEFAULT 6 CHECK (max_photos BETWEEN 0 AND 12),
    allow_na BOOLEAN NOT NULL DEFAULT TRUE,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_by UUID REFERENCES users(id) ON DELETE SET NULL,
    updated_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS checklist_categories (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    template_id UUID NOT NULL REFERENCES checklist_templates(id) ON DELETE CASCADE,
    name VARCHAR(120) NOT NULL,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS checklist_items (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    template_id UUID NOT NULL REFERENCES checklist_templates(id) ON DELETE CASCADE,
    category_id UUID NOT NULL REFERENCES checklist_categories(id) ON DELETE CASCADE,
    label VARCHAR(220) NOT NULL,
    points INTEGER NOT NULL DEFAULT 10 CHECK (points BETWEEN 1 AND 1000),
    is_critical BOOLEAN NOT NULL DEFAULT FALSE,
    require_photo BOOLEAN NOT NULL DEFAULT FALSE,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS checklist_inspections (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    template_id UUID REFERENCES checklist_templates(id) ON DELETE SET NULL,
    template_name_snapshot VARCHAR(120) NOT NULL,
    template_category_tag VARCHAR(60) NOT NULL DEFAULT 'GENERAL',
    pass_score_snapshot INTEGER NOT NULL DEFAULT 85,
    technician_id UUID NOT NULL REFERENCES technicians(id) ON DELETE CASCADE,
    technician_name_snapshot VARCHAR(160) NOT NULL,
    base_id UUID REFERENCES bases(id) ON DELETE SET NULL,
    base_name_snapshot VARCHAR(120),
    contractor_id UUID REFERENCES contractors(id) ON DELETE SET NULL,
    contractor_name_snapshot VARCHAR(160),
    inspector_user_id UUID REFERENCES users(id) ON DELETE SET NULL,
    inspector_name_snapshot VARCHAR(160) NOT NULL,
    inspection_date DATE NOT NULL DEFAULT CURRENT_DATE,
    earned_points INTEGER NOT NULL DEFAULT 0,
    max_points INTEGER NOT NULL DEFAULT 0,
    score_pct NUMERIC(5,2) NOT NULL DEFAULT 100.00,
    result_status VARCHAR(32) NOT NULL CHECK (result_status IN ('APROBADO', 'APROBADO_OBS', 'BAJO_META', 'REPROBADO_CRITICO')),
    critical_failed_count INTEGER NOT NULL DEFAULT 0,
    obs_count INTEGER NOT NULL DEFAULT 0,
    fail_count INTEGER NOT NULL DEFAULT 0,
    pass_count INTEGER NOT NULL DEFAULT 0,
    na_count INTEGER NOT NULL DEFAULT 0,
    general_notes TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE IF NOT EXISTS checklist_inspection_answers (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    inspection_id UUID NOT NULL REFERENCES checklist_inspections(id) ON DELETE CASCADE,
    category_name VARCHAR(120) NOT NULL,
    item_id UUID REFERENCES checklist_items(id) ON DELETE SET NULL,
    item_label VARCHAR(220) NOT NULL,
    points_possible INTEGER NOT NULL DEFAULT 0,
    points_earned NUMERIC(8,2) NOT NULL DEFAULT 0,
    is_critical BOOLEAN NOT NULL DEFAULT FALSE,
    require_photo BOOLEAN NOT NULL DEFAULT FALSE,
    state VARCHAR(16) NOT NULL CHECK (state IN ('pass', 'obs', 'fail', 'na')),
    note TEXT,
    sort_order INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS checklist_attachments (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    inspection_id UUID NOT NULL REFERENCES checklist_inspections(id) ON DELETE CASCADE,
    item_id UUID REFERENCES checklist_items(id) ON DELETE SET NULL,
    caption VARCHAR(160),
    mime_type VARCHAR(32) NOT NULL CHECK (mime_type IN ('image/webp', 'image/jpeg', 'image/png')),
    width_px INTEGER NOT NULL CHECK (width_px > 0 AND width_px <= 4096),
    height_px INTEGER NOT NULL CHECK (height_px > 0 AND height_px <= 4096),
    file_size_bytes INTEGER NOT NULL CHECK (file_size_bytes > 0 AND file_size_bytes <= 1572864),
    original_size_bytes INTEGER,
    sha256_hex VARCHAR(64) NOT NULL,
    image_data BYTEA NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_checklist_templates_sort
    ON checklist_templates (is_active DESC, sort_order ASC, name ASC);
CREATE INDEX IF NOT EXISTS idx_checklist_categories_tpl
    ON checklist_categories (template_id, sort_order ASC, created_at ASC);
CREATE INDEX IF NOT EXISTS idx_checklist_items_tpl_cat
    ON checklist_items (template_id, category_id, sort_order ASC, created_at ASC);
CREATE INDEX IF NOT EXISTS idx_checklist_inspections_date
    ON checklist_inspections (inspection_date DESC, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_checklist_inspections_tech
    ON checklist_inspections (technician_id, inspection_date DESC);
CREATE INDEX IF NOT EXISTS idx_checklist_inspections_base
    ON checklist_inspections (base_id, inspection_date DESC);
CREATE INDEX IF NOT EXISTS idx_checklist_answers_insp
    ON checklist_inspection_answers (inspection_id, sort_order ASC);
CREATE INDEX IF NOT EXISTS idx_checklist_attachments_insp
    ON checklist_attachments (inspection_id, created_at ASC);

-- Semilla inicial limpia de 3 plantillas versátiles editables (solo si la tabla está vacía)
DO $$
DECLARE
    tpl_tools UUID := gen_random_uuid();
    tpl_epp   UUID := gen_random_uuid();
    tpl_veh   UUID := gen_random_uuid();
    cat_id    UUID;
BEGIN
    IF NOT EXISTS (SELECT 1 FROM checklist_templates) THEN
        -- 1. Herramientas de Fibra
        INSERT INTO checklist_templates (id, code, name, category_tag, description, pass_score_pct, max_photos, allow_na, sort_order)
        VALUES (
            tpl_tools,
            'HERRAMIENTAS_FIBRA',
            'Herramientas de Fibra y Medición',
            'HERRAMIENTAS',
            'Verificación periódica de equipo de empalme, medición óptica y herramienta manual del técnico.',
            85,
            6,
            TRUE,
            10
        );

        cat_id := gen_random_uuid();
        INSERT INTO checklist_categories (id, template_id, name, sort_order)
        VALUES (cat_id, tpl_tools, 'Empalme y Medición Óptica', 10);
        INSERT INTO checklist_items (template_id, category_id, label, points, is_critical, require_photo, sort_order) VALUES
            (tpl_tools, cat_id, 'Fusionadora calibrada, batería cargada y electrodos limpios', 25, TRUE, TRUE, 10),
            (tpl_tools, cat_id, 'Medidor de potencia óptica (OPM) y lápiz láser VFL operativos', 20, FALSE, FALSE, 20),
            (tpl_tools, cat_id, 'Cortadora de precisión (cleaver) con corte limpio', 15, FALSE, FALSE, 30);

        cat_id := gen_random_uuid();
        INSERT INTO checklist_categories (id, template_id, name, sort_order)
        VALUES (cat_id, tpl_tools, 'Herramienta Manual y Limpieza', 20);
        INSERT INTO checklist_items (template_id, category_id, label, points, is_critical, require_photo, sort_order) VALUES
            (tpl_tools, cat_id, 'Peladora drop/buffer, pinzas y destornilladores aislados completos', 20, FALSE, FALSE, 10),
            (tpl_tools, cat_id, 'Alcohol isopropílico, paños y limpiador de conectores One-Click', 20, FALSE, FALSE, 20);

        -- 2. Supervisión EPP y Rutina en Campo
        INSERT INTO checklist_templates (id, code, name, category_tag, description, pass_score_pct, max_photos, allow_na, sort_order)
        VALUES (
            tpl_epp,
            'SUPERVISION_EPP_CAMPO',
            'Supervisión EPP y Rutina en Campo',
            'EPP',
            'Auditoría presencial de seguridad en poste/escalera, presentación y señalización en sitio.',
            90,
            6,
            TRUE,
            20
        );

        cat_id := gen_random_uuid();
        INSERT INTO checklist_categories (id, template_id, name, sort_order)
        VALUES (cat_id, tpl_epp, 'Equipo de Protección Personal (EPP)', 10);
        INSERT INTO checklist_items (template_id, category_id, label, points, is_critical, require_photo, sort_order) VALUES
            (tpl_epp, cat_id, 'Casco dieléctrico y barbiquejo correctamente abrochado', 30, TRUE, TRUE, 10),
            (tpl_epp, cat_id, 'Arnés de cuerpo completo con eslinga / línea de vida en trabajos en altura', 30, TRUE, TRUE, 20),
            (tpl_epp, cat_id, 'Guantes dieléctricos, gafas de seguridad y chaleco reflectivo', 20, FALSE, FALSE, 30);

        cat_id := gen_random_uuid();
        INSERT INTO checklist_categories (id, template_id, name, sort_order)
        VALUES (cat_id, tpl_epp, 'Señalización y Atención en Campo', 20);
        INSERT INTO checklist_items (template_id, category_id, label, points, is_critical, require_photo, sort_order) VALUES
            (tpl_epp, cat_id, 'Conos reflectivos delimitando escalera y zona de trabajo', 20, FALSE, FALSE, 10);

        -- 3. Revisión Semanal de Vehículo
        INSERT INTO checklist_templates (id, code, name, category_tag, description, pass_score_pct, max_photos, allow_na, sort_order)
        VALUES (
            tpl_veh,
            'REVISION_VEHICULO',
            'Revisión Semanal de Vehículo y Escalera',
            'VEHICULO',
            'Control preventivo de unidad asignada, sujeción de escalera y kit de emergencia vial.',
            80,
            8,
            TRUE,
            30
        );

        cat_id := gen_random_uuid();
        INSERT INTO checklist_categories (id, template_id, name, sort_order)
        VALUES (cat_id, tpl_veh, 'Seguridad Vial y Portaequipaje', 10);
        INSERT INTO checklist_items (template_id, category_id, label, points, is_critical, require_photo, sort_order) VALUES
            (tpl_veh, cat_id, 'Llantas delanteras, traseras y repuesto con presión y labrado adecuado', 25, TRUE, TRUE, 10),
            (tpl_veh, cat_id, 'Luces altas/bajas, intermitentes, retroceso y frenos funcionando', 25, TRUE, FALSE, 20),
            (tpl_veh, cat_id, 'Escalera dieléctrica asegurada con cinchos/seguro en portaequipaje', 25, FALSE, TRUE, 30),
            (tpl_veh, cat_id, 'Extintor vigente, botiquín básico y triángulos reflectivos completos', 25, FALSE, FALSE, 40);
    END IF;
END $$;

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'jantrar_app') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE
            checklist_templates,
            checklist_categories,
            checklist_items,
            checklist_inspections,
            checklist_inspection_answers,
            checklist_attachments
        TO jantrar_app;
    END IF;
END $$;
