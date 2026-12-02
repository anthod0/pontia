const deviceHandle = /^[a-z][a-z0-9_-]{3,47}$/;
const reservedHandles = new Set([
  "api",
  "assets",
  "auth",
  "chat",
  "devices",
  "login",
  "sessions",
  "settings",
  "team",
  "teams",
  "workflow",
  "workflows",
  "workspace",
  "workspaces",
]);

export function isValidDeviceHandle(value: string): boolean {
  return deviceHandle.test(value) && !reservedHandles.has(value);
}
