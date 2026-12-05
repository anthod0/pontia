ALTER TABLE workflow_nodes ADD COLUMN pause_turn_id TEXT;
ALTER TABLE turns ADD COLUMN continuation_queued INTEGER NOT NULL DEFAULT 0 CHECK (continuation_queued IN (0, 1));
