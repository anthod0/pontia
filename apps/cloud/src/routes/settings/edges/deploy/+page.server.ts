import { fail, redirect } from "@sveltejs/kit";
import { currentLogin, environment } from "$lib/server/auth/http";
import { database } from "@pontia/cloud-db";
import { m } from "$lib/paraglide/messages";
import { localizeHref } from "$lib/paraglide/runtime";
import { isValidEdgeHostname } from "@pontia/remote-access-core/edgeEndpoint";
import { eq } from "drizzle-orm";
import { edges } from "@pontia/cloud-db/schema";
import { isValidCustomPreviewBase } from "$lib/server/edge-preview";
import {
  deploymentPreviewOptions,
  deploymentTlsOptions,
  issueEdgeDeployment,
} from "$lib/server/edge-deployment";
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
    const domain = hostname.trim().toLowerCase();
    const certPath = data.get("tls_cert_path");
    const keyPath = data.get("tls_key_path");
    const customTls = certPath !== null || keyPath !== null;
    const baseValue = data.get("preview_base_hostname");
    const previewCert = data.get("preview_tls_cert_path");
    const previewKey = data.get("preview_tls_key_path");
    const customPreview = baseValue !== null || previewCert !== null || previewKey !== null;
    const fields = {
      customPreview,
      previewBase: typeof baseValue === "string" ? baseValue.trim().toLowerCase() : "",
      previewCertPath: typeof previewCert === "string" ? previewCert : "",
      previewKeyPath: typeof previewKey === "string" ? previewKey : "",
      hostname,
      port,
      customTls,
      certPath: typeof certPath === "string" ? certPath : "",
      keyPath: typeof keyPath === "string" ? keyPath : "",
    };
    if (
      customTls &&
      (!isValidEdgeHostname(domain) ||
        !fields.certPath.trim() ||
        !fields.keyPath.trim() ||
        fields.certPath.includes("\0") ||
        fields.keyPath.includes("\0"))
    ) {
      return fail(400, { ...fields, field: "tls", error: m.deploy_error_tls() });
    }
    try {
      const env = environment(event);
      const db = database(env.DB);
      if (customPreview) {
        if (
          !isValidCustomPreviewBase(fields.previewBase, domain, env.PREVIEW_ZONE) ||
          !fields.previewCertPath.trim() ||
          !fields.previewKeyPath.trim() ||
          fields.previewCertPath.includes("\0") ||
          fields.previewKeyPath.includes("\0")
        )
          return fail(400, { ...fields, field: "preview", error: m.deploy_error_preview() });
        if (
          await db
            .select({ id: edges.id })
            .from(edges)
            .where(eq(edges.previewBaseHostname, fields.previewBase))
            .get()
        )
          return fail(409, { ...fields, field: "preview", error: m.deploy_error_hostname_taken() });
      }
      const result = await issueEdgeDeployment(db, user.user_id, domain, portNumber);
      if (result.status === "invalid_port") {
        return fail(400, { ...fields, field: "port", error: m.deploy_error_port_invalid() });
      }
      if (result.status === "invalid") {
        return fail(400, {
          ...fields,
          field: "hostname",
          error: m.deploy_error_hostname_invalid(),
        });
      }
      if (result.status === "conflict") {
        return fail(409, {
          ...fields,
          field: "hostname",
          error: m.deploy_error_hostname_taken(),
        });
      }
      if (customTls)
        result.deployment.command += deploymentTlsOptions(fields.certPath, fields.keyPath);
      if (customPreview)
        result.deployment.command += deploymentPreviewOptions(
          fields.previewBase,
          fields.previewCertPath,
          fields.previewKeyPath,
        );
      return { deployment: result.deployment };
    } catch {
      return fail(503, { ...fields, error: m.deploy_error_unavailable() });
    }
  },
};
