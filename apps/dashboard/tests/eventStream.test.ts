import { testDevice } from "./deviceFixture";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { get } from "svelte/store";
import { token } from "../src/stores/auth";
const { dashboardStreamCursor, lastConnectionError } = testDevice.connection;
const { startEventStream, stopEventStream, subscribeDashboardEvents } = testDevice.events;
import type { DashboardStreamEvent } from "../src/api/types";

const refreshDashboardSnapshotMock = vi.hoisted(() => vi.fn(async () => {}));
const initialVisibilityState = document.visibilityState;

function createAbortableStreamFetch(signals: AbortSignal[] = []) {
  return vi.fn(async (_input: RequestInfo | URL, init?: RequestInit) => {
    const signal = init?.signal as AbortSignal;
    signals.push(signal);
    return new Response(
      new ReadableStream<Uint8Array>({
        start(streamController) {
          signal.addEventListener(
            "abort",
            () => streamController.error(new DOMException("Aborted", "AbortError")),
            { once: true },
          );
        },
      }),
      { status: 200 },
    );
  });
}

vi.mock("../src/services/dashboardSnapshotRefresh", async (importOriginal) => {
  const original = await importOriginal();
  const mocked = {
    refreshDashboardSnapshot: refreshDashboardSnapshotMock,
  };
  return {
    ...original,
    ...mocked,
    createSnapshotRefresh: (device) => ({ ...original.createSnapshotRefresh(device), ...mocked }),
  };
});

beforeEach(() => {
  vi.spyOn(testDevice.workspaceQueries, "fetchWorkspaces").mockResolvedValue([]);
  vi.spyOn(testDevice.api, "getSystemSettings").mockResolvedValue({ cowork: { enabled: true } });
});

afterEach(() => {
  vi.restoreAllMocks();
  stopEventStream();
  vi.useRealTimers();
  vi.unstubAllGlobals();
  refreshDashboardSnapshotMock.mockClear();
  dashboardStreamCursor.set(null);
  token.set("");
  Object.defineProperty(document, "visibilityState", {
    configurable: true,
    value: initialVisibilityState,
  });
});

test("clears the saved token when the SSE endpoint is unauthorized", async () => {
  token.set("stale-token");
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => new Response("unauthorized", { status: 401, statusText: "Unauthorized" })),
  );

  startEventStream();

  await waitFor(() => expect(localStorage.getItem("pontia.externalApiToken")).toBe(""));
});

test("reconnects the dashboard event stream with the saved cursor", async () => {
  vi.useFakeTimers();
  const firstEvent: DashboardStreamEvent = {
    kind: "session_event",
    id: "row-1",
    occurred_at: "2026-05-14T00:00:00Z",
    event: {
      event_id: "evt-1",
      session_id: "sess-new",
      turn_id: null,
      source: "agent_adapter",
      type: "session.created",
      payload: { source: "test" },
      time: "2026-05-14T00:00:00Z",
    },
  };
  const secondEvent = {
    ...firstEvent,
    id: "row-2",
    event: { ...firstEvent.event, event_id: "evt-2" },
  } satisfies DashboardStreamEvent;
  const bodies = [firstEvent, secondEvent].map(
    (event, index) =>
      new ReadableStream<Uint8Array>({
        start(controller) {
          controller.enqueue(
            new TextEncoder().encode(`id: cursor-${index + 1}\ndata: ${JSON.stringify(event)}\n\n`),
          );
          controller.close();
        },
      }),
  );
  const fetchMock = vi.fn(async () => new Response(bodies.shift() ?? null, { status: 200 }));
  vi.stubGlobal("fetch", fetchMock);
  token.set("secret-token");

  startEventStream();

  await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(1));
  await vi.waitFor(() => expect(get(dashboardStreamCursor)).toBe("cursor-1"));
  await vi.advanceTimersByTimeAsync(1500);

  await vi.waitFor(() => {
    const streamUrls = fetchMock.mock.calls
      .map((call) => String(call[0]))
      .filter((url) => url.includes("/dashboard/events/stream"));
    expect(streamUrls.length).toBeGreaterThanOrEqual(2);
    expect(streamUrls[1]).toBe("/api/v1/dashboard/events/stream?after=cursor-1");
  });
});

test("visible recovery aborts the old stream and reconnects with the saved cursor", async () => {
  const signals: AbortSignal[] = [];
  const fetchMock = createAbortableStreamFetch(signals);
  vi.stubGlobal("fetch", fetchMock);
  dashboardStreamCursor.set("session:4");
  token.set("secret-token");

  startEventStream();
  await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(1));

  Object.defineProperty(document, "visibilityState", { configurable: true, value: "visible" });
  stopEventStream();
  startEventStream();

  await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(2));
  expect(signals[0].aborted).toBe(true);
  expect(String(fetchMock.mock.calls[1][0])).toBe(
    "/api/v1/dashboard/events/stream?after=session%3A4",
  );
  expect(get(dashboardStreamCursor)).toBe("session:4");
});

test("SSE keepalives keep a quiet stream open, and silence reconnects from its cursor", async () => {
  vi.useFakeTimers();
  const signals: AbortSignal[] = [];
  let stream!: ReadableStreamDefaultController<Uint8Array>;
  const fetchMock = createAbortableStreamFetch(signals);
  fetchMock.mockImplementationOnce(async (_input, init) => {
    signals.push(init!.signal!);
    return new Response(
      new ReadableStream<Uint8Array>({
        start(controller) {
          stream = controller;
        },
      }),
    );
  });
  vi.stubGlobal("fetch", fetchMock);
  dashboardStreamCursor.set("session:4");
  token.set("secret-token");
  startEventStream();
  await vi.advanceTimersByTimeAsync(0);

  for (let i = 0; i < 4; i++) {
    await vi.advanceTimersByTimeAsync(15_000);
    stream.enqueue(new TextEncoder().encode(": keepalive\n\n"));
  }
  await vi.advanceTimersByTimeAsync(44_999);
  expect(signals[0].aborted).toBe(false);
  await vi.advanceTimersByTimeAsync(1);
  expect(signals[0].aborted).toBe(true);
  expect(fetchMock.mock.calls[1][0]).toBe("/api/v1/dashboard/events/stream?after=session%3A4");
  expect(get(testDevice.connection.sseStatus)).toBe("open");
  stream.close();
});

test("an aborted stale stream cannot schedule another reconnect", async () => {
  vi.useFakeTimers();
  const fetchMock = createAbortableStreamFetch();
  vi.stubGlobal("fetch", fetchMock);
  token.set("secret-token");

  startEventStream();
  await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(1));
  Object.defineProperty(document, "visibilityState", { configurable: true, value: "visible" });
  stopEventStream();
  startEventStream();
  await vi.runAllTicks();
  await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(2));

  await vi.advanceTimersByTimeAsync(10_000);

  expect(fetchMock).toHaveBeenCalledTimes(2);
});

test("leaves browser recovery to the host", async () => {
  const signals: AbortSignal[] = [];
  const fetchMock = createAbortableStreamFetch(signals);
  vi.stubGlobal("fetch", fetchMock);
  token.set("secret-token");

  startEventStream();
  await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(1));
  Object.defineProperty(document, "visibilityState", { configurable: true, value: "visible" });

  document.dispatchEvent(new Event("visibilitychange"));
  window.dispatchEvent(new Event("online"));
  window.dispatchEvent(new Event("pageshow"));

  await vi.waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(1));
  expect(signals.filter((signal) => !signal.aborted)).toHaveLength(1);
});

test("refreshes the dashboard snapshot when the first SSE connection opens", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(
      async () => new Response(new ReadableStream<Uint8Array>({ start() {} }), { status: 200 }),
    ),
  );
  token.set("secret-token");

  startEventStream();

  await vi.waitFor(() => expect(fetch).toHaveBeenCalledTimes(1));
  await vi.waitFor(() =>
    expect(refreshDashboardSnapshotMock).toHaveBeenCalledWith(expect.any(AbortSignal)),
  );
});

test.each([409, 410])(
  "defers the dashboard snapshot until open when cursor replay is rejected with %s",
  async (status) => {
    dashboardStreamCursor.set("stale-cursor");
    const fetchMock = vi.fn(
      async () => new Response("cursor invalid", { status, statusText: "Cursor rejected" }),
    );
    vi.stubGlobal("fetch", fetchMock);
    token.set("secret-token");

    startEventStream();

    await vi.waitFor(() => expect(get(dashboardStreamCursor)).toBeNull());
    expect(refreshDashboardSnapshotMock).not.toHaveBeenCalled();
  },
);

test.each([
  [
    "server failure",
    async () => new Response("unavailable", { status: 503, statusText: "Unavailable" }),
  ],
  [
    "network failure",
    async () => {
      throw new TypeError("Failed to fetch");
    },
  ],
])(
  "retains the cursor without a snapshot fallback after %s",
  async (_name, fetchImplementation) => {
    dashboardStreamCursor.set("session:4");
    vi.stubGlobal("fetch", vi.fn(fetchImplementation));
    token.set("secret-token");

    startEventStream();

    await vi.waitFor(() => expect(get(lastConnectionError)).not.toBeNull());
    expect(fetch).toHaveBeenCalledTimes(1);
    expect(get(dashboardStreamCursor)).toBe("session:4");
    expect(refreshDashboardSnapshotMock).not.toHaveBeenCalled();
  },
);

test("notifies dashboard event subscribers when an SSE session event arrives", async () => {
  const event: DashboardStreamEvent = {
    kind: "session_event",
    id: "row-1",
    occurred_at: "2026-05-14T00:00:00Z",
    event: {
      event_id: "evt-1",
      session_id: "sess-new",
      turn_id: null,
      source: "agent_adapter",
      type: "session.created",
      payload: { source: "test" },
      time: "2026-05-14T00:00:00Z",
    },
  };
  const body = new ReadableStream<Uint8Array>({
    start(controller) {
      controller.enqueue(
        new TextEncoder().encode(`id: cursor-1\ndata: ${JSON.stringify(event)}\n\n`),
      );
      controller.close();
    },
  });
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => new Response(body, { status: 200 })),
  );
  token.set("secret-token");

  const listener = vi.fn();
  const unsubscribe = subscribeDashboardEvents(listener);
  startEventStream();

  await waitFor(() => expect(listener).toHaveBeenCalledWith(event));
  unsubscribe();
});

test("reconnects after transport cancellation without publishing a connection error", async () => {
  vi.useFakeTimers();
  token.set("secret-token");
  const fetch = createAbortableStreamFetch().mockRejectedValueOnce(
    new TypeError("signal is aborted without reason"),
  );
  vi.stubGlobal("fetch", fetch);
  startEventStream();
  await vi.waitFor(() => expect(get(testDevice.connection.sseStatus)).toBe("reconnecting"));
  expect(get(lastConnectionError)).toBeNull();
  await vi.advanceTimersByTimeAsync(1500);
  expect(get(testDevice.connection.sseStatus)).toBe("open");
  expect(fetch).toHaveBeenCalledTimes(2);
});

test("retries stalled recovery headers once and resets backoff on open", async () => {
  vi.useFakeTimers();
  const signals: AbortSignal[] = [];
  const fetchMock = createAbortableStreamFetch(signals);
  vi.stubGlobal("fetch", fetchMock);
  token.set("secret-token");
  startEventStream();
  await vi.advanceTimersByTimeAsync(0);
  fetchMock.mockImplementationOnce(
    (_url, init) =>
      new Promise((_resolve, reject) => {
        const signal = init!.signal!;
        signals.push(signal);
        signal.addEventListener("abort", () => reject(signal.reason));
      }),
  );
  stopEventStream();
  startEventStream();
  await vi.advanceTimersByTimeAsync(300);
  window.dispatchEvent(new Event("pageshow"));
  await vi.advanceTimersByTimeAsync(3699);
  expect(signals).toHaveLength(2);
  await vi.advanceTimersByTimeAsync(1);
  expect(signals[1].aborted).toBe(true);
  await vi.advanceTimersByTimeAsync(500);
  expect(signals).toHaveLength(3);
  expect(get(testDevice.connection.reconnectCount)).toBe(0);
  await vi.advanceTimersByTimeAsync(44_999);
  expect(signals[2].aborted).toBe(false);
  await vi.advanceTimersByTimeAsync(1);
  expect(signals[2].aborted).toBe(true);
});

test("keeps subsequent header waits bounded at eight seconds", async () => {
  vi.useFakeTimers();
  const fetchMock = vi.fn(
    (_url, init) =>
      new Promise((_resolve, reject) => {
        init.signal.addEventListener("abort", () => reject(init.signal.reason));
      }),
  );
  vi.stubGlobal("fetch", fetchMock);
  token.set("secret-token");
  startEventStream();
  await vi.advanceTimersByTimeAsync(4500);
  expect(fetchMock).toHaveBeenCalledTimes(2);
  await vi.advanceTimersByTimeAsync(7999);
  expect(fetchMock.mock.calls[1][1].signal.aborted).toBe(false);
  await vi.advanceTimersByTimeAsync(1);
  expect(fetchMock.mock.calls[1][1].signal.aborted).toBe(true);
  await vi.advanceTimersByTimeAsync(1000);
  expect(fetchMock).toHaveBeenCalledTimes(3);
  expect(refreshDashboardSnapshotMock).not.toHaveBeenCalled();
});
