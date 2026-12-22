import { normalizeLocalFileUrl } from "../../../downloads/localFilePath";
export function externalImage(href: string): URL | null {
  if (!/^https:\/\/[^/\\\s]/i.test(href) || /[\\\s]/.test(href)) return null;
  const url = URL.parse(href);
  if (!url || url.username || url.password || href.slice(8).split(/[/?#]/, 1)[0].includes("@"))
    return null;
  const host = url.hostname.replace(/\.$/, "");
  // URL normalizes numeric and abbreviated IPv4 addresses before this check.
  if (
    host === location.hostname.replace(/\.$/, "") ||
    !host.includes(".") ||
    host.split(".").some((label) => !label) ||
    /(^|\.)(localhost|local|localdomain|internal|lan|home|home\.arpa)$/.test(host)
  )
    return null;
  if (/^\d+\.\d+\.\d+\.\d+$/.test(host)) {
    const [a, b] = host.split(".").map(Number);
    if (
      a === 0 ||
      a === 10 ||
      a === 127 ||
      a >= 224 ||
      (a === 100 && b >= 64 && b <= 127) ||
      (a === 169 && b === 254) ||
      (a === 172 && b >= 16 && b <= 31) ||
      (a === 192 && b === 168) ||
      (a === 198 && (b === 18 || b === 19))
    )
      return null;
  }
  return url;
}

export function localImagePath(href: string): string | null {
  try {
    const path = decodeURIComponent(normalizeLocalFileUrl(href).split(/[?#]/, 1)[0]);
    if (
      !path ||
      path.includes("\0") ||
      path.startsWith("//") ||
      path.includes("\\") ||
      /^\s*[a-z][\w+.-]*:/i.test(path)
    )
      return null;
    return path;
  } catch {
    return null;
  }
}

export function imageDimension(value: unknown): number | undefined {
  return /^[1-9]\d{0,4}$/.test(String(value)) ? Number(value) : undefined;
}
