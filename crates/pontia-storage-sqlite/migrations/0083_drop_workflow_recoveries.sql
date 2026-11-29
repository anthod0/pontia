UPDATE workflows SET state = 'failed' WHERE state = 'recovering';
DROP TABLE workflow_recoveries;
DROP TABLE workflow_runtime_snapshots;
ALTER TABLE workflow_session_snapshots DROP COLUMN has_agent_binding;
ALTER TABLE workflow_session_snapshots DROP COLUMN has_unsettled_input;
