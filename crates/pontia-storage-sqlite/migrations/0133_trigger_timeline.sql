ALTER TABLE trigger_events RENAME TO old_trigger_events;

CREATE TABLE trigger_events (
    event_id TEXT PRIMARY KEY NOT NULL,
    trigger_id TEXT REFERENCES triggers(trigger_id) ON DELETE SET NULL,
    trigger_name TEXT NOT NULL,
    source_kind TEXT NOT NULL,
    note TEXT,
    timeline_ms INTEGER GENERATED ALWAYS AS (CAST(round(unixepoch(occurred_at, 'subsec') * 1000) AS INTEGER)) VIRTUAL,
    event_kind TEXT NOT NULL CHECK (event_kind IN ('fired', 'recovered', 'test', 'suppressed')),
    dedup_key TEXT CHECK (dedup_key IS NULL OR length(trim(dedup_key)) > 0),
    summary TEXT NOT NULL CHECK (length(trim(summary)) > 0),
    payload TEXT NOT NULL DEFAULT '{}' CHECK (
        json_valid(payload) AND json_type(payload) = 'object'
    ),
    action_kind TEXT NOT NULL CHECK (action_kind IN ('notify')),
    target_kind TEXT NOT NULL CHECK (target_kind IN ('session', 'application')),
    target_application_id TEXT CHECK (
        (target_kind = 'application') = (target_application_id IS NOT NULL)
    ),
    target_id TEXT NOT NULL CHECK (length(trim(target_id)) > 0),
    delivery_status TEXT NOT NULL CHECK (delivery_status IN (
        'pending', 'delivered', 'suppressed',
        'target_unavailable', 'permanent_failure', 'retryable_failure', 'uncertain'
    )),
    delivery_error TEXT,
    occurrence_count INTEGER NOT NULL DEFAULT 1 CHECK (occurrence_count >= 1 AND (event_kind = 'suppressed' OR occurrence_count = 1)),
    occurred_at TEXT NOT NULL,
    delivered_at TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

INSERT INTO trigger_events(event_id, trigger_id, trigger_name, source_kind, note, event_kind, dedup_key, summary, payload, action_kind, target_kind, target_application_id, target_id, delivery_status, delivery_error, occurrence_count, occurred_at, delivered_at, created_at)
SELECT e.event_id, e.trigger_id, t.name, t.source_kind, json_extract(t.action_config, '$.note'), e.event_kind, e.dedup_key, e.summary, e.payload, e.action_kind, e.target_kind, e.target_application_id, e.target_id, e.delivery_status, e.delivery_error, e.occurrence_count, e.occurred_at, e.delivered_at, e.created_at
FROM old_trigger_events e JOIN triggers t USING(trigger_id);

DROP TABLE old_trigger_events;

CREATE INDEX idx_trigger_events_trigger_time
    ON trigger_events(trigger_id, occurred_at DESC, event_id DESC);

CREATE UNIQUE INDEX idx_trigger_events_dedup
    ON trigger_events(trigger_id, dedup_key)
    WHERE dedup_key IS NOT NULL;

CREATE INDEX idx_trigger_events_target_timeline
    ON trigger_events(target_kind, target_application_id, target_id, timeline_ms, event_id);
