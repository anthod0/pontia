ALTER TABLE schedule_runs RENAME TO previous_schedule_runs;
ALTER TABLE schedules RENAME TO previous_schedules;

CREATE TABLE schedules (
    schedule_id TEXT PRIMARY KEY NOT NULL,
    cron_expr TEXT NOT NULL CHECK (length(trim(cron_expr)) > 0),
    profile_id TEXT CHECK (length(trim(profile_id)) > 0),
    workspace_id TEXT NOT NULL CHECK (length(trim(workspace_id)) > 0),
    prompt TEXT CHECK (length(trim(prompt)) > 0),
    delivery_target_kind TEXT NOT NULL CHECK (delivery_target_kind IN ('bot', 'session')),
    delivery_target_id TEXT NOT NULL CHECK (length(trim(delivery_target_id)) > 0),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    kind TEXT NOT NULL DEFAULT 'session' CHECK (kind IN ('session', 'workflow')),
    overlap_policy TEXT NOT NULL DEFAULT 'allow' CHECK (overlap_policy IN ('allow', 'skip', 'cancel_previous')),
    workflow_spec TEXT CHECK (workflow_spec IS NULL OR (
        json_valid(workflow_spec) AND json_type(workflow_spec, '$.title') IS 'text'
        AND json_type(workflow_spec, '$.nodes') IS 'array'
    )),
    CHECK ((kind = 'session' AND profile_id IS NOT NULL AND prompt IS NOT NULL AND workflow_spec IS NULL)
        OR (kind = 'workflow' AND profile_id IS NULL AND prompt IS NULL AND workflow_spec IS NOT NULL))
);

CREATE TABLE schedule_runs (
    run_id TEXT PRIMARY KEY NOT NULL,
    schedule_id TEXT NOT NULL REFERENCES schedules(schedule_id) ON DELETE CASCADE,
    session_id TEXT,
    scheduled_for TEXT NOT NULL,
    created_at TEXT NOT NULL,
    workflow_id TEXT,
    skip_reason TEXT,
    CHECK ((session_id IS NOT NULL) + (workflow_id IS NOT NULL) + (skip_reason IS NOT NULL) = 1)
);

INSERT INTO schedules (schedule_id, cron_expr, profile_id, workspace_id, prompt, delivery_target_kind, delivery_target_id, enabled, created_at, updated_at)
SELECT schedule_id, cron_expr, profile_id, workspace_id, prompt, delivery_target_kind, delivery_target_id, enabled, created_at, updated_at FROM previous_schedules;
INSERT INTO schedule_runs (run_id, schedule_id, session_id, scheduled_for, created_at)
SELECT run_id, schedule_id, session_id, scheduled_for, created_at FROM previous_schedule_runs;

DROP TABLE previous_schedule_runs;
DROP TABLE previous_schedules;
CREATE UNIQUE INDEX schedule_runs_slot ON schedule_runs(schedule_id, scheduled_for);

ALTER TABLE workflows RENAME COLUMN initiator_session_id TO previous_initiator;
ALTER TABLE workflows ADD COLUMN initiator_session_id TEXT;
UPDATE workflows SET initiator_session_id = previous_initiator;
ALTER TABLE workflows DROP COLUMN previous_initiator;
ALTER TABLE workflows ADD COLUMN origin_application_id TEXT;
ALTER TABLE workflows ADD COLUMN origin_ref TEXT
    CHECK ((origin_application_id IS NULL) = (origin_ref IS NULL));
ALTER TABLE workflows ADD COLUMN session_mode TEXT
    CHECK (session_mode IS NULL OR session_mode IN ('default', 'yolo', 'restricted'));
CREATE UNIQUE INDEX workflows_origin ON workflows(origin_application_id, origin_ref)
    WHERE origin_application_id IS NOT NULL;
