ALTER TABLE bot_helpers ADD COLUMN initiator_topic_session_id TEXT REFERENCES sessions(session_id);
