import type { CaptureResult } from "posthog-js/dist/module.slim.no-external";

export function analyticsPrivacyConfig(sessionStorageAvailable: boolean) {
  return {
    persistence: sessionStorageAvailable ? "sessionStorage" : "memory",
    save_referrer: false,
    save_campaign_params: false,
    person_profiles: "never",
    autocapture: false,
    capture_pageview: false,
    capture_pageleave: true,
    capture_dead_clicks: false,
    // Public routes attach their own error listeners so private errors never enter the SDK.
    capture_exceptions: false,
    capture_heatmaps: false,
    capture_performance: false,
    disable_session_recording: true,
    disable_surveys: true,
    disable_surveys_automatic_display: true,
    disable_product_tours: true,
    disable_conversations: true,
    disable_web_experiments: true,
    disable_external_dependency_loading: true,
    advanced_disable_flags: true,
    advanced_disable_feature_flags: true,
  } as const;
}

export const analyticsEvents = [
  "$pageview",
  "$pageleave",
  "$exception",
  "content_engaged",
  "page_not_found",
  "locale_switched",
  "blog_post_clicked",
  "signup_page_viewed",
  "github_link_clicked",
  "install_command_copied",
  "dashboard_link_clicked",
  "account_link_clicked",
  "get_started_clicked",
] as const;

export type AnalyticsEvent = (typeof analyticsEvents)[number];

export const analyticsPlacements = [
  "header",
  "blog_rail",
  "blog_strip",
  "blog_code",
  "docs_code",
  "blog_body",
  "hero",
  "wherever",
] as const;

export type AnalyticsPlacement = (typeof analyticsPlacements)[number];

const analyticsEventSet = new Set<string>(analyticsEvents);
const analyticsPlacementSet = new Set<string>(analyticsPlacements);

export function isAnalyticsEvent(event: string): event is AnalyticsEvent {
  return analyticsEventSet.has(event);
}

export function parseAnalyticsPlacement(value?: string): AnalyticsPlacement | undefined {
  return value && analyticsPlacementSet.has(value) ? (value as AnalyticsPlacement) : undefined;
}

export interface AnalyticsCapture {
  event:
    | "install_command_copied"
    | "github_link_clicked"
    | "dashboard_link_clicked"
    | "get_started_clicked";
  properties?: { placement: AnalyticsPlacement };
}

export function installCommandAnalytics(
  code: string,
  placement?: AnalyticsPlacement,
): AnalyticsCapture | undefined {
  if (
    !placement ||
    !(code.includes("@pontia/cli") || code.includes("https://get.pontia.dev/install.sh"))
  )
    return;
  return {
    event: "install_command_copied",
    properties: { placement },
  };
}

export function linkAnalytics(
  href: string,
  explicitEvent?: string,
  placement?: AnalyticsPlacement,
): AnalyticsCapture | undefined {
  if (
    explicitEvent === "get_started_clicked" ||
    explicitEvent === "dashboard_link_clicked" ||
    explicitEvent === "github_link_clicked"
  ) {
    return {
      event: explicitEvent,
      properties: placement ? { placement } : undefined,
    };
  }

  const url = new URL(href);
  const pathname = url.pathname.toLowerCase().replace(/\/$/, "");
  if (
    url.hostname === "github.com" &&
    (pathname === "/anthod0/pontia" || pathname.startsWith("/anthod0/pontia/"))
  ) {
    return {
      event: "github_link_clicked",
      properties: placement ? { placement } : undefined,
    };
  }
  if (url.hostname === "app.pontia.dev") {
    return {
      event: "dashboard_link_clicked",
      properties: placement ? { placement } : undefined,
    };
  }
}

export function isPublicAnalyticsPath(pathname: string): boolean {
  return (
    pathname === "/" ||
    pathname === "/privacy" ||
    pathname === "/terms" ||
    pathname === "/blog" ||
    pathname.startsWith("/blog/") ||
    pathname === "/docs" ||
    pathname.startsWith("/docs/")
  );
}

/** Unknown and private path segments can contain identifiers, even without a query string. */
export function attributionPath(path: string, published: ReadonlySet<string>): string {
  if (
    published.has(path) ||
    ["/", "/login", "/privacy", "/terms", "/blog", "/docs", "/changelog"].includes(path)
  )
    return path;
  if (/^\/(blog\/page|changelog)\/[1-9]\d{0,3}$/.test(path)) return path;
  return "/[other]";
}

export function missingPagePath(path: string): string | undefined {
  if (/^\/(api|auth|settings|device|login|download)(\/|$)/.test(path)) return;
  if (path.startsWith("/docs/")) return "/docs/[not-found]";
  if (path.startsWith("/blog/")) return "/blog/[not-found]";
  return "/[not-found]";
}

export function visitAttribution(path: string, landing: string | undefined, from: string | null) {
  return { path, landing_path: landing ?? path, from_path: from };
}

export function contentEngaged(scrollDepth: number | undefined, elapsed: boolean): boolean {
  return scrollDepth !== undefined && (scrollDepth >= 0.75 || elapsed);
}

// The SDK adds URL, referrer, title and campaign fields after capture(), even for custom events.
const safeProperties = new Set([
  "token",
  "distinct_id",
  "$device_id",
  "$session_id",
  "$window_id",
  "$lib",
  "$lib_version",
  "$process_person_profile",
  "$is_identified",
  "$browser",
  "$browser_version",
  "$os",
  "$device_type",
  "$screen_height",
  "$screen_width",
  "$viewport_height",
  "$viewport_width",
  "$pageview_id",
  "$prev_pageview_id",
  "$prev_pageview_duration",
  "$prev_pageview_max_scroll_percentage",
  "placement",
  "content_type",
  "path",
  "locale",
  "from",
  "to",
  "slug",
  "referrer",
  "landing_path",
  "from_path",
]);

const standardErrorTypes = new Set([
  "Error",
  "TypeError",
  "ReferenceError",
  "RangeError",
  "SyntaxError",
  "URIError",
  "EvalError",
  "AggregateError",
]);

export function filterAnalyticsEvent(
  event: CaptureResult,
  kind: "public" | "missing" | "signup",
  origin: string,
  path: string,
): CaptureResult | null {
  if (!isAnalyticsEvent(event.event)) return null;
  if (kind === "signup" && event.event !== "$pageview" && event.event !== "signup_page_viewed")
    return null;
  if (event.event === "signup_page_viewed" && kind !== "signup") return null;
  if ((event.event === "page_not_found") !== (kind === "missing")) return null;
  const properties = Object.fromEntries(
    Object.entries(event.properties).filter(([key]) => safeProperties.has(key)),
  );
  if (event.event === "$exception") {
    const { error_type, mechanism } = event.properties;
    if (mechanism !== "onerror" && mechanism !== "onunhandledrejection") return null;
    properties.$exception_list = [
      {
        type: standardErrorTypes.has(error_type) ? error_type : "Error",
        value: mechanism === "onerror" ? "Uncaught error" : "Unhandled promise rejection",
        mechanism: { type: mechanism, handled: false },
      },
    ];
  }
  if (
    kind === "public" &&
    event.event === "$pageview" &&
    typeof event.properties.$referrer === "string"
  ) {
    // Keep acquisition reporting, but only use a web origin from the SDK referrer.
    const referrer = URL.parse(event.properties.$referrer);
    if (referrer && (referrer.protocol === "https:" || referrer.protocol === "http:")) {
      properties.$referrer = referrer.origin;
      properties.$referring_domain = referrer.hostname;
    }
  }
  return {
    uuid: event.uuid,
    timestamp: event.timestamp,
    event: event.event,
    properties: { ...properties, $current_url: origin + path, $pathname: path },
  };
}
