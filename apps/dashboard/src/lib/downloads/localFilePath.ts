export type LocalFileLink = { path: string; anchor: string | null };

const LINE_SUFFIX = /:\d+(?::\d+)?$/;
const LINE_FRAGMENT = /^L\d+(?:C\d+)?(?:-L?\d+(?:C\d+)?)?$/;
const SCHEME = /^[a-z][a-z\d+.-]*:/i;
export const rasterTypes = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  gif: "image/gif",
  webp: "image/webp",
  avif: "image/avif",
  bmp: "image/bmp",
  ico: "image/x-icon",
};

// Keep the encoded path and fragment intact for the same handling as absolute links.
export function normalizeLocalFileUrl(href: string): string {
  return href.replace(/^file:\/\/(?:localhost)?(?=\/[^/\\])/i, "");
}

/**
 * Resolves a Markdown link to a local file. `base` is the absolute path of the
 * document containing the link, or a directory ending in `/`; without it only
 * absolute paths resolve.
 */
export function resolveLocalFileLink(
  href: string | undefined,
  base: string | null = null,
): LocalFileLink | null {
  if (!href) return null;
  href = normalizeLocalFileUrl(href);
  const hashIndex = href.indexOf("#");
  const target = (hashIndex < 0 ? href : href.slice(0, hashIndex)).replace(LINE_SUFFIX, "");
  const fragment = hashIndex < 0 ? "" : href.slice(hashIndex + 1);
  if (SCHEME.test(target) || target.startsWith("//") || target.startsWith("?")) return null;
  if (!target.startsWith("/") && !base) return null;
  if (!target && base?.endsWith("/")) return null;
  try {
    const url = new URL(target, base ? fileUrl(base) : "file:///");
    const path = decodeURIComponent(url.pathname);
    if (url.host || path.startsWith("//") || path.includes("\\") || path.includes("\0"))
      return null;
    const anchor = fragment && !LINE_FRAGMENT.test(fragment) ? decodeURIComponent(fragment) : null;
    return { path: path.replace(/\/+$/, "") || "/", anchor };
  } catch {
    return null;
  }
}

export function isImagePath(path: string): boolean {
  const dot = path.lastIndexOf(".");
  return dot >= 0 && Object.hasOwn(rasterTypes, path.slice(dot + 1).toLowerCase());
}

function fileUrl(path: string): string {
  return `file://${path.split("/").map(encodeURIComponent).join("/")}`;
}
