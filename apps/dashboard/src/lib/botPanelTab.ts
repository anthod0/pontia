export const botPanelTabs = [
  "files",
  "preview",
  "context",
  "todo",
  "automation",
  "search",
  "git",
  "team",
] as const;

/** A tab of the Bot chat side panel. */
export type PanelTab = (typeof botPanelTabs)[number];
