DROP TRIGGER workflow_nodes_immutable_definition;
ALTER TABLE workflow_nodes DROP COLUMN inputs;
ALTER TABLE workflow_nodes DROP COLUMN output;
ALTER TABLE workflow_nodes RENAME COLUMN submitted_at TO completed_at;
ALTER TABLE workflow_nodes ADD COLUMN final_reply TEXT;
ALTER TABLE workflow_nodes ADD COLUMN blocked_reason TEXT;

UPDATE workflow_nodes AS n
SET blocked_reason = (
    SELECT json_extract(e.payload, '$.reason') FROM workflow_events AS e
    WHERE e.workflow_id = n.workflow_id AND e.event_type = 'workflow.termination_requested'
      AND json_extract(e.payload, '$.node_id') = n.node_id
    ORDER BY e.sequence DESC LIMIT 1
)
WHERE n.completed_at IS NULL AND n.session_id IS NOT NULL
  AND n.workflow_id IN (SELECT workflow_id FROM workflows WHERE state IN ('running', 'idle', 'paused'));

UPDATE workflows SET state = CASE WHEN EXISTS (
    SELECT 1 FROM workflow_nodes n WHERE n.workflow_id = workflows.workflow_id AND n.blocked_reason IS NOT NULL
) THEN 'blocked' ELSE 'running' END
WHERE state = 'idle';

UPDATE workflow_nodes AS n SET completed_at = NULL
WHERE n.completed_at IS NOT NULL
  AND n.workflow_id IN (SELECT workflow_id FROM workflows WHERE state IN ('running', 'paused'))
  AND NOT EXISTS (SELECT 1 FROM workflow_nodes later WHERE later.workflow_id = n.workflow_id
                  AND later.step_index > n.step_index AND later.session_id IS NOT NULL)
  AND NOT EXISTS (SELECT 1 FROM workflows w WHERE w.workflow_id = n.workflow_id AND w.activating_node_id IS NOT NULL);

CREATE TRIGGER workflow_nodes_immutable_definition
BEFORE UPDATE ON workflow_nodes
WHEN OLD.workflow_id IS NOT NEW.workflow_id
  OR OLD.step_index IS NOT NEW.step_index
  OR OLD.phase IS NOT NEW.phase
  OR OLD.title IS NOT NEW.title
  OR OLD.instructions IS NOT NEW.instructions
  OR OLD.execution_profile_id IS NOT NEW.execution_profile_id
BEGIN
    SELECT RAISE(ABORT, 'accepted workflow node definitions are immutable');
END;
