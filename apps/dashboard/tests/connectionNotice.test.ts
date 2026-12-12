import { testDevice } from "./deviceFixture";
import { render } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import ConnectionNotice from "./components/ConnectionNoticeHarness.svelte";
import { createLocalHost } from "../src/modes/local/host.svelte";
const { sseStatus } = testDevice.connection;

const toast = vi.hoisted(() => ({
  success: vi.fn(),
  loading: vi.fn(),
  warning: vi.fn(),
  dismiss: vi.fn(),
}));
vi.mock("svelte-sonner", () => ({ toast }));

beforeEach(() => {
  vi.useFakeTimers();
  vi.clearAllMocks();
});

afterEach(() => {
  sseStatus.set("idle");
  vi.useRealTimers();
  vi.restoreAllMocks();
});

test("shows a persistent toast only after the stream stays unhealthy", async () => {
  sseStatus.set("open");
  render(ConnectionNotice, { host: createLocalHost(() => testDevice) });

  sseStatus.set("reconnecting");
  await vi.advanceTimersByTimeAsync(2000);
  sseStatus.set("connecting");
  await vi.advanceTimersByTimeAsync(999);
  expect(toast.warning).not.toHaveBeenCalled();

  await vi.advanceTimersByTimeAsync(1);
  expect(toast.warning).toHaveBeenCalledOnce();
  expect(toast.warning).toHaveBeenCalledWith(
    "Connection lost, reconnecting…",
    expect.objectContaining({ id: "connection-status", duration: Number.POSITIVE_INFINITY }),
  );

  sseStatus.set("open");
  await tick();
  expect(toast.success).toHaveBeenCalledWith(
    expect.any(String),
    expect.objectContaining({ id: "connection-status", duration: 2500 }),
  );
});

test("does not toast for a brief reconnect", async () => {
  sseStatus.set("open");
  render(ConnectionNotice, { host: createLocalHost(() => testDevice) });

  sseStatus.set("reconnecting");
  await vi.advanceTimersByTimeAsync(1500);
  sseStatus.set("open");
  await vi.advanceTimersByTimeAsync(5000);

  expect(toast.warning).not.toHaveBeenCalled();
});

test.each([
  ["local", 400],
  ["public", 400],
] as const)(
  "delays first connection feedback in %s mode and silently clears it on startup",
  async (mode, delay) => {
    sseStatus.set("connecting");
    render(ConnectionNotice, { host: { ...createLocalHost(() => testDevice), mode } });
    await vi.advanceTimersByTimeAsync(delay - 1);
    expect(toast.loading).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(toast.loading).toHaveBeenCalledWith(
      expect.any(String),
      expect.objectContaining({
        id: "connection-status",
        duration: Infinity,
        dismissible: false,
      }),
    );
    sseStatus.set("open");
    await tick();
    expect(toast.success).not.toHaveBeenCalled();
    expect(toast.dismiss).toHaveBeenCalledWith("connection-status");
  },
);

function visibility(state: DocumentVisibilityState) {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue(state);
  document.dispatchEvent(new Event("visibilitychange"));
}

test("hiding cancels a pending loss and recovery remains silent through a brief offline state", async () => {
  sseStatus.set("open");
  render(ConnectionNotice, { host: createLocalHost(() => testDevice) });
  sseStatus.set("reconnecting");
  await vi.advanceTimersByTimeAsync(2000);
  visibility("hidden");
  await vi.advanceTimersByTimeAsync(30000);
  expect(toast.warning).not.toHaveBeenCalled();

  sseStatus.set("error");
  await vi.advanceTimersByTimeAsync(1000);
  visibility("visible");
  await vi.advanceTimersByTimeAsync(4999);
  sseStatus.set("open");
  await vi.advanceTimersByTimeAsync(5000);
  expect(toast.warning).not.toHaveBeenCalled();
  expect(toast.success).not.toHaveBeenCalled();
});

test.each(["error", "reconnecting"] as const)(
  "reports persistent %s five seconds after resume despite repeated events and retries",
  async (status) => {
    sseStatus.set("open");
    render(ConnectionNotice, { host: createLocalHost(() => testDevice) });
    visibility("hidden");
    await tick();
    visibility("visible");
    await vi.advanceTimersByTimeAsync(1000);
    sseStatus.set(status === "error" ? "reconnecting" : "error");
    await vi.advanceTimersByTimeAsync(3000);
    for (const event of ["focus", "pageshow", "online"]) window.dispatchEvent(new Event(event));
    visibility("visible");
    sseStatus.set(status);
    await vi.advanceTimersByTimeAsync(999);
    expect(toast.warning).not.toHaveBeenCalled();

    await vi.advanceTimersByTimeAsync(1);
    expect(toast.warning).toHaveBeenCalledOnce();
    sseStatus.set("open");
    await tick();
    expect(toast.success).toHaveBeenCalledOnce();
  },
);

test("hiding clears a displayed loss without announcing recovery", async () => {
  sseStatus.set("open");
  render(ConnectionNotice, { host: createLocalHost(() => testDevice) });
  sseStatus.set("reconnecting");
  await vi.advanceTimersByTimeAsync(3000);
  expect(toast.warning).toHaveBeenCalledOnce();
  toast.dismiss.mockClear();
  visibility("hidden");
  await tick();
  expect(toast.dismiss).toHaveBeenCalledWith("connection-status");
  visibility("visible");
  sseStatus.set("open");
  await tick();
  expect(toast.success).not.toHaveBeenCalled();
});

test("a retry at the resume deadline cannot restart the foreground delay", async () => {
  sseStatus.set("open");
  render(ConnectionNotice, { host: createLocalHost(() => testDevice) });
  visibility("hidden");
  sseStatus.set("error");
  await tick();
  setTimeout(() => sseStatus.set("reconnecting"), 5000);
  visibility("visible");
  await vi.advanceTimersByTimeAsync(5001);
  expect(toast.warning).toHaveBeenCalledOnce();

  sseStatus.set("open");
  await tick();
  sseStatus.set("reconnecting");
  await vi.advanceTimersByTimeAsync(2999);
  expect(toast.warning).toHaveBeenCalledOnce();
  await vi.advanceTimersByTimeAsync(1);
  expect(toast.warning).toHaveBeenCalledTimes(2);
});
