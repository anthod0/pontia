ALTER TABLE sessions ADD COLUMN session_token TEXT NOT NULL DEFAULT '';

-- Generate 256 random bits in unpadded base64url (42 sextets and four final bits).
CREATE VIEW fresh_session_token AS
WITH RECURSIVE digits(token, n) AS (
    VALUES ('pst_v1_', 0)
    UNION ALL
    SELECT token || substr('ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_',
                           1 + (random() & 63), 1), n + 1
    FROM digits WHERE n < 42
)
SELECT token || substr('AEIMQUYcgkosw048', 1 + (random() & 15), 1) AS token
FROM digits WHERE n = 42;

CREATE TEMP TRIGGER backfill_session_token AFTER UPDATE OF runtime_environment ON sessions
BEGIN
    UPDATE sessions SET session_token = (SELECT token FROM fresh_session_token)
    WHERE session_id = NEW.session_id;
END;

UPDATE sessions SET runtime_environment = json_remove(runtime_environment, '$.PONTIA_BOT_TOOL_TOKEN');
DROP TRIGGER backfill_session_token;

CREATE UNIQUE INDEX idx_sessions_session_token ON sessions(session_token);

CREATE TRIGGER generate_session_token AFTER INSERT ON sessions
WHEN NEW.session_token = ''
BEGIN
    UPDATE sessions SET session_token = (SELECT token FROM fresh_session_token)
    WHERE session_id = NEW.session_id;
END;

ALTER TABLE bots DROP COLUMN tool_token;
