import { afterEach, expect, mock, spyOn, test } from "bun:test";
import type { RequestEvent } from "@sveltejs/kit";
import { base64url, jwtVerify } from "jose";
import { createHash, createHmac } from "node:crypto";
import { sha256Base64url } from "@pontia/cloud-auth";
import { edges, users } from "@pontia/cloud-db/schema";
import { CloudflareDnsProvider } from "../src/lib/server/edge-network";
import { POST } from "../src/routes/api/edge/dns-challenge/+server";
import { manageEdgePreview } from "../src/lib/server/edge-preview";
import { testDatabase } from "./database";
import { mockProvider } from "./provider";

const database = testDatabase();
const call = POST as unknown as (event: RequestEvent) => Promise<Response>;
const edgeId = "0199791c-6600-7000-8000-000000000001";
const secret = base64url.encode(new Uint8Array(32).fill(31));
const credential = `pec_v1_${edgeId}_${secret}`;
const hostname = "brave-atlas.edge.pontia.dev";
const previewHostname = "brave-atlas.pontia.run";
const value = "x".repeat(43);
afterEach(() => mock.restore());

function event(
  body: unknown,
  token = credential,
  allowed = true,
  keys: string[] = [],
  owners: string | null = "other-owner, owner",
) {
  const url = new URL("https://pontia.example/api/edge/dns-challenge");
  return {
    url,
    request: new Request(url, {
      method: "POST",
      headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
      body: JSON.stringify(body),
    }),
    platform: {
      env: {
        DB: database.binding,
        PREVIEW_ZONE: "pontia.run",
        ...(owners === null ? {} : { LEGACY_EDGE_DNS_OWNER_IDS: owners }),
        CLOUDFLARE_PREVIEW_DNS_ZONE_ID: "preview-zone",
        CLOUDFLARE_DNS_TOKEN: "provider-secret",
        CLOUDFLARE_DNS_ZONE_ID: "zone",
        EDGE_DNS_RATE_LIMIT: {
          async limit({ key }: { key: string }) {
            keys.push(key);
            return { success: allowed };
          },
        },
      },
    },
  } as unknown as RequestEvent;
}

async function registered(
  accessScope: "private" | "public" = "private",
  endpoint: { tunnelUrl: string; previewLabel?: string } = {
    tunnelUrl: `wss://${hostname}:8443/tunnel`,
    previewLabel: "brave-atlas",
  },
) {
  await database.db.insert(users).values({ id: "owner" });
  await database.db.insert(edges).values({
    id: edgeId,
    userId: "owner",
    accessScope,
    name: "Brave Atlas",
    ...endpoint,
    serviceCredentialHash: await sha256Base64url(secret),
  });
}

function unexpectedProvider() {
  mockProvider(async () => {
    throw new Error("Cloudflare DNS must not be called");
  });
}

test("TXT publication retries reuse value and old cleanup cannot delete newer values", async () => {
  const records = [
    {
      id: "newer",
      type: "TXT",
      name: `_acme-challenge.${previewHostname}`,
      content: "y".repeat(43),
    },
  ];
  const writes: string[] = [];
  mockProvider(async (input, init) => {
    const url = String(input);
    if (init?.method === "POST") {
      records.push({ id: "current", ...JSON.parse(String(init.body)) });
      writes.push("create");
    } else if (init?.method === "DELETE") {
      const id = url.split("/").at(-1);
      const index = records.findIndex((record) => record.id === id);
      if (index !== -1) records.splice(index, 1);
      writes.push(`delete:${id}`);
    }
    return Response.json({ success: true, result: records });
  });
  const dns = new CloudflareDnsProvider("secret", "preview-zone", "pontia.run");
  await dns.publishTxt(previewHostname, value);
  await dns.publishTxt(previewHostname, value);
  await dns.cleanupTxt(previewHostname, value);
  await dns.cleanupTxt(previewHostname, value);
  expect(writes).toEqual(["create", "delete:current"]);
  expect(records.map((record) => record.id)).toEqual(["newer"]);
  await expect(dns.publishTxt("attacker.example", value)).rejects.toThrow();
});

test("renewal authenticates before edge-ID rate limiting and derives its own TXT hostname", async () => {
  await registered();
  const keys: string[] = [];
  const body = { scope: "preview", operation: "publish", value };
  expect((await call(event(body, "invalid", true, keys))).status).toBe(401);
  expect(keys).toEqual([]);
  expect((await call(event(body, credential, false, keys))).status).toBe(429);
  expect(keys).toEqual([edgeId]);
  expect((await call(event({ ...body, hostname: "attacker.example" }))).status).toBe(400);
  const requests: string[] = [];
  mockProvider(async (input, init) => {
    requests.push(init?.method === "POST" ? String(init.body) : String(input));
    return Response.json({ success: true, result: [] });
  });
  const log = spyOn(console, "info").mockImplementation(() => undefined);
  expect((await call(event(body))).status).toBe(200);
  expect(JSON.parse(requests[1])).toMatchObject({
    name: `_acme-challenge.${previewHostname}`,
    content: JSON.stringify(value),
  });
  expect(JSON.stringify(log.mock.calls)).not.toContain(credential);
  expect(JSON.stringify(log.mock.calls)).not.toContain("provider-secret");
  expect((await call(event({ scope: "preview", operation: "cleanup", value }))).status).toBe(200);
});

test("DNS challenges no longer accept deployment tickets", async () => {
  await registered();
  unexpectedProvider();
  for (const operation of ["publish", "cleanup"]) {
    const response = await call(
      event({ scope: "preview", operation, value, ticket: "pet_v1_ticket" }),
    );
    expect(response.status).toBe(400);
    expect((await response.json()) as unknown).toEqual({ error: "invalid_dns_challenge" });
  }
  // An unregistered credential is rejected even with a cleanup-only request.
  expect(
    (
      await call(
        event(
          { scope: "preview", operation: "cleanup", value },
          credential.replace(edgeId, "0199791c-6600-7000-8000-000000000002"),
        ),
      )
    ).status,
  ).toBe(401);
});

test.each([
  ["unset", null],
  ["empty", ""],
  ["blank entries", " , "],
  ["another owner", "other-owner"],
] as const)(
  "edges outside the legacy DNS owner allowlist (%s) cannot use Cloud DNS or previews",
  async (_case, owners) => {
    await registered();
    unexpectedProvider();
    const keys: string[] = [];
    const response = await call(
      event({ operation: "publish", value, scope: "preview" }, credential, true, keys, owners),
    );
    expect(response.status).toBe(403);
    expect((await response.json()) as unknown).toEqual({ error: "forbidden" });
    for (const operation of ["provision", "confirm"] as const) {
      const response = await manageEdgePreview(
        event({}, credential, true, keys, owners),
        operation,
      );
      expect(response.status).toBe(403);
    }
    expect(keys).toEqual([]);
    expect((await database.db.select().from(edges).get())?.previewEnabled).toBe(0);
  },
);

test("self-hosted edges on their own domains have no Cloud DNS or preview", async () => {
  await registered("private", { tunnelUrl: "wss://edge.example.com/tunnel" });
  unexpectedProvider();
  const response = await call(event({ operation: "publish", value, scope: "preview" }));
  expect(response.status).toBe(409);
  expect((await response.json()) as unknown).toEqual({ error: "invalid_edge" });
  for (const operation of ["provision", "confirm"] as const) {
    expect((await manageEdgePreview(event({}), operation)).status).toBe(409);
  }
});

test("control and unscoped challenges are rejected before DNS access", async () => {
  await registered();
  unexpectedProvider();
  for (const scope of ["control", undefined]) {
    for (const operation of ["publish", "cleanup"]) {
      expect((await call(event({ scope, operation, value }))).status).toBe(400);
    }
  }
});

test.each([[], ["10.0.0.1"], ["8.8.8.8", "1.1.1.1"]])(
  "wildcard provisioning requires one public IPv4 address for a custom tunnel",
  async (...addresses) => {
    await registered("private", {
      tunnelUrl: "wss://cn-north-2.pontia.cn/tunnel",
      previewLabel: "heady-cross",
    });
    const requests: string[] = [];
    mockProvider(async (input) => {
      requests.push(new URL(String(input)).hostname);
      return Response.json({ Status: 0, Answer: addresses.map((data) => ({ type: 1, data })) });
    });
    expect((await manageEdgePreview(event({}), "provision")).status).toBe(503);
    expect(requests).toEqual(["cloudflare-dns.com"]);
  },
);

test("a tunnel outside the single-label managed zone is rejected", async () => {
  await registered("private", { tunnelUrl: "wss://a.brave-atlas.edge.pontia.dev/tunnel" });
  unexpectedProvider();
  expect((await call(event({ scope: "preview", operation: "publish", value }))).status).toBe(409);
  expect((await manageEdgePreview(event({}), "provision")).status).toBe(409);
});

test.each([
  ["public", hostname, "brave-atlas", "8443"],
  ["private", hostname, "brave-atlas", "8443"],
  ["public", "cn-north-2.pontia.cn", "heady-cross", "18443"],
] as const)(
  "%s edge on %s provisions wildcard DNS and confirms TLS",
  async (scope, host, label, port) => {
    const custom = host !== hostname;
    await registered(scope, {
      tunnelUrl: `wss://${host}:${port}/tunnel`,
      previewLabel: label,
    });
    const base = `${label}.pontia.run`;
    const records = new Map<
      string,
      { id: string; type: string; name: string; content: string; proxied?: boolean }
    >();
    if (scope === "public") {
      records.set("A", {
        id: "A",
        type: "A",
        name: `*.${base}`,
        content: "1.1.1.1",
        proxied: true,
      });
    }
    let healthy = false;
    mockProvider(async (input, init) => {
      const url = new URL(String(input));
      if (url.hostname === `probe.${base}`) {
        expect(url.port).toBe(port);
        expect(url.pathname).toBe("/__pontia_preview_health");
        expect(init?.redirect).toBe("manual");
        return new Response(healthy ? "ok" : "bad");
      }
      if (url.hostname === "cloudflare-dns.com") {
        expect(custom).toBe(true);
        expect(url.searchParams.get("name")).toBe(host);
        expect(url.searchParams.get("type")).toBe("A");
        return Response.json({ Status: 0, Answer: [{ type: 1, data: "8.8.8.8" }] });
      }
      if (url.pathname.includes("/zones/zone/")) {
        expect(custom).toBe(false);
        expect(url.searchParams.get("name")).toBe(hostname);
        return Response.json({
          success: true,
          result: [{ id: "control", name: hostname, type: "A", content: "8.8.8.8" }],
        });
      }
      expect(url.pathname).toContain("/zones/preview-zone/");
      if (init?.method === "POST" || init?.method === "PUT") {
        const body = JSON.parse(String(init.body));
        records.set(body.type, { ...body, id: body.type });
      } else if (init?.method === "DELETE") {
        records.delete(url.pathname.split("/").at(-1)!);
      }
      const matched = [...records.values()].filter(
        (r) => r.name === url.searchParams.get("name") && r.type === url.searchParams.get("type"),
      );
      return Response.json({ success: true, result: matched });
    });
    for (let i = 0; i < 2; i++) {
      const response = await manageEdgePreview(event({}), "provision");
      expect(response.status).toBe(200);
      expect(await response.json()).toMatchObject({
        preview_base_hostname: base,
        manage_certificate: true,
      });
    }
    expect(records.get("A")).toMatchObject({
      name: `*.${base}`,
      content: "8.8.8.8",
      proxied: false,
    });
    expect((await call(event({ scope: "preview", operation: "publish", value }))).status).toBe(200);
    expect(records.get("TXT")?.name).toBe(`_acme-challenge.${base}`);
    expect((await manageEdgePreview(event({}), "confirm")).status).toBe(422);
    expect((await database.db.select().from(edges).get())?.previewEnabled).toBe(0);
    expect((await call(event({ scope: "preview", operation: "cleanup", value }))).status).toBe(200);
    expect(records.has("TXT")).toBe(false);
    healthy = true;
    const confirmation = event({});
    confirmation.request = new Request(confirmation.url, {
      method: "POST",
      headers: { Authorization: `Bearer ${credential}` },
      body: "",
    });
    expect((await manageEdgePreview(confirmation, "confirm")).status).toBe(200);
    expect((await database.db.select().from(edges).get())?.previewEnabled).toBe(1);
    await new CloudflareDnsProvider("secret", "preview-zone", "pontia.run").cleanupHostname(base);
    expect(records.size).toBe(0);
  },
);

test.each([
  "localhost",
  "127.0.0.1",
  "preview.internal",
  "pontia.dev",
  "app.pontia.dev",
  "pontia.run",
  "other.pontia.run",
  ["a".repeat(63), "b".repeat(63), "c".repeat(63), "d".repeat(23)].join("."),
])("rejects custom preview base %s", async (base) => {
  await registered();
  expect(
    (
      await manageEdgePreview(
        event({ preview_base_hostname: base }, credential, true, [], null),
        "confirm",
      )
    ).status,
  ).toBe(400);
});

test("a custom preview requires public wildcard DNS and a signed probe on the tunnel port", async () => {
  await registered();
  const base = "preview.example.com";
  const keys = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const signingKey = base64url.encode(
    new Uint8Array(await crypto.subtle.exportKey("pkcs8", keys.privateKey)),
  );
  const confirm = () => {
    const request = event({ preview_base_hostname: base }, credential, true, [], null);
    request.platform!.env.E2E_CAPABILITY_SIGNING_KEY = signingKey;
    return manageEdgePreview(request, "confirm");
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
    expect(url.href).toBe("https://probe.preview.example.com:8443/__pontia/verify-ownership");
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
    (await manageEdgePreview(event({ preview_base_hostname: "preview.example.com" }), "confirm"))
      .status,
  ).toBe(409);
});

test("clearing releases only a custom preview on a domain edge", async () => {
  await registered();
  const clear = () => manageEdgePreview(event({ preview_base_hostname: null }), "confirm");
  await database.db.update(edges).set({ previewEnabled: 1 });
  expect((await clear()).status).toBe(200);
  expect(await database.db.select().from(edges).get()).toMatchObject({
    previewEnabled: 1,
    previewLabel: "brave-atlas",
  });
  await database.db.update(edges).set({ previewBaseHostname: "preview.example.com" });
  expect((await clear()).status).toBe(200);
  expect(await database.db.select().from(edges).get()).toMatchObject({
    previewEnabled: 0,
    previewBaseHostname: null,
  });
  await database.db.update(edges).set({ tunnelUrl: "wss://8.8.8.8/tunnel", previewEnabled: 1 });
  for (const base of [null, "preview.example.com"]) {
    expect(
      (await manageEdgePreview(event({ preview_base_hostname: base }), "confirm")).status,
    ).toBe(409);
  }
  expect(await database.db.select().from(edges).get()).toMatchObject({ previewEnabled: 1 });
});

test("official edge IDs share the gateway without wildcard DNS or individual certificates", async () => {
  await registered();
  const request = (body: unknown) => {
    const req = event(body, credential, true, [], null);
    req.platform!.env.OFFICIAL_PREVIEW_EDGE_IDS = edgeId;
    return req;
  };
  const provider = mockProvider(async () => new Response("ok"));
  for (const op of ["provision", "confirm"] as const) {
    const result = await manageEdgePreview(request({}), op);
    expect(await result.json()).toMatchObject({
      preview_base_hostname: "pontia.run",
      manage_certificate: false,
    });
  }
  expect(provider).toHaveBeenCalledTimes(1);
  expect(provider.mock.calls[0][0]).toBe("https://probe.pontia.run/__pontia_preview_health");
  const edge = await database.db.select().from(edges).get();
  expect(edge?.previewBaseHostname).toBeNull();
  expect(edge?.previewEnabled).toBe(1);
});
