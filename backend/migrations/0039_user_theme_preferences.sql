-- Preferencias visuales (tema de color y modo claro/oscuro) persistidas por usuario.
-- Por defecto: tema Azul Corporativo ('jantrar-blue') con fondo claro ('light').

ALTER TABLE users
    ADD COLUMN IF NOT EXISTS theme_id VARCHAR(64) NOT NULL DEFAULT 'jantrar-blue',
    ADD COLUMN IF NOT EXISTS theme_mode VARCHAR(16) NOT NULL DEFAULT 'light';
