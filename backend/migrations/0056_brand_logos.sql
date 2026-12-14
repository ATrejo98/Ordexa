-- ORDEXA: Almacenamiento seguro de logos personalizables de marca (esquina, pestaña y PWA)
CREATE TABLE IF NOT EXISTS brand_logos (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name VARCHAR(120) NOT NULL,
    mime_type VARCHAR(32) NOT NULL DEFAULT 'image/png' CHECK (mime_type = 'image/png'),
    width_px INTEGER NOT NULL CHECK (width_px = 512),
    height_px INTEGER NOT NULL CHECK (height_px = 512),
    file_size_bytes INTEGER NOT NULL CHECK (file_size_bytes > 0 AND file_size_bytes <= 2097152),
    image_data BYTEA NOT NULL,
    icon_192_data BYTEA,
    icon_maskable_512_data BYTEA,
    sha256_hex VARCHAR(64) NOT NULL,
    is_active BOOLEAN NOT NULL DEFAULT FALSE,
    uploaded_by UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- Garantiza a nivel de base de datos que solo exista a lo sumo un logo activo simultáneamente
CREATE UNIQUE INDEX IF NOT EXISTS uq_brand_logos_single_active
    ON brand_logos (is_active)
    WHERE is_active = TRUE;

CREATE INDEX IF NOT EXISTS idx_brand_logos_created_at
    ON brand_logos (created_at DESC);

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'jantrar_app') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE brand_logos TO jantrar_app;
    END IF;
END $$;
