import { flushSync } from "svelte";
import { afterEach, expect, test, vi } from "vitest";
import { SidebarLayout } from "../src/shell/desktop/sidebarLayout.svelte";
import type { HostDevice } from "../src/device/hostContext";

const studio: HostDevice = {
  id: "studio",
  handle: "studio",
  name: "Studio",
  state: "online",
  runtime: null,
};
const laptop: HostDevice = { ...studio, id: "laptop", handle: "laptop", name: "Laptop" };
const nas: HostDevice = {
  ...studio,
  id: "nas-box",
  handle: "nas-box",
  name: "NAS",
  state: "offline",
};

const cleanups: Array<() => void> = [];
function reopen(host: ConstructorParameters<typeof SidebarLayout>[0]) {
  let layout!: SidebarLayout;
  cleanups.push(
    $effect.root(() => {
      layout = new SidebarLayout(host);
    }),
  );
  return layout;
}
afterEach(() => {
  for (const stop of cleanups.splice(0)) stop();
});

function setup() {
  const host = $state({
    mode: "public" as "public" | "local",
    devices: [studio, laptop, nas],
    activeDevice: studio,
    get canSwitchDevice() {
      return this.devices.length > 1;
    },
    selectDevice: vi.fn(),
  });
  return { host, layout: reopen(host) };
}
afterEach(() => localStorage.removeItem("pontia.sidebarDeviceLayout"));

test("remembers the layout across reloads, applying it only to multiple public devices", () => {
  const { layout, host } = setup();
  expect(layout.multi).toBe(false);
  layout.select(null);
  expect(host.selectDevice).not.toHaveBeenCalled();
  const restored = reopen(host);
  expect(restored.multi).toBe(true);
  host.devices = [studio];
  expect(restored.multi).toBe(false);
  host.devices = [studio, laptop];
  expect(restored.multi).toBe(true);
  host.mode = "local";
  expect(restored.multi).toBe(false);
});
test("choosing the page device exits without navigating, and another device exits and navigates", () => {
  const { layout, host } = setup();
  layout.select(null);
  layout.select(studio.handle);
  expect(host.selectDevice).not.toHaveBeenCalled();
  expect(layout.multi).toBe(false);
  layout.select(null);
  layout.select(laptop.handle);
  expect(host.selectDevice).toHaveBeenCalledWith("laptop");
  expect(layout.multi).toBe(false);
});
test("session browsing can diverge, follows cross-device navigation and resets on removal or reload", () => {
  const { layout, host } = setup();
  layout.select(null);
  layout.selectSessions(nas.handle);
  expect(layout.sessionDevice?.state).toBe("offline");
  host.devices = [...host.devices];
  expect(layout.sessionDevice?.handle).toBe(nas.handle);
  expect(host.activeDevice.handle).toBe(studio.handle);
  expect(reopen(host).sessionDevice?.handle).toBe(studio.handle);
  host.activeDevice = laptop;
  expect(layout.sessionDevice?.handle).toBe(laptop.handle);
  layout.selectSessions(studio.handle);
  host.devices = [nas, laptop];
  flushSync();
  host.devices = [studio, nas, laptop];
  expect(layout.sessionDevice?.handle).toBe(laptop.handle);
});
