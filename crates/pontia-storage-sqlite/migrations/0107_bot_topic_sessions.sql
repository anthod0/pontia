ALTER TABLE bot_topics ADD COLUMN session_ref TEXT;
ALTER TABLE bot_topics ADD COLUMN awaiting_reply INTEGER NOT NULL DEFAULT 0;
ALTER TABLE bot_topics ADD COLUMN awaiting_reply_after INTEGER;

ALTER TABLE bot_reply_checks ADD COLUMN topic_id TEXT REFERENCES bot_topics(id) ON DELETE CASCADE;
DROP INDEX idx_bot_reply_checks_bot;
CREATE INDEX idx_bot_reply_checks_target ON bot_reply_checks(bot_id, topic_id);

ALTER TABLE bot_no_reply_notices ADD COLUMN topic_id TEXT REFERENCES bot_topics(id) ON DELETE CASCADE;
