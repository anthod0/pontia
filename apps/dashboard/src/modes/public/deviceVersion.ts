import compare from "semver/functions/compare";
import valid from "semver/functions/valid";

export const dashboardVersion: string = import.meta.env.VITE_PONTIA_VERSION;

export interface UpdateOperation {
  operation_id: string;
  status: "running" | "succeeded" | "failed";
  phase: "starting" | "preparing" | "installing" | "maintaining_clients";
  target_version: string | null;
  error: string | null;
}

interface DeviceVersion {
  version: string;
  can_self_update?: boolean;
  update_operation?: UpdateOperation;
}

// A missing endpoint identifies an older daemon. Other failures leave its version unknown.
export async function readDeviceVersion(
  fetchVersion: () => Promise<Response>,
): Promise<DeviceVersion | null | undefined> {
  try {
    const response = await fetchVersion();
    if (response.status === 404) return null;
    if (!response.ok) return undefined;
    const data = await response.json();
    return typeof data?.version === "string" ? data : undefined;
  } catch {
    return undefined;
  }
}

export function versionNotice(version: string | null | undefined, target = dashboardVersion) {
  if (!valid(target)) return;
  if (version === null) return "update";
  if (!version || !valid(version) || !/^\d/.test(version)) return;
  const order = compare(version, target);
  if (order < 0) return "update";
  if (order > 0) return "refresh";
}
