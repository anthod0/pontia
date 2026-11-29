CREATE TABLE workflow_nodes_new (
  node_id TEXT PRIMARY KEY NOT NULL,
  workflow_id TEXT NOT NULL,
  step_index INTEGER NOT NULL CHECK (step_index >= 0),
  title TEXT NOT NULL,
  instructions TEXT NOT NULL,
  inputs TEXT NOT NULL DEFAULT '[]',
  output TEXT NOT NULL,
  execution_profile_id TEXT,
  session_id TEXT,
  submitted_at TEXT,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  phase TEXT NOT NULL DEFAULT '',
  FOREIGN KEY (workflow_id) REFERENCES workflows (workflow_id),
  UNIQUE (workflow_id, step_index)
);

WITH RECURSIVE steps(workflow_id, node_id, step_index) AS (
    SELECT workflow_id, node_id, 0 FROM workflow_nodes WHERE parent_node_id IS NULL
    UNION ALL
    SELECT n.workflow_id, n.node_id, steps.step_index + 1 FROM workflow_nodes n
    JOIN steps ON n.parent_node_id = steps.node_id AND n.workflow_id = steps.workflow_id
)
INSERT INTO workflow_nodes_new (node_id, workflow_id, title, instructions, inputs, output, execution_profile_id, session_id, submitted_at, created_at, phase, step_index)
SELECT node_id, workflow_id, title, instructions, inputs, output, execution_profile_id, session_id, submitted_at, created_at, phase, (SELECT step_index FROM steps WHERE steps.node_id = n.node_id)
FROM workflow_nodes n;

CREATE TEMP TABLE activating_nodes AS
SELECT workflow_id, activating_node_id FROM workflows WHERE activating_node_id IS NOT NULL;
UPDATE workflows SET activating_node_id = NULL WHERE activating_node_id IS NOT NULL;
DROP TABLE workflow_nodes;
ALTER TABLE workflow_nodes_new RENAME TO workflow_nodes;
UPDATE workflows SET activating_node_id = activating_nodes.activating_node_id
FROM activating_nodes WHERE activating_nodes.workflow_id = workflows.workflow_id;
DROP TABLE activating_nodes;

CREATE INDEX idx_workflow_nodes_session ON workflow_nodes (session_id)
WHERE
  session_id IS NOT NULL;

CREATE TRIGGER workflow_nodes_immutable_definition
BEFORE UPDATE ON workflow_nodes
WHEN OLD.workflow_id IS NOT NEW.workflow_id
  OR OLD.step_index IS NOT NEW.step_index
  OR OLD.phase IS NOT NEW.phase
  OR OLD.title IS NOT NEW.title
  OR OLD.instructions IS NOT NEW.instructions
  OR OLD.inputs IS NOT NEW.inputs
  OR OLD.output IS NOT NEW.output
  OR OLD.execution_profile_id IS NOT NEW.execution_profile_id
BEGIN
    SELECT RAISE(ABORT, 'accepted workflow node definitions are immutable');
END;
