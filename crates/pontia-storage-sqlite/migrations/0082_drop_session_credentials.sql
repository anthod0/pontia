UPDATE sessions SET metadata = json_remove(metadata, '$.' || json_quote(credential_env))
WHERE credential_env IS NOT NULL;

ALTER TABLE sessions DROP COLUMN credential_env;
ALTER TABLE sessions DROP COLUMN credential_sha256;
