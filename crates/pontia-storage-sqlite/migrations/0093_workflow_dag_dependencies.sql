ALTER TABLE workflow_nodes ADD COLUMN node_key TEXT NOT NULL DEFAULT '';
ALTER TABLE workflow_nodes ADD COLUMN depends_on TEXT NOT NULL DEFAULT '[]'
    CHECK (json_valid(depends_on) AND json_type(depends_on) = 'array');
ALTER TABLE workflow_nodes ADD COLUMN activating INTEGER NOT NULL DEFAULT 0
    CHECK (activating IN (0, 1));
ALTER TABLE workflow_nodes ADD COLUMN failure_message TEXT;

ALTER TABLE workflows ADD COLUMN definition_revision INTEGER NOT NULL DEFAULT 1
    CHECK (definition_revision >= 1);
ALTER TABLE workflows ADD COLUMN cancelled_at TEXT;
ALTER TABLE workflows ADD COLUMN report_revision INTEGER NOT NULL DEFAULT 0
    CHECK (report_revision >= 0);
ALTER TABLE workflows ADD COLUMN delivered_report_revision INTEGER NOT NULL DEFAULT 0
    CHECK (delivered_report_revision >= 0 AND delivered_report_revision <= report_revision);

UPDATE workflow_nodes
SET node_key = 'step_' || step_index,
    depends_on = CASE
        WHEN step_index = 0 THEN '[]'
        ELSE json_array('step_' || (step_index - 1))
    END;

UPDATE workflow_nodes
SET activating = 1
WHERE node_id IN (
    SELECT activating_node_id FROM workflows WHERE activating_node_id IS NOT NULL
);

UPDATE workflow_nodes
SET failure_message = (
    SELECT w.failure_message FROM workflows w WHERE w.workflow_id = workflow_nodes.workflow_id
)
WHERE workflow_id IN (
    SELECT workflow_id FROM workflows WHERE state = 'failed' AND failure_message IS NOT NULL
)
  AND completed_at IS NULL
  AND step_index = (
      SELECT MIN(n2.step_index) FROM workflow_nodes n2
      WHERE n2.workflow_id = workflow_nodes.workflow_id AND n2.completed_at IS NULL
  );

UPDATE workflows SET activating_node_id = NULL WHERE activating_node_id IS NOT NULL;
ALTER TABLE workflows DROP COLUMN activating_node_id;

CREATE UNIQUE INDEX idx_workflow_nodes_key ON workflow_nodes (workflow_id, node_key);
