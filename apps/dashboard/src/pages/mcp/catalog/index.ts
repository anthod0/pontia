import type { McpServerInput, McpServerView } from "../../../api/types";
import type { Locale } from "$lib/i18n";

export const categories = ["development", "productivity", "business"] as const;

export type SetupStrategy =
  | { kind: "oauth_auto" }
  | { kind: "oauth_device"; clientId: string }
  | { kind: "guided_secret"; keyUrl: string; header: string; prefix: string };

type Preset = {
  name: string;
  title: string;
  category: (typeof categories)[number];
  icon: "mono" | "color" | "badge";
  url: string;
  setup: SetupStrategy;
};

const presets = [
  {
    name: "vercel",
    category: "development",
    icon: "mono",
    setup: { kind: "oauth_auto" },
    title: "Vercel",
    url: "https://mcp.vercel.com",
  },
  {
    name: "cloudflare",
    category: "development",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Cloudflare",
    url: "https://mcp.cloudflare.com/mcp",
  },
  {
    name: "notion",
    category: "productivity",
    icon: "mono",
    setup: { kind: "oauth_auto" },
    title: "Notion",
    url: "https://mcp.notion.com/mcp",
  },
  {
    name: "github",
    title: "GitHub",
    url: "https://api.githubcopilot.com/mcp/",
    category: "development",
    icon: "mono",
    setup: { kind: "oauth_device", clientId: "Iv23li3leWV0mYoLs0ES" },
  },
  {
    name: "linear",
    category: "productivity",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Linear",
    url: "https://mcp.linear.app/mcp",
  },
  {
    name: "sentry",
    category: "development",
    icon: "mono",
    setup: { kind: "oauth_auto" },
    title: "Sentry",
    url: "https://mcp.sentry.dev/mcp",
  },
  {
    name: "stripe",
    category: "business",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Stripe",
    url: "https://mcp.stripe.com",
  },
  {
    name: "atlassian",
    category: "productivity",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Atlassian",
    url: "https://mcp.atlassian.com/v2/mcp",
  },
  {
    name: "neon",
    category: "development",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Neon",
    url: "https://mcp.neon.tech/mcp",
  },
  {
    name: "posthog",
    category: "business",
    icon: "badge",
    setup: { kind: "oauth_auto" },
    title: "PostHog",
    url: "https://mcp.posthog.com/mcp",
  },
  {
    name: "tavily",
    title: "Tavily",
    category: "productivity",
    icon: "color",
    url: "https://mcp.tavily.com/mcp/",
    setup: {
      kind: "guided_secret",
      keyUrl: "https://app.tavily.com/home",
      header: "Authorization",
      prefix: "Bearer ",
    },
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
}));

export type Card = (typeof cards)[number];
export type GuidedCard = Preset & { setup: Extract<SetupStrategy, { kind: "guided_secret" }> };

const byUrl = new Map(cards.map((card) => [normalizedUrl(card.url), card]));

export function devicePreset(server: McpServerInput | McpServerView) {
  if (server.transport !== "http" || server.auth_mode !== "oauth" || !server.url) return;
  const card = byUrl.get(normalizedUrl(server.url));
  if (!card || card.setup.kind !== "oauth_device" || server.url !== card.url) return;
  if (server.preset_id != null && server.preset_id !== card.name) return;
  const oauth = server.oauth;
  if (!oauth || oauth.scopes?.length) return;
  const matches =
    "manual_client_id" in oauth
      ? oauth.manual_client_id === card.setup.clientId && !oauth.manual_client_secret_is_set
      : oauth.client_id === card.setup.clientId && !oauth.client_secret;
  if (matches) return card;
}

export function indexServers(servers: McpServerView[]) {
  const index = new Map<string, McpServerView>();
  for (const server of servers) {
    if (server.preset_id != null) {
      index.set(server.preset_id, server);
      continue;
    }
    if (server.transport !== "http" || !server.url) continue;
    const card = byUrl.get(normalizedUrl(server.url));
    if (!card || index.has(card.name)) continue;
    if (card.setup.kind === "oauth_device" && !devicePreset(server)) continue;
    if (server.auth_mode !== (card.setup.kind === "guided_secret" ? "none" : "oauth")) continue;
    index.set(card.name, server);
  }
  return index;
}

export function presetInput(preset: Preset, servers: McpServerView[]): McpServerInput {
  const names = new Set(servers.map((server) => server.name.toLowerCase()));
  let name: string = preset.name;
  for (let i = 2; names.has(name); i++) name = `${preset.name}-${i}`;
  return {
    preset_id: preset.name,
    name,
    url: preset.url,
    transport: "http",
    auth_mode: preset.setup.kind === "guided_secret" ? "none" : "oauth",
    ...(preset.setup.kind === "oauth_device" && { oauth: { client_id: preset.setup.clientId } }),
    enabled: true,
    workspace_ids: null,
    clients: null,
  };
}
