import { error } from "@sveltejs/kit";
import type { BlogPost } from "$lib/blog";

const pageSize = 6;

export function blogPageCount(total: number) {
  return Math.max(1, Math.ceil(total / pageSize));
}

export function blogPagePath(page: number) {
  return page === 1 ? "/blog" : `/blog/page/${page}`;
}

export function blogListing(posts: BlogPost[], locale: string, parameter?: string) {
  const total = posts.length;
  const pageCount = blogPageCount(total);
  const page = parameter === undefined ? 1 : Number(parameter);
  if (parameter !== undefined && (!/^[1-9]\d*$/.test(parameter) || page < 2 || page > pageCount)) {
    error(404, "Blog page not found");
  }

  const offset = (page - 1) * pageSize;
  const monthFormat = new Intl.DateTimeFormat(locale, {
    month: "long",
    year: "numeric",
    timeZone: "UTC",
  });
  const months = Object.entries(Object.groupBy(posts, (post) => post.published.slice(0, 7))).map(
    ([month, entries]) => ({
      month,
      label: monthFormat.format(new Date(`${month}-01T00:00:00Z`)),
      posts: entries!.map(({ slug, title }) => ({ slug, title })),
    }),
  );
  return {
    page,
    pageCount,
    total,
    months,
    start: total ? offset + 1 : 0,
    end: Math.min(offset + pageSize, total),
    posts: posts.slice(offset, offset + pageSize),
  };
}
