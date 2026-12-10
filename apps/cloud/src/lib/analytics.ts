import { docSlugs, postSlugs } from "$lib/content";
import { pageLocale } from "$lib/page-locale";
import { deLocalizeUrl, type Locale } from "$lib/paraglide/runtime";
import {
  analyticsPrivacyConfig,
  filterAnalyticsEvent,
  attributionPath,
  missingPagePath,
  visitAttribution,
  contentEngaged,
  type AnalyticsCapture,
  isPublicAnalyticsPath,
  linkAnalytics,
  parseAnalyticsPlacement,
  type AnalyticsEvent,
  type AnalyticsPlacement,
} from "$lib/analytics-policy";
import type { CaptureResult, PostHog } from "posthog-js/dist/module.slim.no-external";

let client: Promise<PostHog> | undefined;
const projectKey = import.meta.env.VITE_POSTHOG_KEY;
const apiHost = import.meta.env.VITE_POSTHOG_HOST;
const uiHost = import.meta.env.VITE_POSTHOG_UI_HOST;

const published = new Set([
  ...docSlugs.map((slug) => `/docs/${slug}`),
  ...postSlugs.map((slug) => `/blog/${slug}`),
]);
let currentPage:
  | { pathname: string; path: string; kind: "public" | "missing" | "signup" }
  | undefined;
let landing: string | undefined;
let previous: string | undefined;
let sessionStorageAvailable = false;

function allowedEvent(event: CaptureResult): CaptureResult | null {
  if (!currentPage || currentPage.pathname !== location.pathname) return null;
  return filterAnalyticsEvent(event, currentPage.kind, location.origin, currentPage.path);
}

async function loadClient(): Promise<PostHog | null> {
  if (!projectKey || !apiHost) return null;
  if (client) return client;

  client = import("posthog-js/dist/module.slim.no-external").then(({ default: posthog }) => {
    posthog.init(projectKey, {
      api_host: apiHost,
      ui_host: uiHost || undefined,
      ...analyticsPrivacyConfig(sessionStorageAvailable),
      get_current_url: () => location.origin + (currentPage?.path ?? "/[other]"),
      request_batching: false,
      before_send: allowedEvent,
    });
    return posthog;
  });

  return client;
}

function normalizedPath(url: URL) {
  return deLocalizeUrl(url).pathname.replace(/\/$/, "") || "/";
}

function recordVisit(path: string, referrer: URL | null, from: URL | null) {
  let storage: Storage | undefined;
  try {
    storage = window.sessionStorage;
    landing ??= storage.getItem("pontia.analytics.landing") ?? undefined;
    previous ??= storage.getItem("pontia.analytics.previous") ?? undefined;
  } catch {
    // Browser storage can be disabled. In-memory attribution still covers client navigation.
  }
  let source: string | null = null;
  if (referrer?.origin === location.origin) {
    source = attributionPath(!from && previous ? previous : normalizedPath(referrer), published);
  }
  const visit = visitAttribution(path, landing && attributionPath(landing, published), source);
  landing = visit.landing_path;
  previous = path;
  try {
    storage?.setItem("pontia.analytics.landing", landing);
    storage?.setItem("pontia.analytics.previous", previous);
    sessionStorageAvailable = !!storage;
  } catch {
    // Continue with the in-memory visit if storage is full.
  }
  return visit;
}

export function captureNavigation(url: URL, status: number, from: URL | null) {
  currentPage = undefined;
  if (!projectKey || !apiHost) return;
  const path = normalizedPath(url);
  const safe = attributionPath(path, published);
  const referrer = from ?? (document.referrer ? new URL(document.referrer) : null);
  const visit = recordVisit(safe, referrer, from);
  const source =
    referrer && ["http:", "https:"].includes(referrer.protocol)
      ? referrer.origin + (visit.from_path ?? "")
      : null;

  if (status === 404) {
    const missing = missingPagePath(path);
    if (!missing) return;
    currentPage = { pathname: url.pathname, path: missing, kind: "missing" };
    void send("page_not_found", {
      path: missing,
      referrer: visit.from_path ?? source,
    });
    return;
  }
  if (status !== 200) return;
  if (path === "/login") {
    currentPage = { pathname: url.pathname, path, kind: "signup" };
    void send("$pageview");
    void send("signup_page_viewed", visit);
    return;
  }
  if (!isPublicAnalyticsPath(path) || safe === "/[other]") return;
  currentPage = { pathname: url.pathname, path: url.pathname, kind: "public" };
  void send("$pageview", source ? { $referrer: source } : undefined);
  const stopErrors = watchPublicErrors();
  let stopEngagement: (() => void) | undefined;
  if (published.has(path) || path === "/docs") {
    const content_type = path.startsWith("/blog/") ? "blog" : "docs";
    stopEngagement = watchContentEngagement(() => {
      void send("content_engaged", { content_type, path, locale: pageLocale(url) });
    });
  }
  return () => {
    stopErrors();
    stopEngagement?.();
  };
}

function watchPublicErrors() {
  function report(error: unknown, mechanism: "onerror" | "onunhandledrejection") {
    void send("$exception", {
      error_type: error instanceof Error ? error.name : "Error",
      mechanism,
    });
  }
  function onError(event: ErrorEvent) {
    report(event.error, "onerror");
  }
  function onRejection(event: PromiseRejectionEvent) {
    report(event.reason, "onunhandledrejection");
  }
  window.addEventListener("error", onError);
  window.addEventListener("unhandledrejection", onRejection);
  return () => {
    window.removeEventListener("error", onError);
    window.removeEventListener("unhandledrejection", onRejection);
  };
}

function watchContentEngagement(onEngaged: () => void) {
  let elapsed = false;
  let depth: number | undefined;
  const timer = window.setTimeout(() => {
    elapsed = true;
    check();
  }, 30_000);
  function check() {
    if (!contentEngaged(depth, elapsed)) return;
    cleanup();
    onEngaged();
  }
  function onScroll() {
    if (window.scrollY <= 0) return;
    const distance = document.documentElement.scrollHeight - window.innerHeight;
    depth = distance > 0 ? window.scrollY / distance : 0;
    check();
  }
  function cleanup() {
    window.clearTimeout(timer);
    window.removeEventListener("scroll", onScroll);
  }
  window.addEventListener("scroll", onScroll, { passive: true });
  return cleanup;
}

type PublicProperties =
  | { placement: AnalyticsPlacement }
  | { from: Locale; to: Locale }
  | { slug: string };

async function send(event: AnalyticsEvent, properties?: Record<string, unknown>) {
  const page = currentPage;
  const sdk = await loadClient();
  if (page && page === currentPage) {
    sdk?.capture(
      event,
      properties,
      event === "locale_switched" ? { transport: "sendBeacon" } : undefined,
    );
  }
}

export function capturePublicEvent(
  event:
    | AnalyticsCapture["event"]
    | "account_link_clicked"
    | "locale_switched"
    | "blog_post_clicked",
  properties?: PublicProperties,
) {
  if (currentPage?.kind === "public") return send(event, properties);
}

export function capturePublicLinkClick(event: MouseEvent): void {
  if (!(event.target instanceof Element)) return;
  const link = event.target.closest("a");
  if (!link || currentPage?.kind !== "public") return;

  const analytics = linkAnalytics(
    new URL(link.href, window.location.href).href,
    link.dataset.analyticsEvent,
    parseAnalyticsPlacement(link.dataset.analyticsPlacement),
  );
  if (analytics) void capturePublicEvent(analytics.event, analytics.properties);
}
