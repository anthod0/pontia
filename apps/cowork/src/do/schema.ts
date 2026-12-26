import { newInviteCode } from "../invite-code";

const timestamp = "TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))";
const requestIdentity = `
  id TEXT PRIMARY KEY,
  channel_id TEXT NOT NULL REFERENCES channels ON DELETE CASCADE,
  source_message_id TEXT NOT NULL REFERENCES messages,
  sender_user_id TEXT NOT NULL REFERENCES team_members,
  sender_role_snapshot TEXT NOT NULL CHECK(sender_role_snapshot IN ('owner','member')),`;
const requestDetails = `original_team_bot_id TEXT NOT NULL REFERENCES team_bots,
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
  UNIQUE(source_message_id,original_team_bot_id)`;
export const migrationTable =
  "CREATE TABLE IF NOT EXISTS schema_migrations(version INTEGER PRIMARY KEY)";

export const schemaV1 = `CREATE TABLE team_meta (
  id INTEGER PRIMARY KEY CHECK(id=1),
  team_id TEXT NOT NULL,
  slug TEXT NOT NULL,
  name TEXT NOT NULL,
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

CREATE TABLE inbox_requests (${requestIdentity}
  mention_kind TEXT NOT NULL DEFAULT 'team_bot' CHECK(mention_kind='team_bot'),
  ${requestDetails}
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

INSERT INTO schema_migrations VALUES(1);`;

const schemaV2 = `
ALTER TABLE team_meta ADD COLUMN description TEXT;
ALTER TABLE team_meta ADD COLUMN avatar_url TEXT;
ALTER TABLE team_meta ADD COLUMN onboarding_dismissed_at TEXT;
ALTER TABLE team_members ADD COLUMN profile_updated_at TEXT;
ALTER TABLE team_members ADD COLUMN left_at TEXT;
ALTER TABLE team_invites ADD COLUMN label TEXT;
ALTER TABLE team_invites ADD COLUMN revoked_by TEXT REFERENCES team_members;
ALTER TABLE team_bots ADD COLUMN description TEXT;
ALTER TABLE team_bots ADD COLUMN avatar_shape TEXT;
ALTER TABLE team_bots ADD COLUMN avatar_color TEXT;
ALTER TABLE team_bots ADD COLUMN is_default_for_owner INTEGER NOT NULL DEFAULT 0 CHECK(is_default_for_owner IN (0,1));
ALTER TABLE team_bots ADD COLUMN work_status TEXT NOT NULL DEFAULT 'offline' CHECK(work_status IN ('offline','idle','processing'));
ALTER TABLE team_bots ADD COLUMN work_status_updated_at TEXT;
CREATE UNIQUE INDEX idx_team_bots_owner_default ON team_bots(owner_user_id) WHERE is_default_for_owner=1;
ALTER TABLE channel_members ADD COLUMN last_read_seq INTEGER NOT NULL DEFAULT 0;
ALTER TABLE channel_members ADD COLUMN last_read_at TEXT;
ALTER TABLE channel_members ADD COLUMN unread_mention_count INTEGER NOT NULL DEFAULT 0;
ALTER TABLE channel_members ADD COLUMN muted INTEGER NOT NULL DEFAULT 0;

DROP TABLE channels;
CREATE TABLE channels (
  id TEXT PRIMARY KEY,
  slug TEXT UNIQUE,
  name TEXT,
  created_by TEXT NOT NULL REFERENCES team_members,
  is_default INTEGER NOT NULL,
  last_message_seq INTEGER NOT NULL DEFAULT 0,
  last_message_id TEXT,
  last_message_at TEXT,
  archived_at TEXT,
  created_at ${timestamp},
  kind TEXT NOT NULL DEFAULT 'channel' CHECK(kind IN ('channel','dm')),
  topic TEXT,
  dm_pair_key TEXT UNIQUE,
  archived_by TEXT REFERENCES team_members,
  CHECK((kind='channel' AND slug IS NOT NULL AND name IS NOT NULL AND dm_pair_key IS NULL)
     OR (kind='dm' AND dm_pair_key IS NOT NULL AND is_default=0))
);
DROP TABLE messages;
CREATE TABLE messages (
  id TEXT PRIMARY KEY,
  channel_id TEXT NOT NULL REFERENCES channels ON DELETE CASCADE,
  seq INTEGER NOT NULL CHECK(seq>=1),
  created_epoch INTEGER NOT NULL,
  kind TEXT NOT NULL CHECK(kind IN ('user','bot_return','system')),
  sender_user_id TEXT REFERENCES team_members,
  sender_team_bot_id TEXT REFERENCES team_bots,
  source_request_id TEXT UNIQUE REFERENCES inbox_requests,
  body TEXT NOT NULL,
  mentions_json TEXT NOT NULL DEFAULT '[]' CHECK(json_valid(mentions_json)),
  edit_version INTEGER NOT NULL DEFAULT 1,
  created_at ${timestamp},
  reply_to TEXT REFERENCES messages ON DELETE SET NULL,
  system_event_json TEXT CHECK(system_event_json IS NULL OR json_valid(system_event_json)),
  edited_at TEXT,
  deleted_at TEXT,
  deleted_by TEXT REFERENCES team_members,
  CHECK(kind='system' OR sender_user_id IS NOT NULL),
  CHECK((kind='system')=(system_event_json IS NOT NULL)),
  CHECK((kind='bot_return')=(sender_team_bot_id IS NOT NULL) AND (kind='bot_return')=(source_request_id IS NOT NULL)),
  UNIQUE(channel_id,seq)
);
DROP TABLE message_mentions;
CREATE TABLE message_mentions (
  message_id TEXT NOT NULL REFERENCES messages ON DELETE CASCADE,
  channel_id TEXT NOT NULL REFERENCES channels ON DELETE CASCADE,
  message_seq INTEGER NOT NULL,
  target_kind TEXT NOT NULL CHECK(target_kind IN ('user','team_bot')),
  target_id TEXT NOT NULL,
  PRIMARY KEY(message_id,target_kind,target_id)
);
DROP TABLE inbox_requests;
CREATE TABLE inbox_requests (${requestIdentity}
  mention_kind TEXT NOT NULL DEFAULT 'team_bot' CHECK(mention_kind IN ('user','team_bot')),
  ${requestDetails}
);

CREATE INDEX requests_channel_updates ON inbox_requests(channel_id,state_sync_seq);
CREATE INDEX requests_pending_expiry ON inbox_requests(expires_at) WHERE status='pending';
CREATE INDEX requests_owner_status ON inbox_requests(owner_user_id,status,created_at DESC,id);
CREATE INDEX requests_pending_bot ON inbox_requests(target_team_bot_id,status) WHERE status='pending';
CREATE INDEX idx_active_team_members_role ON team_members(role,joined_at) WHERE status='active';
CREATE INDEX idx_active_invites_created ON team_invites(created_at DESC) WHERE revoked_at IS NULL;
CREATE INDEX idx_active_channels ON channels(kind,is_default DESC,created_at) WHERE archived_at IS NULL;
CREATE INDEX idx_channel_members_user ON channel_members(user_id,channel_id);
CREATE INDEX idx_message_mentions_target ON message_mentions(target_kind,target_id,channel_id,message_seq DESC);
CREATE INDEX idx_outbox_retry ON d1_sync_outbox(next_retry_at,seq);
CREATE INDEX idx_inbox_requests_channel_message ON inbox_requests(channel_id,source_message_id);
CREATE INDEX idx_inbox_requests_sender_open ON inbox_requests(sender_user_id,status) WHERE status='pending';
`;

function upgradeToV2(sql: SqlStorage) {
  // Dropping channels cascades through the whole thread. Stage all dependent rows
  // before rebuilding, and defer the message/request cycle until both are restored.
  sql.exec("PRAGMA defer_foreign_keys = ON");
  const tables = ["channels", "channel_members", "messages", "message_mentions", "inbox_requests"];
  for (const table of tables) {
    sql.exec(`CREATE TABLE migration_v1_${table} AS SELECT * FROM ${table}`);
  }
  sql.exec(schemaV2);
  for (const table of tables) {
    const backup = "migration_v1_" + table;
    const columns = sql
      .exec<{ name: string }>(`PRAGMA table_info(${backup})`)
      .toArray()
      .map((row) => row.name)
      .join(",");
    sql.exec(`INSERT INTO ${table} (${columns}) SELECT ${columns} FROM ${backup}`);
    sql.exec(`DROP TABLE ${backup}`);
  }
  sql.exec("INSERT INTO schema_migrations VALUES(2)");
}

const schemaV3 = `CREATE TABLE team_files (
  id TEXT PRIMARY KEY,
  channel_id TEXT REFERENCES channels ON DELETE SET NULL,
  message_id TEXT REFERENCES messages ON DELETE SET NULL,
  source_request_id TEXT REFERENCES inbox_requests ON DELETE SET NULL,
  uploader_user_id TEXT NOT NULL REFERENCES team_members,
  r2_key TEXT NOT NULL,
  filename TEXT NOT NULL,
  content_type TEXT NOT NULL,
  size_bytes INTEGER NOT NULL CHECK(size_bytes >= 0),
  width INTEGER CHECK(width IS NULL OR width > 0),
  height INTEGER CHECK(height IS NULL OR height > 0),
  sort_order INTEGER NOT NULL DEFAULT 0,
  status TEXT NOT NULL CHECK(status IN ('init', 'uploaded', 'bound')),
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
  CHECK((status = 'bound') = (message_id IS NOT NULL))
);

CREATE INDEX idx_team_files_r2_key ON team_files(r2_key, status, size_bytes);
CREATE INDEX idx_team_files_message ON team_files(message_id, sort_order, id) WHERE message_id IS NOT NULL;
CREATE INDEX idx_team_files_staging_expiry ON team_files(status, created_at) WHERE status IN ('init', 'uploaded');
CREATE INDEX idx_team_files_uploader_staging ON team_files(uploader_user_id, size_bytes) WHERE status IN ('init', 'uploaded');
INSERT INTO schema_migrations VALUES(3);`;

export function migrateThroughV8(storage: DurableObjectStorage) {
  const sql = storage.sql;
  sql.exec("PRAGMA foreign_keys = ON");
  storage.transactionSync(() => {
    sql.exec(migrationTable);
    const { version } = sql
      .exec<{ version: number }>(
        "SELECT coalesce(max(version),0) AS version FROM schema_migrations",
      )
      .one();
    if (version < 1) sql.exec(schemaV1);
    if (version < 2) upgradeToV2(sql);
    if (version < 3) sql.exec(schemaV3);
    if (version < 4) {
      sql.exec(`INSERT INTO d1_sync_outbox(sync_epoch,event_type,entity_key,payload_json)
        SELECT sync_epoch,'backfill_user_mention',r.id,json_object('request_id',r.id)
        FROM inbox_requests r CROSS JOIN team_meta WHERE r.mention_kind='user'`);
      sql.exec("INSERT INTO schema_migrations VALUES(4)");
    }
    if (version < 5) {
      sql.exec("ALTER TABLE inbox_requests DROP COLUMN local_reply_count");
      sql.exec(`UPDATE d1_sync_outbox SET payload_json=json_remove(payload_json,'$.local_reply_count')
        WHERE event_type='cowork_inbox_index'`);
      sql.exec("INSERT INTO schema_migrations VALUES(5)");
    }
    if (version < 6) {
      sql.exec(`ALTER TABLE team_members ADD COLUMN presence_preference TEXT NOT NULL DEFAULT 'online'
        CHECK(presence_preference IN ('online','invisible'))`);
      sql.exec("INSERT INTO schema_migrations VALUES(6)");
    }
    if (version < 7) {
      sql.exec(
        "ALTER TABLE inbox_requests ADD COLUMN delivery_lease_until INTEGER NOT NULL DEFAULT 0",
      );
      sql.exec("INSERT INTO schema_migrations VALUES(7)");
    }
    if (version < 8) {
      sql.exec("ALTER TABLE d1_sync_outbox ADD COLUMN dead_letter_at INTEGER");
      sql.exec(
        "CREATE INDEX idx_outbox_pending ON d1_sync_outbox(seq) WHERE dead_letter_at IS NULL",
      );
      sql.exec("INSERT INTO schema_migrations VALUES(8)");
    }
  });
}

async function migrateThroughV9(storage: DurableObjectStorage) {
  migrateThroughV8(storage);
  const sql = storage.sql;
  if (sql.exec("SELECT 1 FROM schema_migrations WHERE version=9").toArray().length) return;
  // workerd keeps an implicit write transaction open beyond transactionSync.
  await storage.sync();
  sql.exec("PRAGMA foreign_keys = OFF");
  try {
    if (sql.exec<{ foreign_keys: number }>("PRAGMA foreign_keys").one().foreign_keys !== 0)
      throw new Error("Could not disable foreign keys for the channels rebuild");
    storage.transactionSync(() => {
      sql.exec(`CREATE TABLE channels_v9 (
        id TEXT PRIMARY KEY, slug TEXT UNIQUE, name TEXT,
        created_by TEXT NOT NULL REFERENCES team_members, is_default INTEGER NOT NULL,
        last_message_seq INTEGER NOT NULL DEFAULT 0, last_message_id TEXT, last_message_at TEXT,
        archived_at TEXT, created_at ${timestamp},
        kind TEXT NOT NULL DEFAULT 'channel' CHECK(kind IN ('channel','forum','dm','topic')),
        topic TEXT, dm_pair_key TEXT UNIQUE, archived_by TEXT REFERENCES team_members,
        parent_channel_id TEXT REFERENCES channels(id), parent_message_id TEXT REFERENCES messages(id),
        opening_message_id TEXT REFERENCES messages(id) DEFERRABLE INITIALLY DEFERRED,
        CHECK((kind='topic' AND parent_channel_id IS NOT NULL AND opening_message_id IS NOT NULL
                 AND name IS NOT NULL AND slug IS NULL AND is_default=0 AND dm_pair_key IS NULL)
           OR (parent_channel_id IS NULL AND parent_message_id IS NULL AND opening_message_id IS NULL AND
              ((kind IN ('channel','forum') AND slug IS NOT NULL AND name IS NOT NULL AND dm_pair_key IS NULL)
              OR (kind='dm' AND dm_pair_key IS NOT NULL AND is_default=0))))
      );
      INSERT INTO channels_v9(id,slug,name,created_by,is_default,last_message_seq,last_message_id,last_message_at,
        archived_at,created_at,kind,topic,dm_pair_key,archived_by)
        SELECT id,slug,name,created_by,is_default,last_message_seq,last_message_id,last_message_at,
        archived_at,created_at,kind,topic,dm_pair_key,archived_by FROM channels;
      DROP TABLE channels;
      ALTER TABLE channels_v9 RENAME TO channels;
      CREATE INDEX idx_active_channels ON channels(kind,is_default DESC,created_at) WHERE archived_at IS NULL;
      CREATE UNIQUE INDEX idx_topic_parent_message ON channels(parent_message_id) WHERE parent_message_id IS NOT NULL;
      CREATE INDEX idx_topic_activity ON channels(parent_channel_id,coalesce(last_message_at,created_at) DESC,id DESC)
        WHERE kind='topic' AND archived_at IS NULL;
      CREATE INDEX idx_live_message_seq ON messages(channel_id,seq DESC) WHERE deleted_at IS NULL;
      INSERT INTO schema_migrations VALUES(9)`);
      if (sql.exec("PRAGMA foreign_key_check").toArray().length)
        throw new Error("Foreign key violation during channels rebuild");
    });
  } finally {
    await storage.sync();
    sql.exec("PRAGMA foreign_keys = ON");
  }
}

async function migrateThroughV10(storage: DurableObjectStorage) {
  await migrateThroughV9(storage);
  const sql = storage.sql;
  if (sql.exec("SELECT 1 FROM schema_migrations WHERE version=10").toArray().length) return;
  storage.transactionSync(() => {
    sql.exec("ALTER TABLE team_invites RENAME COLUMN code_hash TO code");
    sql.exec("ALTER TABLE team_invites DROP COLUMN code_hint");
    sql.exec("DELETE FROM d1_sync_outbox WHERE event_type='team_invite_routes'");
    for (const { id } of sql.exec<{ id: string }>("SELECT id FROM team_invites").toArray()) {
      sql.exec("UPDATE team_invites SET code=? WHERE id=?", newInviteCode(), id);
    }
    sql.exec(`INSERT INTO d1_sync_outbox(sync_epoch,event_type,entity_key,payload_json)
      SELECT sync_epoch,'team_invite_routes',code,json_object('code',code,'team_id',team_id,
        'invite_id',i.id,'expires_at',expires_at,'revoked_at',revoked_at)
      FROM team_invites i,team_meta`);
    sql.exec("INSERT INTO schema_migrations VALUES(10)");
  });
}

export async function migrate(storage: DurableObjectStorage) {
  await migrateThroughV10(storage);
  const sql = storage.sql;
  if (sql.exec("SELECT 1 FROM schema_migrations WHERE version=11").toArray().length) return;
  storage.transactionSync(() => {
    sql.exec(
      "ALTER TABLE team_bots ADD COLUMN archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1))",
    );
    sql.exec("INSERT INTO schema_migrations VALUES(11)");
  });
}
