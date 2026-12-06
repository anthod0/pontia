import markdown from "../../../../../CHANGELOG.md?raw";
import { parseReleases } from "$lib/server/changelog";

export const prerender = true;
const releases = parseReleases(markdown);

export const load = () => ({ releases });
