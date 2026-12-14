ALTER TABLE mcp_servers ADD COLUMN auth_mode TEXT NOT NULL DEFAULT 'none'
    CHECK (auth_mode IN ('none', 'oauth') AND (transport <> 'stdio' OR auth_mode = 'none'));

CREATE TABLE mcp_server_oauth (
    server_id TEXT PRIMARY KEY NOT NULL REFERENCES mcp_servers(id) ON DELETE CASCADE,
    manual_client_id TEXT,
    manual_client_secret_id TEXT,
    scopes TEXT NOT NULL DEFAULT '[]' CHECK (json_type(scopes) = 'array'),
    resource TEXT,
    authorization_server TEXT,
    authorization_endpoint TEXT,
    token_endpoint TEXT,
    registration_endpoint TEXT,
    revocation_endpoint TEXT,
    token_endpoint_auth_method TEXT,
    dcr_client_id TEXT,
    dcr_client_secret_id TEXT,
    dcr_client_secret_expires_at INTEGER,
    dcr_redirect_uri TEXT,
    access_token_secret_id TEXT,
    refresh_token_secret_id TEXT,
    token_type TEXT,
    granted_scope TEXT,
    access_token_expires_at INTEGER,
    authorized_at INTEGER,
    last_refresh_error TEXT,
    updated_at TEXT NOT NULL
);
