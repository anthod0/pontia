import { expect, test } from "bun:test";
import { base64url, generateKeyPair, jwtVerify } from "jose";
import { v7 } from "uuid";
import { capabilitySigningKey, signWebhookToken } from "../src/lib/server/edge-auth";

test("webhook routing JWT binds the edge, device, hook and long expiry", async () => {
  const pair = await generateKeyPair("EdDSA", { extractable: true });
  const pkcs8 = await crypto.subtle.exportKey("pkcs8", pair.privateKey);
  const privateKey = await capabilitySigningKey(base64url.encode(new Uint8Array(pkcs8)));
  const now = Math.floor(Date.now() / 1000);
  const target = { edgeId: v7(), deviceId: v7(), hookId: v7(), expiresAt: now + 86400 * 365 };
  const token = await signWebhookToken(privateKey, target);
  const { payload } = await jwtVerify(token, pair.publicKey, {
    algorithms: ["EdDSA"],
    typ: "pontia-webhook+jwt",
    audience: target.edgeId,
  });
  expect(payload).toEqual({
    aud: target.edgeId,
    device_id: target.deviceId,
    hook_id: target.hookId,
    iat: expect.any(Number),
    exp: target.expiresAt,
  });
  expect(payload.iat!).toBeGreaterThanOrEqual(now);
  await expect(signWebhookToken(privateKey, { ...target, expiresAt: now })).rejects.toThrow(
    RangeError,
  );
});
