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
    url: "https://mcp.feishu.cn/mcp",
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
    url: "https://mcp.amap.com/mcp",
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
    url: "https://mcp.map.baidu.com/mcp",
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
    url: "https://mcp.map.qq.com/mcp?format=0",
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
    url: "https://api.aliyun.com/mcp",
  },
  {
    name: "edgeone",
    region: "cn",
    category: "cloud",
    icon: { letter: "E", colors: "bg-blue-100 text-blue-800 dark:bg-blue-950 dark:text-blue-200" },
    setup: { kind: "oauth_auto" },
    title: "Tencent Cloud EdgeOne Makers (CN)",
    url: "https://makers-mcp.edgeone.link",
  },
  {
    name: "volcengine-ark",
    region: "cn",
    title: "Volcengine Ark",
    category: "cloud",
    icon: { letter: "火", colors: "bg-rose-100 text-rose-800 dark:bg-rose-950 dark:text-rose-200" },
    url: "https://mcp.ark-doc-resources.cn/mcp/",
    setup: { kind: "none" },
  },
  {
    name: "pixso",
    region: "cn",
    title: "Pixso",
    category: "design",
    icon: "color",
    url: "https://pixso.cn/mcp",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "github",
    region: "global",
    title: "GitHub",
    url: "https://api.githubcopilot.com/mcp/",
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
    url: "https://mcp.notion.com/mcp",
  },
  {
    name: "linear",
    region: "global",
    category: "productivity",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Linear",
    url: "https://mcp.linear.app/mcp",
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
    url: "https://mcp.slack.com/mcp",
  },
  {
    name: "gmail",
    region: "global",
    title: "Gmail",
    category: "productivity",
    icon: "color",
    url: "https://gmailmcp.googleapis.com/mcp/v1",
    setup: googleWorkspaceSetup,
  },
  {
    name: "google-drive",
    region: "global",
    title: "Google Drive",
    category: "productivity",
    icon: "color",
    url: "https://drivemcp.googleapis.com/mcp/v1",
    setup: googleWorkspaceSetup,
  },
  {
    name: "google-calendar",
    region: "global",
    title: "Google Calendar",
    category: "productivity",
    icon: "color",
    url: "https://calendarmcp.googleapis.com/mcp/v1",
    setup: googleWorkspaceSetup,
  },
  {
    name: "google-docs",
    region: "global",
    title: "Google Docs",
    category: "productivity",
    icon: "color",
    url: "https://docsmcp.googleapis.com/mcp/v1",
    setup: googleWorkspaceSetup,
  },
  {
    name: "vercel",
    region: "global",
    category: "development",
    icon: "mono",
    setup: { kind: "oauth_auto" },
    title: "Vercel",
    url: "https://mcp.vercel.com",
  },
  {
    name: "cloudflare",
    region: "global",
    category: "development",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Cloudflare",
    url: "https://mcp.cloudflare.com/mcp",
  },
  {
    name: "supabase",
    region: "global",
    title: "Supabase",
    category: "cloud",
    icon: "color",
    url: "https://mcp.supabase.com/mcp",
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
    url: "https://mcp.stripe.com",
  },
  {
    name: "sentry",
    region: "global",
    category: "development",
    icon: "mono",
    setup: { kind: "oauth_auto" },
    title: "Sentry",
    url: "https://mcp.sentry.dev/mcp",
  },
  {
    name: "atlassian",
    region: "global",
    category: "productivity",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Atlassian",
    url: "https://mcp.atlassian.com/v2/mcp",
  },
  {
    name: "paypal",
    region: "global",
    category: "business",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "PayPal",
    url: "https://mcp.paypal.com/http",
  },
  {
    name: "paddle",
    region: "global",
    category: "business",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Paddle",
    url: "https://mcp.paddle.com/mcp",
  },
  {
    name: "netlify",
    region: "global",
    category: "development",
    icon: "mono",
    setup: { kind: "oauth_auto" },
    title: "Netlify",
    url: "https://mcp.netlify.com/mcp",
  },
  {
    name: "mongodb",
    region: "global",
    title: "MongoDB Atlas",
    category: "cloud",
    icon: "color",
    url: "https://mcp.mongodb.com",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "posthog",
    region: "global",
    category: "business",
    icon: "badge",
    setup: { kind: "oauth_auto" },
    title: "PostHog",
    url: "https://mcp.posthog.com/mcp",
  },
  {
    name: "neon",
    region: "global",
    category: "development",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Neon",
    url: "https://mcp.neon.tech/mcp",
  },
  {
    name: "huggingface",
    region: "global",
    title: "Hugging Face",
    category: "development",
    icon: "color",
    url: "https://huggingface.co/mcp",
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
    url: "https://mcp.fly.io",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "firecrawl",
    region: "global",
    category: "research",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Firecrawl",
    url: "https://mcp.firecrawl.dev/v2/mcp-oauth",
  },
  {
    name: "tavily",
    region: "global",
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
  {
    name: "elevenlabs",
    region: "global",
    title: "ElevenLabs",
    category: "design",
    icon: "mono",
    url: "https://api.elevenlabs.io/v1/mcp",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "suno",
    region: "global",
    title: "Suno",
    category: "design",
    icon: "color",
    url: "https://api.suno.com/mcp",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "heygen",
    region: "global",
    title: "HeyGen",
    category: "design",
    icon: "color",
    url: "https://mcp.heygen.com/mcp/v1/",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "canva",
    region: "global",
    title: "Canva",
    category: "design",
    icon: "color",
    url: "https://api.canva.com/connect/v1/mcp",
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
    url: "https://mcp.framer.com/mcp",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "runway",
    region: "global",
    title: "Runway",
    category: "design",
    icon: "mono",
    url: "https://mcp.runwayml.com/mcp",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "lottiefiles",
    region: "global",
    title: "LottieFiles",
    category: "design",
    icon: "color",
    url: "https://mcp.lottiefiles.com/mcp",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "icons8",
    region: "global",
    title: "Icons8",
    category: "design",
    icon: "color",
    url: "https://mcp.icons8.com/mcp/",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "buffer",
    region: "global",
    category: "productivity",
    icon: "mono",
    setup: { kind: "oauth_auto" },
    title: "Buffer",
    url: "https://mcp.buffer.com/mcp",
  },
  {
    name: "typefully",
    region: "global",
    category: "productivity",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Typefully",
    url: "https://mcp.typefully.com/mcp",
  },
  {
    name: "wordpress",
    region: "global",
    category: "productivity",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "WordPress.com",
    url: "https://public-api.wordpress.com/wpcom/v2/mcp/v1",
  },
  {
    name: "webflow",
    region: "global",
    category: "productivity",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Webflow",
    url: "https://mcp.webflow.com/mcp",
  },
  {
    name: "resend",
    region: "global",
    category: "development",
    icon: "mono",
    setup: { kind: "oauth_auto" },
    title: "Resend",
    url: "https://mcp.resend.com/mcp",
  },
  {
    name: "mailchimp",
    region: "global",
    category: "business",
    icon: "mono",
    setup: { kind: "oauth_auto" },
    title: "Mailchimp",
    url: "https://mcp.mailchimp.com/mcp",
  },
  {
    name: "beehiiv",
    region: "global",
    category: "business",
    icon: "mono",
    setup: { kind: "oauth_auto" },
    title: "beehiiv",
    url: "https://mcp.beehiiv.com/mcp",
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
    url: "https://mcp.brevo.com/v1/brevo/mcp",
  },
  {
    name: "apify",
    region: "global",
    category: "research",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Apify",
    url: "https://mcp.apify.com",
  },
  {
    name: "brightdata",
    region: "global",
    category: "research",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Bright Data",
    url: "https://mcp.brightdata.com/mcp",
  },
  {
    name: "openalex",
    region: "global",
    category: "research",
    icon: "mono",
    setup: { kind: "oauth_auto" },
    title: "OpenAlex",
    url: "https://mcp.openalex.org/mcp",
  },
  {
    name: "consensus",
    region: "global",
    category: "research",
    icon: "color",
    setup: { kind: "oauth_auto" },
    title: "Consensus",
    url: "https://mcp.consensus.app/mcp",
  },
  {
    name: "lovable",
    region: "global",
    title: "Lovable",
    category: "development",
    icon: "color",
    url: "https://mcp.lovable.dev",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "mux",
    region: "global",
    title: "Mux",
    category: "design",
    icon: "color",
    url: "https://mcp.mux.com",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "spline",
    region: "global",
    title: "Spline",
    category: "design",
    icon: "color",
    url: "https://mcp.spline.design/mcp",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "vimeo",
    region: "global",
    title: "Vimeo",
    category: "design",
    icon: "color",
    url: "https://mcp.vimeo.com/mcp",
    setup: { kind: "oauth_auto" },
  },
  {
    name: "fal",
    region: "global",
    title: "fal",
    category: "design",
    icon: "color",
    url: "https://mcp.fal.ai/mcp-relay",
    setup: { kind: "oauth_auto" },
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
