-- Paso 1 RBAC Modular: Niveles de Acceso configurables, Usuarios, Alcance Multi-Base y Sesiones Seguras

ALTER TABLE roles
    ADD COLUMN IF NOT EXISTS department VARCHAR(120) NOT NULL DEFAULT 'ENSE',
    ADD COLUMN IF NOT EXISTS company_scope VARCHAR(120) NOT NULL DEFAULT 'Cablenet / ENSE',
    ADD COLUMN IF NOT EXISTS hierarchy_rank INTEGER NOT NULL DEFAULT 30,
    ADD COLUMN IF NOT EXISTS color_hex VARCHAR(20) NOT NULL DEFAULT '#0080FF',
    ADD COLUMN IF NOT EXISTS can_view_security_module BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN IF NOT EXISTS can_manage_roles BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN IF NOT EXISTS can_manage_users BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN IF NOT EXISTS can_assign_bases BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN IF NOT EXISTS is_system BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN IF NOT EXISTS is_active BOOLEAN NOT NULL DEFAULT TRUE,
    ADD COLUMN IF NOT EXISTS permissions JSONB NOT NULL DEFAULT '{}'::jsonb,
    ADD COLUMN IF NOT EXISTS updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP;

-- Normalizar la semilla placeholder de 0001_initial_schema.sql a los 4 niveles reales iniciales de ENSE / MCT
UPDATE roles
SET
    name = 'Gerente de ENSE',
    description = 'Dirección del departamento Entrega de Servicios (ENSE). Control total de niveles modulares, usuarios y alcance territorial de bases.',
    department = 'ENSE',
    company_scope = 'Cablenet / ENSE',
    hierarchy_rank = 100,
    color_hex = '#7C3AED',
    can_view_security_module = TRUE,
    can_manage_roles = TRUE,
    can_manage_users = TRUE,
    can_assign_bases = TRUE,
    is_system = TRUE,
    is_active = TRUE,
    updated_at = CURRENT_TIMESTAMP
WHERE code = 'GERENCIA_ENSE';

UPDATE roles
SET
    name = 'Jefatura de ENSE',
    description = 'Jefatura del departamento Entrega de Servicios (ENSE), supervisión directa sobre Mesa de Control de Trabajo (MCT).',
    department = 'ENSE',
    company_scope = 'Cablenet / ENSE',
    hierarchy_rank = 80,
    color_hex = '#0EA5E9',
    can_view_security_module = FALSE,
    can_manage_roles = FALSE,
    can_manage_users = FALSE,
    can_assign_bases = FALSE,
    is_system = FALSE,
    is_active = TRUE,
    updated_at = CURRENT_TIMESTAMP
WHERE code = 'JEFATURA_ENSE';

UPDATE roles
SET
    name = 'Supervisor de Mesa de Control de Trabajo',
    description = 'Supervisión operativa de Oficiales MCT, monitoreo en campo, alertas y reprogramaciones dentro de las bases asignadas.',
    department = 'Mesa de Control de Trabajo (MCT)',
    company_scope = 'Cablenet / ENSE',
    hierarchy_rank = 50,
    color_hex = '#F59E0B',
    can_view_security_module = FALSE,
    can_manage_roles = FALSE,
    can_manage_users = FALSE,
    can_assign_bases = FALSE,
    is_system = FALSE,
    is_active = TRUE,
    updated_at = CURRENT_TIMESTAMP
WHERE code = 'SUPERVISOR_MCT';

-- Convertir AGENTE_MCT placeholder a OFICIAL_MCT si aún no existe OFICIAL_MCT
UPDATE roles
SET
    code = 'OFICIAL_MCT',
    name = 'Oficial de Mesa de Control de Trabajo',
    description = 'Operación diaria en Mesa de Control de Trabajo (MCT): programación, seguimiento y bitácoras en las bases permitidas.',
    department = 'Mesa de Control de Trabajo (MCT)',
    company_scope = 'Cablenet / ENSE',
    hierarchy_rank = 30,
    color_hex = '#10B981',
    can_view_security_module = FALSE,
    can_manage_roles = FALSE,
    can_manage_users = FALSE,
    can_assign_bases = FALSE,
    is_system = FALSE,
    is_active = TRUE,
    updated_at = CURRENT_TIMESTAMP
WHERE code = 'AGENTE_MCT'
  AND NOT EXISTS (SELECT 1 FROM roles r2 WHERE r2.code = 'OFICIAL_MCT');

-- Garantizar que existan los 4 niveles reales aunque algún seed previo faltara
INSERT INTO roles (
    code, name, description, department, company_scope, hierarchy_rank, color_hex,
    can_view_security_module, can_manage_roles, can_manage_users, can_assign_bases,
    is_system, is_active
) VALUES
(
    'GERENCIA_ENSE',
    'Gerente de ENSE',
    'Dirección del departamento Entrega de Servicios (ENSE). Control total de niveles modulares, usuarios y alcance territorial de bases.',
    'ENSE',
    'Cablenet / ENSE',
    100,
    '#7C3AED',
    TRUE, TRUE, TRUE, TRUE, TRUE, TRUE
),
(
    'JEFATURA_ENSE',
    'Jefatura de ENSE',
    'Jefatura del departamento Entrega de Servicios (ENSE), supervisión directa sobre Mesa de Control de Trabajo (MCT).',
    'ENSE',
    'Cablenet / ENSE',
    80,
    '#0EA5E9',
    FALSE, FALSE, FALSE, FALSE, FALSE, TRUE
),
(
    'SUPERVISOR_MCT',
    'Supervisor de Mesa de Control de Trabajo',
    'Supervisión operativa de Oficiales MCT, monitoreo en campo, alertas y reprogramaciones dentro de las bases asignadas.',
    'Mesa de Control de Trabajo (MCT)',
    'Cablenet / ENSE',
    50,
    '#F59E0B',
    FALSE, FALSE, FALSE, FALSE, FALSE, TRUE
),
(
    'OFICIAL_MCT',
    'Oficial de Mesa de Control de Trabajo',
    'Operación diaria en Mesa de Control de Trabajo (MCT): programación, seguimiento y bitácoras en las bases permitidas.',
    'Mesa de Control de Trabajo (MCT)',
    'Cablenet / ENSE',
    30,
    '#10B981',
    FALSE, FALSE, FALSE, FALSE, FALSE, TRUE
)
ON CONFLICT (code) DO NOTHING;

-- Remover seeds genéricos no utilizados de 0001 para arrancar limpio con los 4 niveles reales
DELETE FROM roles
WHERE code IN ('ADMIN', 'CONSULTA', 'AGENTE_MCT')
  AND NOT EXISTS (SELECT 1 FROM users u WHERE u.role_id = roles.id);

-- Extender tabla de Usuarios para puestos modulares, alcance de bases y trazabilidad
ALTER TABLE users
    ADD COLUMN IF NOT EXISTS job_title VARCHAR(150),
    ADD COLUMN IF NOT EXISTS department VARCHAR(120),
    ADD COLUMN IF NOT EXISTS phone VARCHAR(50),
    ADD COLUMN IF NOT EXISTS all_bases BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN IF NOT EXISTS must_change_password BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN IF NOT EXISTS last_login_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS created_by UUID REFERENCES users(id) ON DELETE SET NULL;

-- Alcance territorial multi-base por usuario (anti-fuga de información)
CREATE TABLE IF NOT EXISTS user_bases (
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    base_id UUID NOT NULL REFERENCES bases(id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (user_id, base_id)
);

CREATE INDEX IF NOT EXISTS idx_user_bases_user_id ON user_bases(user_id);
CREATE INDEX IF NOT EXISTS idx_user_bases_base_id ON user_bases(base_id);

-- Sesiones seguras por token opaco (hash SHA-256 en BD -> revocación instantánea)
CREATE TABLE IF NOT EXISTS user_sessions (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_hash VARCHAR(128) UNIQUE NOT NULL,
    user_agent TEXT,
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    last_seen_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE INDEX IF NOT EXISTS idx_user_sessions_user_id ON user_sessions(user_id);
CREATE INDEX IF NOT EXISTS idx_user_sessions_expires_at ON user_sessions(expires_at);
