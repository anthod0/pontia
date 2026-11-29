UPDATE workflows AS w
SET last_report_sequence = CASE
    WHEN w.state IN ('blocked', 'completed', 'failed') AND NOT EXISTS (
        SELECT 1 FROM workflow_events AS e
        WHERE e.workflow_id = w.workflow_id AND e.event_type = 'workflow.' || w.state
          AND e.sequence > w.last_report_sequence
    ) THEN 1 ELSE 0 END;

DROP TABLE IF EXISTS workflow_events;
DROP TRIGGER IF EXISTS workflow_nodes_immutable_definition;
