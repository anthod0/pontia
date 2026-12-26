import { testDevice } from "./deviceFixture";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
const {
  getSessionOverview,
  getTurnTimeline,
  getTurnTreeHistory,
  getTurnTreeUpdates,
  getWorkspaceGitBranches,
  getWorkspaceGitChanges,
  getWorkspaceGitCommit,
  getWorkspaceGitCommitDiff,
  getWorkspaceGitCommits,
  getWorkspaceGitDiff,
  listAgentProfiles,
  listTurns,
  listWorkspaceRootEntries,
  listWorkspaceRoots,
  listWorkspaces,
  logoutAgentClient,
  refreshWorkspaceGitStatus,
  setSessionReasoningEffort,
  terminateSession,
} = testDevice.api;
import { token } from "../src/stores/auth";

beforeEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.useRealTimers();
  localStorage.clear();
  token.set("");
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

function jsonResponse(data: unknown): Response {
  return new Response(JSON.stringify({ data }), {
    status: 200,
    headers: { "Content-Type": "application/json" },
  });
}

test.each([
  ["installOnly", false],
  ["setupAndEnable", true],
] as const)("install mode %s explicitly sets both automation flags", async (mode, enabled) => {
  const fetchMock = vi.fn(async () => jsonResponse({ operation: {} }));
  vi.stubGlobal("fetch", fetchMock);
  await testDevice.api.installAgentClient(
    { client_type: "codex", client_key: "default" },
    "npm",
    mode,
  );
  expect(fetchMock).toHaveBeenCalledWith(
    "/api/v1/agent-clients/codex/default/install",
    expect.objectContaining({
      body: JSON.stringify({ method_id: "npm", auto_setup: enabled, auto_enable: enabled }),
    }),
  );
});

test("passes AbortSignal through settings-related read requests", async () => {
  const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
    const url = String(input);
    if (url.endsWith("/workspaces")) return jsonResponse({ workspaces: [] });
    if (url.endsWith("/workspace-roots")) return jsonResponse({ roots: [] });
    if (url.includes("/workspace-roots/root-1/entries")) {
      return jsonResponse({
        root_id: "root-1",
        path: "",
        canonical_path: "/repo",
        parent_path: null,
        entries: [],
        warnings: [],
      });
    }
    if (url.endsWith("/agent-profiles")) return jsonResponse({ agent_profiles: [] });
    throw new Error(`Unexpected request: ${url}`);
  });
  vi.stubGlobal("fetch", fetchMock);

  const controller = new AbortController();

  await listWorkspaces({ signal: controller.signal });
  await listWorkspaceRoots({ signal: controller.signal });
  await listWorkspaceRootEntries("root-1", "", { signal: controller.signal });
  await listAgentProfiles({ signal: controller.signal });

  expect(fetchMock).toHaveBeenCalledTimes(4);
  const signals = fetchMock.mock.calls.map(([, init]) => (init as RequestInit).signal);
  expect(signals.every((signal) => signal && !signal.aborted)).toBe(true);
  controller.abort();
  expect(signals.every((signal) => signal?.aborted)).toBe(true);
});

test("bounds every Git request and preserves caller cancellation", async () => {
  const timeoutControllers: AbortController[] = [];
  vi.spyOn(AbortSignal, "timeout").mockImplementation(() => {
    const controller = new AbortController();
    timeoutControllers.push(controller);
    return controller.signal;
  });
  const requestSignals: AbortSignal[] = [];
  const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    requestSignals.push(init!.signal as AbortSignal);
    const url = String(input);
    if (url.endsWith("/git-status/refresh")) return jsonResponse({ git_status: {} });
    if (url.endsWith("/git/changes")) return jsonResponse({ changes: {} });
    if (url.includes("/git/diff?")) return jsonResponse({ diff: {} });
    if (url.endsWith("/git/branches")) return jsonResponse({ branches: {} });
    if (url.includes("/git/commits?")) return jsonResponse({ commits: {} });
    if (url.includes("/diff?")) return jsonResponse({ diff: {} });
    if (url.includes("/git/commits/")) return jsonResponse({ commit: {} });
    throw new Error(`Unexpected request: ${url}`);
  });
  vi.stubGlobal("fetch", fetchMock);
  const caller = new AbortController();

  await Promise.all([
    refreshWorkspaceGitStatus("workspace-1", { signal: caller.signal }),
    getWorkspaceGitChanges("workspace-1"),
    getWorkspaceGitDiff("workspace-1", { path: "file", group: "staged" }),
    getWorkspaceGitBranches("workspace-1"),
    getWorkspaceGitCommits("workspace-1", "HEAD", 0),
    getWorkspaceGitCommit("workspace-1", "a".repeat(40)),
    getWorkspaceGitCommitDiff("workspace-1", "a".repeat(40), { path: "file" }),
  ]);

  expect(AbortSignal.timeout).toHaveBeenCalledTimes(7);
  expect(AbortSignal.timeout).toHaveBeenCalledWith(15_000);
  caller.abort();
  expect(requestSignals[0]?.aborted).toBe(true);
  expect(requestSignals.slice(1).every((signal) => !signal.aborted)).toBe(true);
  timeoutControllers.forEach((controller) => controller.abort());
  expect(requestSignals.every((signal) => signal.aborted)).toBe(true);
});

test("requests session overview groups and cursor pages from the direct response endpoint", async () => {
  const fetchMock = vi.fn(
    async () =>
      new Response(JSON.stringify({ groups: { list: { sessions: [], next_cursor: null } } }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      }),
  );
  vi.stubGlobal("fetch", fetchMock);

  await getSessionOverview({
    sections: ["pinned", "active", "list"],
    limit: 50,
    cursor: "next page",
  });

  expect(fetchMock).toHaveBeenCalledWith(
    "/api/v1/sessions/overview?sections=pinned%2Cactive%2Clist&limit=50&cursor=next+page",
    expect.any(Object),
  );
});

test("requests session exit through the lifecycle command endpoint", async () => {
  const fetchMock = vi.fn(async () => jsonResponse({}));
  vi.stubGlobal("fetch", fetchMock);

  await terminateSession("session/1");

  expect(fetchMock).toHaveBeenCalledWith(
    "/api/v1/sessions/session%2F1/exit",
    expect.objectContaining({ method: "POST" }),
  );
});

test("requests agent client logout through the authentication endpoint", async () => {
  const auth = {
    state: "unauthenticated" as const,
    checked_at: "2026-11-30T00:00:00.000Z",
    methods: [],
    supports_logout: false,
  };
  const fetchMock = vi.fn(async () => jsonResponse({ auth }));
  vi.stubGlobal("fetch", fetchMock);

  await expect(logoutAgentClient({ client_type: "codex", client_key: "default" })).resolves.toEqual(
    auth,
  );
  expect(fetchMock).toHaveBeenCalledWith(
    "/api/v1/agent-clients/codex/default/auth/logout",
    expect.objectContaining({ method: "POST" }),
  );
});

test("requests a reasoning effort change without treating acceptance as confirmed state", async () => {
  const fetchMock = vi.fn(async () => jsonResponse({ accepted: true }));
  vi.stubGlobal("fetch", fetchMock);

  await expect(setSessionReasoningEffort("session/1", "high")).resolves.toEqual({
    accepted: true,
  });

  expect(fetchMock).toHaveBeenCalledWith(
    "/api/v1/sessions/session%2F1/reasoning-effort",
    expect.objectContaining({
      method: "PATCH",
      body: JSON.stringify({ reasoning_effort: "high" }),
    }),
  );
});

test("loads projected Turn timeline ranges without exposing client-native cursors", async () => {
  const fetchMock = vi.fn(async () =>
    jsonResponse({
      session_id: "session-1",
      direction: "backward",
      items: [],
      next_turn_id: "turn-older",
    }),
  );
  vi.stubGlobal("fetch", fetchMock);

  await getTurnTimeline("session-1", { direction: "backward", turnId: "turn-latest", limit: 3 });

  expect(fetchMock).toHaveBeenCalledWith(
    "/api/v1/sessions/session-1/turns/timeline?direction=backward&turn_id=turn-latest&limit=3",
    expect.any(Object),
  );
});

test("loads topology-aware Turn history and updates with generic Turn identifiers", async () => {
  const fetchMock = vi.fn(async () => jsonResponse({ session_id: "session-1", groups: [] }));
  vi.stubGlobal("fetch", fetchMock);

  await getTurnTreeHistory("session-1", { fromTurnId: "turn-5", limit: 3 });
  await getTurnTreeUpdates("session-1", { fromTurnId: "turn-3" });

  expect(fetchMock).toHaveBeenNthCalledWith(
    1,
    "/api/v1/sessions/session-1/turns/tree/history?from_turn_id=turn-5&limit=3",
    expect.any(Object),
  );
  expect(fetchMock).toHaveBeenNthCalledWith(
    2,
    "/api/v1/sessions/session-1/turns/tree/updates?from_turn_id=turn-3",
    expect.any(Object),
  );
});

test.each([
  new TypeError("Failed to fetch"),
  new DOMException("NetworkError when attempting to fetch resource.", "NetworkError"),
  new Error("net::ERR_NETWORK_CHANGED"),
])(
  "retries transient fetch failures before surfacing chat data errors: %s",
  async (networkError) => {
    vi.useFakeTimers();
    const fetchMock = vi
      .fn()
      .mockRejectedValueOnce(networkError)
      .mockResolvedValueOnce(jsonResponse({ turns: [] }));
    vi.stubGlobal("fetch", fetchMock);

    const request = listTurns("session-1");
    await vi.advanceTimersByTimeAsync(250);

    await expect(request).resolves.toEqual([]);
    expect(fetchMock).toHaveBeenCalledTimes(2);
    expect(fetchMock).toHaveBeenLastCalledWith(
      "/api/v1/sessions/session-1/turns",
      expect.any(Object),
    );
  },
);

test("retries mutating transient fetch failures with the same idempotency key", async () => {
  vi.useFakeTimers();
  const fetchMock = vi
    .fn()
    .mockRejectedValueOnce(new TypeError("Failed to fetch"))
    .mockResolvedValueOnce(
      jsonResponse({
        git_status: { workspace_id: "workspace-1", state: "observed", observed_at: "now" },
      }),
    );
  vi.stubGlobal("fetch", fetchMock);
  vi.stubGlobal("crypto", { randomUUID: () => "idem-1" });

  const request = refreshWorkspaceGitStatus("workspace-1");
  await vi.advanceTimersByTimeAsync(250);

  await expect(request).resolves.toMatchObject({ workspace_id: "workspace-1", state: "observed" });
  expect(fetchMock).toHaveBeenCalledTimes(2);
  const firstHeaders = (fetchMock.mock.calls[0][1] as RequestInit).headers as Headers;
  const secondHeaders = (fetchMock.mock.calls[1][1] as RequestInit).headers as Headers;
  expect(firstHeaders.get("Idempotency-Key")).toBe("idem-1");
  expect(secondHeaders.get("Idempotency-Key")).toBe("idem-1");
});

test("does not retry aborted requests", async () => {
  vi.useFakeTimers();
  const abortError = new DOMException("The operation was aborted.", "AbortError");
  const fetchMock = vi.fn().mockRejectedValueOnce(abortError);
  vi.stubGlobal("fetch", fetchMock);

  const controller = new AbortController();
  await expect(listWorkspaces({ signal: controller.signal })).rejects.toBe(abortError);

  expect(fetchMock).toHaveBeenCalledTimes(1);
});

test("clears the saved token when an API request is unauthorized", async () => {
  token.set("stale-token");
  vi.stubGlobal(
    "fetch",
    vi.fn(
      async () =>
        new Response(
          JSON.stringify({
            data: null,
            error: { code: "authentication_failed", message: "missing or invalid bearer token" },
          }),
          { status: 401 },
        ),
    ),
  );

  await expect(listWorkspaces()).rejects.toMatchObject({
    code: "authentication_failed",
    status: 401,
  });

  expect(localStorage.getItem("pontia.externalApiToken")).toBe("");
});

test("does not retry browser cancellation reported as a TypeError", async () => {
  const failure = new TypeError("signal is aborted without reason");
  const fetch = vi.fn().mockRejectedValue(failure);
  vi.stubGlobal("fetch", fetch);
  await expect(listWorkspaces()).rejects.toBe(failure);
  expect(fetch).toHaveBeenCalledTimes(1);
});

test("preserves a read deadline that expires during retry backoff", async () => {
  const deadline = new AbortController();
  vi.spyOn(AbortSignal, "timeout").mockReturnValue(deadline.signal);
  vi.stubGlobal("fetch", vi.fn().mockRejectedValue(new TypeError("Failed to fetch")));
  const request = listWorkspaces();
  await Promise.resolve();
  const reason = new DOMException("The operation timed out.", "TimeoutError");
  deadline.abort(reason);
  await expect(request).rejects.toBe(reason);
});

test("preserves the deadline when reading the response body rejects with AbortError", async () => {
  const deadline = new AbortController();
  const reason = new DOMException("The operation timed out.", "TimeoutError");
  vi.spyOn(AbortSignal, "timeout").mockReturnValue(deadline.signal);
  vi.stubGlobal(
    "fetch",
    vi.fn().mockResolvedValue({
      text: async () => {
        deadline.abort(reason);
        throw new DOMException("The operation was aborted.", "AbortError");
      },
    }),
  );
  await expect(listWorkspaces()).rejects.toBe(reason);
});

test("bounds Bot and settings reads even when the caller supplies a signal", async () => {
  vi.useFakeTimers();
  vi.spyOn(AbortSignal, "timeout").mockImplementation((ms) => {
    const controller = new AbortController();
    setTimeout(() => controller.abort(new DOMException("Timeout", "TimeoutError")), ms);
    return controller.signal;
  });
  vi.stubGlobal(
    "fetch",
    vi.fn(
      (_url, { signal }) =>
        new Promise((_resolve, reject) => {
          signal.addEventListener("abort", () => reject(signal.reason));
        }),
    ),
  );
  const caller = new AbortController();
  const api = testDevice.api;
  const reads = [
    api.listBots(caller.signal),
    api.getBotMessages("bot", {}, caller.signal),
    api.getBotTopicMessages("bot", "topic", {}, caller.signal),
    api.getSystemSettings(caller.signal),
  ];
  const results = Promise.allSettled(reads);
  await vi.advanceTimersByTimeAsync(15000);
  expect(
    (await results).every(
      (result) => result.status === "rejected" && result.reason.name === "TimeoutError",
    ),
  ).toBe(true);
  expect(caller.signal.aborted).toBe(false);
});

test("Bot management includes archived records without changing the active list and sends bodyless transitions", async () => {
  const fetchMock = vi.fn(async (_path: string, _init?: RequestInit) =>
    jsonResponse({ bots: [], bot: { bot_id: "a" } }),
  );
  vi.stubGlobal("fetch", fetchMock);
  await testDevice.api.listBots();
  await testDevice.api.listBots(undefined, true);
  for (const archived of [true, false])
    expect(await testDevice.api.setBotArchived("a", archived)).toEqual({ bot_id: "a" });
  expect(fetchMock.mock.calls.map(([path]) => path)).toEqual([
    "/api/v1/bots",
    "/api/v1/bots?include_archived=true",
    "/api/v1/bots/a/archive",
    "/api/v1/bots/a/unarchive",
  ]);
  for (const [, init] of fetchMock.mock.calls.slice(2)) {
    expect(init?.method).toBe("POST");
    expect(init?.body).toBeUndefined();
  }
});
