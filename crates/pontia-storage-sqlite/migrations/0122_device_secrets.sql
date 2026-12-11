CREATE TABLE device_secrets (
    name TEXT PRIMARY KEY NOT NULL COLLATE NOCASE,
    masked_preview TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    pending TEXT CHECK (pending IN ('write', 'delete'))
);
