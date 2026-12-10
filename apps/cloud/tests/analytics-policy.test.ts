import { expect, test } from "bun:test";
import {
  analyticsEvents,
  analyticsPrivacyConfig,
  attributionPath,
  contentEngaged,
  missingPagePath,
  filterAnalyticsEvent,
  visitAttribution,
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
])("excludes %s from general public-page analytics", (pathname) => {
  expect(isPublicAnalyticsPath(pathname)).toBeFalse();
});

test("allows only the intended PostHog events", () => {
  expect(analyticsEvents).toEqual([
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
  ]);
  expect(analyticsEvents.every(isAnalyticsEvent)).toBeTrue();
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

test("tracks successful docs installer copies by placement alone", () => {
  for (const command of [
    "npx @pontia/cli install",
    "curl -fsSL https://get.pontia.dev/install.sh | sh",
  ]) {
    expect(installCommandAnalytics(command, parseAnalyticsPlacement("docs_code"))).toEqual({
      event: "install_command_copied",
      properties: { placement: "docs_code" },
    });
  }
  expect(installCommandAnalytics("pontia status", "docs_code")).toBeUndefined();
});

test("uses only published content paths for signup attribution", () => {
  const content = new Set(["/blog/intro", "/docs/getting-started"]);
  const landing = attributionPath("/blog/intro", content);
  const from = attributionPath("/docs/getting-started", content);
  expect(visitAttribution("/login", landing, from)).toEqual({
    path: "/login",
    landing_path: "/blog/intro",
    from_path: "/docs/getting-started",
  });
  expect(visitAttribution("/login", undefined, null)).toEqual({
    path: "/login",
    landing_path: "/login",
    from_path: null,
  });
  expect(attributionPath("/docs/foo@example.com", content)).toBe("/[other]");
  expect(attributionPath("/settings/devices", content)).toBe("/[other]");
});

test("redacts missing paths and omits private 404s", () => {
  expect(missingPagePath("/docs/customer@example.com")).toBe("/docs/[not-found]");
  expect(missingPagePath("/blog/secret")).toBe("/blog/[not-found]");
  expect(missingPagePath("/unexpected/secret")).toBe("/[not-found]");
  expect(missingPagePath("/api/auth/secret")).toBeUndefined();
  expect(missingPagePath("/settings/secret")).toBeUndefined();
});

test("signup permits only a sanitized pageview and the signup event", () => {
  const raw = {
    uuid: "id",
    event: "$pageview",
    properties: {
      distinct_id: "anonymous",
      $session_id: "visit",
      $current_url: "secret",
      $referrer: "secret",
      $title: "secret",
      utm_source: "secret",
    },
    $set_once: { $initial_current_url: "secret" },
  };
  for (const event of analyticsEvents) {
    const result = filterAnalyticsEvent(
      { ...raw, event },
      "signup",
      "https://pontia.dev",
      "/login",
    );
    if (event === "$pageview" || event === "signup_page_viewed") {
      expect(result?.properties).toEqual({
        distinct_id: "anonymous",
        $session_id: "visit",
        $current_url: "https://pontia.dev/login",
        $pathname: "/login",
      });
      expect(result?.$set_once).toBeUndefined();
    } else expect(result).toBeNull();
  }
  expect(
    filterAnalyticsEvent({ ...raw, event: "$pageleave" }, "public", "https://pontia.dev", "/blog"),
  ).toBeTruthy();
  expect(filterAnalyticsEvent(raw, "missing", "https://pontia.dev", "/[not-found]")).toBeNull();
});

test("requires a scroll and either 75% depth or the elapsed reading timer", () => {
  expect(contentEngaged(undefined, true)).toBeFalse();
  expect(contentEngaged(0.74, false)).toBeFalse();
  expect(contentEngaged(0.75, false)).toBeTrue();
  expect(contentEngaged(0.01, true)).toBeTrue();
});

test("keeps the public pageview referring domain without identifiers in the URL", () => {
  const event = filterAnalyticsEvent(
    {
      uuid: "id",
      event: "$pageview",
      properties: { $referrer: "https://user:password@search.example/private?token=private" },
    },
    "public",
    "https://pontia.dev",
    "/docs",
  );
  expect(event?.properties.$referrer).toBe("https://search.example");
  expect(event?.properties.$referring_domain).toBe("search.example");
});

test("keeps identity tab-scoped and limits automatic capture to pageleave", () => {
  expect(analyticsPrivacyConfig(true)).toMatchObject({
    persistence: "sessionStorage",
    person_profiles: "never",
    capture_pageleave: true,
    capture_pageview: false,
    autocapture: false,
    disable_session_recording: true,
    capture_heatmaps: false,
    capture_exceptions: false,
  });
  expect(analyticsPrivacyConfig(false).persistence).toBe("memory");
});

test.each([
  ["TypeError", "onerror", "TypeError", "Uncaught error"],
  ["user@example.com", "onunhandledrejection", "Error", "Unhandled promise rejection"],
])("reports only safe public exception details for %s", (error_type, mechanism, type, value) => {
  const raw = {
    uuid: "id",
    event: "$exception",
    properties: {
      error_type,
      mechanism,
      $exception_list: [{ value: "secret" }],
      $exception_steps: ["secret"],
      $current_url: "secret",
    },
  };
  expect(filterAnalyticsEvent(raw, "public", "https://pontia.dev", "/docs")?.properties).toEqual({
    $exception_list: [{ type, value, mechanism: { type: mechanism, handled: false } }],
    $current_url: "https://pontia.dev/docs",
    $pathname: "/docs",
  });
  expect(filterAnalyticsEvent(raw, "missing", "https://pontia.dev", "/[not-found]")).toBeNull();
});
