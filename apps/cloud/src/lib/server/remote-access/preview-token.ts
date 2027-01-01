import { and, eq } from "drizzle-orm";
import { SignJWT } from "jose";
import {
  edgeAuthority,
  isGlobalUnicastIp,
  isEdgePort,
} from "@pontia/remote-access-core/edgeEndpoint";
import type { Database } from "@pontia/cloud-db";
import { devices, edges } from "@pontia/cloud-db/schema";
import { edgeIsAccessibleTo } from "./resources";
import { isValidDeviceHandle } from "@pontia/remote-access-core/deviceHandle";
import { capabilitySigningKey } from "../edge-auth";
import { edgeApiOrigin, edgeHost, isOfficialPreviewEdge, previewBase } from "../edge-network";

export const validPreviewPort = isEdgePort;

export async function officialPreviewHostname(edge: string, device: string, port: number) {
  const input = new TextEncoder().encode(JSON.stringify([edge, device, port]));
  const bytes = new Uint8Array(await crypto.subtle.digest("SHA-256", input));
  const label = Array.from(bytes.slice(0, 24), (b) => b.toString(16).padStart(2, "0")).join("");
  return label + ".pontia.run";
}

export async function issuePreviewToken(
  db: Database,
  userId: string,
  handle: string,
  port: number,
  env: App.Platform["env"],
) {
  const device =
    isValidDeviceHandle(handle) &&
    (await db
      .select({
        id: devices.id,
        edge: edges.id,
        tunnel: edges.tunnelUrl,
        previewBaseHostname: edges.previewBaseHostname,
        previewLabel: edges.previewLabel,
        enabled: edges.previewEnabled,
        accessScope: edges.accessScope,
        edgeUserId: edges.userId,
      })
      .from(devices)
      .innerJoin(edges, eq(devices.edgeId, edges.id))
      .where(
        and(eq(devices.userId, userId), eq(devices.handle, handle), edgeIsAccessibleTo(userId)),
      )
      .get());
  if (!device) return { status: 404, body: { error: "device_not_found" } };
  const base = device.previewBaseHostname ?? previewBase(device.previewLabel, env.PREVIEW_ZONE);
  const official =
    isOfficialPreviewEdge(env, device.edge) || device.previewBaseHostname === "pontia.run";
  const preview_host =
    official && device.enabled
      ? await officialPreviewHostname(device.edge, device.id, port)
      : undefined;
  const now = Math.floor(Date.now() / 1000);
  const expires = now + 4 * 3600;
  const token = await new SignJWT({
    purpose: "localhost_preview",
    did: device.id,
    port,
    preview_host,
  })
    .setProtectedHeader({ alg: "EdDSA", typ: "pontia-preview+jwt" })
    .setAudience(device.edge)
    .setSubject(userId)
    .setIssuedAt(now)
    .setExpirationTime(expires)
    .sign(await capabilitySigningKey(env.E2E_CAPABILITY_SIGNING_KEY));
  if (preview_host || (device.enabled && base)) {
    const hostname = preview_host ?? `${port}-${device.id.replaceAll("-", "")}.${base}`;
    return {
      status: 200,
      body: {
        preview_origin: `https://${edgeAuthority(hostname, preview_host ? 443 : Number(new URL(device.tunnel).port || 443))}`,
        token,
        expires_at: expires,
      },
    };
  }
  const host = edgeHost(device.tunnel);
  const origin = edgeApiOrigin(device.tunnel);
  if (
    device.accessScope !== "private" ||
    device.edgeUserId !== userId ||
    !host ||
    !isGlobalUnicastIp(host) ||
    !origin
  )
    return { status: 409, body: { error: "edge_preview_unavailable" } };
  return {
    status: 200,
    body: {
      mode: "edge_port",
      edge_api_origin: origin,
      token,
      expires_at: expires,
    },
  };
}
