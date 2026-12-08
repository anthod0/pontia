-- Relax the inline constraint in place. Rebuilding bot_topics with foreign keys
-- enabled would cascade through the topic's messages, notices and peer history.
PRAGMA writable_schema = ON;
UPDATE sqlite_schema
SET sql = replace(sql, 'root_message_id TEXT NOT NULL UNIQUE', 'root_message_id TEXT UNIQUE')
WHERE type = 'table' AND name = 'bot_topics';
PRAGMA writable_schema = RESET;

-- Recreating the index advances the schema cookie for other open connections.
DROP INDEX idx_bot_topics_archived;
CREATE INDEX idx_bot_topics_archived
    ON bot_topics(bot_id, archived_at DESC, id DESC) WHERE status = 'archived';
