const timestamp = "TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))";
export function migrate(storage: DurableObjectStorage) {
  const sql = storage.sql;
  sql.exec("PRAGMA foreign_keys = ON");
  sql.exec("CREATE TABLE IF NOT EXISTS schema_migrations(version INTEGER PRIMARY KEY)");
  if (sql.exec("SELECT version FROM schema_migrations WHERE version=1").toArray().length) return;
  storage.transactionSync(() =>
    sql.exec(`
CREATE TABLE team_meta (
  id INTEGER PRIMARY KEY CHECK(id=1),
  team_id TEXT NOT NULL,
  slug TEXT NOT NULL,
  name TEXT NOT NULL,
  encryption_mode TEXT NOT NULL DEFAULT 'platform_at_rest' CHECK(encryption_mode IN ('platform_at_rest','aead_v1')),
  encryption_key_version INTEGER,
  owner_user_id TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'active',
  sync_epoch INTEGER NOT NULL DEFAULT 0,
  created_at ${timestamp},
  updated_at ${timestamp}
);

CREATE TABLE team_members (
  user_id TEXT PRIMARY KEY,
  role TEXT NOT NULL CHECK(role IN ('owner','member')),
  status TEXT NOT NULL DEFAULT 'active',
  display_name TEXT,
  avatar_url TEXT,
  invited_by_user_id TEXT REFERENCES team_members,
  joined_at ${timestamp}
);

CREATE TABLE channels (
  id TEXT PRIMARY KEY,
  slug TEXT UNIQUE NOT NULL,
  name TEXT NOT NULL,
  created_by TEXT NOT NULL REFERENCES team_members,
  is_default INTEGER NOT NULL,
  last_message_seq INTEGER NOT NULL DEFAULT 0,
  last_message_id TEXT,
  last_message_at TEXT,
  archived_at TEXT,
  created_at ${timestamp}
);

CREATE TABLE channel_members (
  channel_id TEXT NOT NULL REFERENCES channels ON DELETE CASCADE,
  user_id TEXT NOT NULL REFERENCES team_members ON DELETE CASCADE,
  joined_at ${timestamp},
  PRIMARY KEY(channel_id,user_id)
);

CREATE TABLE team_invites (
  id TEXT PRIMARY KEY,
  created_by TEXT NOT NULL REFERENCES team_members,
  code_hash TEXT UNIQUE NOT NULL,
  code_hint TEXT NOT NULL,
  max_uses INTEGER CHECK(max_uses>0),
  use_count INTEGER NOT NULL DEFAULT 0 CHECK(max_uses IS NULL OR use_count<=max_uses),
  expires_at TEXT,
  revoked_at TEXT,
  created_at ${timestamp}
);

CREATE TABLE team_bots (
  id TEXT PRIMARY KEY,
  owner_user_id TEXT NOT NULL REFERENCES team_members,
  device_id TEXT NOT NULL,
  local_bot_id TEXT NOT NULL,
  name TEXT NOT NULL,
  is_team_member INTEGER NOT NULL DEFAULT 1 CHECK(is_team_member IN (0,1)),
  created_at ${timestamp},
  updated_at ${timestamp},
  UNIQUE(device_id,local_bot_id)
);

CREATE TABLE messages (
  id TEXT PRIMARY KEY,
  channel_id TEXT NOT NULL REFERENCES channels ON DELETE CASCADE,
  seq INTEGER NOT NULL CHECK(seq>=1),
  created_epoch INTEGER NOT NULL,
  kind TEXT NOT NULL CHECK(kind IN ('user','bot_return')),
  sender_user_id TEXT NOT NULL REFERENCES team_members,
  sender_team_bot_id TEXT REFERENCES team_bots,
  source_request_id TEXT UNIQUE REFERENCES inbox_requests,
  body TEXT NOT NULL,
  mentions_json TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(mentions_json)),
  edit_version INTEGER NOT NULL DEFAULT 1,
  created_at ${timestamp},
  CHECK((kind='bot_return')=(sender_team_bot_id IS NOT NULL) AND (kind='bot_return')=(source_request_id IS NOT NULL)),
  UNIQUE(channel_id,seq)
);

CREATE TABLE message_mentions (
  message_id TEXT NOT NULL REFERENCES messages ON DELETE CASCADE,
  channel_id TEXT NOT NULL REFERENCES channels ON DELETE CASCADE,
  message_seq INTEGER NOT NULL,
  target_kind TEXT NOT NULL CHECK(target_kind='team_bot'),
  target_id TEXT NOT NULL REFERENCES team_bots,
  PRIMARY KEY(message_id,target_kind,target_id)
);

CREATE TABLE inbox_requests (
  id TEXT PRIMARY KEY,
  channel_id TEXT NOT NULL REFERENCES channels ON DELETE CASCADE,
  source_message_id TEXT NOT NULL REFERENCES messages,
  sender_user_id TEXT NOT NULL REFERENCES team_members,
  sender_role_snapshot TEXT NOT NULL CHECK(sender_role_snapshot IN ('owner','member')),
  mention_kind TEXT NOT NULL DEFAULT 'team_bot' CHECK(mention_kind='team_bot'),
  original_team_bot_id TEXT NOT NULL REFERENCES team_bots,
  target_team_bot_id TEXT NOT NULL REFERENCES team_bots,
  owner_user_id TEXT NOT NULL REFERENCES team_members,
  target_device_id TEXT NOT NULL,
  target_local_bot_id TEXT NOT NULL,
  snapshot_body TEXT NOT NULL,
  snapshot_message_version INTEGER NOT NULL DEFAULT 1,
  latest_message_version INTEGER NOT NULL DEFAULT 1,
  reviewed_message_version INTEGER,
  is_self_trigger INTEGER NOT NULL,
  status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','delivered','returned','dismissed')),
  rejection_reason TEXT,
  close_reason TEXT,
  owner_instruction TEXT,
  reviewed_instructions_json TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(reviewed_instructions_json)),
  state_sync_seq INTEGER NOT NULL DEFAULT 0,
  delivered_prompt_text TEXT,
  local_bot_message_id TEXT,
  local_reply_count INTEGER NOT NULL DEFAULT 0,
  expires_at TEXT NOT NULL,
  delivered_at TEXT,
  resolved_at TEXT,
  created_at ${timestamp},
  updated_at ${timestamp},
  CHECK(latest_message_version>=snapshot_message_version),
  CHECK((status='dismissed')=(close_reason IS NOT NULL)),
  UNIQUE(source_message_id,original_team_bot_id)
);

CREATE INDEX requests_channel_updates ON inbox_requests(channel_id,state_sync_seq);
CREATE INDEX requests_pending_expiry ON inbox_requests(expires_at) WHERE status='pending';
CREATE INDEX requests_owner_status ON inbox_requests(owner_user_id,status);
CREATE INDEX requests_pending_bot ON inbox_requests(target_team_bot_id) WHERE status='pending';
CREATE TABLE d1_sync_outbox (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  sync_epoch INTEGER NOT NULL,
  event_type TEXT NOT NULL,
  entity_key TEXT NOT NULL,
  payload_json TEXT NOT NULL CHECK(json_valid(payload_json)),
  attempts INTEGER NOT NULL DEFAULT 0,
  next_retry_at INTEGER NOT NULL DEFAULT 0,
  last_error TEXT
);

INSERT INTO schema_migrations VALUES(1);`),
  );
}
