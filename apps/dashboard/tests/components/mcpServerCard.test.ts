import { fireEvent, render, screen } from "@testing-library/svelte";
import { expect, test, vi } from "vitest";
import type { McpServerView } from "../../src/api/types";
import ServerCard from "../../src/pages/mcp/ServerCard.svelte";

function card(fields: Partial<McpServerView>) {
  const connect = vi.fn();
  const save = vi.fn().mockResolvedValue("");
  const enable = vi.fn();
  render(ServerCard, {
    entry: { id: "mcp_1" },
    server: {
      id: "mcp_1",
      name: "Docs",
      transport: "http",
      url: "https://example.org",
      enabled: false,
      ...fields,
    } as McpServerView,
    busy: false,
    connect,
    save,
    enable,
  });
  return { connect, save, enable };
}

test("submits only missing secret slots with their original groups", async () => {
  const { save } = card({
    headers: {
      Authorization: { kind: "secret", is_set: false },
      Other: { kind: "secret", is_set: true },
    },
    query_secrets: { key: { kind: "secret", is_set: false } },
  });
  await fireEvent.click(screen.getByRole("button", { name: "Enter secrets" }));
  await fireEvent.input(await screen.findByLabelText(/Authorization/), {
    target: { value: "Bearer test" },
  });
  await fireEvent.input(screen.getByLabelText(/Query/), { target: { value: "query-value" } });
  await fireEvent.click(screen.getByRole("button", { name: "Save and enable" }));
  expect(save).toHaveBeenCalledWith(
    { headers: { Authorization: "Bearer test" }, query_secrets: { key: "query-value" } },
    true,
  );
});

test("offers both OAuth callback choices", async () => {
  const { connect } = card({ auth_mode: "oauth" });
  await fireEvent.click(screen.getByRole("button", { name: "Paste link (default)" }));
  await fireEvent.click(screen.getByRole("button", { name: "Automatic sign-in" }));
  expect(connect.mock.calls).toEqual([
    ["mcp_1", true],
    ["mcp_1", false],
  ]);
});

test("requires confirmation before enabling a configured server", async () => {
  const { enable } = card({
    env: { TOKEN: { kind: "secret", is_set: true } },
    transport: "stdio",
    url: null,
    command: "node",
  });
  expect(enable).not.toHaveBeenCalled();
  await fireEvent.click(screen.getByRole("button", { name: "Confirm and enable" }));
  expect(enable).toHaveBeenCalledOnce();
});

test("discloses plaintext settings and restricted scope before approval", () => {
  card({
    env: { MODE: { kind: "plain", value: "prod" } },
    headers: { "X-Team": { kind: "plain", value: "ops" } },
    workspace_ids: ["project-a"],
    clients: ["pi"],
  });
  for (const text of [/MODE=prod/, /X-Team=ops/, /project-a/, /Clients · pi/])
    expect(screen.getByText(text)).toBeVisible();
});
