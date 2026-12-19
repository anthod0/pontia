import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";

const mocks = vi.hoisted(() => ({
  confirm: vi.fn(),
  restore: vi.fn(),
  start: vi.fn(),
  sessionFree: vi.fn(),
  handshakeFree: vi.fn(),
  identityFree: vi.fn(),
  content: vi.fn((bytes: Uint8Array) => bytes),
}));

vi.mock("../../src/e2e-wasm/pontia_e2e", () => ({
  default: vi.fn(async () => undefined),
  Session: { restore: (...args: unknown[]) => mocks.restore(...args) },
  Identity: class {
    public_key() {
      return new Uint8Array(32).fill(9);
    }
    start(...args: unknown[]) {
      return mocks.start(...args);
    }
    free() {
      mocks.identityFree();
    }
  },
}));

import {
  createRemoteConnection,
  deviceListCache,
  retainSavedConnections,
} from "../../src/modes/public/remote-access";
let remote: ReturnType<typeof createRemoteConnection>;

const handle = "office-mac";
const deviceId = "01234567-89ab-cdef-0123-456789abcdef";
const edge = "https://brave-atlas.edge.pontia.dev";
const encoded = (length: number) =>
  btoa(String.fromCharCode(...new Uint8Array(length).fill(9))).replace(/=+$/, "");
const cloudResponse = (token = "admission-token") =>
  new Response(
    JSON.stringify({
      user_id: deviceId,
      device_handle: handle,
      device_id: deviceId,
      edge_api_origin: edge,
      device_public_key: encoded(32),
      device_key_version: 1,
      capability: encoded(169),
      admission_token: token,
      refresh_at: Date.now() + 2 * 3600_000,
    }),
    { headers: { "Content-Type": "application/json" } },
  );

async function renewalResponse(token = "replacement") {
  const { user_id, device_id, device_handle, edge_api_origin, refresh_at, admission_token } =
    await cloudResponse(token).json();
  return Response.json({
    user_id,
    device_id,
    device_handle,
    edge_api_origin,
    refresh_at,
    admission_token,
  });
}

const admissionRejection = () =>
  Response.json({ error: "invalid_admission_token" }, { status: 401 });

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  mocks.restore.mockImplementation(() => mocks.confirm());
  remote = createRemoteConnection({ handle, deviceId, edgeId: deviceId }, deviceId);
  mocks.start.mockReturnValue({
    bytes: () => new Uint8Array([1]),
    confirm: mocks.confirm,
    free: mocks.handshakeFree,
  });
  mocks.confirm.mockImplementation(() => ({
    free: mocks.sessionFree,
    export: () => new Uint8Array([1, 2, 3]),
    request: () => {
      const events = [[0, 200, []], [1, new Uint8Array([111, 107])], [2]];
      return {
        content: mocks.content,
        first_bytes: () => new Uint8Array([2]),
        finish_upload: () => new Uint8Array([3]),
        next_event: () => events.shift() ?? null,
        receive: (bytes: Uint8Array) => bytes.length,
        finish_response: () => undefined,
        free: vi.fn(),
      };
    },
  }));
});
afterEach(() => {
  remote.dispose();
  vi.unstubAllGlobals();
});

test("does not complete connection until the device confirms the handshake", async () => {
  let resolveHandshake!: (response: Response) => void;
  const fetchMock = vi
    .fn()
    .mockResolvedValueOnce(cloudResponse())

    .mockImplementationOnce(
      () =>
        new Promise<Response>((resolve) => {
          resolveHandshake = resolve;
        }),
    );
  vi.stubGlobal("fetch", fetchMock);
  let completed = false;
  const connecting = remote.connect().then((target) => {
    completed = true;
    return target;
  });
  await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(2));
  expect(completed).toBe(false);
  expect(fetchMock.mock.calls[0][0]).toBe(
    `https://pontia.dev/api/dashboard/devices/${handle}/connect`,
  );
  expect(fetchMock.mock.calls[1][0]).toBe(`${edge}/e2e/v1/sessions`);
  resolveHandshake(new Response(new Uint8Array([4])));
  await expect(connecting).resolves.toEqual({ handle, deviceId, edgeApiOrigin: edge });
  expect(mocks.confirm).toHaveBeenCalledWith(new Uint8Array([4]));
  await remote.connect();
  expect(fetchMock).toHaveBeenCalledTimes(2);
});

test("shares one connection establishment across concurrent callers", async () => {
  const fetchMock = vi
    .fn()
    .mockResolvedValueOnce(cloudResponse())

    .mockResolvedValueOnce(new Response("confirmation"));
  vi.stubGlobal("fetch", fetchMock);
  const targets = await Promise.all([remote.connect(), remote.connect()]);
  expect(targets[0]).toEqual(targets[1]);
  expect(fetchMock).toHaveBeenCalledTimes(2);
});

test("a failed handshake can be retried with fresh authorization", async () => {
  const fetchMock = vi
    .fn()
    .mockResolvedValueOnce(cloudResponse())

    .mockResolvedValueOnce(new Response(null, { status: 503 }))
    .mockResolvedValueOnce(cloudResponse())

    .mockResolvedValueOnce(new Response("confirmation"));
  vi.stubGlobal("fetch", fetchMock);
  await expect(remote.connect()).rejects.toThrow();
  expect(mocks.confirm).not.toHaveBeenCalled();
  await expect(remote.connect()).resolves.toMatchObject({ deviceId });
  expect(fetchMock).toHaveBeenCalledTimes(4);
});

test("a cancelled handshake cannot install a stale session", async () => {
  let resolveHandshake!: (response: Response) => void;
  const fetchMock = vi
    .fn()
    .mockResolvedValueOnce(cloudResponse())

    .mockImplementationOnce(
      () =>
        new Promise<Response>((resolve) => {
          resolveHandshake = resolve;
        }),
    );
  vi.stubGlobal("fetch", fetchMock);
  const controller = new AbortController();
  const connecting = remote.connect(controller.signal);
  const rejected = expect(connecting).rejects.toMatchObject({ name: "AbortError" });
  await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(2));
  controller.abort();
  resolveHandshake(new Response("old confirmation"));
  await rejected;
  expect(mocks.confirm).not.toHaveBeenCalled();
  fetchMock
    .mockResolvedValueOnce(cloudResponse())

    .mockResolvedValueOnce(new Response("new confirmation"));
  await expect(remote.connect()).resolves.toMatchObject({ deviceId });
  expect(fetchMock).toHaveBeenCalledTimes(4);
});

test.each([401, 409])(
  "reauthorizes rejected encrypted requests through connect (%i)",
  async (status) => {
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(cloudResponse())

      .mockResolvedValueOnce(new Response("confirmation"))
      .mockResolvedValueOnce(new Response(null, { status }))
      .mockResolvedValueOnce(cloudResponse())

      .mockResolvedValueOnce(new Response("confirmation"))
      .mockResolvedValueOnce(new Response("ciphertext"));
    vi.stubGlobal("fetch", fetchMock);
    await remote.connect();
    const response = await remote.e2eFetch("/api/v1/workspaces");
    expect(await response.text()).toBe("ok");
    expect(fetchMock.mock.calls.map(([url]) => url)).toEqual([
      `https://pontia.dev/api/dashboard/devices/${handle}/connect`,
      `${edge}/e2e/v1/sessions`,
      `${edge}/e2e/v1/requests`,
      `https://pontia.dev/api/dashboard/devices/${handle}/connect`,
      `${edge}/e2e/v1/sessions`,
      `${edge}/e2e/v1/requests`,
    ]);
  },
);

test.each([0, 1])(
  "cancelling waiter %i does not cancel another caller's handshake",
  async (cancelled) => {
    let resolveHandshake!: (response: Response) => void;
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(cloudResponse())

      .mockImplementationOnce(
        () =>
          new Promise<Response>((resolve) => {
            resolveHandshake = resolve;
          }),
      );
    vi.stubGlobal("fetch", fetchMock);
    const controllers = [new AbortController(), new AbortController()];
    const connections = controllers.map((controller) => remote.connect(controller.signal));
    const rejected = expect(connections[cancelled]).rejects.toMatchObject({ name: "AbortError" });
    await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(2));
    controllers[cancelled].abort();
    await rejected;
    expect(fetchMock.mock.calls[1][1].signal.aborted).toBe(false);
    resolveHandshake(new Response("confirmation"));
    await expect(connections[1 - cancelled]).resolves.toMatchObject({ deviceId });
    expect(fetchMock).toHaveBeenCalledTimes(2);
  },
);

test("staggered concurrent session rejections share one replacement handshake", async () => {
  let rejectSecond!: (response: Response) => void;
  let confirmReplacement!: (response: Response) => void;
  const fetchMock = vi
    .fn()
    .mockResolvedValueOnce(cloudResponse())

    .mockResolvedValueOnce(new Response("confirmation"))
    .mockResolvedValueOnce(new Response(null, { status: 409 }))
    .mockImplementationOnce(
      () =>
        new Promise<Response>((resolve) => {
          rejectSecond = resolve;
        }),
    )
    .mockResolvedValueOnce(cloudResponse())

    .mockImplementationOnce(
      () =>
        new Promise<Response>((resolve) => {
          confirmReplacement = resolve;
        }),
    )
    .mockImplementation(async () => new Response("ciphertext"));
  vi.stubGlobal("fetch", fetchMock);
  await remote.connect();
  const requests = [
    remote.e2eFetch("/api/v1/workspaces"),
    remote.e2eFetch("/api/v1/sessions/overview"),
  ];
  await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(6));
  rejectSecond(new Response(null, { status: 409 }));
  await Promise.resolve();
  confirmReplacement(new Response("new confirmation"));
  const responses = await Promise.all(requests);
  expect(await Promise.all(responses.map((response) => response.text()))).toEqual(["ok", "ok"]);
  expect(fetchMock.mock.calls.filter(([url]) => String(url).endsWith("/connect"))).toHaveLength(2);
  expect(fetchMock.mock.calls.filter(([url]) => String(url).endsWith("/sessions"))).toHaveLength(2);
});

test("encrypts binary request bytes without a text conversion", async () => {
  const fetchMock = vi
    .fn()
    .mockResolvedValueOnce(cloudResponse())

    .mockResolvedValueOnce(new Response(new Uint8Array([1])))
    .mockResolvedValueOnce(new Response(new Uint8Array([2])));
  vi.stubGlobal("fetch", fetchMock);
  const bytes = new Uint8Array([0, 255, 128, 10]);
  await (
    await remote.e2eFetch("/api/v1/uploads/id?offset=0", { method: "PATCH", body: bytes })
  ).text();
  expect(mocks.content).toHaveBeenCalledWith(bytes);
});

test("devices on the same edge keep independent encrypted sessions and reauthorization", async () => {
  const otherHandle = "travel-laptop";
  const otherId = "12345678-9abc-def0-1234-56789abcdef0";
  const other = createRemoteConnection(
    { handle: otherHandle, deviceId: otherId, edgeId: deviceId },
    deviceId,
  );
  let rejectFirstDevice = false;
  const fetchMock = vi.fn(async (url: string, init?: RequestInit) => {
    if (url.includes("/connect")) {
      if (url.includes(otherHandle)) {
        const body = await cloudResponse().json();
        return new Response(
          JSON.stringify({
            ...body,
            device_handle: otherHandle,
            device_id: otherId,
            admission_token: "other-token",
          }),
        );
      }
      return cloudResponse("first-token");
    }
    if (url.endsWith("/sessions")) return new Response("confirmation");
    if (
      rejectFirstDevice &&
      new Headers(init?.headers).get("Authorization") === "Bearer first-token"
    ) {
      rejectFirstDevice = false;
      return new Response(null, { status: 401 });
    }
    return new Response("ciphertext");
  });
  vi.stubGlobal("fetch", fetchMock);
  try {
    await Promise.all([remote.connect(), other.connect()]);
    rejectFirstDevice = true;
    await Promise.all([
      remote.e2eFetch("/api/v1/sessions/same").then((response) => response.text()),
      other.e2eFetch("/api/v1/sessions/same").then((response) => response.text()),
    ]);
    const urls = fetchMock.mock.calls.map(([url]) => url);
    expect(
      fetchMock.mock.calls
        .filter(([url]) => url === `${edge}/e2e/v1/requests`)
        .map(([, init]) => new Headers(init?.headers).get("Authorization")),
    ).toEqual(["Bearer first-token", "Bearer other-token", "Bearer first-token"]);
    expect(urls.filter((url) => url.endsWith(`/${handle}/connect`))).toHaveLength(2);
    expect(urls.filter((url) => url.endsWith(`/${otherHandle}/connect`))).toHaveLength(1);
    remote.dispose();
    expect(await (await other.e2eFetch("/api/v1/workspaces")).text()).toBe("ok");
  } finally {
    other.dispose();
  }
});

test.each(["initial", "renewal"])(
  "reports central 401 during %s authorization so the tab can terminate all access",
  async (phase) => {
    const expired = vi.fn(() => remote.dispose());
    remote.dispose();
    remote = createRemoteConnection({ handle, deviceId, edgeId: deviceId }, deviceId, expired);
    const fetchMock = vi.fn();
    if (phase === "renewal")
      fetchMock
        .mockResolvedValueOnce(cloudResponse())

        .mockResolvedValueOnce(new Response("confirmation"))
        .mockResolvedValueOnce(new Response(null, { status: 409 }));
    fetchMock.mockResolvedValueOnce(new Response(null, { status: 401 }));
    vi.stubGlobal("fetch", fetchMock);
    const request = phase === "initial" ? remote.connect() : remote.e2eFetch("/api/v1/workspaces");
    await expect(request).rejects.toBeInstanceOf(Error);
    expect(expired).toHaveBeenCalledOnce();
    expect(remote.signal.aborted).toBe(true);
    const requests = fetchMock.mock.calls.length;
    await expect(remote.e2eFetch("/api/v1/workspaces")).rejects.toMatchObject({
      name: "AbortError",
    });
    expect(fetchMock).toHaveBeenCalledTimes(requests);
  },
);

test.each(["POST", "PATCH", "PUT", "DELETE"])(
  "replays %s with the renewed admission after edge rejects the token",
  async (method) => {
    const fetchMock = successfulConnectionFetch()
      .mockResolvedValueOnce(admissionRejection())
      .mockResolvedValueOnce(await renewalResponse())
      .mockResolvedValueOnce(new Response("ciphertext"));
    vi.stubGlobal("fetch", fetchMock);
    const response = await remote.e2eFetch("/api/v1/sessions", { method, body: "business action" });
    expect(await response.text()).toBe("ok");
    const requests = fetchMock.mock.calls.filter(([url]) => url.endsWith("/requests"));
    expect(requests.map(([, init]) => init.headers.Authorization)).toEqual([
      "Bearer admission-token",
      "Bearer replacement",
    ]);
    const bytes = new TextEncoder().encode("business action");
    expect(mocks.content.mock.calls).toEqual([[bytes], [bytes]]);
  },
);

test("rejects a streaming upload before submitting the request", async () => {
  const fetchMock = successfulConnectionFetch();
  vi.stubGlobal("fetch", fetchMock);
  await expect(
    remote.e2eFetch("/api/v1/sessions", { method: "POST", body: new ReadableStream() }),
  ).rejects.toThrow("Unsupported E2E request body");
  expect(fetchMock.mock.calls.filter(([url]) => url.endsWith("/requests"))).toHaveLength(0);
});

test("a failed renewal reports the device connection failure", async () => {
  const failed = vi.fn();
  remote.dispose();
  remote = createRemoteConnection({ handle, deviceId, edgeId: deviceId }, deviceId, failed);
  vi.stubGlobal(
    "fetch",
    vi
      .fn()
      .mockResolvedValueOnce(cloudResponse())

      .mockResolvedValueOnce(new Response("confirmation"))
      .mockResolvedValueOnce(new Response(null, { status: 409 }))
      .mockResolvedValueOnce(cloudResponse())

      .mockResolvedValueOnce(new Response(null, { status: 503 })),
  );
  await remote.connect();
  await expect(remote.e2eFetch("/api/v1/workspaces")).rejects.toThrow();
  expect(failed).toHaveBeenCalledOnce();
});

test("reopening after tab storage is cleared restores the saved admission and session", async () => {
  const fetchMock = vi
    .fn()
    .mockResolvedValueOnce(cloudResponse("first-token"))
    .mockResolvedValueOnce(new Response("confirmation"))
    .mockImplementation(async () => new Response("ciphertext"));
  vi.stubGlobal("fetch", fetchMock);
  await remote.connect();
  remote.dispose();
  sessionStorage.clear();
  remote = createRemoteConnection({ handle, deviceId, edgeId: deviceId }, deviceId);
  expect(await (await remote.e2eFetch("/api/v1/workspaces")).text()).toBe("ok");
  expect(fetchMock).toHaveBeenCalledTimes(3);
  expect(fetchMock.mock.calls[2][0]).toBe(`${edge}/e2e/v1/requests`);
  expect(fetchMock.mock.calls[2][1].headers.Authorization).toBe("Bearer first-token");
  expect(mocks.restore).toHaveBeenCalledWith(new Uint8Array([1, 2, 3]));
});

test("admission renewal preserves active streams", async () => {
  const fetchMock = vi
    .fn()
    .mockResolvedValueOnce(cloudResponse())

    .mockResolvedValueOnce(new Response("confirmation"))
    .mockResolvedValueOnce(new Response("ciphertext"))
    .mockResolvedValueOnce(admissionRejection())
    .mockResolvedValueOnce(await renewalResponse())
    .mockResolvedValueOnce(new Response("ciphertext"));
  vi.stubGlobal("fetch", fetchMock);
  const response = await remote.e2eFetch("/api/v1/events");
  const streamSignal = fetchMock.mock.calls[2][1].signal as AbortSignal;
  expect(streamSignal.aborted).toBe(false);
  expect(await (await remote.e2eFetch("/api/v1/workspaces")).text()).toBe("ok");
  expect(streamSignal.aborted).toBe(false);
  await response.body?.cancel();
});

test("unidentified 401 responses share a replacement without replaying either write", async () => {
  let rejectSecond!: (response: Response) => void;
  let confirmReplacement!: (response: Response) => void;
  const fetchMock = vi
    .fn()
    .mockResolvedValueOnce(cloudResponse())

    .mockResolvedValueOnce(new Response("confirmation"))
    .mockResolvedValueOnce(new Response("e2e_authentication", { status: 401 }))
    .mockImplementationOnce(
      () =>
        new Promise<Response>((resolve) => {
          rejectSecond = resolve;
        }),
    )
    .mockResolvedValueOnce(cloudResponse("replacement"))
    .mockImplementationOnce(
      () =>
        new Promise<Response>((resolve) => {
          confirmReplacement = resolve;
        }),
    );
  vi.stubGlobal("fetch", fetchMock);
  await remote.connect();
  const requests = Promise.allSettled([
    remote.e2eFetch("/api/v1/workspaces", { method: "POST", body: "action" }),
    remote.e2eFetch("/api/v1/sessions", { method: "POST", body: "action" }),
  ]);
  await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(6));
  rejectSecond(Response.json({ error: "unauthorized" }, { status: 401 }));
  confirmReplacement(new Response("confirmation"));
  expect((await requests).map((r) => r.status)).toEqual(["rejected", "rejected"]);
  expect(fetchMock.mock.calls.filter(([url]) => url.endsWith("/requests"))).toHaveLength(2);
  expect(fetchMock.mock.calls.filter(([url]) => url.endsWith("/sessions"))).toHaveLength(2);
});

function successfulConnectionFetch() {
  return vi
    .fn()
    .mockResolvedValueOnce(cloudResponse())

    .mockResolvedValueOnce(new Response("confirmation"));
}

describe.each(["restored", "live"] as const)("%s Edge route", (route) => {
  test.each(["network", 404, 502, 503, 504] as const)(
    "reconnects through Cloud after a routing failure (%s)",
    async (status) => {
      const device = { handle, deviceId, edgeId: deviceId };
      const invalidated = vi.fn();
      const offline = vi.fn();
      remote.dispose();
      remote = createRemoteConnection(device, deviceId, offline, invalidated, async () => true);
      const fetchMock = successfulConnectionFetch();
      vi.stubGlobal("fetch", fetchMock);
      await remote.connect();
      if (route === "restored") {
        remote.dispose();
        remote = createRemoteConnection(device, deviceId, offline, invalidated, async () => true);
      }

      const failRequest = async () => {
        if (status === "network") fetchMock.mockRejectedValueOnce(new TypeError("Failed to fetch"));
        else fetchMock.mockResolvedValueOnce(new Response(null, { status }));
        await expect(remote.e2eFetch("/api/v1/sessions", { method: "POST" })).rejects.toThrow();
      };
      if (status !== 404) {
        await failRequest();
        expect(invalidated).not.toHaveBeenCalled();
        expect(offline).not.toHaveBeenCalled();
      }
      await failRequest();
      expect(invalidated).toHaveBeenCalledOnce();
      expect(offline).not.toHaveBeenCalled();
      expect(fetchMock.mock.calls.at(-1)![0]).toBe(`${edge}/e2e/v1/requests`);
      remote.dispose();

      const newEdge = "https://b.edge.pontia.cn";
      const replacement = {
        ...(await cloudResponse("new-token").json()),
        edge_api_origin: newEdge,
      };
      fetchMock
        .mockClear()
        .mockResolvedValueOnce(Response.json(replacement))
        .mockResolvedValueOnce(new Response("ciphertext"));
      remote = createRemoteConnection(device, deviceId);
      expect(await (await remote.e2eFetch("/api/v1/workspaces")).text()).toBe("ok");
      expect(fetchMock.mock.calls.map(([url]) => url)).toEqual([
        `https://pontia.dev/api/dashboard/devices/${handle}/connect`,
        `${newEdge}/e2e/v1/requests`,
      ]);
      remote.dispose();
      remote = createRemoteConnection(device, deviceId);
      await expect(remote.connect()).resolves.toMatchObject({ edgeApiOrigin: newEdge });
      expect(fetchMock).toHaveBeenCalledTimes(2);
      expect(mocks.start).toHaveBeenCalledOnce();
    },
  );
});

test.each(["network", 502, 504])(
  "concurrent %s failures leave a live route usable",
  async (status) => {
    const offline = vi.fn();
    const invalidated = vi.fn();
    remote.dispose();
    remote = createRemoteConnection(
      { handle, deviceId, edgeId: deviceId },
      deviceId,
      offline,
      invalidated,
    );
    const fetchMock = successfulConnectionFetch();
    for (let i = 0; i < 2; i++) {
      if (status === "network") fetchMock.mockRejectedValueOnce(new TypeError("Failed to fetch"));
      else fetchMock.mockResolvedValueOnce(new Response(null, { status: Number(status) }));
    }
    fetchMock.mockResolvedValueOnce(new Response("ciphertext"));
    vi.stubGlobal("fetch", fetchMock);
    await remote.connect();
    const results = await Promise.allSettled([
      remote.e2eFetch("/api/v1/workspaces"),
      remote.e2eFetch("/api/v1/sessions"),
    ]);
    expect(results.map((r) => r.status)).toEqual(["rejected", "rejected"]);
    expect(await (await remote.e2eFetch("/api/v1/workspaces")).text()).toBe("ok");
    expect(invalidated).not.toHaveBeenCalled();
    expect(offline).not.toHaveBeenCalled();
  },
);

test("a recovered route tolerates later isolated gateway failures", async () => {
  const offline = vi.fn();
  remote.dispose();
  remote = createRemoteConnection({ handle, deviceId, edgeId: deviceId }, deviceId, offline);
  const fetchMock = successfulConnectionFetch();
  vi.stubGlobal("fetch", fetchMock);
  for (const status of [502, 504]) {
    fetchMock
      .mockResolvedValueOnce(new Response(null, { status }))
      .mockResolvedValueOnce(new Response("ciphertext"));
    await expect(remote.e2eFetch("/api/v1/workspaces")).rejects.toThrow();
    expect(await (await remote.e2eFetch("/api/v1/workspaces")).text()).toBe("ok");
  }
  expect(offline).not.toHaveBeenCalled();
  expect(fetchMock.mock.calls.filter(([url]) => url.endsWith("/connect"))).toHaveLength(1);
});

test("a network interruption preserves the session for the replacement connection", async () => {
  const failed = vi.fn();
  remote.dispose();
  remote = createRemoteConnection({ handle, deviceId, edgeId: deviceId }, deviceId, failed);
  const fetchMock = successfulConnectionFetch()
    .mockRejectedValueOnce(new TypeError("Failed to fetch"))
    .mockResolvedValueOnce(new Response("ciphertext"));
  vi.stubGlobal("fetch", fetchMock);
  await remote.connect();
  await expect(
    remote.e2eFetch("/api/v1/sessions", { method: "POST", body: "action" }),
  ).rejects.toThrow();
  expect(fetchMock.mock.calls.filter(([url]) => url.endsWith("/requests"))).toHaveLength(1);
  expect(failed).not.toHaveBeenCalled();
  remote.dispose();
  remote = createRemoteConnection({ handle, deviceId, edgeId: deviceId }, deviceId);
  expect(await (await remote.e2eFetch("/api/v1/workspaces")).text()).toBe("ok");
  expect(fetchMock.mock.calls.filter(([url]) => url.endsWith("/sessions"))).toHaveLength(1);
  expect(fetchMock.mock.calls.filter(([url]) => url.endsWith("/requests"))).toHaveLength(2);
});

test.each(["json", "version", "target", "session"])("replaces a corrupt %s cache", async (kind) => {
  const fetchMock = successfulConnectionFetch();
  vi.stubGlobal("fetch", fetchMock);
  await remote.connect();
  remote.dispose();
  const key = localStorage.key(0)!;
  const saved = JSON.parse(localStorage.getItem(key)!);
  if (kind === "version") saved.version = 99;
  if (kind === "target") saved.target.edgeApiOrigin = "https://app.pontia.dev";
  if (kind === "session")
    mocks.restore.mockImplementationOnce(() => {
      throw new Error("invalid snapshot");
    });
  localStorage.setItem(key, kind === "json" ? "broken json" : JSON.stringify(saved));
  fetchMock
    .mockResolvedValueOnce(cloudResponse("replacement"))
    .mockResolvedValueOnce(new Response("confirmation"));
  remote = createRemoteConnection({ handle, deviceId, edgeId: deviceId }, deviceId);
  await remote.connect();
  expect(fetchMock).toHaveBeenCalledTimes(4);
  expect(JSON.parse(localStorage.getItem(key)!).token).toBe("replacement");
});

test("another user cannot restore a saved connection for the same handle", async () => {
  vi.stubGlobal("fetch", successfulConnectionFetch());
  await remote.connect();
  remote.dispose();
  const otherUser = "12345678-9abc-def0-1234-56789abcdef0";
  remote = createRemoteConnection({ handle, deviceId, edgeId: deviceId }, otherUser);
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => new Response(null, { status: 401 })),
  );
  await expect(remote.connect()).rejects.toMatchObject({ status: 401 });
  expect(mocks.restore).not.toHaveBeenCalled();
});

test("a user change during authorization cannot install credentials under the previous user", async () => {
  const body = await cloudResponse().json();
  const fetchMock = vi.fn(async () =>
    Response.json({ ...body, user_id: "12345678-9abc-def0-1234-56789abcdef0" }),
  );
  vi.stubGlobal("fetch", fetchMock);
  await expect(remote.connect()).rejects.toMatchObject({ status: 401 });
  expect(fetchMock).toHaveBeenCalledTimes(1);
  expect(localStorage.length).toBe(0);
});

test("reconciles saved connections on user changes, removal and logout without clearing unrelated storage", async () => {
  vi.stubGlobal("fetch", successfulConnectionFetch());
  await remote.connect();
  localStorage.setItem("unrelated", "keep");
  const key = [...Array(localStorage.length)]
    .map((_, i) => localStorage.key(i)!)
    .find((key) => key !== "unrelated")!;
  const saved = localStorage.getItem(key)!;
  retainSavedConnections(deviceId, [{ handle, deviceId, edgeId: deviceId }]);
  expect(localStorage.getItem(key)).toBe(saved);
  for (const [user, handles] of [
    [deviceId, []],
    ["other-user", [handle]],
    [null, []],
  ] as const) {
    localStorage.setItem(key, saved);
    retainSavedConnections(
      user,
      handles.map((handle) => ({ handle, deviceId, edgeId: deviceId })),
    );
    expect(localStorage.getItem(key)).toBeNull();
    expect(localStorage.getItem("unrelated")).toBe("keep");
  }
});

test("a late rejection from a disposed connection cannot erase its replacement cache", async () => {
  let rejectOld!: (response: Response) => void;
  const fetchMock = successfulConnectionFetch()
    .mockImplementationOnce(
      () =>
        new Promise<Response>((resolve) => {
          rejectOld = resolve;
        }),
    )
    .mockResolvedValueOnce(new Response(null, { status: 409 }))
    .mockResolvedValueOnce(cloudResponse("replacement"))
    .mockResolvedValueOnce(new Response("confirmation"))
    .mockImplementation(async () => new Response("ciphertext"));
  vi.stubGlobal("fetch", fetchMock);
  await remote.connect();
  const pending = remote.e2eFetch("/api/v1/workspaces");
  const rejected = expect(pending).rejects.toMatchObject({ name: "AbortError" });
  await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(3));
  remote.dispose();
  remote = createRemoteConnection({ handle, deviceId, edgeId: deviceId }, deviceId);
  expect(await (await remote.e2eFetch("/api/v1/workspaces")).text()).toBe("ok");
  rejectOld(new Response(null, { status: 401 }));
  await rejected;
  remote.dispose();
  remote = createRemoteConnection({ handle, deviceId, edgeId: deviceId }, deviceId);
  expect(await (await remote.e2eFetch("/api/v1/workspaces")).text()).toBe("ok");
  expect(fetchMock.mock.calls.filter(([url]) => url.endsWith("/sessions"))).toHaveLength(2);
  expect(fetchMock.mock.calls.at(-1)![1].headers.Authorization).toBe("Bearer replacement");
});

test("a device capacity rejection discards the saved session without replaying the request", async () => {
  const fetchMock = successfulConnectionFetch().mockResolvedValueOnce(
    new Response(null, { status: 429 }),
  );
  vi.stubGlobal("fetch", fetchMock);
  await expect(
    remote.e2eFetch("/api/v1/sessions", { method: "POST", body: "action" }),
  ).rejects.toThrow();
  expect(localStorage.length).toBe(0);
  remote.dispose();
  fetchMock
    .mockResolvedValueOnce(cloudResponse())

    .mockResolvedValueOnce(new Response("confirmation"));
  remote = createRemoteConnection({ handle, deviceId, edgeId: deviceId }, deviceId);
  await remote.connect();
  expect(fetchMock.mock.calls.filter(([url]) => url.endsWith("/requests"))).toHaveLength(1);
  expect(fetchMock.mock.calls.filter(([url]) => url.endsWith("/sessions"))).toHaveLength(2);
});

test.each([429, 502, 504])(
  "a transient %s rejection fails only the request and keeps the device connected",
  async (status) => {
    const failed = vi.fn();
    remote.dispose();
    remote = createRemoteConnection({ handle, deviceId, edgeId: deviceId }, deviceId, failed);
    const fetchMock = successfulConnectionFetch()
      .mockResolvedValueOnce(new Response(null, { status }))
      .mockResolvedValueOnce(cloudResponse())
      .mockResolvedValueOnce(new Response("confirmation"))
      .mockImplementation(async () => new Response("ciphertext"));
    vi.stubGlobal("fetch", fetchMock);
    await expect(remote.e2eFetch("/api/v1/workspaces")).rejects.toThrow(`(${status})`);
    expect(await (await remote.e2eFetch("/api/v1/workspaces")).text()).toBe("ok");
    expect(failed).not.toHaveBeenCalled();
    // Only an exhausted session budget needs a new handshake.
    expect(fetchMock.mock.calls.filter(([url]) => url.endsWith("/sessions"))).toHaveLength(
      status === 429 ? 2 : 1,
    );
  },
);

test("a transient Cloud failure while reconnecting keeps the device connected", async () => {
  const failed = vi.fn();
  remote.dispose();
  remote = createRemoteConnection({ handle, deviceId, edgeId: deviceId }, deviceId, failed);
  vi.stubGlobal(
    "fetch",
    successfulConnectionFetch()
      .mockResolvedValueOnce(new Response(null, { status: 429 }))
      .mockResolvedValueOnce(new Response(null, { status: 502 })),
  );
  await expect(remote.e2eFetch("/api/v1/workspaces")).rejects.toThrow();
  await expect(remote.e2eFetch("/api/v1/workspaces")).rejects.toThrow();
  expect(failed).not.toHaveBeenCalled();
});

test("failed rediscovery keeps the session for a later attempt", async () => {
  const failed = vi.fn();
  remote.dispose();
  remote = createRemoteConnection(
    { handle, deviceId, edgeId: deviceId },
    deviceId,
    failed,
    undefined,
    async () => true,
  );
  vi.stubGlobal(
    "fetch",
    successfulConnectionFetch()
      .mockResolvedValueOnce(new Response(null, { status: 404 }))
      .mockResolvedValueOnce(new Response(null, { status: 503 }))
      .mockResolvedValueOnce(new Response(null, { status: 503 })),
  );
  await expect(remote.e2eFetch("/api/v1/workspaces")).rejects.toThrow();
  expect(failed).not.toHaveBeenCalled();
  await expect(remote.connect()).rejects.toThrow();
  expect(failed).not.toHaveBeenCalled();
  vi.stubGlobal("fetch", vi.fn().mockResolvedValueOnce(cloudResponse()));
  await remote.connect();
  expect(mocks.start).toHaveBeenCalledOnce();
});

test("storage policy denial leaves live connections usable", async () => {
  const storage = vi.spyOn(window, "localStorage", "get").mockImplementation(() => {
    throw new DOMException("Storage disabled", "SecurityError");
  });
  try {
    vi.stubGlobal(
      "fetch",
      successfulConnectionFetch().mockResolvedValueOnce(new Response("ciphertext")),
    );
    expect(await (await remote.e2eFetch("/api/v1/workspaces")).text()).toBe("ok");
  } finally {
    storage.mockRestore();
  }
});

test("a reassigned handle cannot restore the previous device's credentials", async () => {
  vi.stubGlobal("fetch", successfulConnectionFetch());
  await remote.connect();
  remote.dispose();
  const replacementId = "12345678-9abc-def0-1234-56789abcdef0";
  retainSavedConnections(deviceId, [{ handle, deviceId: replacementId, edgeId: deviceId }]);
  expect(localStorage.length).toBe(0);
  remote = createRemoteConnection({ handle, deviceId: replacementId, edgeId: deviceId }, deviceId);
  const body = await cloudResponse().json();
  const fetchMock = vi
    .fn()
    .mockResolvedValueOnce(Response.json({ ...body, device_id: replacementId }))

    .mockResolvedValueOnce(new Response("confirmation"));
  vi.stubGlobal("fetch", fetchMock);
  await expect(remote.connect()).resolves.toMatchObject({ deviceId: replacementId });
  expect(mocks.restore).not.toHaveBeenCalled();
  expect(fetchMock.mock.calls[1][0]).toBe(`${edge}/e2e/v1/sessions`);
});

test("a late rejection of an already retried request leaves a newer session online", async () => {
  const failure = vi.fn();
  remote.dispose();
  remote = createRemoteConnection({ handle, deviceId, edgeId: deviceId }, deviceId, failure);
  let rejectRetry!: (response: Response) => void;
  const fetchMock = successfulConnectionFetch()
    .mockResolvedValueOnce(new Response(null, { status: 409 }))
    .mockResolvedValueOnce(cloudResponse("second"))
    .mockResolvedValueOnce(new Response("confirmation"))
    .mockImplementationOnce(
      () =>
        new Promise<Response>((resolve) => {
          rejectRetry = resolve;
        }),
    )
    .mockResolvedValueOnce(new Response(null, { status: 401 }))
    .mockResolvedValueOnce(cloudResponse("third"))
    .mockResolvedValueOnce(new Response("confirmation"))
    .mockResolvedValueOnce(new Response("ciphertext"));
  vi.stubGlobal("fetch", fetchMock);
  const pending = remote.e2eFetch("/api/v1/workspaces");
  const rejected = expect(pending).rejects.toThrow();
  await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(6));
  await expect(
    remote.e2eFetch("/api/v1/sessions", { method: "POST", body: "action" }),
  ).rejects.toThrow();
  rejectRetry(new Response(null, { status: 409 }));
  await rejected;
  expect(failure).not.toHaveBeenCalled();
  remote.dispose();
  remote = createRemoteConnection({ handle, deviceId, edgeId: deviceId }, deviceId, failure);
  expect(await (await remote.e2eFetch("/api/v1/workspaces")).text()).toBe("ok");
  expect(fetchMock).toHaveBeenCalledTimes(10);
  expect(fetchMock.mock.calls[9][1].headers.Authorization).toBe("Bearer third");
});

test.each([true, false])(
  "a new edge reuses the session only for the same device key (same key: %s)",
  async (sameKey) => {
    vi.stubGlobal("fetch", successfulConnectionFetch());
    await remote.connect();
    remote.dispose();
    const device = { handle, deviceId, edgeId: "12345678-9abc-def0-1234-56789abcdef0" };
    retainSavedConnections(deviceId, [device]);
    expect(localStorage.length).toBe(1);
    const body = await cloudResponse().json();
    if (!sameKey) body.device_public_key = "A".repeat(43);
    const newEdge = "https://other.edge.pontia.dev";
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(Response.json({ ...body, edge_api_origin: newEdge }))
      .mockResolvedValueOnce(new Response("confirmation"));
    vi.stubGlobal("fetch", fetchMock);
    remote = createRemoteConnection(device, deviceId);
    await expect(remote.connect()).resolves.toMatchObject({ edgeApiOrigin: newEdge });
    expect(mocks.restore).toHaveBeenCalledTimes(sameKey ? 1 : 0);
    expect(fetchMock).toHaveBeenCalledTimes(sameKey ? 1 : 2);
    if (!sameKey) expect(fetchMock.mock.calls[1][0]).toBe(`${newEdge}/e2e/v1/sessions`);
  },
);

test("a saved device list restores its E2E credentials without another handshake", async () => {
  const device = { handle, deviceId, edgeId: deviceId, name: "Office Mac" };
  deviceListCache.save({ userId: deviceId, devices: [device] });
  const fetchMock = successfulConnectionFetch().mockResolvedValueOnce(new Response("ciphertext"));
  vi.stubGlobal("fetch", fetchMock);
  await remote.connect();
  remote.dispose();
  const listing = deviceListCache.read()!;
  remote = createRemoteConnection(listing.devices[0], listing.userId);
  expect(await (await remote.e2eFetch("/api/v1/workspaces")).text()).toBe("ok");
  expect(fetchMock.mock.calls.filter(([url]) => url.endsWith("/connect"))).toHaveLength(1);
  expect(fetchMock.mock.calls.filter(([url]) => url.endsWith("/sessions"))).toHaveLength(1);
  retainSavedConnections(null, []);
  expect(deviceListCache.read()).toBeNull();
  expect(localStorage.length).toBe(0);
});

test.each([401, 409])(
  "expired credentials (%i) renew without discarding the device list",
  async (status) => {
    const listing = {
      userId: deviceId,
      devices: [{ handle, deviceId, edgeId: deviceId, name: "Office Mac" }],
    };
    deviceListCache.save(listing);
    const fetchMock = successfulConnectionFetch()
      .mockResolvedValueOnce(new Response(null, { status }))
      .mockResolvedValueOnce(cloudResponse("replacement"))
      .mockResolvedValueOnce(new Response("confirmation"))
      .mockResolvedValueOnce(new Response("ciphertext"));
    vi.stubGlobal("fetch", fetchMock);
    await remote.connect();
    remote.dispose();
    remote = createRemoteConnection(listing.devices[0], listing.userId);
    expect(await (await remote.e2eFetch("/api/v1/workspaces")).text()).toBe("ok");
    expect(deviceListCache.read()).toEqual(listing);
    expect(fetchMock.mock.calls.filter(([url]) => url.endsWith("/sessions"))).toHaveLength(2);
  },
);

test.each([401, 409])(
  "stops after one renewal when credentials are rejected again (%i)",
  async (status) => {
    const failed = vi.fn();
    remote.dispose();
    remote = createRemoteConnection({ handle, deviceId, edgeId: deviceId }, deviceId, failed);
    const fetchMock = successfulConnectionFetch()
      .mockResolvedValueOnce(status === 401 ? admissionRejection() : new Response(null, { status }))
      .mockResolvedValueOnce(
        status === 401 ? await renewalResponse() : cloudResponse("replacement"),
      );
    if (status === 409) fetchMock.mockResolvedValueOnce(new Response("confirmation"));
    fetchMock.mockResolvedValueOnce(
      status === 401 ? admissionRejection() : new Response(null, { status }),
    );
    vi.stubGlobal("fetch", fetchMock);
    await expect(
      remote.e2eFetch("/api/v1/sessions", { method: "POST", body: "action" }),
    ).rejects.toThrow();
    expect(fetchMock).toHaveBeenCalledTimes(status === 401 ? 5 : 6);
    expect(failed).toHaveBeenCalledOnce();
    expect(localStorage.length).toBe(0);
  },
);

test("silently rotates the cached token after two hours over the live session", async () => {
  vi.useFakeTimers();
  try {
    const fetchMock = successfulConnectionFetch()
      .mockImplementationOnce(() => renewalResponse())
      .mockResolvedValueOnce(new Response("ciphertext"));
    vi.stubGlobal("fetch", fetchMock);
    await remote.connect();
    await vi.advanceTimersByTimeAsync(2 * 3600_000 - 1);
    expect(fetchMock).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(1);
    expect(JSON.parse(fetchMock.mock.calls[2][1].body)).toEqual({});
    expect(JSON.parse(localStorage.getItem(localStorage.key(0)!)!).token).toBe("replacement");
    expect(await (await remote.e2eFetch("/api/v1/workspaces")).text()).toBe("ok");
    expect(fetchMock.mock.calls[3][1].headers.Authorization).toBe("Bearer replacement");
    expect(mocks.confirm).toHaveBeenCalledOnce();
  } finally {
    vi.useRealTimers();
  }
});

test("recovers a write when both its JWT and idle device session have expired", async () => {
  const fetchMock = successfulConnectionFetch()
    .mockResolvedValueOnce(admissionRejection())
    .mockResolvedValueOnce(await renewalResponse())
    .mockResolvedValueOnce(new Response(null, { status: 409 }))
    .mockResolvedValueOnce(cloudResponse())
    .mockResolvedValueOnce(new Response("confirmation"))
    .mockResolvedValueOnce(new Response("ciphertext"));
  vi.stubGlobal("fetch", fetchMock);
  expect(
    await (await remote.e2eFetch("/api/v1/sessions", { method: "POST", body: "action" })).text(),
  ).toBe("ok");
  expect(mocks.confirm).toHaveBeenCalledTimes(2);
  expect(fetchMock).toHaveBeenCalledTimes(8);
});

test("retries rejected handshake bytes with a renewed JWT", async () => {
  const fetchMock = vi
    .fn()
    .mockResolvedValueOnce(cloudResponse())
    .mockResolvedValueOnce(admissionRejection())
    .mockResolvedValueOnce(await renewalResponse())
    .mockResolvedValueOnce(new Response("confirmation"));
  vi.stubGlobal("fetch", fetchMock);
  await remote.connect();
  expect(mocks.start).toHaveBeenCalledOnce();
  expect(fetchMock.mock.calls[3][1].body).toEqual(fetchMock.mock.calls[1][1].body);
  expect(fetchMock.mock.calls[3][1].headers.Authorization).toBe("Bearer replacement");
});

test("simultaneous rejected writes share one token renewal", async () => {
  const fetchMock = successfulConnectionFetch()
    .mockResolvedValueOnce(admissionRejection())
    .mockResolvedValueOnce(admissionRejection())
    .mockImplementationOnce(() => renewalResponse())
    .mockImplementation(() => Promise.resolve(new Response("ciphertext")));
  vi.stubGlobal("fetch", fetchMock);
  await remote.connect();
  await Promise.all(
    ["first", "second"].map(async (body) => {
      expect(
        await (await remote.e2eFetch("/api/v1/sessions", { method: "POST", body })).text(),
      ).toBe("ok");
    }),
  );
  expect(fetchMock.mock.calls.filter(([url]) => url.endsWith("/connect"))).toHaveLength(2);
  expect(mocks.confirm).toHaveBeenCalledOnce();
});

test("background renewal clears saved access when Cloud refuses authorization", async () => {
  vi.useFakeTimers();
  try {
    remote.dispose();
    const failed = vi.fn();
    remote = createRemoteConnection({ handle, deviceId, edgeId: deviceId }, deviceId, failed);
    const fetchMock = successfulConnectionFetch().mockResolvedValueOnce(
      new Response(null, { status: 401 }),
    );
    vi.stubGlobal("fetch", fetchMock);
    await remote.connect();
    await vi.advanceTimersByTimeAsync(2 * 3600_000);
    expect(failed).toHaveBeenCalledOnce();
    expect(localStorage.length).toBe(0);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(fetchMock).toHaveBeenCalledTimes(3);
  } finally {
    vi.useRealTimers();
  }
});

test("a second tab continues persisting renewals of its shared E2E session", async () => {
  const second = createRemoteConnection({ handle, deviceId, edgeId: deviceId }, deviceId);
  try {
    const fetchMock = successfulConnectionFetch()
      .mockResolvedValueOnce(admissionRejection())
      .mockImplementationOnce(() => renewalResponse("first-rotation"))
      .mockResolvedValueOnce(new Response("ciphertext"))
      .mockResolvedValueOnce(admissionRejection())
      .mockImplementationOnce(() => renewalResponse("second-rotation"))
      .mockResolvedValueOnce(new Response("ciphertext"));
    vi.stubGlobal("fetch", fetchMock);
    await remote.connect();
    await second.connect();
    await (await remote.e2eFetch("/api/v1/workspaces")).text();
    remote.dispose();
    await (await second.e2eFetch("/api/v1/workspaces")).text();
    expect(JSON.parse(localStorage.getItem(localStorage.key(0)!)!).token).toBe("second-rotation");
    expect(mocks.start).toHaveBeenCalledOnce();
  } finally {
    second.dispose();
  }
});

test.each(["timeout", "suspend", "caller"])(
  "cancels admission renewal on %s without losing the session",
  async (reason) => {
    vi.useFakeTimers();
    const timeout = vi.spyOn(AbortSignal, "timeout").mockImplementation((ms) => {
      const controller = new AbortController();
      setTimeout(() => controller.abort(), ms);
      return controller.signal;
    });
    try {
      const caller = new AbortController();
      const fetchMock = successfulConnectionFetch()
        .mockResolvedValueOnce(admissionRejection())
        .mockImplementationOnce(
          (_url, { signal }) =>
            new Promise((_resolve, reject) =>
              signal.addEventListener("abort", () => reject(signal.reason)),
            ),
        )
        .mockResolvedValueOnce(new Response("ciphertext"));
      vi.stubGlobal("fetch", fetchMock);
      const failure = expect(remote.e2eFetch("/read", { signal: caller.signal })).rejects.toThrow();
      await vi.advanceTimersByTimeAsync(9999);
      expect(fetchMock.mock.calls[3][1].signal.aborted).toBe(false);
      if (reason === "timeout") await vi.advanceTimersByTimeAsync(1);
      else if (reason === "suspend") remote.suspend();
      else caller.abort();
      await failure;
      remote.resume();
      expect(await (await remote.e2eFetch("/read")).text()).toBe("ok");
      expect(mocks.confirm).toHaveBeenCalledOnce();
    } finally {
      timeout.mockRestore();
      vi.useRealTimers();
    }
  },
);

test("consecutive gateway failures while Cloud is unreachable preserve the saved Edge", async () => {
  remote.dispose();
  remote = createRemoteConnection(
    { handle, deviceId, edgeId: deviceId },
    deviceId,
    undefined,
    undefined,
    async () => false,
  );
  const fetchMock = successfulConnectionFetch()
    .mockResolvedValueOnce(new Response(null, { status: 503 }))
    .mockResolvedValueOnce(new Response(null, { status: 502 }));
  vi.stubGlobal("fetch", fetchMock);
  for (let n = 0; n < 2; n++) await expect(remote.e2eFetch("/read")).rejects.toThrow();
  remote.dispose();
  remote = createRemoteConnection({ handle, deviceId, edgeId: deviceId }, deviceId);
  await expect(remote.connect()).resolves.toMatchObject({ edgeApiOrigin: edge });
  expect(fetchMock).toHaveBeenCalledTimes(4);
});

test("delayed Cloud confirmation survives cleanup of a failed stream", async () => {
  const cloud = Promise.withResolvers<boolean>();
  const invalidated = vi.fn();
  remote.dispose();
  remote = createRemoteConnection(
    { handle, deviceId, edgeId: deviceId },
    deviceId,
    undefined,
    invalidated,
    () => cloud.promise,
  );
  vi.stubGlobal(
    "fetch",
    successfulConnectionFetch()
      .mockResolvedValueOnce(new Response(null, { status: 502 }))
      .mockResolvedValueOnce(new Response(null, { status: 503 })),
  );
  for (let i = 0; i < 2; i++) {
    const stream = new AbortController();
    await expect(remote.e2eFetch("/events", { signal: stream.signal })).rejects.toThrow();
    stream.abort();
  }
  expect(invalidated).not.toHaveBeenCalled();
  cloud.resolve(true);
  await vi.waitFor(() => expect(invalidated).toHaveBeenCalledOnce());
});

test("cancelling a stream leaves shared renewal available to a pending write", async () => {
  const renewal = Promise.withResolvers<Response>();
  const fetchMock = successfulConnectionFetch()
    .mockResolvedValueOnce(admissionRejection())
    .mockResolvedValueOnce(admissionRejection())
    .mockReturnValueOnce(renewal.promise)
    .mockResolvedValueOnce(new Response("ciphertext"));
  vi.stubGlobal("fetch", fetchMock);
  const stream = new AbortController();
  const read = expect(remote.e2eFetch("/events", { signal: stream.signal })).rejects.toThrow();
  const write = remote.e2eFetch("/send", { method: "POST", body: "send" });
  await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(5));
  stream.abort();
  await read;
  renewal.resolve(await renewalResponse());
  expect(await (await write).text()).toBe("ok");
  expect(fetchMock.mock.calls[5][1].headers.Authorization).toBe("Bearer replacement");
});

test("an explicit Edge conflict invalidates the route without replaying a write", async () => {
  const invalidated = vi.fn();
  remote.dispose();
  remote = createRemoteConnection(
    { handle, deviceId, edgeId: deviceId },
    deviceId,
    undefined,
    invalidated,
  );
  const fetchMock = successfulConnectionFetch().mockResolvedValueOnce(
    Response.json({ error: "device_moved" }, { status: 409 }),
  );
  vi.stubGlobal("fetch", fetchMock);
  await expect(remote.e2eFetch("/send", { method: "POST" })).rejects.toThrow();
  expect(invalidated).toHaveBeenCalledOnce();
  expect(fetchMock).toHaveBeenCalledTimes(3);
});
