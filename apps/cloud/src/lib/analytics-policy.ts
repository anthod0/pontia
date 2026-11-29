export const analyticsEvents = [
  "$pageview",
  "github_link_clicked",
  "install_command_copied",
  "dashboard_link_clicked",
  "account_link_clicked",
] as const;

export type AnalyticsEvent = (typeof analyticsEvents)[number];

const analyticsEventSet = new Set<string>(analyticsEvents);

export function isAnalyticsEvent(event: string): event is AnalyticsEvent {
  return analyticsEventSet.has(event);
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
