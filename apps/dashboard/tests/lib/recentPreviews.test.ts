import { beforeEach, expect, test } from "vitest";
import type { LocalhostPreviewTarget } from "../../src/lib/localhostPreview";
import { createRecentPreviews, withRecentPreview } from "../../src/lib/recentPreviews";

const preview = (n: number): LocalhostPreviewTarget => ({
  port: 3000 + n,
  redirect: `/page/${n}`,
  rawHref: `http://localhost:${3000 + n}/page/${n}`,
});

beforeEach(() => localStorage.clear());

test("puts the newest address first and moves a reopened address up without repeating it", () => {
  const previews = [preview(1), preview(2), preview(3)].reduce(withRecentPreview, []);
  expect(previews).toEqual([preview(3), preview(2), preview(1)]);
  expect(withRecentPreview(previews, preview(1))).toEqual([preview(1), preview(3), preview(2)]);
});

test("keeps the 10 most recent addresses", () => {
  const previews = Array.from({ length: 12 }, (_, n) => preview(n)).reduce(withRecentPreview, []);
  expect(previews).toHaveLength(10);
  expect(previews[0]).toEqual(preview(11));
  expect(previews.at(-1)).toEqual(preview(2));
});

test("keeps a separate list per device and removes the key when cleared", () => {
  createRecentPreviews("local").current = [preview(1)];
  createRecentPreviews("office").current = [preview(2)];
  expect(createRecentPreviews("local").current).toEqual([preview(1)]);
  expect(createRecentPreviews("office").current).toEqual([preview(2)]);
  createRecentPreviews("local").current = [];
  expect(localStorage.getItem("pontia.recentPreviews:local")).toBeNull();
});
