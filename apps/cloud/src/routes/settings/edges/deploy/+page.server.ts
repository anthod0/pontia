import { fail, redirect } from "@sveltejs/kit";
import { currentLogin, environment } from "$lib/server/auth/http";
import { database } from "@pontia/cloud-db";
import { m } from "$lib/paraglide/messages";
import { localizeHref } from "$lib/paraglide/runtime";
import { issueEdgeDeployment } from "$lib/server/edge-deployment";
import type { Actions, PageServerLoad } from "./$types";

export const load: PageServerLoad = async (event) => {
  if (!(await currentLogin(event))) redirect(303, localizeHref("/login"));
};

export const actions: Actions = {
  default: async (event) => {
    const user = await currentLogin(event);
    if (!user) return fail(401, { error: m.deploy_error_sign_in() });
    const data = await event.request.formData();
    const value = data.get("hostname");
    const hostname = typeof value === "string" ? value : "";
    const portValue = data.get("port");
    const port = typeof portValue === "string" ? portValue : "";
    const portNumber =
      portValue === null || portValue === "" ? 443 : /^[0-9]+$/.test(port) ? Number(port) : NaN;
    try {
      const result = await issueEdgeDeployment(
        database(environment(event).DB),
        user.user_id,
        hostname.trim().toLowerCase(),
        portNumber,
      );
      if (result.status === "invalid_port") {
        return fail(400, { hostname, port, field: "port", error: m.deploy_error_port_invalid() });
      }
      if (result.status === "invalid") {
        return fail(400, {
          hostname,
          port,
          field: "hostname",
          error: m.deploy_error_hostname_invalid(),
        });
      }
      if (result.status === "conflict") {
        return fail(409, {
          hostname,
          port,
          field: "hostname",
          error: m.deploy_error_hostname_taken(),
        });
      }
      return { deployment: result.deployment };
    } catch {
      return fail(503, { hostname, port, error: m.deploy_error_unavailable() });
    }
  },
};
