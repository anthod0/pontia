DROP TABLE bot_reply_check_replies;
DROP TABLE bot_reply_checks;
DROP TABLE bot_no_reply_notices;
ALTER TABLE bot_messages ADD COLUMN no_reply INTEGER NOT NULL DEFAULT 0;
