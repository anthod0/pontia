import { isValidDeviceHandle } from "@pontia/remote-access-core/deviceHandle";
import { base } from "$app/paths";
import { translate } from "$lib/i18n";
import type { McpNotifyTarget } from "../../api/types";
import type { DashboardHost } from "../../device/hostContext";
import type { DeviceRuntime } from "../../device/runtime";

export const oauthChannel = "mcp-oauth";

function encodeState(value: object) {
  const bytes = new TextEncoder().encode(JSON.stringify(value));
  return btoa(String.fromCharCode(...bytes))
    .replaceAll("+", "-")
    .replaceAll("/", "_")
    .replace(/=+$/, "");
}

function decodeState(state: string) {
  if (state.startsWith("{")) return JSON.parse(state);
  const bytes = atob(state.replaceAll("-", "+").replaceAll("_", "/"));
  return JSON.parse(new TextDecoder().decode(Uint8Array.from(bytes, (c) => c.charCodeAt(0))));
}

export const callbackPath = "/settings/mcp/oauth/callback";
export const callbackUrl = () => window.location.origin + base + callbackPath;

export async function startLogin(
  host: DashboardHost,
  runtime: DeviceRuntime,
  target: string | (() => Promise<string>),
  notify_target?: McpNotifyTarget,
  loopback = false,
  expected_updated_at?: string,
  enable?: boolean,
) {
  const device = host.devices.find((d) => d.runtime === runtime);
  if (!device) throw new Error(translate("mcp.deviceUnavailable"));
  const tab = window.open("about:blank", "_blank");
  try {
    if (tab) tab.opener = null;
    const serverId = typeof target === "string" ? target : await target();
    const { authorization_url } = await runtime.api.startMcpOAuth(
      serverId,
      loopback
        ? { callback_mode: "loopback", enable, notify_target, expected_updated_at }
        : {
            redirect_uri: callbackUrl(),
            enable,
            expected_updated_at,
            notify_target,
          },
    );
    const url = new URL(authorization_url);
    const state = url.searchParams.get("state");
    if (!state) throw new Error(translate("mcp.invalidCallback"));
    // Only the original nonce goes back to the device for one-time validation.
    const newTab = !!tab && !tab.closed;
    if (loopback) {
      if (newTab) tab.location.replace(url.href);
      return { serverId, state, authorization_url };
    }
    url.searchParams.set(
      "state",
      encodeState({
        state,
        deviceHandle: device.handle,
        deviceId: device.id,
        serverId,
        newTab,
      }),
    );
    if (newTab) tab.location.replace(url.href);
    else window.location.assign(url.href);
  } catch (error) {
    tab?.close();
    throw error;
  }
}

let response: URLSearchParams | undefined;

// Run before the dashboard starts authentication or records navigation history.
export function captureCallback() {
  if (location.pathname !== base + callbackPath) return;
  response = new URLSearchParams(location.search);
  history.replaceState(history.state, "", location.pathname);
}

export function takeCallback() {
  const params = response;
  response = undefined;
  const state = params?.get("state");
  if (!state) return;
  try {
    const { state: nonce, deviceHandle, deviceId, serverId, newTab } = decodeState(state);
    if (
      typeof nonce !== "string" ||
      !nonce ||
      typeof deviceHandle !== "string" ||
      !isValidDeviceHandle(deviceHandle) ||
      typeof deviceId !== "string" ||
      !deviceId ||
      typeof serverId !== "string" ||
      !/^[a-zA-Z0-9_-]+$/.test(serverId) ||
      typeof newTab !== "boolean"
    )
      return;
    const returnTo = (base || "/" + deviceHandle) + "/apps";
    return {
      deviceHandle,
      deviceId,
      serverId,
      newTab,
      returnTo,
      state: nonce,
      code: params?.get("code"),
      denied: params?.has("error"),
    };
  } catch {
    return;
  }
}
