import connections from "./connections.json";
import type { McpServerInput, McpServerView } from "../../../api/types";
import type { Locale } from "$lib/i18n";

export const categories = [
  "development",
  "productivity",
  "business",
  "design",
  "cloud",
  "research",
  "maps",
] as const;

export type SetupStrategy =
  | { kind: "none" }
  | { kind: "oauth_auto" }
  | { kind: "oauth_loopback" }
  | { kind: "oauth_device"; clientId: string }
  | { kind: "guided_secret"; keyUrl: string; instructions: "canva" | "slack" | "googleWorkspace" }
  | { kind: "guided_secret"; keyUrl: string; header: string; tenantHeader?: string; prefix: string }
  | { kind: "guided_secret"; keyUrl: string; query: string };

export type Monogram = { letter: string; colors: string };

type Preset = {
  name: string;
  region: "cn" | "global";
  title: string;
  category: (typeof categories)[number];
  icon: "mono" | "color" | "badge" | Monogram;
  url: string;
  setup: SetupStrategy;
};

const googleWorkspaceSetup = {
  kind: "guided_secret",
  keyUrl: "https://developers.google.com/workspace/guides/configure-mcp-servers",
  instructions: "googleWorkspace",
} as const;

const presets = [
  {
    name: "feishu",
    region: "cn",
    title: "Feishu",
    category: "productivity",
    icon: "color",
    setup: {
      kind: "guided_secret",
      keyUrl:
        "https://open.feishu.cn/document/mcp_open_tools/developers-call-remote-mcp-server?lang=zh-CN",
      header: "X-Lark-MCP-UAT",
      tenantHeader: "X-Lark-MCP-TAT",
      prefix: "",
    },
  },
  {
    name: "amap",
    region: "cn",
    title: "Amap",
    category: "maps",
    icon: "color",
    setup: {
      kind: "guided_secret",
      keyUrl: "https://console.amap.com/dev/key/app",
      query: "key",
    },
  },
  {
    name: "baidu-maps",
    region: "cn",
    title: "Baidu Maps",
    category: "maps",
    icon: "color",
    setup: {
      kind: "guided_secret",
      keyUrl: "https://lbsyun.baidu.com/apiconsole/key",
      query: "ak",
    },
  },
  {
    name: "tencent-location",
    region: "cn",
    title: "Tencent Location Service",
    category: "maps",
    icon: { letter: "腾", colors: "bg-teal-100 text-teal-800 dark:bg-teal-950 dark:text-teal-200" },
    setup: {
      kind: "guided_secret",
      keyUrl: "https://lbs.qq.com/dev/console/application/mine",
      query: "key",
    },
  },
  {
    name: "aliyun",
    region: "cn",
    category: "cloud",
    icon: {
      letter: "阿",
      colors: "bg-orange-100 text-orange-800 dark:bg-orange-950 dark:text-orange-200",
    },
    setup: { kind: "oauth_auto" },
    title: "Alibaba Cloud OpenAPI",
  },
  {
    name: "edgeone",
    region: "cn",
    category: "cloud",
    icon: { letter: "E", colors: "bg-blue-100 text-blue-800 dark:bg-blue-950 dark:text-blue-200" },
    setup: { kind: "oauth_auto" },
    title: "Tencent Cloud EdgeOne Makers (CN)",
  },
  {
    name: "volcengine-ark",
    region: "cn",
    title: "Volcengine Ark",
    category: "cloud",
    icon: { letter: "火", colors: "bg-rose-100 text-rose-800 dark:bg-rose-950 dark:text-rose-200" },
    setup: { kind: "none" },
  },
  {
    name: "pixso",
    region: "cn",
    title: "Pixso",
    category: "design",
    icon: "color",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "github",
    region: "global",
    title: "GitHub",
    category: "development",
    icon: "mono",
    setup: { kind: "oauth_device", clientId: "Iv23li3leWV0mYoLs0ES" },
  },
  {
    name: "notion",
    region: "global",
    category: "productivity",
    icon: "mono",
    setup: { kind: "oauth_auto" },
    title: "Notion",
  },
  {
    name: "linear",
    region: "global",
    category: "productivity",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Linear",
  },
  {
    name: "slack",
    region: "global",
    category: "productivity",
    icon: "color",
    setup: {
      kind: "guided_secret",
      keyUrl: "https://docs.slack.dev/ai/slack-mcp-server/connect-to-harnesses/",
      instructions: "slack",
    },
    title: "Slack",
  },
  {
    name: "gmail",
    region: "global",
    title: "Gmail",
    category: "productivity",
    icon: "color",
    setup: googleWorkspaceSetup,
  },
  {
    name: "google-drive",
    region: "global",
    title: "Google Drive",
    category: "productivity",
    icon: "color",
    setup: googleWorkspaceSetup,
  },
  {
    name: "google-calendar",
    region: "global",
    title: "Google Calendar",
    category: "productivity",
    icon: "color",
    setup: googleWorkspaceSetup,
  },
  {
    name: "google-docs",
    region: "global",
    title: "Google Docs",
    category: "productivity",
    icon: "color",
    setup: googleWorkspaceSetup,
  },
  {
    name: "vercel",
    region: "global",
    category: "development",
    icon: "mono",
    setup: { kind: "oauth_auto" },
    title: "Vercel",
  },
  {
    name: "cloudflare",
    region: "global",
    category: "development",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Cloudflare",
  },
  {
    name: "supabase",
    region: "global",
    title: "Supabase",
    category: "cloud",
    icon: "color",
    setup: {
      kind: "guided_secret",
      keyUrl: "https://supabase.com/dashboard/account/tokens",
      header: "Authorization",
      prefix: "Bearer ",
    },
  },
  {
    name: "stripe",
    region: "global",
    category: "business",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Stripe",
  },
  {
    name: "sentry",
    region: "global",
    category: "development",
    icon: "mono",
    setup: { kind: "oauth_auto" },
    title: "Sentry",
  },
  {
    name: "atlassian",
    region: "global",
    category: "productivity",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Atlassian",
  },
  {
    name: "paypal",
    region: "global",
    category: "business",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "PayPal",
  },
  {
    name: "paddle",
    region: "global",
    category: "business",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Paddle",
  },
  {
    name: "netlify",
    region: "global",
    category: "development",
    icon: "mono",
    setup: { kind: "oauth_auto" },
    title: "Netlify",
  },
  {
    name: "mongodb",
    region: "global",
    title: "MongoDB Atlas",
    category: "cloud",
    icon: "color",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "posthog",
    region: "global",
    category: "business",
    icon: "badge",
    setup: { kind: "oauth_auto" },
    title: "PostHog",
  },
  {
    name: "neon",
    region: "global",
    category: "development",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Neon",
  },
  {
    name: "huggingface",
    region: "global",
    title: "Hugging Face",
    category: "development",
    icon: "color",
    setup: {
      kind: "guided_secret",
      keyUrl: "https://huggingface.co/settings/tokens",
      header: "Authorization",
      prefix: "Bearer ",
    },
  },
  {
    name: "fly",
    region: "global",
    title: "Fly.io",
    category: "cloud",
    icon: "mono",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "spaceship",
    region: "global",
    title: "Spaceship",
    category: "cloud",
    icon: "color",
    setup: { kind: "oauth_loopback" },
  },
  {
    name: "firecrawl",
    region: "global",
    category: "research",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Firecrawl",
  },
  {
    name: "tavily",
    region: "global",
    title: "Tavily",
    category: "productivity",
    icon: "color",
    setup: {
      kind: "guided_secret",
      keyUrl: "https://app.tavily.com/home",
      header: "Authorization",
      prefix: "Bearer ",
    },
  },
  {
    name: "elevenlabs",
    region: "global",
    title: "ElevenLabs",
    category: "design",
    icon: "mono",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "suno",
    region: "global",
    title: "Suno",
    category: "design",
    icon: "color",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "heygen",
    region: "global",
    title: "HeyGen",
    category: "design",
    icon: "color",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "canva",
    region: "global",
    title: "Canva",
    category: "design",
    icon: "color",
    setup: {
      kind: "guided_secret",
      keyUrl: "https://www.canva.com/developers/apps",
      instructions: "canva",
    },
  },
  {
    name: "framer",
    region: "global",
    title: "Framer",
    category: "design",
    icon: "color",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "runway",
    region: "global",
    title: "Runway",
    category: "design",
    icon: "mono",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "lottiefiles",
    region: "global",
    title: "LottieFiles",
    category: "design",
    icon: "color",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "icons8",
    region: "global",
    title: "Icons8",
    category: "design",
    icon: "color",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "typefully",
    region: "global",
    category: "productivity",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Typefully",
  },
  {
    name: "webflow",
    region: "global",
    category: "productivity",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Webflow",
  },
  {
    name: "resend",
    region: "global",
    category: "development",
    icon: "mono",
    setup: { kind: "oauth_auto" },
    title: "Resend",
  },
  {
    name: "mailchimp",
    region: "global",
    category: "business",
    icon: "mono",
    setup: { kind: "oauth_auto" },
    title: "Mailchimp",
  },
  {
    name: "beehiiv",
    region: "global",
    category: "business",
    icon: "mono",
    setup: { kind: "oauth_auto" },
    title: "beehiiv",
  },
  {
    name: "brevo",
    region: "global",
    category: "business",
    icon: "color",
    setup: {
      kind: "guided_secret",
      keyUrl: "https://app.brevo.com/settings/keys/api",
      header: "Authorization",
      prefix: "Bearer ",
    },
    title: "Brevo",
  },
  {
    name: "apify",
    region: "global",
    category: "research",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Apify",
  },
  {
    name: "brightdata",
    region: "global",
    category: "research",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Bright Data",
  },
  {
    name: "openalex",
    region: "global",
    category: "research",
    icon: "mono",
    setup: { kind: "oauth_auto" },
    title: "OpenAlex",
  },
  {
    name: "consensus",
    region: "global",
    category: "research",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Consensus",
  },
  {
    name: "lovable",
    region: "global",
    title: "Lovable",
    category: "development",
    icon: "color",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "mux",
    region: "global",
    title: "Mux",
    category: "design",
    icon: "color",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "spline",
    region: "global",
    title: "Spline",
    category: "design",
    icon: "color",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "vimeo",
    region: "global",
    title: "Vimeo",
    category: "design",
    icon: "color",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "fal",
    region: "global",
    title: "fal",
    category: "design",
    icon: "color",
    setup: { kind: "oauth_auto" },
  },
] as const satisfies readonly Omit<Preset, "url">[];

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
  url: connections[preset.name].url,
  hostname: new URL(connections[preset.name].url).hostname,
}));

export function cardsForLocale(locale: Locale) {
  const first = locale === "zh-CN" ? "cn" : "global";
  return [
    ...cards.filter((card) => card.region === first),
    ...cards.filter((card) => card.region !== first),
  ];
}

export type Card = (typeof cards)[number];
export type GuidedCard = Preset & { setup: Extract<SetupStrategy, { kind: "guided_secret" }> };

const byUrl = new Map(cards.map((card) => [normalizedUrl(card.url), card]));

export function loopbackPreset(server: McpServerInput | McpServerView) {
  const card = server.preset_id
    ? cards.find((card) => card.name === server.preset_id)
    : byUrl.get(normalizedUrl(server.url ?? ""));
  return card?.setup.kind === "oauth_loopback";
}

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

function authMode(setup: SetupStrategy) {
  return setup.kind === "none" || (setup.kind === "guided_secret" && !("instructions" in setup))
    ? "none"
    : "oauth";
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
    if (server.auth_mode !== authMode(card.setup)) continue;
    if ("query" in card.setup && !server.query_secrets?.[card.setup.query]) continue;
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
    auth_mode: authMode(preset.setup),
    ...(preset.setup.kind === "oauth_device" && { oauth: { client_id: preset.setup.clientId } }),
    enabled: true,
    workspace_ids: null,
    clients: null,
  };
}
