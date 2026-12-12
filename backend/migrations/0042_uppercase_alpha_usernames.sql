-- Normalización estricta de usernames: solo letras ASCII mayúsculas (A-Z), sin números ni signos (3..60)

DO $$
DECLARE
    rec RECORD;
    cleaned TEXT;
    candidate TEXT;
    suffix_num INTEGER;
BEGIN
    FOR rec IN SELECT id, username FROM users ORDER BY created_at ASC, id ASC LOOP
        cleaned := REGEXP_REPLACE(UPPER(TRIM(rec.username)), '[^A-Z]', '', 'g');
        IF LENGTH(cleaned) < 3 THEN
            cleaned := RPAD(cleaned || 'USR', 3, 'X');
        END IF;
        IF LENGTH(cleaned) > 60 THEN
            cleaned := SUBSTRING(cleaned FROM 1 FOR 60);
        END IF;

        candidate := cleaned;
        suffix_num := 0;
        WHILE EXISTS (
            SELECT 1 FROM users u WHERE u.id <> rec.id AND UPPER(TRIM(u.username)) = candidate
        ) LOOP
            suffix_num := suffix_num + 1;
            candidate := SUBSTRING(cleaned FROM 1 FOR LEAST(LENGTH(cleaned), 58))
                || CHR(65 + ((suffix_num - 1) / 26) % 26)
                || CHR(65 + ((suffix_num - 1) % 26));
        END LOOP;

        IF rec.username IS DISTINCT FROM candidate THEN
            UPDATE users
            SET username = candidate,
                updated_at = CURRENT_TIMESTAMP
            WHERE id = rec.id;
        END IF;
    END LOOP;
END $$;

ALTER TABLE users
    DROP CONSTRAINT IF EXISTS chk_users_username_uppercase_alpha;

ALTER TABLE users
    ADD CONSTRAINT chk_users_username_uppercase_alpha
    CHECK (username ~ '^[A-Z]{3,60}$');

UPDATE system_activity_logs
SET actor_username = UPPER(TRIM(actor_username))
WHERE actor_username IS NOT NULL
  AND actor_username ~ '^[A-Za-z]{3,60}$'
  AND actor_username <> UPPER(TRIM(actor_username));

UPDATE system_activity_logs
SET target_label = UPPER(TRIM(target_label))
WHERE module = 'SEGURIDAD'
  AND action_type IN ('USUARIO_CREADO', 'USUARIO_EDITADO')
  AND target_label IS NOT NULL
  AND target_label ~ '^[A-Za-z]{3,60}$'
  AND target_label <> UPPER(TRIM(target_label));
