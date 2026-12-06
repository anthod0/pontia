import { expect, test } from "vitest";
import {
  day,
  farDepth,
  graphDepth,
  histogram,
  timeTicks,
  timeWindow,
} from "../src/pages/memory/graphTime";

test("maps half of each chosen span to the same depth", () => {
  for (const range of ["24h", "3d", "7d", "30d", "all"] as const) {
    const { start, span } = timeWindow(range, 0, 120 * day);
    expect(graphDepth((120 * day - start) / 2, span)).toBe(farDepth / 2);
  }
  expect(timeWindow("all", 0, 120 * day).start).toBe(0);
  expect(timeWindow("all", 0, 0).span).toBeGreaterThan(0);
});

test("bins both endpoints and excludes records outside the selected window", () => {
  const counts = histogram([-1, 0, day / 2, day, day + 1], 0, day);
  expect(counts.reduce((a, b) => a + b)).toBe(3);
  expect(counts[0]).toBe(1);
  expect(counts[counts.length / 2]).toBe(1);
  expect(counts.at(-1)).toBe(1);
});

test("places short-range ticks within a day and long-range ticks at month boundaries", () => {
  const start = new Date(2026, 8, 1).getTime();
  const ticks = (days: number) =>
    timeTicks(start, start + days * day, "en").map((t) => new Date(t.time));
  expect(
    ticks(1)
      .slice(0, 4)
      .map((t) => t.getHours()),
  ).toEqual([0, 6, 12, 18]);
  expect(
    ticks(3)
      .slice(0, 3)
      .map((t) => t.getDate()),
  ).toEqual([1, 2, 3]);
  expect(ticks(95).map((t) => [t.getMonth(), t.getDate()])).toEqual([
    [8, 1],
    [9, 1],
    [10, 1],
    [11, 1],
  ]);
});
