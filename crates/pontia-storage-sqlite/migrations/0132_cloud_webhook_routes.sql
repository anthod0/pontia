UPDATE webhook_hooks SET routing_token = edge_origin || '/hooks/' || routing_token;
ALTER TABLE webhook_hooks RENAME COLUMN routing_token TO hook_url;
ALTER TABLE webhook_hooks DROP COLUMN edge_id;
ALTER TABLE webhook_hooks DROP COLUMN edge_origin;
ALTER TABLE webhook_hooks DROP COLUMN token_issued_at;
ALTER TABLE webhook_hooks DROP COLUMN token_expires_at;

UPDATE github_apps SET routing_token = edge_origin || '/hooks/' || routing_token;
ALTER TABLE github_apps RENAME COLUMN routing_token TO hook_url;
ALTER TABLE github_apps DROP COLUMN edge_id;
ALTER TABLE github_apps DROP COLUMN edge_origin;
ALTER TABLE github_apps DROP COLUMN token_issued_at;
ALTER TABLE github_apps DROP COLUMN token_expires_at;
ALTER TABLE github_apps DROP COLUMN reminded_days;

UPDATE github_manifest_sessions SET routing_token = edge_origin || '/hooks/' || routing_token;
ALTER TABLE github_manifest_sessions RENAME COLUMN routing_token TO hook_url;
ALTER TABLE github_manifest_sessions DROP COLUMN edge_id;
ALTER TABLE github_manifest_sessions DROP COLUMN edge_origin;
ALTER TABLE github_manifest_sessions DROP COLUMN token_expires_at;

UPDATE triggers SET source_state = json_remove(source_state, '$.reminded_days')
WHERE source_kind = 'webhook' AND json_type(source_state, '$.reminded_days') IS NOT NULL;

-- Require a fresh signing secret before resuming previously unsigned or bearer-authenticated rules.
UPDATE triggers
SET enabled = 0, disabled_reason = coalesce(disabled_reason, 'manual'),
    source_config = json_set(source_config, '$.auth', json_object('mode', 'hmac_sha256', 'secret_name', ''))
WHERE source_kind = 'webhook'
  AND json_extract(source_config, '$.auth.mode') NOT IN ('github_hmac_sha256', 'hmac_sha256', 'standard_webhooks');
