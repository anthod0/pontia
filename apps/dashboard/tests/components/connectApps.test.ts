import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, expect, test, vi } from "vitest";
import * as host from "../../src/device/hostContext";
import { testDevice } from "../deviceFixture";
import type { McpServerView } from "../../src/api/types";
import ConnectApps from "../../src/pages/mcp/ConnectApps.svelte";

afterEach(() => {
  vi.restoreAllMocks();
  testDevice.queryClient.clear();
});
test("only available catalog apps can be connected, with the chat origin and live status", async () => {
  vi.spyOn(host, "useDashboardHost").mockReturnValue({
    devices: [],
  } as unknown as host.DashboardHost);
  const origin = { bot_id: "a", topic_id: "t" };
  const servers = [
    { name: "github", preset_id: "github", auth_mode: "oauth", oauth: { status: "connected" } },
  ] as McpServerView[];
  vi.spyOn(testDevice.api, "listMcpServers").mockImplementation(async () => ({
    mcp_servers: [...servers],
  }));
  const create = vi.spyOn(testDevice.api, "createMcpServer").mockImplementation(async (input) => {
    const server = { ...input, id: "added" } as McpServerView;
    servers.push(server);
    return { mcp_server: server };
  });
  render(ConnectApps, {
    entries: [{ id: "unknown" }, { id: "github" }, { id: "volcengine-ark", note: "Docs" }],
    origin,
  });
  await fireEvent.click(await screen.findByRole("button"));
  expect(create).toHaveBeenCalledWith(
    expect.objectContaining({ preset_id: "volcengine-ark", notify_target: origin }),
  );
  await waitFor(() => expect(screen.queryByRole("button")).toBeNull());
});

test.each(["spaceship", "linear"])("uses the %s callback mode from chat", async (preset_id) => {
  vi.spyOn(host, "useDashboardHost").mockReturnValue({
    devices: [{ runtime: testDevice, id: "local", handle: "local" }],
  } as unknown as host.DashboardHost);
  vi.spyOn(window, "open").mockReturnValue({
    location: { replace: vi.fn() },
  } as unknown as Window);
  const origin = { bot_id: "a", topic_id: "t" };
  vi.spyOn(testDevice.api, "listMcpServers").mockResolvedValue({ mcp_servers: [] });
  vi.spyOn(testDevice.api, "createMcpServer").mockResolvedValue({
    mcp_server: { id: "added" } as McpServerView,
  });
  const start = vi.spyOn(testDevice.api, "startMcpOAuth").mockResolvedValue({
    authorization_url: "https://example.org/login?state=pending",
  });
  render(ConnectApps, { entries: [{ id: preset_id }], origin });
  await fireEvent.click(await screen.findByRole("button"));
  await waitFor(() =>
    expect(start).toHaveBeenCalledWith("added", {
      notify_target: origin,
      ...(preset_id === "spaceship"
        ? { callback_mode: "loopback" }
        : { redirect_uri: expect.stringContaining("/settings/mcp/oauth/callback") }),
    }),
  );
  if (preset_id === "spaceship") expect(await screen.findByRole("textbox")).toBeVisible();
  else expect(screen.queryByRole("textbox")).toBeNull();
});
