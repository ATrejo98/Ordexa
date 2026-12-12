-- Preferencias de orden personalizado de pestañas por cuenta de usuario.
-- Almacena arreglos normalizados (orders_tab_order, dashboard_tab_order) dentro de JSONB.

ALTER TABLE users
    ADD COLUMN IF NOT EXISTS ui_preferences JSONB NOT NULL DEFAULT '{}'::jsonb;
