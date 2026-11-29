import { deLocalizeUrl } from "$lib/paraglide/runtime";
import {
  isAnalyticsEvent,
  isPublicAnalyticsPath,
  type AnalyticsEvent,
} from "$lib/analytics-policy";
import type { CaptureResult, PostHog } from "posthog-js/dist/module.slim.no-external";

let client: Promise<PostHog | null> | undefined;
const projectKey = import.meta.env.VITE_POSTHOG_KEY;
const apiHost = import.meta.env.VITE_POSTHOG_HOST;
const uiHost = import.meta.env.VITE_POSTHOG_UI_HOST;

function allowedEvent(event: CaptureResult): CaptureResult | null {
  return isAnalyticsEvent(event.event) ? event : null;
}

async function loadClient(): Promise<PostHog | null> {
  if (!projectKey || !apiHost) return null;
  if (client) return client;

  client = import("posthog-js/dist/module.slim.no-external").then(({ default: posthog }) => {
    posthog.init(projectKey, {
      api_host: apiHost,
      ui_host: uiHost || undefined,
      persistence: "memory",
      person_profiles: "never",
      autocapture: false,
      capture_pageview: false,
      capture_pageleave: false,
      capture_dead_clicks: false,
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
      request_batching: false,
      before_send: allowedEvent,
    });
    return posthog;
  });

  return client;
}

function publicPath(url: URL): boolean {
  return isPublicAnalyticsPath(deLocalizeUrl(url).pathname);
}

export async function capturePageview(url: URL): Promise<void> {
  if (!publicPath(url)) return;
  (await loadClient())?.capture("$pageview", { $current_url: url.href });
}

export async function capturePublicEvent(
  event: Exclude<AnalyticsEvent, "$pageview">,
): Promise<void> {
  if (!publicPath(new URL(window.location.href))) return;
  (await loadClient())?.capture(event);
}

export function capturePublicLinkClick(event: MouseEvent): void {
  if (!(event.target instanceof Element)) return;
  const link = event.target.closest("a");
  if (!link || !publicPath(new URL(window.location.href))) return;

  const eventName = link.dataset.analyticsEvent;
  if (eventName && isAnalyticsEvent(eventName) && eventName !== "$pageview") {
    void capturePublicEvent(eventName);
    return;
  }

  const hostname = new URL(link.href, window.location.href).hostname;
  if (hostname === "github.com") {
    void capturePublicEvent("github_link_clicked");
  } else if (hostname === "app.pontia.dev") {
    void capturePublicEvent("dashboard_link_clicked");
  }
}
