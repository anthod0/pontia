ALTER TABLE bot_messages ADD COLUMN bookmarked_at TEXT;
CREATE INDEX idx_bot_messages_bookmarked ON bot_messages(bot_id, bookmarked_at DESC, id DESC)
    WHERE bookmarked_at IS NOT NULL;
