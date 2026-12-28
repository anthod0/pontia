ALTER TABLE inbox_messages ADD COLUMN priority INTEGER NOT NULL DEFAULT 0;

DROP INDEX idx_inbox_messages_session_created;
CREATE INDEX idx_inbox_messages_session_priority_created
ON inbox_messages(session_id, priority DESC, created_at);
