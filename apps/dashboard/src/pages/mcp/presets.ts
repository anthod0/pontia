import type { McpServerInput, McpServerView } from "../../api/types";

export const presets = [
  { name: "cloudflare", title: "Cloudflare", url: "https://mcp.cloudflare.com/mcp" },
  { name: "notion", title: "Notion", url: "https://mcp.notion.com/mcp" },
] as const;

type Preset = (typeof presets)[number];

export function findServer(preset: Preset, servers: McpServerView[]) {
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
    enabled: true,
    workspace_ids: null,
    clients: null,
  };
}
