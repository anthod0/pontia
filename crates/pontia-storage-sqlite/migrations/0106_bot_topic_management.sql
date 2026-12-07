ALTER TABLE bot_topics ADD COLUMN status TEXT NOT NULL DEFAULT 'open'
    CHECK (status IN ('open', 'archived'));
ALTER TABLE bot_topics ADD COLUMN archived_at TEXT;
ALTER TABLE bot_topics ADD COLUMN pinned_at TEXT;
ALTER TABLE bot_topics ADD COLUMN pinned INTEGER GENERATED ALWAYS AS (pinned_at IS NOT NULL) VIRTUAL;
ALTER TABLE bot_topics ADD COLUMN updated_at TEXT;

UPDATE bot_topics SET updated_at = last_activity_at;

DROP INDEX idx_bot_topics_bot_activity;
CREATE INDEX idx_bot_topics_status_activity
    ON bot_topics(bot_id, status, pinned DESC, last_activity_ms DESC, id DESC);
CREATE INDEX idx_bot_topics_archived
    ON bot_topics(bot_id, archived_at DESC, id DESC) WHERE status = 'archived';
