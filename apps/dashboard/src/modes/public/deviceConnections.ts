import { pageLifecycle, retryDelay } from "../../services/pageLifecycle";
import { DeviceUpdate } from "./deviceUpdate.svelte";
import { toast } from "svelte-sonner";
import { translate } from "$lib/i18n";
import { get, writable } from "svelte/store";
import type { LocalhostPreviewTarget } from "$lib/localhostPreview";
import { DeviceRuntime } from "../../device/runtime";
import { createApiAccess } from "./apiAccess";
import type { RemoteAccess } from "./remoteAccessLoader.svelte";
type PublicDevice = Awaited<ReturnType<RemoteAccess["listPublicDevices"]>>["devices"][number];

export type DeviceConnectionState = "connecting" | "online" | "offline" | "sign-in-required";
export type ConnectedDevice = PublicDevice & {
  state: DeviceConnectionState;
  retryState?: "retrying" | "failed";
  update: DeviceUpdate;
  runtime: DeviceRuntime | null;
};

type Entry = ConnectedDevice & {
  connection: ReturnType<RemoteAccess["createRemoteConnection"]> | null;
  retryTimer?: ReturnType<typeof setTimeout>;
  attempt: number;
  handshake?: AbortController;
  unsubscribe?: () => void;
  entryLifetime: AbortController;
};

export function createDeviceConnections(remote: RemoteAccess) {
  const devices = writable<ConnectedDevice[]>([]);
  const hasActiveCliSession = writable(false);
  const listConfirmed = writable(false);
  const loading = writable(true);
  const error = writable<string | null>(null);
  const signInRequired = writable(false);
  const entries = new Map<string, Entry>();
  const lifetime = new AbortController();
  let refresh: Promise<void> | null = null;
  let userId: string | null = null;
  let refreshRetryTimer: ReturnType<typeof setTimeout> | undefined;
  let listAttempt = 0;
  let epoch = new AbortController();

  function publish(): void {
    devices.set(
      [...entries.values()].map(
        ({ handle, deviceId, edgeId, name, state, retryState, runtime, update }) => ({
          handle,
          deviceId,
          edgeId,
          name,
          state,
          retryState,
          runtime,
          update,
        }),
      ),
    );
  }

  function pause(entry: Entry): void {
    clearTimeout(entry.retryTimer);
    entry.retryTimer = undefined;
    entry.unsubscribe?.();
    entry.unsubscribe = undefined;
    entry.runtime?.lifecycle.stopDashboardRuntime();
    entry.handshake?.abort();
    entry.connection?.suspend();
    entry.update.disconnect();
  }

  function disconnectTransport(entry: Entry) {
    pause(entry);
    entry.connection?.dispose();
    entry.connection = null;
  }

  function destroyEntry(entry: Entry): void {
    disconnectTransport(entry);
    entry.runtime?.dispose();
    entry.runtime = null;
  }

  function requireSignIn(): void {
    if (get(signInRequired) || lifetime.signal.aborted) return;
    signInRequired.set(true);
    listConfirmed.set(true);
    clearTimeout(refreshRetryTimer);
    remote.retainSavedConnections(null, []);
    lifetime.abort();
    for (const entry of entries.values()) {
      destroyEntry(entry);
      entry.state = "sign-in-required";
    }
    error.set(translate("devices.signInToContinue"));
    loading.set(false);
    publish();
  }

  function offline(entry: Entry): void {
    if (pageLifecycle.suspended) return;
    const manualRetryFailed = entry.retryState === "retrying";
    disconnectTransport(entry);
    entry.state = "offline";
    entry.retryState = manualRetryFailed ? "failed" : undefined;
    entry.retryTimer = setTimeout(
      () => void connect(entry),
      entry.update.pendingTarget ? 2000 : retryDelay(entry.attempt++),
    );

    publish();
  }

  async function openPreview(
    entry: Entry,
    target: LocalhostPreviewTarget,
    signal: AbortSignal,
    frame?: HTMLIFrameElement,
  ) {
    try {
      const submit = await remote.launchLocalhostPreview(
        entry,
        target,
        signal,
        translate("preview.loading"),
        frame,
      );
      if (submit) {
        toast.info(translate("preview.popupBlocked"), {
          duration: 6000,
          action: { label: translate("preview.open"), onClick: submit },
        });
      }
    } catch (failure) {
      if (signal.aborted) return;
      if (failure instanceof remote.CloudRequestError && failure.status === 401) {
        requireSignIn();
        return;
      }
      toast.error(
        translate(
          failure instanceof remote.CloudRequestError && failure.status === 409
            ? "preview.unavailable"
            : "preview.failed",
        ),
        { duration: 6000 },
      );
    }
  }

  async function connect(
    entry: Entry,
    reason: "automatic" | "manual" | "recovery" | "rediscovery" = "automatic",
  ): Promise<void> {
    if (lifetime.signal.aborted || pageLifecycle.suspended || userId === null) return;
    if (reason === "rediscovery" || reason === "manual") disconnectTransport(entry);
    const handshake = (entry.handshake = new AbortController());
    clearTimeout(entry.retryTimer);
    entry.state = "connecting";
    const manualRetry = reason === "manual" || entry.retryState === "retrying";
    entry.retryState = manualRetry ? "retrying" : undefined;
    const connection =
      entry.connection ??
      remote.createRemoteConnection(
        entry,
        userId,
        (failure) => {
          if (entry.connection !== connection) return;
          if (failure instanceof remote.CloudRequestError && failure.status === 401)
            requireSignIn();
          else offline(entry);
        },
        () => {
          if (entry.connection !== connection) return;
          if (reason === "rediscovery" && entry.state === "connecting") offline(entry);
          else void connect(entry, "rediscovery");
        },
        async () => {
          await refreshDevices();
          return get(error) === null && !lifetime.signal.aborted;
        },
      );
    entry.connection = connection;
    const runtime = (entry.runtime ??= new DeviceRuntime(
      connection.storageScope,
      createApiAccess(
        () => entry.connection,
        entry.entryLifetime,
        connection.storageScope,
        (target, frame) => {
          if (entry.connection) void openPreview(entry, target, entry.connection.signal, frame);
          else toast.error(translate("preview.unavailable"));
        },
      ),
      entry.name,
      entry.deviceId,
    ));
    const fetchDevice = (path: string, init: RequestInit) =>
      connection.e2eFetch(path, { ...init, signal: AbortSignal.timeout(15_000) });
    entry.unsubscribe = runtime.connection.sseStatus.subscribe((status) => {
      if (status !== "open") {
        entry.update.confirming = false;
        if (status === "reconnecting") {
          entry.state = "connecting";
          publish();
        }
        return;
      }
      if (!entry.update.pendingTarget || reason === "recovery") entry.update.connected(fetchDevice);
      clearTimeout(entry.retryTimer);
      entry.retryTimer = undefined;
      connection.resume();
      entry.state = "online";

      entry.retryState = undefined;
      entry.attempt = 0;
      publish();
    });
    publish();
    try {
      await connection.connect(AbortSignal.any([handshake.signal, AbortSignal.timeout(12_000)]));
      if (handshake.signal.aborted) return;
      if (entry.update.pendingTarget && reason !== "recovery") entry.update.connected(fetchDevice);
      runtime.lifecycle.startDashboardRuntime(() => offline(entry));
    } catch (failure) {
      if (handshake.signal.aborted) return;
      if (failure instanceof remote.CloudRequestError && failure.status === 401) requireSignIn();
      else offline(entry);
    }
  }

  function reconcile(
    listing: Pick<Awaited<ReturnType<RemoteAccess["listPublicDevices"]>>, "userId" | "devices">,
  ): void {
    if (userId !== listing.userId) {
      for (const entry of entries.values()) destroyEntry(entry);
      entries.clear();
    }
    userId = listing.userId;
    const listed = listing.devices;
    const handles = new Set(listed.map((device) => device.handle));
    for (const [handle, entry] of entries) {
      if (!handles.has(handle)) {
        destroyEntry(entry);
        entries.delete(handle);
      }
    }
    for (const device of listed) {
      const existing = entries.get(device.handle);
      if (existing && existing.deviceId === device.deviceId && existing.edgeId === device.edgeId)
        existing.name = device.name;
      else {
        if (existing) destroyEntry(existing);
        const entry: Entry = {
          ...device,
          update: new DeviceUpdate(device.deviceId),
          state: "connecting",
          runtime: null,
          connection: null,
          attempt: 0,
          entryLifetime: new AbortController(),
        };
        entries.set(device.handle, entry);
        void connect(entry);
      }
    }
    publish();
  }

  function refreshDevices(): Promise<void> {
    if (lifetime.signal.aborted || pageLifecycle.suspended) return Promise.resolve();
    const { signal } = epoch;
    if (refresh) return refresh;
    clearTimeout(refreshRetryTimer);
    loading.set(userId === null);
    refresh = (async () => {
      try {
        const listing = await remote.listPublicDevices(
          AbortSignal.any([signal, lifetime.signal, AbortSignal.timeout(12_000)]),
        );
        if (signal.aborted || lifetime.signal.aborted) return;
        remote.retainSavedConnections(listing.userId, listing.devices);
        remote.deviceListCache.save({ userId: listing.userId, devices: listing.devices });
        reconcile(listing);
        hasActiveCliSession.set(listing.hasActiveCliSession);
        listConfirmed.set(true);
        listAttempt = 0;
        error.set(null);
      } catch (failure) {
        if (signal.aborted || lifetime.signal.aborted) return;
        if (failure instanceof remote.CloudRequestError && failure.status === 401) requireSignIn();
        else {
          error.set(translate("devices.unreachable"));
          refreshRetryTimer = setTimeout(() => void refreshDevices(), retryDelay(listAttempt++));
        }
      } finally {
        if (!signal.aborted) {
          loading.set(false);
          refresh = null;
        }
      }
    })();
    return refresh;
  }

  function retry(handle: string): void {
    const entry = entries.get(handle);
    if (entry && !get(signInRequired)) void connect(entry, "manual");
  }

  const unsubscribe = pageLifecycle.subscribe(() => {
    epoch.abort();
    refresh = null;
    clearTimeout(refreshRetryTimer);
    for (const entry of entries.values()) pause(entry);
    if (pageLifecycle.suspended) return;
    epoch = new AbortController();
    listAttempt = 0;
    for (const entry of entries.values()) {
      entry.attempt = 0;
      void connect(entry, "recovery");
    }
    void refreshDevices();
  });
  lifetime.signal.addEventListener("abort", unsubscribe);

  const cached = remote.deviceListCache.read();
  if (cached) {
    reconcile(cached);
    loading.set(false);
  }

  return {
    devices,
    get userId() {
      return userId;
    },
    hasActiveCliSession,
    listConfirmed,
    loading,
    error,
    signInRequired,
    refreshDevices,
    retry,
    dispose() {
      clearTimeout(refreshRetryTimer);
      lifetime.abort();
      for (const entry of entries.values()) destroyEntry(entry);
      entries.clear();
    },
  };
}
