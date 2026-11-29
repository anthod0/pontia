ALTER TABLE workflows ADD COLUMN target_kind TEXT NOT NULL DEFAULT 'session'
    CHECK (target_kind IN ('session', 'application'));
ALTER TABLE workflows ADD COLUMN target_application_id TEXT
    CHECK ((target_kind = 'application') = (target_application_id IS NOT NULL));
ALTER TABLE workflows ADD COLUMN target_id TEXT NOT NULL DEFAULT '';
UPDATE workflows SET target_id = initiator_session_id;
