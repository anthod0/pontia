import { beforeEach, afterEach, expect, test } from "bun:test";
import { Database, type SQLQueryBindings } from "bun:sqlite";
import { Outbox } from "../src/do/outbox";
import { createTopic, listTopics, topicDetail } from "../src/do/topics";
import { migrate } from "../src/do/schema";
import { sendMessage } from "../src/do/messages";
import {
  createChannel,
  listChannels,
  createOrGetDm,
  updateChannel,
  archiveChannel,
  reopenTopic,
  markChannelRead,
} from "../src/do/channels";
import {
  addTeamBot,
  getMyDefaultBot,
  setMyDefaultBot,
  removeTeamBot,
  updateBotWorkStatus,
  unbindDeviceBots,
} from "../src/do/bots";
import {
  archiveTeam,
  dismissOnboarding,
  leaveTeam,
  listInvites,
  removeMember,
  revokeInvite,
  transferOwner,
  updateTeamMeta,
  buildSnapshot,
} from "../src/do/governance";
import type { MessageInput } from "../src/validation";

let db: Database;
let out: Outbox;
beforeEach(async () => {
  db = new Database(":memory:");
  const storage = {
    sync: async () => {},
    transactionSync: <T>(fn: () => T) => db.transaction(fn)(),
    sql: {
      exec(query: string, ...params: SQLQueryBindings[]) {
        if (
          /^\s*(SELECT|PRAGMA (?:table_info|foreign_keys$|foreign_key_check))/i.test(query) ||
          /\bRETURNING\b/i.test(query)
        ) {
          const rows = db.query(query).all(...params);
          return {
            one: () => {
              if (rows.length !== 1) throw new Error("Expected one row");
              return rows[0];
            },
            toArray: () => rows,
          };
        }
        db.exec(query, params);
      },
    },
  } as unknown as DurableObjectStorage;
  await migrate(storage);
  db.exec(`INSERT INTO team_meta(id,team_id,slug,name,owner_user_id,sync_epoch) VALUES(1,'team','team','Team','alice',8);
    INSERT INTO team_members(user_id,role) VALUES('alice','owner'),('bob','member'),('cara','member');
    INSERT INTO channels(id,slug,name,created_by,is_default) VALUES('g','general','General','alice',1);`);
  out = new Outbox(storage, {} as D1Database);
});
afterEach(() => db.close());

const local = (name: string, device_id = "dev") => ({ name, device_id, local_bot_id: name });
const user = (target_id: string) => ({ target_kind: "user" as const, target_id });
const bot = (target_id: string) => ({ target_kind: "team_bot" as const, target_id });
function send(sender: string, mentions: MessageInput["mentions"], cid = "g") {
  return out.transaction(() => sendMessage(out, sender, cid, { body: "Hello", mentions }));
}
function reason(id: string) {
  return db.query("SELECT close_reason FROM inbox_requests WHERE id=?").values(id)[0][0];
}
function events(type: string) {
  return db
    .query<{ payload_json: string }, [string]>(
      "SELECT payload_json FROM d1_sync_outbox WHERE event_type=? ORDER BY seq",
    )
    .all(type)
    .map((row) => JSON.parse(row.payload_json));
}

test("DM creation is symmetric and only participants can discover or read it", () => {
  const { channel } = createOrGetDm(out, "bob", "alice");
  expect(channel.peer_user_id).toBe("alice");
  expect(createOrGetDm(out, "alice", "bob")).toMatchObject({
    channel: { id: channel.id, peer_user_id: "bob" },
    event: null,
  });
  expect(listChannels(out.sql, "cara").map((c) => c.id)).toEqual(["g"]);
  expect(() => markChannelRead(out, "cara", channel.id, 1)).toThrow("not_found");
  expect(() => buildSnapshot(out.sql, "cara", channel.id, [])).toThrow("not_found");
  expect(() => updateChannel(out, "alice", channel.id, { topic: "new" })).toThrow("invalid_input");
  expect(() => createOrGetDm(out, "alice", "alice")).toThrow("invalid_input");
  expect(() => createOrGetDm(out, "alice", "outsider")).toThrow("forbidden");
  send("bob", [], channel.id);
  send("bob", [], channel.id);
  expect(markChannelRead(out, "alice", channel.id, 1)).toEqual({
    last_read_seq: 1,
    unread_mention_count: 1,
  });
});

test("read watermark clears only attention through the monotonic, clamped sequence", () => {
  send("alice", [user("bob")]);
  send("alice", [user("bob")]);
  send("bob", [user("bob")]);
  expect(markChannelRead(out, "bob", "g", 1)).toEqual({
    last_read_seq: 1,
    unread_mention_count: 1,
  });
  expect(markChannelRead(out, "bob", "g", 0).last_read_seq).toBe(1);
  expect(listChannels(out.sql, "bob")[0]).toMatchObject({
    unread_count: 2,
    unread_mention_count: 1,
  });
  expect(markChannelRead(out, "bob", "g", 42)).toEqual({
    last_read_seq: 3,
    unread_mention_count: 0,
  });
  expect(events("clear_channel_attention")).toMatchObject(
    [1, 1, 3].map((max_seq) => ({ user_id: "bob", channel_id: "g", max_seq })),
  );
  expect(events("team_memberships").at(-1)).toMatchObject({
    user_id: "bob",
    last_channel_id: "g",
    unread_attention_count: 0,
  });
});

test("channel edits keep the slug and archiving closes only that channel's requests", () => {
  const { channel } = createChannel(out, "bob", { name: "Dev Chat" });
  expect(channel.slug).toBe("dev-chat");
  expect(createChannel(out, "alice", { name: "Dev Chat" }).channel.slug).toBe("dev-chat-2");
  expect(() => createChannel(out, "bob", { name: "X", slug: "dev-chat" })).toThrow("conflict");
  expect(
    updateChannel(out, "alice", channel.id, { name: "Development", topic: "Updates" }).channel,
  ).toMatchObject({ name: "Development", topic: "Updates", slug: "dev-chat" });
  expect(() => archiveChannel(out, "bob", channel.id)).toThrow("forbidden");
  expect(() => archiveChannel(out, "alice", "g")).toThrow("invalid_state");
  const id = addTeamBot(out, "bob", local("helper")).bot.id;
  const first = send("cara", [bot(id)], channel.id).requests[0],
    second = send("cara", [bot(id)]).requests[0];
  expect(archiveChannel(out, "alice", channel.id).channel.archived_by).toBe("alice");
  expect(listChannels(out.sql, "alice").map((c) => c.id)).not.toContain(channel.id);
  expect(reason(first.request_id)).toBe("channel_archived");
  expect(reason(second.request_id)).toBeNull();
});

function newTopic(parent: string) {
  const result = out.transaction(() =>
    createTopic(out, "bob", parent, { name: "Topic", body: "Opening", mentions: [] }, []),
  );
  if ("error" in result) throw new Error("Expected a topic");
  return result.topic.id;
}

test("snapshot returns the default message page or the selected forum page", () => {
  const { id } = send("alice", []);
  const forum = createChannel(out, "alice", { name: "Forum", kind: "forum" }).channel.id;
  const topic = newTopic(forum);
  expect(buildSnapshot(out.sql, "bob", undefined, []).initial_feed).toMatchObject({
    channel_id: "g",
    messages: [{ id, body: "Hello" }],
    sync_seq: 8,
  });
  expect(buildSnapshot(out.sql, "bob", forum, []).initial_feed).toMatchObject({
    channel_id: forum,
    topics: [{ id: topic, opening_preview: "Opening" }],
    next_cursor: null,
  });
});

test("topic pages preview forum and parent-message openings and hide deleted text", () => {
  const forum = createChannel(out, "bob", { name: "Forum", kind: "forum" }).channel.id;
  const id = newTopic(forum);
  expect(listTopics(out.sql, "cara", forum, 5).topics).toMatchObject([
    { id, latest_reply: null, opening_preview: "Opening" },
  ]);
  const source = send("bob", []);
  out.transaction(() =>
    createTopic(out, "bob", "g", { name: "Discussion", parent_message_id: source.id }, []),
  );
  const page = () => listTopics(out.sql, "cara", "g", 5).topics[0];
  expect(page().opening_preview).toBe("Hello");
  out.sql.exec("UPDATE messages SET deleted_at=CURRENT_TIMESTAMP WHERE id=?", source.id);
  expect(page().opening_preview).toBeNull();
});

test.each([
  ["alice", "bob"],
  ["bob", "alice"],
])("%s may close a topic and %s may reopen it", (closer, opener) => {
  const id = newTopic("g");
  expect(() => archiveChannel(out, "cara", id)).toThrow("forbidden");
  const closed = archiveChannel(out, closer, id);
  expect(closed.channel.archived_by).toBe(closer);
  expect(closed.events).toEqual([{ type: "channel.archived", channel_id: id }]);
  expect(() => send("cara", [], id)).toThrow("channel_archived");
  expect(topicDetail(out.sql, "cara", id).opening_message.body).toBe("Opening");
  expect(listTopics(out.sql, "cara", "g", 5).topics).toEqual([]);
  expect(listTopics(out.sql, "cara", "g", 5, undefined, "closed").topics).toMatchObject([
    { id, archived_at: expect.any(String) },
  ]);
  expect(() => reopenTopic(out, "cara", id)).toThrow("forbidden");
  const reopened = reopenTopic(out, opener, id);
  expect(reopened.channel.archived_by).toBeNull();
  expect(listTopics(out.sql, "cara", "g", 5).topics).toMatchObject([{ id, archived_at: null }]);
  expect(send("cara", [], id).seq).toBe(2);
});

test("archiving a forum prevents both creator and owner from reopening its topics", () => {
  const parent = createChannel(out, "bob", { name: "Forum", kind: "forum" }).channel.id;
  const id = newTopic(parent);
  expect(() => archiveChannel(out, "bob", parent)).toThrow("forbidden");
  archiveChannel(out, "alice", parent);
  expect(() => archiveChannel(out, "bob", parent)).toThrow("forbidden");
  expect(() => updateChannel(out, "bob", id, { name: "Renamed" })).toThrow("channel_archived");
  for (const user of ["alice", "bob"])
    expect(() => reopenTopic(out, user, id)).toThrow("invalid_state");
  expect(() => send("bob", [], id)).toThrow("channel_archived");
});

test("changing defaults closes proxies and removing public bots closes direct mentions independently", () => {
  const input = local("public"),
    hidden = local("private");
  const id = addTeamBot(out, "bob", input).bot.id;
  setMyDefaultBot(out, "bob", input);
  const proxy = send("alice", [user("bob")]).requests[0],
    direct = send("alice", [bot(id)]).requests[0];
  expect(setMyDefaultBot(out, "bob", input).pending_proxy_count).toBe(1);
  expect(updateBotWorkStatus(out.sql, "bob", id, "processing").event?.type).toBe(
    "bot.status_changed",
  );
  expect(updateBotWorkStatus(out.sql, "bob", id, "processing").event).toBeNull();
  expect(() => updateBotWorkStatus(out.sql, "cara", id, "idle")).toThrow("forbidden");
  expect(() => removeTeamBot(out, "cara", id)).toThrow("forbidden");
  const swapped = setMyDefaultBot(out, "bob", hidden);
  expect(swapped).not.toHaveProperty("event");
  expect(swapped.pending_proxy_count).toBe(0);
  expect(reason(proxy.request_id)).toBe("default_changed");
  expect(reason(direct.request_id)).toBeNull();
  expect(events("remove_binding")).toEqual([]);
  const hiddenId = swapped.bot!.id;
  expect(updateBotWorkStatus(out.sql, "bob", hiddenId, "idle").event).toBeNull();
  setMyDefaultBot(out, "bob", input);
  expect(events("remove_binding")).toMatchObject([{ team_bot_id: hiddenId }]);
  expect(() => updateBotWorkStatus(out.sql, "bob", hiddenId, "processing")).toThrow("not_found");
  const second = send("cara", [user("bob")]).requests[0];
  removeTeamBot(out, "bob", id);
  expect(reason(second.request_id)).toBeNull();
  expect(reason(direct.request_id)).toBe("bot_unbound");
  expect(getMyDefaultBot(out.sql, "bob")).toMatchObject({
    bot: { id, is_team_member: 0 },
    pending_proxy_count: 1,
  });
  expect(events("team_bot_bindings").at(-1)).toMatchObject({ team_bot_id: id });
  expect(setMyDefaultBot(out, "bob", { bot: null })).toEqual({ bot: null, pending_proxy_count: 0 });
  expect(reason(second.request_id)).toBe("default_changed");
  expect(events("remove_binding").at(-1)).toMatchObject({ team_bot_id: id });
});

test("device unbind clears both identities, isolated to the owner and device", () => {
  const id = addTeamBot(out, "bob", local("public")).bot.id;
  const hidden = setMyDefaultBot(out, "bob", local("hidden")).bot!.id;
  const other = addTeamBot(out, "bob", local("other", "another-device")).bot.id;
  const cara = addTeamBot(out, "cara", local("cara")).bot.id;
  const direct = send("alice", [bot(id)]).requests[0],
    proxy = send("alice", [user("bob")]).requests[0];
  const unaffected = send("alice", [bot(other), bot(cara)]).requests;
  const result = unbindDeviceBots(out, "dev", "bob");
  expect(result.publicBotIds).toEqual([id]);
  expect(result.closedRequestIds.sort()).toEqual([direct.request_id, proxy.request_id].sort());
  for (const r of result.closedRequestIds) expect(reason(r)).toBe("bot_unbound");
  expect(
    events("remove_binding")
      .map((e) => e.team_bot_id)
      .sort(),
  ).toEqual([hidden, id].sort());
  expect(getMyDefaultBot(out.sql, "bob").bot).toBeNull();
  for (const r of unaffected) expect(reason(r.request_id)).toBeNull();
  expect(unbindDeviceBots(out, "dev", "bob")).toEqual({ publicBotIds: [], closedRequestIds: [] });
});

test("snapshot masks proxy bot and device identity even for a channel member", () => {
  const hidden = setMyDefaultBot(out, "bob", local("private")).bot!.id;
  const proxy = send("alice", [user("bob")]).requests[0];
  const view = buildSnapshot(out.sql, "alice", "g", ["alice", "outsider"]);
  expect(view).toMatchObject({
    team: { name: "Team", role: "owner", member_count: 3 },
    sync_seq: 8,
    bots: [],
    online_user_ids: ["alice"],
    my_default_bot: { bot: null },
    active_requests: [
      { request_id: proxy.request_id, target_team_bot_id: null, target_user_id: "bob" },
    ],
  });
  expect(JSON.stringify(view)).not.toContain(hidden);
  expect(view.active_requests[0]).not.toHaveProperty("target_device_id");
});

test("ownership must transfer to an active member before the owner can leave", () => {
  expect(() => leaveTeam(out, "alice")).toThrow("invalid_state");
  expect(() => transferOwner(out, "alice", "alice")).toThrow("invalid_state");
  expect(() => transferOwner(out, "alice", "outsider")).toThrow("forbidden");
  expect(() => transferOwner(out, "bob", "cara")).toThrow("forbidden");
  transferOwner(out, "alice", "bob");
  expect(events("teams").at(-1)).toMatchObject({ owner_user_id: "bob" });
  expect(events("team_memberships")).toMatchObject([
    { user_id: "alice", role: "member" },
    { user_id: "bob", role: "owner" },
  ]);
  expect(() => updateTeamMeta(out, "alice", { name: "forbidden" })).toThrow("forbidden");
  expect(updateTeamMeta(out, "bob", { description: "Updated" })).toMatchObject({
    description: "Updated",
    name: "Team",
  });
  expect(dismissOnboarding(out, "bob").onboarding_dismissed_at).toBeString();
  expect(leaveTeam(out, "alice")).toEqual({ kickUserId: "alice" });
  expect(events("team_memberships").at(-1)).toMatchObject({ user_id: "alice", status: "left" });
});

test("member removal closes sender requests and unbinds the member's public and default bots", () => {
  const a = addTeamBot(out, "alice", local("alice")).bot.id;
  const b = addTeamBot(out, "bob", local("bob")).bot.id;
  const hidden = setMyDefaultBot(out, "bob", local("hidden", "other")).bot!.id;
  const sent = send("bob", [bot(a)]).requests[0],
    incoming = send("cara", [bot(b), user("bob")]).requests;
  expect(() => removeMember(out, "cara", "bob")).toThrow("forbidden");
  expect(removeMember(out, "alice", "bob")).toEqual({ kickUserId: "bob" });
  expect(reason(sent.request_id)).toBe("sender_removed");
  for (const r of incoming) expect(reason(r.request_id)).toBe("bot_unbound");
  expect(
    events("remove_binding")
      .map((e) => e.team_bot_id)
      .sort(),
  ).toEqual([b, hidden].sort());
  expect(events("team_memberships").at(-1)).toMatchObject({ user_id: "bob", status: "removed" });
  expect(events("remove_member_bindings")).toMatchObject([{ user_id: "bob" }]);
  expect(events("clear_user_attention")).toMatchObject([{ user_id: "bob" }]);
  expect(() => listChannels(out.sql, "bob")).toThrow("forbidden");
});

test("archiving a team closes pending requests", () => {
  const a = addTeamBot(out, "alice", local("alice")).bot.id;
  const req = send("bob", [bot(a)]).requests[0];
  expect(() => archiveTeam(out, "bob")).toThrow("forbidden");
  expect(archiveTeam(out, "alice")).toEqual({ disconnectAll: true });
  expect(events("teams").at(-1)).toMatchObject({ status: "archived" });
  expect(reason(req.request_id)).toBe("team_archived");
});

test("only owners can list invite codes and revoke links", () => {
  db.exec(
    "INSERT INTO team_invites(id,created_by,code,label,max_uses,use_count,expires_at) VALUES('old','alice','Ab_cd12345','Pilot',4,2,'2027-01-01')",
  );
  expect(() => listInvites(out.sql, "bob")).toThrow("forbidden");
  expect(() => revokeInvite(out, "bob", "old")).toThrow("forbidden");
  expect(listInvites(out.sql, "alice")[0]).toMatchObject({ code: "Ab_cd12345", revoked_at: null });
  revokeInvite(out, "alice", "old");
  expect(events("team_invite_routes")).toMatchObject([
    { code: "Ab_cd12345", revoked_at: expect.any(String) },
  ]);
  expect(listInvites(out.sql, "alice")[0].revoked_at).toBeString();
});

test("failed default swap rolls back the previous identity, requests and binding updates", () => {
  const original = setMyDefaultBot(out, "alice", local("original")).bot!.id;
  const occupied = local("occupied");
  addTeamBot(out, "bob", occupied);
  const proxy = send("cara", [user("alice")]).requests[0];
  expect(() => setMyDefaultBot(out, "alice", occupied)).toThrow("forbidden");
  expect(getMyDefaultBot(out.sql, "alice")).toMatchObject({
    bot: { id: original },
    pending_proxy_count: 1,
  });
  expect(reason(proxy.request_id)).toBeNull();
  expect(events("remove_binding")).toEqual([]);
});

test("leaving closes delivered requests and advances unread channel watermarks", () => {
  const b = addTeamBot(out, "bob", local("bob")).bot.id;
  const id = send("cara", [bot(b), user("bob")]).requests[0].request_id;
  db.run("UPDATE inbox_requests SET status='delivered' WHERE id=?", [id]);
  leaveTeam(out, "bob");
  expect(reason(id)).toBe("owner_left");
  expect(
    db
      .query(
        "SELECT unread_mention_count,last_read_seq FROM channel_members WHERE user_id='bob' AND channel_id='g'",
      )
      .values(),
  ).toEqual([[0, 1]]);
});
