import { fail, redirect, type RequestEvent } from "@sveltejs/kit";
import { and, asc, eq } from "drizzle-orm";
import { currentLogin, environment } from "$lib/server/auth/http";
import { database } from "@pontia/cloud-db";
import { m } from "$lib/paraglide/messages";
import { localizeHref } from "$lib/paraglide/runtime";
import { edges } from "@pontia/cloud-db/schema";
import { removeOwnedEdge } from "$lib/server/edge-management";
import {
  CloudflareDnsProvider,
  isLegacyEdgeDnsOwner,
  previewBase,
  previewDns,
} from "$lib/server/edge-network";
import type { Actions, PageServerLoad } from "./$types";

async function activeUser(event: Pick<RequestEvent, "platform" | "cookies">) {
  const user = await currentLogin(event);
  if (!user) return null;
  const env = environment(event);
  return { user, env, db: database(env.DB) };
}

export const load: PageServerLoad = async (event) => {
  const authenticated = await activeUser(event);
  if (!authenticated) redirect(303, localizeHref("/login"));
  const edgeFields = {
    id: edges.id,
    name: edges.name,
    tunnelUrl: edges.tunnelUrl,
    createdAt: edges.createdAt,
  };
  const [ownedEdges, publicEdges] = await Promise.all([
    authenticated.db
      .select({
        ...edgeFields,
        previewEnabled: edges.previewEnabled,
        previewBaseHostname: edges.previewBaseHostname,
      })
      .from(edges)
      .where(eq(edges.userId, authenticated.user.user_id))
      .orderBy(asc(edges.name), asc(edges.id)),
    authenticated.db
      .select(edgeFields)
      .from(edges)
      .where(eq(edges.accessScope, "public"))
      .orderBy(asc(edges.name), asc(edges.id)),
  ]);
  return { user: authenticated.user, ownedEdges, publicEdges };
};

export const actions: Actions = {
  rename: async (event) => {
    const authenticated = await activeUser(event);
    if (!authenticated) return fail(401, { error: m.edges_error_sign_in() });
    const form = await event.request.formData();
    const edgeId = form.get("edge_id");
    const nameValue = form.get("name");
    if (typeof edgeId !== "string" || !edgeId) {
      return fail(400, { error: m.edges_error_select_rename() });
    }
    if (typeof nameValue !== "string") {
      return fail(400, { error: m.edges_error_name_required() });
    }
    const name = nameValue.trim();
    // oxlint-disable-next-line no-control-regex -- Names must reject control characters.
    if (!name || name.length > 253 || /[\u0000-\u001f\u007f-\u009f]/.test(name)) {
      return fail(400, { error: m.edges_error_name_invalid() });
    }
    const renamed = await authenticated.db
      .update(edges)
      .set({ name, updatedAt: new Date().toISOString() })
      .where(and(eq(edges.id, edgeId), eq(edges.userId, authenticated.user.user_id)))
      .returning({ id: edges.id });
    if (renamed.length === 0) return fail(404, { error: m.edges_error_not_found() });
    return { success: "edge_renamed" };
  },

  delete: async (event) => {
    const authenticated = await activeUser(event);
    if (!authenticated) return fail(401, { error: m.edges_error_sign_in_delete() });
    const edgeId = (await event.request.formData()).get("edge_id");
    if (typeof edgeId !== "string" || !edgeId) {
      return fail(400, { error: m.edges_error_select_delete() });
    }
    try {
      const env = authenticated.env;
      const userId = authenticated.user.user_id;
      const result = await removeOwnedEdge(
        authenticated.db,
        userId,
        edgeId,
        {
          async cleanupHostname(hostname, label) {
            const base = previewBase(label, env.PREVIEW_ZONE);
            if (base) await previewDns(env).cleanupHostname(base);
            if (hostname)
              await new CloudflareDnsProvider(
                env.CLOUDFLARE_DNS_TOKEN,
                env.CLOUDFLARE_DNS_ZONE_ID,
              ).cleanupHostname(hostname);
          },
        },
        isLegacyEdgeDnsOwner(env, userId),
      );
      if (result.status === "not_found") return fail(404, { error: m.edges_error_not_found() });
    } catch (cause) {
      console.error({
        event: "edge_deletion_failed",
        edge_id: edgeId,
        error: cause instanceof Error ? cause.name : "unexpected_error",
        time: new Date().toISOString(),
      });
      return fail(503, {
        error: m.edges_error_dns_cleanup(),
      });
    }
    redirect(303, localizeHref("/settings/edges"));
  },
};
