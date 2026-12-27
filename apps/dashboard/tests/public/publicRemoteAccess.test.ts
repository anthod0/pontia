import { afterEach, expect, test, vi } from "vitest";
import {
  cloudAccountUrl,
  cloudDevicesUrl,
  dashboardBootstrapUrl,
  getCloudProfile,
  getCoworkEnabled,
  dashboardSignInUrl,
  listPublicDevices,
  requestPublicDeviceConnection,
  CloudRequestError,
  createRemoteConnection,
} from "../../src/modes/public/remote-access";

const handle = "office-mac";
const deviceId = "01234567-89ab-cdef-0123-456789abcdef";
const edgeApiOrigin = "https://brave-silver-atlas.edge.pontia.dev";
const browserPublicKey = btoa(String.fromCharCode(...new Uint8Array(32).fill(9))).replace(
  /=+$/,
  "",
);
const connection = {
  user_id: deviceId,
  device_handle: handle,
  device_id: deviceId,
  edge_api_origin: edgeApiOrigin,
  device_public_key: browserPublicKey,
  device_key_version: 1,
  admission_token: "admission-token",
  refresh_at: Date.now() + 2 * 3600_000,
  capability: btoa(String.fromCharCode(...new Uint8Array(169).fill(7))).replace(/=+$/, ""),
};

afterEach(() => {
  vi.unstubAllGlobals();
});

function json(value: unknown, status = 200): Response {
  return new Response(JSON.stringify(value), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

test("loads the strict Cloud device list with browser credentials", async () => {
  const fetchMock = vi.fn(async () =>
    json({
      user_id: deviceId,
      has_active_cli_session: false,
      devices: [
        { device_handle: handle, device_id: deviceId, edge_id: deviceId, name: "Office Mac" },
        {
          device_handle: "travel-laptop",
          device_id: "12345678-9abc-def0-1234-56789abcdef0",
          edge_id: deviceId,
          name: "Travel Laptop",
        },
      ],
    }),
  );
  vi.stubGlobal("fetch", fetchMock);
  await expect(listPublicDevices()).resolves.toEqual({
    userId: deviceId,
    hasActiveCliSession: false,
    devices: [
      { handle, deviceId, edgeId: deviceId, name: "Office Mac" },
      {
        handle: "travel-laptop",
        deviceId: "12345678-9abc-def0-1234-56789abcdef0",
        edgeId: deviceId,
        name: "Travel Laptop",
      },
    ],
  });
  expect(fetchMock).toHaveBeenCalledWith("https://pontia.dev/api/dashboard/devices", {
    credentials: "include",
    signal: undefined,
  });
});

test.each([
  [
    {
      device_handle: handle,
      device_id: deviceId,
      edge_id: deviceId,
      name: "Office Mac",
      online: true,
    },
  ],
  [{ device_handle: "Invalid", name: "Office Mac" }],
  [{ device_handle: handle, device_id: deviceId, edge_id: deviceId, name: " Office Mac" }],
])("rejects an invalid Cloud device list", async (body) => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => json({ user_id: deviceId, has_active_cli_session: false, devices: body })),
  );
  await expect(listPublicDevices()).rejects.toBeInstanceOf(CloudRequestError);
});

test("gets routing and authorization together using the browser key and login", async () => {
  const fetchMock = vi.fn(async () => json(connection));
  vi.stubGlobal("fetch", fetchMock);
  await expect(requestPublicDeviceConnection(handle, browserPublicKey)).resolves.toEqual({
    userId: deviceId,
    target: { handle, deviceId, edgeApiOrigin },
    devicePublicKey: browserPublicKey,
    capability: connection.capability,
    admissionToken: connection.admission_token,
    refreshAt: connection.refresh_at,
  });
  expect(fetchMock).toHaveBeenCalledWith(
    `https://pontia.dev/api/dashboard/devices/${handle}/connect`,
    {
      method: "POST",
      credentials: "include",
      signal: undefined,
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ browser_public_key: browserPublicKey }),
    },
  );
});

test("custom port survives connection discovery", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => json({ ...connection, edge_api_origin: `${edgeApiOrigin}:8443` })),
  );
  const result = await requestPublicDeviceConnection(handle, browserPublicKey);
  expect(result.target.edgeApiOrigin).toBe(`${edgeApiOrigin}:8443`);
});

test.each([
  "https://edge.example.com",
  "https://edge.example.com:8443",
  "https://xn--bcher-kva.example",
  "https://one.two.edge.pontia.dev",
  "https://dev.pontia.dev",
  "https://relay.pontia.run",
  "https://pontia.run",
  "https://8.8.8.8",
  "https://[2606:4700:4700::1111]",
  "https://[2606:4700:4700::1111]:8443",
])("accepts the self-hosted edge origin %s", async (origin) => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => json({ ...connection, edge_api_origin: origin })),
  );
  const result = await requestPublicDeviceConnection(handle, browserPublicKey);
  expect(result.target.edgeApiOrigin).toBe(origin);
});

test.each([
  { device_handle: "other-device" },
  { device_id: deviceId.toUpperCase() },
  { edge_api_origin: "https://pontia.dev" },
  { edge_api_origin: "https://app.pontia.dev" },
  { edge_api_origin: "https://app.pontia.dev:8443" },
  { edge_api_origin: "http://edge.example.com" },
  { edge_api_origin: "https://edge.example.com:25" },
  { edge_api_origin: "https://edge.example.com:6000" },
  { edge_api_origin: "https://10.0.0.1" },
  { edge_api_origin: "https://203.0.113.10" },
  { edge_api_origin: "https://[2001:db8::1]" },
  { edge_api_origin: "https://localhost" },
  { edge_api_origin: "https://edge.localhost" },
  { edge_api_origin: "https://printer.local" },
  { edge_api_origin: "https://service.internal" },
  { edge_api_origin: "https://router.home.arpa" },
  { edge_api_origin: "https://intranet" },
  { edge_api_origin: "https://Edge.Example.com" },
  { edge_api_origin: `${edgeApiOrigin}/api` },
  { edge_api_origin: "https://user@brave-silver-atlas.edge.pontia.dev" },
  { redirect: "https://attacker.example" },
  { device_public_key: "invalid" },
  { capability: "invalid" },
  { admission_token: "" },
  { admission_token: undefined },
  { device_key_version: 0 },
  { device_key_version: 1.5 },
])("rejects invalid connection metadata %j", async (override) => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => json({ ...connection, ...override })),
  );
  await expect(requestPublicDeviceConnection(handle, browserPublicKey)).rejects.toBeInstanceOf(
    CloudRequestError,
  );
});

test("preserves Cloud authentication failure status", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => json({ error: "unauthorized" }, 401)),
  );
  await expect(requestPublicDeviceConnection(handle, browserPublicKey)).rejects.toMatchObject({
    status: 401,
  });
});

test("constructs a Cloud sign-in URL that returns only to the public Dashboard", () => {
  expect(dashboardSignInUrl(`/${handle}/settings/workspaces?view=recent#active`)).toBe(
    `https://pontia.dev/login?return_to=${encodeURIComponent(`https://app.pontia.dev/${handle}/settings/workspaces?view=recent#active`)}`,
  );
  expect(() => dashboardSignInUrl("//attacker.example/path")).toThrow();
});

test("constructs a direct public Dashboard device path", () => {
  expect(dashboardBootstrapUrl(handle)).toBe(`https://app.pontia.dev/${handle}`);
});

test("disposing one device cancels only that device's requests", () => {
  const first = createRemoteConnection({ handle, deviceId, edgeId: deviceId }, deviceId);
  const second = createRemoteConnection(
    { handle: "travel-laptop", deviceId, edgeId: deviceId },
    deviceId,
  );
  first.dispose();
  expect(first.signal.aborted).toBe(true);
  expect(second.signal.aborted).toBe(false);
  second.dispose();
});

test("loads the Cloud profile with browser credentials", async () => {
  const fetchMock = vi.fn(async () =>
    json({ display_name: "Ada", avatar_url: "https://avatars.example/ada.png" }),
  );
  vi.stubGlobal("fetch", fetchMock);
  await expect(getCloudProfile()).resolves.toEqual({
    displayName: "Ada",
    avatarUrl: "https://avatars.example/ada.png",
  });
  expect(fetchMock).toHaveBeenCalledWith("https://pontia.dev/api/dashboard/me", {
    credentials: "include",
    signal: undefined,
  });
  expect(cloudAccountUrl()).toBe("https://pontia.dev/settings/account");
  expect(cloudDevicesUrl()).toBe("https://pontia.dev/settings/devices");
});

test("drops a non-HTTPS avatar and rejects an invalid Cloud profile", async () => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => json({ display_name: null, avatar_url: "javascript:alert(1)" })),
  );
  await expect(getCloudProfile()).resolves.toEqual({ displayName: null, avatarUrl: null });
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => json({ display_name: 1, avatar_url: null })),
  );
  await expect(getCloudProfile()).rejects.toBeInstanceOf(CloudRequestError);
});

test.each([
  [200, {}, false],
  [401, { cowork_enabled: true }, true],
  [401, { cowork_enabled: false }, false],
] as const)("reads Cowork availability from auth/me (%s, %o)", async (status, body, expected) => {
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => json(body, status)),
  );
  await expect(getCoworkEnabled()).resolves.toBe(expected);
});
