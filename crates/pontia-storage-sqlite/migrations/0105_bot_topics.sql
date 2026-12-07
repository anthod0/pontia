CREATE TABLE bot_topics (
    id TEXT PRIMARY KEY NOT NULL,
    bot_id TEXT NOT NULL REFERENCES bots(bot_id) ON DELETE CASCADE,
    root_message_id TEXT NOT NULL UNIQUE REFERENCES bot_messages(id) ON DELETE CASCADE,
    title TEXT NOT NULL CHECK (length(trim(title)) > 0 AND length(title) <= 60),
    color TEXT NOT NULL DEFAULT 'blue'
        CHECK (color IN ('blue', 'orange', 'purple', 'aqua', 'yellow', 'green', 'indigo', 'rose')),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    last_activity_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    last_activity_ms INTEGER GENERATED ALWAYS AS (
        CAST(round(unixepoch(last_activity_at, 'subsec') * 1000) AS INTEGER)
    ) VIRTUAL
);

CREATE INDEX idx_bot_topics_bot_activity
    ON bot_topics(bot_id, last_activity_ms DESC, id DESC);

CREATE TABLE bot_topic_messages (
    topic_id TEXT NOT NULL REFERENCES bot_topics(id) ON DELETE CASCADE,
    message_id TEXT NOT NULL REFERENCES bot_messages(id) ON DELETE CASCADE,
    membership TEXT NOT NULL CHECK (membership IN ('root', 'context', 'reply')),
    message_timeline_ms INTEGER NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    PRIMARY KEY (topic_id, message_id)
);

CREATE INDEX idx_bot_topic_messages_timeline
    ON bot_topic_messages(topic_id, message_timeline_ms DESC, message_id DESC);

CREATE INDEX idx_bot_topic_messages_message
    ON bot_topic_messages(message_id, membership, topic_id);
