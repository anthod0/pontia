# Local control-plane SQLite database

```sql
CREATE TABLE bots (
    bot_id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    description TEXT,
    client_type TEXT NOT NULL,
    client_key TEXT NOT NULL,
    model TEXT NOT NULL,
    current_session_id TEXT,
    created_at TEXT NOT NULL
        DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL
        DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    awaiting_reply INTEGER NOT NULL DEFAULT 0 CHECK (awaiting_reply IN (0, 1)),
    awaiting_reply_after INTEGER,
    avatar_shape TEXT NOT NULL DEFAULT 'classic',
    avatar_color TEXT NOT NULL DEFAULT 'blue',
    idle_since TEXT,
    idle_turn_id TEXT,
    reasoning_effort TEXT,
    archived_at TEXT
);

CREATE TABLE bot_messages (
    id TEXT PRIMARY KEY NOT NULL,
    bot_id TEXT NOT NULL REFERENCES bots(bot_id),
    kind TEXT NOT NULL CHECK (kind IN ('user_input', 'bot_reply')),
    content TEXT NOT NULL,
    created_at TEXT NOT NULL
        DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    status TEXT NOT NULL DEFAULT 'normal'
        CHECK (status = 'normal' OR (status = 'failed' AND kind = 'user_input')),
    timeline_ms INTEGER GENERATED ALWAYS AS (
    unixepoch(substr(created_at, 1, 19) ||
        CASE WHEN substr(created_at, -1) = 'Z' THEN 'Z' ELSE substr(created_at, -6) END) * 1000
    + CASE WHEN substr(created_at, 20, 1) = '.' THEN
        CAST(substr(substr(created_at, 21, length(created_at) - 20 -
            CASE WHEN substr(created_at, -1) = 'Z' THEN 1 ELSE 6 END) || '000', 1, 3) AS INTEGER)
      ELSE 0 END
) VIRTUAL,
    link_source TEXT
        CHECK (link_source IS NULL OR (kind = 'user_input' AND link_source IN ('quote', 'bot'))),
    bookmarked_at TEXT,
    no_reply INTEGER NOT NULL DEFAULT 0,
    failure TEXT
);

CREATE VIRTUAL TABLE bot_message_fts USING fts5(content, tokenize = 'ascii');

CREATE TABLE bot_message_fts_pending (
    message_rowid INTEGER PRIMARY KEY
);

CREATE TRIGGER bot_message_fts_insert AFTER INSERT ON bot_messages BEGIN
    INSERT INTO bot_message_fts_pending VALUES (NEW.rowid);
END;

CREATE TRIGGER bot_message_fts_update AFTER UPDATE OF content ON bot_messages BEGIN
    DELETE FROM bot_message_fts WHERE rowid = OLD.rowid;
    INSERT OR IGNORE INTO bot_message_fts_pending VALUES (NEW.rowid);
END;

CREATE TRIGGER bot_message_fts_delete AFTER DELETE ON bot_messages BEGIN
    DELETE FROM bot_message_fts WHERE rowid = OLD.rowid;
    DELETE FROM bot_message_fts_pending WHERE message_rowid = OLD.rowid;
END;

CREATE TABLE bot_notices (
    id TEXT PRIMARY KEY NOT NULL,
    bot_id TEXT NOT NULL REFERENCES bots(bot_id) ON DELETE CASCADE,
    topic_id TEXT REFERENCES bot_topics(id) ON DELETE CASCADE,
    session_id TEXT,
    turn_id TEXT,
    message_id TEXT,
    kind TEXT NOT NULL,
    failure TEXT NOT NULL,
    created_at TEXT NOT NULL,
    timeline_ms INTEGER NOT NULL
);

CREATE INDEX idx_bot_notices_scope_time ON bot_notices(bot_id, topic_id, timeline_ms, id);

CREATE INDEX idx_bot_messages_bookmarked ON bot_messages(bot_id, bookmarked_at DESC, id DESC)
    WHERE bookmarked_at IS NOT NULL;

CREATE TABLE bot_peer_messages (
    id TEXT PRIMARY KEY NOT NULL,
    thread_id TEXT NOT NULL,
    reply_to_id TEXT,
    from_bot_id TEXT NOT NULL REFERENCES bots(bot_id) ON DELETE CASCADE,
    to_bot_id TEXT NOT NULL REFERENCES bots(bot_id) ON DELETE CASCADE,
    from_topic_id TEXT,
    to_topic_id TEXT,
    content TEXT NOT NULL,
    hop INTEGER NOT NULL CHECK (typeof(hop) = 'integer' AND hop BETWEEN 1 AND 10),
    delivery_status TEXT NOT NULL DEFAULT 'pending'
        CHECK (delivery_status IN ('pending', 'accepted', 'queued', 'failed', 'unknown')),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    timeline_ms INTEGER GENERATED ALWAYS AS (CAST(round(unixepoch(created_at, 'subsec') * 1000) AS INTEGER)) VIRTUAL,
    last_user_message_id TEXT NOT NULL,
    endpoint_pair TEXT GENERATED ALWAYS AS (
        json_array(
            min(json_array(from_bot_id, from_topic_id), json_array(to_bot_id, to_topic_id)),
            max(json_array(from_bot_id, from_topic_id), json_array(to_bot_id, to_topic_id))
        )
    ) VIRTUAL,
    failure TEXT,
    UNIQUE (id, thread_id, endpoint_pair),
    FOREIGN KEY (reply_to_id, thread_id, endpoint_pair) REFERENCES bot_peer_messages(id, thread_id, endpoint_pair),
    FOREIGN KEY (from_bot_id, from_topic_id) REFERENCES bot_topics(bot_id, id) ON DELETE CASCADE,
    FOREIGN KEY (to_bot_id, to_topic_id) REFERENCES bot_topics(bot_id, id) ON DELETE CASCADE,
    CHECK (from_bot_id <> to_bot_id OR from_topic_id IS NOT to_topic_id)
);

CREATE INDEX idx_peer_thread ON bot_peer_messages(thread_id, timeline_ms, id);
CREATE INDEX idx_peer_pair ON bot_peer_messages(from_bot_id, to_bot_id, last_user_message_id, timeline_ms);
CREATE INDEX idx_peer_sent ON bot_peer_messages(from_bot_id, timeline_ms, id);
CREATE INDEX idx_peer_received ON bot_peer_messages(to_bot_id, timeline_ms, id);
CREATE INDEX idx_bot_last_user ON bot_messages(bot_id) WHERE kind = 'user_input';

CREATE INDEX idx_bot_messages_bot_created
    ON bot_messages(bot_id, created_at, id);

CREATE INDEX idx_bot_messages_timeline
    ON bot_messages(bot_id, timeline_ms, id);

CREATE INDEX idx_bot_messages_latest_normal
    ON bot_messages(bot_id, timeline_ms, id) WHERE status = 'normal';

CREATE TABLE bot_message_links (
    message_id TEXT NOT NULL REFERENCES bot_messages(id) ON DELETE CASCADE,
    target_id TEXT NOT NULL REFERENCES bot_messages(id) ON DELETE CASCADE,
    PRIMARY KEY (message_id, target_id)
);

CREATE INDEX idx_bot_message_links_target ON bot_message_links(target_id);

CREATE TABLE bot_todos (
    message_id TEXT PRIMARY KEY NOT NULL REFERENCES bot_messages(id) ON DELETE CASCADE,
    state TEXT NOT NULL CHECK (state IN ('open', 'done')),
    opened_by TEXT NOT NULL CHECK (opened_by IN ('user', 'bot')),
    opened_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    resolved_by TEXT CHECK (resolved_by IN ('user', 'bot')),
    resolved_message_id TEXT REFERENCES bot_messages(id) ON DELETE SET NULL,
    resolved_at TEXT,
    CHECK (
        (state = 'open' AND resolved_by IS NULL AND resolved_at IS NULL AND resolved_message_id IS NULL)
        OR
        (state = 'done' AND resolved_by IS NOT NULL AND resolved_at IS NOT NULL)
    )
);

CREATE INDEX idx_bot_todos_open ON bot_todos(opened_at DESC, message_id DESC) WHERE state = 'open';
CREATE INDEX idx_bot_todos_done ON bot_todos(resolved_at DESC, message_id DESC) WHERE state = 'done';

CREATE TABLE bot_memories (
    id TEXT PRIMARY KEY NOT NULL,

    kind TEXT NOT NULL CHECK (kind IN (
        'user', 'fact', 'lesson'
    )),

    content TEXT NOT NULL CHECK (length(trim(content)) > 0),

    workspace_id TEXT,
    session_id TEXT,

    organized INTEGER NOT NULL DEFAULT 0 CHECK (organized IN (0, 1)),

    archived INTEGER NOT NULL DEFAULT 0
        CHECK (archived IN (0, 1)),

    importance TEXT NOT NULL DEFAULT 'normal'
        CHECK (importance IN ('low', 'normal', 'high')),

    occurred_at TEXT,

    sources TEXT,

    created_by TEXT NOT NULL
        CHECK (created_by IN ('bot', 'dreaming', 'user')),

    created_at TEXT NOT NULL
        DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL
        DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    last_read_at TEXT
);

CREATE TABLE bot_memory_embeddings (
    memory_id TEXT NOT NULL REFERENCES bot_memories(id) ON DELETE CASCADE,
    chunk_index INTEGER NOT NULL CHECK (chunk_index >= 0),
    model_id TEXT NOT NULL,
    content_hash BLOB NOT NULL CHECK (length(content_hash) = 32),
    quant_format TEXT NOT NULL CHECK (quant_format = 'i8_scale'),
    dim INTEGER NOT NULL CHECK (dim = 768),
    vector BLOB NOT NULL CHECK (length(vector) = 772),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    PRIMARY KEY (memory_id, chunk_index)
);

CREATE INDEX idx_bot_memory_embeddings_model
    ON bot_memory_embeddings(model_id, memory_id);

CREATE TABLE bot_memory_embedding_queue (
    memory_id TEXT PRIMARY KEY NOT NULL REFERENCES bot_memories(id) ON DELETE CASCADE,
    reason TEXT NOT NULL CHECK (reason IN ('create', 'update', 'restore')),
    enqueued_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    attempts INTEGER NOT NULL DEFAULT 0,
    last_error TEXT
);

CREATE TABLE bot_memory_semantic_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    model_id TEXT NOT NULL,
    terms_accepted_at TEXT,
    backfill_status TEXT NOT NULL DEFAULT 'idle'
        CHECK (backfill_status IN ('idle', 'running', 'paused', 'completed', 'failed')),
    backfill_cursor TEXT,
    backfill_processed INTEGER NOT NULL DEFAULT 0,
    backfill_total INTEGER NOT NULL DEFAULT 0,
    backfill_error TEXT,
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE bot_memory_edges (
    memory_a_id TEXT NOT NULL REFERENCES bot_memories(id),
    memory_b_id TEXT NOT NULL REFERENCES bot_memories(id),

    created_at TEXT NOT NULL
        DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),

    PRIMARY KEY (memory_a_id, memory_b_id),
    CHECK (memory_a_id < memory_b_id)
);

CREATE INDEX idx_bot_memory_edges_b
    ON bot_memory_edges(memory_b_id);

CREATE INDEX idx_bot_memories_pending
    ON bot_memories(id) WHERE archived = 0 AND organized = 0;

CREATE INDEX idx_bot_memories_active
    ON bot_memories(workspace_id, kind, updated_at DESC)
    WHERE archived = 0;

CREATE INDEX idx_bot_memories_session
    ON bot_memories(session_id)
    WHERE session_id IS NOT NULL;

CREATE TRIGGER bot_user_memory_limit_insert
BEFORE INSERT ON bot_memories
WHEN NEW.kind = 'user' AND NEW.archived = 0
    AND (SELECT count(*) FROM bot_memories WHERE kind = 'user' AND archived = 0) >= 30
BEGIN
    SELECT RAISE(ABORT, 'bot_user_memory_limit');
END;

CREATE TRIGGER bot_user_memory_limit_update
BEFORE UPDATE OF archived, kind ON bot_memories
WHEN NEW.kind = 'user' AND NEW.archived = 0
    AND (OLD.kind <> 'user' OR OLD.archived <> 0)
    AND (SELECT count(*) FROM bot_memories WHERE kind = 'user' AND archived = 0) >= 30
BEGIN
    SELECT RAISE(ABORT, 'bot_user_memory_limit');
END;

CREATE VIRTUAL TABLE bot_memory_fts USING fts5(content, tokenize = 'ascii');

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

CREATE TABLE agent_clients (
    client_type TEXT NOT NULL,
    client_key TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    version TEXT,
    version_checked_at TEXT,
    model_catalog TEXT,
    PRIMARY KEY (client_type, client_key)
);

-- session.created payloads store the Session mode as default, yolo, memory, or bot.
CREATE TABLE events (
  event_id TEXT PRIMARY KEY NOT NULL,
  session_id TEXT NOT NULL,
  turn_id TEXT,
  source TEXT NOT NULL,
  client_type TEXT NOT NULL,
  event_type TEXT NOT NULL,
  occurred_at TEXT NOT NULL,
  payload TEXT NOT NULL DEFAULT '{}',
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  timeline_boundary TEXT,
  turn_topology TEXT,
  report_key TEXT,
    timeline_ms INTEGER GENERATED ALWAYS AS (
    unixepoch(substr(occurred_at, 1, 19) ||
        CASE WHEN substr(occurred_at, -1) = 'Z' THEN 'Z' ELSE substr(occurred_at, -6) END) * 1000
    + CASE WHEN substr(occurred_at, 20, 1) = '.' THEN
        CAST(substr(substr(occurred_at, 21, length(occurred_at) - 20 -
            CASE WHEN substr(occurred_at, -1) = 'Z' THEN 1 ELSE 6 END) || '000', 1, 3) AS INTEGER)
      ELSE 0 END
) VIRTUAL
);

-- Bot application_ref values use <kind>:<bot_id>:<uuid> for main, helper, retrieval and dreaming.
CREATE TABLE sessions (
    session_id TEXT PRIMARY KEY NOT NULL,
    client_type TEXT NOT NULL,
    workspace_ref TEXT,
    state TEXT NOT NULL,
    current_turn_id TEXT,
    state_version INTEGER NOT NULL DEFAULT 0,
    metadata TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
, workspace_id TEXT REFERENCES workspaces(workspace_id), handle TEXT, description TEXT, title TEXT, pinned_at TEXT, archived_at TEXT, application_id TEXT, application_ref TEXT, runtime_environment TEXT NOT NULL DEFAULT '{}', exit_when_done INTEGER NOT NULL DEFAULT 0 CHECK (exit_when_done IN (0, 1)), session_token TEXT NOT NULL DEFAULT '', failure TEXT NULL);

CREATE TABLE turns (
  turn_id TEXT PRIMARY KEY NOT NULL,
  session_id TEXT NOT NULL,
  state TEXT NOT NULL, -- queued, running, completed, failed, interrupted
  state_version INTEGER NOT NULL DEFAULT 0,
  input_summary TEXT,
  output_summary TEXT,
  metadata TEXT NOT NULL DEFAULT '{}',
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  head_cursor TEXT,
  tail_cursor TEXT,
  parent_turn_id TEXT,
  topology_status TEXT NOT NULL DEFAULT 'unknown',
  continuation_queued INTEGER NOT NULL DEFAULT 0 CHECK (continuation_queued IN (0, 1)),
  failure TEXT NULL,
  FOREIGN KEY (session_id) REFERENCES sessions (session_id)
);

CREATE TABLE workspaces (
  workspace_id TEXT PRIMARY KEY NOT NULL,
  canonical_path TEXT NOT NULL UNIQUE,
  display_path TEXT NOT NULL,
  name TEXT,
  description TEXT,
  state TEXT NOT NULL DEFAULT 'active',
  metadata TEXT NOT NULL DEFAULT '{}',
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  last_used_at TEXT
);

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
    updated_at TEXT NOT NULL,
    auth_mode TEXT NOT NULL DEFAULT 'none'
    CHECK (auth_mode IN ('none', 'oauth') AND (transport <> 'stdio' OR auth_mode = 'none')),
    preset_id TEXT
);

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

CREATE TABLE tasks (
  task_id TEXT PRIMARY KEY NOT NULL,
  state TEXT NOT NULL,
  input TEXT NOT NULL,
  workspace_id TEXT,
  session_id TEXT,
  turn_id TEXT,
  routing_state TEXT NOT NULL DEFAULT 'pending',
  routing_reason TEXT,
  routing_confidence REAL,
  metadata TEXT NOT NULL DEFAULT '{}',
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  FOREIGN KEY (workspace_id) REFERENCES workspaces (workspace_id),
  FOREIGN KEY (session_id) REFERENCES sessions (session_id),
  FOREIGN KEY (turn_id) REFERENCES turns (turn_id)
);

CREATE TABLE task_events (
  event_id TEXT PRIMARY KEY NOT NULL,
  task_id TEXT NOT NULL,
  event_type TEXT NOT NULL,
  payload TEXT NOT NULL DEFAULT '{}',
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  FOREIGN KEY (task_id) REFERENCES tasks (task_id)
);

CREATE TABLE inbox_messages (
  message_id TEXT PRIMARY KEY NOT NULL,
  session_id TEXT NOT NULL REFERENCES sessions (session_id),
  input_summary TEXT NOT NULL,
  metadata TEXT NOT NULL DEFAULT '{}',
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  priority INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE agent_profiles (
  profile_id TEXT NOT NULL PRIMARY KEY,
  name TEXT NOT NULL,
  description TEXT,
  client_type TEXT,
  client_key TEXT,
  model TEXT CHECK (
      (client_type IS NULL AND client_key IS NULL AND model IS NULL)
      OR (client_type IS NOT NULL AND client_key IS NOT NULL AND model IS NOT NULL)
  ),
  system_prompt TEXT,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  reasoning_effort TEXT CHECK (reasoning_effort IS NULL OR model IS NOT NULL),
  use_yolo INTEGER NOT NULL DEFAULT 0 CHECK (use_yolo IN (0, 1))
);

CREATE TABLE agent_bindings (
  id TEXT PRIMARY KEY NOT NULL,
  session_id TEXT NOT NULL,
  client_type TEXT NOT NULL,
  launch_cwd TEXT NOT NULL,
  client_session_key TEXT NOT NULL,
  metadata TEXT NOT NULL DEFAULT '{}',
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  discovered BOOLEAN NOT NULL DEFAULT FALSE,
  client_session_file TEXT,
  FOREIGN KEY (session_id) REFERENCES sessions (session_id),
  UNIQUE (session_id, client_type, client_session_key)
);

CREATE TABLE workspace_git_status (
  workspace_id TEXT PRIMARY KEY NOT NULL REFERENCES workspaces (workspace_id) ON DELETE CASCADE,
  repo_root TEXT,
  branch TEXT,
  upstream TEXT,
  ahead INTEGER NOT NULL DEFAULT 0,
  behind INTEGER NOT NULL DEFAULT 0,
  staged_count INTEGER NOT NULL DEFAULT 0,
  unstaged_count INTEGER NOT NULL DEFAULT 0,
  untracked_count INTEGER NOT NULL DEFAULT 0,
  conflicted_count INTEGER NOT NULL DEFAULT 0,
  clean INTEGER NOT NULL DEFAULT 1,
  state TEXT NOT NULL,
  failure TEXT,
  observed_at TEXT NOT NULL,
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE session_lineage (
  child_session_id TEXT PRIMARY KEY NOT NULL,
  parent_session_id TEXT NOT NULL,
  relation_type TEXT NOT NULL,
  forked_from_turn_id TEXT,
  forked_from_client_node_id TEXT,
  parent_client_session_key TEXT,
  child_client_session_key TEXT,
  metadata TEXT NOT NULL DEFAULT '{}',
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  FOREIGN KEY (child_session_id) REFERENCES sessions (session_id) ON DELETE CASCADE,
  FOREIGN KEY (parent_session_id) REFERENCES sessions (session_id) ON DELETE CASCADE,
  CHECK (relation_type IN ('fork'))
);

CREATE TABLE workflows (
    workflow_id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    cwd TEXT NOT NULL,
    state TEXT NOT NULL,
    failure_message TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    started_at TEXT,
    completed_at TEXT
, target_kind TEXT NOT NULL DEFAULT 'session'
    CHECK (target_kind IN ('session', 'application')), target_application_id TEXT
    CHECK ((target_kind = 'application') = (target_application_id IS NOT NULL)), target_id TEXT NOT NULL DEFAULT '',
    definition_revision INTEGER NOT NULL DEFAULT 1 CHECK (definition_revision >= 1),
    cancelled_at TEXT,
    report_revision INTEGER NOT NULL DEFAULT 0 CHECK (report_revision >= 0),
    delivered_report_revision INTEGER NOT NULL DEFAULT 0
      CHECK (delivered_report_revision >= 0 AND delivered_report_revision <= report_revision),
    initiator_session_id TEXT,
    origin_application_id TEXT,
    origin_ref TEXT CHECK ((origin_application_id IS NULL) = (origin_ref IS NULL)),
    failure TEXT,
    session_mode TEXT CHECK (session_mode IS NULL OR session_mode IN ('default', 'yolo'))
);

CREATE UNIQUE INDEX workflows_origin ON workflows(origin_application_id, origin_ref)
    WHERE origin_application_id IS NOT NULL;

CREATE TABLE workflow_nodes (
  node_id TEXT PRIMARY KEY NOT NULL,
  workflow_id TEXT NOT NULL,
  node_key TEXT NOT NULL DEFAULT '',
  depends_on TEXT NOT NULL DEFAULT '[]'
    CHECK (json_valid(depends_on) AND json_type(depends_on) = 'array'),
  step_index INTEGER NOT NULL CHECK (step_index >= 0),
  title TEXT NOT NULL,
  instructions TEXT NOT NULL,
  execution_profile_id TEXT,
  session_id TEXT,
  completed_at TEXT,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  phase TEXT NOT NULL DEFAULT '', final_reply TEXT, blocked_reason TEXT,
  activating INTEGER NOT NULL DEFAULT 0 CHECK (activating IN (0, 1)),
  failure_message TEXT,
  pause_turn_id TEXT,
  failure TEXT,
  FOREIGN KEY (workflow_id) REFERENCES workflows (workflow_id),
  UNIQUE (workflow_id, step_index)
);

CREATE UNIQUE INDEX idx_workflow_nodes_key ON workflow_nodes (workflow_id, node_key);

CREATE TABLE native_turn_bindings (
  session_id TEXT NOT NULL REFERENCES sessions (session_id) ON DELETE CASCADE,
  client_turn_id TEXT NOT NULL,
  turn_id TEXT NOT NULL UNIQUE,
  PRIMARY KEY (session_id, client_turn_id)
);

CREATE TABLE interactions (
  interaction_id TEXT PRIMARY KEY,
  session_id TEXT NOT NULL REFERENCES sessions (session_id),
  turn_id TEXT REFERENCES turns (turn_id),
  type TEXT NOT NULL CHECK (type IN ('choice', 'multi_select', 'text')),
  title TEXT NOT NULL,
  description TEXT,
  options TEXT NOT NULL,
  allows_custom_text INTEGER NOT NULL DEFAULT 0 CHECK (allows_custom_text IN (0, 1)),
  state TEXT NOT NULL CHECK (state IN ('pending', 'resolving', 'resolved', 'expired')),
  response TEXT,
  requested_at TEXT NOT NULL,
  resolved_at TEXT,
  report_key TEXT,
  authorization_digest TEXT,
  settlement_report_key TEXT,
  settlement_outcome TEXT,
  CHECK (
    (state = 'resolved' AND response IS NOT NULL AND resolved_at IS NOT NULL)
    OR (state <> 'resolved' AND response IS NULL AND resolved_at IS NULL)
  )
);

CREATE UNIQUE INDEX idx_interactions_report_key ON interactions (session_id, report_key) WHERE report_key IS NOT NULL;
CREATE UNIQUE INDEX idx_interactions_settlement_key ON interactions(session_id, settlement_report_key) WHERE settlement_report_key IS NOT NULL;
CREATE INDEX idx_interactions_session_order ON interactions (session_id, requested_at, interaction_id);
CREATE INDEX idx_interactions_session_state_order ON interactions (session_id, state, requested_at, interaction_id);

CREATE TABLE session_runtimes (
  runtime_id TEXT PRIMARY KEY NOT NULL,
  session_id TEXT NOT NULL REFERENCES sessions (session_id) ON DELETE CASCADE,
  role TEXT NOT NULL,
  state TEXT NOT NULL CHECK (state IN ('starting', 'running', 'exited')),
  start_command TEXT,
  process_fingerprint TEXT,
  created_at TEXT NOT NULL
);

CREATE INDEX idx_events_session_id ON events (session_id, created_at, event_id);

CREATE INDEX idx_events_type_timeline
    ON events(session_id, timeline_ms, event_id)
    WHERE event_type IN ('turn.failed', 'session.error', 'session.exited');

CREATE INDEX idx_events_turn_id ON events (turn_id, created_at, event_id)
WHERE
  turn_id IS NOT NULL;

CREATE INDEX idx_turns_session_id ON turns (session_id, created_at, turn_id);

CREATE INDEX idx_turns_active_session
    ON turns(session_id) WHERE state IN ('queued', 'running');

CREATE INDEX idx_workspaces_last_used ON workspaces (last_used_at, workspace_id);

CREATE INDEX idx_sessions_workspace ON sessions (workspace_id, state, updated_at, session_id);

CREATE INDEX idx_tasks_state_created ON tasks (state, created_at, task_id);

CREATE INDEX idx_tasks_workspace ON tasks (workspace_id, created_at, task_id);

CREATE INDEX idx_tasks_session ON tasks (session_id, created_at, task_id);

CREATE INDEX idx_task_events_task ON task_events (task_id, created_at, event_id);

CREATE INDEX idx_inbox_messages_session_priority_created ON inbox_messages (
  session_id,
  priority DESC,
  created_at
);

CREATE UNIQUE INDEX idx_sessions_workspace_handle ON sessions (workspace_id, handle)
WHERE
  handle IS NOT NULL
  AND state NOT IN ('exited', 'error');

CREATE INDEX idx_agent_bindings_session ON agent_bindings (session_id, id);

CREATE INDEX idx_agent_bindings_identity ON agent_bindings (client_type, launch_cwd, client_session_key);

CREATE INDEX idx_session_lineage_parent ON session_lineage (parent_session_id, created_at, child_session_id);

CREATE INDEX idx_sessions_management_list ON sessions (archived_at, pinned_at, updated_at, session_id);

CREATE UNIQUE INDEX idx_agent_bindings_one_per_session ON agent_bindings (session_id);

CREATE UNIQUE INDEX idx_agent_bindings_unique_client_identity ON agent_bindings (client_type, client_session_key);

CREATE INDEX idx_workflow_nodes_session ON workflow_nodes (session_id)
WHERE
  session_id IS NOT NULL;

CREATE INDEX idx_session_runtimes_session ON session_runtimes (session_id);


CREATE INDEX idx_sessions_active_updated ON sessions (updated_at DESC, session_id DESC)
WHERE
  archived_at IS NULL
  AND state NOT IN ('exited', 'error');

CREATE INDEX idx_sessions_unarchived_updated ON sessions (updated_at DESC, session_id DESC)
WHERE
  archived_at IS NULL;

CREATE INDEX idx_sessions_workspace_unarchived_updated ON sessions (workspace_id, updated_at DESC, session_id DESC)
WHERE
  archived_at IS NULL;

CREATE UNIQUE INDEX idx_events_report_key ON events (session_id, event_type, report_key)
WHERE
  report_key IS NOT NULL;
CREATE TABLE event_subscriptions (
    subscriber_id TEXT PRIMARY KEY NOT NULL,
    cursor_position INTEGER NOT NULL DEFAULT 0 CHECK (cursor_position >= 0),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE domain_event_positions (
    position INTEGER PRIMARY KEY AUTOINCREMENT,
    event_id TEXT NOT NULL UNIQUE
);

CREATE TRIGGER events_assign_position AFTER INSERT ON events BEGIN
    INSERT INTO domain_event_positions(event_id) VALUES (NEW.event_id);
END;

CREATE VIEW fresh_session_token AS
WITH RECURSIVE digits(token, n) AS (
    VALUES ('pst_v1_', 0)
    UNION ALL
    SELECT token || substr('ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_',
                           1 + (random() & 63), 1), n + 1
    FROM digits WHERE n < 42
)
SELECT token || substr('AEIMQUYcgkosw048', 1 + (random() & 15), 1) AS token
FROM digits WHERE n = 42;

CREATE UNIQUE INDEX idx_sessions_session_token ON sessions(session_token);

CREATE TRIGGER generate_session_token AFTER INSERT ON sessions
WHEN NEW.session_token = ''
BEGIN
    UPDATE sessions SET session_token = (SELECT token FROM fresh_session_token)
    WHERE session_id = NEW.session_id;
END;

CREATE UNIQUE INDEX idx_sessions_application ON sessions(application_id, application_ref);

CREATE TABLE bot_topics (
    id TEXT PRIMARY KEY NOT NULL,
    bot_id TEXT NOT NULL REFERENCES bots(bot_id) ON DELETE CASCADE,
    root_message_id TEXT UNIQUE REFERENCES bot_messages(id) ON DELETE CASCADE,
    title TEXT NOT NULL CHECK (length(trim(title)) > 0 AND length(title) <= 60),
    color TEXT NOT NULL DEFAULT 'blue'
        CHECK (color IN ('blue', 'orange', 'purple', 'aqua', 'yellow', 'green', 'indigo', 'rose')),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    last_activity_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    last_activity_ms INTEGER GENERATED ALWAYS AS (
        CAST(round(unixepoch(last_activity_at, 'subsec') * 1000) AS INTEGER)
    ) VIRTUAL,
    status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'archived')),
    archived_at TEXT,
    pinned_at TEXT,
    pinned INTEGER GENERATED ALWAYS AS (pinned_at IS NOT NULL) VIRTUAL,
    session_ref TEXT,
    awaiting_reply INTEGER NOT NULL DEFAULT 0,
    awaiting_reply_after INTEGER,
    idle_since TEXT,
    idle_turn_id TEXT,
    config_changed INTEGER NOT NULL DEFAULT 0,
    summary TEXT CHECK (length(trim(summary)) BETWEEN 1 AND 500 AND length(summary) <= 500 AND instr(summary, char(0)) = 0),
    summary_updated_at TEXT
);

CREATE UNIQUE INDEX idx_bot_topics_owner_id ON bot_topics(bot_id, id);

CREATE INDEX idx_bot_topics_status_activity
    ON bot_topics(bot_id, status, pinned DESC, last_activity_ms DESC, id DESC);

CREATE INDEX idx_bot_topics_archived
    ON bot_topics(bot_id, archived_at DESC, id DESC) WHERE status = 'archived';

CREATE TABLE bot_topic_messages (
    topic_id TEXT NOT NULL REFERENCES bot_topics(id) ON DELETE CASCADE,
    message_id TEXT NOT NULL REFERENCES bot_messages(id) ON DELETE CASCADE,
    membership TEXT NOT NULL CHECK (membership IN ('root', 'context', 'reply')),
    message_timeline_ms INTEGER NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    PRIMARY KEY (topic_id, message_id)
);

CREATE INDEX idx_bot_topic_messages_timeline
    ON bot_topic_messages(topic_id, message_timeline_ms DESC, message_id DESC);

CREATE INDEX idx_bot_topic_messages_message
    ON bot_topic_messages(message_id, membership, topic_id);

CREATE TABLE bot_helpers (
    reference TEXT PRIMARY KEY NOT NULL,
    bot_id TEXT NOT NULL REFERENCES bots(bot_id),
    session_id TEXT UNIQUE,
    initial_instruction_summary TEXT,
    last_instruction_summary TEXT,
    last_instruction_at TEXT,
    last_reply_summary TEXT,
    last_reply_at TEXT,
    bot_close_requested_after_position INTEGER,
    initiator_topic_id TEXT REFERENCES bot_topics(id) ON DELETE CASCADE,
    user_exit_requested_after_position INTEGER
);
CREATE INDEX idx_bot_helpers_bot ON bot_helpers(bot_id);

CREATE TABLE bot_notifications (
    id TEXT PRIMARY KEY NOT NULL,
    bot_id TEXT NOT NULL REFERENCES bots(bot_id),
    source_session_id TEXT,
    content TEXT NOT NULL,
    delivered INTEGER NOT NULL DEFAULT 0 CHECK (delivered IN (0, 1)),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
CREATE INDEX idx_bot_notifications_pending ON bot_notifications(delivered, bot_id);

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
    delivery_topic_id TEXT CHECK (delivery_topic_id IS NULL OR (delivery_target_kind = 'bot' AND length(trim(delivery_topic_id)) > 0)),
    CHECK ((kind = 'session' AND profile_id IS NOT NULL AND prompt IS NOT NULL AND workflow_spec IS NULL)
        OR (kind = 'workflow' AND profile_id IS NULL AND prompt IS NULL AND workflow_spec IS NOT NULL))
);

CREATE INDEX idx_schedules_delivery_topic ON schedules(delivery_target_id, delivery_topic_id) WHERE delivery_topic_id IS NOT NULL;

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
CREATE UNIQUE INDEX schedule_runs_slot ON schedule_runs(schedule_id, scheduled_for);

CREATE TABLE triggers (
    trigger_id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL CHECK (length(trim(name)) > 0 AND length(name) <= 120),

    source_kind TEXT NOT NULL CHECK (length(trim(source_kind)) > 0),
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
            'manual', 'bot_deleted', 'bot_archived', 'topic_archived', 'target_unavailable'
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

CREATE INDEX idx_triggers_github_app
    ON triggers(json_extract(source_config, '$.app_id'))
    WHERE source_kind = 'github' AND enabled = 1;

CREATE TABLE github_apps (
    app_record_id TEXT PRIMARY KEY NOT NULL,
    github_app_id INTEGER NOT NULL UNIQUE,
    slug TEXT NOT NULL CHECK (length(trim(slug)) > 0),
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    owner_login TEXT NOT NULL CHECK (length(trim(owner_login)) > 0),
    owner_type TEXT NOT NULL CHECK (owner_type IN ('User', 'Organization')),
    html_url TEXT NOT NULL CHECK (html_url LIKE 'https://github.com/%'),
    secret_name TEXT NOT NULL UNIQUE CHECK (
        length(trim(secret_name)) > 0
        AND instr(secret_name, '/') = 0
        AND instr(secret_name, '\') = 0
    ),
    hook_id TEXT NOT NULL UNIQUE CHECK (length(hook_id) = 36),
    hook_url TEXT NOT NULL CHECK (length(hook_url) > 0),
    rotated_at TEXT,
    installations TEXT NOT NULL DEFAULT '{}' CHECK (
        json_valid(installations) AND json_type(installations) = 'object'
    ),
    subscribed_events TEXT CHECK (
        subscribed_events IS NULL OR (json_valid(subscribed_events) AND json_type(subscribed_events) = 'array')
    ),
    last_received_at TEXT,
    last_ping_at TEXT,
    last_auth_error TEXT,
    last_auth_error_at TEXT,
    ignored_count INTEGER NOT NULL DEFAULT 0 CHECK (ignored_count >= 0),
    auth_failure_count INTEGER NOT NULL DEFAULT 0 CHECK (auth_failure_count >= 0),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE github_manifest_sessions (
    state TEXT PRIMARY KEY NOT NULL,
    hook_id TEXT NOT NULL UNIQUE CHECK (length(hook_id) = 36),
    hook_url TEXT NOT NULL CHECK (length(hook_url) > 0),
    redirect_url TEXT NOT NULL,
    completed_app_record_id TEXT REFERENCES github_apps(app_record_id) ON DELETE SET NULL,
    expires_at TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE webhook_hooks (
    trigger_id TEXT PRIMARY KEY NOT NULL REFERENCES triggers(trigger_id) ON DELETE CASCADE,
    hook_id TEXT NOT NULL UNIQUE CHECK (length(hook_id) = 36),
    hook_url TEXT NOT NULL CHECK (length(hook_url) > 0),
    rotated_at TEXT,
    last_received_at TEXT,
    last_ping_at TEXT,
    last_auth_error TEXT,
    last_auth_error_at TEXT,
    ignored_count INTEGER NOT NULL DEFAULT 0 CHECK (ignored_count >= 0),
    auth_failure_count INTEGER NOT NULL DEFAULT 0 CHECK (auth_failure_count >= 0)
);

CREATE UNIQUE INDEX idx_webhook_hooks_hook_id ON webhook_hooks(hook_id);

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

CREATE INDEX idx_trigger_events_trigger_time
    ON trigger_events(trigger_id, occurred_at DESC, event_id DESC);

CREATE UNIQUE INDEX idx_trigger_events_dedup
    ON trigger_events(trigger_id, dedup_key)
    WHERE dedup_key IS NOT NULL;

CREATE INDEX idx_trigger_events_target_timeline
    ON trigger_events(target_kind, target_application_id, target_id, timeline_ms, event_id);

```
