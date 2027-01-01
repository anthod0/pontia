import { SignJWT, generateKeyPair, exportJWK } from "jose";
import { v7 } from "uuid";
export const edge = v7(),
  device = v7(),
  user = v7(),
  vps = v7();
export const host = "abc.pontia.run",
  origin = "https://app.pontia.dev",
  control = "https://cf.edge.pontia.dev";
const keys = await generateKeyPair("EdDSA", { extractable: true });
export const env = {
  CONTROL_HOSTNAME: new URL(control).host,
  DASHBOARD_ORIGIN: origin,
  PREVIEW_BASE_HOSTNAME: "pontia.run",
  EDGE_ID: edge,
  EDGE_VERSION: "1.0.0",
  EDGE_SERVICE_CREDENTIAL: "local",
  CLOUD_ORIGIN: "https://cloud.test",
  PREVIEW_VPS_ROUTES: JSON.stringify({
    [vps]: { origin: "https://edge.example.com", key: "YWJj" },
  }),
  E2E_CAPABILITY_VERIFICATION_KEY: (await exportJWK(keys.publicKey)).x!,
};

export function sign(typ = "JWT", extra: Record<string, unknown> = {}) {
  const now = Math.floor(Date.now() / 1000);
  return new SignJWT({
    aud: edge,
    iat: now,
    exp: now + 60,
    user_id: user,
    device_id: device,
    hook_id: user,
    did: device,
    sub: user,
    preview_host: host,
    purpose: "localhost_preview",
    port: 5173,
    ...extra,
  })
    .setProtectedHeader({ alg: "EdDSA", typ })
    .sign(keys.privateKey);
}
