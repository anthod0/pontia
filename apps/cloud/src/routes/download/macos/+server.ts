import { macosDownload } from "$lib/server/macos-download";
import type { RequestHandler } from "./$types";

export const prerender = false;

export const GET: RequestHandler = ({ fetch }) => macosDownload(fetch);
