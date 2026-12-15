import { isAbortError } from "../api/errors";
import { get } from "svelte/store";

import type { DashboardStreamEvent } from "../api/types";

import { createDashboardRefreshScheduler } from "./dashboardRefreshScheduler";
import { isAuthenticationFailure } from "../api/client";
import type { DeviceRuntime } from "../device/runtime";

// The Dashboard sends an SSE keepalive every 15 seconds while idle.
const STREAM_IDLE_TIMEOUT_MS = 45_000;
const RECOVERY_HEAD_TIMEOUT_MS = 4000;

type DashboardEventListener = (event: DashboardStreamEvent) => void;
export function createEvents(device: DeviceRuntime) {
  const API_BASE = "/api/v1";

  const dashboardEventListeners = new Set<DashboardEventListener>();

  function subscribeDashboardEvents(listener: DashboardEventListener): () => void {
    dashboardEventListeners.add(listener);
    return () => dashboardEventListeners.delete(listener);
  }

  const refreshScheduler = createDashboardRefreshScheduler({
    getSelectedSessionId: () => get(device.sessions.selectedSessionId),
    refreshSession: (sessionId) =>
      device.sessions.loadSessionDetail(sessionId, { showLoading: false }),
  });

  let controller: AbortController | null = null;

  let reconnectTimer: ReturnType<typeof setTimeout> | null = null;

  let generation = 0;

  let started = false;

  let onDisconnected: (() => void) | undefined;

  let lifecycleListenersAttached = false;

  let lastRecovery = -Infinity;

  function clearReconnectTimer(): void {
    if (reconnectTimer) {
      clearTimeout(reconnectTimer);
      reconnectTimer = null;
    }
  }

  function attachLifecycleListeners(): void {
    if (lifecycleListenersAttached || typeof window === "undefined") return;
    document.addEventListener("visibilitychange", handleVisibilityChange);
    window.addEventListener("online", handleLifecycleReconnect);
    window.addEventListener("pageshow", handleLifecycleReconnect);
    lifecycleListenersAttached = true;
  }

  function detachLifecycleListeners(): void {
    if (!lifecycleListenersAttached || typeof window === "undefined") return;
    document.removeEventListener("visibilitychange", handleVisibilityChange);
    window.removeEventListener("online", handleLifecycleReconnect);
    window.removeEventListener("pageshow", handleLifecycleReconnect);
    lifecycleListenersAttached = false;
  }

  function handleVisibilityChange(): void {
    if (document.visibilityState === "visible") handleLifecycleReconnect();
  }

  function handleLifecycleReconnect(): void {
    if (!started || Date.now() - lastRecovery < 1000) return;
    lastRecovery = Date.now();
    forceReconnect();
  }

  function forceReconnect(probe = true): void {
    if (!started) return;
    const nextGeneration = ++generation;
    clearReconnectTimer();
    const previousController = controller;
    controller = null;
    previousController?.abort();
    device.connection.reconnectCount.update((count) => count + 1);
    device.connection.sseStatus.set("reconnecting");
    void connect(nextGeneration, probe);
  }

  function stopEventStream(): void {
    generation += 1;
    started = false;
    lastRecovery = -Infinity;
    detachLifecycleListeners();
    clearReconnectTimer();
    controller?.abort();
    controller = null;
    device.connection.streamedSessionId.set(null);
    refreshScheduler.reset();
    device.connection.sseStatus.set("closed");
  }

  function startEventStream(disconnected?: () => void, recovering = false): void {
    if (started) return;
    started = true;
    onDisconnected = disconnected;
    device.connection.reconnectCount.set(0);
    device.connection.lastConnectionError.set(null);
    device.connection.streamedSessionId.set("dashboard");
    if (recovering) lastRecovery = Date.now();
    attachLifecycleListeners();
    void connect(generation, recovering);
  }

  async function connect(streamGeneration: number, probe = false): Promise<void> {
    if (!started || streamGeneration !== generation) return;
    const headers = new Headers();
    if (!device.access.applyApiAuthentication(headers)) {
      device.connection.sseStatus.set("idle");
      device.connection.lastConnectionError.set(device.access.apiStreamUnavailableMessage);
      started = false;
      detachLifecycleListeners();
      device.connection.streamedSessionId.set(null);
      return;
    }

    const localController = new AbortController();
    controller = localController;
    device.connection.sseStatus.set(
      get(device.connection.reconnectCount) > 0 ? "reconnecting" : "connecting",
    );
    device.connection.lastConnectionError.set(null);

    let idleTimer: ReturnType<typeof setTimeout>;
    function armIdleTimeout(): void {
      if (localController.signal.aborted) return;
      clearTimeout(idleTimer);
      idleTimer = setTimeout(() => {
        // A stalled public stream request can be waiting on a shared transport handshake.
        if (onDisconnected && get(device.connection.sseStatus) !== "open") onDisconnected();
        else forceReconnect();
      }, STREAM_IDLE_TIMEOUT_MS);
    }
    const clearIdleTimeout = () => clearTimeout(idleTimer);
    localController.signal.addEventListener("abort", clearIdleTimeout, { once: true });
    if (probe) idleTimer = setTimeout(() => forceReconnect(false), RECOVERY_HEAD_TIMEOUT_MS);
    else armIdleTimeout();
    void device.systemSettings.refresh(localController.signal);
    try {
      const after = get(device.connection.dashboardStreamCursor);
      const query = after ? `?after=${encodeURIComponent(after)}` : "";
      const response = await device.access.apiFetch(
        device.access.apiUrl(`${API_BASE}/dashboard/events/stream${query}`),
        {
          headers,
          credentials: device.access.apiCredentials,
          signal: device.access.apiSignal(localController.signal),
        },
      );

      if (localController.signal.aborted || streamGeneration !== generation || !started) return;

      clearIdleTimeout();
      if (!response.ok || !response.body) {
        if (isAuthenticationFailure(response.status)) {
          device.access.handleApiAuthenticationFailure();
          stopEventStream();
          onDisconnected?.();
          return;
        }
        if (after && (response.status === 409 || response.status === 410)) {
          device.connection.dashboardStreamCursor.set(null);
          await device.snapshotRefresh.refreshDashboardSnapshot({ reason: "sse_fallback" });
        }
        throw new Error(`Dashboard event stream failed: ${response.status} ${response.statusText}`);
      }

      armIdleTimeout();
      device.connection.reconnectCount.set(0);
      device.connection.sseStatus.set("open");
      void device.snapshotRefresh.refreshDashboardSnapshot({ reason: "sse_open" });
      await readSse(response.body, armIdleTimeout, (event, cursor) => {
        if (streamGeneration === generation) handleDashboardEvent(event, cursor);
      });

      if (streamGeneration === generation && started) scheduleReconnect(streamGeneration);
    } catch (error) {
      if (localController.signal.aborted || streamGeneration !== generation) return;
      if (!isAbortError(error)) {
        device.connection.lastConnectionError.set(
          error instanceof Error ? error.message : String(error),
        );
        device.connection.sseStatus.set("error");
      }
      scheduleReconnect(streamGeneration);
    } finally {
      clearIdleTimeout();
      localController.signal.removeEventListener("abort", clearIdleTimeout);
    }
  }

  function scheduleReconnect(streamGeneration: number): void {
    if (!started || streamGeneration !== generation) return;
    device.connection.reconnectCount.update((count) => count + 1);
    const attempt = get(device.connection.reconnectCount);
    const delay = Math.min(1000 + attempt * 500, 5000);
    device.connection.sseStatus.set("reconnecting");
    clearReconnectTimer();
    reconnectTimer = setTimeout(() => connect(streamGeneration, attempt === 1), delay);
  }

  async function readSse(
    body: ReadableStream<Uint8Array>,
    onActivity: () => void,
    onEvent: (event: DashboardStreamEvent, id: string | null) => void,
  ): Promise<void> {
    const reader = body.getReader();
    const decoder = new TextDecoder();
    let buffer = "";

    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      onActivity();
      buffer += decoder.decode(value, { stream: true });
      let boundary = buffer.search(/\r?\n\r?\n/);
      while (boundary !== -1) {
        const frame = buffer.slice(0, boundary);
        buffer = buffer.slice(buffer[boundary] === "\r" ? boundary + 4 : boundary + 2);
        parseFrame(frame, onEvent);
        boundary = buffer.search(/\r?\n\r?\n/);
      }
    }
  }

  function parseFrame(
    frame: string,
    onEvent: (event: DashboardStreamEvent, id: string | null) => void,
  ): void {
    const dataLines: string[] = [];
    let id: string | null = null;
    for (const line of frame.split(/\r?\n/)) {
      if (line.startsWith("id:")) id = line.slice(3).trimStart();
      if (line.startsWith("data:")) dataLines.push(line.slice(5).trimStart());
    }
    if (!dataLines.length) return;
    try {
      onEvent(JSON.parse(dataLines.join("\n")) as DashboardStreamEvent, id);
    } catch (error) {
      device.connection.lastConnectionError.set(
        error instanceof Error ? error.message : String(error),
      );
    }
  }

  function handleDashboardEvent(streamEvent: DashboardStreamEvent, cursor: string | null): void {
    if (streamEvent.kind === "system_settings_changed")
      void device.systemSettings.refresh(controller?.signal);
    if (cursor) device.connection.dashboardStreamCursor.set(cursor);
    void device.invalidation.invalidateQueriesForDashboardEvent(streamEvent);
    refreshScheduler.handleEvent(streamEvent);
    for (const listener of dashboardEventListeners) listener(streamEvent);
  }
  return { subscribeDashboardEvents, stopEventStream, startEventStream };
}
