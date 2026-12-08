import { m } from "$lib/paraglide/messages";
import { getLocale, localizeHref } from "$lib/paraglide/runtime";

interface BlogCta {
  title?: string;
  text?: string;
}

export interface BlogPostMetadata {
  title: string;
  description: string;
  /** ISO date, `YYYY-MM-DD`. */
  published: string;
  /** ISO date, `YYYY-MM-DD`, when the content changed after publication. */
  updated?: string;
  cta?: BlogCta;
}

export interface BlogPost extends BlogPostMetadata {
  slug: string;
}

export function blogRailCta(cta?: BlogCta) {
  return {
    title: cta?.title ?? m.blog_rail_title(),
    text: cta?.text ?? m.blog_rail_text(),
    action: m.blog_rail_action(),
    href: localizeHref("/docs/getting-started"),
  };
}

export function formatDate(date: string): string {
  return new Date(`${date}T00:00:00Z`).toLocaleDateString(getLocale(), {
    year: "numeric",
    month: "long",
    day: "numeric",
    timeZone: "UTC",
  });
}
