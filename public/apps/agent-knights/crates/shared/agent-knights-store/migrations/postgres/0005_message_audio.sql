CREATE TABLE IF NOT EXISTS message_audio (
    cache_key TEXT PRIMARY KEY,
    content_type TEXT NOT NULL,
    bytes BYTEA NOT NULL,
    created_at TEXT NOT NULL
);
