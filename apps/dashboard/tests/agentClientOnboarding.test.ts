import { render, screen, waitFor } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, test, vi } from "vitest";
import type {
  AgentClientAuthProbe,
  AgentClientAuthStatus,
  AgentClientView,
} from "../src/api/types";
import AgentClientOnboardingDialog from "../src/features/onboarding/AgentClientOnboardingDialog.svelte";
import {
  agentClientOnboardingMarker,
  runAgentClientOnboardingProbe,
  shouldShowAgentClientOnboarding,
} from "../src/features/onboarding/agentClientOnboarding";

function client(id: string, overrides: Partial<AgentClientView> = {}): AgentClientView {
  return {
    id,
    client_type: "codex",
    client_key: "default",
    name: "Codex",
    short_id: "codex",
    enabled: true,
    detection: { status: "detected", detail: null },
    setup: { status: "not_required" },
    setup_command: null,
    install: {
      supported: true,
      provenance: "pontia_managed",
      available_actions: [],
      methods: [
        {
          id: "npm",
          label: "npm",
          recommended: true,
          supported_on_platform: true,
          source_summary: "npm registry",
          target_summary: "~/.local/bin",
          prerequisites: [],
          ready: true,
        },
      ],
      auth: {
        login_command: "codex login",
        headless_login_command: null,
        env_vars: [],
        docs_url: null,
      },
    },
    auth_supported: true,
    quota_supported: false,
    default_model_editable: true,
    version: "1.0.0",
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
    ...overrides,
  };
}

function auth(
  state: AgentClientAuthStatus["state"],
  methods: AgentClientAuthStatus["methods"] = [],
): AgentClientAuthStatus {
  return {
    state,
    checked_at: "2026-11-27T00:00:00.000Z",
    methods,
    supports_logout: false,
  };
}

function probe(
  entries: AgentClientAuthProbe["agent_clients"],
  firstProbe = true,
): AgentClientAuthProbe {
  return { first_probe: firstProbe, agent_clients: entries };
}

describe("the device-scoped one-time probe", () => {
  beforeEach(() => localStorage.clear());

  test("writes the device marker before requesting and never requests that device again", async () => {
    const request = vi.fn(async () => {
      expect(localStorage.getItem(agentClientOnboardingMarker("device-a"))).not.toBeNull();
      return "result";
    });

    await expect(
      runAgentClientOnboardingProbe({
        deviceId: "device-a",
        storage: localStorage,
        probe: request,
        now: () => "2026-11-27T00:00:00.000Z",
      }),
    ).resolves.toEqual({ checked: true, result: "result" });
    await runAgentClientOnboardingProbe({
      deviceId: "device-a",
      storage: localStorage,
      probe: request,
    });

    expect(request).toHaveBeenCalledTimes(1);
    expect(localStorage.getItem(agentClientOnboardingMarker("device-a"))).toBe(
      "2026-11-27T00:00:00.000Z",
    );
  });

  test("marks and probes another device independently", async () => {
    const request = vi.fn().mockResolvedValue(undefined);
    localStorage.setItem(agentClientOnboardingMarker("device-a"), "already-checked");

    await runAgentClientOnboardingProbe({
      deviceId: "device-b",
      storage: localStorage,
      probe: request,
    });

    expect(request).toHaveBeenCalledOnce();
    expect(localStorage.getItem(agentClientOnboardingMarker("device-b"))).not.toBeNull();
  });

  test("keeps the marker when the request fails", async () => {
    await expect(
      runAgentClientOnboardingProbe({
        deviceId: "device-a",
        storage: localStorage,
        probe: () => Promise.reject(new Error("offline")),
      }),
    ).rejects.toThrow("offline");
    expect(localStorage.getItem(agentClientOnboardingMarker("device-a"))).not.toBeNull();
  });
});

describe("onboarding trigger conditions", () => {
  test("shows when no client is installed", () => {
    const missing = client("missing", {
      detection: { status: "not_detected", detail: null },
      enabled: false,
    });
    expect(shouldShowAgentClientOnboarding([missing], probe([]))).toBe(true);
  });

  test("shows when no installed client is enabled", () => {
    const disabled = client("disabled", { enabled: false });
    expect(
      shouldShowAgentClientOnboarding(
        [disabled],
        probe([{ client_type: "codex", client_key: "default", auth: auth("authenticated") }]),
      ),
    ).toBe(true);
  });

  test("shows when no installed client is signed in", () => {
    const installed = client("installed");
    expect(
      shouldShowAgentClientOnboarding(
        [installed],
        probe([{ client_type: "codex", client_key: "default", auth: auth("unauthenticated") }]),
      ),
    ).toBe(true);
  });

  test("treats unknown as not signed in", () => {
    const installed = client("installed");
    expect(
      shouldShowAgentClientOnboarding(
        [installed],
        probe([{ client_type: "codex", client_key: "default", auth: auth("unknown") }]),
      ),
    ).toBe(true);
  });

  test("never shows when the backend says this is not the first probe", () => {
    const disabled = client("disabled", { enabled: false });
    expect(shouldShowAgentClientOnboarding([disabled], probe([], false))).toBe(false);
  });

  test("does not show when installed, enabled, and signed-in clients all exist", () => {
    const installed = client("installed");
    expect(
      shouldShowAgentClientOnboarding(
        [installed],
        probe([{ client_type: "codex", client_key: "default", auth: auth("authenticated") }]),
      ),
    ).toBe(false);
  });
});

describe("the onboarding dialog", () => {
  function callbacks() {
    return {
      getAuth: vi.fn().mockResolvedValue(auth("unauthenticated")),
      startLogin: vi.fn(),
      getLogin: vi.fn(),
      streamLogin: vi.fn(),
      cancelLogin: vi.fn(),
      submitLoginInput: vi.fn(),
      operation: null,
      reconnecting: false,
      cancelOperation: vi.fn(),
      enable: vi.fn(async (value: AgentClientView) => ({ ...value, enabled: true })),
      onSignedIn: vi.fn(),
      onSkip: vi.fn(),
      onManage: vi.fn(),
      onComplete: vi.fn(),
    };
  }

  test("the skip exit closes the guide and reports the skip", async () => {
    const user = userEvent.setup();
    const installed = client("installed", { enabled: false });
    const actions = callbacks();
    render(AgentClientOnboardingDialog, {
      open: true,
      deviceName: "My Device",
      clients: [installed],
      initialAuth: [{ client: installed, auth: auth("unauthenticated") }],
      install: vi.fn(),
      ...actions,
    });

    await user.click(screen.getByRole("button", { name: "I'm configured, skip" }));

    expect(actions.onSkip).toHaveBeenCalledOnce();
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  test("shows live setup output and cancels the active operation", async () => {
    const user = userEvent.setup();
    const installed = client("installed", { enabled: false, setup: { status: "required" } });
    const actions = callbacks();
    render(AgentClientOnboardingDialog, {
      open: true,
      deviceName: "My Device",
      clients: [installed],
      initialAuth: [{ client: installed, auth: auth("authenticated") }],
      install: vi.fn(),
      ...actions,
      operation: {
        id: "setup-1",
        action: "setup",
        status: "running",
        phase: "setting_up",
        client_type: installed.client_type,
        client_key: installed.client_key,
        method_id: null,
        from_version: null,
        to_version: null,
        restart_required: false,
        restart_pending: false,
        cancel_requested: false,
        error: null,
        output: "Preparing\nSetting up",
        output_offset: 0,
        log_size: 20,
        next_offset: 20,
      },
    });
    await user.click(screen.getByRole("button", { name: "Set up and enable" }));
    expect(screen.getByText("Setting up")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(actions.cancelOperation).toHaveBeenCalledWith("setup-1");
  });

  test("completes install, terminal sign-in, and enable in order", async () => {
    const user = userEvent.setup();
    const missing = client("missing", {
      enabled: false,
      detection: { status: "not_detected", detail: null },
      version: null,
    });
    const installed = {
      ...missing,
      detection: { status: "detected", detail: null } as const,
      version: "1.2.3",
    };
    const actions = callbacks();
    const install = vi.fn().mockResolvedValue(installed);
    render(AgentClientOnboardingDialog, {
      open: true,
      deviceName: "My Device",
      clients: [missing],
      initialAuth: [],
      install,
      ...actions,
    });

    await user.click(screen.getByRole("button", { name: "Install" }));
    expect(screen.getByRole("heading", { name: "Set up Codex" })).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Install" }));
    await waitFor(() => expect(actions.getAuth).toHaveBeenCalledWith(installed));
    expect(await screen.findByText("codex login")).toBeVisible();
    await user.click(await screen.findByRole("button", { name: "I signed in from the terminal" }));
    await user.click(await screen.findByRole("button", { name: "Enable" }));

    expect(install).toHaveBeenCalledOnce();
    expect(actions.enable).toHaveBeenCalledWith(installed);
    await user.click(await screen.findByRole("button", { name: "Start a chat" }));
    expect(actions.onComplete).toHaveBeenCalledOnce();
  });

  test("completes a managed sign-in from its status stream", async () => {
    const user = userEvent.setup();
    const installed = client("managed", { enabled: false });
    const method = {
      id: "device_code",
      label: "Account",
      kind: "device_code" as const,
      recommended: true,
      remote_compatible: true,
      start_fields: [
        {
          name: "region",
          label: "Region",
          kind: { type: "text" as const },
          required: true,
          default_value: "us-east-1",
        },
      ],
    };
    const starting = {
      session_id: "login-1",
      client_type: "codex",
      client_key: "default",
      method_id: method.id,
      state: "starting" as const,
      step: { type: "pending" as const },
      sequence: 1,
      created_at: "2026-11-27T00:00:00Z",
      updated_at: "2026-11-27T00:00:00Z",
      expires_at: "2026-11-27T00:10:00Z",
    };
    const succeeded = {
      ...starting,
      state: "succeeded" as const,
      sequence: 2,
      step: { type: "succeeded" as const, status: auth("authenticated", [method]) },
    };
    const deviceCode = {
      ...starting,
      state: "awaiting_user" as const,
      step: {
        type: "device_code" as const,
        user_code: "ABCD-EFGH",
        verification_url: "https://example.test/device",
      },
    };
    const actions = callbacks();
    actions.startLogin.mockResolvedValue(deviceCode);
    const stream = Promise.withResolvers<Response>();
    actions.streamLogin.mockReturnValue(stream.promise);
    render(AgentClientOnboardingDialog, {
      open: true,
      deviceName: "My Device",
      clients: [installed],
      initialAuth: [{ client: installed, auth: auth("unauthenticated", [method]) }],
      install: vi.fn(),
      ...actions,
    });

    await user.click(screen.getByRole("button", { name: "Sign in" }));
    await user.click(screen.getByRole("button", { name: "Sign in" }));

    await waitFor(() =>
      expect(actions.startLogin).toHaveBeenCalledWith(installed, method.id, {
        region: "us-east-1",
      }),
    );
    await user.click(await screen.findByRole("link", { name: "Open sign-in page" }));
    await user.click(screen.getByRole("button", { name: "Back" }));
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    expect(screen.getByText("ABCD-EFGH")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Copy" }));
    expect(await navigator.clipboard.readText()).toBe("ABCD-EFGH");
    expect(screen.getByRole("link", { name: "Open sign-in page" })).toHaveAttribute(
      "href",
      deviceCode.step.verification_url,
    );
    stream.resolve(new Response(`event: terminal\ndata: ${JSON.stringify(succeeded)}\n\n`));
    expect(await screen.findByRole("button", { name: "Enable" })).toBeEnabled();
  });

  test("submits an Antigravity callback to the original login session", async () => {
    const user = userEvent.setup();
    const installed = client("agy", {
      client_type: "acp",
      client_key: "antigravity",
      name: "Antigravity",
      enabled: false,
    });
    const method = {
      id: "antigravity_google",
      label: "Google",
      kind: "o_auth_code_paste" as const,
      recommended: true,
      remote_compatible: true,
      start_fields: [],
    };
    const actions = callbacks();
    const session = {
      session_id: "agy-login",
      sequence: 1,
      method_id: method.id,
      client_type: "acp",
      client_key: "antigravity",
      state: "awaiting_user",
      step: {
        type: "browser_redirect",
        relay_mode: "paste_auth_code",
        auth_url: "https://accounts.google.com/test",
      },
    };
    actions.startLogin.mockResolvedValue(session);
    actions.streamLogin.mockResolvedValue(new Response(new ReadableStream({})));
    actions.submitLoginInput.mockResolvedValue({
      ...session,
      state: "succeeded",
      sequence: 2,
      step: { type: "succeeded", status: auth("authenticated", [method]) },
    });
    render(AgentClientOnboardingDialog, {
      open: true,
      deviceName: "My Device",
      clients: [installed],
      initialAuth: [{ client: installed, auth: auth("unauthenticated", [method]) }],
      install: vi.fn(),
      ...actions,
    });
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    const callback = "https://antigravity.google/oauth-callback?code=test";
    await user.type(await screen.findByLabelText("Authorization code or callback URL"), callback);
    await user.click(screen.getByRole("button", { name: "Continue" }));
    expect(actions.submitLoginInput).toHaveBeenCalledWith(installed, "agy-login", {
      type: "auth_code",
      code: callback,
    });
    expect(await screen.findByRole("button", { name: "Enable" })).toBeEnabled();
    expect(actions.onSignedIn).toHaveBeenCalledExactlyOnceWith(installed);
    expect(actions.streamLogin.mock.calls[0][2].aborted).toBe(true);
  });

  test("Kiro IAM login restores and updates its remembered Start URL", async () => {
    const user = userEvent.setup();
    const installed = client("kiro", {
      client_type: "acp",
      client_key: "kiro",
      name: "Kiro",
      enabled: false,
    });
    const methods: AgentClientAuthStatus["methods"] = [
      {
        id: "kiro_device_free",
        label: "Kiro Free (AWS Builder ID)",
        kind: "device_code",
        recommended: true,
        remote_compatible: true,
        start_fields: [],
      },
      {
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
      },
    ];
    const actions = callbacks();
    actions.startLogin.mockRejectedValue(new Error("login stopped"));
    localStorage.setItem("pontia.kiroIamStartUrl", "https://d-old.awsapps.com/start");
    render(AgentClientOnboardingDialog, {
      open: true,
      deviceName: "My Device",
      clients: [installed],
      initialAuth: [{ client: installed, auth: auth("unauthenticated", methods) }],
      install: vi.fn(),
      ...actions,
    });

    await user.click(screen.getByRole("button", { name: "Sign in" }));
    await user.click(screen.getByRole("radio", { name: "Kiro Pro (IAM Identity Center)" }));
    const startUrl = screen.getByRole("textbox", { name: "Identity provider URL" });
    expect(startUrl).toHaveValue("https://d-old.awsapps.com/start");
    expect(screen.getByRole("textbox", { name: "Region" })).toHaveValue("us-east-1");

    await user.clear(startUrl);
    await user.type(startUrl, "https://d-new.awsapps.com/start");
    await user.click(screen.getByRole("button", { name: "Sign in" }));

    await waitFor(() =>
      expect(localStorage.getItem("pontia.kiroIamStartUrl")).toBe(
        "https://d-new.awsapps.com/start",
      ),
    );
  });

  test("a managed login finishing after navigation stays with its original client", async () => {
    const user = userEvent.setup();
    const first = client("first", { enabled: false, name: "First" });
    const second = client("second", {
      client_type: "pi",
      name: "Second",
      enabled: false,
    });
    const method = {
      id: "device_code",
      label: "Account",
      kind: "device_code" as const,
      recommended: true,
      remote_compatible: true,
      start_fields: [],
    };
    const starting = {
      session_id: "login-1",
      client_type: first.client_type,
      client_key: first.client_key,
      method_id: method.id,
      state: "starting" as const,
      step: { type: "pending" as const },
      sequence: 1,
      created_at: "2026-11-27T00:00:00Z",
      updated_at: "2026-11-27T00:00:00Z",
      expires_at: "2026-11-27T00:10:00Z",
    };
    let finishStream!: (response: Response) => void;
    const actions = callbacks();
    actions.startLogin.mockResolvedValue(starting);
    actions.getLogin.mockResolvedValue({
      ...starting,
      state: "cancelled",
      sequence: 2,
      step: { type: "cancelled" },
    });
    actions.streamLogin.mockImplementation(
      () => new Promise<Response>((resolve) => (finishStream = resolve)),
    );
    render(AgentClientOnboardingDialog, {
      open: true,
      deviceName: "My Device",
      clients: [first, second],
      initialAuth: [
        { client: first, auth: auth("unauthenticated", [method]) },
        { client: second, auth: auth("unauthenticated") },
      ],
      install: vi.fn(),
      ...actions,
    });

    await user.click(screen.getAllByRole("button", { name: "Sign in" })[0]);
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    await user.click(screen.getByRole("button", { name: "Back" }));
    await user.click(screen.getAllByRole("button", { name: "Sign in" })[1]);
    finishStream(
      new Response(
        new ReadableStream({
          start(controller) {
            controller.close();
          },
        }),
      ),
    );

    expect(screen.getByRole("heading", { name: "Set up Second" })).toBeVisible();
    await waitFor(() => expect(actions.getLogin).toHaveBeenCalledWith(first, "login-1"));
  });
});
