import { afterEach, expect, mock, spyOn, test } from "bun:test";
import { base64url, generateKeyPair } from "jose";
import type { RequestEvent } from "@sveltejs/kit";
import { eq } from "drizzle-orm";
import { issueLogin } from "../src/lib/server/auth/jwt";
import { authSessions, edges, edgeTickets, users } from "@pontia/cloud-db/schema";
import { actions as edgeActions, load } from "../src/routes/settings/edges/+page.server";
import { GET as getEdgeHealth } from "../src/routes/settings/edges/health/+server";
import {
  actions as deploymentActions,
  load as loadDeployment,
} from "../src/routes/settings/edges/deploy/+page.server";
import { testDatabase } from "./database";

const issueDeployment = deploymentActions.default as (event: RequestEvent) => Promise<unknown>;
const renameEdge = edgeActions.rename as (event: RequestEvent) => Promise<unknown>;
const database = testDatabase();
const loadEdges = load as unknown as (
  event: RequestEvent,
) => Promise<{ ownedEdges: unknown[]; publicEdges: unknown[] }>;
const ownerId = "0199791c-6600-7000-8000-000000000011";
const loadEdgeHealth = getEdgeHealth as unknown as (event: RequestEvent) => Promise<Response>;
const { privateKey: edgeHealthPrivateKey } = await generateKeyPair("EdDSA", {
  extractable: true,
});
const edgeHealthSigningKey = base64url.encode(
  new Uint8Array(await crypto.subtle.exportKey("pkcs8", edgeHealthPrivateKey)),
);

afterEach(() => mock.restore());

const healthLimits: string[] = [];
let healthAllowed = true;

async function authenticatedEvent(userId: string): Promise<RequestEvent> {
  const secret = "test-signing-secret-with-at-least-32-bytes";
  const loginId = "0199791c-6600-7000-8000-000000000010";
  await database.db.insert(users).values({ id: userId });
  await database.db.insert(authSessions).values({
    id: loginId,
    userId,
    expiresAt: "2099-01-01T00:00:00.000Z",
  });
  const login = await issueLogin(database.db, loginId, secret);
  return {
    cookies: { get: (name: string) => (name === "__Host-_at" ? login.token : undefined) },
    platform: {
      env: {
        AUTH_ORIGIN: "https://pontia.example",
        DB: database.binding,
        JWT_SECRET: secret,
        E2E_CAPABILITY_SIGNING_KEY: edgeHealthSigningKey,
        EDGE_HEALTH_RATE_LIMIT: {
          async limit({ key }: { key: string }) {
            healthLimits.push(key);
            return { success: healthAllowed };
          },
        },
      },
    },
    url: new URL("https://pontia.example/settings/edges"),
  } as unknown as RequestEvent;
}

function deploymentRequest(event: RequestEvent, hostname: string, port?: string) {
  event.request = new Request("https://pontia.example/settings/edges/deploy", {
    method: "POST",
    body: new URLSearchParams(port === undefined ? { hostname } : { hostname, port }),
  });
  return event;
}

test("the edge list requires sign-in", async () => {
  await expect(
    loadEdges({
      cookies: { get: () => undefined },
    } as unknown as RequestEvent),
  ).rejects.toMatchObject({ status: 303, location: "/login" });
});

test("the deployment page requires sign-in", async () => {
  const deploymentPage = loadDeployment as unknown as (event: RequestEvent) => Promise<unknown>;
  await expect(
    deploymentPage({ cookies: { get: () => undefined } } as unknown as RequestEvent),
  ).rejects.toMatchObject({ status: 303, location: "/login" });
});

test("a user without edges receives empty owned and public lists", async () => {
  const event = await authenticatedEvent(ownerId);
  const result = await loadEdges(event);
  expect(result.ownedEdges).toEqual([]);
  expect(result.publicEdges).toEqual([]);
});

test("the page includes owned public edges in both lists in stable order without credentials", async () => {
  const event = await authenticatedEvent(ownerId);
  await database.db.insert(users).values({ id: "user-other" });
  const createdAt = "2026-01-01T00:00:00.000Z";
  await database.db.insert(edges).values(
    [
      { id: "edge-z", userId: ownerId, name: "Tokyo" },
      { id: "edge-b", userId: ownerId, name: "Singapore" },
      { id: "edge-a", userId: ownerId, name: "Singapore" },
      { id: "edge-owned-public", userId: ownerId, name: "Shared", accessScope: "public" as const },
      { id: "edge-private", userId: "user-other", name: "Private" },
      { id: "edge-public", userId: "user-other", name: "Public", accessScope: "public" as const },
    ].map((edge) => ({
      ...edge,
      tunnelUrl: `wss://${edge.id}.example/tunnel`,
      serviceCredentialHash: "secret-hash",
      createdAt,
    })),
  );
  const result = await loadEdges(event);
  expect(result.ownedEdges).toEqual([
    {
      id: "edge-owned-public",
      name: "Shared",
      tunnelUrl: "wss://edge-owned-public.example/tunnel",
      previewBaseHostname: null,
      previewEnabled: 0,
      createdAt,
    },
    {
      id: "edge-a",
      name: "Singapore",
      tunnelUrl: "wss://edge-a.example/tunnel",
      previewBaseHostname: null,
      previewEnabled: 0,
      createdAt,
    },
    {
      id: "edge-b",
      name: "Singapore",
      tunnelUrl: "wss://edge-b.example/tunnel",
      previewBaseHostname: null,
      previewEnabled: 0,
      createdAt,
    },
    {
      id: "edge-z",
      name: "Tokyo",
      tunnelUrl: "wss://edge-z.example/tunnel",
      previewBaseHostname: null,
      previewEnabled: 0,
      createdAt,
    },
  ]);
  expect(result.publicEdges).toEqual([
    {
      id: "edge-public",
      name: "Public",
      tunnelUrl: "wss://edge-public.example/tunnel",
      createdAt,
    },
    {
      id: "edge-owned-public",
      name: "Shared",
      tunnelUrl: "wss://edge-owned-public.example/tunnel",
      createdAt,
    },
  ]);
});

test("the health endpoint checks only edges visible to the signed-in user", async () => {
  const event = await authenticatedEvent(ownerId);
  await database.db.insert(users).values({ id: "user-other" });
  await database.db.insert(edges).values([
    {
      id: "edge-owned",
      userId: ownerId,
      name: "Owned",
      tunnelUrl: "wss://owned-edge.edge.pontia.dev/tunnel",
      serviceCredentialHash: "secret-hash",
    },
    {
      id: "edge-public",
      userId: "user-other",
      name: "Public",
      tunnelUrl: "wss://public-edge.edge.pontia.dev/tunnel",
      serviceCredentialHash: "secret-hash",
      accessScope: "public",
    },
    {
      id: "edge-private",
      userId: "user-other",
      name: "Private",
      tunnelUrl: "wss://private-edge.edge.pontia.dev/tunnel",
      serviceCredentialHash: "secret-hash",
    },
    {
      id: "edge-custom",
      userId: ownerId,
      name: "relay.example.com",
      tunnelUrl: "wss://relay.example.com:8443/tunnel",
      serviceCredentialHash: "secret-hash",
    },
  ]);
  const requested: string[] = [];
  spyOn(globalThis, "fetch").mockImplementation((async (input) => {
    const url = String(input);
    requested.push(url);
    return url.includes("owned-edge") || url.includes("relay.example.com")
      ? new Response("ok", { headers: { "Pontia-Edge-Version": "1.2.3-rc.1+build" } })
      : new Response("unavailable", { status: 503 });
  }) as typeof fetch);

  healthLimits.length = 0;
  const response = await loadEdgeHealth(event);

  expect(response.status).toBe(200);
  expect((await response.json()) as unknown).toEqual({
    edges: {
      "edge-owned": { status: "healthy", version: "1.2.3-rc.1+build" },
      "edge-custom": { status: "healthy", version: "1.2.3-rc.1+build" },
      "edge-public": { status: "unreachable" },
    },
  });
  expect(requested.sort()).toEqual([
    "https://owned-edge.edge.pontia.dev/__pontia/version",
    "https://public-edge.edge.pontia.dev/__pontia/version",
    "https://relay.example.com:8443/__pontia/version",
  ]);
  expect(healthLimits).toEqual([ownerId]);
});

test("the health endpoint is rate limited per user before probing", async () => {
  const event = await authenticatedEvent(ownerId);
  spyOn(globalThis, "fetch").mockImplementation((async () => {
    throw new Error("rate-limited checks must not probe edges");
  }) as unknown as typeof fetch);
  healthAllowed = false;
  try {
    const response = await loadEdgeHealth(event);
    expect(response.status).toBe(429);
    expect((await response.json()) as unknown).toEqual({ error: "rate_limited" });
  } finally {
    healthAllowed = true;
  }
});

test("the health endpoint requires sign-in", async () => {
  const response = await loadEdgeHealth({
    cookies: { get: () => undefined },
  } as unknown as RequestEvent);

  expect(response.status).toBe(401);
});

test("an owner can rename an edge without changing its tunnel URL", async () => {
  const event = await authenticatedEvent(ownerId);
  const edgeId = "edge-owned";
  await database.db.insert(edges).values({
    id: edgeId,
    userId: ownerId,
    name: "brave-atlas",
    tunnelUrl: "wss://brave-atlas.edge.pontia.dev/tunnel",
    serviceCredentialHash: "secret-hash",
  });
  event.request = new Request(event.url, {
    method: "POST",
    body: new URLSearchParams({ edge_id: edgeId, name: "  Home server  " }),
  });

  expect(await renameEdge(event)).toEqual({ success: "edge_renamed" });
  const longName = `${"a".repeat(63)}.${"b".repeat(63)}.${"c".repeat(63)}.${"d".repeat(61)}`;
  event.request = new Request(event.url, {
    method: "POST",
    body: new URLSearchParams({ edge_id: edgeId, name: longName }),
  });
  expect(await renameEdge(event)).toEqual({ success: "edge_renamed" });
  event.request = new Request(event.url, {
    method: "POST",
    body: new URLSearchParams({ edge_id: edgeId, name: `${longName}x` }),
  });
  expect(await renameEdge(event)).toMatchObject({ status: 400 });
  event.request = new Request(event.url, {
    method: "POST",
    body: new URLSearchParams({ edge_id: edgeId, name: "  Home server  " }),
  });
  await renameEdge(event);
  expect(
    await database.db
      .select({ name: edges.name, tunnelUrl: edges.tunnelUrl })
      .from(edges)
      .where(eq(edges.id, edgeId))
      .get(),
  ).toEqual({
    name: "Home server",
    tunnelUrl: "wss://brave-atlas.edge.pontia.dev/tunnel",
  });
});

test("an unauthenticated browser cannot issue an edge deployment", async () => {
  const result = (await issueDeployment({
    cookies: { get: () => undefined },
  } as unknown as RequestEvent)) as { status: number; data: { error: string } };

  expect(result.status).toBe(401);
  expect(result.data).toEqual({ error: "Sign in to create an edge deployment." });
});

test("an issued access JWT remains usable until it expires", async () => {
  const userId = "0199791c-6600-7000-8000-000000000001";
  const loginId = "0199791c-6600-7000-8000-000000000002";
  const secret = "test-signing-secret-with-at-least-32-bytes";
  await database.db.insert(users).values({ id: userId });
  await database.db.insert(authSessions).values({
    id: loginId,
    userId,
    expiresAt: "2099-01-01T00:00:00.000Z",
  });
  const login = await issueLogin(database.db, loginId, secret);
  await database.db.delete(authSessions).where(eq(authSessions.id, loginId));

  const result = (await issueDeployment(
    deploymentRequest(
      {
        cookies: { get: (name: string) => (name === "__Host-_at" ? login.token : undefined) },
        platform: {
          env: {
            AUTH_ORIGIN: "https://pontia.example",
            DB: database.binding,
            JWT_SECRET: secret,
          },
        },
        url: new URL("https://pontia.example/settings/edges/deploy"),
      } as unknown as RequestEvent,
      "edge.example.com",
    ),
  )) as { deployment: { command: string } };

  expect(result.deployment.command).toContain("sudo pontia-edge init");
  expect(result.deployment.command).not.toContain("--agree-to-lets-encrypt-subscriber-agreement");
});

test("an authenticated user issues a deployment for a normalized hostname they enter", async () => {
  const event = await authenticatedEvent(ownerId);
  const result = (await issueDeployment(deploymentRequest(event, "  Edge.Example.COM  "))) as {
    deployment: { hostname: string; command: string };
  };

  expect(result.deployment.hostname).toBe("edge.example.com");
  expect(result.deployment.command).toContain("sudo pontia-edge init");
  expect(result.deployment.command).not.toContain("--port");
  expect(result.deployment.command).not.toContain("--agree-to-lets-encrypt-subscriber-agreement");
});

test("Pontia domains can be entered like any other domain", async () => {
  const event = await authenticatedEvent(ownerId);
  for (const hostname of ["sg.edge.pontia.dev", "relay.pontia.run"]) {
    const result = (await issueDeployment(deploymentRequest(event, hostname))) as {
      deployment: { hostname: string };
    };
    expect(result.deployment.hostname).toBe(hostname);
  }
});

test("custom port endpoints use the entered IPv4 or bracketed IPv6 address", async () => {
  const event = await authenticatedEvent(ownerId);
  for (const [hostname, endpoint] of [
    ["8.8.8.8", "8.8.8.8:8443"],
    ["2606:4700:4700::1111", "[2606:4700:4700::1111]:8443"],
  ]) {
    const result = await issueDeployment(deploymentRequest(event, hostname, "8443"));
    expect(result).toMatchObject({
      deployment: {
        hostname,
        port: 8443,
        endpoint,
        command: expect.stringMatching(/ \\\n  --port 8443$/),
      },
    });
  }
});

test("port 80 is accepted for self-hosted edge deployment", async () => {
  const event = await authenticatedEvent(ownerId);
  expect(await issueDeployment(deploymentRequest(event, "edge.example.com", "80"))).toMatchObject({
    deployment: {
      port: 80,
      endpoint: "edge.example.com:80",
      command: expect.stringContaining("--port 80"),
    },
  });
});

test("blank port uses 443 and invalid ports preserve both inputs", async () => {
  const event = await authenticatedEvent(ownerId);
  const hostname = "Edge.Example.COM";
  expect(await issueDeployment(deploymentRequest(event, hostname, ""))).toMatchObject({
    deployment: { port: 443, endpoint: "edge.example.com" },
  });
  for (const port of ["0", "25", "6000", "65536", "44.3", "abc", "0x20", "1e3", " 443"]) {
    expect(await issueDeployment(deploymentRequest(event, hostname, port))).toMatchObject({
      status: 400,
      data: { hostname, port, field: "port" },
    });
  }
});

test("invalid and already registered hostnames are rejected with the entered value", async () => {
  const event = await authenticatedEvent(ownerId);
  for (const hostname of [
    "",
    "localhost",
    "10.0.0.1",
    "2001:db8::1",
    "nas.local",
    "https://edge.example.com",
  ]) {
    expect(await issueDeployment(deploymentRequest(event, hostname))).toMatchObject({
      status: 400,
      data: { hostname: hostname.trim().toLowerCase() },
    });
  }
  await database.db.insert(edges).values({
    id: "edge-existing",
    userId: ownerId,
    name: "Existing",
    tunnelUrl: "wss://edge.example.com/tunnel",
    serviceCredentialHash: "secret-hash",
  });
  expect(await issueDeployment(deploymentRequest(event, "edge.example.com"))).toMatchObject({
    status: 409,
    data: { hostname: "edge.example.com" },
  });
});

test("domain certificate paths are shell-quoted and stay out of the deployment ticket", async () => {
  const event = await authenticatedEvent(ownerId);
  const hostname = "edge.example.com";
  event.request = new Request(event.url, {
    method: "POST",
    body: new URLSearchParams({
      hostname,
      port: "8443",
      tls_cert_path: "/etc/edge's cert.pem",
      tls_key_path: "/etc/key $(id).pem",
    }),
  });
  const result = (await issueDeployment(event)) as { deployment: { command: string } };
  expect(result.deployment.command).toContain(`--tls-cert-path '/etc/edge'"'"'s cert.pem'`);
  expect(result.deployment.command).toContain("--tls-key-path '/etc/key $(id).pem'");
  expect(
    await database.db.select({ payload: edgeTickets.payload }).from(edgeTickets).all(),
  ).toEqual([{ payload: JSON.stringify({ hostname }) }]);
});

test("incomplete or IP certificate options cannot issue a deployment", async () => {
  const event = await authenticatedEvent(ownerId);
  for (const [hostname, paths] of [
    ["edge.example.com", { tls_cert_path: "/cert" }],
    ["edge.example.com", { tls_key_path: "/key" }],
    ["8.8.8.8", { tls_cert_path: "/cert", tls_key_path: "/key" }],
    ["2606:4700:4700::1111", { tls_cert_path: "/cert", tls_key_path: "/key" }],
  ] as const) {
    event.request = new Request(event.url, {
      method: "POST",
      body: new URLSearchParams({ hostname, ...paths }),
    });
    expect(await issueDeployment(event)).toMatchObject({ status: 400, data: { field: "tls" } });
  }
  expect(await database.db.select().from(edgeTickets).all()).toEqual([]);
});

test("wildcard deployment quotes server paths, and validates before issuing the hostname-only ticket", async () => {
  const event = await authenticatedEvent(ownerId);
  const hostname = "edge.example.com";
  const fields = {
    hostname,
    preview_base_hostname: hostname.toUpperCase(),
    preview_tls_cert_path: "/etc/edge's cert.pem",
    preview_tls_key_path: "/etc/key $(id).pem",
  };
  const submit = (input: Record<string, string>) => {
    event.request = new Request(event.url, { method: "POST", body: new URLSearchParams(input) });
    return issueDeployment(event);
  };
  const result = (await submit(fields)) as { deployment: { command: string } };
  expect(result.deployment.command).toContain("--preview-base-hostname 'edge.example.com'");
  expect(result.deployment.command).toContain(`--preview-tls-cert-path '/etc/edge'"'"'s cert.pem'`);
  expect(result.deployment.command).toContain("--preview-tls-key-path '/etc/key $(id).pem'");
  for (const overrides of [
    { hostname: "8.8.8.8" },
    { hostname: "sub.edge.example.com" },
    { preview_base_hostname: "pontia.dev" },
    { preview_base_hostname: "pontia.run" },
    { preview_tls_cert_path: "" },
    { preview_tls_key_path: "/etc/key\0.pem" },
  ]) {
    expect(await submit({ ...fields, ...overrides })).toMatchObject({ status: 400 });
  }
  await database.db.insert(edges).values({
    id: "other-edge",
    userId: ownerId,
    name: "other",
    tunnelUrl: "wss://other.example.com/tunnel",
    previewBaseHostname: hostname,
    serviceCredentialHash: "other-hash",
  });
  expect(await submit(fields)).toMatchObject({ status: 409 });
  expect(
    await database.db.select({ payload: edgeTickets.payload }).from(edgeTickets).all(),
  ).toEqual([{ payload: JSON.stringify({ hostname }) }]);
});

test("wildcard deployment accepts a nested pontia.run subdomain", async () => {
  const event = await authenticatedEvent(ownerId);
  event.request = new Request(event.url, {
    method: "POST",
    body: new URLSearchParams({
      hostname: "edge.example.com",
      preview_base_hostname: "nested.sg.pontia.run",
      preview_tls_cert_path: "/etc/cert.pem",
      preview_tls_key_path: "/etc/key.pem",
    }),
  });
  expect(await issueDeployment(event)).toMatchObject({
    deployment: {
      command: expect.stringContaining("--preview-base-hostname 'nested.sg.pontia.run'"),
    },
  });
});
