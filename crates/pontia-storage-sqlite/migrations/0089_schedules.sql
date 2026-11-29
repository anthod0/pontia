CREATE TABLE schedules (
    schedule_id TEXT PRIMARY KEY NOT NULL,
    cron_expr TEXT NOT NULL CHECK (length(trim(cron_expr)) > 0),
    profile_id TEXT NOT NULL CHECK (length(trim(profile_id)) > 0),
    workspace_id TEXT NOT NULL CHECK (length(trim(workspace_id)) > 0),
    prompt TEXT NOT NULL CHECK (length(trim(prompt)) > 0),
    delivery_target_kind TEXT NOT NULL CHECK (delivery_target_kind IN ('bot', 'session')),
    delivery_target_id TEXT NOT NULL CHECK (length(trim(delivery_target_id)) > 0),
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE schedule_runs (
    run_id TEXT PRIMARY KEY NOT NULL,
    schedule_id TEXT NOT NULL REFERENCES schedules(schedule_id) ON DELETE CASCADE,
    session_id TEXT NOT NULL,
    scheduled_for TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE UNIQUE INDEX schedule_runs_slot ON schedule_runs(schedule_id, scheduled_for);
