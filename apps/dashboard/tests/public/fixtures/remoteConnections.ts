import { vi } from "vitest";
import * as cloud from "../../../src/modes/public/remote-access/remoteAccess";
import type { RemoteAccess } from "../../../src/modes/public/remoteAccessLoader.svelte";

export function createRemoteAccessFixture() {
  const listed = [
    { handle: "office-mac", deviceId: "office-mac", edgeId: "edge-one", name: "Office Mac" },
    {
      handle: "travel-laptop",
      deviceId: "travel-laptop",
      edgeId: "edge-one",
      name: "Travel Laptop",
    },
  ];
  const streams = new Map<string, ReadableStreamDefaultController<Uint8Array>>();
  const signals = new Map<string, AbortSignal[]>();
  const connectionFailures = new Map<string, (error: unknown) => void>();
  const routeFailures = new Map<string, () => void>();
  const authorizationFailures = new Map<string, () => void>();
  const target = (handle: string) => ({
    handle,
    deviceId: handle,
    edgeApiOrigin: "https://edge.example.com",
  });
  const connect = vi.fn(async (handle: string, _signal: AbortSignal) => target(handle));
  const request = vi.fn(async (handle: string, path: string, init: RequestInit) => {
    if (path.includes("/events/stream")) {
      return new Response(
        new ReadableStream<Uint8Array>({
          start(controller) {
            streams.set(handle, controller);
            init.signal!.addEventListener("abort", () => controller.error(init.signal!.reason), {
              once: true,
            });
          },
        }),
      );
    }
    if (path.endsWith("/system/settings")) return Response.json({ cowork: { enabled: true } });
    if (path.endsWith("/schedules")) return Response.json({ data: [] });
    if (path.endsWith("/topics?filter=open"))
      return Response.json({ data: { topics: [], next_before: null } });
    const data = path.endsWith("/workspaces")
      ? { workspaces: [] }
      : { active: [], pinned: [], list: [], next_cursor: null };
    return new Response(JSON.stringify({ data }));
  });
  const remote: RemoteAccess = {
    ...cloud,
    launchLocalhostPreview: vi.fn(),
    retainSavedConnections: vi.fn(),
    deviceListCache: { read: vi.fn(() => null), save: vi.fn() },
    listPublicDevices: vi.fn(async (_signal?: AbortSignal) => ({
      userId: "user-one",
      hasActiveCliSession: false,
      devices: [...listed],
    })),
    createRemoteConnection({ handle }, _userId, onConnectionFailure, onRouteInvalidated) {
      const controller = new AbortController();
      signals.set(handle, [...(signals.get(handle) ?? []), controller.signal]);
      routeFailures.set(handle, () => onRouteInvalidated?.());
      connectionFailures.set(handle, (error) => onConnectionFailure?.(error));
      authorizationFailures.set(handle, () =>
        onConnectionFailure?.(new cloud.CloudRequestError("unauthorized", 401)),
      );
      return {
        connect: (signal) =>
          connect(
            handle,
            signal ? AbortSignal.any([controller.signal, signal]) : controller.signal,
          ),
        suspend: vi.fn(),
        resume: vi.fn(),
        storageScope: handle,
        signal: controller.signal,
        e2eFetch: (path, init = {}) => {
          controller.signal.throwIfAborted();
          return request(handle, path, init);
        },
        dispose: () => controller.abort(),
      };
    },
  };
  function event(handle: string, cursor: string) {
    streams.get(handle)!.enqueue(
      new TextEncoder().encode(
        `id: ${cursor}\ndata: ${JSON.stringify({
          kind: "session_event",
          id: cursor,
          occurred_at: "now",
          event: { session_id: "same", type: "session.updated", payload: {} },
        })}\n\n`,
      ),
    );
  }
  return {
    remote,
    listed,
    streams,
    signals,
    routeFailures,
    authorizationFailures,
    connectionFailures,
    connect,
    request,
    target,
    event,
  };
}
