import { isValidDeviceHandle } from "@pontia/remote-access-core/deviceHandle";
import {
  isEdgePort,
  isValidEdgeHost,
  isValidEdgeHostname,
} from "@pontia/remote-access-core/edgeEndpoint";

const CLOUD_ORIGIN = "https://pontia.dev";
const PUBLIC_DASHBOARD_ORIGIN = "https://app.pontia.dev";
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
// Admission tokens must never be sent back to Cloud or to this Dashboard.
const NON_EDGE_HOSTS = new Set([
  new URL(CLOUD_ORIGIN).hostname,
  new URL(PUBLIC_DASHBOARD_ORIGIN).hostname,
]);

export type PublicDevice = {
  handle: string;
  deviceId: string;
  edgeId: string;
  name: string;
};

export type CloudProfile = {
  displayName: string | null;
  avatarUrl: string | null;
};

export type PublicDeviceTarget = {
  handle: string;
  deviceId: string;
  edgeApiOrigin: string;
};

export class CloudRequestError extends Error {
  constructor(
    message: string,
    readonly status?: number,
  ) {
    super(message);
    this.name = "CloudRequestError";
  }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function hasOnlyKeys(value: Record<string, unknown>, keys: string[]): boolean {
  const actual = Object.keys(value).sort();
  return (
    actual.length === keys.length && actual.every((key, index) => key === [...keys].sort()[index])
  );
}

function parseDevice(value: unknown): PublicDevice {
  if (!isRecord(value) || !hasOnlyKeys(value, ["device_handle", "device_id", "edge_id", "name"])) {
    throw new CloudRequestError("Cloud returned an invalid device list.");
  }
  const handle = value.device_handle;
  const name = value.name;
  const deviceId = value.device_id;
  const edgeId = value.edge_id;
  if (
    typeof handle !== "string" ||
    !isValidDeviceHandle(handle) ||
    typeof deviceId !== "string" ||
    !UUID.test(deviceId) ||
    typeof edgeId !== "string" ||
    !UUID.test(edgeId) ||
    typeof name !== "string" ||
    name.length === 0 ||
    name.length > 255 ||
    name.trim() !== name
  ) {
    throw new CloudRequestError("Cloud returned an invalid device list.");
  }
  return { handle, deviceId, edgeId, name };
}

function parseEdgeOrigin(value: unknown): string {
  if (typeof value !== "string") {
    throw new CloudRequestError("Cloud returned an invalid device target.");
  }
  let url: URL;
  try {
    url = new URL(value);
  } catch {
    throw new CloudRequestError("Cloud returned an invalid device target.");
  }
  const hostname = url.hostname.startsWith("[") ? url.hostname.slice(1, -1) : url.hostname;
  if (
    value !== url.origin ||
    url.protocol !== "https:" ||
    url.username ||
    url.password ||
    url.pathname !== "/" ||
    url.search ||
    url.hash ||
    !isValidEdgeHost(hostname) ||
    NON_EDGE_HOSTS.has(hostname) ||
    !isEdgePort(Number(url.port || 443))
  ) {
    throw new CloudRequestError("Cloud returned an invalid device target.");
  }
  return value;
}

async function cloudJson(url: string, signal?: AbortSignal): Promise<unknown> {
  const response = await fetch(url, { credentials: "include", signal });
  if (!response.ok) {
    throw new CloudRequestError("Cloud request failed.", response.status);
  }
  try {
    return await response.json();
  } catch {
    throw new CloudRequestError("Cloud returned an invalid response.", response.status);
  }
}

export async function listPublicDevices(signal?: AbortSignal): Promise<{
  userId: string;
  hasActiveCliSession: boolean;
  devices: PublicDevice[];
}> {
  const value = await cloudJson(`${CLOUD_ORIGIN}/api/dashboard/devices`, signal);
  if (
    !isRecord(value) ||
    !hasOnlyKeys(value, ["user_id", "has_active_cli_session", "devices"]) ||
    typeof value.user_id !== "string" ||
    !UUID.test(value.user_id) ||
    typeof value.has_active_cli_session !== "boolean" ||
    !Array.isArray(value.devices)
  )
    throw new CloudRequestError("Cloud returned an invalid device list.");
  const devices = value.devices.map(parseDevice);
  if (new Set(devices.map((device) => device.handle)).size !== devices.length) {
    throw new CloudRequestError("Cloud returned an invalid device list.");
  }
  return {
    userId: value.user_id,
    hasActiveCliSession: value.has_active_cli_session,
    devices,
  };
}

export function parseDeviceTarget(value: unknown): PublicDeviceTarget {
  if (
    !isRecord(value) ||
    !hasOnlyKeys(value, ["handle", "deviceId", "edgeApiOrigin"]) ||
    typeof value.handle !== "string" ||
    !isValidDeviceHandle(value.handle) ||
    typeof value.deviceId !== "string" ||
    !UUID.test(value.deviceId)
  )
    throw new Error("Invalid saved device target");
  return {
    handle: value.handle,
    deviceId: value.deviceId,
    edgeApiOrigin: parseEdgeOrigin(value.edgeApiOrigin),
  };
}

function optionalText(value: unknown): value is string | null {
  return value === null || typeof value === "string";
}

function parseAvatarUrl(value: string | null): string | null {
  if (value === null) return null;
  try {
    return new URL(value).protocol === "https:" ? value : null;
  } catch {
    return null;
  }
}

export async function getCoworkEnabled(signal?: AbortSignal): Promise<boolean> {
  const response = await fetch(`${CLOUD_ORIGIN}/api/auth/me`, { credentials: "include", signal });
  if (!response.ok && response.status !== 401)
    throw new CloudRequestError("Cloud request failed.", response.status);
  const value: unknown = await response.json();
  if (!isRecord(value)) throw new CloudRequestError("Cloud returned an invalid response.");
  return value.cowork_enabled !== false;
}

export async function getCloudProfile(signal?: AbortSignal): Promise<CloudProfile> {
  const value = await cloudJson(`${CLOUD_ORIGIN}/api/dashboard/me`, signal);
  if (
    !isRecord(value) ||
    !hasOnlyKeys(value, ["display_name", "avatar_url"]) ||
    !optionalText(value.display_name) ||
    !optionalText(value.avatar_url)
  ) {
    throw new CloudRequestError("Cloud returned an invalid profile.");
  }
  return { displayName: value.display_name, avatarUrl: parseAvatarUrl(value.avatar_url) };
}

export function cloudAccountUrl(): string {
  return `${CLOUD_ORIGIN}/settings/account`;
}

export function cloudDevicesUrl(): string {
  return `${CLOUD_ORIGIN}/settings/devices`;
}

type DeviceAccess = {
  userId: string;
  target: PublicDeviceTarget;
  admissionToken: string;
  refreshAt: number;
};

export type PublicDeviceConnection = DeviceAccess & {
  devicePublicKey: string;
  capability: string;
};

function isEncodedBytes(value: unknown, length: number): value is string {
  if (typeof value !== "string" || !/^[A-Za-z0-9_-]+$/.test(value)) return false;
  try {
    const bytes = atob(value.replaceAll("-", "+").replaceAll("_", "/"));
    return (
      bytes.length === length &&
      btoa(bytes).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "") === value
    );
  } catch {
    return false;
  }
}

async function requestDeviceAccess(
  handle: string,
  browserPublicKey: string | null,
  signal?: AbortSignal,
) {
  if (!isValidDeviceHandle(handle)) {
    throw new CloudRequestError("Invalid device handle.");
  }
  const response = await fetch(
    `${CLOUD_ORIGIN}/api/dashboard/devices/${encodeURIComponent(handle)}/connect`,
    {
      method: "POST",
      credentials: "include",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(
        browserPublicKey === null ? {} : { browser_public_key: browserPublicKey },
      ),
      signal,
    },
  );
  if (!response.ok) throw new CloudRequestError("Cloud request failed.", response.status);
  let value: unknown;
  try {
    value = await response.json();
  } catch {
    throw new CloudRequestError("Cloud returned an invalid response.", response.status);
  }
  if (
    !isRecord(value) ||
    !hasOnlyKeys(value, [
      "user_id",
      "device_handle",
      "device_id",
      "edge_api_origin",
      "admission_token",
      "refresh_at",
      ...(browserPublicKey === null
        ? []
        : ["device_public_key", "device_key_version", "capability"]),
    ]) ||
    typeof value.user_id !== "string" ||
    !UUID.test(value.user_id) ||
    typeof value.admission_token !== "string" ||
    !value.admission_token ||
    typeof value.refresh_at !== "number" ||
    !Number.isSafeInteger(value.refresh_at) ||
    value.device_handle !== handle ||
    typeof value.device_id !== "string" ||
    !UUID.test(value.device_id)
  ) {
    throw new CloudRequestError("Cloud returned an invalid device target.");
  }
  const access: DeviceAccess = {
    userId: value.user_id,
    target: {
      handle,
      deviceId: value.device_id,
      edgeApiOrigin: parseEdgeOrigin(value.edge_api_origin),
    },
    admissionToken: value.admission_token,
    refreshAt: value.refresh_at,
  };
  return { access, value };
}

export async function renewDeviceAccess(
  handle: string,
  signal: AbortSignal,
): Promise<DeviceAccess> {
  return (await requestDeviceAccess(handle, null, signal)).access;
}

export async function requestPublicDeviceConnection(
  handle: string,
  browserPublicKey: string,
  signal?: AbortSignal,
): Promise<PublicDeviceConnection> {
  const { access, value } = await requestDeviceAccess(handle, browserPublicKey, signal);
  if (
    !isEncodedBytes(value.device_public_key, 32) ||
    !isEncodedBytes(value.capability, 169) ||
    !Number.isSafeInteger(value.device_key_version) ||
    (value.device_key_version as number) <= 0
  )
    throw new CloudRequestError("Cloud returned an invalid device target.");
  return { ...access, devicePublicKey: value.device_public_key, capability: value.capability };
}

export function dashboardSignInUrl(returnPath: string): string {
  const destination = new URL(returnPath, PUBLIC_DASHBOARD_ORIGIN);
  if (destination.origin !== PUBLIC_DASHBOARD_ORIGIN) {
    throw new Error("Invalid dashboard return path.");
  }
  const login = new URL("/login", CLOUD_ORIGIN);
  login.searchParams.set("return_to", destination.href);
  return login.href;
}

export function dashboardBootstrapUrl(handle: string): string {
  if (!isValidDeviceHandle(handle)) throw new Error("Invalid device handle.");
  return `${PUBLIC_DASHBOARD_ORIGIN}/${encodeURIComponent(handle)}`;
}

export async function requestPreviewToken(
  device: Pick<PublicDevice, "handle" | "deviceId"> & { edgeApiOrigin?: string | null },
  port: number,
  signal: AbortSignal,
) {
  const response = await fetch(
    `${CLOUD_ORIGIN}/api/dashboard/devices/${encodeURIComponent(device.handle)}/preview-token`,
    {
      method: "POST",
      credentials: "include",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ port }),
      signal,
    },
  );
  if (!response.ok) throw new CloudRequestError("Cloud request failed.", response.status);
  const value: unknown = await response.json();
  if (
    isRecord(value) &&
    value.mode === "edge_port" &&
    typeof value.edge_api_origin === "string" &&
    typeof value.token === "string" &&
    value.token.trim() &&
    Number.isSafeInteger(value.expires_at)
  ) {
    const edgeApiOrigin = parseEdgeOrigin(value.edge_api_origin);
    if (!device.edgeApiOrigin || edgeApiOrigin !== device.edgeApiOrigin) {
      throw new CloudRequestError("Cloud returned an invalid preview token response.");
    }
    return { mode: "edge_port" as const, edgeApiOrigin, token: value.token };
  }
  const origin =
    isRecord(value) && typeof value.preview_origin === "string"
      ? URL.parse(value.preview_origin)
      : null;
  const hostPrefix = `${port}-${device.deviceId.replaceAll("-", "")}.`;
  if (
    !isRecord(value) ||
    !origin ||
    origin.origin !== value.preview_origin ||
    origin.protocol !== "https:" ||
    !isEdgePort(Number(origin.port || 443)) ||
    !origin.hostname.startsWith(hostPrefix) ||
    !isValidEdgeHostname(origin.hostname.slice(hostPrefix.length)) ||
    !isValidEdgeHostname(origin.hostname) ||
    origin.hostname.endsWith(".pontia.dev") ||
    typeof value.token !== "string" ||
    !value.token.trim() ||
    !Number.isSafeInteger(value.expires_at)
  )
    throw new CloudRequestError("Cloud returned an invalid preview token response.");
  return { mode: "managed_dns" as const, origin: origin.origin, token: value.token };
}
