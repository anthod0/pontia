ALTER TABLE bot_peer_messages RENAME TO old_peer_messages;

CREATE TABLE bot_peer_messages (
    id TEXT PRIMARY KEY NOT NULL,
    thread_id TEXT NOT NULL,
    reply_to_id TEXT,
    from_bot_id TEXT NOT NULL REFERENCES bots(bot_id) ON DELETE CASCADE,
    to_bot_id TEXT NOT NULL REFERENCES bots(bot_id) ON DELETE CASCADE,
    from_topic_id TEXT,
    to_topic_id TEXT,
    content TEXT NOT NULL,
    hop INTEGER NOT NULL CHECK (typeof(hop) = 'integer' AND hop BETWEEN 1 AND 10),
    delivery_status TEXT NOT NULL DEFAULT 'pending'
        CHECK (delivery_status IN ('pending', 'accepted', 'queued', 'failed', 'unknown')),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    timeline_ms INTEGER GENERATED ALWAYS AS (CAST(round(unixepoch(created_at, 'subsec') * 1000) AS INTEGER)) VIRTUAL,
    last_user_message_id TEXT NOT NULL,
    endpoint_pair TEXT GENERATED ALWAYS AS (
        json_array(
            min(json_array(from_bot_id, from_topic_id), json_array(to_bot_id, to_topic_id)),
            max(json_array(from_bot_id, from_topic_id), json_array(to_bot_id, to_topic_id))
        )
    ) VIRTUAL,
    failure TEXT,
    UNIQUE (id, thread_id, endpoint_pair),
    FOREIGN KEY (reply_to_id, thread_id, endpoint_pair) REFERENCES bot_peer_messages(id, thread_id, endpoint_pair),
    FOREIGN KEY (from_bot_id, from_topic_id) REFERENCES bot_topics(bot_id, id) ON DELETE CASCADE,
    FOREIGN KEY (to_bot_id, to_topic_id) REFERENCES bot_topics(bot_id, id) ON DELETE CASCADE,
    CHECK (from_bot_id <> to_bot_id OR from_topic_id IS NOT to_topic_id)
);

INSERT INTO bot_peer_messages (id, thread_id, reply_to_id, from_bot_id, to_bot_id, from_topic_id, to_topic_id, content, hop, delivery_status, created_at, last_user_message_id, failure)
SELECT id, thread_id, reply_to_id, from_bot_id, to_bot_id, from_topic_id, to_topic_id, content, hop, delivery_status, created_at, last_user_message_id, failure FROM old_peer_messages;
DROP TABLE old_peer_messages;

CREATE INDEX idx_peer_thread ON bot_peer_messages(thread_id, timeline_ms, id);
CREATE INDEX idx_peer_pair ON bot_peer_messages(from_bot_id, to_bot_id, last_user_message_id, timeline_ms);
CREATE INDEX idx_peer_sent ON bot_peer_messages(from_bot_id, timeline_ms, id);
CREATE INDEX idx_peer_received ON bot_peer_messages(to_bot_id, timeline_ms, id);
