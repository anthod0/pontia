import { json } from "@sveltejs/kit";
import {
  authenticateDashboardRequest,
  dashboardPreflight,
} from "$lib/server/remote-access/dashboard-http";
import { hasActiveCliSession } from "$lib/server/auth/cli";
import { listDashboardDevices } from "$lib/server/remote-access/device-discovery";
import { remoteDatabase } from "$lib/server/remote-access/http";
import type { RequestHandler } from "./$types";

export const OPTIONS: RequestHandler = ({ request }) => dashboardPreflight(request);

export const GET: RequestHandler = async (event) => {
  const authentication = await authenticateDashboardRequest(event);
  if ("response" in authentication) return authentication.response;
  const db = remoteDatabase(event);
  const devices = await listDashboardDevices(db, authentication.userId);
  const hasActiveCli =
    devices.length === 0 && (await hasActiveCliSession(db, authentication.userId));
  return json(
    {
      user_id: authentication.userId,
      has_active_cli_session: hasActiveCli,
      devices: devices.map((device) => ({
        device_handle: device.deviceHandle,
        device_id: device.deviceId,
        edge_id: device.edgeId,
        name: device.name,
      })),
    },
    { headers: authentication.headers },
  );
};
