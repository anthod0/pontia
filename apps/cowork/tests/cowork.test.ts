import { afterAll, beforeAll, expect, test } from "bun:test";
import { mkdtempDisposableSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { SignJWT } from "jose";
import { v7 } from "uuid";
import { Miniflare } from "miniflare";

const root = mkdtempDisposableSync(join(tmpdir(), "pontia-cowork-"));
const secret = "cowork-local-test-signing-key-at-least-32";
const origin = "https://app.pontia.dev";
const owner = v7(),
  guest = v7(),
  outsider = v7(),
  device = v7();
let mf: Miniflare;
let db: D1Database;
const cookies = new Map<string, string>();
async function token(user: string, iat: number, exp: number, typ = "at+jwt") {
  return new SignJWT({
    user_id: user,
    display_name: user === owner ? "Owner" : "Guest",
    avatar_url: null,
  })
    .setSubject(v7())
    .setIssuedAt(iat)
    .setExpirationTime(exp)
    .setProtectedHeader({ typ, alg: "HS256" })
    .sign(new TextEncoder().encode(secret));
}
function manifest(contents: string) {
  return {
    mainModule: "index.js",
    modulesRoot: root.path,
    modules: { "index.js": { type: "esm" as const, contents } },
  };
}
beforeAll(async () => {
  const build = await Bun.build({
    entrypoints: [join(import.meta.dir, "../src/index.ts")],
    target: "browser",
    external: ["cloudflare:workers"],
  });
  if (!build.success) throw new AggregateError(build.logs);
  mf = new Miniflare({
    unsafeInspectDurableObjects: true,
    resourcePersistencePath: join(root.path, "storage"),
    resourceTmpPath: join(root.path, "tmp"),
    workers: [
      {
        config: {
          name: "cowork",
          compatibilityDate: "2026-08-11",
          manifest: manifest(await build.outputs[0].text()),
          exports: {
            TeamDurableObject: { type: "durable-object", storage: "sqlite" },
            CoworkInternalRpc: { type: "worker" },
          },
          env: {
            DB: { type: "d1", id: "test-db" },
            TEAM_DO: { type: "durable-object", worker: "cowork", exportName: "TeamDurableObject" },
            PUBLIC_DASHBOARD_ORIGIN: { type: "text", value: origin },
            JWT_SECRET: { type: "text", value: secret },
            COWORK_RATE_LIMIT: {
              type: "rate-limit",
              namespace: "1004",
              simple: { limit: 500, period: 60 },
            },
          },
        },
      },
      {
        config: {
          name: "cloud-client",
          compatibilityDate: "2026-08-11",
          manifest: manifest(
            "export default { async fetch(r,env){ return Response.json(await env.COWORK_SERVICE.publishReturn(await r.json())) } }",
          ),
          env: {
            COWORK_SERVICE: { type: "worker", worker: "cowork", exportName: "CoworkInternalRpc" },
          },
        },
      },
    ],
  });
  db = (await mf.getD1Database("DB", "cowork")) as unknown as D1Database;
  const sql = await Bun.file(
    join(import.meta.dir, "../../cloud/migrations/20261202114701_cowork_phase1/migration.sql"),
  ).text();
  await db.batch(
    [
      "CREATE TABLE users(id TEXT PRIMARY KEY)",
      "CREATE TABLE devices(id TEXT PRIMARY KEY,user_id TEXT REFERENCES users)",
      ...sql.split("--> statement-breakpoint"),
    ].map((s) => db.prepare(s.trim())),
  );
  const now = Math.floor(Date.now() / 1000);
  for (const user of [owner, guest, outsider]) {
    await db.prepare("INSERT INTO users VALUES(?)").bind(user).run();
    cookies.set(user, await token(user, now, now + 900));
  }
  await db.prepare("INSERT INTO devices VALUES(?,?)").bind(device, owner).run();
});
afterAll(async () => {
  try {
    await mf?.dispose();
  } finally {
    root.remove();
  }
});
function request(
  path: string,
  user?: string,
  method = "GET",
  body?: unknown,
  headers: Record<string, string> = {},
) {
  return mf.dispatchFetch("https://pontia.dev/api/cowork" + path, {
    method,
    headers: {
      origin,
      "content-type": "application/json",
      ...(user ? { cookie: "__Host-_at=" + cookies.get(user) } : {}),
      ...headers,
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
}
async function api(path: string, user?: string, method = "GET", body?: unknown, status = 200) {
  const res = await request(path, user, method, body);
  const data = (await res.json()) as Record<string, any>;
  expect(res.status, JSON.stringify(data)).toBe(status);
  return data;
}
async function rpc(userId: string, requestId: string, body: string, sensitiveOverrideAck = false) {
  const caller = await mf.getWorker("cloud-client");
  const res = await caller.fetch("https://cloud.test/return", {
    method: "POST",
    body: JSON.stringify({ userId, requestId, body, sensitiveOverrideAck }),
  });
  return (await res.json()) as { status: number; error?: string; id?: string };
}
test("access cookie claims, credentialed preflight and write origin", async () => {
  const now = Math.floor(Date.now() / 1000);
  for (const invalid of [
    "invalid",
    await token(owner, now - 900, now),
    await token(owner, now, now + 901),
    await token(owner, now, now + 30, "oauth-state+jwt"),
  ]) {
    expect(
      (await request("/inbox", undefined, "GET", undefined, { cookie: "__Host-_at=" + invalid }))
        .status,
    ).toBe(401);
  }
  expect(
    (await request("/teams", undefined, "GET", undefined, { cookie: "__Host-_rt=test" })).status,
  ).toBe(401);
  for (const invalidOrigin of ["", "https://other.test"])
    expect(
      (await request("/teams", owner, "POST", { name: "Team" }, { origin: invalidOrigin })).status,
    ).toBe(403);
  const preflight = await request("/teams", undefined, "OPTIONS", undefined, {
    "access-control-request-method": "POST",
  });
  expect(preflight.headers.get("access-control-allow-origin")).toBe(origin);
  expect(preflight.headers.get("access-control-allow-credentials")).toBe("true");
});
async function setupTeam() {
  const t = await api("/teams", owner, "POST", { name: "Example" }, 201);
  const base = "/teams/" + t.id,
    msg = base + "/channels/" + t.channel_id + "/messages";
  const invite = await api(base + "/invites", owner, "POST", { max_uses: 1 }, 201);
  const link = "/invites/" + invite.code;
  expect(await api(link)).toMatchObject({ name: "Example", member_count: 1, status: "active" });
  await api(link + "/join", guest, "POST");
  const bot = await api(
    base + "/bots",
    owner,
    "POST",
    { device_id: device, local_bot_id: "local-bot", name: "Helper" },
    201,
  );
  const mention = { target_kind: "team_bot", target_id: bot.id };
  return { base, msg, link, bot, t, mention };
}
test("invitation quota, membership and device ownership", async () => {
  const { base, msg, link, bot } = await setupTeam();
  await api(link + "/join", guest, "POST");
  await api(link + "/join", outsider, "POST", undefined, 410);
  expect(await api(link)).toMatchObject({ status: "exhausted", member_count: 2 });
  expect((await api(base + "/members", guest)).bots).toEqual([bot]);
  await api(base + "/members", outsider, "GET", undefined, 403);
  await api(msg, outsider, "POST", { body: "private" }, 403);
  await api(base + "/invites", guest, "POST", {}, 403);
  await api(
    base + "/bots",
    guest,
    "POST",
    { device_id: device, local_bot_id: "other", name: "Other" },
    403,
  );
  await api(base + "/bots/" + bot.id, guest, "DELETE", undefined, 403);
});
test("mention, review, receipt and concurrent CLI returns project the same request", async () => {
  const { base, msg, t, bot, mention } = await setupTeam();
  const sent = await api(
    msg,
    guest,
    "POST",
    { body: "Please review", mentions: [mention, mention] },
    201,
  );
  expect(sent.requests).toHaveLength(1);
  const rid = sent.requests[0].request_id,
    path = base + "/requests/" + rid;
  const inbox = "/inbox?team_id=" + t.id;
  expect((await api(inbox, owner)).items).toMatchObject([
    {
      snapshot_body: "Please review",
      latest_body: "Please review",
      status: "pending",
      target_local_bot_id: "local-bot",
    },
  ]);
  expect((await api(inbox, guest)).items).toEqual([]);
  const review = { target_team_bot_id: bot.id, expected_message_version: 1 };
  expect(await rpc(owner, rid, "Done")).toMatchObject({ status: 409 });
  await api(path + "/verify-delivery", guest, "POST", review, 403);
  await api(
    path + "/verify-delivery",
    owner,
    "POST",
    { ...review, expected_message_version: 2 },
    409,
  );
  const { content } = await api(path + "/verify-delivery", owner, "POST", {
    ...review,
    owner_instruction: "Be brief",
  });
  expect(content).toContain("pontia cowork reply --request-id " + rid);
  expect(content).toContain("Be brief");
  // The local Bot can accept the first prompt while another tab reviews the request.
  await api(path + "/verify-delivery", owner, "POST", {
    ...review,
    owner_instruction: "Include detail",
  });
  const receipt = {
    ...review,
    delivered_prompt_text: content,
    local_bot_message_id: "local-message",
  };
  await api(
    path + "/receipt",
    owner,
    "POST",
    { ...receipt, delivered_prompt_text: "changed" },
    409,
  );
  await api(path + "/receipt", owner, "POST", receipt);
  await api(path + "/receipt", owner, "POST", receipt);
  expect(await rpc(guest, rid, "Done")).toMatchObject({ status: 403 });
  expect(await rpc(owner, rid, "Found /home/alice/private")).toEqual({
    status: 422,
    error: "sensitive_content_detected",
  });
  for (const sensitiveBody of [
    '{"api_key":"example-long-key"}',
    "-----BEGIN OPENSSH PRIVATE KEY-----",
  ]) {
    expect(await rpc(owner, rid, sensitiveBody)).toEqual({
      status: 422,
      error: "sensitive_content_detected",
    });
  }
  const [a, b] = await Promise.all([
    rpc(owner, rid, "Found /home/alice/private", true),
    rpc(owner, rid, "Found /home/alice/private", true),
  ]);
  expect(a.status).toBe(200);
  expect(b).toEqual(a);
  const polled = await api(msg + "?after_seq=" + sent.seq, guest);
  expect(polled.messages).toMatchObject([
    { id: a.id, kind: "bot_return", source_request_id: rid, sender_team_bot_id: bot.id },
  ]);
  expect((await api(msg + "?cursor=" + polled.messages[0].seq, guest)).messages).toMatchObject([
    { id: sent.id, requests: [{ status: "returned" }] },
  ]);
  expect((await api(inbox + "&status=returned", owner)).items).toMatchObject([
    { request_id: rid, local_bot_message_id: "local-message", delivered_prompt_text: content },
  ]);
  expect(
    (await api("/teams", owner)).teams.find((row: { id: string }) => row.id === t.id),
  ).toMatchObject({ completed_inbox_count: 1, pending_inbox_count: 0, in_progress_inbox_count: 0 });
});
test("dismissal and bot removal close pending requests and roll back invalid mentions", async () => {
  const { base, msg, t, bot, mention } = await setupTeam();
  const send = () => api(msg, guest, "POST", { body: "Question", mentions: [mention] }, 201);
  const first = await send(),
    second = await send();
  await api(base + "/requests/" + first.requests[0].request_id + "/dismiss", owner, "POST", {
    rejection_reason: "duplicate",
  });
  await api(base + "/bots/" + bot.id, owner, "DELETE");
  const changes = await api(msg + "?after_seq=" + second.seq, guest);
  expect(changes.messages).toEqual([]);
  expect(changes.request_updates).toMatchObject([
    { request_id: first.requests[0].request_id, close_reason: "rejected" },
    { request_id: second.requests[0].request_id, close_reason: "bot_unbound" },
  ]);
  expect(
    (await api(msg + "?after_seq=" + second.seq + "&after_sync_seq=" + changes.sync_seq, guest))
      .request_updates,
  ).toEqual([]);
  await api(msg, guest, "POST", { body: "Invalid", mentions: [mention] }, 400);
  expect((await api(msg, guest)).messages.map((m: { seq: number }) => m.seq)).toEqual([
    first.seq,
    second.seq,
  ]);
  const ended = (await api("/inbox?team_id=" + t.id + "&status=dismissed", owner)).items;
  expect(ended).toHaveLength(2);
  expect(ended.map((r: { close_reason: string }) => r.close_reason).sort()).toEqual([
    "bot_unbound",
    "rejected",
  ]);
});

async function waitForItem(teamId: string, status: string) {
  const end = Date.now() + 6000;
  do {
    const { items } = await api("/inbox?team_id=" + teamId + "&status=" + status, owner);
    if (items.length) return items[0];
    await Bun.sleep(150);
  } while (Date.now() < end);
  throw new Error("Inbox projection did not reach " + status);
}
test("the alarm retries a failed D1 projection without a second team request", async () => {
  const { t, msg, mention } = await setupTeam();
  await db
    .prepare(
      "CREATE TRIGGER simulate_outage BEFORE INSERT ON cowork_inbox_index BEGIN SELECT RAISE(ABORT,'test outage'); END",
    )
    .run();
  let rid: string;
  try {
    const sent = await api(msg, guest, "POST", { body: "Retry later", mentions: [mention] }, 201);
    rid = sent.requests[0].request_id;
    expect((await api("/inbox?team_id=" + t.id, owner)).items).toEqual([]);
  } finally {
    await db.prepare("DROP TRIGGER simulate_outage").run();
  }
  expect(await waitForItem(t.id, "pending")).toMatchObject({
    request_id: rid,
    snapshot_body: "Retry later",
  });
}, 10000);

test("delivery expires after seven days and the alarm closes the request", async () => {
  const { t, msg, base, bot, mention } = await setupTeam();
  const sent = await api(msg, guest, "POST", { body: "Expire", mentions: [mention] }, 201);
  const rid = sent.requests[0].request_id;
  const { items } = await api("/inbox?team_id=" + t.id, owner);
  expect(
    Math.abs(Date.parse(items[0].expires_at) - Date.parse(items[0].created_at) - 7 * 86400000),
  ).toBeLessThan(1000);
  const storage = await mf.unsafeGetDurableObjectStorage("cowork", "TeamDurableObject", {
    name: t.id,
  });
  await storage.exec(
    "UPDATE inbox_requests SET expires_at=? WHERE id=?",
    new Date(Date.now() - 1000).toISOString(),
    rid,
  );
  await api(
    base + "/requests/" + rid + "/verify-delivery",
    owner,
    "POST",
    { target_team_bot_id: bot.id, expected_message_version: 1 },
    410,
  );
  await api(msg, guest, "POST", { body: "Advance the alarm" }, 201);
  expect(await waitForItem(t.id, "dismissed")).toMatchObject({
    request_id: rid,
    close_reason: "timeout",
  });
}, 10000);

test("a device deleted before a binding retry leaves the team outbox usable", async () => {
  const { base, t, msg, mention } = await setupTeam();
  const removedDevice = v7();
  await db.prepare("INSERT INTO devices VALUES(?,?)").bind(removedDevice, owner).run();
  await db
    .prepare(
      "CREATE TRIGGER delay_binding BEFORE INSERT ON team_bot_bindings BEGIN SELECT RAISE(ABORT,'test outage'); END",
    )
    .run();
  try {
    await api(
      base + "/bots",
      owner,
      "POST",
      { name: "Temporary", device_id: removedDevice, local_bot_id: "temp-bot" },
      201,
    );
    await db.prepare("DELETE FROM devices WHERE id=?").bind(removedDevice).run();
  } finally {
    await db.prepare("DROP TRIGGER delay_binding").run();
  }
  await api(msg, guest, "POST", { body: "For the remaining bot", mentions: [mention] }, 201);
  expect(await waitForItem(t.id, "pending")).toMatchObject({
    target_device_id: device,
    snapshot_body: "For the remaining bot",
  });
}, 10000);
