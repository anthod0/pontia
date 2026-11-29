import { expect, test } from "bun:test";
import {
  analyticsEvents,
  isAnalyticsEvent,
  isPublicAnalyticsPath,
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
  ]);
  expect(analyticsEvents.every(isAnalyticsEvent)).toBeTrue();
  expect(isAnalyticsEvent("$pageleave")).toBeFalse();
  expect(isAnalyticsEvent("$autocapture")).toBeFalse();
  expect(isAnalyticsEvent("$web_vitals")).toBeFalse();
});
