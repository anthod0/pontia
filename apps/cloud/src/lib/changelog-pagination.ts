import { error } from "@sveltejs/kit";

export const releasesPerPage = 30;

export function changelogPath(page: number) {
  return page === 1 ? "/changelog" : `/changelog/${page}`;
}

export function changelogListing<T>(releases: T[], parameter?: string) {
  const total = releases.length;
  const pageCount = Math.max(1, Math.ceil(total / releasesPerPage));
  const page = parameter === undefined ? 1 : Number(parameter);
  if (parameter !== undefined && (!/^[1-9]\d*$/.test(parameter) || page < 2 || page > pageCount)) {
    error(404, "Changelog page not found");
  }
  const offset = (page - 1) * releasesPerPage;
  const end = Math.min(offset + releasesPerPage, total);
  return {
    page,
    pageCount,
    start: total ? offset + 1 : 0,
    end,
    total,
    releases: releases.slice(offset, end),
  };
}
