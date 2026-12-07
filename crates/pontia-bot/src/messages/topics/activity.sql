WITH topic_state AS (
    SELECT t.*,
           CASE
               WHEN s.session_id IS NULL THEN 'idle'
               WHEN t.awaiting_reply AND (
                   t.awaiting_reply_after IS NULL OR
                   EXISTS (SELECT 1 FROM turns WHERE session_id=s.session_id AND state IN ('queued','running')) OR
                   NOT EXISTS (
                       SELECT 1 FROM events e JOIN domain_event_positions p USING(event_id)
                       WHERE e.session_id=s.session_id AND p.position > t.awaiting_reply_after
                         AND e.event_type IN ('turn.completed','turn.failed','turn.interrupted','turn.dispatch_failed','session.exited','session.error')
                   )
               ) THEN 'processing'
               WHEN s.state='busy' THEN 'busy'
               ELSE 'idle'
           END AS work_status
    FROM bot_topics t LEFT JOIN sessions s
      ON t.status='open' AND s.application_id='bot' AND s.application_ref=t.session_ref
     AND s.state NOT IN ('exited','error')
)
