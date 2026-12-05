import { mockProvider } from "./provider";
import { afterEach, expect, test } from "bun:test";
import { isRedirect, type RequestEvent } from "@sveltejs/kit";
import {
  callback,
  createIndependentAccount,
  currentLogin,
  endLogin,
  pendingAccountSummary,
  startBinding,
  startLogin,
  startPendingBinding,
} from "../src/lib/server/auth/http";
import { activeLogin, login, logout } from "../src/lib/server/auth/identity";
import { issueLogin } from "../src/lib/server/auth/jwt";
import { verifyLogin } from "@pontia/cloud-auth";
import { accounts, authSessions, users } from "@pontia/cloud-db/schema";
import { testDatabase } from "./database";

const database = testDatabase();
const sessionRequest = {
  ip: "203.0.113.10",
  userAgent: "Test Browser/1.0",
  country: "CN",
};
const config = {
  AUTH_ORIGIN: "https://example.com",
  GOOGLE_CLIENT_ID: "google",
  GOOGLE_CLIENT_SECRET: "google-secret",
  GITHUB_CLIENT_ID: "github",
  GITHUB_CLIENT_SECRET: "github-secret",
  JWT_SECRET: "test-login-signing-key-at-least-32-bytes",
  OAUTH_COOKIE_SECRET: "test-oauth-signing-key-at-least-32-bytes",
};
let fetchSpy: ReturnType<typeof mockProvider> | undefined;
afterEach(() => fetchSpy?.mockRestore());

function browser() {
  const cookies = new Map<string, string>();
  const options = new Map<string, Record<string, unknown>>();
  return {
    cookies,
    options,
    event(path: string, method = "POST", requestOrigin = config.AUTH_ORIGIN) {
      const url = new URL(path, config.AUTH_ORIGIN);
      return {
        url,
        params: { provider: url.pathname.split("/")[3] },
        request: new Request(url, {
          method,
          headers: { origin: requestOrigin, "user-agent": sessionRequest.userAgent },
        }),
        getClientAddress: () => sessionRequest.ip,
        platform: {
          env: { ...config, DB: database.binding },
          cf: { country: sessionRequest.country },
        },
        cookies: {
          get: (name: string) => cookies.get(name),
          set: (name: string, value: string, attributes: Record<string, unknown>) => {
            cookies.set(name, value);
            options.set(name, attributes);
          },
          delete: (name: string) => cookies.delete(name),
        },
      } as unknown as RequestEvent;
    },
  };
}

async function location(action: Promise<unknown>) {
  try {
    await action;
  } catch (cause) {
    if (isRedirect(cause)) return cause.location;
    throw cause;
  }
  throw new Error("Expected a redirect");
}

function providerResponses() {
  fetchSpy = mockProvider(async (url) => {
    if (String(url).includes("token"))
      return Response.json({ access_token: "transient-provider-token" });
    if (String(url).endsWith("/emails")) return Response.json([]);
    return Response.json(
      String(url).includes("google")
        ? { sub: "google-subject", name: "First" }
        : { id: 123, login: "github-user" },
    );
  });
}

function verifiedConflictResponses(googleSubject: string) {
  fetchSpy = mockProvider(async (url) => {
    if (String(url).includes("token"))
      return Response.json({ access_token: "transient-provider-token" });
    if (String(url).endsWith("/emails"))
      return Response.json([{ email: "same@example.com", primary: true, verified: true }]);
    return Response.json(
      String(url).includes("google") ? { sub: googleSubject } : { id: 123, login: "github-user" },
    );
  });
}

async function beginVerifiedConflict(client: ReturnType<typeof browser>, returnTo?: string) {
  const path = returnTo
    ? `/api/auth/github/login?return_to=${encodeURIComponent(returnTo)}`
    : "/api/auth/github/login";
  const authUrl = new URL(await location(startLogin(client.event(path))));
  expect(
    await location(
      callback(
        client.event(
          `/api/auth/github/callback?code=code&state=${authUrl.searchParams.get("state")}`,
          "GET",
        ),
      ),
    ),
  ).toBe("/auth/account-conflict");
}

async function signedIn(client: ReturnType<typeof browser>) {
  const authUrl = new URL(await location(startLogin(client.event("/api/auth/google/login"))));
  expect(client.options.get("__Host-_oauth")).toEqual({
    path: "/",
    httpOnly: true,
    secure: true,
    sameSite: "lax",
    maxAge: 600,
  });
  const path = `/api/auth/google/callback?code=code&state=${authUrl.searchParams.get("state")}`;
  expect(await location(callback(client.event(path, "GET")))).toBe("/settings/account");
  return await verifyLogin(client.cookies.get("__Host-_at")!, config.JWT_SECRET);
}

test("HTTP login, linking and logout persist identity and set and clear protected cookies", async () => {
  providerResponses();
  const client = browser();
  const claims = await signedIn(client);
  expect(client.options.get("__Host-_at")).toMatchObject({
    httpOnly: true,
    secure: true,
    sameSite: "lax",
    path: "/",
  });
  expect(
    (client.options.get("__Host-_at")!.expires as Date).getTime() - Date.now(),
  ).toBeLessThanOrEqual(15 * 60_000);
  expect(client.cookies.get("__Host-_rt")).toMatch(/^ptb_[A-Za-z0-9_-]{43}$/);
  expect(client.options.get("__Host-_rt")).toMatchObject({
    httpOnly: true,
    secure: true,
    sameSite: "lax",
    path: "/",
  });
  expect(
    (client.options.get("__Host-_rt")!.expires as Date).getTime() - Date.now(),
  ).toBeGreaterThan(29 * 86_400_000);
  const storedSession = (await database.db.select().from(authSessions)).find(
    (session) => session.id === claims.sub,
  );
  expect(storedSession).toMatchObject(sessionRequest);
  expect(storedSession?.tokenHash).toMatch(/^[A-Za-z0-9_-]{43}$/);
  expect(storedSession?.tokenHash).not.toBe(client.cookies.get("__Host-_rt"));
  expect(claims).not.toHaveProperty("ip");
  expect(claims).not.toHaveProperty("userAgent");
  expect(claims).not.toHaveProperty("country");
  expect(client.cookies.has("__Host-_oauth")).toBe(false);
  const bindingUrl = new URL(await location(startBinding(client.event("/api/auth/github/bind"))));
  expect(
    await location(
      callback(
        client.event(
          `/api/auth/github/callback?code=code&state=${bindingUrl.searchParams.get("state")}`,
          "GET",
        ),
      ),
    ),
  ).toBe("/settings/account");
  expect(await database.db.select().from(accounts)).toHaveLength(2);
  expect(await database.db.select().from(users)).toHaveLength(1);
  const oldToken = client.cookies.get("__Host-_at")!;
  await location(startBinding(client.event("/api/auth/github/bind")));
  expect(await location(endLogin(client.event("/api/auth/logout")))).toBe("/login");
  expect(client.cookies.size).toBe(0);
  expect(await activeLogin(database.db, claims.sub)).toBeUndefined();
  expect(await verifyLogin(oldToken, config.JWT_SECRET)).toMatchObject({
    sub: claims.sub,
  });
  await expect(
    issueLogin(
      database.db,
      claims.sub,
      config.JWT_SECRET,
      new Date((claims.exp + 1) * 1000),
      claims.user_id,
    ),
  ).rejects.toThrow();
});

test("device login returns to the confirmation page after provider authentication", async () => {
  providerResponses();
  const client = browser();
  const returnTo = "/device?user_code=BCDF-GHJK";
  const authUrl = new URL(
    await location(
      startLogin(client.event(`/api/auth/google/login?return_to=${encodeURIComponent(returnTo)}`)),
    ),
  );
  expect(
    await location(
      callback(
        client.event(
          `/api/auth/google/callback?code=code&state=${authUrl.searchParams.get("state")}`,
          "GET",
        ),
      ),
    ),
  ).toBe(returnTo);
});

test("Dashboard login returns to the exact public Dashboard URL", async () => {
  providerResponses();
  const client = browser();
  const returnTo = "https://app.pontia.dev/office-mac/workspaces?view=recent#active";
  const authUrl = new URL(
    await location(
      startLogin(client.event(`/api/auth/google/login?return_to=${encodeURIComponent(returnTo)}`)),
    ),
  );
  expect(
    await location(
      callback(
        client.event(
          `/api/auth/google/callback?code=code&state=${authUrl.searchParams.get("state")}`,
          "GET",
        ),
      ),
    ),
  ).toBe(returnTo);
});

test("login rejects return destinations outside the device flow and public Dashboard", async () => {
  const client = browser();
  for (const returnTo of [
    "https://attacker.example/path",
    "https://user@app.pontia.dev/path",
    "/account",
  ]) {
    await expect(
      startLogin(client.event(`/api/auth/google/login?return_to=${encodeURIComponent(returnTo)}`)),
    ).rejects.toMatchObject({ status: 400 });
  }
});

test("verified email conflict verifies the existing subject, links, logs in, and preserves the device return", async () => {
  const originalId = await login(database.db, {
    provider: "google",
    providerSubject: "google-subject",
    email: "same@example.com",
    emailVerified: true,
    displayName: "Original",
    avatarUrl: null,
  });
  const original = (await activeLogin(database.db, originalId))!;
  verifiedConflictResponses("google-subject");
  const client = browser();
  const returnTo = "/device?user_code=BCDF-GHJK";
  await beginVerifiedConflict(client, returnTo);
  expect(client.options.get("__Host-_pending_account")).toEqual({
    path: "/",
    httpOnly: true,
    secure: true,
    sameSite: "lax",
    maxAge: 300,
  });
  expect(await pendingAccountSummary(client.event("/auth/account-conflict", "GET"))).toEqual({
    email: "same@example.com",
    provider: "google",
  });
  expect(await database.db.select().from(users)).toHaveLength(1);
  expect(await database.db.select().from(accounts)).toHaveLength(1);
  const pendingToken = client.cookies.get("__Host-_pending_account")!;
  const verifyUrl = new URL(
    await location(startPendingBinding(client.event("/api/auth/pending/bind"))),
  );
  expect(
    await location(
      callback(
        client.event(
          `/api/auth/google/callback?code=code&state=${verifyUrl.searchParams.get("state")}`,
          "GET",
        ),
      ),
    ),
  ).toBe(returnTo);
  const claims = await verifyLogin(client.cookies.get("__Host-_at")!, config.JWT_SECRET);
  expect(claims.user_id).toBe(original.userId);
  expect(client.cookies.has("__Host-_pending_account")).toBe(false);
  expect(await database.db.select().from(users)).toHaveLength(1);
  expect(await database.db.select().from(accounts)).toHaveLength(2);

  client.cookies.set("__Host-_pending_account", pendingToken);
  expect(await location(createIndependentAccount(client.event("/api/auth/pending/create")))).toBe(
    "/login?error=account_conflict",
  );
  expect(client.cookies.has("__Host-_pending_account")).toBe(false);
  expect(await database.db.select().from(users)).toHaveLength(1);
});

test("verified email conflict can create an independent user", async () => {
  await login(database.db, {
    provider: "google",
    providerSubject: "google-subject",
    email: "same@example.com",
    emailVerified: true,
    displayName: "Original",
    avatarUrl: null,
  });
  verifiedConflictResponses("google-subject");
  const client = browser();
  await beginVerifiedConflict(client);
  expect(await location(createIndependentAccount(client.event("/api/auth/pending/create")))).toBe(
    "/settings/account",
  );
  expect(await database.db.select().from(users)).toHaveLength(2);
  expect(await database.db.select().from(accounts)).toHaveLength(2);
  expect(client.cookies.has("__Host-_at")).toBe(true);
});

test("pending binding rejects a different existing provider subject and clears pending state", async () => {
  await login(database.db, {
    provider: "google",
    providerSubject: "expected-google-subject",
    email: "same@example.com",
    emailVerified: true,
    displayName: null,
    avatarUrl: null,
  });
  verifiedConflictResponses("different-google-subject");
  const client = browser();
  await beginVerifiedConflict(client);
  const verifyUrl = new URL(
    await location(startPendingBinding(client.event("/api/auth/pending/bind"))),
  );
  expect(
    await location(
      callback(
        client.event(
          `/api/auth/google/callback?code=code&state=${verifyUrl.searchParams.get("state")}`,
          "GET",
        ),
      ),
    ),
  ).toBe("/login?error=invalid_credentials");
  expect(client.cookies.has("__Host-_pending_account")).toBe(false);
  expect(await database.db.select().from(accounts)).toHaveLength(1);
});

test("HTTP endpoints reject cross-origin actions and tampered callback state before provider access", async () => {
  const client = browser();
  for (const [path, handler] of [
    ["/api/auth/google/login", startLogin],
    ["/api/auth/github/bind", startBinding],
    ["/api/auth/pending/bind", startPendingBinding],
    ["/api/auth/pending/create", createIndependentAccount],
    ["/api/auth/logout", endLogin],
  ] as const) {
    await expect(
      handler(client.event(path, "POST", "https://attacker.example")),
    ).rejects.toMatchObject({ status: 403 });
  }
  await location(startLogin(client.event("/api/auth/google/login")));
  fetchSpy = mockProvider(async () => {
    throw new Error("Unexpected provider request");
  });
  expect(
    await location(
      callback(client.event("/api/auth/google/callback?code=code&state=wrong", "GET")),
    ),
  ).toBe("/login?error=invalid_oauth");
  expect(fetchSpy).not.toHaveBeenCalled();
  expect(client.cookies.has("__Host-_oauth")).toBe(false);
});

test("binding callback rejects logout in another request and a browser switched to another user", async () => {
  providerResponses();
  for (const switchUser of [false, true]) {
    const client = browser();
    const claims = await signedIn(client);
    const bindingUrl = new URL(await location(startBinding(client.event("/api/auth/github/bind"))));
    if (switchUser) {
      const id = await login(database.db, {
        provider: "google",
        providerSubject: "other-user",
        email: null,
        emailVerified: false,
        displayName: null,
        avatarUrl: null,
      });
      client.cookies.set(
        "__Host-_at",
        (await issueLogin(database.db, id, config.JWT_SECRET)).token,
      );
    } else await logout(database.db, claims.sub, claims.user_id);
    expect(
      await location(
        callback(
          client.event(
            `/api/auth/github/callback?code=code&state=${bindingUrl.searchParams.get("state")}`,
            "GET",
          ),
        ),
      ),
    ).toBe("/settings/account?error=invalid_credentials");
  }
  expect(
    (await database.db.select().from(accounts)).some((account) => account.provider === "github"),
  ).toBe(false);
});

test("an expired access JWT is refreshed during the OAuth round trip", async () => {
  providerResponses();
  const client = browser();
  const claims = await signedIn(client);
  const bindingUrl = new URL(await location(startBinding(client.event("/api/auth/github/bind"))));
  await database.db
    .update(authSessions)
    .set({ expiresAt: new Date(Date.now() + 86_400_000).toISOString() });
  const past = new Date(Date.now() - 2 * 3_600_000);
  const expired = (await issueLogin(database.db, claims.sub, config.JWT_SECRET, past)).token;
  client.cookies.set("__Host-_at", expired);
  expect(
    await location(
      callback(
        client.event(
          `/api/auth/github/callback?code=code&state=${bindingUrl.searchParams.get("state")}`,
          "GET",
        ),
      ),
    ),
  ).toBe("/settings/account");
  expect(client.cookies.get("__Host-_at")).not.toBe(expired);
  expect(
    (client.options.get("__Host-_rt")!.expires as Date).getTime() - Date.now(),
  ).toBeGreaterThan(29 * 86_400_000);
  expect(
    Date.parse((await activeLogin(database.db, claims.sub, claims.user_id))!.expiresAt!) -
      Date.now(),
  ).toBeGreaterThan(29 * 86_400_000);
  expect(await database.db.select().from(accounts)).toHaveLength(2);
});

test("expired JWT can still log out and remove its D1 login record", async () => {
  const client = browser();
  const past = new Date(Date.now() - 2 * 3_600_000);
  const id = await login(
    database.db,
    {
      provider: "github",
      providerSubject: "99",
      email: null,
      emailVerified: false,
      displayName: null,
      avatarUrl: null,
    },
    past,
  );
  client.cookies.set(
    "__Host-_at",
    (await issueLogin(database.db, id, config.JWT_SECRET, past)).token,
  );
  expect(await location(endLogin(client.event("/api/auth/logout")))).toBe("/login");
  expect(await activeLogin(database.db, id)).toBeUndefined();
  expect(client.cookies.has("__Host-_at")).toBe(false);
});

test.each([
  ["en", ""],
  ["zh-Hans", "/zh"],
  ["ja", "/ja"],
  ["pt-BR", "/pt-br"],
] as const)("login, linking, failures and logout retain %s", async (locale, prefix) => {
  providerResponses();
  const client = browser();
  const account = `${prefix}/settings/account`;
  const authUrl = new URL(
    await location(
      startLogin(
        client.event(
          `/api/auth/google/login?locale=${locale}&return_to=${encodeURIComponent(account)}`,
        ),
      ),
    ),
  );
  expect(authUrl.searchParams.get("redirect_uri")).toBe(
    `${config.AUTH_ORIGIN}/api/auth/google/callback`,
  );
  expect(
    await location(
      callback(
        client.event(
          `/api/auth/google/callback?code=code&state=${authUrl.searchParams.get("state")}`,
          "GET",
        ),
      ),
    ),
  ).toBe(account);
  const bindUrl = new URL(
    await location(startBinding(client.event(`/api/auth/github/bind?locale=${locale}`))),
  );
  expect(
    await location(
      callback(
        client.event(
          `/api/auth/github/callback?code=code&state=${bindUrl.searchParams.get("state")}`,
          "GET",
        ),
      ),
    ),
  ).toBe(account);
  expect(await location(endLogin(client.event(`/api/auth/logout?locale=${locale}`)))).toBe(
    `${prefix}/login`,
  );
  const cancelled = new URL(
    await location(startLogin(client.event(`/api/auth/google/login?locale=${locale}`))),
  );
  expect(
    await location(
      callback(
        client.event(
          `/api/auth/google/callback?error=access_denied&state=${cancelled.searchParams.get("state")}`,
          "GET",
        ),
      ),
    ),
  ).toBe(`${prefix}/login?error=invalid_oauth`);
  expect(await location(startBinding(client.event(`/api/auth/github/bind?locale=${locale}`)))).toBe(
    `${prefix}/login?error=invalid_credentials`,
  );
  expect(
    await location(startPendingBinding(client.event(`/api/auth/pending/bind?locale=${locale}`))),
  ).toBe(`${prefix}/login?error=invalid_oauth`);
  expect(
    await location(
      createIndependentAccount(client.event(`/api/auth/pending/create?locale=${locale}`)),
    ),
  ).toBe(`${prefix}/login?error=invalid_oauth`);
});

test.each(["bind", "create"])(
  "localized account conflict preserves device destination on %s",
  async (choice) => {
    await login(database.db, {
      provider: "google",
      providerSubject: "google-subject",
      email: "same@example.com",
      emailVerified: true,
      displayName: "Original",
      avatarUrl: null,
    });
    verifiedConflictResponses("google-subject");
    const client = browser();
    const returnTo = "/ja/device?user_code=BCDF-GHJK";
    const authUrl = new URL(
      await location(
        startLogin(
          client.event(
            `/api/auth/github/login?locale=ja&return_to=${encodeURIComponent(returnTo)}`,
          ),
        ),
      ),
    );
    expect(
      await location(
        callback(
          client.event(
            `/api/auth/github/callback?code=code&state=${authUrl.searchParams.get("state")}`,
            "GET",
          ),
        ),
      ),
    ).toBe("/ja/auth/account-conflict");
    let destination;
    if (choice === "create") {
      destination = await location(
        createIndependentAccount(client.event("/api/auth/pending/create?locale=ja")),
      );
    } else {
      const binding = new URL(
        await location(startPendingBinding(client.event("/api/auth/pending/bind?locale=ja"))),
      );
      destination = await location(
        callback(
          client.event(
            `/api/auth/google/callback?code=code&state=${binding.searchParams.get("state")}`,
            "GET",
          ),
        ),
      );
    }
    expect(destination).toBe(returnTo);
    expect(client.cookies.has("__Host-_at")).toBe(true);
  },
);

test("a localized login preserves an external Dashboard destination exactly", async () => {
  providerResponses();
  const client = browser();
  const returnTo = "https://app.pontia.dev/office-mac/workspaces?view=recent#active";
  const authUrl = new URL(
    await location(
      startLogin(
        client.event(
          `/api/auth/google/login?locale=pt-BR&return_to=${encodeURIComponent(returnTo)}`,
        ),
      ),
    ),
  );
  expect(
    await location(
      callback(
        client.event(
          `/api/auth/google/callback?code=code&state=${authUrl.searchParams.get("state")}`,
          "GET",
        ),
      ),
    ),
  ).toBe(returnTo);
});

test("login rejects unknown languages and invalid localized destinations", async () => {
  const client = browser();
  await expect(startLogin(client.event("/api/auth/google/login?locale=fr"))).rejects.toMatchObject({
    status: 400,
  });
  for (const returnTo of [
    "/fr/device",
    "/zh/settings/edges",
    "https://attacker.example/zh/device",
    "//attacker.example/zh/settings/account",
  ]) {
    await expect(
      startLogin(
        client.event(
          `/api/auth/google/login?locale=zh-Hans&return_to=${encodeURIComponent(returnTo)}`,
        ),
      ),
    ).rejects.toMatchObject({ status: 400 });
  }
});

test("legacy login cookies cannot authenticate or refresh a browser session", async () => {
  providerResponses();
  const client = browser();
  await signedIn(client);
  for (const name of ["_at", "_rt"]) {
    client.cookies.set(name, client.cookies.get("__Host-" + name)!);
    client.cookies.delete("__Host-" + name);
  }
  expect(await currentLogin(client.event("/settings/account"))).toBeNull();
});
