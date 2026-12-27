-- =============================================================================
-- Script DBA de Endurecimiento de Roles PostgreSQL e Inmutabilidad de Auditoría
-- Ejecutar como superusuario (ej. postgres) sobre la base de datos objetivo.
-- =============================================================================
-- Modelo de 3 roles:
--   1) jantrar_owner    : Propietario de tablas/secuencias/funciones (NOLOGIN).
--   2) jantrar_migrator : Rol exclusivo para despliegues / sqlx::migrate (pertenece a jantrar_owner).
--   3) jantrar_app      : Rol runtime de la aplicación web. NO es propietario de tablas,
--                         por lo que NO puede ejecutar DROP/ALTER TRIGGER sobre
--                         system_activity_logs y SOLO posee SELECT, INSERT (ni UPDATE/DELETE/TRUNCATE).
--   Nota: Las llaves foráneas ON DELETE SET NULL hacia system_activity_logs siguen funcionando
--         para jantrar_app porque PostgreSQL ejecuta la acción referencial bajo jantrar_owner.
-- =============================================================================

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'jantrar_owner') THEN
        CREATE ROLE jantrar_owner NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT;
    END IF;

    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'jantrar_migrator') THEN
        -- En producción asignar contraseña robusta con ALTER ROLE jantrar_migrator WITH PASSWORD '...';
        CREATE ROLE jantrar_migrator LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE INHERIT;
    END IF;

    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'jantrar_app') THEN
        -- En producción asignar contraseña robusta con ALTER ROLE jantrar_app WITH PASSWORD '...';
        CREATE ROLE jantrar_app LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE INHERIT;
    END IF;
END $$;

GRANT jantrar_owner TO jantrar_migrator;

-- Transferir propiedad de esquema public, tablas, secuencias y funciones a jantrar_owner
ALTER SCHEMA public OWNER TO jantrar_owner;

DO $$
DECLARE
    obj RECORD;
BEGIN
    FOR obj IN
        SELECT c.relname AS tablename
        FROM pg_class c
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'public'
          AND c.relkind IN ('r', 'p')
          AND NOT EXISTS (
              SELECT 1 FROM pg_depend d
              WHERE d.objid = c.oid AND d.deptype = 'e'
          )
    LOOP
        EXECUTE format('ALTER TABLE public.%I OWNER TO jantrar_owner', obj.tablename);
    END LOOP;

    FOR obj IN
        SELECT c.relname AS sequence_name
        FROM pg_class c
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'public'
          AND c.relkind = 'S'
          AND NOT EXISTS (
              SELECT 1 FROM pg_depend d
              WHERE d.objid = c.oid AND d.deptype = 'e'
          )
    LOOP
        EXECUTE format('ALTER SEQUENCE public.%I OWNER TO jantrar_owner', obj.sequence_name);
    END LOOP;

    FOR obj IN
        SELECT p.oid::regprocedure AS sig
        FROM pg_proc p
        JOIN pg_namespace n ON n.oid = p.pronamespace
        WHERE n.nspname = 'public'
          AND p.prokind = 'f'
          AND NOT EXISTS (
              SELECT 1 FROM pg_depend d
              WHERE d.objid = p.oid AND d.deptype = 'e'
          )
    LOOP
        EXECUTE format('ALTER FUNCTION %s OWNER TO jantrar_owner', obj.sig);
    END LOOP;
END $$;

-- Privilegios mínimos para jantrar_app (sin DDL, sin owner bypass, sin mutación de bitácoras)
REVOKE ALL ON SCHEMA public FROM PUBLIC;
REVOKE CREATE ON SCHEMA public FROM jantrar_app;
GRANT USAGE ON SCHEMA public TO jantrar_app, jantrar_migrator;
GRANT CREATE ON SCHEMA public TO jantrar_migrator;

REVOKE ALL ON ALL TABLES IN SCHEMA public FROM PUBLIC;
GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO jantrar_app;
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO jantrar_app;
GRANT EXECUTE ON ALL FUNCTIONS IN SCHEMA public TO jantrar_app;

-- Inmutabilidad estricta en bitácoras para el rol runtime:
REVOKE UPDATE, DELETE, TRUNCATE ON TABLE public.system_activity_logs FROM jantrar_app;
REVOKE UPDATE, DELETE, TRUNCATE ON TABLE public.work_order_logs FROM jantrar_app;
DO $$
BEGIN
    IF to_regclass('public.checklist_inspection_logs') IS NOT NULL THEN
        REVOKE UPDATE, DELETE, TRUNCATE ON TABLE public.checklist_inspection_logs FROM jantrar_app;
    END IF;
    IF to_regclass('public._sqlx_migrations') IS NOT NULL THEN
        REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON TABLE public._sqlx_migrations FROM jantrar_app;
    END IF;
END $$;

-- Nuevas tablas creadas en futuras migraciones por jantrar_migrator / jantrar_owner
ALTER DEFAULT PRIVILEGES FOR ROLE jantrar_owner IN SCHEMA public
    GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO jantrar_app;
ALTER DEFAULT PRIVILEGES FOR ROLE jantrar_owner IN SCHEMA public
    GRANT USAGE, SELECT ON SEQUENCES TO jantrar_app;
ALTER DEFAULT PRIVILEGES FOR ROLE jantrar_migrator IN SCHEMA public
    GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO jantrar_app;
ALTER DEFAULT PRIVILEGES FOR ROLE jantrar_migrator IN SCHEMA public
    GRANT USAGE, SELECT ON SEQUENCES TO jantrar_app;

-- =============================================================================
-- Plan sugerido de retención y mantenimiento (NO destructivo / ejecución manual):
--   1. Exportar registros con created_at < CURRENT_TIMESTAMP - INTERVAL '18 months'
--      mediante pg_dump / COPY hacia almacenamiento frío auditado con checksum SHA-256.
--   2. Solo tras verificar checksum e integridad del respaldo externo, evaluar con
--      Gobernanza particionamiento anual por rango de created_at en ventana autorizada.
-- =============================================================================
