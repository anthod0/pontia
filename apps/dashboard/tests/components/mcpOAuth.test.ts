import { afterEach, expect, test, vi } from "vitest";
import { callbackUrl, captureCallback, takeCallback } from "../../src/pages/mcp/oauth";

vi.mock("$app/paths", () => ({ base: "/dashboard" }));

const pending = {
  deviceHandle: "local",
  deviceId: "local",
  serverId: "tools",
  returnTo: "/dashboard/settings/mcp",
};

afterEach(() => {
  sessionStorage.removeItem("pontia.mcpOauth.pending");
  history.replaceState({}, "", "/");
});

test("local callback strips credentials immediately and hands them off only once", () => {
  expect(callbackUrl()).toBe(location.origin + "/dashboard/settings/mcp/oauth/callback");
  sessionStorage.setItem("pontia.mcpOauth.pending", JSON.stringify(pending));
  history.replaceState({ index: 1 }, "", callbackUrl() + "?state=pending&code=secret");
  captureCallback();
  expect(location.href).toBe(callbackUrl());
  expect(history.state).toEqual({ index: 1 });
  expect(takeCallback()).toEqual({ ...pending, state: "pending", code: "secret", denied: false });
  captureCallback();
  expect(takeCallback()).toBeUndefined();
});

test("unknown state or an unrelated return path cannot complete sign-in", () => {
  sessionStorage.setItem(
    "pontia.mcpOauth.pending",
    JSON.stringify({ ...pending, returnTo: "https://example.org" }),
  );
  for (const state of ["pending", "unknown"]) {
    history.replaceState({}, "", callbackUrl() + "?code=secret&state=" + state);
    captureCallback();
    expect(takeCallback()).toBeUndefined();
    expect(location.search).toBe("");
  }
});
