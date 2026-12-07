import { blogListing } from "$lib/blog-listing";
import { posts } from "$lib/server/blog";
import { pageLocale } from "$lib/page-locale";
import type { PageServerLoad } from "./$types";

export const load: PageServerLoad = ({ url, params }) => {
  const locale = pageLocale(url);
  return blogListing(posts(locale), locale, params.page);
};
