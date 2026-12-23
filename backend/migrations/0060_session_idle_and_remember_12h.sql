-- 0060_session_idle_and_remember_12h.sql
-- Agrega control de sesión persistente por jornada (12h) vs sesión estándar por inactividad (30 min)
-- y ajusta sesiones legadas de 7 días al nuevo tope máximo absoluto de 12 horas.

ALTER TABLE user_sessions
    ADD COLUMN IF NOT EXISTS remember_session BOOLEAN NOT NULL DEFAULT FALSE;

UPDATE user_sessions
SET expires_at = LEAST(expires_at, created_at + INTERVAL '12 hours')
WHERE expires_at > created_at + INTERVAL '12 hours';
