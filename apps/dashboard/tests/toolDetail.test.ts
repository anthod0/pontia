import { expect, test } from "vitest";
import { fileDiff, numberedCode } from "../src/lib/components/session-chat/toolDetail";

test("tracks old and new lines across unified hunks, preserving header-like source text", () => {
  const view = fileDiff({
    path: "a.ts",
    operation: "update",
    diff: "--- a/a.ts\n+++ b/a.ts\n@@ -2,2 +4,2 @@\n--- literal\n+++ literal\n same\n@@ -8 +9 @@\n-old\n+new",
  });
  expect(view.hunks.map((h) => h.lines.map((l) => [l.old, l.new, l.text]))).toEqual([
    [
      [2, null, "-- literal"],
      [null, 4, "++ literal"],
      [3, 5, "same"],
    ],
    [
      [8, null, "old"],
      [null, 9, "new"],
    ],
  ]);
});

test("keeps apply_patch coordinates blank and raw additions intact", () => {
  expect(
    fileDiff({ path: "a", operation: "update", diff: "*** Update File: a\n@@ body\n-x\n+y" })
      .hunks[0]?.lines,
  ).toEqual([
    { old: null, new: null, kind: "delete", text: "x" },
    { old: null, new: null, kind: "add", text: "y" },
  ]);
  expect(
    fileDiff({
      path: "a",
      operation: "add",
      diff: "+literal\n@@ heading\n next\n",
    }).hunks[0]?.lines.map((l) => l.text),
  ).toEqual(["+literal", "@@ heading", " next"]);
});

test("separates edit explanations and respects source line numbers and indentation", () => {
  expect(numberedCode("Updated\n  12→  if (ok)\n  13\t    run()", 1, true)).toEqual({
    intro: "Updated",
    rows: [
      { number: 12, text: "  if (ok)" },
      { number: 13, text: "    run()" },
    ],
  });
  expect(numberedCode("first\n  second", 8, false).rows).toEqual([
    { number: 8, text: "first" },
    { number: 9, text: "  second" },
  ]);
});
