CREATE TABLE mcp_servers (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    transport TEXT NOT NULL CHECK (transport IN ('stdio', 'http', 'sse')),
    command TEXT,
    args_json TEXT,
    url TEXT,
    env_json TEXT,
    headers_json TEXT,
    workspace_ids_json TEXT CHECK (workspace_ids_json IS NULL OR (
        json_type(workspace_ids_json) = 'array'
        AND (enabled = 0 OR json_array_length(workspace_ids_json) > 0)
    )),
    clients_json TEXT CHECK (clients_json IS NULL OR (
        json_type(clients_json) = 'array' AND json_array_length(clients_json) > 0
    )),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
