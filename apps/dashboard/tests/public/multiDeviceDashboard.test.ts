import { afterNavigate } from "$app/navigation";
import { tick } from "svelte";
import { installVisualViewportCssVars } from "$lib/visualViewport";
import type { Bot } from "../../src/api/types";
import { writeCachedBotTimeline, removeCachedBotTimeline } from "$lib/botTimelineCache";
import * as shellMode from "$lib/hooks/shellMode.svelte";
import { scopedKey } from "$lib/storage";
import PublicDashboardHarness from "../components/PublicDashboardHarness.svelte";
import { toast } from "svelte-sonner";
import { File } from "node:buffer";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, onTestFinished, test, vi } from "vitest";
import MultiDeviceDashboardHarness from "../components/MultiDeviceDashboardHarness.svelte";
import { createRemoteAccessFixture } from "./fixtures/remoteConnections";
import { loadUploadRecords, removeUploadRecord } from "../../src/lib/uploads/records";

let fixture: ReturnType<typeof createRemoteAccessFixture>;
vi.mock("$app/state", async (importOriginal) => {
  const original = await importOriginal<typeof import("$app/state")>();
  return {
    ...original,
    page: Object.create(original.page, {
      state: { get: () => window.history.state ?? {} },
      url: { get: () => new URL(window.location.href) },
    }),
  };
});
const goto = vi.hoisted(() =>
  vi.fn(async (url: string, options: { replaceState?: boolean; state?: App.PageState } = {}) => {
    const method = options.replaceState ? "replaceState" : "pushState";
    window.history[method](options.state ?? {}, "", url);
  }),
);
vi.mock("$app/navigation", () => ({ goto, afterNavigate: vi.fn() }));
const getCoworkEnabled = vi.hoisted(() => vi.fn(async () => true));
const redirectToSignIn = vi.hoisted(() => vi.fn());
vi.mock("../../src/modes/public/signInRedirect", () => ({ redirectToSignIn }));
vi.mock("../../src/modes/public/remote-access", async () => ({
  ...(await import("../../src/modes/public/remote-access/remoteAccess")),
  getCoworkEnabled,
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
    onFailure: (error: unknown) => void,
  ) => fixture.remote.createRemoteConnection(device, userId, onFailure),
}));

const workspace = (id: string) => ({
  availability: { status: "available", root_id: "projects", path: id },
  workspace_id: id,
  name: id,
  canonical_path: `/repo/${id}`,
  display_path: `/repo/${id}`,
  state: "active",
  metadata: {},
  created_at: "now",
  updated_at: "now",
  last_used_at: null,
});
const session = (handle: string, id = "same") => ({
  session_id: id,
  title: `${handle} chat`,
  handle: id,
  client_type: "pi",
  state: "idle",
  workspace_id: "shared",
  capabilities: {},
  metadata: {},
  created_at: "now",
  updated_at: "now",
});
const response = (data: unknown) => new Response(JSON.stringify({ data }));

const botFixture = (id: string, name: string): Bot => ({
  bot_id: id,
  name,
  avatar_shape: "classic",
  avatar_color: "blue",
  client_type: "pi",
  client_key: "default",
  model: "test",
  description: null,
  reasoning_effort: null,
});
const emptyBotConversation = (bot: ReturnType<typeof botFixture>) =>
  response({
    bot,
    entries: [],
    next_before: null,
    open_todo_count: 0,
    main_open_todo_count: 0,
    file_link_session: null,
    notice_session_id: null,
    generation_notice: null,
    status: { kind: "idle" },
  });

beforeEach(async () => {
  redirectToSignIn.mockClear();
  for (const handle of ["office-mac", "travel-laptop"]) {
    for (const record of await loadUploadRecords(handle, "new:shared"))
      await removeUploadRecord(record);
  }
  Element.prototype.hasPointerCapture = () => false;
  Element.prototype.releasePointerCapture = () => {};
  localStorage.clear();
  sessionStorage.clear();
  goto.mockClear();
  window.history.replaceState({}, "", "/");
  fixture = createRemoteAccessFixture();
  const baseRequest = fixture.request.getMockImplementation()!;
  fixture.request.mockImplementation(async (handle, path, init) => {
    const url = new URL(path, "http://device");
    if (url.pathname.endsWith("/bots/clients")) return response({ clients: [] });
    if (url.pathname.endsWith("/bots")) return response({ bots: [] });
    if (url.pathname.endsWith("/workspaces"))
      return response({ workspaces: [workspace("shared"), workspace("other")] });
    if (url.pathname.endsWith("/sessions/overview")) {
      const sessions = url.searchParams.get("workspace_id") === "other" ? [] : [session(handle)];
      return new Response(
        JSON.stringify({
          groups: {
            pinned: { sessions: [] },
            active: { sessions: [session(handle)] },
            list: { sessions, next_cursor: null },
          },
        }),
      );
    }
    if (url.pathname.endsWith("/session-creation-options"))
      return response({
        options: [
          {
            id: handle,
            name: `${handle} agent`,
            client_type: handle === "office-mac" ? "pi" : "codex",
            client_key: "default",
            version: null,
            metadata: { device_option: handle },
          },
        ],
      });
    if (url.pathname.endsWith("/sessions") && init.method === "POST")
      return response({ session: session(handle, "created"), initial_turn: null });
    if (url.pathname.endsWith("/sessions/same/pin") && init.method === "POST")
      return response({ session: session(handle) });
    if (url.pathname.includes("/uploads/"))
      return response({
        upload: {
          upload_id: "file",
          name: "report.txt",
          size: 3,
          sha256: "a".repeat(64),
          offset: 3,
          completed: true,
          path: `/${handle}/report.txt`,
          created_at: "now",
        },
      });
    const sessionRead = url.pathname.match(/\/sessions\/(same|last-[\w-]+)$/);
    if (sessionRead) return response({ session: session(handle, sessionRead[1]) });
    if (url.pathname.endsWith("/sessions/created"))
      return response({ session: session(handle, "created"), turns: [] });
    if (url.pathname.includes("/turns/timeline"))
      return response({ items: [], groups: [], has_more: false });
    if (url.pathname.endsWith("/turns")) return response({ turns: [] });
    if (url.pathname.endsWith("/queue")) return response({ messages: [] });
    if (url.pathname.endsWith("/events")) return response({ events: [] });
    return baseRequest(handle, path, init);
  });
});

const sidebar = () => within(document.querySelector<HTMLElement>('[data-slot="sidebar-inner"]')!);

async function chooseSidebarDevice(name: string, label = "Sidebar device") {
  await userEvent.click(screen.getByRole("button", { name: label }));
  const items = await screen.findAllByRole("menuitemradio", { hidden: true });
  await userEvent.click(items.find((item) => item.textContent?.includes(name))!);
  document.body.style.pointerEvents = "";
}

test("sidebar device switcher scopes the session list, actions, filters, and highlighting", async () => {
  window.history.replaceState({}, "", "/office-mac/chat/same");
  render(MultiDeviceDashboardHarness);
  expect(await screen.findByRole("button", { name: "Sidebar device" })).toHaveTextContent(
    "Office Mac",
  );
  const officeChat = await sidebar().findByRole("button", { name: "office-mac chat" });
  expect(officeChat).toHaveAttribute("data-active", "true");
  expect(sidebar().queryByRole("button", { name: "travel-laptop chat" })).not.toBeInTheDocument();
  await userEvent.click(
    screen.getByRole("button", { name: "Open session actions for office-mac chat" }),
  );
  await userEvent.click(await screen.findByText("Pin", { exact: true }));
  await waitFor(() =>
    expect(
      fixture.request.mock.calls.some(
        ([handle, path, init]) =>
          handle === "office-mac" && path.endsWith("/sessions/same/pin") && init.method === "POST",
      ),
    ).toBe(true),
  );
  document.body.style.pointerEvents = "";
  await userEvent.click(screen.getByRole("button", { name: "Filter sessions" }));
  await userEvent.click(await screen.findByText("other", { exact: true }));
  await waitFor(() =>
    expect(sidebar().queryByRole("button", { name: "office-mac chat" })).not.toBeInTheDocument(),
  );
  document.body.style.pointerEvents = "";

  await chooseSidebarDevice("Travel Laptop");
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop"));
  const travelChat = await sidebar().findByRole("button", { name: "travel-laptop chat" });
  expect(travelChat).not.toHaveAttribute("data-active");
  await userEvent.click(travelChat);
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop/chat/same"));
  expect(travelChat).toHaveAttribute("data-active", "true");
  await userEvent.click(screen.getByRole("button", { name: "Open all sessions" }));
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop/sessions"));
  expect(fixture.connect).toHaveBeenCalledTimes(2);
});

test("all-device sessions can browse another device and open its chat without leaving the layout", async () => {
  window.history.replaceState({}, "", "/office-mac/chat/same");
  render(MultiDeviceDashboardHarness);
  await sidebar().findByRole("button", { name: "office-mac chat" });
  await chooseSidebarDevice("All devices");
  await userEvent.click(
    await sidebar().findByRole("button", { name: "Session device: Office Mac" }),
  );
  const items = await screen.findAllByRole("menuitemradio", { hidden: true });
  await userEvent.click(items.find((item) => item.textContent?.includes("Travel Laptop"))!);
  document.body.style.pointerEvents = "";
  const target = await sidebar().findByRole("button", { name: "travel-laptop chat" });
  expect(location.pathname).toBe("/office-mac/chat/same");
  await userEvent.click(target);
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop/chat/same"));
  expect(
    await sidebar().findByRole("button", { name: "Session device: Travel Laptop" }),
  ).toBeInTheDocument();
  expect(sidebar().queryByRole("button", { name: /^Switch back to/ })).toBeNull();
  cleanup();
  render(MultiDeviceDashboardHarness);
  expect(await sidebar().findByRole("button", { name: "All devices" })).toBeInTheDocument();
});

test("a cold Bot group loads, retries failure and shows rows before summaries resolve", async () => {
  const request = fixture.request.getMockImplementation()!;
  const first = Promise.withResolvers<Response>();
  const bot = botFixture("travel", "Travel Bot");
  let attempts = 0;
  fixture.request.mockImplementation(async (handle, path, init) => {
    if (handle === "travel-laptop" && path.endsWith("/bots")) {
      attempts++;
      if (attempts === 1) return first.promise;
      if (attempts === 2) return response({ bots: [bot] });
      return new Promise<Response>(() => {});
    }
    if (path.includes("/bots/travel/messages?")) return new Promise<Response>(() => {});
    return request(handle, path, init);
  });
  window.history.replaceState({}, "", "/office-mac/chat/same");
  localStorage.setItem("pontia.sidebarDeviceLayout", "multi");
  render(MultiDeviceDashboardHarness);
  const group = within(await sidebar().findByRole("region", { name: "Travel Laptop" }));
  await waitFor(() => expect(attempts).toBe(1));
  expect(group.getByRole("status")).toBeInTheDocument();
  expect(await sidebar().findByText("No Bots yet", { exact: false })).toBeInTheDocument();
  first.resolve(new Response("error", { status: 500 }));
  await group.findByText("Could not load Bots");
  await userEvent.click(group.getByRole("button", { name: "Retry" }));
  await group.findByRole("link", { name: "Travel Bot" });
  expect(group.queryByRole("status")).toBeNull();

  await chooseSidebarDevice("Office Mac", "All devices");
  expect(sidebar().queryByText("Travel Bot")).toBeNull();
  await chooseSidebarDevice("All devices");
  await waitFor(() => expect(attempts).toBe(3));
  expect(sidebar().getByRole("link", { name: "Travel Bot" })).toBeInTheDocument();
});

test.each([false, true])(
  "keeps cached Bot rows through offline and reconnect (mobile=%s)",
  async (mobile) => {
    const shell = vi.spyOn(shellMode, "isMobileShell").mockReturnValue(mobile);
    onTestFinished(() => shell.mockRestore());
    const request = fixture.request.getMockImplementation()!;
    const bot = botFixture("travel", "Travel Bot");
    let attempts = 0;
    fixture.request.mockImplementation(async (handle, path, init) => {
      if (handle === "travel-laptop" && path.endsWith("/bots"))
        return ++attempts === 1 ? response({ bots: [bot] }) : new Promise<Response>(() => {});
      if (path.includes("/bots/travel/messages?")) return emptyBotConversation(bot);
      return request(handle, path, init);
    });
    window.history.replaceState(
      {},
      "",
      mobile ? "/office-mac/bots?view=list" : "/office-mac/chat/same",
    );
    localStorage.setItem("pontia.sidebarDeviceLayout", "multi");
    localStorage.setItem("pontia.mobileAllDevices", "true");
    render(MultiDeviceDashboardHarness);
    const group = within(await screen.findByRole("region", { name: "Travel Laptop" }));
    const online = () => group.findByRole(mobile ? "button" : "link", { name: "Travel Bot" });
    await online();
    fixture.connectionFailures.get("travel-laptop")!(new Error("offline"));
    const retry = await group.findByRole("button", { name: "Retry connection" });
    expect(group.getByRole("button", { name: "Travel Bot" })).toBeEnabled();
    const reconnect = Promise.withResolvers<ReturnType<typeof fixture.target>>();
    fixture.connect.mockReturnValueOnce(reconnect.promise);
    await userEvent.click(retry);
    await group.findByText(/Connecting/);
    expect(group.getByRole("button", { name: "Travel Bot" })).toBeEnabled();
    reconnect.resolve(fixture.target("travel-laptop"));
    await waitFor(() => expect(attempts).toBeGreaterThan(1));
    expect(await online()).toBeEnabled();
  },
);

test.each([
  { mobile: true, reconnecting: false },
  { mobile: true, reconnecting: true },
  { mobile: false, reconnecting: false },
  { mobile: false, reconnecting: true },
])(
  "opens cached Bot messages across devices (mobile=$mobile, reconnecting=$reconnecting)",
  async ({ mobile, reconnecting }) => {
    const viewport = vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(640);
    onTestFinished(() => viewport.mockRestore());
    const height = vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(56);
    onTestFinished(() => height.mockRestore());
    const shell = vi.spyOn(shellMode, "isMobileShell").mockReturnValue(mobile);
    onTestFinished(() => shell.mockRestore());
    const bot = botFixture("travel", "Travel Bot");
    const deviceId = "travel-laptop";
    await writeCachedBotTimeline({
      deviceId,
      botId: bot.bot_id,
      bot,
      fileLinkSession: null,
      entries: [
        {
          id: "saved",
          kind: "bot_reply",
          status: "normal",
          created_at: "2026-10-01T01:00:00Z",
          content: "Saved reply",
        },
      ],
    });
    onTestFinished(() => removeCachedBotTimeline(deviceId, bot.bot_id));
    const request = fixture.request.getMockImplementation()!;
    fixture.request.mockImplementation(async (handle, path, init) => {
      if (handle === deviceId && path.endsWith("/bots")) return response({ bots: [bot] });
      if (path.includes("/bots/travel/messages?")) return new Promise<Response>(() => {});
      return request(handle, path, init);
    });
    window.history.replaceState(
      {},
      "",
      mobile ? "/office-mac/bots?view=list" : "/office-mac/chat/same",
    );
    localStorage.setItem("pontia.sidebarDeviceLayout", "multi");
    localStorage.setItem("pontia.mobileAllDevices", "true");
    render(MultiDeviceDashboardHarness);
    const group = within(await screen.findByRole("region", { name: "Travel Laptop" }));
    await group.findByText("Travel Bot");
    fixture.connectionFailures.get(deviceId)!(new Error("offline"));
    const retry = await group.findByRole("button", { name: "Retry connection" });
    if (reconnecting) {
      fixture.request.mockImplementation(() => new Promise<Response>(() => {}));
      fixture.connect.mockReturnValueOnce(new Promise(() => {}));
      await userEvent.click(retry);
      await group.findByText(/Connecting/);
    }
    await userEvent.click(group.getByRole("button", { name: "Travel Bot" }));
    expect(location.pathname).toBe("/travel-laptop/bots/travel");
    expect(await screen.findByText("Saved reply")).toBeVisible();
    expect(screen.queryByRole("status", { name: "Loading conversation" })).toBeNull();
  },
);

test("an offline device group retries its own connection without changing the page", async () => {
  window.history.replaceState({}, "", "/office-mac/chat/same");
  localStorage.setItem("pontia.sidebarDeviceLayout", "multi");
  render(MultiDeviceDashboardHarness);
  await sidebar().findByRole("button", { name: "office-mac chat" });
  fixture.connectionFailures.get("travel-laptop")!(new Error("offline"));
  const group = within(await sidebar().findByRole("region", { name: "Travel Laptop" }));
  await userEvent.click(await group.findByRole("button", { name: "Retry connection" }));
  await waitFor(() => expect(group.queryByRole("button", { name: "Retry connection" })).toBeNull());
  expect(fixture.connect.mock.calls.at(-1)?.[0]).toBe("travel-laptop");
  expect(location.pathname).toBe("/office-mac/chat/same");
});

test("switching devices restores each device's last opened chat after a reload", async () => {
  window.history.replaceState({}, "", "/office-mac/chat/older");
  render(MultiDeviceDashboardHarness);
  await userEvent.click(await sidebar().findByRole("button", { name: "office-mac chat" }));
  await waitFor(() => expect(location.pathname).toBe("/office-mac/chat/same"));
  await chooseSidebarDevice("Travel Laptop");
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop"));
  await userEvent.click(await sidebar().findByRole("button", { name: "travel-laptop chat" }));
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop/chat/same"));
  await userEvent.click(sidebar().getByRole("button", { name: /New Chat/ }));
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop/chat"));
  cleanup();
  render(MultiDeviceDashboardHarness);
  await sidebar().findByRole("button", { name: "travel-laptop chat" });
  await chooseSidebarDevice("Office Mac");
  await waitFor(() => expect(location.pathname).toBe("/office-mac/chat/same"));
  await chooseSidebarDevice("Travel Laptop");
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop/chat/same"));
});

test("switching between Bot chats loads the destination conversation before enabling its composer", async () => {
  const destination = "travel-laptop";
  localStorage.setItem(
    "pontia.lastPage:travel-laptop",
    JSON.stringify({ kind: "bot", id: "travel" }),
  );
  let release!: () => void;
  const pending = new Promise<void>((resolve) => {
    release = resolve;
  });
  const request = fixture.request.getMockImplementation()!;
  fixture.request.mockImplementation(async (handle, path, init) => {
    const bot = botFixture(handle === destination ? "travel" : "office", handle);
    if (path.endsWith("/bots")) return response({ bots: [bot] });
    if (path.includes("/messages?")) {
      if (handle === destination) await pending;
      return emptyBotConversation(bot);
    }
    return request(handle, path, init);
  });
  window.history.replaceState({}, "", "/office-mac/bots/office");
  render(MultiDeviceDashboardHarness);
  await screen.findByRole("textbox");
  await chooseSidebarDevice("Travel Laptop");
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop/bots/travel"));
  expect(await screen.findByRole("status", { name: "Loading conversation" })).toBeInTheDocument();
  expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
  release();
  const editor = await screen.findByRole("textbox");
  await userEvent.type(editor, "first{Shift>}{Enter}{/Shift}second");
  expect(editor).toHaveTextContent("second");
  expect(screen.getByRole("button", { name: "Send" })).toBeEnabled();
});

test("switching between devices restores each Session with its own query", async () => {
  localStorage.setItem(
    "pontia.lastPage:travel-laptop",
    JSON.stringify({ kind: "chat", id: "last-travel", search: "?panel=git" }),
  );
  const search = "?file=dir%2fnotes.md&workspace=a%20b&context&custom=1&custom=2";
  window.history.replaceState({}, "", `/office-mac/chat/same${search}#line-7`);
  render(MultiDeviceDashboardHarness);
  await sidebar().findByRole("button", { name: "office-mac chat" });

  await chooseSidebarDevice("Travel Laptop");
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop/chat/last-travel"));
  expect(location.search).toBe("?panel=git");
  expect(location.hash).toBe("#line-7");

  await userEvent.click(await switchBack("Office Mac"));
  await waitFor(() => expect(location.pathname).toBe("/office-mac/chat/same"));
  expect(location.search).toBe(search);
});

test("switching back from a Bot with a saved query restores a Session without a query", async () => {
  const request = fixture.request.getMockImplementation()!;
  const bot = botFixture("pontia", "Pontia");
  fixture.request.mockImplementation(async (handle, path, init) => {
    if (handle === "travel-laptop" && path.endsWith("/bots")) return response({ bots: [bot] });
    if (path.includes("/bots/pontia/messages?")) return emptyBotConversation(bot);
    return request(handle, path, init);
  });
  localStorage.setItem(
    "pontia.lastPage:travel-laptop",
    JSON.stringify({ kind: "bot", id: "pontia", search: "?panel=git" }),
  );
  window.history.replaceState({}, "", "/office-mac/chat/same");
  render(MultiDeviceDashboardHarness);
  await sidebar().findByRole("button", { name: "office-mac chat" });
  await chooseSidebarDevice("Travel Laptop");
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop/bots/pontia"));
  expect(location.search).toBe("?panel=git");

  await userEvent.click(await switchBack("Office Mac"));
  await waitFor(() => expect(location.pathname).toBe("/office-mac/chat/same"));
  expect(location.search).toBe("");
});

test("sidebar follows the routed device after navigation", async () => {
  window.history.replaceState({}, "", "/office-mac/chat/same");
  const view = render(MultiDeviceDashboardHarness);
  await sidebar().findByRole("button", { name: "office-mac chat" });
  for (const [path, chat, name] of [
    ["/travel-laptop/sessions", "travel-laptop chat", "Travel Laptop"],
    ["/office-mac/sessions", "office-mac chat", "Office Mac"],
  ]) {
    window.history.pushState({}, "", path);
    window.dispatchEvent(new PopStateEvent("popstate"));
    await sidebar().findByRole("button", { name: chat });
    expect(screen.getByRole("button", { name: "Sidebar device" })).toHaveTextContent(name);
  }
  view.unmount();
});

test("root uses the last routed device, with the first listed device as fallback", async () => {
  render(MultiDeviceDashboardHarness);
  expect(await screen.findByRole("button", { name: "Sidebar device" })).toHaveTextContent(
    "Office Mac",
  );
  await sidebar().findByRole("button", { name: "office-mac chat" });
  cleanup();
  localStorage.setItem("pontia.lastDeviceHandle", "travel-laptop");
  render(MultiDeviceDashboardHarness);
  expect(await screen.findByRole("button", { name: "Sidebar device" })).toHaveTextContent(
    "Travel Laptop",
  );
  await sidebar().findByRole("button", { name: "travel-laptop chat" });
  await userEvent.click(sidebar().getByRole("button", { name: /New Chat/ }));
  await userEvent.type(await screen.findByRole("textbox"), "Travel task");
  await userEvent.click(screen.getByRole("button", { name: "Start session" }));
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop/chat/created"));
  const submissions = fixture.request.mock.calls.filter(
    ([, path, init]) => path.endsWith("/sessions") && init.method === "POST",
  );
  expect(submissions).toHaveLength(1);
  expect(submissions[0][0]).toBe("travel-laptop");
  expect(JSON.parse(submissions[0][2].body as string)).toMatchObject({
    client_type: "codex",
    workspace_id: "shared",
    initial_task: { input: "Travel task" },
    metadata: { device_option: "travel-laptop" },
  });
});

test("new chat workspace selector lists only the active device workspaces", async () => {
  window.history.replaceState({}, "", "/office-mac/chat");
  render(MultiDeviceDashboardHarness);
  await userEvent.click(await screen.findByLabelText("Workspace", { exact: true }));
  const options = await screen.findAllByRole("option", { hidden: true });
  expect(options.map((option) => option.textContent)).toEqual([
    expect.stringContaining("shared"),
    expect.stringContaining("other"),
  ]);
  expect(options.some((option) => option.textContent?.includes("Laptop"))).toBe(false);
});

test("a single device hides the sidebar and composer device selectors", async () => {
  vi.mocked(fixture.remote.listPublicDevices).mockResolvedValue({
    userId: "user-one",
    hasActiveCliSession: false,
    devices: [
      { handle: "office-mac", deviceId: "office-mac", edgeId: "edge-one", name: "Office Mac" },
    ],
  });
  window.history.replaceState({}, "", "/office-mac/chat");
  render(MultiDeviceDashboardHarness);
  await screen.findByRole("textbox");
  expect(await sidebar().findByRole("button", { name: "office-mac chat" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Sidebar device" })).not.toBeInTheDocument();
  expect(screen.queryByLabelText("Device", { exact: true })).not.toBeInTheDocument();
});

test("choosing a sidebar device on the root opens that device", async () => {
  render(MultiDeviceDashboardHarness);
  await screen.findByRole("heading", { name: "Set up your first Bot" });
  await chooseSidebarDevice("Travel Laptop");
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop"));
  window.history.pushState({}, "", "/travel-laptop/chat/same");
  window.dispatchEvent(new PopStateEvent("popstate"));
  await userEvent.click(sidebar().getByRole("button", { name: /New Chat/ }));
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop/chat"));
  expect(screen.getByRole("button", { name: "Sidebar device" })).toHaveTextContent("Travel Laptop");
  expect(fixture.connect).toHaveBeenCalledTimes(2);
});

test("the new chat composer device selector opens new chat on the chosen device", async () => {
  window.history.replaceState({}, "", "/office-mac/chat");
  render(MultiDeviceDashboardHarness);
  await screen.findByRole("textbox");
  const select = screen.getByLabelText("Device", { exact: true });
  expect(select).toHaveTextContent("Office Mac");
  await userEvent.click(select);
  const options = await screen.findAllByRole("option", { hidden: true });
  await userEvent.click(options.find((option) => option.textContent?.includes("Travel Laptop"))!);
  document.body.style.pointerEvents = "";
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop/chat"));
  expect(await screen.findByLabelText("Device", { exact: true })).toHaveTextContent(
    "Travel Laptop",
  );
  expect(screen.getByRole("button", { name: "Sidebar device" })).toHaveTextContent("Travel Laptop");
});

const switchBack = (name: string) =>
  screen.findByRole("button", { name: `Switch back to ${name}` });

test("the sidebar switch-back button and Alt+M return to the previous device without a success toast", async () => {
  window.history.replaceState({}, "", "/office-mac/chat");
  render(MultiDeviceDashboardHarness);
  const composer = await screen.findByRole("textbox");
  expect(screen.queryByRole("button", { name: /^Switch back to/ })).not.toBeInTheDocument();
  await fireEvent.keyDown(composer, { key: "m", code: "KeyM", altKey: true });
  await new Promise((resolve) => setTimeout(resolve));
  expect(goto).not.toHaveBeenCalled();

  await chooseSidebarDevice("Travel Laptop");
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop"));
  const back = await switchBack("Office Mac");
  expect(back).toHaveAttribute("title", "Switch back to Office Mac (Online, Alt+M)");
  await userEvent.click(back);
  await waitFor(() => expect(location.pathname).toBe("/office-mac"));
  expect(screen.getByRole("button", { name: "Sidebar device" })).toHaveTextContent("Office Mac");

  await fireEvent.keyDown(window, {
    key: "m",
    code: "KeyM",
    altKey: true,
  });
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop"));
  expect(await switchBack("Office Mac")).toBeInTheDocument();
  expect(toast.getActiveToasts().some((notice) => notice.type === "success")).toBe(false);
});

test("the previous device survives a reload and is hidden once it is no longer listed", async () => {
  window.history.replaceState({}, "", "/office-mac/chat/same");
  render(MultiDeviceDashboardHarness);
  await sidebar().findByRole("button", { name: "office-mac chat" });
  await chooseSidebarDevice("Travel Laptop");
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop"));
  cleanup();

  window.history.replaceState({}, "", "/");
  render(MultiDeviceDashboardHarness);
  await userEvent.click(await switchBack("Office Mac"));
  await waitFor(() => expect(location.pathname).toBe("/office-mac/chat/same"));
  cleanup();

  vi.mocked(fixture.remote.listPublicDevices).mockResolvedValue({
    userId: "user-one",
    hasActiveCliSession: false,
    devices: [
      {
        handle: "travel-laptop",
        deviceId: "travel-laptop",
        edgeId: "edge-one",
        name: "Travel Laptop",
      },
      { handle: "studio", deviceId: "studio", edgeId: "edge-one", name: "Studio" },
    ],
  });
  // Office Mac, the previous device, has been removed from the account.
  localStorage.setItem("pontia.lastDeviceHandle", "travel-laptop");
  localStorage.setItem("pontia.previousDeviceHandle", "office-mac");
  window.history.replaceState({}, "", "/");
  render(MultiDeviceDashboardHarness);
  expect(await screen.findByRole("button", { name: "Sidebar device" })).toHaveTextContent(
    "Travel Laptop",
  );
  await screen.findByRole("heading", { name: "Set up your first Bot" });
  expect(screen.queryByRole("button", { name: /^Switch back to/ })).not.toBeInTheDocument();
  goto.mockClear();
  await fireEvent.keyDown(window, { key: "m", code: "KeyM", altKey: true });
  await new Promise((resolve) => setTimeout(resolve));
  expect(goto).not.toHaveBeenCalled();
});

test.each(["handshake", "workspaces"])(
  "the composer can switch to another device while the active device waits for %s",
  async (pending) => {
    if (pending === "handshake") {
      fixture.connect.mockImplementation(async (handle, signal) => {
        if (handle === "office-mac") {
          await new Promise((_, reject) => {
            signal.addEventListener("abort", () => reject(signal.reason), { once: true });
          });
        }
        return fixture.target(handle);
      });
    } else {
      const request = fixture.request.getMockImplementation()!;
      fixture.request.mockImplementation(async (handle, path, init) => {
        if (handle === "office-mac" && path.endsWith("/workspaces")) {
          await new Promise((_, reject) => {
            init.signal!.addEventListener("abort", () => reject(init.signal!.reason), {
              once: true,
            });
          });
        }
        return request(handle, path, init);
      });
    }

    window.history.replaceState({}, "", "/office-mac/chat");
    render(MultiDeviceDashboardHarness);
    if (pending === "workspaces") await sidebar().findByRole("button", { name: "office-mac chat" });
    await userEvent.click(await screen.findByLabelText("Device", { exact: true }));
    const options = await screen.findAllByRole("option", { hidden: true });
    await userEvent.click(options.find((option) => option.textContent?.includes("Travel Laptop"))!);
    document.body.style.pointerEvents = "";

    await userEvent.type(await screen.findByRole("textbox"), "Work on the laptop");
    await userEvent.click(screen.getByRole("button", { name: "Start session" }));
    await waitFor(() => expect(location.pathname).toBe("/travel-laptop/chat/created"));
    const submissions = fixture.request.mock.calls.filter(
      ([, path, init]) => path.endsWith("/sessions") && init.method === "POST",
    );
    expect(submissions).toHaveLength(1);
    expect(submissions[0][0]).toBe("travel-laptop");
  },
);

test("new chat honors the workspace query parameter for the active device", async () => {
  localStorage.setItem("pontia.lastDeviceHandle", "travel-laptop");
  window.history.replaceState({}, "", "/travel-laptop/chat?workspace=other");
  render(MultiDeviceDashboardHarness);
  await userEvent.type(await screen.findByRole("textbox"), "Use query workspace");
  await userEvent.click(await screen.findByRole("button", { name: "Start session" }));
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop/chat/created"));
  const call = fixture.request.mock.calls.find(
    ([, path, init]) => path.endsWith("/sessions") && init.method === "POST",
  )!;
  expect(call[0]).toBe("travel-laptop");
  expect(JSON.parse(call[2].body as string).workspace_id).toBe("other");
});

test("a reload on a device route remembers the last device as the previous one", async () => {
  localStorage.setItem("pontia.lastDeviceHandle", "office-mac");
  window.history.replaceState({}, "", "/travel-laptop/chat/same");
  render(MultiDeviceDashboardHarness);
  await userEvent.click(await switchBack("Office Mac"));
  await waitFor(() => expect(location.pathname).toBe("/office-mac"));
});

test("Alt+M switches back from settings and keeps the section, even to an offline device", async () => {
  localStorage.setItem("pontia.lastDeviceHandle", "travel-laptop");
  window.history.replaceState({}, "", "/office-mac/settings/clients");
  render(MultiDeviceDashboardHarness);
  await screen.findByText("Device page");
  fixture.connectionFailures.get("travel-laptop")!(new Error("offline"));
  expect(await switchBack("Travel Laptop")).toHaveAttribute(
    "title",
    "Switch back to Travel Laptop (Offline, Alt+M)",
  );
  await fireEvent.keyDown(window, { key: "m", code: "KeyM", altKey: true });
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop/settings/clients"));
  await screen.findByText("Travel Laptop is offline");
});

test("Back to chat returns to the last chat of the device chosen in settings", async () => {
  localStorage.setItem(
    "pontia.lastPage:office-mac",
    JSON.stringify({ kind: "chat", id: "last-office" }),
  );
  localStorage.setItem(
    "pontia.lastPage:travel-laptop",
    JSON.stringify({ kind: "chat", id: "last-travel" }),
  );
  window.history.replaceState({}, "", "/office-mac/settings/common");
  render(MultiDeviceDashboardHarness);
  await screen.findByText("Device page");
  await userEvent.click(sidebar().getByRole("button", { name: /Back to chat/ }));
  await waitFor(() => expect(location.pathname).toBe("/office-mac/chat/last-office"));
  await userEvent.click(screen.getByRole("button", { name: "Settings" }));
  await waitFor(() => expect(location.pathname).toBe("/office-mac/settings/common"));
  await chooseSidebarDevice("Travel Laptop");
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop/settings/common"));
  await userEvent.click(sidebar().getByRole("button", { name: /Back to chat/ }));
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop/chat/last-travel"));
});

test("sidebar device selection keeps the settings section and permits an offline target", async () => {
  window.history.replaceState({}, "", "/office-mac/settings/clients?custom=one&custom=two#clients");
  render(MultiDeviceDashboardHarness);
  await screen.findByText("Device page");
  expect(screen.queryByLabelText("Settings device")).not.toBeInTheDocument();
  fixture.connectionFailures.get("travel-laptop")!(new Error("offline"));
  await chooseSidebarDevice("Travel Laptop");
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop/settings/clients"));
  expect(location.search).toBe("");
  expect(location.hash).toBe("#clients");
  await fireEvent.click(await screen.findByRole("button", { name: "Retry" }));
  await screen.findByText("Device page");
  expect(fixture.signals.get("office-mac")).toHaveLength(1);
});

test("root settings opens the active device", async () => {
  window.history.replaceState({}, "", "/travel-laptop/chat/same");
  render(MultiDeviceDashboardHarness);
  await screen.findByText("Device page");
  await userEvent.click(sidebar().getByRole("button", { name: /New Chat/ }));
  await screen.findByRole("textbox");
  await userEvent.click(screen.getByRole("button", { name: "Settings" }));
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop/settings/common"));
});

test("an offline active device on the root can retry", async () => {
  fixture.connect.mockRejectedValue(new Error("offline"));
  render(MultiDeviceDashboardHarness);
  const retry = await screen.findByRole("button", { name: "Retry" });
  fixture.connect.mockImplementation(async (handle) => fixture.target(handle));
  await fireEvent.click(retry);
  await screen.findByRole("heading", { name: "Set up your first Bot" });
});

test("session shortcuts on the root use the active device", async () => {
  localStorage.setItem("pontia.lastDeviceHandle", "travel-laptop");
  render(MultiDeviceDashboardHarness);
  await screen.findByRole("heading", { name: "Set up your first Bot" });
  await sidebar().findByRole("button", { name: "travel-laptop chat" });
  await fireEvent.keyDown(window, { key: "1", code: "Digit1", altKey: true });
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop/chat/same"));
});

test("an attachment still hashing survives device switches and uploads only to its owner", async () => {
  let finishHash!: (bytes: ArrayBuffer) => void;
  const bytes = new Promise<ArrayBuffer>((resolve) => {
    finishHash = resolve;
  });
  const file = new File(["abc"], "pending.txt");
  vi.spyOn(file, "slice").mockReturnValue({ arrayBuffer: () => bytes } as Blob);
  const request = fixture.request.getMockImplementation()!;
  fixture.request.mockImplementation((handle, path, init) => {
    if (path.includes("/uploads"))
      return Promise.resolve(
        response({
          upload: {
            upload_id: "pending",
            name: "pending.txt",
            size: 3,
            sha256: "a".repeat(64),
            offset: 3,
            completed: true,
            path: `/${handle}/pending.txt`,
            created_at: "now",
          },
        }),
      );
    return request(handle, path, init);
  });
  window.history.replaceState({}, "", "/office-mac/chat");
  render(MultiDeviceDashboardHarness);
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Add", exact: true })).toBeEnabled(),
  );
  await fireEvent.change(screen.getByLabelText("Select files to upload"), {
    target: { files: [file] },
  });
  await screen.findByRole("button", { name: "Remove attachment pending.txt" });
  await chooseSidebarDevice("Travel Laptop");
  await waitFor(() => expect(location.pathname).toBe("/travel-laptop"));
  await userEvent.click(sidebar().getByRole("button", { name: /New Chat/ }));
  await screen.findByRole("textbox");
  expect(
    screen.queryByRole("button", { name: "Remove attachment pending.txt" }),
  ).not.toBeInTheDocument();
  await chooseSidebarDevice("Office Mac");
  await waitFor(() => expect(location.pathname).toBe("/office-mac"));
  await userEvent.click(sidebar().getByRole("button", { name: /New Chat/ }));
  await screen.findByRole("button", { name: "Remove attachment pending.txt" });
  finishHash(new TextEncoder().encode("abc").buffer);
  await waitFor(() => expect(screen.getByRole("button", { name: "Start session" })).toBeEnabled());
  await userEvent.click(screen.getByRole("button", { name: "Start session" }));
  await waitFor(() => expect(location.pathname).toBe("/office-mac/chat/created"));
  const uploads = fixture.request.mock.calls.filter(([, path]) => path.includes("/uploads"));
  expect(uploads.length).toBeGreaterThan(0);
  expect(uploads.every(([handle]) => handle === "office-mac")).toBe(true);
  const submission = fixture.request.mock.calls.find(
    ([, path, init]) => path.endsWith("/sessions") && init.method === "POST",
  )!;
  expect(JSON.parse(submission[2].body as string).initial_task.input).toBe(
    '<user_uploads note="Temporary files; copy any you need into the workspace.">\n<user_upload path="/office-mac/pending.txt">pending.txt</user_upload>\n</user_uploads>',
  );
});

test("root login expiry redirects to sign-in and cannot restart device connections", async () => {
  vi.mocked(fixture.remote.listPublicDevices).mockRejectedValueOnce(
    new fixture.remote.CloudRequestError("unauthorized", 401),
  );
  render(MultiDeviceDashboardHarness);
  await waitFor(() => expect(redirectToSignIn).toHaveBeenCalledTimes(1));
  expect(redirectToSignIn.mock.calls[0][0]).toContain("https://pontia.dev/login?return_to=");
  expect(screen.getByRole("link", { name: "Sign in" })).toHaveAttribute(
    "href",
    redirectToSignIn.mock.calls[0][0],
  );
  expect(toast.getActiveToasts().map((notice) => notice.id)).not.toContain("connection-status");
  await fireEvent.focus(window);
  expect(fixture.connect).not.toHaveBeenCalled();
  expect(fixture.remote.listPublicDevices).toHaveBeenCalledTimes(1);
});

test("an account without devices shows setup steps and finds a newly registered device", async () => {
  fixture.listed.splice(0);
  render(MultiDeviceDashboardHarness);
  expect(await screen.findByRole("heading", { name: "Connect your first device" })).toBeVisible();
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Copy npx @pontia/cli init" }));
  expect(await navigator.clipboard.readText()).toBe("npx @pontia/cli init");
  expect(redirectToSignIn).not.toHaveBeenCalled();
  fixture.listed.push({
    handle: "office-mac",
    deviceId: "office-mac",
    edgeId: "edge-one",
    name: "Office Mac",
  });
  await fireEvent.click(screen.getByRole("button", { name: "Check for devices" }));
  await waitFor(() =>
    expect(fixture.connect).toHaveBeenCalledWith("office-mac", expect.anything()),
  );
  await waitFor(() =>
    expect(
      screen.queryByRole("heading", { name: "Connect your first device" }),
    ).not.toBeInTheDocument(),
  );
});

test("manual checks show fresh feedback each time the device list is empty", async () => {
  fixture.listed.splice(0);
  render(MultiDeviceDashboardHarness);
  const check = await screen.findByRole("button", { name: "Check for devices" });
  const hint = "No devices found yet. Finish setup in your terminal, then check again.";
  expect(screen.queryByText(hint)).not.toBeInTheDocument();

  await fireEvent.click(check);
  expect(await screen.findByText(hint)).toBeVisible();

  const listing = { userId: "user-one", devices: [] };
  const pending = Promise.withResolvers<typeof listing>();
  vi.mocked(fixture.remote.listPublicDevices).mockReturnValueOnce(pending.promise);
  await fireEvent.click(check);
  expect(check).toBeDisabled();
  expect(screen.queryByText(hint)).not.toBeInTheDocument();

  pending.resolve(listing);
  expect(await screen.findByText(hint)).toBeVisible();
  expect(check).toBeEnabled();
});

test("device-independent shortcut settings link back to the active device's settings", async () => {
  window.history.replaceState({}, "", "/settings/shortcuts");
  render(MultiDeviceDashboardHarness);
  await screen.findByRole("button", {
    name: "Change shortcut for Switch back to the previous device",
  });
  const common = await sidebar().findByRole("link", { name: "Common" });
  expect(common).toHaveAttribute("href", "/office-mac/settings/common");
  await userEvent.click(common);
  await waitFor(() => expect(location.pathname).toBe("/office-mac/settings/common"));
  await fireEvent.keyDown(window, { code: "Slash", altKey: true, shiftKey: true });
  await userEvent.click(screen.getByRole("link", { name: "Customize shortcuts" }));
  await waitFor(() => expect(location.pathname).toBe("/office-mac/settings/shortcuts"));
});

vi.mock(import("../../src/modes/public/cowork/client"), async (original) => ({
  ...(await original()),
  cowork: async (path: string) => {
    if (path !== "/inbox/summary") throw new Error(path);
    return {
      teams: [{ pending_inbox_count: 1 }, { pending_inbox_count: 2 }],
      total_pending_count: 3,
      total_unread_attention_count: 0,
      pending_items: [],
      attention_items: [],
      in_progress_items: [],
      completed_count: 0,
    };
  },
}));

test("the public desktop teams link opens the workspace when deliveries are pending", async () => {
  render(MultiDeviceDashboardHarness);
  const entry = await screen.findByRole("link", { name: "Team", exact: true });
  expect(entry).toHaveAttribute("href", "/teams");
});

test("the teams route opens when a second device enables Team", async () => {
  const otherDevice = Promise.withResolvers<Response>();
  const request = fixture.request.getMockImplementation()!;
  fixture.request.mockImplementation((handle, path, init) => {
    if (!path.endsWith("/system/settings")) return request(handle, path, init);
    return handle === "office-mac"
      ? Promise.resolve(Response.json({ cowork: { enabled: false } }))
      : otherDevice.promise;
  });
  localStorage.setItem(scopedKey("pontia.teamSetting", "travel-laptop"), "disabled");
  render(PublicDashboardHarness, { handle: "office-mac", routeId: "/teams" });
  expect(await screen.findByText("Team is turned off on this device.")).toBeInTheDocument();
  otherDevice.resolve(Response.json({ cowork: { enabled: true } }));
  expect(await screen.findByText("Dashboard content")).toBeInTheDocument();
});

test("the teams route stays closed with only an offline device whose setting is unknown", async () => {
  fixture.listed.splice(1);
  fixture.connect.mockRejectedValue(new Error("offline"));
  render(PublicDashboardHarness, { handle: "office-mac", routeId: "/teams" });
  await waitFor(() => expect(fixture.connect).toHaveBeenCalled());
  expect(await screen.findByText("Team is turned off on this device.")).toBeInTheDocument();
});

test("retries a failed Team access check and opens the requested route", async () => {
  getCoworkEnabled.mockRejectedValueOnce(new Error("Offline"));
  render(PublicDashboardHarness, { handle: "office-mac", routeId: "/teams" });
  await fireEvent.click(await screen.findByRole("button", { name: "Retry" }));
  expect(await screen.findByText("Dashboard content")).toBeVisible();
});

test("the mobile list only returns to a current Bot from the same device's main chat", async () => {
  const shell = vi.spyOn(shellMode, "isMobileShell").mockReturnValue(true);
  onTestFinished(() => shell.mockRestore());
  const request = fixture.request.getMockImplementation()!;
  const bot = botFixture("review", "Review Bot");
  fixture.request.mockImplementation(async (handle, path, init) => {
    if (path.endsWith("/bots")) return response({ bots: [bot] });
    if (path.includes("/bots/review/topics?")) return response({ topics: [], next_before: null });
    if (path.includes("/bots/review/messages?")) return emptyBotConversation(bot);
    return request(handle, path, init);
  });
  window.history.replaceState({}, "", "/office-mac/bots?view=list");
  render(MultiDeviceDashboardHarness);
  const row = await screen.findByRole("button", { name: "Review Bot" });
  for (const main of document.querySelectorAll("main")) main.scrollTo = vi.fn();
  const arrived = vi.mocked(afterNavigate).mock.calls.at(-1)![0];
  async function from(path: string) {
    const url = new URL(path, location.origin);
    arrived({ from: { url, params: { botId: url.pathname.split("/").at(-1) } } } as Parameters<
      typeof arrived
    >[0]);
    await tick();
  }
  async function swipe() {
    await fireEvent.touchStart(row, { touches: [{ clientX: 600, clientY: 20 }] });
    await fireEvent.touchMove(row, { touches: [{ clientX: 100, clientY: 20 }] });
    await fireEvent.touchEnd(row, { touches: [], changedTouches: [{ clientX: 100, clientY: 20 }] });
  }
  await swipe();
  for (const path of [
    "/travel-laptop/bots/review",
    "/office-mac/bots/missing",
    "/office-mac/bots/review?topic=notes",
  ]) {
    await from(path);
    await swipe();
  }
  await from("/office-mac/bots/review");
  const closeKeyboard = installVisualViewportCssVars({
    document,
    innerHeight: 800,
    visualViewport: Object.assign(new EventTarget(), { height: 400, offsetTop: 0 }),
  } as unknown as Window);
  await tick();
  await swipe();
  expect(goto).not.toHaveBeenCalled();
  closeKeyboard();
  await tick();
  vi.useFakeTimers();
  try {
    await fireEvent.pointerDown(row, { isPrimary: true, button: 0, clientX: 600 });
    await fireEvent.pointerMove(row, { clientX: 591 });
    await vi.advanceTimersByTimeAsync(510);
    expect(screen.queryByRole("dialog")).toBeNull();
    await fireEvent.pointerUp(row);
  } finally {
    vi.useRealTimers();
  }
  await swipe();
  expect(location.pathname).toBe("/office-mac/bots/review");
});
