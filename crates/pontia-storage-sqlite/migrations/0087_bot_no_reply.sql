CREATE TABLE bot_reply_checks (
    message_id TEXT PRIMARY KEY NOT NULL REFERENCES bot_messages(id) ON DELETE CASCADE,
    bot_id TEXT NOT NULL REFERENCES bots(bot_id) ON DELETE CASCADE,
    session_id TEXT NOT NULL,
    event_position INTEGER NOT NULL,
    reply_watermark INTEGER NOT NULL,
    dispatch_after INTEGER,
    native_turn_id TEXT,
    turn_id TEXT
);

CREATE INDEX idx_bot_reply_checks_bot ON bot_reply_checks(bot_id);

CREATE TABLE bot_reply_check_replies (
    check_id TEXT NOT NULL REFERENCES bot_reply_checks(message_id) ON DELETE CASCADE,
    reply_id TEXT NOT NULL REFERENCES bot_messages(id) ON DELETE CASCADE,
    event_position INTEGER NOT NULL,
    PRIMARY KEY(check_id, reply_id)
);

CREATE TABLE bot_no_reply_notices (
    id TEXT PRIMARY KEY NOT NULL,
    bot_id TEXT NOT NULL REFERENCES bots(bot_id) ON DELETE CASCADE,
    turn_id TEXT NOT NULL UNIQUE,
    created_at TEXT NOT NULL,
    timeline_ms INTEGER NOT NULL,
    reloaded INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX idx_bot_no_reply_timeline ON bot_no_reply_notices(bot_id, timeline_ms, id);
