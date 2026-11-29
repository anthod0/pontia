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
  ["local", 3000],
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
