ALTER TABLE bot_memory_edges RENAME TO old_memory_edges;
ALTER TABLE bot_memories RENAME TO old_memories;

CREATE TABLE bot_memories (
    id TEXT PRIMARY KEY NOT NULL,

    kind TEXT NOT NULL CHECK (kind IN (
        'user', 'fact', 'lesson'
    )),

    content TEXT NOT NULL CHECK (length(trim(content)) > 0),

    keywords TEXT NOT NULL
        CHECK (
            json_valid(keywords)
            AND json_type(keywords) = 'array'
            AND json_array_length(keywords) > 0
        ),

    workspace_id TEXT,
    session_id TEXT,

    organized INTEGER NOT NULL DEFAULT 0 CHECK (organized IN (0, 1)),

    archived INTEGER NOT NULL DEFAULT 0
        CHECK (archived IN (0, 1)),

    importance TEXT NOT NULL DEFAULT 'normal'
        CHECK (importance IN ('low', 'normal', 'high')),

    occurred_at TEXT,

    sources TEXT,

    created_by TEXT NOT NULL
        CHECK (created_by IN ('bot', 'dreaming', 'user')),

    created_at TEXT NOT NULL
        DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL
        DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    last_read_at TEXT
);

CREATE TABLE bot_memory_edges (
    memory_a_id TEXT NOT NULL REFERENCES bot_memories(id),
    memory_b_id TEXT NOT NULL REFERENCES bot_memories(id),

    created_at TEXT NOT NULL
        DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),

    PRIMARY KEY (memory_a_id, memory_b_id),
    CHECK (memory_a_id < memory_b_id)
);

-- Keep the rowids referenced by the keyword index.
INSERT INTO bot_memories (rowid, id, kind, content, keywords, workspace_id, session_id, organized, archived, importance, occurred_at, sources, created_by, created_at, updated_at, last_read_at)
SELECT rowid, id, CASE WHEN kind IN ('decision', 'event', 'observation') THEN 'fact' ELSE kind END,
       content, keywords, workspace_id, session_id, organized, archived, importance, occurred_at, sources, created_by, created_at, updated_at, last_read_at FROM old_memories;
INSERT INTO bot_memory_edges SELECT * FROM old_memory_edges;
DROP TABLE old_memory_edges;
DROP TABLE old_memories;

CREATE INDEX idx_bot_memory_edges_b
    ON bot_memory_edges(memory_b_id);

CREATE INDEX idx_bot_memories_pending
    ON bot_memories(id) WHERE archived = 0 AND organized = 0;

CREATE INDEX idx_bot_memories_active
    ON bot_memories(workspace_id, kind, updated_at DESC)
    WHERE archived = 0;

CREATE INDEX idx_bot_memories_session
    ON bot_memories(session_id)
    WHERE session_id IS NOT NULL;

CREATE TRIGGER bot_user_memory_limit_insert
BEFORE INSERT ON bot_memories
WHEN NEW.kind = 'user' AND NEW.archived = 0
    AND (SELECT count(*) FROM bot_memories WHERE kind = 'user' AND archived = 0) >= 30
BEGIN
    SELECT RAISE(ABORT, 'bot_user_memory_limit');
END;

CREATE TRIGGER bot_user_memory_limit_update
BEFORE UPDATE OF archived, kind ON bot_memories
WHEN NEW.kind = 'user' AND NEW.archived = 0
    AND (OLD.kind <> 'user' OR OLD.archived <> 0)
    AND (SELECT count(*) FROM bot_memories WHERE kind = 'user' AND archived = 0) >= 30
BEGIN
    SELECT RAISE(ABORT, 'bot_user_memory_limit');
END;
