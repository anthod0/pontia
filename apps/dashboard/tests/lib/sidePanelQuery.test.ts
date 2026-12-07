import { expect, test } from "vitest";
import { panelTab, writePanel } from "../../src/lib/sidePanelQuery";

test("the explicit tab takes precedence over a legacy workflow link", () => {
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
