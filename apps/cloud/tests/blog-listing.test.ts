import { expect, test } from "bun:test";
import { isHttpError } from "@sveltejs/kit";
import { blogListing } from "../src/lib/blog-listing";

const posts = Array.from({ length: 13 }, (_, index) => ({
  slug: String(index),
  title: "News",
  description: "",
  published: index < 4 ? "2026-12-01" : "2026-11-30",
}));

test("partitions the sorted archive into six posts per page", () => {
  const full = blogListing(posts, "en");
  const middle = blogListing(posts, "en", "2");
  const last = blogListing(posts, "en", "3");
  expect([full, middle, last].map(({ start, end }) => [start, end])).toEqual([
    [1, 6],
    [7, 12],
    [13, 13],
  ]);
  expect([...full.posts, ...middle.posts, ...last.posts]).toEqual(posts);
  expect(last.pageCount).toBe(3);
  expect(blogListing(posts.slice(0, 6), "en").pageCount).toBe(1);
});

test("the directory on the last page still includes every post grouped by publication month", () => {
  const { months } = blogListing(posts, "zh-Hans", "3");
  expect(months.map((group) => [group.label, group.posts.map((post) => post.slug)])).toEqual([
    ["2026年12月", ["0", "1", "2", "3"]],
    ["2026年11月", ["4", "5", "6", "7", "8", "9", "10", "11", "12"]],
  ]);
});

test.each(["1", "0", "-1", "02", "2.0", "4", "news"])("the numbered route rejects %s", (page) => {
  let failure: unknown;
  try {
    blogListing(posts, "en", page);
  } catch (error) {
    failure = error;
  }
  expect(isHttpError(failure, 404)).toBe(true);
});
