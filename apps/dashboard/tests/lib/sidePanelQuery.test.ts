import { expect, test } from "vitest";
import { panelTab, supportedPanelTab, writePanel } from "../../src/lib/sidePanelQuery";

test("the explicit tab takes precedence over a legacy workflow link", () => {
  expect(panelTab(new URLSearchParams("workflow=one"), true)).toBe("automation");
  expect(panelTab(new URLSearchParams("workflow=one"))).toBe("workflows");
  expect(panelTab(new URLSearchParams("panel=git&workflow=one"))).toBe("git");
});

test("only the active selection is serialized and preview links round-trip intact", () => {
  const url = new URL("https://dashboard.test/bots/a?panel=files&file=notes&fileSession=sid");
  const preview = "http://localhost:3000/path?a=b&c=%20#anchor";
  writePanel(url, "preview", { preview, workspace: "other" });
  expect(Object.fromEntries(url.searchParams)).toEqual({ panel: "preview", preview });
  writePanel(url, null);
  expect(url.search).toBe("");
});

test.each([
  ["/bots/a", "automation", "automation"],
  ["/bots/a", "workflows", null],
  ["/chat/b", "workflows", "workflows"],
  ["/bots/a", "context", "context"],
  ["/chat/b", "files", "files"],
  ["/chat/b", "context", null],
  ["/bots", "files", null],
  ["/settings/common", "files", null],
] as const)("resolves the docked tab for %s with panel=%s", (path, tab, expected) => {
  expect(supportedPanelTab(path, tab)).toBe(expected);
});
