export const sessionPanelTabs = ["files", "preview", "git", "workflows", "team"] as const;

/** A tab of the Session side panel. */
export type SessionPanelTab = (typeof sessionPanelTabs)[number];
