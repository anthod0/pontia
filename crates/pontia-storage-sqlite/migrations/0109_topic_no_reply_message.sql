ALTER TABLE bot_no_reply_notices
    ADD COLUMN message_id TEXT REFERENCES bot_messages(id) ON DELETE CASCADE;

-- Older notices kept the completed Turn, but not the input that triggered the check.
-- Native clients can acknowledge delivery before (or after) reporting the Turn start.
WITH notice_sessions AS (
    SELECT DISTINCT e.session_id FROM bot_no_reply_notices n JOIN events e ON e.event_id=n.id
    WHERE n.topic_id IS NOT NULL
), dispatches AS MATERIALIZED (
    SELECT e.payload ->> '$.correlation_id' AS message_id,
           coalesce(e.turn_id, (
               SELECT start.turn_id FROM events start JOIN domain_event_positions p USING(event_id)
               WHERE start.session_id=e.session_id AND start.event_type='turn.started'
                 AND p.position > e.payload ->> '$.after_position'
                 AND (e.payload ->> '$.native_turn_id' IS NULL
                      OR start.payload ->> '$.native_turn_id'=e.payload ->> '$.native_turn_id')
               ORDER BY p.position LIMIT 1
           )) AS turn_id
    FROM events e WHERE e.event_type='inbox.message_dispatched' AND e.session_id IN notice_sessions
    UNION ALL
    SELECT payload ->> '$.metadata.correlation_id', turn_id FROM events WHERE event_type='turn.created' AND session_id IN notice_sessions
)
UPDATE bot_no_reply_notices AS n
SET message_id=(
    SELECT min(d.message_id) FROM dispatches d
    JOIN bot_topic_messages tm ON tm.topic_id=n.topic_id AND tm.message_id=d.message_id AND tm.membership='reply'
    JOIN bot_messages m ON m.id=d.message_id AND m.bot_id=n.bot_id AND m.kind='user_input'
    WHERE d.turn_id=n.turn_id HAVING count(DISTINCT d.message_id)=1
)
WHERE topic_id IS NOT NULL;
