CREATE TABLE triggers (
    trigger_id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL CHECK (length(trim(name)) > 0 AND length(name) <= 120),

    source_kind TEXT NOT NULL CHECK (source_kind IN ('system_load')),
    source_config TEXT NOT NULL CHECK (
        json_valid(source_config) AND json_type(source_config) = 'object'
    ),

    action_kind TEXT NOT NULL DEFAULT 'notify' CHECK (action_kind IN ('notify')),
    action_config TEXT NOT NULL DEFAULT '{}' CHECK (
        json_valid(action_config) AND json_type(action_config) = 'object'
    ),

    target_kind TEXT NOT NULL CHECK (target_kind IN ('session', 'application')),
    target_application_id TEXT CHECK (
        (target_kind = 'application') = (target_application_id IS NOT NULL)
    ),
    target_id TEXT NOT NULL CHECK (length(trim(target_id)) > 0),
    target_version INTEGER NOT NULL DEFAULT 1 CHECK (target_version >= 1),

    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    disabled_reason TEXT CHECK (
        (enabled = 1 AND disabled_reason IS NULL)
        OR (enabled = 0 AND disabled_reason IS NOT NULL AND disabled_reason IN (
            'manual', 'bot_deleted', 'topic_archived', 'target_unavailable'
        ))
    ),

    poll_interval_sec INTEGER CHECK (
        poll_interval_sec IS NULL OR poll_interval_sec BETWEEN 5 AND 86400
    ),
    cooldown_sec INTEGER NOT NULL DEFAULT 300 CHECK (cooldown_sec BETWEEN 0 AND 86400),

    source_state TEXT NOT NULL DEFAULT '{}' CHECK (
        json_valid(source_state) AND json_type(source_state) = 'object'
    ),

    last_checked_at TEXT,
    next_check_at TEXT,
    last_triggered_at TEXT,
    cooldown_until TEXT,
    last_error TEXT,
    consecutive_errors INTEGER NOT NULL DEFAULT 0 CHECK (consecutive_errors >= 0),

    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX idx_triggers_enabled_next_check
    ON triggers(next_check_at, trigger_id)
    WHERE enabled = 1 AND poll_interval_sec IS NOT NULL;

CREATE INDEX idx_triggers_target
    ON triggers(target_kind, target_application_id, target_id);

CREATE TABLE trigger_events (
    event_id TEXT PRIMARY KEY NOT NULL,
    trigger_id TEXT NOT NULL REFERENCES triggers(trigger_id) ON DELETE CASCADE,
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

CREATE INDEX idx_trigger_events_trigger_time
    ON trigger_events(trigger_id, occurred_at DESC, event_id DESC);

CREATE UNIQUE INDEX idx_trigger_events_dedup
    ON trigger_events(trigger_id, dedup_key)
    WHERE dedup_key IS NOT NULL;
