import { fireEvent, render, screen } from "@testing-library/svelte";
import { expect, test, vi } from "vitest";
import type { McpServerView, McpOAuthView } from "../../src/api/types";
import PresetGrid from "../../src/pages/mcp/PresetGrid.svelte";

async function grid(...servers: Partial<McpServerView>[]) {
  const connect = vi.fn();
  const edit = vi.fn();
  render(PresetGrid, { servers: servers as McpServerView[], busy: false, connect, edit });
  await screen.findByRole("searchbox");
  return { connect, edit };
}

test("creates OAuth presets for all workspaces and supported clients with free names", async () => {
  const { connect } = await grid(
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
  expect(connect.mock.calls).toEqual(
    expect.arrayContaining([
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
    ]),
  );
});

test("filters by name, description and category together", async () => {
  await grid();
  const search = screen.getByRole("searchbox");
  await fireEvent.input(search, { target: { value: "  GitHUB " } });
  expect(screen.getByText("GitHub")).toBeTruthy();
  expect(screen.queryByText("Notion")).toBeNull();
  await fireEvent.input(search, { target: { value: "Jira" } });
  expect(screen.getByText("Atlassian")).toBeTruthy();
  await fireEvent.input(search, { target: { value: "analytics" } });
  expect(screen.getByText("Stripe")).toBeTruthy();
  expect(screen.queryByText("Atlassian")).toBeNull();
  await fireEvent.input(search, { target: { value: "Jira" } });
  await fireEvent.click(screen.getByRole("tab", { name: "Payments & Analytics" }));
  expect(screen.getByRole("status").textContent).toContain("No matching apps");
  await fireEvent.input(search, { target: { value: "" } });
  expect(screen.getByText("Stripe")).toBeTruthy();
  expect(screen.queryByText("GitHub")).toBeNull();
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
    const { connect, edit } = await grid(server);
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
  const { connect } = await grid({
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
    const { connect, edit } = await grid(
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
