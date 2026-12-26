import { expect, test } from "bun:test";
import { Database } from "bun:sqlite";
import { migrate, migrateThroughV8, migrationTable, schemaV1 } from "../src/do/schema";
import {
  assertActiveMember,
  assertChannelAccess,
  assertOwner,
  lazyRefreshProfile,
} from "../src/do/permissions";
import { RealtimeHub } from "../src/do/realtime-hub";

function memoryStorage(db: Database) {
  const sql = {
    exec(query: string, ...bindings: string[]) {
      if (/^(SELECT|PRAGMA (?:table_info|foreign_keys$|foreign_key_check))/i.test(query)) {
        const rows = db.prepare(query).all(...bindings);
        return { toArray: () => rows, one: () => rows[0], [Symbol.iterator]: () => rows.values() };
      }
      db.exec(query, bindings);
    },
  };
  return {
    sql,
    sync: async () => {},
    transactionSync: (change: () => void) => db.transaction(change)(),
  } as unknown as DurableObjectStorage;
}

const team = `
  INSERT INTO team_meta(id,team_id,slug,name,owner_user_id) VALUES(1,'team','team','Team','alice');
  INSERT INTO team_members(user_id,role) VALUES('alice','owner'),('bob','member'),('charlie','member');
  INSERT INTO channels(id,slug,name,created_by,is_default) VALUES('general','general','General','alice',1);
  INSERT INTO channel_members(channel_id,user_id) VALUES('general','alice');
`;
const dm = `INSERT INTO channels(id,kind,dm_pair_key,created_by,is_default) VALUES(?,'dm','alice:bob','alice',0)`;

test("v2 preserves all v1 thread rows and their foreign keys on repeated migration", async () => {
  using db = new Database(":memory:");
  const storage = memoryStorage(db);
  db.exec("PRAGMA foreign_keys=ON");
  db.exec(migrationTable);
  db.exec(schemaV1);
  db.exec(team);
  db.exec(`
    INSERT INTO team_bots(id,owner_user_id,device_id,local_bot_id,name) VALUES('b','alice','d','agent','Agent');
    INSERT INTO messages(id,channel_id,seq,created_epoch,kind,sender_user_id,body)
      VALUES('msg','general',1,1,'user','bob','Hello');
    INSERT INTO message_mentions VALUES('msg','general',1,'team_bot','b');
    INSERT INTO inbox_requests(id,channel_id,source_message_id,sender_user_id,sender_role_snapshot,
      original_team_bot_id,target_team_bot_id,owner_user_id,target_device_id,target_local_bot_id,snapshot_body,is_self_trigger,expires_at,status)
      VALUES('req','general','msg','bob','member','b','b','alice','d','agent','Hello',0,'2027-01-01','returned');
    INSERT INTO messages(id,channel_id,seq,created_epoch,kind,sender_user_id,sender_team_bot_id,source_request_id,body)
      VALUES('reply','general',2,2,'bot_return','alice','b','req','Done');
    INSERT INTO team_invites(id,created_by,code_hash,code_hint,max_uses,use_count)
      VALUES('link','alice','old-hash','hint',3,2);
    UPDATE channels SET last_message_seq=2,last_message_id='reply';
  `);
  const tables = [
    "team_meta",
    "team_members",
    "team_bots",
    "channels",
    "channel_members",
    "messages",
    "message_mentions",
    "inbox_requests",
  ];
  const before = tables.map((table) => db.prepare(`SELECT * FROM ${table} ORDER BY rowid`).all());
  for (const row of before[tables.indexOf("inbox_requests")])
    delete (row as Record<string, unknown>).local_reply_count;
  await migrate(storage);
  await migrate(storage);
  for (const [i, table] of tables.entries()) {
    expect(db.prepare(`SELECT * FROM ${table} ORDER BY rowid`).all()).toMatchObject(before[i]);
  }
  const invite = db.query("SELECT code,max_uses,use_count FROM team_invites WHERE id='link'").get();
  expect(invite).toMatchObject({
    code: expect.stringMatching(/^[A-Za-z0-9_-]{10}$/),
    max_uses: 3,
    use_count: 2,
  });
  expect(
    db
      .query("SELECT entity_key AS code FROM d1_sync_outbox WHERE event_type='team_invite_routes'")
      .all(),
  ).toEqual([{ code: (invite as { code: string }).code }]);
  expect(db.query("PRAGMA foreign_key_check").all()).toEqual([]);
  expect(db.query("SELECT version FROM schema_migrations ORDER BY version").values()).toEqual([
    [1],
    [2],
    [3],
    [4],
    [5],
    [6],
    [7],
    [8],
    [9],
    [10],
    [11],
  ]);
  expect(db.query("SELECT DISTINCT presence_preference FROM team_members").values()).toEqual([
    ["online"],
  ]);
  expect(() => db.exec("UPDATE team_members SET presence_preference='away'")).toThrow(/CHECK/);
  expect(db.query("SELECT kind FROM channels").get()).toEqual({ kind: "channel" });
  expect(
    db.query("SELECT last_read_seq,muted,unread_mention_count FROM channel_members").values(),
  ).toEqual([[0, 0, 0]]);
  expect(db.query("SELECT work_status FROM team_bots").get()).toEqual({ work_status: "offline" });
  db.exec("INSERT INTO message_mentions VALUES('msg','general',1,'user','bob')");
});

test("v2 enforces unique DM pairs and one default bot per owner", async () => {
  using db = new Database(":memory:");
  await migrate(memoryStorage(db));
  db.exec(team);
  db.run(dm, ["dm1"]);
  expect(() => db.run(dm, ["dm2"])).toThrow(/UNIQUE/);
  db.exec(`INSERT INTO team_bots(id,owner_user_id,device_id,local_bot_id,name,is_default_for_owner) VALUES
    ('a','alice','d','a','A',1),('b','alice','d','b','B',0),('c','alice','d','c','C',0),('d','bob','d','d','D',1)`);
  expect(() => db.exec("UPDATE team_bots SET is_default_for_owner=1 WHERE id='b'")).toThrow(
    /UNIQUE/,
  );
});

test("active membership, ownership and DM access are checked independently", async () => {
  using db = new Database(":memory:");
  const storage = memoryStorage(db);
  await migrate(storage);
  db.exec(team);
  db.run(dm, ["dm"]);
  db.exec("INSERT INTO channel_members(channel_id,user_id) VALUES('dm','alice'),('dm','bob')");
  const sql = storage.sql;
  expect(assertOwner(sql, "alice").role).toBe("owner");
  expect(() => assertOwner(sql, "bob")).toThrow("forbidden");
  expect(assertChannelAccess(sql, "charlie", "general").id).toBe("general");
  expect(assertChannelAccess(sql, "bob", "dm").kind).toBe("dm");
  expect(() => assertChannelAccess(sql, "charlie", "dm")).toThrow("not_found");
  lazyRefreshProfile(sql, { userId: "bob", displayName: "Bob", avatarUrl: null });
  expect(
    db
      .query(
        "SELECT display_name, profile_updated_at IS NOT NULL FROM team_members WHERE user_id='bob'",
      )
      .values(),
  ).toEqual([["Bob", 1]]);
  db.exec("UPDATE channels SET archived_at='today' WHERE id='dm'");
  expect(() => assertChannelAccess(sql, "bob", "dm")).toThrow("channel_archived");
  expect(assertChannelAccess(sql, "bob", "dm", { allowArchived: true }).id).toBe("dm");
  db.exec("UPDATE team_members SET status='left' WHERE user_id='bob'");
  expect(() => assertChannelAccess(sql, "bob", "dm", { allowArchived: true })).toThrow("forbidden");
  db.exec("UPDATE team_meta SET status='archived'");
  expect(() => assertActiveMember(sql, "alice")).toThrow("team_archived");
});

class MemberSocket {
  readyState: number = WebSocket.OPEN;
  frames: string[] = [];
  closed?: [number, string];
  constructor(
    readonly userId: string,
    readonly expiresAt?: number,
  ) {}
  deserializeAttachment() {
    return { userId: this.userId, expiresAt: this.expiresAt };
  }
  send(frame: string) {
    this.frames.push(JSON.parse(frame).type);
  }
  close(code: number, reason: string) {
    this.closed = [code, reason];
    this.readyState = WebSocket.CLOSING;
  }
}

test("hibernated sockets route channel, DM and private events to eligible users across tabs", async () => {
  using db = new Database(":memory:");
  const storage = memoryStorage(db);
  await migrate(storage);
  db.exec(team);
  db.run(dm, ["dm"]);
  db.exec("INSERT INTO channel_members(channel_id,user_id) VALUES('dm','alice'),('dm','bob')");
  const sockets = ["alice", "alice", "bob", "charlie", "former"].map((id) => new MemberSocket(id));
  db.exec("UPDATE team_members SET presence_preference='invisible' WHERE user_id='bob'");
  const hub = new RealtimeHub({
    storage,
    getWebSockets: (tag?: string) =>
      sockets.filter((socket) => tag === undefined || tag === "user:" + socket.userId),
  } as unknown as DurableObjectState);
  hub.broadcastToChannel(storage.sql, "general", { type: "channel.updated" });
  hub.broadcastToChannel(storage.sql, "dm", { type: "message.created" });
  hub.sendToUsers(["alice", "alice"], { type: "inbox.updated" });
  hub.handleClientMessage(sockets[2] as unknown as WebSocket, '{"type":"ping"}');
  expect(sockets.map((s) => s.frames)).toEqual([
    ["channel.updated", "message.created", "inbox.updated"],
    ["channel.updated", "message.created", "inbox.updated"],
    ["channel.updated", "message.created", "pong"],
    ["channel.updated"],
    [],
  ]);
  expect(hub.connectedUserIds()).toEqual(["alice", "bob", "charlie", "former"]);
  expect(hub.onlineUserIds()).toEqual(["alice", "charlie"]);
  hub.disconnectUser("alice");
  expect(sockets.map((s) => s.closed)).toEqual([
    [4003, "membership_revoked"],
    [4003, "membership_revoked"],
    undefined,
    undefined,
    undefined,
  ]);
  expect(hub.connectedUserIds()).toEqual(["bob", "charlie", "former"]);
  expect(hub.onlineUserIds()).toEqual(["charlie"]);
  hub.disconnectAll();
  expect(sockets.slice(2).map((s) => s.closed)).toEqual(Array(3).fill([4003, "team_closed"]));
});

test("socket expiry survives hibernation and closes only expired connections", () => {
  const next = Date.now() + 60_000;
  const sockets = [
    new MemberSocket("old"),
    new MemberSocket("expired", Date.now() - 1),
    new MemberSocket("live", next),
  ];
  const hub = new RealtimeHub({ getWebSockets: () => sockets } as unknown as DurableObjectState);
  hub.closeExpired();
  expect(sockets.map((s) => s.closed)).toEqual([
    [4001, "session_expired"],
    [4001, "session_expired"],
    undefined,
  ]);
  expect(hub.nextExpiry()).toBe(next);
});

test("v9 rebuild preserves v8 channels, DM membership, messages and bound files", async () => {
  using db = new Database(":memory:");
  const storage = memoryStorage(db);
  migrateThroughV8(storage);
  db.exec(team);
  db.run(dm, ["dm"]);
  db.exec(`UPDATE channels SET topic='Existing description' WHERE id='general';
    INSERT INTO channel_members(channel_id,user_id,last_read_seq) VALUES('dm','bob',1);
    INSERT INTO messages(id,channel_id,seq,created_epoch,kind,sender_user_id,body) VALUES('m','dm',1,1,'user','bob','hello');
    INSERT INTO team_files(id,channel_id,message_id,uploader_user_id,r2_key,filename,content_type,size_bytes,status)
      VALUES('f','dm','m','bob','key','test.txt','text/plain',1,'bound');`);
  const rows = (table: string) => db.query(`SELECT * FROM ${table} ORDER BY id`).all();
  const channels = rows("channels"),
    messages = rows("messages"),
    files = rows("team_files");
  await migrate(storage);
  expect(rows("channels")).toMatchObject(channels);
  expect(rows("messages")).toEqual(messages);
  expect(rows("team_files")).toEqual(files);
  expect(
    db.query("SELECT last_read_seq FROM channel_members WHERE channel_id='dm'").values(),
  ).toEqual([[1]]);
  expect(db.query("PRAGMA foreign_keys").values()).toEqual([[1]]);
  expect(db.query("PRAGMA foreign_key_check").all()).toEqual([]);
});
