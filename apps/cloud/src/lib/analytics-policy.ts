export const analyticsEvents = [
  "$pageview",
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
  event: Exclude<AnalyticsEvent, "$pageview">;
  properties?: { placement: AnalyticsPlacement };
}

export function installCommandAnalytics(
  code: string,
  placement?: AnalyticsPlacement,
): AnalyticsCapture | undefined {
  if (!placement || !code.includes("@pontia/cli")) return;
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
  if (explicitEvent && isAnalyticsEvent(explicitEvent) && explicitEvent !== "$pageview") {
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
