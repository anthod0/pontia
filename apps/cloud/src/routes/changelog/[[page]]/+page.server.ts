import markdown from "../../../../../../CHANGELOG.md?raw";
import { changelogListing, releasesPerPage } from "$lib/changelog-pagination";
import { parseReleases } from "$lib/server/changelog";
import type { PageServerLoad } from "./$types";

export const prerender = true;

const releases = parseReleases(markdown);
const versionPages = Object.fromEntries(
  releases.map(({ version }, index) => [version, Math.floor(index / releasesPerPage) + 1]),
);

export const load: PageServerLoad = ({ params }) => ({
  ...changelogListing(releases, params.page),
  versionPages,
});
