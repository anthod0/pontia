ALTER TABLE workflows ADD COLUMN failure TEXT;
UPDATE workflows SET failure = json_object('category', 'unknown', 'summary', failure_message)
WHERE failure_message IS NOT NULL;

ALTER TABLE workflow_nodes ADD COLUMN failure TEXT;
UPDATE workflow_nodes SET failure = json_object('category', 'unknown', 'summary', failure_message)
WHERE failure_message IS NOT NULL;
