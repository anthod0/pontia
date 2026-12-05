import { json } from "@sveltejs/kit";
import { eq } from "drizzle-orm";
import { users } from "@pontia/cloud-db/schema";
import { cliPrincipal, remoteDatabase } from "$lib/server/remote-access/http";
import { currentLogin } from "$lib/server/auth/http";
import {
  dashboardCorsHeaders,
  PUBLIC_DASHBOARD_ORIGIN,
} from "$lib/server/remote-access/dashboard-http";
import type { RequestHandler } from "./$types";

export const GET: RequestHandler = async (event) => {
  const { request } = event;
  const country = event.platform?.cf?.country ?? request.headers.get("cf-ipcountry");
  const cowork_enabled = country?.toUpperCase() !== "CN";
  const dashboard = request.headers.get("origin") === PUBLIC_DASHBOARD_ORIGIN;
  const headers = dashboard ? dashboardCorsHeaders() : undefined;
  const unauthorized = () =>
    json({ error: "invalid_credentials", cowork_enabled }, { status: 401, headers });
  const userId =
    dashboard && !request.headers.has("authorization")
      ? (await currentLogin(event))?.user_id
      : (await cliPrincipal(event))?.userId;
  if (!userId) return unauthorized();
  const user = await remoteDatabase(event)
    .select({ id: users.id, display_name: users.displayName })
    .from(users)
    .where(eq(users.id, userId))
    .get();
  return user ? json({ ...user, cowork_enabled }, { headers }) : unauthorized();
};
