import { expect, test } from "bun:test";
import { renderSitemap } from "../src/lib/server/sitemap";

test("publishes every language version with reciprocal alternates and an English default", () => {
  const sitemap = renderSitemap(
    ["setup", ""],
    [
      {
        slug: "news",
        title: "News",
        description: "News",
        published: "2026-10-01",
        updated: "2026-11-01",
      },
    ],
  );
  const entries = [...sitemap.matchAll(/<url>(.*?)<\/url>/g)].map((match) => match[1]);
  expect(entries).toHaveLength(28);
  for (const path of [
    "",
    "/use-cases/parallel-coding-bots",
    "/docs",
    "/docs/setup",
    "/blog",
    "/blog/news",
    "/changelog",
  ]) {
    const alternatives = [
      ["en", `https://pontia.dev${path || "/"}`],
      ["zh-Hans", `https://pontia.dev/zh${path}`],
      ["ja", `https://pontia.dev/ja${path}`],
      ["pt-BR", `https://pontia.dev/pt-br${path}`],
      ["x-default", `https://pontia.dev${path || "/"}`],
    ];
    for (const [, href] of alternatives.slice(0, 4)) {
      const entry = entries.find((entry) => entry.startsWith(`<loc>${href}</loc>`));
      expect(entry).toBeDefined();
      expect(
        [
          ...entry!.matchAll(/<xhtml:link rel="alternate" hreflang="([^"]+)" href="([^"]+)"\/>/g),
        ].map((match) => [match[1], match[2]]),
      ).toEqual(alternatives);
    }
  }
  expect(sitemap).not.toContain("<lastmod>");
});

test("preserves the source slug order", () => {
  const slugs = ["setup", "", "configuration"];
  renderSitemap(slugs, [
    {
      slug: "news",
      title: "News",
      description: "News",
      published: "2026-10-01",
    },
  ]);
  expect(slugs).toEqual(["setup", "", "configuration"]);
});

test("indexes localized pagination URLs up to the last page", () => {
  const posts = Array.from({ length: 7 }, (_, i) => ({
    slug: String(i),
    title: "News",
    description: "",
    published: "2026-12-01",
  }));
  const sitemap = renderSitemap([], posts);
  for (const prefix of ["", "/zh", "/ja", "/pt-br"]) {
    expect(sitemap).toContain(`<loc>https://pontia.dev${prefix}/blog/page/2</loc>`);
  }
  expect(sitemap).not.toContain("/blog/page/1");
  expect(sitemap).not.toContain("/blog/page/3");
});
