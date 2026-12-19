import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { get } from "svelte/store";
import { createDeviceConnections } from "../../src/modes/public/deviceConnections";
import {
  deviceListCache,
  retainSavedConnections,
} from "../../src/modes/public/remote-access/sessionCache";
import { createRemoteAccessFixture } from "./fixtures/remoteConnections";

let fixture: ReturnType<typeof createRemoteAccessFixture>;
let manager: ReturnType<typeof createDeviceConnections>;
const device = (handle = "office-mac") =>
  get(manager.devices).find((entry) => entry.handle === handle)!;
const settle = () => vi.advanceTimersByTimeAsync(0);

beforeEach(() => {
  vi.useFakeTimers();
  fixture = createRemoteAccessFixture();
  manager = createDeviceConnections(fixture.remote);
});
afterEach(() => {
  manager.dispose();
  vi.restoreAllMocks();
  localStorage.clear();
  vi.useRealTimers();
});

test("connects all devices concurrently and receives independent events", async () => {
  let finish!: () => void;
  fixture.connect.mockImplementationOnce(
    (handle) =>
      new Promise((resolve) => {
        finish = () => resolve(fixture.target(handle));
      }),
  );
  await manager.refreshDevices();
  await settle();
  expect(device().state).toBe("connecting");
  expect(device("travel-laptop").state).toBe("online");
  finish();
  await settle();
  const a = device().runtime!;
  const b = device("travel-laptop").runtime!;
  fixture.event("office-mac", "a-1");
  fixture.event("travel-laptop", "b-1");
  await settle();
  expect(get(a.connection.dashboardStreamCursor)).toBe("a-1");
  expect(get(b.connection.dashboardStreamCursor)).toBe("b-1");
  a.chatDraft.setChatDraft("keep this draft");
  window.dispatchEvent(new Event("focus"));
  await settle();
  expect(device().runtime).toBe(a);
  expect(get(a.chatDraft.chatDraft)).toBe("keep this draft");
  expect(fixture.connect).toHaveBeenCalledTimes(2);
});

test("a connecting device already has the runtime it keeps once online", async () => {
  let finish!: () => void;
  fixture.connect.mockImplementationOnce(
    (handle) =>
      new Promise((resolve) => {
        finish = () => resolve(fixture.target(handle));
      }),
  );
  await manager.refreshDevices();
  await settle();
  const runtime = device().runtime!;
  expect(device().state).toBe("connecting");
  expect(runtime.id).toBe("office-mac");
  finish();
  await settle();
  expect(device().state).toBe("online");
  expect(device().runtime).toBe(runtime);
});

test("a handshake alone is not online until its event stream opens", async () => {
  const original = fixture.request.getMockImplementation()!;
  let open!: () => void;
  fixture.request.mockImplementation((handle, path, init) =>
    path.includes("/events/stream") && handle === "office-mac"
      ? new Promise((resolve) => {
          open = async () => resolve(await original(handle, path, init));
        })
      : original(handle, path, init),
  );
  await manager.refreshDevices();
  await settle();
  expect(device().state).toBe("connecting");
  expect(device("travel-laptop").state).toBe("online");
  open();
  await settle();
  expect(device().state).toBe("online");
});

test("retries a failed device with capped backoff without disturbing its peer", async () => {
  fixture.connect.mockImplementation(async (handle) => {
    if (handle === "office-mac") throw new Error("503");
    return fixture.target(handle);
  });
  await manager.refreshDevices();
  await settle();
  const peer = device("travel-laptop").runtime;
  for (const delay of [500, 1000, 2000, 4000, 8000, 16000, 30000, 30000]) {
    const count = fixture.connect.mock.calls.length;
    await vi.advanceTimersByTimeAsync(delay - 1);
    expect(fixture.connect).toHaveBeenCalledTimes(count);
    await vi.advanceTimersByTimeAsync(1);
    expect(fixture.connect).toHaveBeenCalledTimes(count + 1);
  }
  expect(device("travel-laptop").runtime).toBe(peer);
  expect(fixture.signals.get("travel-laptop")![0].aborted).toBe(false);
});

test.each(["online", "manual"])(
  "%s retries immediately, and a successful stream resets backoff",
  async (action) => {
    fixture.connect.mockRejectedValueOnce(new Error("handshake failed"));
    await manager.refreshDevices();
    await settle();
    expect(device().state).toBe("offline");
    if (action === "online") window.dispatchEvent(new Event("online"));
    else manager.retry("office-mac");
    await settle();
    expect(device().state).toBe("online");
    fixture.connectionFailures.get("office-mac")!(new Error("device unavailable"));
    expect(device().state).toBe("offline");
    const count = fixture.connect.mock.calls.length;
    await vi.advanceTimersByTimeAsync(499);
    expect(fixture.connect).toHaveBeenCalledTimes(count);
    await vi.advanceTimersByTimeAsync(1);
    expect(device().state).toBe("online");
  },
);

test.each(["visibilitychange", "pageshow", "online"])(
  "%s recovers a suspended connection while the Cloud list is pending",
  async (event) => {
    const suspended = Promise.withResolvers<ReturnType<typeof fixture.target>>();
    fixture.connect.mockReturnValueOnce(suspended.promise);
    await manager.refreshDevices();
    await settle();
    const list = vi.mocked(fixture.remote.listPublicDevices);
    const pending = Promise.withResolvers<Awaited<ReturnType<typeof list>>>();
    list.mockReturnValueOnce(pending.promise);
    const peer = device("travel-laptop").runtime;

    if (event !== "online") window.dispatchEvent(new Event("pagehide"));
    if (event === "visibilitychange") {
      vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
      document.dispatchEvent(new Event(event));
    } else window.dispatchEvent(new Event(event));
    await vi.advanceTimersByTimeAsync(1000);
    expect(device().state).toBe("online");
    suspended.reject(new TypeError("old connection failed"));
    await settle();
    expect(device().state).toBe("online");
    expect(device("travel-laptop").runtime).toBe(peer);

    pending.reject(new TypeError("list unavailable"));
    await settle();
    expect(device().state).toBe("online");
  },
);

test.each(["list", "handshake"])(
  "retries a stalled %s without a second resume event",
  async (stage) => {
    vi.spyOn(AbortSignal, "timeout").mockImplementation((ms) => {
      const controller = new AbortController();
      setTimeout(() => controller.abort(new DOMException("Timed out", "TimeoutError")), ms);
      return controller.signal;
    });
    function stalled(signal: AbortSignal): Promise<never> {
      return new Promise((_resolve, reject) => {
        signal.addEventListener("abort", () => reject(signal.reason), { once: true });
      });
    }
    if (stage === "list")
      vi.mocked(fixture.remote.listPublicDevices).mockImplementationOnce((signal) =>
        stalled(signal!),
      );
    else fixture.connect.mockImplementationOnce((_handle, signal) => stalled(signal));
    window.dispatchEvent(new Event("online"));
    await vi.advanceTimersByTimeAsync(12_000);
    if (stage === "list") expect(get(manager.error)).not.toBeNull();
    else expect(device().state).toBe("offline");
    await vi.advanceTimersByTimeAsync(5000);
    expect(device().state).toBe("online");
    expect(get(manager.error)).toBeNull();
  },
);

test("suspends streams and list without disposing transport and retries after online", async () => {
  await manager.refreshDevices();
  await settle();
  const runtime = device().runtime!;
  const list = vi.mocked(fixture.remote.listPublicDevices);
  const old = Promise.withResolvers<Awaited<ReturnType<typeof list>>>();
  list.mockReturnValueOnce(old.promise);
  void manager.refreshDevices();
  const signal = list.mock.calls.at(-1)![0]!;
  window.dispatchEvent(new Event("pagehide"));
  expect(signal.aborted).toBe(true);
  expect(get(runtime.connection.openEpoch)).toBeNull();
  window.dispatchEvent(new Event("pageshow"));
  await settle();
  const epoch = get(runtime.connection.openEpoch)!;
  window.dispatchEvent(new Event("online"));
  await settle();
  old.reject(new fixture.remote.CloudRequestError("expired", 401));
  await settle();
  expect(get(runtime.connection.openEpoch)).toBeGreaterThan(epoch);
  expect(device().runtime).toBe(runtime);
  expect(fixture.signals.get("office-mac")).toHaveLength(1);
  expect(list).toHaveBeenCalledTimes(4);
});

test("recovers when the foreground event stream never receives response headers", async () => {
  await manager.refreshDevices();
  await settle();
  const runtime = device().runtime!;
  const oldTransport = fixture.signals.get("office-mac")![0];
  const request = fixture.request.getMockImplementation()!;
  let stall = true;
  fixture.request.mockImplementation((handle, path, init) => {
    if (handle === "office-mac" && path.includes("/events/stream") && stall) {
      stall = false;
      return new Promise((_resolve, reject) => {
        init.signal!.addEventListener("abort", () => reject(init.signal!.reason), { once: true });
      });
    }
    return request(handle, path, init);
  });
  window.dispatchEvent(new Event("online"));
  await settle();
  expect(get(runtime.connection.sseStatus)).toBe("connecting");
  await vi.advanceTimersByTimeAsync(4500);
  expect(oldTransport.aborted).toBe(false);
  expect(device().runtime).toBe(runtime);
  expect(get(runtime.connection.sseStatus)).toBe("open");
});

test("online bypasses pending backoff", async () => {
  await manager.refreshDevices();
  await settle();
  window.dispatchEvent(new Event("focus"));
  await settle();

  const recovery = Promise.withResolvers<ReturnType<typeof fixture.target>>();
  fixture.connect.mockReturnValueOnce(recovery.promise);
  fixture.connectionFailures.get("office-mac")!(new TypeError("old connection failed"));
  window.dispatchEvent(new Event("online"));
  expect(device()).toMatchObject({ state: "connecting", retryState: undefined });
  recovery.reject(new TypeError("device unreachable"));
  await settle();
  expect(device().state).toBe("offline");
  await vi.advanceTimersByTimeAsync(5000);
  expect(device().state).toBe("online");
});

test("an invalidated route reconnects before reporting the device offline", async () => {
  await manager.refreshDevices();
  await settle();
  const recovery = Promise.withResolvers<ReturnType<typeof fixture.target>>();
  fixture.connect.mockReturnValueOnce(recovery.promise);
  fixture.routeFailures.get("office-mac")!();
  expect(device().state).toBe("connecting");
  recovery.reject(new Error("device unavailable"));
  await settle();
  expect(device().state).toBe("offline");
  expect(device("travel-laptop").state).toBe("online");
});

test("reports a pending manual retry and preserves its failed result", async () => {
  fixture.connect.mockRejectedValueOnce(new Error("handshake failed"));
  await manager.refreshDevices();
  await settle();
  expect(device()).toMatchObject({ state: "offline", retryState: undefined });

  const retry = Promise.withResolvers<ReturnType<typeof fixture.target>>();
  fixture.connect.mockReturnValueOnce(retry.promise);
  manager.retry("office-mac");
  expect(device()).toMatchObject({ state: "connecting", retryState: "retrying" });

  retry.reject(new Error("still offline"));
  await settle();
  expect(device()).toMatchObject({ state: "offline", retryState: "failed" });
});

test("an automatic online retry does not report manual retry feedback", async () => {
  fixture.connect.mockRejectedValueOnce(new Error("handshake failed"));
  await manager.refreshDevices();
  await settle();

  const retry = Promise.withResolvers<ReturnType<typeof fixture.target>>();
  fixture.connect.mockReturnValueOnce(retry.promise);
  window.dispatchEvent(new Event("online"));
  await settle();
  expect(device()).toMatchObject({ state: "connecting", retryState: undefined });

  retry.reject(new Error("still offline"));
  await settle();
  expect(device()).toMatchObject({ state: "offline", retryState: undefined });
});

test("a closed event stream reconnects in place without taking the device offline", async () => {
  await manager.refreshDevices();
  await settle();
  const runtime = device().runtime!;
  const stream = fixture.streams.get("office-mac")!;
  runtime.chatDraft.setChatDraft("keep this draft");
  stream.close();
  await settle();
  expect(device().state).toBe("connecting");
  expect(device().runtime).toBe(runtime);
  await vi.advanceTimersByTimeAsync(1500);
  expect(fixture.streams.get("office-mac")).not.toBe(stream);
  expect(get(runtime.connection.sseStatus)).toBe("open");
  expect(get(runtime.chatDraft.chatDraft)).toBe("keep this draft");
  expect(fixture.connect).toHaveBeenCalledTimes(2);
});

test("refresh adds devices and cancels removed devices, including pending connections and retries", async () => {
  let finish!: () => void;
  fixture.connect
    .mockImplementationOnce(
      (handle) =>
        new Promise((resolve) => {
          finish = () => resolve(fixture.target(handle));
        }),
    )
    .mockRejectedValueOnce(new Error("offline"));
  await manager.refreshDevices();
  await settle();
  const oldSignals = [...fixture.signals.values()].flat();
  fixture.listed.splice(0, 2, {
    handle: "new-device",
    deviceId: "new-device",
    edgeId: "edge-one",
    name: "New device",
  });
  await manager.refreshDevices();
  finish();
  await settle();
  expect(oldSignals.every((signal) => signal.aborted)).toBe(true);
  expect(get(manager.devices).map(({ handle, state }) => [handle, state])).toEqual([
    ["new-device", "online"],
  ]);
  await vi.advanceTimersByTimeAsync(120000);
  expect(fixture.connect).toHaveBeenCalledTimes(3);
});

test.each(["list", "connect", "reauthorize"])(
  "central 401 during %s stops online, pending and offline devices until sign-in",
  async (source) => {
    fixture.listed.push(
      { handle: "pending-device", deviceId: "pending-device", edgeId: "edge-one", name: "Pending" },
      { handle: "offline-device", deviceId: "offline-device", edgeId: "edge-one", name: "Offline" },
    );
    let finish!: () => void;
    fixture.connect.mockImplementation(async (handle) => {
      if (handle === "pending-device")
        return new Promise((resolve) => {
          finish = () => resolve(fixture.target(handle));
        });
      if (handle === "offline-device") throw new Error("offline");
      return fixture.target(handle);
    });
    await manager.refreshDevices();
    await settle();
    const runtimes = get(manager.devices).flatMap(({ runtime }) => (runtime ? [runtime] : []));
    if (source === "list") {
      vi.mocked(fixture.remote.listPublicDevices).mockRejectedValueOnce(
        new fixture.remote.CloudRequestError("unauthorized", 401),
      );
      await manager.refreshDevices();
    } else if (source === "connect") {
      fixture.connect.mockRejectedValueOnce(
        new fixture.remote.CloudRequestError("unauthorized", 401),
      );
      manager.retry("offline-device");
    } else fixture.authorizationFailures.get("office-mac")!();
    await settle();
    expect(get(manager.signInRequired)).toBe(true);
    expect(fixture.remote.retainSavedConnections).toHaveBeenLastCalledWith(null, []);
    expect(get(manager.devices).every(({ state }) => state === "sign-in-required")).toBe(true);
    expect([...fixture.signals.values()].flat().every((signal) => signal.aborted)).toBe(true);
    expect(runtimes.every((runtime) => get(runtime.connection.sseStatus) !== "open")).toBe(true);
    finish();
    const attempts = fixture.connect.mock.calls.length;
    const lists = vi.mocked(fixture.remote.listPublicDevices).mock.calls.length;
    window.dispatchEvent(new Event("focus"));
    manager.retry("offline-device");
    await manager.refreshDevices();
    await vi.advanceTimersByTimeAsync(180000);
    expect(fixture.connect).toHaveBeenCalledTimes(attempts);
    expect(fixture.remote.listPublicDevices).toHaveBeenCalledTimes(lists);
    expect(get(manager.devices).every(({ runtime }) => runtime === null)).toBe(true);
  },
);

test("non-401 list failures preserve established connections and can be retried", async () => {
  await manager.refreshDevices();
  await settle();
  const runtime = device().runtime;
  vi.mocked(fixture.remote.listPublicDevices).mockRejectedValueOnce(
    new fixture.remote.CloudRequestError("unavailable", 503),
  );
  await manager.refreshDevices();
  expect(get(manager.error)).not.toBeNull();
  expect(device().runtime).toBe(runtime);
  await manager.refreshDevices();
  expect(get(manager.error)).toBeNull();
  expect(fixture.connect).toHaveBeenCalledTimes(2);
});

test("failed reauthorization during an ordinary request takes only its device offline and retries", async () => {
  await manager.refreshDevices();
  await settle();
  const peer = device("travel-laptop").runtime;
  const runtime = device().runtime!;
  const streamSignal = runtime.access.apiSignal();
  runtime.chatDraft.chatDraft.set("draft");
  expect(device().state).toBe("online");
  fixture.connectionFailures.get("office-mac")!(new Error("handshake failed"));
  expect(device().state).toBe("offline");
  expect(device().runtime).toBe(runtime);
  expect(streamSignal.aborted).toBe(false);
  await expect(runtime.access.apiFetch("/api/v1/workspaces", {})).rejects.toMatchObject({
    name: "DeviceOfflineError",
  });
  expect(fixture.signals.get("office-mac")![0].aborted).toBe(true);
  expect(device("travel-laptop").runtime).toBe(peer);
  await vi.advanceTimersByTimeAsync(5000);
  expect(device().state).toBe("online");
  expect(fixture.signals.get("travel-laptop")).toHaveLength(1);
  expect(device().runtime).toBe(runtime);
  expect(get(runtime.chatDraft.chatDraft)).toBe("draft");
});

test("a user switch replaces active runtimes even when device handles stay the same", async () => {
  await manager.refreshDevices();
  await settle();
  const previous = device().runtime;
  const signals = [...fixture.signals.values()].flat();
  vi.mocked(fixture.remote.listPublicDevices).mockResolvedValueOnce({
    userId: "user-two",
    hasActiveCliSession: false,
    devices: [...fixture.listed],
  });
  await manager.refreshDevices();
  await settle();
  expect(signals.every((signal) => signal.aborted)).toBe(true);
  expect(device().runtime).not.toBe(previous);
  expect(device().state).toBe("online");
  expect(fixture.remote.retainSavedConnections).toHaveBeenLastCalledWith(
    "user-two",
    fixture.listed,
  );
});

test("reassigning a handle replaces the old device runtime", async () => {
  await manager.refreshDevices();
  await settle();
  const previous = device().runtime;
  const signal = fixture.signals.get("office-mac")![0];
  fixture.listed[0].deviceId = "replacement-device";
  await manager.refreshDevices();
  await settle();
  expect(signal.aborted).toBe(true);
  expect(device().runtime).not.toBe(previous);
  expect(device().deviceId).toBe("replacement-device");
  expect(device().state).toBe("online");
});

test("moving a device to another edge replaces its cached connection and runtime", async () => {
  await manager.refreshDevices();
  await settle();
  const previous = device().runtime;
  const signal = fixture.signals.get("office-mac")![0];
  fixture.listed[0].edgeId = "edge-two";
  await manager.refreshDevices();
  await settle();
  expect(signal.aborted).toBe(true);
  expect(device().runtime).not.toBe(previous);
  expect(device().edgeId).toBe("edge-two");
  expect(device().state).toBe("online");
});

function enablePersistence(): void {
  manager.dispose();
  fixture.remote.deviceListCache = deviceListCache;
  fixture.remote.retainSavedConnections = retainSavedConnections;
  manager = createDeviceConnections(fixture.remote);
}

test("reopening connects cached devices while the background list is pending", async () => {
  enablePersistence();
  await manager.refreshDevices();
  await settle();
  manager.dispose();
  sessionStorage.clear();
  let finish!: (listing: { userId: string; devices: typeof fixture.listed }) => void;
  vi.mocked(fixture.remote.listPublicDevices).mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  manager = createDeviceConnections(fixture.remote);
  const refresh = manager.refreshDevices();
  await settle();
  expect(get(manager.loading)).toBe(false);
  expect(get(manager.listConfirmed)).toBe(false);
  expect(device().state).toBe("online");
  const runtime = device().runtime;
  finish({ userId: "user-one", devices: [{ ...fixture.listed[0], name: "Renamed Mac" }] });
  await refresh;
  expect(device().runtime).toBe(runtime);
  expect(get(manager.devices).map(({ name }) => name)).toEqual(["Renamed Mac"]);
  expect(fixture.signals.get("travel-laptop")!.every((signal) => signal.aborted)).toBe(true);
  expect(get(manager.listConfirmed)).toBe(true);
  expect(deviceListCache.read()?.devices.map(({ name }) => name)).toEqual(["Renamed Mac"]);
});

test("a background Cloud failure preserves cached devices for another visit", async () => {
  enablePersistence();
  await manager.refreshDevices();
  manager.dispose();
  vi.mocked(fixture.remote.listPublicDevices).mockRejectedValueOnce(new Error("offline"));
  manager = createDeviceConnections(fixture.remote);
  await manager.refreshDevices();
  await settle();
  expect(device().state).toBe("online");
  expect(get(manager.error)).not.toBeNull();
  expect(deviceListCache.read()?.devices).toEqual(fixture.listed);
});

test.each(["list", "connection"])(
  "401 from %s clears the cached list before reopening",
  async (source) => {
    enablePersistence();
    await manager.refreshDevices();
    await settle();
    const unauthorized = new fixture.remote.CloudRequestError("unauthorized", 401);
    if (source === "list") {
      vi.mocked(fixture.remote.listPublicDevices).mockRejectedValueOnce(unauthorized);
      await manager.refreshDevices();
    } else fixture.connectionFailures.get("office-mac")!(unauthorized);
    expect(deviceListCache.read()).toBeNull();
    manager.dispose();
    manager = createDeviceConnections(fixture.remote);
    expect(get(manager.devices)).toEqual([]);
    expect(get(manager.loading)).toBe(true);
  },
);

test("background user changes replace cached connections and the saved list", async () => {
  enablePersistence();
  await manager.refreshDevices();
  manager.dispose();
  manager = createDeviceConnections(fixture.remote);
  await settle();
  const previous = device().runtime;
  const signals = [...fixture.signals.values()].flat();
  vi.mocked(fixture.remote.listPublicDevices).mockResolvedValueOnce({
    userId: "user-two",
    hasActiveCliSession: false,
    devices: [...fixture.listed],
  });
  await manager.refreshDevices();
  await settle();
  expect(signals.every((signal) => signal.aborted)).toBe(true);
  expect(device().runtime).not.toBe(previous);
  expect(deviceListCache.read()?.userId).toBe("user-two");
});

test.each(["broken json", JSON.stringify({ version: 1, userId: "user-one", devices: [{}] })])(
  "invalid list cache falls back to discovery",
  async (serialized) => {
    localStorage.setItem("pontia.remote-device-list", serialized);
    enablePersistence();
    expect(get(manager.devices)).toEqual([]);
    await manager.refreshDevices();
    await settle();
    expect(device().state).toBe("online");
    expect(deviceListCache.read()?.devices).toEqual(fixture.listed);
  },
);

test("unavailable browser storage does not prevent device discovery", async () => {
  vi.spyOn(window, "localStorage", "get").mockImplementation(() => {
    throw new DOMException("disabled", "SecurityError");
  });
  enablePersistence();
  await manager.refreshDevices();
  await settle();
  expect(device().state).toBe("online");
  expect(get(manager.error)).toBeNull();
});

test("device discovery retries transient failures with capped backoff and resets after success", async () => {
  const list = vi.mocked(fixture.remote.listPublicDevices);
  list.mockRejectedValue(new Error("offline"));
  await manager.refreshDevices();
  for (const delay of [500, 1000, 2000, 4000, 8000, 16000, 30000, 30000]) {
    const attempts = list.mock.calls.length;
    await vi.advanceTimersByTimeAsync(delay - 1);
    expect(list).toHaveBeenCalledTimes(attempts);
    await vi.advanceTimersByTimeAsync(1);
    expect(list).toHaveBeenCalledTimes(attempts + 1);
  }
  list.mockResolvedValue({ userId: "user-one", devices: fixture.listed });
  await vi.advanceTimersByTimeAsync(60000);
  expect(get(manager.error)).toBeNull();
  expect(device().state).toBe("online");
  const attempts = list.mock.calls.length;
  await vi.advanceTimersByTimeAsync(60000);
  expect(list).toHaveBeenCalledTimes(attempts);
  list.mockRejectedValueOnce(new Error("offline"));
  await manager.refreshDevices();
  await vi.advanceTimersByTimeAsync(5000);
  expect(get(manager.error)).toBeNull();
  expect(list).toHaveBeenCalledTimes(attempts + 2);
});

test.each(["dispose", "unauthorized"])(
  "%s cancels pending device discovery retries",
  async (reason) => {
    const list = vi.mocked(fixture.remote.listPublicDevices);
    list.mockRejectedValueOnce(new Error("offline"));
    await manager.refreshDevices();
    if (reason === "dispose") manager.dispose();
    else {
      list.mockRejectedValueOnce(new fixture.remote.CloudRequestError("unauthorized", 401));
      await manager.refreshDevices();
      expect(get(manager.signInRequired)).toBe(true);
    }
    const attempts = list.mock.calls.length;
    await vi.advanceTimersByTimeAsync(180000);
    expect(list).toHaveBeenCalledTimes(attempts);
  },
);

test.each([401, 409, 503])(
  "reports a preview request failure (%s) on its own device",
  async (status) => {
    const { toast } = await import("svelte-sonner");
    const { translate } = await import("../../src/lib/i18n");
    const showError = vi.spyOn(toast, "error");
    vi.mocked(fixture.remote.launchLocalhostPreview).mockRejectedValueOnce(
      new fixture.remote.CloudRequestError("failed", status),
    );
    await manager.refreshDevices();
    await settle();
    device().runtime!.access.openLocalhostPreview!({
      rawHref: "http://localhost",
      port: 80,
      redirect: "/",
    });
    await settle();
    if (status === 401) expect(get(manager.signInRequired)).toBe(true);
    else
      expect(showError).toHaveBeenCalledWith(
        translate(status === 409 ? "preview.unavailable" : "preview.failed"),
        { duration: 6000 },
      );
  },
);

test("reads device versions at stream open and rechecks after reconnection", async () => {
  const original = fixture.request.getMockImplementation()!;
  let version = "1.2.0";
  fixture.request.mockImplementation(async (handle, path, init) =>
    path === "/api/v1/system/version"
      ? Response.json({ version, can_self_update: false })
      : original(handle, path, init),
  );
  await manager.refreshDevices();
  await settle();
  expect(device().update.version).toBe("1.2.0");
  version = "1.3.0";
  window.dispatchEvent(new Event("focus"));
  await settle();
  expect(device().update.version).toBe("1.2.0");
  fixture.streams.get("office-mac")!.close();
  await vi.advanceTimersByTimeAsync(1500);
  expect(device().update.version).toBe("1.3.0");
  expect(device("travel-laptop").update.version).toBe("1.2.0");
});

test.each([
  ["succeeded", null, "succeeded"],
  ["failed", "Verification failed", "failed"],
  ["failed", "Restart failed; restored the previous binaries", "rolledBack"],
] as const)(
  "resumes a detached update after reload and reports %s (%s)",
  async (status, error, expected) => {
    const original = fixture.request.getMockImplementation()!;
    let operation:
      | { operation_id: string; status: string; target_version: string; error: string | null }
      | undefined;
    const target = "1.2.3";
    fixture.request.mockImplementation(async (handle, path, init) => {
      if (handle !== "office-mac") return original(handle, path, init);
      if (path === "/api/v1/system/version")
        return Response.json({
          version: operation?.status === "succeeded" ? target : "0.0.1",
          can_self_update: true,
          update_operation: operation,
        });
      if (path === "/api/v1/system/update" && init.method === "POST") {
        operation = {
          operation_id: "example-id",
          status: "running",
          target_version: target,
          error: null,
        };
        return Response.json({ operation }, { status: 202 });
      }
      if (path === "/api/v1/system/update/example-id") return Response.json({ operation });
      return original(handle, path, init);
    });
    await manager.refreshDevices();
    await settle();
    await Promise.all([device().update.start(), device().update.start()]);
    expect(device().update.pendingTarget).toBe(target);
    manager.dispose();
    manager = createDeviceConnections(fixture.remote);
    fixture.connect.mockRejectedValueOnce(new Error("device restarting"));
    await manager.refreshDevices();
    await settle();
    expect(device().state).toBe("offline");
    expect(device().update.pendingTarget).toBe(target);
    await vi.advanceTimersByTimeAsync(2000);
    expect(device().state).toBe("online");
    expect(device().update.pendingTarget).toBe(target);
    operation = { ...operation!, status, error };
    await vi.advanceTimersByTimeAsync(2000);
    expect(device().update.result?.status).toBe(expected);
    expect(device().update.pendingTarget).toBeNull();
    expect(device().update.version).toBe(status === "succeeded" ? target : "0.0.1");
    expect(
      fixture.request.mock.calls.filter(([, path]) => path === "/api/v1/system/update"),
    ).toHaveLength(1);
    expect(
      fixture.request.mock.calls.some(([, path]) => path === "/api/v1/system/update/example-id"),
    ).toBe(true);
  },
);

test("adopts an update started elsewhere without submitting another request", async () => {
  const original = fixture.request.getMockImplementation()!;
  fixture.request.mockImplementation(async (handle, path, init) =>
    path === "/api/v1/system/version"
      ? Response.json({
          version: "0.0.1",
          can_self_update: true,
          update_operation: {
            operation_id: "remote-id",
            status: "running",
            target_version: "1.0.0",
          },
        })
      : original(handle, path, init),
  );
  await manager.refreshDevices();
  await settle();
  expect(device().update.pendingTarget).toBe("1.0.0");
  await device().update.start();
  expect(fixture.request.mock.calls.some(([, path]) => path === "/api/v1/system/update")).toBe(
    false,
  );
});

test.each(["stream", "transport"])(
  "recovers the update result while the event stream is unavailable after a %s interruption",
  async (interruption) => {
    const original = fixture.request.getMockImplementation()!;
    let interrupted = false;
    const operation = {
      operation_id: "update-id",
      target_version: "1.2.3",
      status: "running",
      phase: "preparing",
    };
    fixture.request.mockImplementation(async (handle, path, init) => {
      if (handle !== "office-mac") return original(handle, path, init);
      if (interrupted && path.includes("/events/stream"))
        return new Response(null, { status: 503 });
      if (path === "/api/v1/system/version")
        return Response.json({
          version: interrupted ? "1.2.3" : "0.0.1",
          update_operation: operation,
        });
      if (path === "/api/v1/system/update/update-id") return Response.json({ operation });
      return original(handle, path, init);
    });
    await manager.refreshDevices();
    await settle();
    expect(device().update.pendingTarget).toBe("1.2.3");
    expect(device().update.phase).toBe("preparing");
    interrupted = true;
    if (interruption === "stream") fixture.streams.get("office-mac")!.close();
    else fixture.connectionFailures.get("office-mac")!(new Error("daemon restarted"));
    operation.phase = "maintaining_clients";
    await vi.advanceTimersByTimeAsync(2000);
    expect(device().update.phase).toBe("maintaining_clients");
    operation.status = "succeeded";
    await vi.advanceTimersByTimeAsync(2000);
    expect(get(device().runtime!.connection.sseStatus)).not.toBe("open");
    expect(device().update.result?.status).toBe("succeeded");
    expect(device().update.pendingTarget).toBeNull();
  },
);

test("a burst of foreground events refreshes the device list once", async () => {
  await manager.refreshDevices();
  await settle();
  vi.mocked(fixture.remote.listPublicDevices).mockClear();
  window.dispatchEvent(new Event("pageshow"));
  await vi.advanceTimersByTimeAsync(150);
  window.dispatchEvent(new Event("focus"));
  await vi.advanceTimersByTimeAsync(150);
  window.dispatchEvent(new Event("online"));
  await settle();
  expect(fixture.remote.listPublicDevices).toHaveBeenCalledOnce();
});
