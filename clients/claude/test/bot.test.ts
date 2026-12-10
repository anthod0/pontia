import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdir, mkdtempDisposable, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { test } from "node:test";
import { botOptions } from "../src/bot.js";

test("pre-tool hook checks file targets relative to the tool cwd against the bound Bot", async () => {
  await using sandbox = await mkdtempDisposable(join(tmpdir(), "pontia-claude-hook-"));
  const root = join(sandbox.path, "alice");
  const cwd = join(root, "sub");
  const outside = join(sandbox.path, "alice-backup");
  await mkdir(cwd, { recursive: true });
  await mkdir(outside);
  await writeFile(join(outside, "existing"), "outside");
  await writeFile(join(cwd, "existing"), "inside");
  await symlink(outside, join(cwd, "external"));
  await symlink(join(outside, "existing"), join(root, "file-link"));
  await symlink(join(outside, "missing"), join(root, "dangling"));
  await symlink(cwd, join(root, "internal"));
  const hook = fileURLToPath(
    new URL("../../../../crates/pontia-client-claude/assets/bot/check-write.mjs", import.meta.url),
  );
  for (const [tool, target, decision] of [
    ["Write", "new/nested/file", "allow"],
    ["Write", "../internal/new", "allow"],
    ["Edit", join(cwd, "existing"), "allow"],
    ["Edit", join(root, "file-link"), "deny"],
    ["Edit", "external/new", "deny"],
    ["Edit", "external/../new", "deny"],
    ["Write", "../dangling", "deny"],
    ["MultiEdit", "../dangling/new", "deny"],
    ["MultiEdit", "../../alice-backup/new", "deny"],
    ["MultiEdit", join(root, "multi"), "allow"],
    ["NotebookEdit", join(outside, "new"), "deny"],
    ["NotebookEdit", "test.ipynb", "allow"],
    ["Write", "", "deny"],
    ["NotebookEdit", undefined, "deny"],
  ] as const) {
    const input = tool === "NotebookEdit" ? { notebook_path: target } : { file_path: target };
    const result = spawnSync(process.execPath, [hook], {
      env: botOptions(root, "session").env,
      input: JSON.stringify({ cwd, tool_name: tool, tool_input: input }),
      encoding: "utf8",
    });
    assert.equal(result.status, 0, result.stderr);
    assert.equal(
      JSON.parse(result.stdout).hookSpecificOutput.permissionDecision,
      decision,
      String(target),
    );
  }
});
