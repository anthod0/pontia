import { base } from "$app/paths";
import { translate } from "$lib/i18n";
import type { DashboardHost } from "../../device/hostContext";
import type { DeviceRuntime } from "../../device/runtime";

export const callbackPath = "/settings/mcp/oauth/callback";
export const callbackUrl = () => window.location.origin + base + callbackPath;
const key = (state: string) => "pontia.mcpOauth." + state;

interface PendingLogin {
  deviceHandle: string;
  deviceId: string;
  serverId: string;
  returnTo: string;
}

export async function startLogin(host: DashboardHost, runtime: DeviceRuntime, serverId: string) {
  const device = host.devices.find((d) => d.runtime === runtime);
  if (!device) throw new Error(translate("mcp.deviceUnavailable"));
  const returnTo = window.location.pathname;
  const { authorization_url } = await runtime.api.startMcpOAuth(serverId, {
    redirect_uri: callbackUrl(),
  });
  const state = new URL(authorization_url).searchParams.get("state");
  if (!state) throw new Error(translate("mcp.invalidCallback"));
  const pending: PendingLogin = {
    deviceHandle: device.handle,
    deviceId: device.id,
    serverId,
    returnTo,
  };
  sessionStorage.setItem(key(state), JSON.stringify(pending));
  window.location.assign(authorization_url);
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
    const pending: PendingLogin = JSON.parse(sessionStorage.getItem(key(state)) ?? "null");
    if (!pending?.serverId || !pending.deviceId || !pending.deviceHandle) return;
    const scope = base || "/" + pending.deviceHandle;
    if (
      pending.returnTo !== scope + "/settings/mcp" ||
      new URL(pending.returnTo, location.origin).origin !== location.origin
    )
      return;
    return { ...pending, state, code: params?.get("code"), denied: params?.has("error") };
  } catch {
    return;
  }
}

export function clearLogin(state: string) {
  sessionStorage.removeItem(key(state));
}
