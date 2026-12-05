import { cleanUnusedKeys } from "../src/do/files";
import { afterAll, beforeAll, beforeEach, expect, test } from "bun:test";
import { Database, type SQLQueryBindings } from "bun:sqlite";
import { mkdtempDisposableSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Miniflare } from "miniflare";
import {
  deviceOwnedByUser,
  fanOutDeviceBot,
  getInboxItemDetail,
  getInboxSummary,
  listTeams,
  notifyTeamsDeviceRemoved,
} from "../src/directory";
import { Outbox } from "../src/do/outbox";
import { closePendingWhere, closeRequest } from "../src/do/request-closer";
import { migrate } from "../src/do/schema";
import type { Env } from "../src/types";

const root = mkdtempDisposableSync(join(tmpdir(), "cowork-outbox-"));
let mf: Miniflare;
let d1: D1Database;
beforeAll(async () => {
  mf = new Miniflare({
    resourcePersistencePath: join(root.path, "storage"),
    resourceTmpPath: join(root.path, "tmp"),
    workers: [
      {
        config: {
          name: "outbox-test",
          compatibilityDate: "2026-08-11",
          manifest: {
            mainModule: "index.js",
            modulesRoot: root.path,
            modules: { "index.js": { type: "esm", contents: "export default {}" } },
          },
          env: { DB: { type: "d1", id: "test-db" } },
        },
      },
    ],
  });
  d1 = (await mf.getD1Database("DB")) as unknown as D1Database;
  const statements = [
    "CREATE TABLE users(id TEXT PRIMARY KEY)",
    "CREATE TABLE devices(id TEXT PRIMARY KEY,user_id TEXT REFERENCES users)",
  ];
  for (const migration of [
    "20261202114701_cowork_phase1",
    "20261202140218_cowork_attention_index",
    "20261203154728_cowork_permanent_invites",
    "20261204093853_cowork_file_storage",
    "20261204112758_cowork_inbox_mention_kind",
    "20261204164942_remove_inbox_local_reply_count",
  ]) {
    const sql = await Bun.file(
      join(import.meta.dir, "../../cloud/migrations", migration, "migration.sql"),
    ).text();
    statements.push(...sql.split("--> statement-breakpoint"));
  }
  statements.push(
    "INSERT INTO users VALUES('alice'),('bob')",
    "INSERT INTO devices VALUES('device','alice')",
  );
  await d1.batch(statements.map((s) => d1.prepare(s.trim())));
});
afterAll(async () => {
  try {
    await mf?.dispose();
  } finally {
    root.remove();
  }
});
beforeEach(async () => {
  await d1.prepare("DELETE FROM teams").run();
});

function memoryStorage(local: Database) {
  return {
    sql: {
      exec(query: string, ...params: SQLQueryBindings[]) {
        if (/^\s*(SELECT|PRAGMA table_info)/i.test(query) || /\bRETURNING\b/i.test(query)) {
          const rows = local.query(query).all(...params);
          return { toArray: () => rows, one: () => rows[0] };
        }
        local.exec(query, params);
      },
    },
    transactionSync: <T>(change: () => T) => local.transaction(change)(),
    setAlarm: async () => {},
    deleteAlarm: async () => {},
  } as unknown as DurableObjectStorage;
}
async function fixture(local: Database, teamId = "team") {
  const storage = memoryStorage(local);
  migrate(storage);
  local.run(
    "INSERT INTO team_meta(id,team_id,slug,name,owner_user_id,sync_epoch) VALUES(1,?,?,'Team','alice',1)",
    [teamId, teamId],
  );
  local.exec(`INSERT INTO team_members(user_id,role) VALUES('alice','owner'),('bob','member');
    INSERT INTO channels(id,slug,name,created_by,is_default) VALUES('general','general','General','alice',1),('work','work','Work','alice',0);
    INSERT INTO channel_members(channel_id,user_id,unread_mention_count) VALUES('general','alice',1),('work','alice',2);
    INSERT INTO team_bots(id,owner_user_id,device_id,local_bot_id,name) VALUES('bot','alice','device','local','Bot')`);
  await d1
    .prepare(
      "INSERT INTO teams(id,slug,name,owner_user_id,do_object_id,status,sync_seq) VALUES(?,?,'Team','alice',?,'active',0)",
    )
    .bind(teamId, teamId, teamId)
    .run();
  return new Outbox(storage, d1);
}

function addRequest(out: Outbox, id: string, seq: number, localBot = "local", device = "device") {
  out.sql.exec(
    "INSERT INTO messages(id,channel_id,seq,created_epoch,kind,sender_user_id,body) VALUES(?,'general',?,1,'user','bob','Latest')",
    id,
    seq,
  );
  out.sql.exec(
    `INSERT INTO inbox_requests(id,channel_id,source_message_id,sender_user_id,sender_role_snapshot,
    original_team_bot_id,target_team_bot_id,owner_user_id,target_device_id,target_local_bot_id,snapshot_body,is_self_trigger,expires_at,created_at)
    VALUES(?,'general',?,'bob','member','bot','bot','alice',?,?,'Original',0,'2029-01-01',?)`,
    id,
    id,
    device,
    localBot,
    "2026-01-0" + seq,
  );
  out.request(id);
}
test("upgrading a team corrects both projected and queued default-bot mentions", async () => {
  using local = new Database(":memory:");
  const out = await fixture(local);
  addRequest(out, "projected", 1);
  await out.flush();
  addRequest(out, "queued", 2);
  local.exec(`UPDATE inbox_requests SET mention_kind='user';
    UPDATE d1_sync_outbox SET payload_json=json_remove(payload_json,'$.mention_kind')
      WHERE event_type='cowork_inbox_index';
    ALTER TABLE inbox_requests ADD COLUMN local_reply_count INTEGER NOT NULL DEFAULT 0;
    UPDATE d1_sync_outbox SET payload_json=json_set(payload_json,'$.local_reply_count',3)
      WHERE event_type='cowork_inbox_index';
    ALTER TABLE team_members DROP COLUMN presence_preference;
    ALTER TABLE inbox_requests DROP COLUMN delivery_lease_until;
    DELETE FROM schema_migrations WHERE version>=4`);
  migrate(memoryStorage(local));
  await out.flush();
  for (const rid of ["projected", "queued"])
    expect(await getInboxItemDetail(d1, "alice", rid)).toMatchObject({ mention_kind: "user" });
});

const mention = {
  id: "msg:alice",
  user_id: "alice",
  channel_id: "general",
  channel_name: "General",
  attention_kind: "mention",
  message_id: "msg",
  message_seq: 1,
  actor_user_id: "bob",
  actor_display_name: "Bob",
  preview_text: "Hello",
  unread_count: 1,
};

test("newer team and membership snapshots survive stale projections and badge refreshes", async () => {
  using local = new Database(":memory:");
  const out = await fixture(local);
  local.exec(
    "UPDATE team_meta SET name='Changed',description='About',avatar_url='avatar',owner_user_id='bob',sync_epoch=3",
  );
  out.team();
  out.membership("alice", "work");
  addRequest(out, "first", 1);
  out.membership("alice");
  await out.flush();
  expect(await listTeams(d1, "alice")).toMatchObject([
    {
      name: "Changed",
      description: "About",
      avatar_url: "avatar",
      member_count: 2,
      last_channel_id: "work",
      pending_inbox_count: 1,
      unread_attention_count: 3,
    },
  ]);
  local.exec("UPDATE team_meta SET status='archived',sync_epoch=4");
  out.team();
  local.exec(
    "UPDATE team_meta SET status='active',owner_user_id='alice',sync_epoch=2; UPDATE team_members SET status='removed' WHERE user_id='alice'",
  );
  out.team();
  out.membership("alice", "general");
  await out.flush();
  expect(
    await d1
      .prepare("SELECT owner_user_id,status,sync_seq FROM teams")
      .first<Record<string, unknown>>(),
  ).toEqual({
    owner_user_id: "bob",
    status: "archived",
    sync_seq: 4,
  });
  expect(await d1.prepare("SELECT * FROM team_memberships").first()).toMatchObject({
    status: "active",
    last_channel_id: "work",
    sync_seq: 3,
    last_visited_at: expect.any(String),
  });
});

test("attention clears respect the message watermark and projection epoch", async () => {
  using local = new Database(":memory:");
  const out = await fixture(local);
  out.attentionUpsert(mention);
  local.exec("UPDATE team_meta SET sync_epoch=3");
  const dm = {
    ...mention,
    id: "team:general:alice",
    attention_kind: "dm",
    message_seq: 5,
    unread_count: 3,
  };
  out.attentionUpsert(dm);
  local.exec("UPDATE team_meta SET sync_epoch=2");
  out.attentionUpsert({ ...dm, unread_count: 1 });
  out.attentionClearUser("alice");
  out.attentionClearByChannel("alice", "general", 9);
  await out.flush();
  expect((await d1.prepare("SELECT * FROM cowork_attention_index").all()).results).toMatchObject([
    { id: dm.id, unread_count: 3, sync_seq: 3 },
  ]);
  local.exec("UPDATE team_meta SET sync_epoch=4");
  out.attentionUpsert(mention);
  out.attentionClearByChannel("alice", "general", 4);
  await out.flush();
  expect((await d1.prepare("SELECT id FROM cowork_attention_index").all()).results).toEqual([
    { id: dm.id },
  ]);
  out.attentionClearByChannel("alice", "general", 5);
  await out.flush();
  expect(await d1.prepare("SELECT id FROM cowork_attention_index").first()).toBeNull();
});

test("one summary batch ranks the current local bot and reads only active owned items", async () => {
  using local = new Database(":memory:");
  using other = new Database(":memory:");
  const out = await fixture(local);
  const second = await fixture(other, "second");
  addRequest(out, "current", 1);
  addRequest(out, "wrong-device", 2, "local", "elsewhere");
  addRequest(second, "other-bot", 3, "other");
  addRequest(second, "in-progress", 4);
  second.sql.exec("UPDATE inbox_requests SET status='delivered' WHERE id='in-progress'");
  second.request("in-progress");
  addRequest(second, "completed", 5);
  expect(closeRequest(second, "completed", "rejected", "Busy")).toEqual([
    { id: "completed", owner_user_id: "alice" },
  ]);
  expect(closeRequest(second, "completed", "withdrawn")).toEqual([]);
  out.attentionUpsert(mention);
  await out.flush();
  await second.flush();
  let batches = 0;
  const db = {
    prepare: (sql: string) => d1.prepare(sql),
    batch: (queries: D1PreparedStatement[]) => {
      batches++;
      return d1.batch(queries);
    },
  } as D1Database;
  const summary = await getInboxSummary(db, "alice", {
    current_device_id: "device",
    current_bot_id: "local",
  });
  expect(batches).toBe(1);
  expect(summary.pending_items.map((r) => r.request_id)).toEqual([
    "current",
    "other-bot",
    "wrong-device",
  ]);
  const deviceOnly = await getInboxSummary(d1, "alice", { current_device_id: "device" });
  expect(deviceOnly.pending_items.map((row) => row.request_id)).toEqual([
    "other-bot",
    "wrong-device",
    "current",
  ]);
  expect(summary).toMatchObject({
    in_progress_items: [{ request_id: "in-progress" }],
    attention_items: [{ id: mention.id }],
    completed_count: 1,
    total_pending_count: 3,
    total_unread_attention_count: 6,
  });
  expect((await getInboxSummary(d1, "alice", { team_id: "second" })).total_pending_count).toBe(1);
  expect(await getInboxItemDetail(d1, "alice", "completed")).toMatchObject({
    status: "dismissed",
    close_reason: "rejected",
    rejection_reason: "Busy",
    latest_body: "Latest",
    snapshot_body: "Original",
  });
  second.membership("bob");
  second.sql.exec("UPDATE team_members SET status='left' WHERE user_id='alice'");
  second.membership("alice");
  await second.flush();
  expect(await getInboxItemDetail(d1, "bob", "completed")).toBeNull();
  expect(await getInboxItemDetail(d1, "alice", "completed")).toBeNull();
  expect((await getInboxSummary(d1, "alice", {})).teams.map((t) => t.id)).toEqual(["team"]);
  expect(closePendingWhere(second, "channel_id=?", ["general"], "channel_archived")).toEqual([
    { id: "other-bot", owner_user_id: "alice" },
  ]);
});

test("hidden default bindings survive until both relations end and member cleanup stays scoped", async () => {
  using local = new Database(":memory:");
  const out = await fixture(local);
  local.exec("UPDATE team_bots SET is_team_member=0,is_default_for_owner=1");
  out.bot("bot");
  await out.flush();
  const binding = d1.prepare("SELECT team_bot_id FROM team_bot_bindings");
  expect(await binding.first<string>("team_bot_id")).toBe("bot");
  local.exec("UPDATE team_bots SET is_default_for_owner=0");
  out.bot("bot");
  await out.flush();
  expect(await binding.first()).toBeNull();
  local.exec("UPDATE team_bots SET is_team_member=1");
  out.bot("bot");
  out.attentionUpsert(mention);
  out.attentionUpsert({ ...mention, id: "msg:bob", user_id: "bob" });
  addRequest(out, "cleanup", 1);
  await out.flush();
  expect(
    await d1.prepare("SELECT request_id FROM cowork_inbox_index").first<string>("request_id"),
  ).toBe("cleanup");
  out.removeMemberProjections("alice");
  await out.flush();
  expect(await binding.first()).toBeNull();
  expect(await d1.prepare("SELECT request_id FROM cowork_inbox_index").first()).toBeNull();
  expect((await d1.prepare("SELECT user_id FROM cowork_attention_index").all()).results).toEqual([
    { user_id: "bob" },
  ]);
});

test("device checks enforce ownership and failed unbinds identify individual teams", async () => {
  expect(await deviceOwnedByUser(d1, "device", "alice")).toBe(true);
  expect(await deviceOwnedByUser(d1, "device", "bob")).toBe(false);
  const calls: string[][] = [];
  const env = {
    TEAM_DO: {
      idFromString: (id: string) => id,
      get: (id: string) => ({
        unbindDeviceBots: async (device: string, user: string) => {
          calls.push([id, device, user]);
          if (id === "bad") throw new Error("offline");
        },
      }),
    },
  } as unknown as Env;
  expect(
    await notifyTeamsDeviceRemoved(env, {
      deviceId: "device",
      userId: "alice",
      targets: [
        { teamId: "one", doObjectId: "bad" },
        { teamId: "two", doObjectId: "good" },
      ],
    }),
  ).toEqual({ failedTeamIds: ["one"] });
  expect(calls).toEqual([
    ["bad", "device", "alice"],
    ["good", "device", "alice"],
  ]);
});

test("R2 delete failure queues only the unreferenced key for cleanup", async () => {
  using local = new Database(":memory:");
  const out = await fixture(local);
  const key = "teams/team/files/" + "0".repeat(64),
    shared = "teams/team/files/" + "1".repeat(64);
  out.sql.exec(
    "INSERT INTO team_files(id,channel_id,uploader_user_id,r2_key,filename,content_type,size_bytes,status) VALUES('file','general','alice',?,'a','text/plain',1,'uploaded')",
    shared,
  );
  const failedDeletes: string[][] = [];
  const bucket = {
    async delete(keys: string[]) {
      failedDeletes.push(keys);
      throw new Error("R2 unavailable");
    },
  } as unknown as R2Bucket;
  await cleanUnusedKeys(out.sql, { DB: d1, COWORK_FILES: bucket }, [shared, key, key]);
  expect(failedDeletes).toEqual([[key]]);
  expect(
    (
      await d1
        .prepare("SELECT team_id,target_kind,target_path FROM cowork_storage_cleanup_queue")
        .all()
    ).results,
  ).toEqual([{ team_id: "team", target_kind: "key", target_path: key }]);
});

test("Bot reports skip archived teams and reach the remaining teams when one DO is unavailable", async () => {
  for (const team of ["one", "two", "archived"]) {
    using local = new Database(":memory:");
    const out = await fixture(local, team);
    out.bot("bot");
    await out.flush();
  }
  await d1.prepare("UPDATE teams SET status='archived' WHERE id='archived'").run();
  const reached: string[] = [];
  const env = {
    DB: d1,
    COWORK_RATE_LIMIT: { limit: async () => ({ success: true }) },
    TEAM_DO: {
      idFromString: (id: string) => id,
      get: (id: string) => ({
        applyDeviceBotChange: async () => {
          if (id === "one") throw new Error("unavailable");
          reached.push(id);
        },
      }),
    },
  } as unknown as Env;
  expect(
    await fanOutDeviceBot(
      env,
      { userId: "alice", deviceId: "device", localBotId: "local" },
      { kind: "delete" },
    ),
  ).toEqual({ status: 503, error: "cowork_unavailable" });
  expect(reached).toEqual(["two"]);
});
