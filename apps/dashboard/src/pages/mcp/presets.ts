import type { McpServerInput, McpServerView } from "../../api/types";

const github = {
  name: "github",
  title: "GitHub",
  url: "https://api.githubcopilot.com/mcp/",
  clientId: "Iv23li3leWV0mYoLs0ES",
} as const;

export function usesGithubDevice(server: McpServerInput | McpServerView) {
  if (server.transport !== "http" || server.auth_mode !== "oauth" || server.url !== github.url)
    return false;
  const oauth = server.oauth;
  if (!oauth || oauth.scopes?.length) return false;
  return "manual_client_id" in oauth
    ? oauth.manual_client_id === github.clientId && !oauth.manual_client_secret_is_set
    : oauth.client_id === github.clientId && !oauth.client_secret;
}

export const presets = [
  { name: "cloudflare", title: "Cloudflare", url: "https://mcp.cloudflare.com/mcp" },
  { name: "notion", title: "Notion", url: "https://mcp.notion.com/mcp" },
  github,
  { name: "linear", title: "Linear", url: "https://mcp.linear.app/mcp" },
  { name: "sentry", title: "Sentry", url: "https://mcp.sentry.dev/mcp" },
  { name: "stripe", title: "Stripe", url: "https://mcp.stripe.com" },
  { name: "atlassian", title: "Atlassian", url: "https://mcp.atlassian.com/v2/mcp" },
  { name: "neon", title: "Neon", url: "https://mcp.neon.tech/mcp" },
  { name: "posthog", title: "PostHog", url: "https://mcp.posthog.com/mcp" },
] as const;

type Preset = (typeof presets)[number];

export function findServer(preset: Preset, servers: McpServerView[]) {
  if (preset.name === "github") return servers.find(usesGithubDevice);
  return servers.find(
    (server) =>
      server.transport === "http" &&
      server.auth_mode === "oauth" &&
      server.url &&
      URL.parse(server.url)?.href.replace(/\/+$/, "") === preset.url,
  );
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
    ...(preset.name === "github" && { oauth: { client_id: github.clientId } }),
    enabled: true,
    workspace_ids: null,
    clients: null,
  };
}
