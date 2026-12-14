import { expect, test, vi } from "vitest";
import { DeviceSystemSettings } from "../src/device/systemSettings.svelte";
import { ApiError } from "../src/api/errors";

test("a disabled device stays disabled across reloads without affecting another device", async () => {
  const api = {
    getSystemSettings: vi.fn().mockResolvedValue({ cowork: { enabled: false } }),
    patchSystemSettings: vi.fn(),
  };
  await new DeviceSystemSettings("first", api).refresh();
  const first = new DeviceSystemSettings("first", api);
  expect(first.ready).toBe(true);
  expect(first.enabled).toBe(false);
  const second = new DeviceSystemSettings("second", api);
  expect(second.ready).toBe(false);
  expect(second.enabled).toBe(false);
  api.getSystemSettings.mockRejectedValue(new ApiError("Not found", "not_found", 404));
  await first.refresh();
  expect(first.unsupported).toBe(true);
  expect(first.enabled).toBe(false);
});

test("a failed toggle keeps the confirmed setting and releases the switch for retry", async () => {
  const patch = Promise.withResolvers<never>();
  const api = {
    getSystemSettings: vi.fn().mockResolvedValue({ cowork: { enabled: true } }),
    patchSystemSettings: vi.fn().mockReturnValue(patch.promise),
  };
  const settings = new DeviceSystemSettings("device", api);
  await settings.refresh();
  const change = settings.setEnabled(false);
  await settings.setEnabled(false);
  expect(api.patchSystemSettings).toHaveBeenCalledTimes(1);
  patch.reject(new Error("Disconnected"));
  await expect(change).rejects.toThrow();
  expect(settings.enabled).toBe(true);
  expect(settings.saving).toBe(false);
});
