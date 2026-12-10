import { mkdir, symlink } from "node:fs/promises";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import type {
  ExtensionAPI,
  ExtensionContext,
  ToolCallEvent,
} from "@earendil-works/pi-coding-agent";
import { expect, test, vi } from "vitest";
import { registerBotWriteGuard } from "../src/bot-write-guard.js";
import { tempDir } from "./temp-dir.js";

function toolHook(root?: string) {
  const on = vi.fn();
  registerBotWriteGuard({
    registerFlag: vi.fn(),
    getFlag: () => root,
    on,
  } as unknown as ExtensionAPI);
  const [[eventName, handler]] = on.mock.calls;
  expect(eventName).toBe("tool_call");
  return (toolName: string, cwd: string, path?: string) =>
    handler({ toolName, input: { path } } as ToolCallEvent, { cwd } as ExtensionContext);
}

test("checks Pi's resolved tool path against the bound directory", async () => {
  const parent = await tempDir("pi-bot-");
  const root = join(parent, "alice");
  const sibling = join(parent, "alice-backup");
  await mkdir(root);
  await mkdir(sibling);
  await symlink(sibling, join(root, "shared files"));
  await symlink(join(sibling, "missing"), join(root, "dangling"));
  const call = toolHook(root);
  for (const tool of ["write", "edit"]) {
    expect(call(tool, root, "@nested/new")).toBeUndefined();
    expect(call(tool, sibling, join(root, "note"))).toBeUndefined();
    for (const path of [
      undefined,
      "",
      "../alice-backup/note",
      "@shared\u202ffiles/note",
      "dangling",
      "~/note",
      pathToFileURL(join(sibling, "note")).href,
      "file://%",
    ]) {
      expect(call(tool, root, path)).toMatchObject({ block: true });
    }
    expect(call(tool, sibling, "note")).toMatchObject({ block: true });
  }
  expect(call("read", sibling, "note")).toBeUndefined();
  expect(call("bash", sibling)).toBeUndefined();
  expect(call("custom", root, "note")).toMatchObject({ block: true });
  expect(toolHook()("custom", sibling)).toBeUndefined();
});
