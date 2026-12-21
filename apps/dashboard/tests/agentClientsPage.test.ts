import { readStored, scopedKey } from "$lib/storage";
import Toaster from "../src/lib/components/ui/sonner/sonner.svelte";
import "./shallowRouting";
import { testDevice } from "./deviceFixture";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import AgentClientsPage from "../src/pages/AgentClientsPage.svelte";
import MobileClientsSettings from "../src/views/mobile/settings/MobileClientsSettings.svelte";
import MobileSettingsHost from "./components/layout/MobileSettingsHost.svelte";
import type { AgentClientAuthMethod, AgentClientView } from "../src/api/types";

const api = vi.hoisted(() => ({
  listAgentClients: vi.fn(),
  listAgentClientModels: vi.fn(),
  setAgentClientDefaultModel: vi.fn(),
  listAgentProfiles: vi.fn(),
  patchAgentClient: vi.fn(),
  resetAgentClient: vi.fn(),
  setupAgentClient: vi.fn(),
  installAgentClient: vi.fn(),
  upgradeAgentClient: vi.fn(),
  checkAgentClientUpdates: vi.fn(),
  getLatestAgentClientOperation: vi.fn(),
  getAgentClientOperation: vi.fn(),
  cancelAgentClientOperation: vi.fn(),
  streamAgentClientOperation: vi.fn(),
  getAgentClientAuth: vi.fn(),
  getAgentClientQuota: vi.fn(),
  logoutAgentClient: vi.fn(),
  startAgentClientLogin: vi.fn(),
  getAgentClientLoginSession: vi.fn(),
  streamAgentClientLoginSession: vi.fn(),
  cancelAgentClientLogin: vi.fn(),
  submitAgentClientLoginInput: vi.fn(),
}));
vi.mock("../src/api/client", async (importOriginal) => {
  const original = await importOriginal();
  const mocked = await (() => api)(importOriginal);
  return {
    ...original,
    ...mocked,
    createApi: (device) => ({ ...original.createApi(device), ...mocked }),
  };
});
const peer = (key: string): AgentClientView => ({
  id: `opaque-${key}`,
  client_type: "acp",
  client_key: key,
  short_id: key,
  name: key,
  enabled: true,
  detection: { status: "unknown", detail: null },
  setup: { status: "not_required" },
  setup_command: null,
  auth_supported: false,
  quota_supported: false,
  default_model_editable: false,
  version: null,
  upgrade: {
    supported: false,
    unavailable_reason: "Upgrade unavailable for this client",
    active_session_count: null,
  },
  update_check: {
    status: "unsupported",
    update_available: false,
    checked_at: null,
    latest_version: null,
    stale: false,
    error: null,
    unavailable_reason: "Update check unavailable",
  },
  version_checked_at: null,
  has_record: true,
  created_at: null,
  updated_at: null,
});

const pi = {
  ...peer("pi"),
  default_model_editable: true,
  client_type: "pi",
  client_key: "default",
};
function trackClientDependencies() {
  const keys = [["agent-clients"], ["bot-clients"], [testDevice.id, "session-creation-options"]];
  for (const key of keys) testDevice.queryClient.setQueryData(key, []);
  const profileReads = api.listAgentProfiles.mock.calls.length;
  return async () => {
    await waitFor(() => {
      for (const key of keys)
        expect(testDevice.queryClient.getQueryState(key)?.isInvalidated).toBe(true);
      expect(api.listAgentProfiles.mock.calls.length).toBeGreaterThan(profileReads);
    });
  };
}

const nav = () => screen.getByRole("navigation", { name: "Agent clients" });

beforeEach(() => {
  vi.resetAllMocks();
  api.listAgentClientModels.mockResolvedValue({
    models: [],
    version: null,
    fetched_at: Date.now(),
  });
  api.getAgentClientQuota.mockResolvedValue({ state: "unsupported" });
  api.getLatestAgentClientOperation.mockResolvedValue(null);
  api.listAgentProfiles.mockResolvedValue([]);
  api.checkAgentClientUpdates.mockResolvedValue([peer("grok"), pi]);
  api.listAgentClients.mockResolvedValue([peer("grok"), pi]);
});

test("a client shows its settings without a configuration editor or internal record details", async () => {
  api.listAgentClients.mockResolvedValue([
    {
      ...pi,
      detection: { status: "not_detected", detail: null },
      updated_at: "2026-11-24T09:10:27Z",
    },
  ]);
  const user = userEvent.setup();
  render(AgentClientsPage);
  await user.click(await screen.findByRole("button", { name: /pi/ }));
  expect(screen.getByRole("switch", { name: "Enable pi" })).toBeEnabled();
  expect(screen.getByText("Not found on this device. Install it, then refresh.")).toBeVisible();
  expect(screen.queryByText("Version")).toBeNull();
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(screen.queryByText("Effective configuration")).toBeNull();
  expect(screen.queryByText(/Database record/)).toBeNull();
  expect(screen.queryByText(/pi \/ pi/)).toBeNull();
  expect(screen.queryByText("opaque-pi")).toBeNull();
});

test.each(["authenticated", "unauthenticated"] as const)(
  "status-only authentication shows terminal guidance according to live state (%s)",
  async (state) => {
    api.listAgentClients.mockResolvedValue([
      {
        ...pi,
        auth_supported: true,
        detection: { status: "detected", detail: "/usr/bin/pi" },
        install: {
          supported: true,
          provenance: "vendor_native",
          available_actions: [],
          methods: [],
          auth: {
            login_command: "pi auth login openai",
            headless_login_command: null,
            env_vars: ["OPENAI_API_KEY"],
            docs_url: "https://example.com/auth",
          },
        },
      },
    ]);
    api.getAgentClientAuth.mockResolvedValue(
      clientAuth(state, { methods: [], account: { label: "Pi account" } }),
    );
    render(AgentClientsPage);
    if (state === "authenticated") {
      expect(await screen.findByText("Signed in · Pi account")).toBeVisible();
      expect(screen.queryByText("pi auth login openai")).toBeNull();
      expect(screen.queryByText(/OPENAI_API_KEY/)).toBeNull();
    } else {
      expect(await screen.findByText("pi auth login openai")).toBeVisible();
      expect(screen.getByText(/OPENAI_API_KEY/)).toBeVisible();
    }
    expect(screen.getByRole("link", { name: "Sign-in docs" })).toHaveAttribute(
      "href",
      "https://example.com/auth",
    );
    expect(api.getAgentClientAuth).toHaveBeenCalledWith(
      expect.objectContaining({ client_type: "pi", client_key: "default" }),
      expect.objectContaining({ signal: expect.any(AbortSignal) }),
    );
  },
);

const loginMethod = {
  id: "chatgpt",
  label: "ChatGPT",
  kind: "device_code" as const,
  recommended: true,
  remote_compatible: true,
  start_fields: [],
};

const clientAuth = (
  state: "authenticated" | "unauthenticated",
  overrides: Record<string, unknown> = {},
) => ({
  state,
  checked_at: "2026-11-30T00:00:00.000Z",
  methods: [loginMethod],
  supports_logout: false,
  ...overrides,
});

const kiroFreeLogin = {
  id: "kiro_device_free",
  label: "Kiro Free (AWS Builder ID)",
  kind: "device_code",
  recommended: true,
  remote_compatible: true,
  start_fields: [],
} satisfies AgentClientAuthMethod;

const kiroIamLogin = {
  id: "kiro_device_pro",
  label: "Kiro Pro (IAM Identity Center)",
  kind: "device_code",
  recommended: false,
  remote_compatible: true,
  start_fields: [
    {
      name: "identity_provider",
      label: "Identity provider URL",
      kind: { type: "url" },
      required: true,
    },
    {
      name: "region",
      label: "Region",
      kind: { type: "text" },
      required: true,
      default_value: "us-east-1",
    },
  ],
} satisfies AgentClientAuthMethod;

const kiroClient = (): AgentClientView => ({
  ...peer("kiro"),
  name: "Kiro",
  quota_supported: true,
  auth_supported: true,
  detection: { status: "detected", detail: "/usr/bin/kiro-cli" },
});

async function openKiroIamLogin(user: ReturnType<typeof userEvent.setup>) {
  await user.click(await screen.findByRole("button", { name: "Sign in" }));
  const dialog = screen.getByRole("dialog");
  await user.click(within(dialog).getByRole("radio", { name: "Kiro Pro (IAM Identity Center)" }));
  return dialog;
}

function mockKiroSignedOut() {
  const client = kiroClient();
  api.listAgentClients.mockResolvedValue([client]);
  api.getAgentClientAuth.mockResolvedValue(
    clientAuth("unauthenticated", { methods: [kiroFreeLogin, kiroIamLogin] }),
  );
  return client;
}

test("a managed signed-in account can sign out and shows the refreshed status", async () => {
  const user = userEvent.setup();
  const client = {
    ...pi,
    name: "Codex",
    client_type: "codex",
    auth_supported: true,
    detection: { status: "detected" as const, detail: "/usr/bin/codex" },
  };
  api.listAgentClients.mockResolvedValue([client]);
  api.getAgentClientAuth.mockResolvedValue(
    clientAuth("authenticated", {
      account: { label: "user@example.com" },
      supports_logout: true,
    }),
  );
  api.logoutAgentClient.mockResolvedValue(clientAuth("unauthenticated"));

  render(AgentClientsPage);
  const logout = await screen.findByRole("button", { name: "Sign out" });
  const checkLogout = trackClientDependencies();
  await user.click(logout);
  await checkLogout();
  expect(await screen.findByRole("button", { name: "Sign in" })).toBeEnabled();
  expect(screen.queryByRole("button", { name: "Sign out" })).toBeNull();
});

test("an available online login starts a session and refreshes the account after success", async () => {
  const user = userEvent.setup();
  const client = {
    ...pi,
    name: "Codex",
    client_type: "codex",
    auth_supported: true,
    detection: { status: "detected" as const, detail: "/usr/bin/codex" },
  };
  const signedOut = clientAuth("unauthenticated");
  const signedIn = clientAuth("authenticated", {
    account: { label: "user@example.com" },
    supports_logout: true,
  });
  api.listAgentClients.mockResolvedValue([client]);
  api.getAgentClientAuth.mockResolvedValueOnce(signedOut).mockResolvedValue(signedIn);
  api.startAgentClientLogin.mockResolvedValue({
    session_id: "login-1",
    client_type: "codex",
    client_key: "default",
    method_id: "chatgpt",
    state: "succeeded",
    step: {
      type: "succeeded",
      status: clientAuth("authenticated", { account: { label: "stale" } }),
    },
    sequence: 1,
    created_at: "2026-11-30T00:00:00.000Z",
    updated_at: "2026-11-30T00:00:01.000Z",
    expires_at: "2026-11-30T00:05:00.000Z",
    terminal_at: "2026-11-30T00:00:01.000Z",
  });

  render(AgentClientsPage);
  await user.click(await screen.findByRole("button", { name: "Sign in" }));
  const dialog = screen.getByRole("dialog");
  const checkLogin = trackClientDependencies();
  await user.click(within(dialog).getByRole("button", { name: "Sign in" }));
  await checkLogin();

  expect(await screen.findByRole("button", { name: "Sign out" })).toBeEnabled();
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
});

test("Kiro IAM login starts with an empty Start URL and keeps the Region default", async () => {
  const user = userEvent.setup();
  mockKiroSignedOut();

  render(AgentClientsPage);
  const dialog = await openKiroIamLogin(user);

  expect(within(dialog).getByRole("textbox", { name: "Identity provider URL" })).toHaveValue("");
  expect(within(dialog).getByRole("textbox", { name: "Region" })).toHaveValue("us-east-1");
});

test("Kiro IAM login remembers a trimmed Start URL and restores it after remounting", async () => {
  const user = userEvent.setup();
  const client = mockKiroSignedOut();
  api.startAgentClientLogin.mockRejectedValue(new Error("login stopped"));
  const first = render(AgentClientsPage);
  const firstDialog = await openKiroIamLogin(user);
  const startUrl = within(firstDialog).getByRole("textbox", {
    name: "Identity provider URL",
  });
  await user.type(startUrl, "  https://d-example.awsapps.com/start  ");
  await user.click(within(firstDialog).getByRole("button", { name: "Sign in" }));

  await waitFor(() =>
    expect(localStorage.getItem("pontia.kiroIamStartUrl")).toBe(
      "https://d-example.awsapps.com/start",
    ),
  );
  expect(api.startAgentClientLogin).toHaveBeenCalledWith(client, kiroIamLogin.id, {
    identity_provider: "https://d-example.awsapps.com/start",
    region: "us-east-1",
  });

  first.unmount();
  render(AgentClientsPage);
  const reopenedDialog = await openKiroIamLogin(user);
  expect(
    within(reopenedDialog).getByRole("textbox", { name: "Identity provider URL" }),
  ).toHaveValue("https://d-example.awsapps.com/start");
  expect(within(reopenedDialog).getByRole("textbox", { name: "Region" })).toHaveValue("us-east-1");
});

test("Kiro IAM login treats blank or unavailable storage as empty", async () => {
  const user = userEvent.setup();
  mockKiroSignedOut();
  localStorage.setItem("pontia.kiroIamStartUrl", "   ");
  const first = render(AgentClientsPage);
  const firstDialog = await openKiroIamLogin(user);
  expect(within(firstDialog).getByRole("textbox", { name: "Identity provider URL" })).toHaveValue(
    "",
  );
  first.unmount();

  const storage = vi.spyOn(window, "localStorage", "get").mockImplementation(() => {
    throw new DOMException("The operation is insecure.", "SecurityError");
  });
  try {
    render(AgentClientsPage);
    const reopenedDialog = await openKiroIamLogin(user);
    expect(
      within(reopenedDialog).getByRole("textbox", { name: "Identity provider URL" }),
    ).toHaveValue("");
  } finally {
    storage.mockRestore();
  }
});

test("interactive login input refreshes the account when the input completes the session", async () => {
  const user = userEvent.setup();
  const client = {
    ...pi,
    name: "Codex",
    client_type: "codex",
    auth_supported: true,
    detection: { status: "detected" as const, detail: "/usr/bin/codex" },
  };
  const signedOut = clientAuth("unauthenticated");
  const signedIn = clientAuth("authenticated", { supports_logout: true });
  const inputSession = {
    session_id: "login-1",
    client_type: "codex",
    client_key: "default",
    method_id: "chatgpt",
    state: "awaiting_user" as const,
    step: {
      type: "await_input" as const,
      prompt: "Paste the authorization code",
      fields: [
        {
          name: "code",
          label: "Authorization code",
          kind: { type: "text" as const },
          required: true,
        },
      ],
    },
    sequence: 2,
    created_at: "2026-11-30T00:00:00.000Z",
    updated_at: "2026-11-30T00:00:01.000Z",
    expires_at: "2026-11-30T00:05:00.000Z",
  };
  api.listAgentClients.mockResolvedValue([client]);
  api.getAgentClientAuth.mockResolvedValueOnce(signedOut).mockResolvedValue(signedIn);
  api.startAgentClientLogin.mockResolvedValue({
    ...inputSession,
    state: "starting",
    step: { type: "pending" },
    sequence: 1,
  });
  api.streamAgentClientLoginSession.mockResolvedValue(
    new Response(`event: updated\ndata: ${JSON.stringify(inputSession)}\n\n`, {
      headers: { "Content-Type": "text/event-stream" },
    }),
  );
  api.getAgentClientLoginSession.mockResolvedValue({
    ...inputSession,
    sequence: 1,
    state: "starting",
    step: { type: "pending" },
  });
  api.submitAgentClientLoginInput.mockResolvedValue({
    ...inputSession,
    state: "succeeded",
    step: { type: "succeeded", status: signedIn },
    sequence: 3,
  });

  render(AgentClientsPage);
  await user.click(await screen.findByRole("button", { name: "Sign in" }));
  await user.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Sign in" }));
  await user.type(await screen.findByRole("textbox", { name: "Authorization code" }), "code-123");
  await user.click(screen.getByRole("button", { name: "Continue" }));

  expect(await screen.findByRole("button", { name: "Sign out" })).toBeEnabled();
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
});

test("device-code instructions survive an account refresh after opening the verification page", async () => {
  const user = userEvent.setup();
  const client = {
    ...pi,
    name: "Codex",
    client_type: "codex",
    auth_supported: true,
    detection: { status: "detected" as const, detail: "/usr/bin/codex" },
  };
  api.listAgentClients.mockResolvedValue([client]);
  api.getAgentClientAuth.mockResolvedValue(clientAuth("unauthenticated"));
  const first = render(AgentClientsPage);
  await screen.findByRole("button", { name: "Sign in" });
  first.unmount();
  const refresh = Promise.withResolvers<ReturnType<typeof clientAuth>>();
  api.getAgentClientAuth.mockReturnValueOnce(refresh.promise);
  api.startAgentClientLogin.mockResolvedValue({
    session_id: "login-1",
    client_type: "codex",
    client_key: "default",
    method_id: "chatgpt",
    state: "awaiting_user",
    step: {
      type: "device_code",
      verification_url: "https://example.test/device",
      user_code: "ABCD-EFGH",
    },
    sequence: 1,
    created_at: "2026-11-30T00:00:00.000Z",
    updated_at: "2026-11-30T00:00:00.000Z",
    expires_at: "2026-11-30T00:05:00.000Z",
  });
  api.streamAgentClientLoginSession.mockImplementation(() => new Promise(() => {}));

  render(AgentClientsPage);
  await user.click(await screen.findByRole("button", { name: "Sign in" }));
  await user.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Sign in" }));

  expect(await screen.findByText("ABCD-EFGH")).toBeVisible();
  const link = screen.getByRole("link", { name: "Open sign-in page" });
  await user.click(link);
  refresh.resolve(clientAuth("unauthenticated", { methods: [], active_session_id: "login-1" }));
  await refresh.promise;
  await user.click(screen.getByRole("button", { name: "Copy" }));
  expect(await navigator.clipboard.readText()).toBe("ABCD-EFGH");
  expect(screen.getByText("ABCD-EFGH")).toBeVisible();
  expect(screen.getByRole("link", { name: "Open sign-in page" })).toHaveAttribute(
    "href",
    "https://example.test/device",
  );
});

test("opens the client identified in the settings URL", async () => {
  const previousUrl = window.location.href;
  try {
    window.history.replaceState({}, "", "/dashboard/settings/clients?client=pi%3Adefault");
    render(AgentClientsPage);
    expect(await screen.findByRole("heading", { name: "pi" })).toBeVisible();
  } finally {
    window.history.replaceState({}, "", previousUrl);
  }
});

test("the first client is selected and the list shows one status per client, detected clients first", async () => {
  api.listAgentClients.mockResolvedValue([
    { ...peer("kiro"), name: "Kiro", detection: { status: "not_detected", detail: null } },
    {
      ...pi,
      name: "Codex",
      client_type: "codex",
      detection: { status: "detected", detail: "/usr/bin/codex" },
      setup: { status: "required", detail: "Missing daemon" },
      setup_command: "pontia setup codex",
    },
    {
      ...peer("grok"),
      name: "Grok",
      detection: { status: "detected", detail: null },
      enabled: false,
    },
    {
      ...peer("antigravity"),
      name: "Antigravity",
      detection: { status: "detected", detail: null },
    },
  ]);
  render(AgentClientsPage);
  expect(await screen.findByRole("heading", { name: "Codex" })).toBeVisible();
  const items = within(nav()).getAllByRole("button");
  expect(items.map((item) => item.textContent?.replace(/\s+/g, " ").trim())).toEqual([
    "Codex Needs initialization",
    "Grok Disabled",
    "Antigravity Enabled",
    "Kiro Not detected",
  ]);
  expect(nav()).toHaveTextContent("Detected · 3");
  expect(nav()).toHaveTextContent("Not detected · 1");
  expect(items[0]).toHaveAttribute("aria-current", "true");
  expect(screen.getByText("Needs initialization: Missing daemon")).toBeVisible();
  expect(screen.getByText("pontia setup codex")).toBeVisible();
  expect(screen.getByText("/usr/bin/codex")).toBeVisible();
});

test("a client shows its detected version only when one is recorded", async () => {
  api.listAgentClients.mockResolvedValue([{ ...pi, name: "Pi", version: "0.70.2" }, peer("grok")]);
  const user = userEvent.setup();
  render(AgentClientsPage);
  await user.click(await screen.findByRole("button", { name: /^Pi/ }));
  expect(screen.getByText("0.70.2")).toBeInTheDocument();
  expect(nav()).not.toHaveTextContent("0.70.2");
  await user.click(screen.getByRole("button", { name: /grok/ }));
  expect(screen.queryByText("0.70.2")).toBeNull();
});

test("client settings link to Agent profiles with the client's profile count", async () => {
  api.listAgentProfiles.mockResolvedValue([
    { profile_id: "a", client_type: "pi", client_key: "default" },
    { profile_id: "b", client_type: "pi", client_key: "default" },
    { profile_id: "c", client_type: "acp", client_key: "grok" },
  ]);
  const user = userEvent.setup();
  render(AgentClientsPage);
  await user.click(await screen.findByRole("button", { name: /^pi/ }));
  const link = await screen.findByRole("link", { name: /Customize models and parameters/ });
  await waitFor(() => expect(link).toHaveTextContent("2 custom presets"));
  expect(link).toHaveAttribute("href", expect.stringMatching(/\/settings\/agent-profiles$/));
});

test("disable sends only the enabled setting and reset removes the entire selected record", async () => {
  const user = userEvent.setup();
  api.patchAgentClient.mockImplementation(async (target, patch) => ({ ...target, ...patch }));
  render(AgentClientsPage);
  await user.click(await screen.findByRole("button", { name: /pi/ }));
  const checkToggle = trackClientDependencies();
  await user.click(screen.getByRole("switch", { name: "Enable pi" }));
  await waitFor(() =>
    expect(api.patchAgentClient).toHaveBeenCalledWith(
      expect.objectContaining({ client_key: "default" }),
      { enabled: false },
    ),
  );
  await checkToggle();
  expect(screen.getByRole("switch", { name: "Enable pi" })).not.toBeChecked();
  const checkReset = trackClientDependencies();
  await user.click(screen.getByRole("button", { name: "Restore default" }));
  const dialog = screen.getByRole("alertdialog");
  await user.click(within(dialog).getByRole("button", { name: "Restore default" }));
  await waitFor(() =>
    expect(api.resetAgentClient).toHaveBeenCalledWith(
      expect.objectContaining({ client_key: "default" }),
    ),
  );
  await checkReset();
});

test("a failed toggle shows the error", async () => {
  render(Toaster);
  const user = userEvent.setup();
  api.patchAgentClient.mockRejectedValue(new Error("Rejected"));
  render(AgentClientsPage);
  await user.click(await screen.findByRole("button", { name: /pi/ }));
  await user.click(screen.getByRole("switch", { name: "Enable pi" }));
  expect(await screen.findByText("Rejected")).toBeInTheDocument();
});

test("a failed load shows the error with a retry", async () => {
  render(Toaster);
  const user = userEvent.setup();
  api.listAgentClients.mockRejectedValueOnce(new Error("Device is offline"));
  render(AgentClientsPage);
  await screen.findByText("Device is offline");
  await user.click(screen.getByRole("button", { name: "Retry" }));
  expect(await screen.findByRole("button", { name: /grok/ })).toBeVisible();
  expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
});

test("Grok can be enabled and reset", async () => {
  const user = userEvent.setup();
  render(AgentClientsPage);
  await user.click(await screen.findByRole("button", { name: /grok/ }));
  expect(screen.queryByRole("button", { name: "Add custom client" })).toBeNull();
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(screen.queryByText("Pontia integration")).toBeNull();
  expect(screen.getByRole("switch", { name: "Enable grok" })).toBeEnabled();
  await user.click(screen.getByRole("button", { name: "Restore default" }));
  await user.click(
    within(screen.getByRole("alertdialog")).getByRole("button", { name: "Restore default" }),
  );
  await waitFor(() =>
    expect(api.resetAgentClient).toHaveBeenCalledWith(
      expect.objectContaining({ client_key: "grok" }),
    ),
  );
});

test("an available installer is confirmed and starts with automatic setup and enablement", async () => {
  const user = userEvent.setup();
  const method = {
    id: "official_script",
    label: "Official installer",
    recommended: true,
    supported_on_platform: true,
    source_summary: "https://example.test/install.sh",
    target_summary: "~/.local/bin/kiro-cli",
    prerequisites: [
      {
        id: "bash",
        label: "bash",
        required: true,
        satisfied: true,
        detected_detail: "/usr/bin/bash",
        missing_hint: null,
      },
    ],
    ready: true,
  };
  const client: AgentClientView = {
    ...peer("kiro"),
    name: "Kiro",
    enabled: false,
    detection: { status: "not_detected", detail: null },
    install: {
      supported: true,
      provenance: "not_installed",
      available_actions: ["install"],
      methods: [method],
      auth: {
        login_command: "kiro-cli login",
        headless_login_command: null,
        env_vars: [],
        docs_url: null,
      },
    },
  };
  api.listAgentClients.mockResolvedValue([client]);
  api.installAgentClient.mockResolvedValue({
    id: "install-1",
    client_type: "acp",
    client_key: "kiro",
    method_id: method.id,
    phase: "done",
    status: "succeeded",
    cancel_requested: false,
    error: null,
    log_size: 8,
    output_offset: 0,
    next_offset: 8,
    output: "verified",
  });
  render(AgentClientsPage);
  await user.click(await screen.findByRole("button", { name: /^Kiro/ }));
  await user.click(screen.getByRole("button", { name: "Install", exact: true }));
  const dialog = screen.getByRole("dialog");
  const checkInstall = trackClientDependencies();
  await user.click(within(dialog).getByRole("button", { name: "Install", exact: true }));
  await checkInstall();
  await waitFor(() =>
    expect(api.installAgentClient).toHaveBeenCalledWith(client, method.id, "setupAndEnable"),
  );
  expect(screen.getByRole("button", { name: "View output" })).toBeEnabled();
});

const installOperation = (
  status: "running" | "succeeded" | "failed" | "cancelled" = "running",
) => ({
  id: "install-1",
  action: "install",
  client_type: "acp",
  client_key: "kiro",
  method_id: "official_script",
  phase: status === "succeeded" ? ("done" as const) : ("installing" as const),
  status,
  cancel_requested: false,
  error: status === "failed" ? "Process exited with 1" : null,
  log_size: 6,
  output_offset: 0,
  next_offset: 6,
  output: "first\n",
});

test("cancelling an installation requires confirmation and keeps the dialog open while cancellation is pending", async () => {
  const user = userEvent.setup();
  const client = { ...peer("kiro"), name: "Kiro" };
  const running = installOperation();
  api.listAgentClients.mockResolvedValue([client]);
  api.getLatestAgentClientOperation.mockResolvedValue(running);
  api.streamAgentClientOperation.mockImplementation(() => new Promise(() => {}));
  api.cancelAgentClientOperation.mockResolvedValue({ ...running, cancel_requested: true });
  render(AgentClientsPage);
  await user.click(await screen.findByRole("button", { name: "Cancel" }));
  const dialog = screen.getByRole("alertdialog");
  await user.click(within(dialog).getByRole("button", { name: "Cancel installation" }));
  await waitFor(() => expect(api.cancelAgentClientOperation).toHaveBeenCalledWith(running.id));
  expect(screen.getByRole("alertdialog")).toBeVisible();
  expect(within(dialog).getByRole("button", { name: "Cancelling…" })).toBeDisabled();
});

test("a detected client shows its current status and hides the previous failed install", async () => {
  api.listAgentClients.mockResolvedValue([{ ...kiroClient(), auth_supported: false }]);
  api.getLatestAgentClientOperation.mockResolvedValue(installOperation("failed"));
  render(AgentClientsPage);
  expect(await screen.findByRole("button", { name: "Kiro Enabled" })).toBeVisible();
  expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
  expect(screen.queryByRole("button", { name: "View output" })).toBeNull();
});

test("idle settings do not poll operation snapshots or open a stream", async () => {
  api.listAgentClients.mockResolvedValue([setupClient()]);
  render(AgentClientsPage);
  await screen.findByRole("button", { name: "Initialize" });
  await new Promise((resolve) => setTimeout(resolve, 1700));
  expect(api.getLatestAgentClientOperation).toHaveBeenCalledTimes(1);
  expect(api.getAgentClientOperation).not.toHaveBeenCalled();
  expect(api.streamAgentClientOperation).not.toHaveBeenCalled();
});

test("a disconnected installation stream resumes from the next byte offset", async () => {
  const client = { ...peer("kiro"), name: "Kiro" };
  const running = installOperation();
  api.listAgentClients.mockResolvedValue([client]);
  api.getLatestAgentClientOperation.mockResolvedValue(running);
  api.streamAgentClientOperation
    .mockRejectedValueOnce(new TypeError("Failed to fetch"))
    .mockImplementation(() => new Promise(() => {}));
  api.getAgentClientOperation.mockResolvedValue({
    ...running,
    log_size: 13,
    output_offset: 6,
    next_offset: 13,
    output: "second\n",
  });
  render(AgentClientsPage);
  await waitFor(
    () =>
      expect(api.streamAgentClientOperation).toHaveBeenLastCalledWith(
        running.id,
        13,
        expect.any(AbortSignal),
      ),
    { timeout: 4000 },
  );
  expect(api.getAgentClientOperation).toHaveBeenCalledWith(running.id, 6, {
    signal: expect.any(AbortSignal),
  });
});

test("a reopened completed installation loads output omitted from the latest tail snapshot", async () => {
  const user = userEvent.setup();
  const client = { ...peer("kiro"), name: "Kiro" };
  const completed = {
    ...installOperation("succeeded"),
    log_size: 70_000,
    output_offset: 65_536,
    next_offset: 70_000,
    output: "tail",
  };
  api.listAgentClients.mockResolvedValue([client]);
  api.getLatestAgentClientOperation.mockResolvedValue(completed);
  api.getAgentClientOperation.mockImplementation(async (_id, offset) =>
    offset === 0
      ? { ...completed, output_offset: 0, next_offset: 65_536, output: "head" }
      : completed,
  );
  render(AgentClientsPage);
  await user.click(await screen.findByRole("button", { name: "View output" }));
  expect(within(screen.getByRole("dialog")).getByText("headtail")).toBeVisible();
  expect(api.getAgentClientOperation).toHaveBeenNthCalledWith(1, completed.id, 0);
  expect(api.getAgentClientOperation).toHaveBeenNthCalledWith(2, completed.id, 65_536);
});

const setupClient = (): AgentClientView => ({
  ...peer("default"),
  client_type: "pi",
  name: "Pi",
  enabled: false,
  detection: { status: "unknown", detail: null },
  setup: { status: "required", detail: "Missing extension" },
  setup_command: "pontia setup pi",
});
const operation = (status: "running" | "succeeded" | "failed") => ({
  ...installOperation(status),
  action: "setup",
  phase: status === "succeeded" ? "done" : "setting_up",
  method_id: null,
  log_size: 0,
  next_offset: 0,
  id: "setup-1",
  client_type: "pi",
  client_key: "default",
  status,
  error: status === "failed" ? "Process exited with 1" : null,
  output: "",
});

test("setup enables the selected client", async () => {
  const user = userEvent.setup();
  api.listAgentClients.mockResolvedValue([setupClient()]);
  api.setupAgentClient.mockResolvedValue(operation("running"));
  let stream!: ReadableStreamDefaultController<Uint8Array>;
  api.streamAgentClientOperation.mockResolvedValue(
    new Response(
      new ReadableStream({
        start(controller) {
          stream = controller;
        },
      }),
    ),
  );
  render(AgentClientsPage);
  await user.click(await screen.findByRole("button", { name: /^Pi/ }));
  const checkSetup = trackClientDependencies();
  await user.click(screen.getByRole("button", { name: "Initialize" }));
  expect(api.setupAgentClient).toHaveBeenCalledWith(setupClient());
  expect(api.streamAgentClientOperation).toHaveBeenCalledWith(
    "setup-1",
    0,
    expect.any(AbortSignal),
  );
  expect(within(nav()).getByRole("button", { name: /^Pi/ })).toHaveTextContent("Initializing…");
  api.listAgentClients.mockResolvedValue([
    { ...setupClient(), enabled: true, setup: { status: "initialized" } },
  ]);
  stream.enqueue(
    new TextEncoder().encode(
      'event: log\ndata: {"offset":0,"next_offset":12,"chunk":"Setup output"}\n\n',
    ),
  );
  const state = { id: "setup-1", status: "succeeded", phase: "done" };
  stream.enqueue(
    new TextEncoder().encode(
      `event: done\ndata: ${JSON.stringify({ operation: state, log_size: 12 })}\n\n`,
    ),
  );
  stream.close();
  await waitFor(() => expect(screen.getByRole("switch", { name: "Enable Pi" })).toBeChecked(), {
    timeout: 4000,
  });
  await checkSetup();
  expect(screen.getByText("Initialization completed. The client is enabled.")).toBeVisible();
  expect(screen.getByRole("button", { name: "Reinitialize" })).toBeEnabled();
  await user.click(screen.getByRole("button", { name: "View output" }));
  expect(within(screen.getByRole("dialog")).getByText("Setup output")).toBeVisible();
});

test("other clients stay selectable while setup runs, but cannot start another setup", async () => {
  const user = userEvent.setup();
  const other = { ...setupClient(), id: "other", client_type: "codex", name: "Codex" };
  api.listAgentClients.mockResolvedValue([setupClient(), other]);
  api.getLatestAgentClientOperation.mockResolvedValue(operation("running"));
  api.streamAgentClientOperation.mockImplementation(() => new Promise(() => {}));
  api.cancelAgentClientOperation.mockResolvedValue({
    ...operation("running"),
    cancel_requested: true,
  });
  render(AgentClientsPage);
  await screen.findByRole("button", { name: "Cancel" });
  await user.click(within(nav()).getByRole("button", { name: /^Codex/ }));
  expect(screen.getByRole("heading", { name: "Codex" })).toBeVisible();
  expect(screen.getByRole("button", { name: "Initialize" })).toBeDisabled();
  expect(within(nav()).getByRole("button", { name: /^Pi/ })).toHaveTextContent("Initializing…");
  await user.click(within(nav()).getByRole("button", { name: /^Pi/ }));
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(api.cancelAgentClientOperation).toHaveBeenCalledWith("setup-1");
  expect(screen.getByRole("button", { name: "Cancelling…" })).toBeDisabled();
});

test("a reopened page recovers a running setup across a temporary disconnect and permits retry after failure", async () => {
  const user = userEvent.setup();
  api.listAgentClients.mockResolvedValue([setupClient()]);
  api.getLatestAgentClientOperation.mockResolvedValue(operation("running"));
  api.streamAgentClientOperation
    .mockRejectedValueOnce(new TypeError("Failed to fetch"))
    .mockImplementation(() => new Promise(() => {}));
  api.getAgentClientOperation.mockResolvedValue(operation("failed"));
  api.setupAgentClient.mockResolvedValue({ ...operation("running"), id: "retry" });
  render(AgentClientsPage);
  await user.click(await screen.findByRole("button", { name: /^Pi/ }));
  expect(api.getAgentClientOperation).toHaveBeenCalledWith("setup-1", 0, {
    signal: expect.any(AbortSignal),
  });
  await waitFor(() => expect(screen.getByRole("button", { name: "Retry" })).toBeEnabled(), {
    timeout: 6000,
  });
  expect(screen.getByText("Initialization failed: Process exited with 1")).toBeVisible();
  expect(within(nav()).getByRole("button", { name: /^Pi/ })).toHaveTextContent(
    "Initialization failed",
  );
  expect(screen.getByRole("switch", { name: "Enable Pi" })).not.toBeChecked();
  await user.click(screen.getByRole("button", { name: "Retry" }));
  expect(api.setupAgentClient).toHaveBeenCalledTimes(1);
});

test("phones refresh from the top bar and return from a client with its back button", async () => {
  window.history.pushState({}, "", "/dashboard/settings/clients");
  const user = userEvent.setup();
  render(MobileSettingsHost, { props: { page: MobileClientsSettings } });
  await user.click(await screen.findByRole("button", { name: "Refresh" }));
  await waitFor(() => expect(api.checkAgentClientUpdates).toHaveBeenCalledTimes(1));
  await user.click(await screen.findByRole("button", { name: /^grok/ }));
  expect(screen.getByRole("switch", { name: "Enable grok" })).toBeChecked();
  await user.click(
    within(screen.getAllByRole("banner").at(-1)!).getByRole("button", { name: "Back" }),
  );
  await waitFor(() => expect(screen.queryByRole("switch")).toBeNull());
  expect(screen.getByRole("button", { name: /^grok/ })).toBeEnabled();
});

const quotaClient = {
  ...pi,
  id: "codex",
  name: "Codex",
  client_type: "codex",
  quota_supported: true,
  auth_supported: true,
};
const quotaAccount = clientAuth("authenticated", {
  subscription_account: true,
  account: { plan: "Plus" },
});
const weeklyQuota = {
  client_type: quotaClient.client_type,
  client_key: quotaClient.client_key,
  stale: false,
  state: "available",
  windows: [{ id: "weekly", label: "Weekly", remaining_percent: 62 }],
  balances: [
    {
      id: "credits",
      label: "Credits",
      kind: "prepaid",
      unit: "credits",
      remaining: 35533,
      enabled: true,
    },
  ],
  checked_at: "2026-12-06T12:00:00Z",
};

test("a new client can declare quota and default model editing without a known login method", async () => {
  api.listAgentClients.mockResolvedValue([
    {
      ...peer("custom"),
      auth_supported: true,
      quota_supported: true,
      default_model_editable: true,
    },
  ]);
  api.getAgentClientAuth.mockResolvedValue(
    clientAuth("authenticated", { subscription_account: true }),
  );
  const pending = Promise.withResolvers<typeof weeklyQuota>();
  api.getAgentClientQuota.mockReturnValue(pending.promise);
  render(AgentClientsPage);
  expect(await screen.findByRole("status", { name: "Getting plan usage…" })).toBeVisible();
  expect(screen.getByRole("button", { name: "Default model" })).toBeVisible();
  pending.resolve(weeklyQuota);
  await screen.findByRole("progressbar");
});

test("disabled capabilities hide controls even for a known client", async () => {
  api.listAgentClients.mockResolvedValue([
    { ...quotaClient, quota_supported: false, default_model_editable: false },
  ]);
  api.getAgentClientAuth.mockResolvedValue(quotaAccount);
  render(AgentClientsPage);
  await screen.findByText(/Signed in.*Plus/i);
  expect(api.getAgentClientQuota).not.toHaveBeenCalled();
  expect(screen.queryByRole("button", { name: "Default model" })).toBeNull();
});

test.each([
  ["timeout", "服务没有响应", "Codex timed out"],
  ["unavailable", "request timed out", "Codex returned an error"],
  ["rate_limited", "timeout", "Codex received too many requests"],
])(
  "quota errors use the %s code independently of the diagnostic",
  async (error_code, detail, expected) => {
    api.listAgentClients.mockResolvedValue([quotaClient]);
    api.getAgentClientAuth.mockResolvedValue(quotaAccount);
    api.getAgentClientQuota.mockResolvedValue({
      state: error_code === "rate_limited" ? "rate_limited" : "unavailable",
      error_code,
      detail,
    });
    render(AgentClientsPage);
    expect(await screen.findByRole("alert")).toHaveTextContent(expected);
  },
);

test("Grok device login loads subscription usage without a cached plan", async () => {
  api.listAgentClients.mockResolvedValue([
    { ...peer("grok"), quota_supported: true, auth_supported: true },
  ]);
  api.getAgentClientAuth.mockResolvedValue(
    clientAuth("authenticated", { subscription_account: true, method_id: "grok_device_auth" }),
  );
  const pending = Promise.withResolvers<typeof weeklyQuota>();
  api.getAgentClientQuota.mockReturnValue(pending.promise);
  render(AgentClientsPage);
  expect(await screen.findByRole("status", { name: "Getting plan usage…" })).toBeVisible();
  pending.resolve(weeklyQuota);
  expect(await screen.findByRole("progressbar")).toHaveAttribute("aria-valuenow", "62");
});

test("Grok environment API key skips subscription usage", async () => {
  api.listAgentClients.mockResolvedValue([
    { ...peer("grok"), quota_supported: true, auth_supported: true },
  ]);
  api.getAgentClientAuth.mockResolvedValue(
    clientAuth("authenticated", {
      subscription_account: false,
      method_id: "env_api_key",
      account: { label: "XAI_API_KEY" },
    }),
  );
  render(AgentClientsPage);
  await screen.findByText(/XAI_API_KEY/);
  expect(api.getAgentClientQuota).not.toHaveBeenCalled();
  expect(screen.queryByRole("region", { name: "Plan usage" })).toBeNull();
});

test("authenticated Kiro loads its credit allowance", async () => {
  api.listAgentClients.mockResolvedValue([kiroClient()]);
  api.getAgentClientAuth.mockResolvedValue(
    clientAuth("authenticated", { method_id: kiroIamLogin.id }),
  );
  api.getAgentClientQuota.mockResolvedValue({
    ...weeklyQuota,
    windows: [],
    balances: [{ ...weeklyQuota.balances[0], kind: "allowance", remaining: 8358.19 }],
  });
  render(AgentClientsPage);
  expect(await screen.findByText("8,358.19")).toBeVisible();
});

test("mobile queries quota only inside the detail and fetches again when reopened", async () => {
  api.listAgentClients.mockResolvedValue([quotaClient]);
  api.getAgentClientAuth.mockResolvedValue(quotaAccount);
  api.getAgentClientQuota.mockResolvedValue(weeklyQuota);
  const user = userEvent.setup();
  render(MobileSettingsHost, { props: { page: MobileClientsSettings } });
  const entry = await screen.findByRole("button", { name: /^Codex/ });
  expect(api.getAgentClientQuota).not.toHaveBeenCalled();
  await user.click(entry);
  expect(await screen.findByRole("progressbar")).toHaveAttribute("aria-valuenow", "62");
  expect(screen.getByText("35,533")).toBeVisible();
  await user.click(
    within(screen.getAllByRole("banner").at(-1)!).getByRole("button", { name: "Back" }),
  );
  await waitFor(() => expect(screen.queryByRole("progressbar")).toBeNull());
  expect(entry).not.toHaveTextContent(/62|35,533/);
  const auth = Promise.withResolvers<typeof quotaAccount>();
  const quota = Promise.withResolvers<typeof weeklyQuota>();
  api.getAgentClientAuth.mockReturnValueOnce(auth.promise);
  api.getAgentClientQuota.mockReturnValueOnce(quota.promise);
  await user.click(entry);
  expect(await screen.findByRole("progressbar")).toHaveAttribute("aria-valuenow", "62");
  expect(screen.queryByRole("status", { name: "Getting plan usage…" })).toBeNull();
  const refresh = screen.getByRole("button", { name: "Refresh plan usage" });
  expect(refresh).toBeDisabled();
  expect(refresh.querySelector("svg")).toHaveClass("animate-spin");
  expect(api.getAgentClientAuth).toHaveBeenCalledTimes(2);
  expect(api.getAgentClientQuota).toHaveBeenCalledTimes(2);
  expect(screen.getByText(/Signed in.*Plus/i)).toBeVisible();
  auth.resolve(clientAuth("authenticated", { account: { plan: "Pro" } }));
  quota.resolve({
    ...weeklyQuota,
    windows: [{ ...weeklyQuota.windows[0], remaining_percent: 28 }],
  });
  expect(await screen.findByText(/Signed in.*Pro/i)).toBeVisible();
  await waitFor(() =>
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "28"),
  );
  expect(refresh).toBeEnabled();
  expect(refresh.querySelector("svg")).not.toHaveClass("animate-spin");
});

test("reload shows persisted usage while revalidating and persists the new snapshot", async () => {
  api.listAgentClients.mockResolvedValue([quotaClient]);
  api.getAgentClientAuth.mockResolvedValueOnce(quotaAccount);
  api.getAgentClientQuota.mockResolvedValueOnce(weeklyQuota);
  const first = render(AgentClientsPage);
  await screen.findByRole("progressbar");
  first.unmount();

  const key = scopedKey(
    "pontia.clientQuota",
    await testDevice.access.uploadStorageScope(),
    quotaClient.client_type,
    quotaClient.client_key,
  );
  expect(readStored(key)).toBe(JSON.stringify(weeklyQuota));
  api.getAgentClientAuth.mockReturnValueOnce(new Promise(() => {}));
  const pending = Promise.withResolvers<typeof weeklyQuota>();
  api.getAgentClientQuota.mockReturnValueOnce(pending.promise);
  render(AgentClientsPage);
  expect(await screen.findByRole("progressbar")).toHaveAttribute("aria-valuenow", "62");
  expect(api.getAgentClientQuota).toHaveBeenCalledTimes(2);
  const latest = {
    ...weeklyQuota,
    windows: [{ ...weeklyQuota.windows[0], remaining_percent: 41 }],
  };
  pending.resolve(latest);
  await waitFor(() =>
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "41"),
  );
  expect(readStored(key)).toBe(JSON.stringify(latest));
});

test("failed background checks preserve the account and quota until retried", async () => {
  api.listAgentClients.mockResolvedValue([quotaClient]);
  api.getAgentClientAuth.mockResolvedValueOnce(quotaAccount);
  api.getAgentClientQuota.mockResolvedValueOnce(weeklyQuota);
  const first = render(AgentClientsPage);
  await screen.findByRole("progressbar");
  first.unmount();
  api.getAgentClientAuth.mockRejectedValueOnce(new Error("offline"));
  api.getAgentClientQuota.mockResolvedValueOnce({ state: "rate_limited" });
  const user = userEvent.setup();
  render(AgentClientsPage);
  await screen.findByRole("button", { name: "Retry" });
  expect(screen.getByText(/Signed in.*Plus/i)).toBeVisible();
  expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "62");
  api.getAgentClientAuth.mockResolvedValueOnce(
    clientAuth("authenticated", { account: { plan: "Pro" } }),
  );
  await user.click(screen.getByRole("button", { name: "Retry" }));
  expect(await screen.findByText(/Signed in.*Pro/i)).toBeVisible();
  const quota = Promise.withResolvers<typeof weeklyQuota>();
  api.getAgentClientQuota.mockReturnValueOnce(quota.promise);
  const refresh = screen.getByRole("button", { name: "Refresh plan usage" });
  await user.click(refresh);
  expect(refresh).toBeDisabled();
  expect(refresh.querySelector("svg")).toHaveClass("animate-spin");
  quota.resolve({
    ...weeklyQuota,
    windows: [{ ...weeklyQuota.windows[0], remaining_percent: 28 }],
  });
  await waitFor(() =>
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "28"),
  );
  expect(refresh).toBeEnabled();
  expect(refresh.querySelector("svg")).not.toHaveClass("animate-spin");
});

test("switching clients cancels the pending quota and ignores its late response", async () => {
  api.listAgentClients.mockResolvedValue([quotaClient, pi]);
  api.getAgentClientAuth.mockResolvedValue(quotaAccount);
  const pending = Promise.withResolvers<typeof weeklyQuota>();
  api.getAgentClientQuota.mockReturnValue(pending.promise);
  const user = userEvent.setup();
  render(AgentClientsPage);
  await user.click(await screen.findByRole("button", { name: /^Codex/ }));
  await screen.findByRole("status", { name: "Getting plan usage…" });
  const [client, { signal }] = api.getAgentClientQuota.mock.calls[0];
  expect(client.id).toBe("codex");
  await user.click(within(nav()).getByRole("button", { name: /^pi/ }));
  expect(signal.aborted).toBe(true);
  pending.resolve(weeklyQuota);
  await pending.promise;
  expect(screen.queryByRole("region", { name: "Plan usage" })).toBeNull();
  expect(api.getAgentClientQuota).toHaveBeenCalledTimes(1);
});

test.each(["rate_limited", "unavailable", "network"])(
  "a %s quota failure can be retried from the detail",
  async (state) => {
    api.listAgentClients.mockResolvedValue([quotaClient]);
    api.getAgentClientAuth.mockResolvedValue(quotaAccount);
    if (state === "network") api.getAgentClientQuota.mockRejectedValueOnce(new Error("offline"));
    else api.getAgentClientQuota.mockResolvedValueOnce({ state });
    api.getAgentClientQuota.mockResolvedValueOnce(weeklyQuota);
    const user = userEvent.setup();
    render(AgentClientsPage);
    await user.click(
      within(await screen.findByRole("alert")).getByRole("button", { name: "Retry" }),
    );
    expect(await screen.findByRole("progressbar")).toHaveAttribute("aria-valuenow", "62");
  },
);

test.each(["unsupported", "not_applicable", "unauthenticated"])(
  "an account with unknown eligibility stays hidden for %s quota",
  async (state) => {
    api.listAgentClients.mockResolvedValue([quotaClient]);
    api.getAgentClientAuth.mockResolvedValue(clientAuth("authenticated"));
    const pending = Promise.withResolvers<{ state: string }>();
    api.getAgentClientQuota.mockReturnValue(pending.promise);
    render(AgentClientsPage);
    await waitFor(() => expect(api.getAgentClientQuota).toHaveBeenCalledTimes(1));
    expect(screen.queryByRole("region", { name: "Plan usage" })).toBeNull();
    pending.resolve({ state });
    await pending.promise;
    expect(screen.queryByRole("region", { name: "Plan usage" })).toBeNull();
  },
);

test("account checks are isolated by connection and discard responses after leaving the detail", async () => {
  api.listAgentClients.mockResolvedValue([quotaClient]);
  api.getAgentClientAuth.mockResolvedValueOnce(quotaAccount);
  api.getAgentClientQuota.mockResolvedValue(weeklyQuota);
  const scope = vi.spyOn(testDevice.access, "uploadStorageScope").mockResolvedValue("first");
  try {
    const first = render(AgentClientsPage);
    await screen.findByRole("progressbar");
    first.unmount();

    scope.mockResolvedValue("second");
    const late = Promise.withResolvers<typeof quotaAccount>();
    api.getAgentClientAuth.mockReturnValueOnce(late.promise);
    const second = render(AgentClientsPage);
    await waitFor(() => expect(api.getAgentClientAuth).toHaveBeenCalledTimes(2));
    expect(screen.queryByRole("progressbar")).toBeNull();
    expect(screen.getByText("Checking sign-in status…")).toBeVisible();
    const { signal } = api.getAgentClientAuth.mock.calls[1][1];
    second.unmount();
    expect(signal.aborted).toBe(true);
    late.resolve(quotaAccount);
    await late.promise;

    api.getAgentClientAuth.mockReturnValueOnce(new Promise(() => {}));
    render(AgentClientsPage);
    await waitFor(() => expect(api.getAgentClientAuth).toHaveBeenCalledTimes(3));
    expect(api.getAgentClientQuota).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("progressbar")).toBeNull();
  } finally {
    scope.mockRestore();
  }
});

test("refresh marks the Codex list item and upgrade uses its detected source", async () => {
  const client = {
    ...peer("default"),
    client_type: "codex",
    name: "Codex",
    version: "1.0.0",
    detection: { status: "detected", detail: "/usr/bin/codex" },
    install: {
      provenance: "npm_global",
      methods: [{ recommended: true, label: "npm", source_summary: "@openai/codex" }],
    },
    upgrade: { supported: true, active_session_count: 2 },
    update_check: { ...pi.update_check, status: "up_to_date", latest_version: "1.0.0" },
  };
  const updated = {
    ...client,
    update_check: { status: "update_available", update_available: true, latest_version: "1.1.0" },
  };
  api.listAgentClients.mockResolvedValueOnce([client]).mockResolvedValue([updated]);
  api.checkAgentClientUpdates.mockResolvedValue([updated]);
  api.upgradeAgentClient.mockResolvedValue({
    ...installOperation("failed"),
    client_type: "codex",
    client_key: "default",
    action: "upgrade",
    phase: "upgrading",
    from_version: "1.0.0",
    to_version: "1.1.0",
  });
  const user = userEvent.setup();
  render(AgentClientsPage);
  expect(await screen.findByText(/Up to date/)).toBeVisible();
  expect(screen.queryByRole("button", { name: "Upgrade", exact: true })).toBeNull();
  expect(api.checkAgentClientUpdates).not.toHaveBeenCalled();
  expect(within(nav()).queryByText("Update available")).toBeNull();
  await user.click(screen.getByRole("button", { name: "Refresh" }));
  expect(await within(nav()).findByText("Update available")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Upgrade", exact: true }));
  const dialog = screen.getByRole("dialog");
  for (const detail of ["1.0.0 → 1.1.0", "npm", "@openai/codex", /2/])
    expect(within(dialog).getByText(detail)).toBeVisible();
  const checkUpgrade = trackClientDependencies();
  await user.click(within(dialog).getByRole("button", { name: "Upgrade" }));
  expect(api.upgradeAgentClient).toHaveBeenCalledWith(updated);
  await checkUpgrade();
  await waitFor(() => expect(document.body.style.pointerEvents).not.toBe("none"));
  await user.click(screen.getByRole("button", { name: "View output" }));
  expect(within(screen.getByRole("dialog")).getByText("first")).toBeVisible();
});

test("an externally managed client explains how to upgrade", async () => {
  api.listAgentClients.mockResolvedValue([
    {
      ...kiroClient(),
      auth_supported: false,
      install: { provenance: "external_unmanaged", methods: [] },
      upgrade: { supported: false, unavailable_reason: "Use the original installer" },
      update_check: { ...pi.update_check, status: "update_available", update_available: true },
    },
  ]);
  render(AgentClientsPage);
  expect(await screen.findByText("Use the original installer")).toBeVisible();
  expect(screen.queryByRole("button", { name: "Upgrade" })).toBeNull();
});

test("an upgrade stream closes the cancel prompt when the new binary is active", async () => {
  const user = userEvent.setup();
  const client = { ...kiroClient(), auth_supported: false };
  const running = {
    ...installOperation(),
    action: "upgrade",
    phase: "upgrading",
    from_version: "1.0.0",
    to_version: null,
  };
  let stream!: ReadableStreamDefaultController<Uint8Array>;
  api.listAgentClients.mockResolvedValue([client]);
  api.getLatestAgentClientOperation.mockResolvedValue(running);
  api.streamAgentClientOperation.mockResolvedValue(
    new Response(
      new ReadableStream({
        start(controller) {
          stream = controller;
        },
      }),
    ),
  );
  render(AgentClientsPage);
  await user.click(await screen.findByRole("button", { name: "Cancel", exact: true }));
  expect(screen.getByRole("alertdialog")).toBeVisible();
  const operation = { ...running, phase: "setting_up", to_version: "2.0.0" };
  stream.enqueue(
    new TextEncoder().encode(
      `event: state\ndata: ${JSON.stringify({ operation, log_size: 6 })}\n\n`,
    ),
  );
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(screen.queryByRole("button", { name: "Cancel", exact: true })).toBeNull();
  stream.enqueue(
    new TextEncoder().encode(
      `event: done\ndata: ${JSON.stringify({ operation: { ...operation, status: "succeeded", phase: "done" }, log_size: 6 })}\n\n`,
    ),
  );
  stream.close();
  await waitFor(() => expect(api.listAgentClients).toHaveBeenCalledTimes(2));
});

test("changes the native default and hides the control for custom peers", async () => {
  const user = userEvent.setup();
  const catalog = {
    version: null,
    fetched_at: Date.now(),
    default_model: "one/a",
    native_efforts: {},
    models: [
      { id: "one/a", name: "First" },
      { id: "two/b", name: "Second", reasoning_efforts: [{ id: "high", name: "High" }] },
    ],
  };
  api.listAgentClients.mockResolvedValue([pi, peer("custom")]);
  api.listAgentClientModels.mockResolvedValue(catalog);
  const pending = Promise.withResolvers<typeof catalog>();
  api.setAgentClientDefaultModel.mockReturnValueOnce(pending.promise);
  render(Toaster);
  render(AgentClientsPage);
  await user.click(await screen.findByRole("button", { name: /^pi/ }));
  const picker = await screen.findByRole("button", { name: "Default model" });
  await waitFor(() => expect(picker).toHaveTextContent("First"));
  await fireEvent.click(picker);
  const search = await screen.findByLabelText("Search models");
  await fireEvent.input(search, { target: { value: "two/" } });
  expect(screen.queryByRole("option", { name: "First" })).toBeNull();
  expect(screen.getByRole("option", { name: "Second" })).toBeVisible();
  await fireEvent.keyDown(search, { key: "Enter" });
  expect(picker).toBeDisabled();
  expect(api.setAgentClientDefaultModel).toHaveBeenCalledWith(
    expect.objectContaining({ client_type: "pi" }),
    "two/b",
    undefined,
  );
  const checkModel = trackClientDependencies();
  pending.resolve({ ...catalog, default_model: "two/b" });
  await checkModel();
  await waitFor(() => expect(picker).toHaveTextContent("Second"));
  api.setAgentClientDefaultModel.mockRejectedValueOnce(new Error("Settings are read-only"));
  await fireEvent.click(picker);
  await fireEvent.click(await screen.findByLabelText("First"));
  expect(await screen.findByText("Settings are read-only")).toBeVisible();
  expect(picker).toHaveTextContent("Second");
  expect(picker).toBeEnabled();
  await user.click(within(nav()).getByRole("button", { name: /custom/ }));
  expect(screen.queryByText("Default model")).toBeNull();
});

test("saves and clears only persistent effort options independently of the probed default", async () => {
  const user = userEvent.setup();
  const catalog = (configured: string | null) => ({
    version: null,
    fetched_at: Date.now(),
    default_model: "one",
    models: [
      {
        id: "one",
        name: "First",
        default_reasoning_effort: "high",
        reasoning_efforts: ["low", "high", "max"].map((id) => ({ id, name: id })),
      },
    ],
    native_efforts: { one: { configured, choices: ["low", "high"] } },
  });
  api.listAgentClients.mockResolvedValue([pi]);
  api.listAgentClientModels.mockResolvedValue(catalog(null));
  api.setAgentClientDefaultModel
    .mockResolvedValueOnce(catalog("high"))
    .mockResolvedValueOnce(catalog(null));
  render(AgentClientsPage);
  await user.click(await screen.findByRole("button", { name: /^pi/ }));
  const picker = await screen.findByRole("button", { name: "Default model" });
  await waitFor(() => expect(picker).toHaveTextContent("First"));
  await fireEvent.click(picker);
  const choices = await screen.findByRole("listbox", { name: "Reasoning effort" });
  expect(within(choices).queryByRole("option", { name: "max" })).toBeNull();
  expect(within(choices).getByRole("option", { selected: true })).toHaveTextContent(
    "Use the client default",
  );
  await fireEvent.click(within(choices).getByRole("option", { name: "high" }));
  await waitFor(() => expect(picker).toHaveTextContent("high"));
  expect(api.setAgentClientDefaultModel).toHaveBeenCalledWith(expect.anything(), "one", "high");
  await fireEvent.click(picker);
  await fireEvent.click(await screen.findByRole("option", { name: "Default" }));
  await waitFor(() => expect(picker).not.toHaveTextContent("high"));
  expect(api.setAgentClientDefaultModel).toHaveBeenLastCalledWith(expect.anything(), "one", null);
});
