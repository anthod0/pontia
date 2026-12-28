CREATE VIRTUAL TABLE bot_message_fts USING fts5(content, tokenize = 'ascii');

CREATE TABLE bot_message_fts_pending (
    message_rowid INTEGER PRIMARY KEY
);

INSERT INTO bot_message_fts_pending SELECT rowid FROM bot_messages;

CREATE TRIGGER bot_message_fts_insert AFTER INSERT ON bot_messages BEGIN
    INSERT INTO bot_message_fts_pending VALUES (NEW.rowid);
END;

CREATE TRIGGER bot_message_fts_update AFTER UPDATE OF content ON bot_messages BEGIN
    DELETE FROM bot_message_fts WHERE rowid = OLD.rowid;
    INSERT OR IGNORE INTO bot_message_fts_pending VALUES (NEW.rowid);
END;

CREATE TRIGGER bot_message_fts_delete AFTER DELETE ON bot_messages BEGIN
    DELETE FROM bot_message_fts WHERE rowid = OLD.rowid;
    DELETE FROM bot_message_fts_pending WHERE message_rowid = OLD.rowid;
END;
