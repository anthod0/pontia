import { expect, test } from "bun:test";
import {
  analyticsEvents,
  installCommandAnalytics,
  isAnalyticsEvent,
  isPublicAnalyticsPath,
  linkAnalytics,
  parseAnalyticsPlacement,
} from "../src/lib/analytics-policy";

test.each([
  "/",
  "/blog",
  "/blog/control-codex-cli-from-your-phone",
  "/docs",
  "/docs/getting-started",
  "/privacy",
  "/terms",
])("enables analytics on public page %s", (pathname) => {
  expect(isPublicAnalyticsPath(pathname)).toBeTrue();
});

test.each([
  "/login",
  "/device",
  "/auth/account-conflict",
  "/settings",
  "/settings/account",
  "/api/auth/me",
])("keeps analytics off private page %s", (pathname) => {
  expect(isPublicAnalyticsPath(pathname)).toBeFalse();
});

test("allows only the intended PostHog events", () => {
  expect(analyticsEvents).toEqual([
    "$pageview",
    "github_link_clicked",
    "install_command_copied",
    "dashboard_link_clicked",
    "account_link_clicked",
    "get_started_clicked",
  ]);
  expect(analyticsEvents.every(isAnalyticsEvent)).toBeTrue();
  expect(isAnalyticsEvent("$pageleave")).toBeFalse();
  expect(isAnalyticsEvent("$autocapture")).toBeFalse();
  expect(isAnalyticsEvent("$web_vitals")).toBeFalse();
});

test("keeps CTA placement on explicit link events", () => {
  expect(
    linkAnalytics("https://pontia.dev/docs/getting-started", "get_started_clicked", "blog_rail"),
  ).toEqual({
    event: "get_started_clicked",
    properties: { placement: "blog_rail" },
  });
});

test("accepts only declared analytics placements at the DOM boundary", () => {
  expect(parseAnalyticsPlacement("header")).toBe("header");
  expect(parseAnalyticsPlacement("blog_code")).toBe("blog_code");
  expect(parseAnalyticsPlacement("unknown")).toBeUndefined();
  expect(parseAnalyticsPlacement()).toBeUndefined();
});

test("tracks only the Pontia GitHub repository", () => {
  expect(linkAnalytics("https://github.com/anthod0/pontia", undefined, "blog_body")).toEqual({
    event: "github_link_clicked",
    properties: { placement: "blog_body" },
  });
  expect(linkAnalytics("https://github.com/anthod0/pontia/")).toEqual({
    event: "github_link_clicked",
    properties: undefined,
  });
  expect(linkAnalytics("https://github.com/anthod0/pontia/issues/123")).toEqual({
    event: "github_link_clicked",
    properties: undefined,
  });
  expect(linkAnalytics("https://github.com/other/project")).toBeUndefined();
  expect(linkAnalytics("https://github.com/anthod0/pontia-tools")).toBeUndefined();
});

test("tracks dashboard links with their placement", () => {
  expect(linkAnalytics("https://app.pontia.dev/studio", undefined, "blog_body")).toEqual({
    event: "dashboard_link_clicked",
    properties: { placement: "blog_body" },
  });
});

test("tracks copied Pontia CLI commands only when a placement is assigned", () => {
  expect(installCommandAnalytics("npx @pontia/cli init", "blog_code")).toEqual({
    event: "install_command_copied",
    properties: { placement: "blog_code" },
  });
  expect(installCommandAnalytics("npm install example", "blog_code")).toBeUndefined();
  expect(installCommandAnalytics("npx @pontia/cli init")).toBeUndefined();
});
