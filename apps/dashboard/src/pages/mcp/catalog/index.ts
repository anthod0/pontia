import type { McpServerInput, McpServerView } from "../../../api/types";
import type { Locale } from "$lib/i18n";

export const categories = ["development", "productivity", "business"] as const;

type Preset = {
  name: string;
  title: string;
  category: (typeof categories)[number];
  icon: "mono" | "color" | "badge";
  url: string;
  setup: { kind: "dcr" } | { kind: "github-device"; clientId: string };
};

const github = {
  name: "github",
  title: "GitHub",
  url: "https://api.githubcopilot.com/mcp/",
  category: "development",
  icon: "mono",
  setup: { kind: "github-device", clientId: "Iv23li3leWV0mYoLs0ES" },
} as const;

export function usesGithubDevice(server: McpServerInput | McpServerView) {
  if (server.transport !== "http" || server.auth_mode !== "oauth" || server.url !== github.url)
    return false;
  const oauth = server.oauth;
  if (!oauth || oauth.scopes?.length) return false;
  return "manual_client_id" in oauth
    ? oauth.manual_client_id === github.setup.clientId && !oauth.manual_client_secret_is_set
    : oauth.client_id === github.setup.clientId && !oauth.client_secret;
}

const presets = [
  {
    name: "cloudflare",
    category: "development",
    icon: "color",
    setup: { kind: "dcr" },
    title: "Cloudflare",
    url: "https://mcp.cloudflare.com/mcp",
  },
  {
    name: "notion",
    category: "productivity",
    icon: "mono",
    setup: { kind: "dcr" },
    title: "Notion",
    url: "https://mcp.notion.com/mcp",
  },
  github,
  {
    name: "linear",
    category: "productivity",
    icon: "color",
    setup: { kind: "dcr" },
    title: "Linear",
    url: "https://mcp.linear.app/mcp",
  },
  {
    name: "sentry",
    category: "development",
    icon: "mono",
    setup: { kind: "dcr" },
    title: "Sentry",
    url: "https://mcp.sentry.dev/mcp",
  },
  {
    name: "stripe",
    category: "business",
    icon: "color",
    setup: { kind: "dcr" },
    title: "Stripe",
    url: "https://mcp.stripe.com",
  },
  {
    name: "atlassian",
    category: "productivity",
    icon: "color",
    setup: { kind: "dcr" },
    title: "Atlassian",
    url: "https://mcp.atlassian.com/v2/mcp",
  },
  {
    name: "neon",
    category: "development",
    icon: "color",
    setup: { kind: "dcr" },
    title: "Neon",
    url: "https://mcp.neon.tech/mcp",
  },
  {
    name: "posthog",
    category: "business",
    icon: "badge",
    setup: { kind: "dcr" },
    title: "PostHog",
    url: "https://mcp.posthog.com/mcp",
  },
] as const satisfies readonly Preset[];

const locales = {
  en: () => import("./i18n/en.json"),
  ja: () => import("./i18n/ja.json"),
  "zh-CN": () => import("./i18n/zh-CN.json"),
};

export async function loadCatalog(locale: Locale) {
  const messages = await locales[locale]().catch(locales.en);
  return messages.default;
}

function normalizedUrl(url: string) {
  return URL.parse(url)?.href.replace(/\/+$/, "");
}

export const cards = presets.map((preset) => ({
  ...preset,
  hostname: new URL(preset.url).hostname,
  key: preset.setup.kind === "github-device" ? preset.setup.kind : normalizedUrl(preset.url)!,
}));

export function indexServers(servers: McpServerView[]) {
  const index = new Map<string, McpServerView>();
  for (const server of servers) {
    if (server.transport !== "http" || server.auth_mode !== "oauth" || !server.url) continue;
    const key = usesGithubDevice(server) ? github.setup.kind : normalizedUrl(server.url);
    if (key && !index.has(key)) index.set(key, server);
  }
  return index;
}

export function presetInput(preset: Preset, servers: McpServerView[]): McpServerInput {
  const names = new Set(servers.map((server) => server.name.toLowerCase()));
  let name: string = preset.name;
  for (let i = 2; names.has(name); i++) name = `${preset.name}-${i}`;
  return {
    name,
    url: preset.url,
    transport: "http",
    auth_mode: "oauth",
    ...(preset.setup.kind === "github-device" && { oauth: { client_id: preset.setup.clientId } }),
    enabled: true,
    workspace_ids: null,
    clients: null,
  };
}
