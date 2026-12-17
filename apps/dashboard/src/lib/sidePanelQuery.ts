import { parseLocalhostPreviewTarget, type LocalhostPreviewTarget } from "./localhostPreview";
import { botPanelTabs } from "./botPanelTab";
import { sessionPanelTabs } from "./sessionPanelTab";

export type PanelItems = {
  list?: string | null;
  file?: string | null;
  fileSession?: string | null;
  workspace?: string | null;
  focus?: string | null;
  workflow?: string | null;
  context?: string | null;
  preview?: string | null;
};

const itemKeys = new Map<string, readonly (keyof PanelItems)[]>([
  ["todo", ["list"]],
  ["files", ["file", "fileSession"]],
  ["git", ["workspace"]],
  ["automation", ["workflow", "focus"]],
  ["workflows", ["workflow"]],
  ["context", ["context"]],
  ["preview", ["preview"]],
]);
const panelKeys = ["panel", ...Array.from(itemKeys.values()).flat()];

export function panelTab(params: URLSearchParams, bot = false) {
  return (
    params.get("panel") ?? (params.get("workflow") ? (bot ? "automation" : "workflows") : null)
  );
}

export function supportedPanelTab(path: string, value: string | null) {
  const [, section, id, extra] = path.split("/");
  if (!id || extra) return null;
  const tabs = section === "bots" ? botPanelTabs : section === "chat" ? sessionPanelTabs : [];
  return tabs.find((tab) => tab === value) ?? null;
}

export function writePanel(url: URL, tab: string | null, items: PanelItems = {}) {
  for (const key of panelKeys) {
    if (url.searchParams.has(key)) url.searchParams.delete(key);
  }
  if (!tab) return;
  url.searchParams.set("panel", tab);
  for (const key of itemKeys.get(tab) ?? []) {
    const value = items[key];
    if (value) url.searchParams.set(key, value);
  }
}

export function linkedPreview(params: URLSearchParams, current?: LocalhostPreviewTarget | null) {
  const href = params.get("preview");
  return current && current.rawHref === href
    ? current
    : parseLocalhostPreviewTarget(href ?? undefined);
}
