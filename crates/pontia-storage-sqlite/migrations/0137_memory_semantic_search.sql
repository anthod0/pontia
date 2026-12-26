CREATE TABLE bot_memory_embeddings (
    memory_id TEXT NOT NULL REFERENCES bot_memories(id) ON DELETE CASCADE,
    chunk_index INTEGER NOT NULL CHECK (chunk_index >= 0),
    model_id TEXT NOT NULL,
    content_hash BLOB NOT NULL CHECK (length(content_hash) = 32),
    quant_format TEXT NOT NULL CHECK (quant_format = 'i8_scale'),
    dim INTEGER NOT NULL CHECK (dim = 768),
    vector BLOB NOT NULL CHECK (length(vector) = 772),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    PRIMARY KEY (memory_id, chunk_index)
);

CREATE INDEX idx_bot_memory_embeddings_model
    ON bot_memory_embeddings(model_id, memory_id);

CREATE TABLE bot_memory_embedding_queue (
    memory_id TEXT PRIMARY KEY NOT NULL REFERENCES bot_memories(id) ON DELETE CASCADE,
    reason TEXT NOT NULL CHECK (reason IN ('create', 'update', 'restore')),
    enqueued_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    attempts INTEGER NOT NULL DEFAULT 0,
    last_error TEXT
);

CREATE TABLE bot_memory_semantic_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    model_id TEXT NOT NULL,
    terms_accepted_at TEXT,
    backfill_status TEXT NOT NULL DEFAULT 'idle'
        CHECK (backfill_status IN ('idle', 'running', 'paused', 'completed', 'failed')),
    backfill_cursor TEXT,
    backfill_processed INTEGER NOT NULL DEFAULT 0,
    backfill_total INTEGER NOT NULL DEFAULT 0,
    backfill_error TEXT,
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

INSERT INTO bot_memory_semantic_state (id, model_id) VALUES (1, 'embeddinggemma-300m-q4');
