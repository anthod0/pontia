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
    returnTo: "/dashboard/settings/mcp",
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
