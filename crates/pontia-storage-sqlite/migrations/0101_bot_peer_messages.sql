CREATE TABLE bot_peer_messages (
    id TEXT PRIMARY KEY NOT NULL,
    thread_id TEXT NOT NULL,
    reply_to_id TEXT REFERENCES bot_peer_messages(id),
    from_bot_id TEXT NOT NULL REFERENCES bots(bot_id) ON DELETE CASCADE,
    to_bot_id TEXT NOT NULL REFERENCES bots(bot_id) ON DELETE CASCADE,
    content TEXT NOT NULL,
    hop INTEGER NOT NULL CHECK (typeof(hop) = 'integer' AND hop BETWEEN 1 AND 6),
    delivery_status TEXT NOT NULL DEFAULT 'pending'
        CHECK (delivery_status IN ('pending', 'accepted', 'queued', 'failed', 'unknown')),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    timeline_ms INTEGER GENERATED ALWAYS AS (CAST(round(unixepoch(created_at, 'subsec') * 1000) AS INTEGER)) VIRTUAL,
    last_user_message_id TEXT NOT NULL,
    CHECK (from_bot_id <> to_bot_id)
);

CREATE INDEX idx_peer_thread ON bot_peer_messages(thread_id, timeline_ms, id);
CREATE INDEX idx_peer_pair ON bot_peer_messages(from_bot_id, to_bot_id, last_user_message_id, timeline_ms);
CREATE INDEX idx_peer_sent ON bot_peer_messages(from_bot_id, timeline_ms, id);
CREATE INDEX idx_peer_received ON bot_peer_messages(to_bot_id, timeline_ms, id);
CREATE INDEX idx_bot_last_user ON bot_messages(bot_id) WHERE kind = 'user_input';
