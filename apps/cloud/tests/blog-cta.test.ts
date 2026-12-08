import { expect, test } from "bun:test";
import english from "../messages/en.json";
import { getLocale, overwriteGetLocale } from "../src/lib/paraglide/runtime";
import { blogRailCta } from "../src/lib/blog";

test("an article without a CTA uses the global rail copy and getting started guide", () => {
  expect(blogRailCta()).toMatchObject({
    title: english.blog_rail_title,
    text: english.blog_rail_text,
    action: english.blog_rail_action,
    href: "/docs/getting-started",
  });
});

test("an article can customize the rail title", () => {
  expect(blogRailCta({ title: "Review a command" })).toMatchObject({
    title: "Review a command",
    text: english.blog_rail_text,
    action: english.blog_rail_action,
    href: "/docs/getting-started",
  });
});

test.each([
  ["en", "/docs/getting-started"],
  ["zh-Hans", "/zh/docs/getting-started"],
  ["ja", "/ja/docs/getting-started"],
  ["pt-BR", "/pt-br/docs/getting-started"],
] as const)("the %s blog rail links to its getting started guide", (locale, href) => {
  const previous = getLocale;
  overwriteGetLocale(() => locale);
  try {
    expect(blogRailCta({ title: "Pontia" }).href).toBe(href);
  } finally {
    overwriteGetLocale(previous);
  }
});
