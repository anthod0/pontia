ALTER TABLE bot_no_reply_notices
    ADD COLUMN message_id TEXT REFERENCES bot_messages(id) ON DELETE CASCADE;
