import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import PasteCallbackDialog from "../../src/pages/mcp/PasteCallbackDialog.svelte";
import { afterEach, expect, test, vi } from "vitest";
import { callbackUrl, startLogin, captureCallback, takeCallback } from "../../src/pages/mcp/oauth";

vi.mock("$app/paths", () => ({ base: "/dashboard" }));

const pending = {
  deviceHandle: "local",
  deviceId: "local",
  serverId: "tools",
  newTab: true,
  state: "pending",
};

afterEach(() => {
  vi.restoreAllMocks();
  history.replaceState({}, "", "/");
});

function setup() {
  const tab = { location: { replace: vi.fn() }, close: vi.fn(), opener: window };
  const open = vi.spyOn(window, "open").mockReturnValue(tab as unknown as Window);
  const startMcpOAuth = vi.fn().mockResolvedValue({
    authorization_url: "https://example.org/login?state=pending&client_id=app",
  });
  const runtime = { api: { startMcpOAuth } } as unknown as Parameters<typeof startLogin>[1];
  const host = { devices: [{ runtime, handle: "local", id: "local" }] } as unknown as Parameters<
    typeof startLogin
  >[0];
  return { tab, open, host, runtime, startMcpOAuth };
}

test("preopens before saving and routes the callback once without browser storage", async () => {
  const { tab, open, host, runtime, startMcpOAuth } = setup();
  const save = vi.fn(async () => "tools");
  const login = startLogin(host, runtime, save);
  expect(open).toHaveBeenCalledBefore(save);
  expect(tab.opener).toBeNull();
  expect(startMcpOAuth).not.toHaveBeenCalled();
  await login;
  expect(callbackUrl()).toBe(location.origin + "/dashboard/settings/mcp/oauth/callback");
  expect(startMcpOAuth).toHaveBeenCalledWith("tools", { redirect_uri: callbackUrl() });
  const url = new URL(tab.location.replace.mock.calls[0][0]);
  expect(url.searchParams.get("client_id")).toBe("app");
  expect(url.searchParams.get("state")).toMatch(/^[A-Za-z0-9_-]+$/);
  history.replaceState({ index: 1 }, "", callbackUrl() + "?" + url.searchParams + "&code=secret");
  captureCallback();
  expect(location.href).toBe(callbackUrl());
  expect(history.state).toEqual({ index: 1 });
  expect(takeCallback()).toEqual({
    ...pending,
    returnTo: "/dashboard/apps",
    code: "secret",
    denied: false,
  });
  captureCallback();
  expect(takeCallback()).toBeUndefined();
});

test.each(["save", "start"])("closes the blank tab on %s failure", async (step) => {
  const { host, runtime, tab, startMcpOAuth } = setup();
  const fail = () => Promise.reject(new Error("failed"));
  startMcpOAuth.mockImplementation(fail);
  await expect(startLogin(host, runtime, step === "save" ? fail : "tools")).rejects.toThrow(
    "failed",
  );
  expect(tab.close).toHaveBeenCalledOnce();
  expect(tab.location.replace).not.toHaveBeenCalled();
});

test("rejects malformed state and unsafe routing", () => {
  for (const state of [
    "unknown",
    JSON.stringify({ ...pending, deviceHandle: "/evil.com" }),
    JSON.stringify({ ...pending, serverId: ".." }),
  ]) {
    history.replaceState({}, "", callbackUrl() + "?code=secret&state=" + encodeURIComponent(state));
    captureCallback();
    expect(takeCallback()).toBeUndefined();
    expect(location.search).toBe("");
  }
});

test("accepts an outstanding legacy JSON callback with a denial", () => {
  const query = new URLSearchParams({ state: JSON.stringify(pending), error: "access_denied" });
  history.replaceState({}, "", callbackUrl() + "?" + query);
  captureCallback();
  expect(takeCallback()).toMatchObject({ ...pending, denied: true, code: null });
  expect(location.search).toBe("");
});

test.each([true, false])(
  "loopback keeps the original state and Dashboard (popup allowed: %s)",
  async (allowed) => {
    const { host, runtime, tab, open, startMcpOAuth } = setup();
    if (!allowed) open.mockReturnValue(null);
    const login = await startLogin(host, runtime, "tools", undefined, true);
    expect(startMcpOAuth).toHaveBeenCalledWith("tools", { callback_mode: "loopback" });
    expect(login).toEqual({
      serverId: "tools",
      state: "pending",
      authorization_url: "https://example.org/login?state=pending&client_id=app",
    });
    if (allowed) expect(tab.location.replace).toHaveBeenCalledWith(login?.authorization_url);
  },
);

test("paste dialog retries invalid input and submits the complete URL bound to this login", async () => {
  const submit = vi.fn().mockRejectedValueOnce(new Error("invalid")).mockResolvedValueOnce({});
  const dismiss = vi.fn();
  render(PasteCallbackDialog, {
    login: { serverId: "tools", state: "pending", authorization_url: "https://example.org/login" },
    submit,
    dismiss,
  });
  const input = await screen.findByRole("textbox", { name: "Paste link" });
  const confirm = screen.getByRole("button", { name: "Confirm" });
  await fireEvent.input(input, { target: { value: "bad" } });
  await fireEvent.click(confirm);
  await screen.findByRole("alert");
  expect(dismiss).not.toHaveBeenCalled();
  const callback_url = "http://127.0.0.1:53682/callback?code=a%2Bb&state=pending";
  await fireEvent.input(input, { target: { value: callback_url } });
  await fireEvent.click(confirm);
  await waitFor(() => expect(dismiss).toHaveBeenCalledOnce());
  expect(submit).toHaveBeenLastCalledWith("tools", { state: "pending", callback_url });
});
