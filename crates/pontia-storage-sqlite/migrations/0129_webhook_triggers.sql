-- run_migrations disables foreign keys before SQLx starts this transaction.
PRAGMA foreign_keys = OFF;
CREATE TEMP TABLE migration_check (violations INTEGER CHECK (violations = 0));
INSERT INTO migration_check SELECT * FROM pragma_foreign_keys;

CREATE TABLE triggers_new (
    trigger_id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL CHECK (length(trim(name)) > 0 AND length(name) <= 120),

    source_kind TEXT NOT NULL CHECK (source_kind IN ('system_load', 'webhook')),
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

INSERT INTO triggers_new SELECT * FROM triggers;
DROP TABLE triggers;
ALTER TABLE triggers_new RENAME TO triggers;

CREATE INDEX idx_triggers_enabled_next_check
    ON triggers(next_check_at, trigger_id)
    WHERE enabled = 1 AND poll_interval_sec IS NOT NULL;

CREATE INDEX idx_triggers_target
    ON triggers(target_kind, target_application_id, target_id);

CREATE TABLE webhook_hooks (
    trigger_id TEXT PRIMARY KEY NOT NULL REFERENCES triggers(trigger_id) ON DELETE CASCADE,
    hook_id TEXT NOT NULL UNIQUE CHECK (length(hook_id) = 36),
    edge_id TEXT NOT NULL CHECK (length(edge_id) = 36),
    edge_origin TEXT NOT NULL CHECK (edge_origin LIKE 'https://%'),
    routing_token TEXT NOT NULL CHECK (length(routing_token) > 0),
    token_issued_at TEXT NOT NULL,
    token_expires_at TEXT NOT NULL,
    rotated_at TEXT,
    last_received_at TEXT,
    last_ping_at TEXT,
    last_auth_error TEXT,
    last_auth_error_at TEXT,
    ignored_count INTEGER NOT NULL DEFAULT 0 CHECK (ignored_count >= 0),
    auth_failure_count INTEGER NOT NULL DEFAULT 0 CHECK (auth_failure_count >= 0)
);

CREATE UNIQUE INDEX idx_webhook_hooks_hook_id ON webhook_hooks(hook_id);

INSERT INTO migration_check SELECT count(*) FROM pragma_foreign_key_check;
DROP TABLE migration_check;
PRAGMA foreign_keys = ON;
