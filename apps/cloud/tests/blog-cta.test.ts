import { expect, test } from "bun:test";
import english from "../messages/en.json";
import japanese from "../messages/ja.json";
import { getLocale, overwriteGetLocale } from "../src/lib/paraglide/runtime";
import { blogRailCta } from "../src/lib/blog";

test("an article without a CTA uses the global rail copy and getting started guide", () => {
  expect(blogRailCta()).toEqual({
    title: english.blog_rail_title,
    text: english.blog_rail_text,
    action: english.blog_rail_action,
    href: "/docs/getting-started",
  });
});

test("each missing CTA field falls back independently", () => {
  expect(blogRailCta({ title: "Review a command", href: "/docs/dashboard" })).toEqual({
    title: "Review a command",
    text: english.blog_rail_text,
    action: english.blog_rail_action,
    href: "/docs/dashboard",
  });
});

test("a localized article links to the localized guide and uses its own language for defaults", () => {
  const previous = getLocale;
  overwriteGetLocale(() => "ja");
  try {
    expect(blogRailCta().href).toBe("/ja/docs/getting-started");
    expect(blogRailCta({ action: "設定する", href: "/docs/dashboard" })).toEqual({
      title: japanese.blog_rail_title,
      text: japanese.blog_rail_text,
      action: "設定する",
      href: "/ja/docs/dashboard",
    });
  } finally {
    overwriteGetLocale(previous);
  }
});

test.each(["https://example.org/guide?ref=blog#setup", "//example.org/guide"])(
  "an external CTA preserves %s",
  (href) => {
    expect(blogRailCta({ href }).href).toBe(href);
  },
);
