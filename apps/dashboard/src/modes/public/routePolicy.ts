import { error } from "@sveltejs/kit";
import { callbackPath } from "../../pages/mcp/oauth";

const rootRouteId = "/[[handle=handle]]";

export function validateDashboardRoute({
  handle,
  routeId,
}: {
  handle?: string;
  routeId: string | null;
}): string | undefined {
  // These bare paths already identify devices with these handles in public mode.
  if (!handle && routeId === rootRouteId + "/apps") return "apps";
  if (!handle && routeId === rootRouteId + "/bots") return "bots";
  if (!handle && routeId === rootRouteId + "/triggers") return "triggers";
  if (!handle && routeId === rootRouteId + "/schedules") return "schedules";
  if (!handle && routeId === rootRouteId + "/messages") return "messages";
  if (
    !handle &&
    routeId !== rootRouteId &&
    routeId !== `${rootRouteId}/bot` &&
    routeId !== rootRouteId + callbackPath &&
    routeId !== `${rootRouteId}/settings/shortcuts`
  ) {
    error(404, "Not found");
  }
  return handle;
}
