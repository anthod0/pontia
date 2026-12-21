import { fireEvent, render, screen } from "@testing-library/svelte";
import { expect, test, vi } from "vitest";
import type { McpServerView } from "../../src/api/types";
import Editor from "../../src/pages/mcp/Editor.svelte";
import { draft, input, validUrl } from "../../src/pages/mcp/model";

const server: McpServerView = {
  preset_id: null,
  id: "mcp_1",
  auth_mode: "none",
  oauth: null,
  name: "github",
  transport: "stdio",
  command: "npx",
  args: ["one argument"],
  url: null,
  enabled: false,
  workspace_ids: null,
  clients: null,
  headers: {},
  env: { TOKEN: { kind: "secret", is_set: true }, TOOLS: { kind: "plain", value: "repos" } },
  created_at: "",
  updated_at: "",
};

function editor(data: McpServerView | null = server) {
  const save = vi.fn();
  render(Editor, {
    server: data ?? undefined,
    save,
    workspaces: [],
    clients: [
      { client_type: "claude-agent", client_key: "default", name: "Claude Code", enabled: true },
      { client_type: "codex", client_key: "default", name: "Codex", enabled: true },
      { client_type: "acp", client_key: "kiro", name: "Kiro", enabled: true },
      { client_type: "acp", client_key: "grok", name: "Grok", enabled: true },
      { client_type: "acp", client_key: "custom", name: "Custom", enabled: false },
      { client_type: "pi", client_key: "default", name: "Pi", enabled: true },
      { client_type: "opencode", client_key: "default", name: "OpenCode", enabled: true },
    ],
    mobile: false,
    error: "",
    busy: false,
    cancel: vi.fn(),
    login: vi.fn(),
    logout: vi.fn(),
    remove: vi.fn(),
  });
  return save;
}

test("an unbound server requires rebinding before saving", () => {
  editor({ ...server, workspace_ids: [] });
  expect(screen.getByRole("button", { name: "Workspaces" })).toHaveAttribute(
    "aria-invalid",
    "true",
  );
  expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
});

test("blank replacement preserves a saved secret, undo discards changes and clear removes the field", async () => {
  const save = editor();
  const submit = () => fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await fireEvent.click(screen.getByText("Replace"));
  await submit();
  expect(save.mock.lastCall?.[0].env.TOKEN).toEqual({ kind: "keep" });
  const password = screen.getByPlaceholderText("Leave blank to keep the saved value");
  expect(password).toHaveAttribute("type", "password");
  await fireEvent.input(password, { target: { value: "replacement" } });
  await submit();
  expect(save.mock.lastCall?.[0].env.TOKEN).toEqual({ kind: "secret", value: "replacement" });
  await fireEvent.click(screen.getByText("Undo"));
  await fireEvent.click(screen.getByText("Clear"));
  await submit();
  expect(save.mock.lastCall?.[0].env).toEqual({ TOOLS: server.env.TOOLS });
});

test("all is null, selecting every individual client stays explicit, and OpenCode is disabled", async () => {
  const save = editor();
  await fireEvent.click(screen.getByRole("button", { name: "Clients" }));
  expect(screen.getByRole("checkbox", { name: "OpenCode" })).toBeDisabled();
  const codex = screen.getByRole("checkbox", { name: "Codex" });
  await fireEvent.click(codex);
  await fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(save.mock.lastCall?.[0].clients).toEqual(["claude-agent", "acp/kiro", "acp/grok", "pi"]);
  await fireEvent.click(codex);
  const all = screen.getByRole("checkbox", { name: /All supported clients/ });
  expect(all).toHaveAttribute("aria-checked", "mixed");
  await fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(save.mock.lastCall?.[0].clients).toEqual(
    expect.arrayContaining(["claude-agent", "acp/kiro", "acp/grok", "pi", "codex"]),
  );
  await fireEvent.click(all);
  await fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(save.mock.lastCall?.[0].clients).toBeNull();
  await fireEvent.click(all);
  expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
});

test("only the active transport is sent and argument boundaries survive switching back", () => {
  const form = draft(server);
  form.transport = "http";
  form.url = "https://example.org/mcp";
  expect(input(form)).toEqual({
    name: "github",
    transport: "http",
    auth_mode: "none",
    url: form.url,
    headers: {},
    clients: null,
    workspace_ids: null,
  });
  form.transport = "stdio";
  expect(input(form).args).toEqual(["one argument"]);
  expect(input(form).env?.TOKEN).toEqual({ kind: "keep" });
  expect(validUrl("http://user:pass@example.org")).toBe(false);
  expect(validUrl("file:///tmp/test")).toBe(false);
  expect(validUrl(form.url)).toBe(true);
});

test("remote headers keep missing credentials and reject duplicate names", async () => {
  const save = editor({
    ...server,
    transport: "http",
    command: null,
    args: [],
    url: "https://example.org/mcp",
    env: {},
    headers: {
      Authorization: { kind: "secret", is_set: false },
      Team: { kind: "plain", value: "docs" },
    },
  });
  expect(screen.getByText("Missing")).toBeVisible();
  await fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(save.mock.lastCall?.[0].headers.Authorization).toEqual({ kind: "keep" });
  await fireEvent.input(screen.getByDisplayValue("Team"), { target: { value: "Authorization" } });
  expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
});

test("OAuth excludes manual Authorization headers and is never sent on stdio", async () => {
  const save = editor({
    ...server,
    headers: { aUtHoRiZaTiOn: { kind: "plain", value: "token" } },
    url: "https://example.org",
  });
  expect(screen.queryByText("OAuth 2.1 sign-in")).toBeNull();
  await fireEvent.click(screen.getByText("SSE"));
  await fireEvent.click(screen.getByText("OAuth 2.1 sign-in"));
  expect(screen.getByRole("alert")).toHaveTextContent("Remove the Authorization header");
  expect(screen.getByText("Save and sign in")).toBeDisabled();
  await fireEvent.input(screen.getByDisplayValue("aUtHoRiZaTiOn"), { target: { value: "Team" } });
  await fireEvent.click(screen.getByText("Save and sign in"));
  expect(save).toHaveBeenCalledWith(
    expect.objectContaining({
      auth_mode: "oauth",
      headers: { Team: { kind: "plain", value: "token" } },
    }),
    true,
    true,
  );
  await fireEvent.click(screen.getByText("stdio"));
  await fireEvent.click(screen.getByText("Save"));
  expect(save.mock.lastCall?.[0].auth_mode).toBe("none");
  expect(save.mock.lastCall?.[0].oauth).toBeUndefined();
});

test("OAuth granted scopes toggle independently of client secret edits", async () => {
  const save = editor({
    ...server,
    transport: "http",
    url: "https://example.org",
    auth_mode: "oauth",
    oauth: {
      status: "expiring",
      authorized_at: 123,
      expires_at: 456,
      has_refresh_token: true,
      granted_scope: " read   write ",
      scopes: ["read"],
      client_mode: "manual",
      manual_client_id: "app",
      manual_client_secret_is_set: true,
      last_error: null,
    },
  });
  const granted = screen.getByRole("button", { name: "Granted scopes (2)" });
  expect(granted).toHaveAttribute("aria-expanded", "false");
  expect(screen.getByText("read write")).not.toBeVisible();
  await fireEvent.click(granted);
  expect(screen.getByText("read write")).toBeVisible();
  expect(granted).toHaveAttribute("aria-expanded", "true");
  await fireEvent.click(granted);
  expect(granted).toHaveAttribute("aria-expanded", "false");
  expect(save).not.toHaveBeenCalled();
  expect(screen.getByText("Automatic renewal")).toBeVisible();
  expect(screen.getByText("Custom OAuth client (optional)")).toHaveAttribute(
    "aria-expanded",
    "false",
  );
  await fireEvent.click(screen.getByText("Custom OAuth client (optional)"));
  await fireEvent.click(screen.getByText("Automatic sign-in"));
  expect(screen.getByText(/settings\/mcp\/oauth\/callback/)).toBeVisible();
  await fireEvent.click(screen.getByText("Paste link (default)"));
  expect(screen.queryByText("Callback URL")).toBeNull();
  const submit = () => fireEvent.click(screen.getByText("Save"));
  await fireEvent.click(screen.getByText("Replace"));
  await submit();
  expect(save.mock.lastCall?.[0].oauth).toEqual({ client_id: "app", scopes: ["read"] });
  await fireEvent.input(screen.getByLabelText("Client Secret"), { target: { value: "updated" } });
  await fireEvent.input(screen.getByLabelText("Scopes"), { target: { value: "read   write " } });
  await submit();
  expect(save.mock.lastCall?.[0].oauth).toEqual({
    client_id: "app",
    client_secret: "updated",
    scopes: ["read", "write"],
  });
  await fireEvent.click(screen.getByText("Undo"));
  await fireEvent.click(screen.getByText("Clear"));
  await submit();
  expect(save.mock.lastCall?.[0].oauth.client_secret).toBe("");
});

test("legacy ACP remains open-ended until the client selection changes", async () => {
  const save = editor({ ...server, clients: ["acp", "pi"] });
  const submit = () => fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await submit();
  expect(save.mock.lastCall?.[0].clients).toEqual(["acp", "pi"]);
  await fireEvent.click(screen.getByRole("button", { name: "Clients" }));
  await fireEvent.click(screen.getByRole("checkbox", { name: "Grok" }));
  await submit();
  expect(save.mock.lastCall?.[0].clients).toEqual(["acp/kiro", "pi"]);
});

test("editing another client preserves a disabled selection", async () => {
  const save = editor({ ...server, clients: ["acp/custom"] });
  await fireEvent.click(screen.getByRole("button", { name: "Clients" }));
  expect(screen.getByRole("checkbox", { name: "Custom" })).toBeChecked();
  await fireEvent.click(screen.getByRole("checkbox", { name: "Kiro" }));
  await fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(save.mock.lastCall?.[0].clients).toEqual(["acp/custom", "acp/kiro"]);
});

test("keeps and replaces a query credential without exposing it in the URL", async () => {
  const url = "https://mcp.map.baidu.com/mcp";
  const save = editor({
    ...server,
    transport: "http",
    url,
    query_secrets: { ak: { kind: "secret", is_set: true } },
  });
  const password = screen.getByLabelText(/\(\?ak\)/);
  expect(password).toHaveAttribute("type", "password");
  expect(password).toHaveValue("");
  const submit = () => fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await submit();
  expect(save.mock.lastCall?.[0].query_secrets.ak).toEqual({ kind: "keep" });
  await fireEvent.input(password, { target: { value: "replacement" } });
  await submit();
  expect(save.mock.lastCall?.[0]).toMatchObject({
    url,
    headers: {},
    query_secrets: { ak: { kind: "secret", value: "replacement" } },
  });
});

test("import switches servers without leaking edits, and only saves on submit", async () => {
  const save = editor(null);
  const paste = screen.getByLabelText("Paste Configuration to Import");
  const source =
    '{"mcpServers":{"docs":{"command":"npx","args":["pkg"]},"api":{"url":"https://api.test","headers":{"Authorization":"Bearer abc"}}}}';
  (paste as HTMLTextAreaElement).value = source;
  await fireEvent(
    paste,
    new window.InputEvent("input", { bubbles: true, inputType: "insertFromPaste" }),
  );
  expect(paste).toHaveValue(source);
  expect(screen.getByRole("status")).toHaveTextContent(
    "Detected mcpServers JSON · Filled in the fields for docs",
  );
  await fireEvent.input(screen.getByDisplayValue("pkg"), { target: { value: "edited" } });
  await fireEvent.click(screen.getByRole("combobox", { name: "Select a server" }));
  await fireEvent.pointerUp(await screen.findByRole("option", { name: "api" }), {
    button: 0,
    pointerType: "mouse",
  });
  expect(screen.getByRole("status")).toHaveTextContent("fields for api");
  expect(screen.getByDisplayValue("https://api.test")).toBeRequired();
  expect(screen.getByDisplayValue("Bearer abc")).toHaveAttribute("type", "password");
  expect(save).not.toHaveBeenCalled();
  await fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(save.mock.lastCall?.[0]).toEqual({
    name: "api",
    transport: "http",
    url: "https://api.test",
    auth_mode: "none",
    clients: null,
    workspace_ids: null,
    headers: { Authorization: { kind: "secret", value: "Bearer abc" } },
  });
});

test("manual parsing overwrites edits only on success and never submits", async () => {
  const save = editor(null);
  const paste = screen.getByLabelText("Paste Configuration to Import");
  const parse = screen.getByRole("button", { name: "Parse" });
  expect(parse).toBeDisabled();
  await fireEvent.input(paste, { target: { value: "uvx search" } });
  expect(screen.queryByDisplayValue("uvx")).toBeNull();
  await fireEvent.click(parse);
  expect(paste).toHaveValue("uvx search");
  await fireEvent.input(screen.getByDisplayValue("uvx"), { target: { value: "custom" } });
  await fireEvent.input(paste, { target: { value: "npx docs" } });
  expect(screen.queryByRole("status")).toBeNull();
  expect(screen.getByDisplayValue("custom")).toBeRequired();
  await fireEvent.click(parse);
  expect(screen.getByDisplayValue("npx")).toBeRequired();
  await fireEvent.input(paste, { target: { value: "{" } });
  await fireEvent.click(parse);
  expect(paste).toHaveAttribute("aria-invalid", "true");
  expect(screen.getByDisplayValue("npx")).toBeRequired();
  expect(save).not.toHaveBeenCalled();
});

test("custom remote sign-in can switch to automatic callback for this attempt", async () => {
  const save = editor({ ...server, url: "https://example.org" });
  await fireEvent.click(screen.getByText("SSE"));
  await fireEvent.click(screen.getByText("OAuth 2.1 sign-in"));
  await fireEvent.click(screen.getByText("Automatic sign-in"));
  await fireEvent.click(screen.getByText("Save and sign in"));
  expect(save).toHaveBeenCalledWith(expect.objectContaining({ auth_mode: "oauth" }), true, false);
});

test("Spaceship keeps the paste flow when saving edits and signing in", async () => {
  const save = editor({
    ...server,
    name: "spaceship",
    preset_id: "spaceship",
    transport: "http",
    url: "https://mcp.spaceship.com/mcp",
    auth_mode: "oauth",
  });
  expect(screen.queryByText("Sign-in method")).toBeNull();
  await fireEvent.click(screen.getByText("Custom OAuth client (optional)"));
  expect(screen.queryByText("Callback URL")).toBeNull();
  await fireEvent.input(screen.getByDisplayValue("spaceship"), { target: { value: "domains" } });
  await fireEvent.click(screen.getByText("Save and sign in"));
  expect(save).toHaveBeenCalledWith(expect.objectContaining({ name: "domains" }), true, true);
});
