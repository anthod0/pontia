import { fireEvent, render, screen } from "@testing-library/svelte";
import { expect, test, vi } from "vitest";
import type { McpServerView, McpOAuthView } from "../../src/api/types";
import PresetGrid from "../../src/pages/mcp/PresetGrid.svelte";

function grid(...servers: Partial<McpServerView>[]) {
  const connect = vi.fn();
  const edit = vi.fn();
  render(PresetGrid, { servers: servers as McpServerView[], busy: false, connect, edit });
  return { connect, edit };
}

test("creates OAuth presets for all workspaces and supported clients with free names", async () => {
  const { connect } = grid(
    {
      id: "another-url",
      name: "cloudflare",
      transport: "http",
      auth_mode: "oauth",
      url: "https://example.com",
    },
    {
      id: "custom-headers",
      name: "cloudflare-2",
      transport: "http",
      auth_mode: "none",
      url: "https://mcp.cloudflare.com/mcp",
    },
    {
      id: "sse",
      name: "other",
      transport: "sse",
      auth_mode: "oauth",
      url: "https://mcp.notion.com/mcp",
    },
  );
  for (const button of screen.getAllByRole("button", { name: "Connect" }))
    await fireEvent.click(button);
  const defaults = {
    auth_mode: "oauth",
    transport: "http",
    workspace_ids: null,
    clients: null,
    enabled: true,
  };
  expect(connect.mock.calls).toEqual([
    [{ ...defaults, name: "cloudflare-3", url: "https://mcp.cloudflare.com/mcp" }],
    [{ ...defaults, name: "notion", url: "https://mcp.notion.com/mcp" }],
    [
      {
        ...defaults,
        name: "github",
        url: "https://api.githubcopilot.com/mcp/",
        oauth: { client_id: "Iv23li3leWV0mYoLs0ES" },
      },
    ],
    [{ ...defaults, name: "linear", url: "https://mcp.linear.app/mcp" }],
    [{ ...defaults, name: "sentry", url: "https://mcp.sentry.dev/mcp" }],
    [{ ...defaults, name: "stripe", url: "https://mcp.stripe.com" }],
    [{ ...defaults, name: "atlassian", url: "https://mcp.atlassian.com/v2/mcp" }],
    [{ ...defaults, name: "neon", url: "https://mcp.neon.tech/mcp" }],
    [{ ...defaults, name: "posthog", url: "https://mcp.posthog.com/mcp" }],
  ]);
});

test.each(["unauthenticated", "expired", "reauth_required", "connected", "expiring"] as const)(
  "reuses a renamed server when %s",
  async (status) => {
    const server = {
      id: "existing",
      name: "notes",
      url: "https://MCP.NOTION.COM:443/mcp/",
      transport: "http",
      auth_mode: "oauth",
      oauth: { status } as McpOAuthView,
    } as const;
    const { connect, edit } = grid(server);
    if (status === "connected" || status === "expiring") {
      await fireEvent.click(screen.getByRole("button", { name: "Manage" }));
      expect(edit).toHaveBeenCalledWith(server);
      expect(connect).not.toHaveBeenCalled();
    } else {
      const name = status === "unauthenticated" ? "Finish sign-in" : "Reconnect";
      await fireEvent.click(screen.getByRole("button", { name }));
      expect(connect).toHaveBeenCalledWith("existing");
    }
  },
);

test("continues Stripe sign-in when the saved root URL has a trailing slash", async () => {
  const { connect } = grid({
    id: "existing",
    name: "payments",
    url: "https://mcp.stripe.com/",
    transport: "http",
    auth_mode: "oauth",
  });
  await fireEvent.click(screen.getByRole("button", { name: "Finish sign-in" }));
  expect(connect).toHaveBeenCalledWith("existing");
});

test.each(["unauthenticated", "connected"] as const)(
  "GitHub %s uses only the public app and exact endpoint",
  async (status) => {
    const server = {
      id: "official",
      name: "source",
      transport: "http",
      auth_mode: "oauth",
      url: "https://api.githubcopilot.com/mcp/",
      oauth: { status, manual_client_id: "Iv23li3leWV0mYoLs0ES" } as McpOAuthView,
    } as const;
    const { connect, edit } = grid(
      { ...server, id: "custom", oauth: { ...server.oauth, manual_client_id: "another" } },
      { ...server, id: "secret", oauth: { ...server.oauth, manual_client_secret_is_set: true } },
      { ...server, id: "url", url: server.url + "other" },
      server,
    );
    if (status === "connected") {
      await fireEvent.click(screen.getByRole("button", { name: "Manage" }));
      expect(edit).toHaveBeenCalledWith(server);
    } else {
      await fireEvent.click(screen.getByRole("button", { name: "Finish sign-in" }));
      expect(connect).toHaveBeenCalledWith("official");
    }
  },
);
