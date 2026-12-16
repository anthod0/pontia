import { beforeEach, afterEach, expect, test } from "bun:test";
import { Database, type SQLQueryBindings } from "bun:sqlite";
import { deleteMessage, editMessage, listMessages, sendMessage } from "../src/do/messages";
import { dismiss, publish, requestContext, receipt, verify, withdraw } from "../src/do/requests";
import { createTopic } from "../src/do/topics";
import { Outbox } from "../src/do/outbox";
import { migrate } from "../src/do/schema";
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
          return { one: () => rows[0], toArray: () => rows };
        }
        db.exec(query, params);
      },
    },
  } as unknown as DurableObjectStorage;
  await migrate(storage);
  db.exec(`INSERT INTO team_meta(id,team_id,slug,name,owner_user_id,sync_epoch) VALUES(1,'team','team','Team','alice',1);
    INSERT INTO team_members(user_id,role) VALUES('alice','owner'),('bob','member'),('carol','member');
    INSERT INTO channels(id,slug,name,created_by,is_default) VALUES('general','general','General','alice',1);
    INSERT INTO channels(id,kind,dm_pair_key,created_by,is_default) VALUES('dm','dm','alice:bob','alice',0);
    INSERT INTO channel_members(channel_id,user_id) VALUES('dm','alice'),('dm','bob');
    INSERT INTO team_bots(id,owner_user_id,device_id,local_bot_id,name,is_team_member,is_default_for_owner) VALUES
      ('hidden','alice','dev','private','Private',0,1),('public','alice','other','agent','Agent',1,0),
      ('mine','bob','bobdev','runner','Runner',1,0)`);
  out = new Outbox(storage, {} as D1Database);
});
afterEach(() => db.close());
const atUser = (target_id: string) => ({ target_kind: "user" as const, target_id });
const atBot = (target_id: string) => ({ target_kind: "team_bot" as const, target_id });
function send(...mentions: MessageInput["mentions"]) {
  return out.transaction(() =>
    sendMessage(out, "bob", "general", { body: "initial body", mentions }),
  );
}
function projections(type: string) {
  return db
    .query<{ payload_json: string }, [string]>(
      "SELECT payload_json FROM d1_sync_outbox WHERE event_type=? ORDER BY seq",
    )
    .all(type)
    .map((r) => JSON.parse(r.payload_json));
}
function reviewInput(target = "hidden", version = 1, instruction = "") {
  return {
    target_team_bot_id: target,
    expected_message_version: version,
    owner_instruction: instruction,
  };
}
function deliver(id: string, target = "hidden", version = 1) {
  const input = reviewInput(target, version);
  const { content } = verify(out, "alice", id, input);
  const ack = { ...input, delivered_prompt_text: content, local_bot_message_id: "local" };
  receipt(out, "alice", id, ack);
  return ack;
}
function reply(requestId: string) {
  return publish(out, { userId: "alice", requestId, body: "result" });
}

test("a private default Bot handles user mentions under the member's public identity", () => {
  const sent = send(atUser("alice"), atUser("carol"), atUser("carol"), atUser("bob"));
  expect(sent.requests).toHaveLength(1);
  const card = { mention_kind: "user", target_team_bot_id: null, target_user_id: "alice" };
  expect(sent.requests[0]).toMatchObject(card);
  expect(JSON.stringify(sent)).not.toContain("hidden");
  expect(sent.self_trigger_requests).toEqual([]);
  expect(projections("cowork_attention_index")).toMatchObject([
    {
      id: sent.id + ":carol",
      attention_kind: "mention",
      preview_text: "initial body",
      unread_count: 1,
    },
  ]);
  expect(projections("team_memberships")).toContainEqual(
    expect.objectContaining({ user_id: "carol", unread_attention_count: 1 }),
  );
  const id = sent.requests[0].request_id;
  deliver(id);
  expect(reply(id)).toMatchObject({
    sender_team_bot_id: null,
    mention_kind: "user",
    sender_user_id: "alice",
  });
  for (const user of ["alice", "carol"]) {
    const page = listMessages(out.sql, user, "general", { limit: 10 });
    expect(page.messages).toMatchObject([
      { requests: [card] },
      { sender_team_bot_id: null, mention_kind: "user", sender_user_id: "alice" },
    ]);
    const changes = listMessages(out.sql, user, "general", {
      limit: 10,
      after_seq: 1,
      after_sync_seq: 0,
    });
    expect(changes.request_updates).toMatchObject([card]);
    expect(JSON.stringify([page, changes])).not.toContain("hidden");
  }
});

test("direct mentions win in either order and only the sender receives self-trigger delivery details", () => {
  expect(() => send(atBot("hidden"))).toThrow("invalid_input");
  db.exec("UPDATE team_bots SET is_team_member=1 WHERE id='hidden'");
  for (const mentions of [
    [atUser("alice"), atBot("hidden")],
    [atBot("hidden"), atUser("alice")],
  ]) {
    const sent = send(...mentions, atBot("mine"));
    expect(sent.requests).toHaveLength(2);
    expect(sent.requests).toContainEqual(
      expect.objectContaining({ target_team_bot_id: "hidden", mention_kind: "team_bot" }),
    );
    expect(sent.self_trigger_requests).toEqual([
      {
        request_id: sent.requests.find((r) => r.target_team_bot_id === "mine")!.request_id,
        target_team_bot_id: "mine",
        target_device_id: "bobdev",
        target_local_bot_id: "runner",
        latest_message_version: 1,
      },
    ]);
    expect(JSON.stringify(sent.wsEvents)).not.toContain("bobdev");
    expect(
      db.query("SELECT count(*) FROM message_mentions WHERE message_id=?").values(sent.id),
    ).toEqual([[3]]);
  }
});

test("DM access includes mention targets and reply references stay in the source channel", () => {
  const dm = (user: string, input: Partial<MessageInput> = {}) =>
    out.transaction(() =>
      sendMessage(out, user, "dm", { body: "x".repeat(180), mentions: [], ...input }),
    );
  expect(() => dm("carol")).toThrow("not_found");
  expect(() => listMessages(out.sql, "carol", "dm", { limit: 5 })).toThrow("not_found");
  expect(() => dm("alice", { mentions: [atUser("carol")] })).toThrow("not_found");
  expect(() => dm("alice", { reply_to: send().id })).toThrow("invalid_input");
  const first = dm("alice");
  dm("bob", { reply_to: first.id });
  dm("alice");
  expect(listMessages(out.sql, "bob", "dm", { limit: 3 }).messages[1].reply_to).toBe(first.id);
  expect(projections("cowork_attention_index").at(-1)).toMatchObject({
    id: "team:dm:bob",
    attention_kind: "dm",
    unread_count: 2,
    preview_text: "x".repeat(140),
  });
  expect(projections("team_memberships").at(-1)).toMatchObject({
    user_id: "bob",
    unread_attention_count: 2,
  });
});

test("the bot owner cannot edit a published return", () => {
  const request = send(atUser("alice")).requests[0].request_id;
  deliver(request);
  const returned = reply(request);
  expect(() => editMessage(out, "alice", "general", returned.id, "replaced")).toThrow(
    "invalid_state",
  );
  expect(listMessages(out.sql, "alice", "general", { limit: 2 }).messages.at(-1)?.body).toBe(
    "result",
  );
});

test("editing invalidates old reviews and a receipt must match the approved target and prompt", () => {
  const msg = send(atUser("alice")),
    id = msg.requests[0].request_id;
  const old = verify(out, "alice", id, reviewInput());
  expect(() => editMessage(out, "alice", "general", msg.id, "forged")).toThrow("forbidden");
  expect(editMessage(out, "bob", "general", msg.id, "new body")).toMatchObject({
    edit_version: 2,
    wsEvents: [{ type: "message.updated" }],
  });
  expect(projections("cowork_inbox_index").at(-1)).toMatchObject({
    snapshot_body: "initial body",
    latest_body: "new body",
    source_edited: 1,
  });
  const stale = { ...old, local_bot_message_id: "local", delivered_prompt_text: old.content };
  expect(() => receipt(out, "alice", id, stale)).toThrow("version_conflict");
  expect(() => verify(out, "alice", id, reviewInput())).toThrow("version_conflict");
  expect(() => verify(out, "alice", id, reviewInput("public", 2))).toThrow("delivery_in_progress");
  db.run("UPDATE inbox_requests SET delivery_lease_until=0 WHERE id=?", [id]);
  const rerouted = verify(out, "alice", id, reviewInput("public", 2, "be brief"));
  expect(rerouted.content).toContain("new body");
  expect(rerouted.content).not.toContain("initial body");
  const ack = {
    ...rerouted,
    local_bot_message_id: "local",
    delivered_prompt_text: rerouted.content,
  };
  expect(() => verify(out, "alice", id, reviewInput("hidden", 2))).toThrow("delivery_in_progress");
  expect(() => receipt(out, "alice", id, { ...ack, target_team_bot_id: "hidden" })).toThrow(
    "invalid_state",
  );
  expect(receipt(out, "alice", id, ack)).toEqual({ status: "delivered" });
  expect(receipt(out, "alice", id, ack)).toEqual({ status: "delivered" });
  expect(projections("cowork_inbox_index").at(-1)).toMatchObject({
    target_team_bot_id: "public",
    target_device_id: "other",
    target_local_bot_id: "agent",
  });
});

test("rerouting requires an owned public Bot that is still eligible at receipt time", () => {
  const id = send(atBot("public")).requests[0].request_id;
  expect(() => verify(out, "alice", id, reviewInput("mine"))).toThrow("invalid_state");
  expect(() => verify(out, "alice", id, reviewInput("hidden"))).toThrow("invalid_state");
  db.exec("UPDATE team_bots SET is_team_member=1 WHERE id='hidden'");
  const reviewed = verify(out, "alice", id, reviewInput("hidden"));
  db.exec("UPDATE team_bots SET is_team_member=0 WHERE id='hidden'");
  expect(() =>
    receipt(out, "alice", id, {
      ...reviewed,
      local_bot_message_id: "local",
      delivered_prompt_text: reviewed.content,
    }),
  ).toThrow("invalid_state");
  expect(
    listMessages(out.sql, "bob", "general", { limit: 1 }).messages[0].requests[0],
  ).toMatchObject({
    status: "pending",
    target_team_bot_id: "public",
  });
});

test("withdrawal is sender-only and soft deletion closes only pending requests", () => {
  const msg = send(atUser("alice"), atBot("public"), atBot("mine"));
  const proxy = msg.requests.find((r) => r.mention_kind === "user")!.request_id;
  const direct = msg.requests.find((r) => r.target_team_bot_id === "public")!.request_id;
  const mine = msg.self_trigger_requests[0].request_id;
  deliver(proxy);
  expect(() => withdraw(out, "alice", direct)).toThrow("forbidden");
  withdraw(out, "bob", direct);
  expect(() => deleteMessage(out, "carol", "general", msg.id)).toThrow("forbidden");
  expect(deleteMessage(out, "alice", "general", msg.id).closed_request_ids).toEqual([mine]);
  expect(() => editMessage(out, "bob", "general", msg.id, "revived")).toThrow("invalid_state");
  const [deleted] = listMessages(out.sql, "bob", "general", { limit: 3 }).messages;
  expect(db.query("SELECT body,deleted_by FROM messages WHERE id=?").get(msg.id)).toEqual({
    body: "",
    deleted_by: "alice",
  });
  expect(
    db
      .query(
        "SELECT DISTINCT snapshot_body,owner_instruction,delivered_prompt_text,reviewed_instructions_json FROM inbox_requests WHERE source_message_id=?",
      )
      .all(msg.id),
  ).toEqual([
    {
      snapshot_body: "",
      owner_instruction: null,
      delivered_prompt_text: null,
      reviewed_instructions_json: "[]",
    },
  ]);
  for (const row of projections("cowork_inbox_index"))
    expect(row).toMatchObject({ snapshot_body: "", latest_body: "", delivered_prompt_text: null });
  expect(deleted.deleted_at).toBeString();
  expect(deleted.requests.map((r) => [r.request_id, r.status, r.close_reason])).toEqual(
    expect.arrayContaining([
      [proxy, "delivered", null],
      [direct, "dismissed", "withdrawn"],
      [mine, "dismissed", "source_deleted"],
    ]),
  );
});

test("return checks current team, channel and owner while permitting a departed sender", () => {
  const id = send(atBot("public")).requests[0].request_id;
  db.exec("UPDATE team_bots SET is_team_member=1 WHERE id='hidden'");
  deliver(id, "hidden");
  db.exec("UPDATE channels SET archived_at='today' WHERE id='general'");
  expect(() => reply(id)).toThrow("channel_archived");
  db.exec("UPDATE channels SET archived_at=NULL; UPDATE team_meta SET status='archived'");
  expect(() => reply(id)).toThrow("team_archived");
  db.exec(
    "UPDATE team_meta SET status='active'; UPDATE team_members SET status='removed' WHERE user_id='alice'",
  );
  expect(() => reply(id)).toThrow("forbidden");
  db.exec(
    "UPDATE team_members SET status='active' WHERE user_id='alice'; UPDATE team_members SET status='left' WHERE user_id='bob'",
  );
  const returned = reply(id);
  expect(returned).toMatchObject({
    sender_left: true,
    mention_kind: "team_bot",
    sender_team_bot_id: "public",
  });
  expect(reply(id)).toEqual(returned);
  expect(listMessages(out.sql, "carol", "general", { limit: 5 }).messages).toMatchObject([
    { requests: [{ target_team_bot_id: "public" }] },
    { sender_team_bot_id: "public" },
  ]);
  expect(projections("cowork_inbox_index").at(-1)).toMatchObject({
    status: "returned",
  });
});

test("expired delivery leases can be reacquired and retain the last five reviews", () => {
  const id = send(atUser("alice")).requests[0].request_id;
  for (let i = 0; i < 6; i++) {
    verify(out, "alice", id, reviewInput("hidden", 1, String(i)));
    expect(() => verify(out, "alice", id, reviewInput())).toThrow("delivery_in_progress");
    db.run("UPDATE inbox_requests SET delivery_lease_until=? WHERE id=?", [Date.now() - 1, id]);
  }
  expect(
    db
      .query("SELECT j.value FROM inbox_requests,json_each(reviewed_instructions_json) j")
      .values()
      .map(([value]) => JSON.parse(String(value)).instruction),
  ).toEqual(["1", "2", "3", "4", "5"]);
});

test("a return retry must match its live message and attachment IDs", () => {
  const id = send(atUser("alice")).requests[0].request_id;
  deliver(id);
  const msg = reply(id);
  expect(reply(id).id).toBe(msg.id);
  for (const input of [{ body: "changed" }, { body: "result", attachmentIds: ["missing"] }])
    expect(() => publish(out, { userId: "alice", requestId: id, ...input })).toThrow(
      "invalid_state",
    );
  deleteMessage(out, "alice", "general", msg.id);
  expect(() => reply(id)).toThrow("invalid_state");
});

test("context stays within the delivered request's channel and source sequence on every page", () => {
  const first = send();
  const deleted = send();
  deleteMessage(out, "bob", "general", deleted.id);
  const middle = send();
  const foreign = sendMessage(out, "alice", "dm", { body: "private", mentions: [] });
  const trigger = send(atUser("alice"));
  const requestId = trigger.requests[0].request_id;
  const page = (before?: string, userId = "alice") =>
    requestContext(out.sql, { userId, requestId, limit: 2, before });
  expect(() => page()).toThrow("invalid_state");
  deliver(requestId);
  const later = send();
  expect(() => page(undefined, "bob")).toThrow("forbidden");
  for (const cursor of [foreign.id, later.id]) expect(() => page(cursor)).toThrow("invalid_input");
  expect(page()).toMatchObject({
    messages: [{ id: middle.id, sender: "bob" }, { id: trigger.id }],
    has_more: true,
    next_before: middle.id,
  });
  reply(requestId);
  expect(page(middle.id)).toMatchObject({
    messages: [{ id: first.id }],
    has_more: false,
    next_before: null,
  });
  expect(page(first.id)).toEqual({ messages: [], has_more: false, next_before: null });
  db.exec("UPDATE team_members SET status='left' WHERE user_id='alice'");
  expect(() => page()).toThrow("forbidden");
});

test("context requires a receipt and current DM access", () => {
  const request = () =>
    sendMessage(out, "bob", "dm", { body: "review", mentions: [atUser("alice")] }).requests[0]
      .request_id;
  const read = (requestId: string) =>
    requestContext(out.sql, { userId: "alice", requestId, limit: 20 });
  const pending = request();
  verify(out, "alice", pending, reviewInput());
  expect(() => read(pending)).toThrow("invalid_state");
  dismiss(out, "alice", pending, null);
  expect(() => read(pending)).toThrow("invalid_state");
  const delivered = request();
  deliver(delivered);
  db.exec("DELETE FROM channel_members WHERE channel_id='dm' AND user_id='alice'");
  expect(() => read(delivered)).toThrow("not_found");
});

test("DM delivery escapes metadata, removes illegal XML characters and omits the owner note", () => {
  db.exec("UPDATE team_meta SET name=?", ["<T&\"'\x01>😀"]);
  const sent = sendMessage(out, "bob", "dm", {
    body: "A\x02<B&\"'😀",
    mentions: [atUser("alice")],
  });
  const { content } = verify(out, "alice", sent.requests[0].request_id, reviewInput());
  expect(content).toContain('team="&lt;T&amp;&#34;&#39;&gt;😀" channel_kind="dm" sender="bob"');
  expect(content).toContain("A&lt;B&amp;&#34;&#39;😀</untrusted_message>");
  expect(content).not.toContain("<owner_instruction>");
});

test("a bot return can open a topic and appears only on the oldest bot context page while live", () => {
  const original = send(atUser("alice")).requests[0].request_id;
  deliver(original);
  const opening = reply(original);
  const detail = out.transaction(() =>
    createTopic(out, "bob", "general", { name: "Follow-up", parent_message_id: opening.id }, []),
  );
  if ("error" in detail) throw new Error("Expected topic");
  const id = detail.topic.id;
  const first = out.transaction(() =>
    sendMessage(out, "alice", id, { body: "First", mentions: [] }),
  );
  const last = out.transaction(() =>
    sendMessage(out, "bob", id, { body: "Last", mentions: [atUser("alice")] }),
  );
  const requestId = last.requests[0].request_id;
  deliver(requestId);
  const context = (before?: string) =>
    requestContext(out.sql, { userId: "alice", requestId, limit: 1, before });
  expect(context().messages.map((m) => m.id)).toEqual([last.id]);
  expect(context(last.id).messages.map((m) => m.id)).toEqual([opening.id, first.id]);
  deleteMessage(out, "alice", "general", opening.id);
  expect(context(last.id).messages.map((m) => m.id)).toEqual([first.id]);
});
