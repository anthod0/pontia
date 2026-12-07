import { parseLocalhostPreviewTarget, type LocalhostPreviewTarget } from "./localhostPreview";

export type PanelItems = {
  file?: string | null;
  fileSession?: string | null;
  workspace?: string | null;
  workflow?: string | null;
  context?: string | null;
  preview?: string | null;
};

const itemKeys = new Map<string, readonly (keyof PanelItems)[]>([
  ["files", ["file", "fileSession"]],
  ["git", ["workspace"]],
  ["workflows", ["workflow"]],
  ["context", ["context"]],
  ["preview", ["preview"]],
]);
const panelKeys = ["panel", ...Array.from(itemKeys.values()).flat()];

export function panelTab(params: URLSearchParams) {
  return params.get("panel") ?? (params.get("workflow") ? "workflows" : null);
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
