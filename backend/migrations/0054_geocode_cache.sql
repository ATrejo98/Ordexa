-- AUD-FE-02: Caché persistente para geocodificación server-side (cumplimiento Nominatim <= 1 req/s y retención)
CREATE TABLE IF NOT EXISTS geocode_cache (
    cache_key TEXT PRIMARY KEY,
    colonia_normalized TEXT NOT NULL,
    city_normalized TEXT NOT NULL,
    query_text TEXT NOT NULL,
    provider TEXT NOT NULL DEFAULT 'NOMINATIM',
    found BOOLEAN NOT NULL DEFAULT FALSE,
    latitude DOUBLE PRECISION,
    longitude DOUBLE PRECISION,
    display_name TEXT,
    hit_count INTEGER NOT NULL DEFAULT 1,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    expires_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_geocode_cache_expires
    ON geocode_cache (expires_at);
