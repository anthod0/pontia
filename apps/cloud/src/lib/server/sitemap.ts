import { blogPageCount, blogPagePath } from "$lib/blog-listing";
import { locales, localizeHref } from "$lib/paraglide/runtime";
import type { BlogPost } from "$lib/blog";
import { siteOrigin as origin } from "$lib/site";

function entry(path: string): string {
  const alternates = [
    ...locales.map(
      (locale) =>
        `<xhtml:link rel="alternate" hreflang="${locale}" href="${origin}${localizeHref(path, { locale })}"/>`,
    ),
    `<xhtml:link rel="alternate" hreflang="x-default" href="${origin}${path}"/>`,
  ].join("");
  // Keep sitemap entries date-free; <lastmod> is intentionally omitted.
  return locales
    .map((locale) => {
      const loc = `<loc>${origin}${localizeHref(path, { locale })}</loc>`;
      return `  <url>${loc}${alternates}</url>`;
    })
    .join("\n");
}

export function renderSitemap(docSlugs: string[], posts: BlogPost[]): string {
  const urls = [
    entry("/"),
    entry("/use-cases/parallel-coding-bots"),
    ...docSlugs.toSorted().map((slug) => entry(slug ? `/docs/${slug}` : "/docs")),
    entry("/changelog"),
    ...Array.from({ length: blogPageCount(posts.length) }, (_, index) =>
      entry(blogPagePath(index + 1)),
    ),
    ...posts.map((post) => entry(`/blog/${post.slug}`)),
  ];
  return `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">
${urls.join("\n")}
</urlset>
`;
}
