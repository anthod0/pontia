WITH topic_state AS (
    SELECT t.*,
           s.session_id IS NOT NULL AND s.state NOT IN ('exited','error') AND t.awaiting_reply AND (
               t.awaiting_reply_after IS NULL OR
               EXISTS (SELECT 1 FROM turns WHERE session_id=s.session_id AND state IN ('queued','running')) OR
               NOT EXISTS (
                   SELECT 1 FROM events e JOIN domain_event_positions p USING(event_id)
                   WHERE e.session_id=s.session_id AND p.position > t.awaiting_reply_after
                     AND e.event_type IN ('turn.completed','turn.failed','turn.interrupted','turn.dispatch_failed','session.exited','session.error')
               )
           ) AS processing,
           s.state IS 'busy' AS busy,
           (SELECT title FROM (
               SELECT h.title, h.created_at AS activity_at, h.session_id AS id
               FROM bot_helpers b JOIN sessions h ON h.session_id=b.session_id
               WHERE b.bot_id=t.bot_id AND b.initiator_topic_session_id=s.session_id
                 AND b.reference GLOB 'helper:*' AND h.state='busy'
               UNION ALL
               SELECT coalesce(n.title,w.title), coalesce(ns.created_at,w.updated_at), coalesce(n.node_id,w.workflow_id)
               FROM workflows w LEFT JOIN workflow_nodes n ON n.workflow_id=w.workflow_id
                 AND n.completed_at IS NULL AND n.blocked_reason IS NULL AND n.failure_message IS NULL
                 AND (n.activating OR n.session_id IS NOT NULL)
               LEFT JOIN sessions ns ON ns.session_id=n.session_id
               WHERE w.state='running' AND ((w.target_kind='session' AND w.target_id=s.session_id)
                   OR (w.target_application_id='bot_topic' AND w.target_id=t.bot_id || ':' || t.id))
           ) ORDER BY activity_at DESC, id DESC LIMIT 1) AS working_title
    FROM bot_topics t LEFT JOIN sessions s
      ON t.status='open' AND s.application_id='bot' AND s.application_ref=t.session_ref
)
