ALTER TABLE bot_messages ADD COLUMN failure TEXT;
ALTER TABLE bot_peer_messages ADD COLUMN failure TEXT;
UPDATE bot_messages SET no_reply=0 WHERE status='failed';

CREATE TABLE bot_notices (
    id TEXT PRIMARY KEY NOT NULL,
    bot_id TEXT NOT NULL REFERENCES bots(bot_id) ON DELETE CASCADE,
    topic_id TEXT REFERENCES bot_topics(id) ON DELETE CASCADE,
    session_id TEXT,
    turn_id TEXT,
    message_id TEXT,
    kind TEXT NOT NULL,
    failure TEXT NOT NULL,
    created_at TEXT NOT NULL,
    timeline_ms INTEGER NOT NULL
);

CREATE INDEX idx_bot_notices_scope_time ON bot_notices(bot_id, topic_id, timeline_ms, id);
