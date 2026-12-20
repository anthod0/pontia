import { fireEvent, render, screen } from "@testing-library/svelte";
import { expect, test, vi } from "vitest";
import type { McpServerView, McpOAuthView } from "../../src/api/types";
import PresetGrid from "../../src/pages/mcp/PresetGrid.svelte";

async function grid(...servers: Partial<McpServerView>[]) {
  const connect = vi.fn();
  const edit = vi.fn();
  const saveSecret = vi.fn().mockResolvedValue("");
  render(PresetGrid, {
    servers: servers as McpServerView[],
    busy: false,
    connect,
    edit,
    saveSecret,
  });
  await screen.findByRole("searchbox");
  return { connect, edit, saveSecret };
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
  for (const page of ["1", "2"]) {
    await fireEvent.click(screen.getByRole("button", { name: page }));
    for (const button of screen.getAllByRole("button", { name: "Connect" }))
      await fireEvent.click(button);
  }
  const defaults = {
    auth_mode: "oauth",
    transport: "http",
    workspace_ids: null,
    clients: null,
    enabled: true,
  };
  expect(connect.mock.calls).toEqual(
    expect.arrayContaining([
      [{ ...defaults, preset_id: "vercel", name: "vercel", url: "https://mcp.vercel.com" }],
      [
        {
          ...defaults,
          preset_id: "cloudflare",
          name: "cloudflare-3",
          url: "https://mcp.cloudflare.com/mcp",
        },
      ],
      [
        {
          ...defaults,
          preset_id: "spaceship",
          name: "spaceship",
          url: "https://mcp.spaceship.com/mcp",
        },
      ],
      [{ ...defaults, preset_id: "paypal", name: "paypal", url: "https://mcp.paypal.com/http" }],
      [{ ...defaults, preset_id: "netlify", name: "netlify", url: "https://mcp.netlify.com/mcp" }],
      [{ ...defaults, preset_id: "paddle", name: "paddle", url: "https://mcp.paddle.com/mcp" }],
      [{ ...defaults, preset_id: "notion", name: "notion", url: "https://mcp.notion.com/mcp" }],
      [
        {
          ...defaults,
          preset_id: "github",
          name: "github",
          url: "https://api.githubcopilot.com/mcp/",
          oauth: { client_id: "Iv23li3leWV0mYoLs0ES" },
        },
      ],
    ]),
  );
});

test("Slack requires app credentials before starting OAuth", async () => {
  const { connect } = await grid();
  await fireEvent.input(screen.getByRole("searchbox"), { target: { value: "Slack" } });
  await fireEvent.click(screen.getByRole("button", { name: "Connect" }));
  expect(connect).not.toHaveBeenCalled();
  await fireEvent.input(screen.getByLabelText("Client ID"), { target: { value: "app" } });
  await fireEvent.input(screen.getByLabelText("Client secret"), { target: { value: "secret" } });
  await fireEvent.submit(screen.getByLabelText("Client ID").closest("form")!);
  expect(connect).toHaveBeenCalledWith(
    expect.objectContaining({
      preset_id: "slack",
      url: "https://mcp.slack.com/mcp",
      auth_mode: "oauth",
      oauth: { client_id: "app", client_secret: "secret" },
    }),
  );
});

test("pages through the catalog with numbered and adjacent buttons", async () => {
  await grid();
  const button = (name: string) => screen.getByRole("button", { name });
  const apps = () => screen.getAllByRole("button", { name: "Connect" });
  expect(apps()).toHaveLength(12);
  expect(button("Previous")).toBeDisabled();
  expect(button("1")).toHaveAttribute("aria-current", "page");
  expect(screen.getByText("Stripe")).toBeTruthy();
  expect(screen.queryByText("Sentry")).toBeNull();

  await fireEvent.click(button("Next"));
  expect(apps()).toHaveLength(12);
  expect(button("2")).toHaveAttribute("aria-current", "page");
  expect(screen.queryByText("Stripe")).toBeNull();
  expect(screen.getByText("Sentry")).toBeTruthy();
  expect(screen.getByText("Spaceship")).toBeTruthy();

  await fireEvent.click(button("Previous"));
  expect(screen.getByText("Vercel")).toBeTruthy();
  await fireEvent.click(button("3"));
  expect(apps()).toHaveLength(12);
  expect(screen.getByText("Canva")).toBeTruthy();
  await fireEvent.click(button("Next"));
  expect(button("4")).toHaveAttribute("aria-current", "page");
  expect(screen.getByText("Consensus")).toBeTruthy();
  expect(apps()).toHaveLength(12);
  await fireEvent.click(button("Next"));
  expect(button("5")).toHaveAttribute("aria-current", "page");
  expect(screen.getByText("Amap")).toBeTruthy();
  expect(apps()).toHaveLength(8);
  expect(button("Next")).toBeDisabled();
});

test("resets pagination on category and search changes", async () => {
  await grid();
  const next = () => fireEvent.click(screen.getByRole("button", { name: "Next" }));
  await next();
  await fireEvent.click(screen.getByRole("tab", { name: "Payments & Analytics" }));
  expect(screen.getByText("Stripe")).toBeTruthy();
  expect(screen.queryByRole("navigation")).toBeNull();

  await fireEvent.click(screen.getByRole("tab", { name: "All" }));
  await next();
  await fireEvent.input(screen.getByRole("searchbox"), { target: { value: "GitHub" } });
  expect(screen.getByText("GitHub")).toBeTruthy();
  expect(screen.queryByRole("navigation")).toBeNull();
});

test("filters by name, description and category together", async () => {
  await grid();
  const search = screen.getByRole("searchbox");
  await fireEvent.input(search, { target: { value: "  GitHUB " } });
  expect(screen.getByText("GitHub")).toBeTruthy();
  expect(screen.queryByText("Notion")).toBeNull();
  await fireEvent.input(search, { target: { value: "nameserver" } });
  expect(screen.getByText("Spaceship")).toBeTruthy();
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
      enabled: true,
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
    enabled: true,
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
      enabled: true,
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

test("saves a guided key only in the secret Authorization header", async () => {
  const { saveSecret, connect } = await grid();
  await fireEvent.input(screen.getByRole("searchbox"), { target: { value: "Tavily" } });
  await fireEvent.click(screen.getByRole("button", { name: "Connect" }));
  const field = await screen.findByLabelText("API key");
  await fireEvent.input(field, { target: { value: " sample-key " } });
  await fireEvent.submit(field.closest("form")!);
  expect(connect).not.toHaveBeenCalled();
  expect(saveSecret).toHaveBeenCalledWith({
    preset_id: "tavily",
    name: "tavily",
    transport: "http",
    auth_mode: "none",
    enabled: true,
    workspace_ids: null,
    clients: null,
    url: "https://mcp.tavily.com/mcp/",
    headers: { Authorization: { kind: "secret", value: "Bearer sample-key" } },
  });
});

test("manages a guided installation by ID even with a different URL", async () => {
  const installed = {
    enabled: true,
    id: "saved",
    name: "research",
    preset_id: "tavily",
    auth_mode: "none",
    transport: "http",
    url: "https://example.com",
  } as const;
  const { edit } = await grid(installed);
  await fireEvent.input(screen.getByRole("searchbox"), { target: { value: "Tavily" } });
  await fireEvent.click(screen.getByRole("button", { name: "Manage" }));
  expect(edit).toHaveBeenCalledWith(installed);
});

test.each([
  ["高德", "Amap", "https://mcp.amap.com/mcp", "key"],
  ["百度", "Baidu Maps", "https://mcp.map.baidu.com/mcp", "ak"],
  ["腾讯", "Tencent Location Service", "https://mcp.map.qq.com/mcp?format=0", "key"],
])("keeps the %s key separate from the URL and headers", async (keyword, title, url, key) => {
  const { saveSecret } = await grid();
  await fireEvent.click(screen.getByRole("tab", { name: "Maps & Location" }));
  expect(screen.getAllByRole("button", { name: "Connect" })).toHaveLength(3);
  await fireEvent.input(screen.getByRole("searchbox"), { target: { value: keyword } });
  expect(screen.getByText(title)).toBeTruthy();
  await fireEvent.click(screen.getByRole("button", { name: "Connect" }));
  const field = await screen.findByLabelText("API key");
  expect(field.getAttribute("type")).toBe("password");
  await fireEvent.input(field, { target: { value: " sample-key " } });
  await fireEvent.submit(field.closest("form")!);
  expect(saveSecret.mock.calls[0][0]).toMatchObject({
    url,
    transport: "http",
    auth_mode: "none",
    query_secrets: { [key]: { kind: "secret", value: "sample-key" } },
  });
  expect(saveSecret.mock.calls[0][0].headers).toBeUndefined();
});

test("does not mark a map endpoint without a query credential as installed", async () => {
  await grid({
    name: "custom",
    transport: "http",
    auth_mode: "none",
    url: "https://mcp.amap.com/mcp",
  });
  await fireEvent.input(screen.getByRole("searchbox"), { target: { value: "amap" } });
  expect(screen.getByRole("button", { name: "Connect" })).toBeTruthy();
});

test.each(["UAT", "TAT"])("saves only the selected Feishu %s header", async (type) => {
  const { saveSecret } = await grid();
  await fireEvent.click(screen.getByRole("tab", { name: "Productivity & Docs" }));
  await fireEvent.input(screen.getByRole("searchbox"), { target: { value: "lark" } });
  await fireEvent.click(screen.getByRole("button", { name: "Connect" }));
  const field = await screen.findByLabelText("Access token");
  if (type === "TAT") await fireEvent.click(screen.getByRole("checkbox"));
  await fireEvent.input(field, { target: { value: " token " } });
  await fireEvent.submit(field.closest("form")!);
  expect(saveSecret.mock.calls[0][0]).toMatchObject({
    auth_mode: "none",
    url: "https://mcp.feishu.cn/mcp",
  });
  expect(saveSecret.mock.calls[0][0].headers).toEqual({
    [`X-Lark-MCP-${type}`]: { kind: "secret", value: "token" },
  });
});

test("connects to Ark documentation without credentials", async () => {
  const { connect } = await grid();
  await fireEvent.click(screen.getByRole("tab", { name: "Cloud Services" }));
  await fireEvent.input(screen.getByRole("searchbox"), { target: { value: "火山" } });
  await fireEvent.click(screen.getByRole("button", { name: "Connect" }));
  expect(connect).toHaveBeenCalledWith(
    expect.objectContaining({
      auth_mode: "none",
      url: "https://mcp.ark-doc-resources.cn/mcp/",
    }),
  );
});
