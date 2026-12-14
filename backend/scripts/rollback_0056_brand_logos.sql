-- Reversión controlada de migración 0056_brand_logos.sql (ejecutar bajo jantrar_migrator / postgres)
DROP INDEX IF EXISTS idx_brand_logos_created_at;
DROP INDEX IF EXISTS uq_brand_logos_single_active;
DROP TABLE IF EXISTS brand_logos;
DELETE FROM _sqlx_migrations WHERE version = 56;
