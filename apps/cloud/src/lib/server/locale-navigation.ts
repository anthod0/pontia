import { apiRoot, languageCookie } from "../locales";
import {
  baseLocale,
  deLocalizeUrl,
  extractLocaleFromHeader,
  extractLocaleFromUrl,
  isLocale,
  localizeUrl,
} from "../paraglide/runtime";

const pagePaths =
  /^\/(?:$|docs(?:\/|$)|changelog(?:\/|$)|blog(?:\/|$)|login\/?$|device\/?$|settings(?:\/|$)|auth\/account-conflict\/?$)/;
const privatePagePaths = /^\/(?:login\/?$|device\/?$|settings(?:\/|$)|auth\/account-conflict\/?$)/;
const negotiatedVary = "Cookie, Accept-Language, Accept";

export async function localeNavigation(
  request: Request,
  resolve: () => Promise<Response>,
): Promise<Response> {
  const url = new URL(request.url);
  const root = apiRoot(url.pathname);
  if (root) {
    return root === "/api" ? resolve() : new Response(null, { status: 404 });
  }
  const path = deLocalizeUrl(url).pathname;
  if (
    !["GET", "HEAD"].includes(request.method) ||
    !request.headers.get("accept")?.includes("text/html") ||
    request.headers.get("purpose") === "prefetch" ||
    request.headers.get("sec-purpose")?.includes("prefetch") ||
    !pagePaths.test(path) ||
    path.includes(".") ||
    path === "/settings/edges/health"
  ) {
    return resolve();
  }

  const saved = request.headers
    .get("cookie")
    ?.split(";")
    .map((cookie) => cookie.trim())
    .find((cookie) => cookie.startsWith(`${languageCookie.name}=`))
    ?.slice(languageCookie.name.length + 1);
  const urlLocale = extractLocaleFromUrl(url)!;
  let locale = urlLocale;
  if (urlLocale === baseLocale) {
    // The site's Chinese and Portuguese translations use script/region locale IDs.
    const languages = (request.headers.get("accept-language") ?? "").replace(
      /(^|,)\s*(zh|pt)(?:-[a-z0-9]+)*(?=\s*(?:;|,|$))/gi,
      (_, separator: string, language: string) =>
        `${separator}${language.toLowerCase() === "zh" ? "zh-Hans" : "pt-BR"}`,
    );
    locale = isLocale(saved)
      ? saved
      : (extractLocaleFromHeader(new Request(url, { headers: { "accept-language": languages } })) ??
        baseLocale);
  }

  const target = localizeUrl(url, { locale });
  if (target.href !== url.href) {
    return new Response(null, {
      status: 302,
      headers: {
        location: target.href,
        "cache-control": "private, no-store",
        vary: negotiatedVary,
      },
    });
  }

  const response = await resolve();
  const privateResponse = privatePagePaths.test(path) || response.headers.has("set-cookie");
  if (!response.ok || !response.headers.get("content-type")?.includes("text/html")) {
    if (privateResponse) {
      const result = new Response(response.body, response);
      result.headers.set("cache-control", "private, no-store");
      return result;
    }
    return response;
  }
  const result = new Response(response.body, response);
  if (saved !== locale) {
    result.headers.append(
      "set-cookie",
      `${languageCookie.name}=${locale}; Path=/; Max-Age=${languageCookie.maxAge}; SameSite=Lax${url.protocol === "https:" ? "; Secure" : ""}`,
    );
  }
  if (privateResponse || result.headers.has("set-cookie")) {
    result.headers.set("cache-control", "private, no-store");
  } else if (urlLocale === baseLocale) {
    result.headers.append("vary", negotiatedVary);
  }
  return result;
}
