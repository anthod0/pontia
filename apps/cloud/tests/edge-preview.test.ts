import { afterEach, expect, mock, test } from "bun:test";
import type { RequestEvent } from "@sveltejs/kit";
import { base64url, jwtVerify } from "jose";
import { createHash, createHmac } from "node:crypto";
import { sha256Base64url } from "@pontia/cloud-auth";
import { edges, users } from "@pontia/cloud-db/schema";
import { confirmEdgePreview } from "../src/lib/server/edge-preview";
import { testDatabase } from "./database";
import { mockProvider } from "./provider";

const database = testDatabase();
const edgeId = "0199791c-6600-7000-8000-000000000001";
const secret = base64url.encode(new Uint8Array(32).fill(31));
const credential = `pec_v1_${edgeId}_${secret}`;
const hostname = "brave-atlas.edge.pontia.dev";
afterEach(() => mock.restore());

function event(body: unknown) {
  const url = new URL("https://pontia.example/api/edge/preview/confirm");
  return {
    url,
    request: new Request(url, {
      method: "POST",
      headers: { Authorization: `Bearer ${credential}`, "Content-Type": "application/json" },
      body: JSON.stringify(body),
    }),
    platform: {
      env: {
        DB: database.binding,
        EDGE_DNS_RATE_LIMIT: {
          async limit() {
            return { success: true };
          },
        },
      },
    },
  } as unknown as RequestEvent;
}

async function registered() {
  await database.db.insert(users).values({ id: "owner" });
  await database.db.insert(edges).values({
    id: edgeId,
    userId: "owner",
    name: "Brave Atlas",
    tunnelUrl: `wss://${hostname}:8443/tunnel`,
    serviceCredentialHash: await sha256Base64url(secret),
  });
}

test.each([undefined, {}, { preview_base_hostname: null, extra: true }])(
  "rejects invalid confirmation %j",
  async (input) => {
    await registered();
    expect((await confirmEdgePreview(event(input))).status).toBe(400);
  },
);

test.each([
  "localhost",
  "127.0.0.1",
  "preview.internal",
  "pontia.dev",
  "app.pontia.dev",
  "pontia.run",
  ["a".repeat(63), "b".repeat(63), "c".repeat(63), "d".repeat(23)].join("."),
])("rejects custom preview base %s", async (base) => {
  await registered();
  expect((await confirmEdgePreview(event({ preview_base_hostname: base }))).status).toBe(400);
});

test("a custom preview requires public wildcard DNS and a signed probe on the tunnel port", async () => {
  await registered();
  const base = "spangled-random.pontia.run";
  const keys = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const signingKey = base64url.encode(
    new Uint8Array(await crypto.subtle.exportKey("pkcs8", keys.privateKey)),
  );
  const confirm = () => {
    const request = event({ preview_base_hostname: base });
    request.platform!.env.E2E_CAPABILITY_SIGNING_KEY = signingKey;
    return confirmEdgePreview(request);
  };
  let wildcard = false;
  let prove = false;
  let probes = 0;
  const names = new Set<string>();
  mockProvider(async (input, init) => {
    const url = new URL(String(input));
    if (url.hostname === "cloudflare-dns.com") {
      const name = url.searchParams.get("name")!;
      names.add(name);
      expect(name.endsWith("." + base)).toBe(true);
      const data = name === "probe." + base || wildcard ? "8.8.8.8" : "10.0.0.1";
      return Response.json({
        Status: 0,
        Answer: url.searchParams.get("type") === "A" ? [{ type: 1, data }] : [],
      });
    }
    probes++;
    expect(url.href).toBe(
      "https://probe.spangled-random.pontia.run:8443/__pontia/verify-ownership",
    );
    if (!prove) return new Response("invalid proof");
    const { payload } = await jwtVerify(
      new Headers(init?.headers).get("Authorization")!.slice(7),
      keys.publicKey,
      { audience: edgeId },
    );
    const key = createHash("sha256")
      .update("pontia-edge-ownership-key-v1\0")
      .update(base64url.decode(secret))
      .digest();
    return new Response(
      createHmac("sha256", key)
        .update(
          ["pontia-edge-ownership-v1", edgeId, url.hostname, url.port, payload.jti].join("\0"),
        )
        .digest("base64url"),
    );
  });
  expect((await confirm()).status).toBe(422);
  expect(names.size).toBe(2);
  expect(probes).toBe(0);
  wildcard = true;
  expect((await confirm()).status).toBe(422);
  expect(await database.db.select().from(edges).get()).toMatchObject({
    previewEnabled: 0,
    previewBaseHostname: null,
  });
  prove = true;
  expect((await confirm()).status).toBe(200);
  expect((await confirm()).status).toBe(200);
  expect(await database.db.select().from(edges).get()).toMatchObject({
    previewEnabled: 1,
    previewBaseHostname: base,
  });
});

test("a custom preview hostname owned by another edge returns conflict", async () => {
  await registered();
  await database.db.insert(edges).values({
    id: crypto.randomUUID(),
    userId: "owner",
    name: "Other",
    serviceCredentialHash: "other",
    tunnelUrl: "wss://other.example.com/tunnel",
    previewBaseHostname: "preview.example.com",
  });
  expect(
    (await confirmEdgePreview(event({ preview_base_hostname: "preview.example.com" }))).status,
  ).toBe(409);
});

test("clearing releases only a custom preview on a domain edge", async () => {
  await registered();
  const clear = () => confirmEdgePreview(event({ preview_base_hostname: null }));
  await database.db
    .update(edges)
    .set({ previewEnabled: 1, previewBaseHostname: "preview.example.com" });
  expect((await clear()).status).toBe(200);
  expect(await database.db.select().from(edges).get()).toMatchObject({
    previewEnabled: 0,
    previewBaseHostname: null,
  });
  await database.db.update(edges).set({ tunnelUrl: "wss://8.8.8.8/tunnel", previewEnabled: 1 });
  for (const base of [null, "preview.example.com"]) {
    expect((await confirmEdgePreview(event({ preview_base_hostname: base }))).status).toBe(409);
  }
  expect(await database.db.select().from(edges).get()).toMatchObject({ previewEnabled: 1 });
});
