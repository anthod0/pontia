ALTER TABLE sessions ADD COLUMN failure TEXT NULL;
ALTER TABLE turns ADD COLUMN failure TEXT NULL;

-- Freeze the diagnostic shapes produced by clients before this migration.
CREATE TEMP VIEW historical_failures AS
WITH messages AS (
    SELECT e.rowid AS position, session_id, turn_id, event_type,
           payload ->> '$.reason' AS reason,
           coalesce(payload ->> '$.failure.message', payload ->> '$.error.message',
                    CASE WHEN event_type != 'session.exited' THEN payload ->> '$.message' END,
                    CASE WHEN event_type IN ('turn.failed','turn.dispatch_failed','session.error')
                         THEN coalesce(payload ->> '$.reason', CASE event_type
                             WHEN 'session.error' THEN 'Session failed'
                             WHEN 'turn.dispatch_failed' THEN 'Input dispatch failed'
                             ELSE 'Turn failed' END)
                         WHEN event_type = 'session.exited' AND payload ->> '$.reason' IN
                              ('host_exited','acp_runtime_exited','agent_process_fingerprint_missing')
                         THEN payload ->> '$.reason' END) AS message
    FROM events e
    WHERE event_type IN ('turn.failed','turn.interrupted','turn.dispatch_failed','session.error','session.exited')
), classified AS (
    SELECT *, CASE
        WHEN reason IN ('startup_timeout','host_exited','acp_runtime_exited','agent_process_fingerprint_missing') THEN 'client_process'
        WHEN message LIKE '%unauthorized%' OR message LIKE 'HTTP 401%' OR message LIKE '%not logged in%' OR message LIKE '%auth_required%' THEN 'auth'
        WHEN message LIKE 'HTTP 429%' OR message LIKE '429 %' OR message LIKE '%rate limit%' OR message LIKE '%quota%' OR message LIKE '%billing%' THEN 'quota'
        WHEN message LIKE 'HTTP 502%' OR message LIKE 'HTTP 503%' OR message LIKE '%ECONNRESET%' OR message LIKE '%timed out%' OR message LIKE '%timeout%' THEN 'network'
        WHEN instr(lower(message),'context_length') OR instr(lower(message),'max_tokens') OR message LIKE '%prompt too long%' THEN 'model'
        WHEN reason = 'startup_failed' THEN 'client_process'
        WHEN event_type = 'turn.dispatch_failed' THEN 'protocol'
        ELSE 'unknown' END AS category,
        substr(trim(message), 1, min(512, instr(trim(message) || char(10), char(10)) - 1)) AS summary
    FROM messages WHERE message IS NOT NULL
)
SELECT position, session_id, turn_id, event_type,
       json_patch(json_object('category',category,'summary',summary,
                              'retryable',json(CASE category WHEN 'network' THEN 'true' ELSE 'false' END)),
                  json_object('detail',CASE WHEN summary != message THEN substr(message,1,2048) END)) AS failure
FROM classified;

UPDATE turns SET failure = (
    SELECT h.failure FROM historical_failures h
    WHERE h.session_id = turns.session_id AND h.turn_id = turns.turn_id
      AND ((turns.state = 'failed' AND h.event_type IN ('turn.failed','turn.dispatch_failed'))
        OR (turns.state = 'interrupted' AND h.event_type = 'turn.interrupted'))
    ORDER BY h.position LIMIT 1
) WHERE state IN ('failed','interrupted');

UPDATE sessions SET failure = (
    SELECT h.failure FROM historical_failures h
    WHERE h.session_id = sessions.session_id AND h.event_type IN ('session.error','session.exited')
      AND h.position > coalesce((SELECT max(e.rowid) FROM events e WHERE e.session_id = sessions.session_id
                                 AND e.event_type IN ('session.resuming','session.ready')), 0)
    ORDER BY h.position DESC LIMIT 1
) WHERE state IN ('error','exited');

DROP VIEW historical_failures;
