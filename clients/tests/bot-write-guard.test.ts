import { after, test } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { checkAllBotWriteTargets, checkBotWriteTarget } from "../shared/bot-write-guard.ts";
import cases from "../../crates/pontia-core/tests/fixtures/bot-write-guard.json" with { type: "json" };

const parent = realpathSync(mkdtempSync(join(tmpdir(), "bot-write-")));
after(() => rmSync(parent, { recursive: true, force: true }));
const root = join(parent, "alice");
for (const dir of ["alice/sub", "bob/sub", "alice-backup"])
  mkdirSync(join(parent, dir), { recursive: true });
for (const file of ["alice/file", "bob/file", "alice-backup/file"])
  writeFileSync(join(parent, file), "");
for (const [name, target] of Object.entries({
  "file-link": "../bob/file",
  "dir-link": "../bob/sub",
  dangling: "missing",
  cycle: "cycle",
  internal: "sub",
  "internal-file": "file",
}))
  symlinkSync(target, join(root, name));

for (const entry of cases) {
  test(entry.name, () => {
    const result = checkAllBotWriteTargets(
      join(parent, entry.root ?? "alice"),
      join(root, entry.base ?? ""),
      entry.paths.map((p) => p.replace("$root", root)),
    );
    assert.deepEqual(
      result,
      entry.allowed
        ? { ok: true, value: entry.allowed.map((p) => join(root, p)) }
        : { ok: false, reason: entry.reason },
    );
  });
}

test("tool-specific normalization precedes checking", () => {
  assert.deepEqual(
    checkBotWriteTarget(root, root, "@file-link", { normalizePath: (p) => p.slice(1) }),
    { ok: false, reason: "OutsideRoot" },
  );
});
