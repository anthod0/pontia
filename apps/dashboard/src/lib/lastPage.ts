import { panelTab } from "./sidePanelQuery";
import { botPanelTabs } from "./botPanelTab";
import { sessionPanelTabs } from "./sessionPanelTab";
import { ApiError } from "../api/errors";
import type { DeviceRuntime } from "../device/runtime";
import { readStored, readStoredWith, scopedKey, writeStored } from "./storage";

// A newly opened tab or app window that lands on a device's New Chat page returns
// to the last Session chat or Bot chat viewed on that device, and so does "Back to chat".
// Reloads and links do not.
export type LastPage = { kind: "chat" | "bot"; id: string; search?: string };

const tabKey = "pontia.tabOpened";
let entryPath: string | null = null;
// A "Back to chat" request waits for the next navigation and then belongs to the New Chat path it reached.
// It ends once a mounted New Chat page has resolved it, or when the user moves to another path.
let returnPending = false;
let deviceSwitch = false;
let returnPath: string | null = null;

function key(deviceId: string): string {
  return scopedKey("pontia.lastPage", deviceId);
}

function trimSlash(path: string): string {
  return path.replace(/\/+$/, "");
}

// Saved pages are read once when needed, not kept as state.
function read(deviceId: string): LastPage | null {
  return readStoredWith(key(deviceId), (saved) => JSON.parse(saved) as LastPage);
}

function forget(deviceId: string): void {
  writeStored(key(deviceId), null);
}

function arriveAt(path: string): void {
  if (returnPending) returnPath = path;
  else if (path !== returnPath) returnPath = null;
  returnPending = false;
}

// `navigate` and history traversal end with popstate.
window.addEventListener("popstate", () => arriveAt(trimSlash(location.pathname)));

/** Records the path a tab opened on, unless it already showed the Dashboard before a reload. */
export function openDashboardTab(): void {
  if (!readStored(tabKey, { area: "session" })) entryPath = trimSlash(location.pathname);
  writeStored(tabKey, "1", { area: "session" });
}

function withoutTransientQuery(page: LastPage): LastPage {
  const params = new URLSearchParams(page.search);
  if (!params.has("message") && !params.has("token")) return page;
  params.delete("message");
  params.delete("token");
  return { ...page, search: params.size ? `?${params}` : "" };
}

export function rememberLastPage(deviceId: string, page: LastPage): void {
  writeStored(key(deviceId), JSON.stringify(withoutTransientQuery(page)));
}

export function rememberLastPageSearch(deviceId: string, search: string): void {
  const page = read(deviceId);
  if (page) rememberLastPage(deviceId, { ...page, search });
}

export function forgetLastPage(deviceId: string, page: LastPage): void {
  const saved = read(deviceId);
  if (saved?.kind === page.kind && saved.id === page.id) forget(deviceId);
}

/** Makes the New Chat page that the next navigation opens reopen its device's last page. */
export function returnToLastPage(reason?: "device-switch"): void {
  deviceSwitch = reason === "device-switch";
  returnPending = true;
  returnPath = null;
}

/** Ends the "Back to chat" request once a New Chat page has opened its target or stayed on New Chat. */
export function endReturnToLastPage(): void {
  deviceSwitch = false;
  returnPath = null;
}

/** The page to reopen after "Back to chat", or once per tab when the tab opened on this New Chat page without a query. */
export function takeLastPage(deviceId: string): LastPage | null {
  const path = trimSlash(location.pathname);
  arriveAt(path);
  const entry = returnPath === path || (entryPath === path && !location.search && !location.hash);
  entryPath = null;
  const page = entry ? read(deviceId) : null;
  if (!page) {
    endReturnToLastPage();
    return null;
  }
  const params = new URLSearchParams(page.search);
  if (deviceSwitch && returnPath === path) {
    const tab = panelTab(params);
    const tabs = page.kind === "chat" ? sessionPanelTabs : botPanelTabs;
    return { ...page, search: tabs.some((value) => value === tab) ? `?panel=${tab}` : "" };
  }
  return withoutTransientQuery(page);
}

/** The route to reopen, or null after forgetting a Bot that was deleted or a Session that is gone or archived. */
export async function lastPagePath(device: DeviceRuntime, page: LastPage): Promise<string | null> {
  const path = `/${page.kind === "chat" ? "chat" : "bots"}/${encodeURIComponent(page.id)}${page.search ?? ""}`;
  try {
    if (page.kind === "chat") {
      const session = await device.api.getSession(page.id);
      if (!session.archived_at) return path;
      forget(device.id);
      return null;
    }
    const bots = await device.queryClient.fetchQuery({
      queryKey: ["bots"],
      queryFn: ({ signal }) => device.api.listBots(signal),
    });
    if (bots.some((bot) => bot.bot_id === page.id)) return path;
  } catch (error) {
    // Other failures open the page, which reports them and offers a retry.
    if (!(error instanceof ApiError && error.status === 404)) return path;
  }
  forget(device.id);
  return null;
}
