import { expect, test } from "vitest";
import { commitTime, groupRefs, shortAuthor } from "../src/components/chat/git/gitHistory";
import type { Translator } from "../src/lib/i18n";

test.each([
  ["Alice Smith", "Al"],
  ["王小明", "王小"],
  ["e\u0301👩🏽‍💻Lee", "e\u0301👩🏽‍💻"],
  ["李", "李"],
  ["", ""],
])("shortens author %s to its first two graphemes", (name, expected) => {
  expect(shortAuthor(name)).toBe(expected);
});

test("combines matching remote branches and ranks the current branch first", () => {
  const refs = [
    { kind: "tag", name: "v1" },
    { kind: "remote", name: "origin/topic/ui" },
    { kind: "remote", name: "backup/main" },
    { kind: "branch", name: "topic/ui" },
    { kind: "head", name: "main" },
    { kind: "remote", name: "origin/release" },
  ] as const;
  expect(groupRefs([...refs])).toEqual([
    { ref: refs[4], remotes: ["backup/main"] },
    { ref: refs[3], remotes: ["origin/topic/ui"] },
    { ref: refs[5], remotes: [] },
    { ref: refs[0], remotes: [] },
  ]);
});

test("uses calendar days for yesterday and switches to a date after a week", () => {
  const now = new Date(2026, 10, 30, 10);
  const translate: Translator = (key, values) => JSON.stringify([key, values?.n]);
  const format = (day: number, hour: number, minute = 0) =>
    commitTime(new Date(2026, 10, day, hour, minute), now, "en", translate);
  expect(format(30, 10)).toBe('["git.justNow",null]');
  expect(format(30, 9, 57)).toBe('["git.commitMinutesAgo",3]');
  expect(format(30, 8)).toBe('["git.hoursAgo",2]');
  expect(format(29, 23)).toBe('["git.yesterday",null]');
  expect(format(24, 10)).toBe('["git.daysAgo",6]');
  expect(format(23, 10)).toBe("Nov 23");
  expect(commitTime(new Date(2025, 10, 30), now, "en", translate)).toBe("11/30/2025");
});
