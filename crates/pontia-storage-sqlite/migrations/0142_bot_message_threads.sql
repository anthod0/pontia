CREATE TEMP TABLE migration_check (violations INTEGER CHECK (violations = 0));
INSERT INTO migration_check SELECT * FROM pragma_foreign_keys;

CREATE TABLE bot_messages_new (
    id TEXT PRIMARY KEY NOT NULL,
    bot_id TEXT NOT NULL REFERENCES bots(bot_id),
    kind TEXT NOT NULL CHECK (kind IN ('user_input', 'bot_reply')),
    content TEXT NOT NULL,
    created_at TEXT NOT NULL
        DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    status TEXT NOT NULL DEFAULT 'normal'
        CHECK (status = 'normal' OR (status = 'failed' AND kind = 'user_input')),
    timeline_ms INTEGER GENERATED ALWAYS AS (
    unixepoch(substr(created_at, 1, 19) ||
        CASE WHEN substr(created_at, -1) = 'Z' THEN 'Z' ELSE substr(created_at, -6) END) * 1000
    + CASE WHEN substr(created_at, 20, 1) = '.' THEN
        CAST(substr(substr(created_at, 21, length(created_at) - 20 -
            CASE WHEN substr(created_at, -1) = 'Z' THEN 1 ELSE 6 END) || '000', 1, 3) AS INTEGER)
      ELSE 0 END
) VIRTUAL,
    bookmarked_at TEXT,
    no_reply INTEGER NOT NULL DEFAULT 0,
    failure TEXT,
    thread_id TEXT CHECK (thread_id IS NULL OR length(trim(thread_id)) > 0)
);

INSERT INTO bot_messages_new (
    rowid, id, bot_id, kind, content, created_at, status, bookmarked_at, no_reply, failure, thread_id
)
SELECT m.rowid, m.id, m.bot_id, m.kind, m.content, m.created_at, m.status,
       m.bookmarked_at, m.no_reply, m.failure, b.thread_id
FROM bot_messages m LEFT JOIN _thread_backfill b ON b.id = m.id;

DROP TABLE bot_message_links;
DROP TABLE bot_messages;
ALTER TABLE bot_messages_new RENAME TO bot_messages;

CREATE INDEX idx_bot_last_user ON bot_messages(bot_id) WHERE kind = 'user_input';

CREATE INDEX idx_bot_messages_bot_created
    ON bot_messages(bot_id, created_at, id);

CREATE INDEX idx_bot_messages_timeline
    ON bot_messages(bot_id, timeline_ms, id);

CREATE INDEX idx_bot_messages_latest_normal
    ON bot_messages(bot_id, timeline_ms, id) WHERE status = 'normal';

CREATE INDEX idx_bot_messages_thread
    ON bot_messages(bot_id, thread_id, timeline_ms, id)
    WHERE thread_id IS NOT NULL;

CREATE INDEX idx_bot_messages_bookmarked ON bot_messages(bot_id, bookmarked_at DESC, id DESC)
    WHERE bookmarked_at IS NOT NULL;

CREATE TRIGGER bot_message_fts_insert AFTER INSERT ON bot_messages BEGIN
    INSERT INTO bot_message_fts_pending VALUES (NEW.rowid);
END;

CREATE TRIGGER bot_message_fts_update AFTER UPDATE OF content ON bot_messages BEGIN
    DELETE FROM bot_message_fts WHERE rowid = OLD.rowid;
    INSERT OR IGNORE INTO bot_message_fts_pending VALUES (NEW.rowid);
END;

CREATE TRIGGER bot_message_fts_delete AFTER DELETE ON bot_messages BEGIN
    DELETE FROM bot_message_fts WHERE rowid = OLD.rowid;
    DELETE FROM bot_message_fts_pending WHERE message_rowid = OLD.rowid;
END;

INSERT INTO migration_check SELECT count(*) FROM pragma_foreign_key_check;
DROP TABLE migration_check;
DROP TABLE _thread_backfill;
