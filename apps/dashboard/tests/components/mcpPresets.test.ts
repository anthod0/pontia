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
