import { beforeEach, expect, mock, test } from "bun:test";
import { sha256Base64url } from "../src/lib/server/crypto";
import { authSessions, users } from "../src/lib/server/db/schema";
import { POST } from "../src/routes/api/remote/cowork/reply/+server";
import { testDatabase } from "./database";

type Publish = App.Platform["env"]["COWORK_SERVICE"]["publishReturn"];
const database = testDatabase();
const userId = "0195e7d0-1b22-7c33-9d44-123456789abc";
const sessionId = "0195e7d1-1b22-7c33-9d44-123456789abc";
const requestId = "0195e7d2-1b22-7c33-9d44-123456789abc";
const secret = "A".repeat(43);
const token = `ptr_v1_${sessionId}_${secret}`;
const reply = { request_id: requestId, body: "  reply\n" };
const published = { status: 200, id: "0195e7d3-1b22-7c33-9d44-123456789abc", seq: 3 } as const;

beforeEach(async () => {
  await database.db.insert(users).values({ id: userId });
  await database.db.insert(authSessions).values({
    id: sessionId,
    userId,
    kind: "cli",
    tokenHash: await sha256Base64url(secret),
  });
});

function post(body: string, publishReturn: Publish, credential: string | null = token) {
  return POST({
    request: new Request("https://pontia.dev/api/remote/cowork/reply", {
      method: "POST",
      headers: credential ? { authorization: `Bearer ${credential}` } : {},
      body,
    }),
    platform: { env: { DB: database.binding, COWORK_SERVICE: { publishReturn } } },
  } as unknown as Parameters<typeof POST>[0]);
}

test("rejects missing and invalid CLI credentials before parsing or forwarding", async () => {
  const publish = mock(async () => published);
  for (const credential of [null, "invalid"]) {
    const response = await post("{", publish, credential);
    expect(response.status).toBe(401);
    expect((await response.json()) as Record<string, unknown>).toEqual({
      error: "invalid_credentials",
    });
  }
  expect(publish).not.toHaveBeenCalled();
});

test("rejects malformed JSON and invalid reply fields before forwarding", async () => {
  const publish = mock(async () => published);
  for (const body of [
    "{",
    "null",
    "[]",
    JSON.stringify({ body: "reply" }),
    JSON.stringify({ ...reply, request_id: crypto.randomUUID() }),
    JSON.stringify({ request_id: requestId }),
    JSON.stringify({ ...reply, body: 42 }),
    JSON.stringify({ ...reply, body: "  " }),
    JSON.stringify({ ...reply, body: "x".repeat(16001) }),
    JSON.stringify({ ...reply, sensitive_override_ack: "true" }),
    JSON.stringify({ ...reply, sensitive_override_ack: null }),
  ]) {
    const response = await post(body, publish);
    expect(response.status).toBe(400);
    expect((await response.json()) as Record<string, unknown>).toEqual({ error: "invalid_input" });
  }
  expect(publish).not.toHaveBeenCalled();
});

test("publishes the original text as the authenticated user with the requested acknowledgement", async () => {
  const publish = mock<Publish>(async () => published);
  for (const ack of [undefined, false, true]) {
    const response = await post(
      JSON.stringify({ ...reply, sensitive_override_ack: ack, user_id: "spoofed" }),
      publish,
    );
    expect(response.status).toBe(200);
    expect((await response.json()) as Record<string, unknown>).toEqual({
      id: published.id,
      seq: 3,
    });
    expect(publish).toHaveBeenLastCalledWith({
      userId,
      requestId,
      body: reply.body,
      sensitiveOverrideAck: ack ?? false,
    });
  }
});

test("maps Cowork domain failures to CLI HTTP responses", async () => {
  for (const result of [
    { status: 400, error: "invalid_input" },
    { status: 401, error: "unauthorized" },
    { status: 403, error: "forbidden" },
    { status: 404, error: "not_found" },
    { status: 409, error: "invalid_state" },
    { status: 422, error: "sensitive_content_detected", findings: ["private_key"] },
  ] satisfies Awaited<ReturnType<Publish>>[]) {
    const response = await post(JSON.stringify(reply), async () => result);
    const { status, ...payload } = result;
    expect(response.status).toBe(status);
    expect((await response.json()) as Record<string, unknown>).toEqual(payload);
  }
});

test("includes an empty findings list when Cowork only reports sensitive content", async () => {
  const response = await post(JSON.stringify(reply), async () => ({
    status: 422,
    error: "sensitive_content_detected",
  }));
  expect(response.status).toBe(422);
  expect((await response.json()) as Record<string, unknown>).toEqual({
    error: "sensitive_content_detected",
    findings: [],
  });
});

test("returns 503 when the Cowork service call fails", async () => {
  const response = await post(JSON.stringify(reply), async () => {
    throw new Error("RPC failed");
  });
  expect(response.status).toBe(503);
  expect((await response.json()) as Record<string, unknown>).toEqual({
    error: "cowork_unavailable",
  });
});
