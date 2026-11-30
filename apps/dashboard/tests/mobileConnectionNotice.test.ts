import { render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { DeviceRuntime } from "../src/device/runtime";
import Toaster from "../src/lib/components/ui/sonner/sonner.svelte";
import { createLocalHost } from "../src/modes/local/host.svelte";
import { testDevice } from "./deviceFixture";
import ConnectionNoticeHarness from "./components/ConnectionNoticeHarness.svelte";

let runtime: DeviceRuntime;
beforeEach(() => {
  vi.useFakeTimers();
  runtime = new DeviceRuntime(crypto.randomUUID(), testDevice.access);
  render(Toaster);
});
afterEach(() => {
  runtime.dispose();
  vi.useRealTimers();
});

const retryButton = () => screen.queryByRole("button", { name: "Retry" });

test("the first connection after opening the page is not reported as lost", async () => {
  runtime.connection.sseStatus.set("connecting");
  render(ConnectionNoticeHarness, { host: createLocalHost(() => runtime) });
  await vi.advanceTimersByTimeAsync(10_000);
  expect(retryButton()).toBeNull();
});

test("a sustained interruption offers retry until the device reconnects", async () => {
  runtime.connection.sseStatus.set("open");
  const host = createLocalHost(() => runtime);
  const retry = vi.spyOn(host, "retryActiveOrRefresh").mockImplementation(() => {});
  render(ConnectionNoticeHarness, { host });
  await vi.advanceTimersByTimeAsync(0);
  runtime.connection.sseStatus.set("reconnecting");
  await vi.advanceTimersByTimeAsync(2999);
  expect(retryButton()).toBeNull();
  await vi.advanceTimersByTimeAsync(1);
  screen.getByRole("button", { name: "Retry" }).click();
  expect(retry).toHaveBeenCalledOnce();
  runtime.connection.sseStatus.set("error");
  await vi.advanceTimersByTimeAsync(60_000);
  expect(retryButton()).toBeInTheDocument();
  runtime.connection.sseStatus.set("open");
  await vi.advanceTimersByTimeAsync(1000);
  expect(retryButton()).toBeNull();
});

test("leaving an offline device dismisses its toast", async () => {
  runtime.connection.sseStatus.set("closed");
  const notice = render(ConnectionNoticeHarness, { host: createLocalHost(() => runtime) });
  await vi.advanceTimersByTimeAsync(1);
  expect(retryButton()).toBeInTheDocument();
  notice.unmount();
  await vi.advanceTimersByTimeAsync(1000);
  expect(retryButton()).toBeNull();
});

test("a local device retry reports progress and a failed result", async () => {
  runtime.connection.sseStatus.set("closed");
  vi.spyOn(runtime.events, "stopEventStream").mockImplementation(() => {});
  vi.spyOn(runtime.events, "startEventStream").mockImplementation(() => {
    runtime.connection.sseStatus.set("connecting");
  });
  const host = createLocalHost(() => runtime);
  render(ConnectionNoticeHarness, { host });
  await vi.advanceTimersByTimeAsync(0);

  screen.getByRole("button", { name: "Retry" }).click();
  await vi.advanceTimersByTimeAsync(0);
  expect(host.activeDevice?.retryState).toBe("retrying");
  expect(retryButton()).toBeNull();

  runtime.connection.sseStatus.set("error");
  await vi.advanceTimersByTimeAsync(0);
  expect(host.activeDevice?.retryState).toBe("failed");
  expect(retryButton()).toBeInTheDocument();

  runtime.connection.sseStatus.set("open");
  await vi.advanceTimersByTimeAsync(0);
  expect(host.activeDevice?.retryState).toBeUndefined();
  expect(retryButton()).toBeNull();
});
