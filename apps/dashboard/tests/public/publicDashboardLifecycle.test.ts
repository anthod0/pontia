import {
  callbackPath,
  callbackUrl,
  captureCallback,
  takeCallback,
} from "../../src/pages/mcp/oauth";
import { cowork } from "../../src/modes/public/cowork/client";
import { connectTeamWs } from "../../src/modes/public/cowork/ws";
import { toast } from "svelte-sonner";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import PublicDashboardHarness from "../components/PublicDashboardHarness.svelte";
import PublicDashboardRouteHarness from "../components/PublicDashboardRouteHarness.svelte";
import { createRemoteAccessFixture } from "./fixtures/remoteConnections";
import { load } from "../../src/routes/[[handle=handle]]/+layout";

let fixture: ReturnType<typeof createRemoteAccessFixture>;
const redirectToSignIn = vi.hoisted(() => vi.fn());
vi.mock("../../src/modes/public/signInRedirect", () => ({ redirectToSignIn }));
vi.mock("../../src/modes/public/remote-access", async () => ({
  ...(await import("../../src/modes/public/remote-access/remoteAccess")),
  deviceListCache: {
    read: () => fixture.remote.deviceListCache.read(),
    save: (listing) => fixture.remote.deviceListCache.save(listing),
  },
  retainSavedConnections: (
    ...args: [string | null, { handle: string; deviceId: string; edgeId: string }[]]
  ) => fixture.remote.retainSavedConnections(...args),
  listPublicDevices: (signal: AbortSignal) => fixture.remote.listPublicDevices(signal),
  createRemoteConnection: (
    device: { handle: string; deviceId: string; edgeId: string },
    userId: string,
    onSignInRequired: () => void,
  ) => fixture.remote.createRemoteConnection(device, userId, onSignInRequired),
}));

afterEach(() => vi.unstubAllGlobals());

beforeEach(() => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => Response.json({ cowork_enabled: true })),
  );
  redirectToSignIn.mockClear();
  fixture = createRemoteAccessFixture();
  window.history.replaceState({}, "", "/office-mac");
});

test("the unscoped Bot entry opens setup for the active device", async () => {
  expect(load({ params: {}, route: { id: "/[[handle=handle]]/bot" } })).toEqual({
    handle: undefined,
  });
  window.history.replaceState({}, "", "/bot");
  const original = fixture.request.getMockImplementation()!;
  fixture.request.mockImplementation(async (handle, path, init) => {
    if (path.endsWith("/bots")) return new Response(JSON.stringify({ data: { bots: [] } }));
    if (path.endsWith("/bots/clients"))
      return new Response(
        JSON.stringify({
          data: { clients: [{ id: "pi", name: "Pi", client_type: "pi", client_key: "default" }] },
        }),
      );
    return original(handle, path, init);
  });
  render(PublicDashboardHarness, { handle: "" });
  await screen.findByLabelText("Model");
  expect(
    screen.getByRole("link", { name: "Set up a workspace and start a Session" }),
  ).toHaveAttribute("href", "/office-mac/chat");
});

test("retries a failed device list request", async () => {
  vi.mocked(fixture.remote.listPublicDevices).mockRejectedValueOnce(new Error("503"));
  render(PublicDashboardHarness, { props: { handle: "" } });
  await fireEvent.click(await screen.findByRole("button", { name: "Retry" }));
  await userEvent.click(await screen.findByRole("button", { name: "Sidebar device" }));
  const devices = await screen.findAllByRole("menuitemradio", { hidden: true });
  expect(devices.map((device) => device.textContent)).toEqual([
    expect.stringContaining("All devices"),
    expect.stringContaining("Office Mac"),
    expect.stringContaining("Travel Laptop"),
  ]);
});

test("cross-device navigation preserves the AppShell and both device connections", async () => {
  const view = render(PublicDashboardHarness, { props: { handle: "office-mac" } });
  await screen.findByText("Dashboard content");
  await waitFor(() => expect(fixture.streams.size).toBe(2));
  const shell = document.querySelector('[data-slot="sidebar-wrapper"]');
  expect(shell).not.toBeNull();
  const firstSignals = [...fixture.signals.values()].flat();
  await view.rerender({ handle: "travel-laptop" });
  await screen.findByText("Dashboard content");
  expect(document.querySelector('[data-slot="sidebar-wrapper"]')).toBe(shell);
  expect(firstSignals.every((signal) => !signal.aborted)).toBe(true);
  expect(fixture.connect).toHaveBeenCalledTimes(2);
  await view.rerender({ handle: "" });
  await screen.findByRole("button", { name: "Sidebar device" });
  expect(document.querySelector('[data-slot="sidebar-wrapper"]')).toBe(shell);
  expect(firstSignals.every((signal) => !signal.aborted)).toBe(true);
});

test("navigation within the same device preserves mounted page state", async () => {
  const view = render(PublicDashboardRouteHarness, { props: { data: { handle: "office-mac" } } });
  const draft = await screen.findByRole("textbox", { name: "Draft" });
  await fireEvent.input(draft, { target: { value: "Unsent message" } });
  await view.rerender({ data: { handle: "office-mac" } });
  expect(screen.getByRole("textbox", { name: "Draft" })).toBe(draft);
  expect(draft).toHaveValue("Unsent message");
  expect(fixture.connect).toHaveBeenCalledTimes(2);
});

test.each([false, true])(
  "a direct offline target can be retried (pending update: %s)",
  async (pending) => {
    if (pending)
      localStorage.setItem("pontia.pendingUpdate:office-mac", JSON.stringify({ target: "1.2.3" }));
    fixture.connect.mockRejectedValueOnce(new Error("handshake failed"));
    render(PublicDashboardHarness, { props: { handle: "office-mac" } });
    const offline = await screen.findByText("Office Mac is offline");
    const retry = within(offline.closest("li")!).getByRole("button", { name: "Retry" });
    await waitFor(() => expect(fixture.streams.has("travel-laptop")).toBe(true));
    const content = screen.getByText("Dashboard content");
    await fireEvent.click(retry);
    await waitFor(() => expect(fixture.streams.has("office-mac")).toBe(true));
    expect(screen.getByText("Dashboard content")).toBe(content);
    await screen.findByText("Dashboard content");
    expect(fixture.signals.get("travel-laptop")).toHaveLength(1);
  },
);

test("pageshow clears the offline warning while the device reconnects automatically", async () => {
  fixture.connect.mockRejectedValueOnce(new Error("handshake failed"));
  render(PublicDashboardHarness, { props: { handle: "office-mac" } });
  const status = () => toast.getActiveToasts().find(({ id }) => id === "connection-status");
  await waitFor(() => expect(status()?.type).toBe("warning"));
  const retry = Promise.withResolvers<ReturnType<typeof fixture.target>>();
  fixture.connect.mockReturnValueOnce(retry.promise);
  await fireEvent(window, new Event("pagehide"));
  await fireEvent(window, new Event("pageshow"));
  expect(status()?.type).not.toBe("warning");
  retry.resolve(fixture.target("office-mac"));
  await waitFor(() => expect(fixture.streams.has("office-mac")).toBe(true));
});

test("an unsuccessful device retry shows progress before reporting that it is still offline", async () => {
  fixture.connect.mockRejectedValueOnce(new Error("handshake failed"));
  render(PublicDashboardHarness, { props: { handle: "office-mac" } });
  const offline = await screen.findByText("Office Mac is offline");
  const retryButton = within(offline.closest("li")!).getByRole("button", { name: "Retry" });
  const retry = Promise.withResolvers<ReturnType<typeof fixture.target>>();
  fixture.connect.mockReturnValueOnce(retry.promise);

  await fireEvent.click(retryButton);
  await waitFor(() =>
    expect(toast.getActiveToasts().find(({ id }) => id === "connection-status")).toMatchObject({
      type: "loading",
      action: undefined,
    }),
  );

  retry.reject(new Error("still offline"));
  await waitFor(() =>
    expect(toast.getActiveToasts().find(({ id }) => id === "connection-status")).toMatchObject({
      type: "warning",
      action: expect.any(Object),
    }),
  );
});

test("unmount cancels pending handshakes and ignores late results", async () => {
  let finish!: () => void;
  fixture.connect.mockImplementationOnce(
    (handle) =>
      new Promise((resolve) => {
        finish = () => resolve(fixture.target(handle));
      }),
  );
  const view = render(PublicDashboardHarness, { props: { handle: "office-mac" } });
  await waitFor(() => expect(fixture.connect).toHaveBeenCalledTimes(2));
  view.unmount();
  finish();
  await Promise.resolve();
  expect([...fixture.signals.values()].flat().every((signal) => signal.aborted)).toBe(true);
  expect(fixture.streams.has("office-mac")).toBe(false);
});

test("network recovery discovers new devices without reconnecting existing ones", async () => {
  render(PublicDashboardHarness, { props: { handle: "office-mac" } });
  await screen.findByText("Dashboard content");
  fixture.listed.push({ handle: "home-server", name: "Home server" });
  await fireEvent(window, new Event("online"));
  await waitFor(() => expect(fixture.streams.has("home-server")).toBe(true));
  expect(fixture.signals.get("office-mac")).toHaveLength(1);
  expect(fixture.signals.get("travel-laptop")).toHaveLength(1);
});

test("central login expiry redirects to sign-in and prevents UI or focus retries", async () => {
  render(PublicDashboardHarness, { props: { handle: "office-mac" } });
  await screen.findByText("Dashboard content");
  fixture.authorizationFailures.get("travel-laptop")!();
  await waitFor(() => expect(redirectToSignIn).toHaveBeenCalledTimes(1));
  expect(redirectToSignIn.mock.calls[0][0]).toContain("https://pontia.dev/login?return_to=");
  expect(screen.getByRole("link", { name: "Sign in" })).toHaveAttribute(
    "href",
    redirectToSignIn.mock.calls[0][0],
  );
  expect(toast.getActiveToasts().map((notice) => notice.id)).not.toContain("connection-status");
  await fireEvent.focus(window);
  expect(fixture.connect).toHaveBeenCalledTimes(2);
  expect([...fixture.signals.values()].flat().every((signal) => signal.aborted)).toBe(true);
});

test.each(["bots", "messages"])("preserves the public device entry for handle %s", (handle) => {
  expect(load({ params: {}, route: { id: "/[[handle=handle]]/" + handle } })).toEqual({
    handle,
    deviceEntry: true,
  });
  expect(load({ params: { handle }, route: { id: "/[[handle=handle]]/messages" } })).toEqual({
    handle,
  });
});

test("waits for the live device list before offering to leave a missing device", async () => {
  const listing = { userId: "user-one", devices: fixture.listed };
  vi.mocked(fixture.remote.deviceListCache.read).mockReturnValue(listing);
  const live = Promise.withResolvers<typeof listing>();
  vi.mocked(fixture.remote.listPublicDevices).mockReturnValueOnce(live.promise);
  window.history.replaceState({}, "", "/missing-device");
  render(PublicDashboardHarness, { handle: "missing-device" });
  await waitFor(() => expect(fixture.connect).toHaveBeenCalled());
  expect(screen.queryByRole("button", { name: /Switch to Office Mac/ })).not.toBeInTheDocument();
  live.resolve(listing);
  expect(await screen.findByRole("button", { name: /Switch to Office Mac/ })).toBeEnabled();
  expect(location.pathname).toBe("/missing-device");
});

vi.mock(import("../../src/modes/public/cowork/client"), async (original) => ({
  ...(await original()),
  cowork: vi.fn(async () => ({ teams: [] })),
}));

vi.mock("../../src/modes/public/cowork/ws", () => ({ connectTeamWs: vi.fn() }));

test("disabled Cowork stays hidden across the sidebar and direct team routes", async () => {
  const permission = Promise.withResolvers<Response>();
  const fetch = vi.mocked(globalThis.fetch).mockReturnValue(permission.promise);
  vi.mocked(cowork).mockClear();
  const view = render(PublicDashboardHarness, { handle: "office-mac" });
  await screen.findByText("Dashboard content");
  expect(fetch).toHaveBeenCalledWith(
    "https://pontia.dev/api/auth/me",
    expect.objectContaining({ credentials: "include" }),
  );
  expect(screen.queryByRole("link", { name: "Team" })).toBeNull();
  permission.resolve(Response.json({ cowork_enabled: false }));
  await view.rerender({ handle: "", routeId: "/teams/join/[code]" });
  await screen.findByText("404");
  expect(screen.queryByText("Dashboard content")).toBeNull();
  await view.rerender({ handle: "office-mac", routeId: "/[[handle=handle]]" });
  await screen.findByText("Dashboard content");
  expect(screen.queryByRole("link", { name: "Team" })).toBeNull();
  expect(cowork).not.toHaveBeenCalled();
  expect(connectTeamWs).not.toHaveBeenCalled();
});

test("a direct Team route waits for a device to explicitly enable Cowork", async () => {
  vi.mocked(cowork).mockClear();
  const pending = Promise.withResolvers<boolean>();
  let laptopEnabled = pending.promise;
  const original = fixture.request.getMockImplementation()!;
  fixture.request.mockImplementation(async (handle, path, init) => {
    if (!path.endsWith("/system/settings")) return original(handle, path, init);
    const enabled = handle === "travel-laptop" && (await laptopEnabled);
    return Response.json({ cowork: { enabled } });
  });

  render(PublicDashboardHarness, { handle: "office-mac", routeId: "/teams" });
  await waitFor(() => expect(fixture.streams.size).toBe(2));
  await screen.findByText("Team is turned off on this device.");
  expect(cowork).not.toHaveBeenCalled();

  pending.resolve(false);
  expect(await screen.findByRole("link", { name: "Open Common settings" })).toHaveAttribute(
    "href",
    "/office-mac/settings/common",
  );
  expect(screen.queryByText("Dashboard content")).toBeNull();

  laptopEnabled = Promise.resolve(true);
  fixture.streams
    .get("travel-laptop")!
    .enqueue(new TextEncoder().encode('data: {"kind":"system_settings_changed"}\n\n'));
  await screen.findByText("Dashboard content");
});

test.each(["/teams", "/teams/join/[code]"])(
  "shows device setup at %s during zero-device onboarding",
  async (routeId) => {
    fixture.listed.length = 0;
    render(PublicDashboardHarness, { handle: "", routeId });
    await screen.findByText("npx @pontia/cli init");
    expect(fixture.connect).not.toHaveBeenCalled();
  },
);

function openMcpCallback() {
  const routeId = "/[[handle=handle]]" + callbackPath;
  expect(load({ params: {}, route: { id: routeId } })).toEqual({ handle: undefined });
  const state = JSON.stringify({
    deviceHandle: "travel-laptop",
    deviceId: "travel-laptop",
    serverId: "tools",
    state: "test",
    newTab: true,
  });
  history.replaceState(
    {},
    "",
    callbackPath + "?state=" + encodeURIComponent(state) + "&code=private",
  );
  captureCallback();
  expect(location.search).toBe("");
  expect(callbackUrl()).toBe(location.origin + callbackPath);
  render(PublicDashboardHarness, { handle: "", routeId });
}

test("MCP callback waits for the original device and consumes the code once", async () => {
  const close = vi.spyOn(window, "close").mockImplementation(() => {});
  openMcpCallback();
  expect(await screen.findByText(/You can close this tab/)).toBeVisible();
  expect(close).toHaveBeenCalledOnce();
  close.mockRestore();
  const callbacks = fixture.request.mock.calls.filter(([, path]) =>
    path.endsWith("/mcp-servers/tools/oauth/callback"),
  );
  expect(callbacks).toHaveLength(1);
  expect(callbacks[0][0]).toBe("travel-laptop");
  expect(JSON.parse(String(callbacks[0][2].body))).toEqual({ state: "test", code: "private" });
  expect(takeCallback()).toBeUndefined();
});

test("MCP callback does not redirect to central sign-in when signed out", async () => {
  vi.mocked(fixture.remote.listPublicDevices).mockRejectedValueOnce(
    new fixture.remote.CloudRequestError("expired", 401),
  );
  openMcpCallback();
  expect(await screen.findByText(/Sign in to Pontia again/)).toBeVisible();
  expect(screen.getByRole("link", { name: "Back to Connect apps" })).toHaveAttribute(
    "href",
    "/travel-laptop/apps",
  );
  expect(redirectToSignIn).not.toHaveBeenCalled();
  expect(fixture.request).not.toHaveBeenCalled();
});

test("MCP callback refuses to send a code to a replacement device with the same handle", async () => {
  fixture.listed[1].deviceId = "replacement";
  openMcpCallback();
  expect(
    await screen.findByText(/Check the connection to the device that started sign-in/),
  ).toBeVisible();
  expect(fixture.request.mock.calls.some(([, path]) => path.endsWith("/oauth/callback"))).toBe(
    false,
  );
});
