CREATE TABLE agent_client_version_cache (
    client_type TEXT NOT NULL,
    client_key TEXT NOT NULL,
    local_version TEXT,
    local_checked_at TEXT,
    latest_version TEXT,
    latest_checked_at TEXT,
    etag TEXT,
    release_url TEXT,
    check_status TEXT NOT NULL DEFAULT 'unknown'
        CHECK (check_status IN ('up_to_date', 'update_available', 'unknown', 'unsupported')),
    check_error TEXT,
    next_retry_at TEXT,
    PRIMARY KEY (client_type, client_key)
);

INSERT INTO agent_client_version_cache (client_type, client_key, local_version, local_checked_at)
SELECT client_type, client_key, version, version_checked_at FROM agent_clients
WHERE version IS NOT NULL OR version_checked_at IS NOT NULL;
