import { expect, test } from "bun:test";
import { NIL, v4 } from "uuid";
import { verify, hookType, previewType, versionType, bearer } from "../src/auth/jwt";
import { env, sign, host, otherEdge, device } from "./keys";
import type { Env } from "../src/env";
const bindings = env as Env;

test("signed host and audience with no clock leeway", async () => {
  const now = Math.floor(Date.now() / 1000);
  const token = await sign(previewType);
  expect(await verify(bindings, token, previewType, host)).toMatchObject({
    id: device,
    aud: env.EDGE_ID,
    port: 5173,
  });
  expect(await verify(bindings, token, previewType, "other.pontia.run")).toBeUndefined();
  for (const patch of [
    { port: 25 },
    { port: 65536 },
    { did: v4() },
    { sub: NIL },
    { purpose: "bad" },
    { iat: now + 30 },
    { exp: now },
    { exp: now + 15000 },
    { iat: 0.1 },
    { aud: otherEdge },
    { aud: [env.EDGE_ID] },
  ]) {
    expect(
      await verify(bindings, await sign(previewType, patch), previewType, host),
    ).toBeUndefined();
  }
});

test("purpose separation, admission identity and version lifetime", async () => {
  for (const patch of [{ aud: otherEdge }, { user_id: NIL }, { device_id: v4() }, { iat: 0 }])
    expect(await verify(bindings, await sign("JWT", patch), "JWT")).toBeUndefined();
  expect(await verify(bindings, await sign(hookType, { hook_id: NIL }), hookType)).toBeUndefined();
  expect(await verify(bindings, await sign(versionType, { iat: 1 }), versionType)).toBeUndefined();
  expect(await verify(bindings, await sign(versionType), "JWT")).toBeUndefined();
  expect(await verify(bindings, (await sign()).slice(0, -4) + "AAAA", "JWT")).toBeUndefined();
  for (const authorization of ["Bearer a b", "Bearer a,Bearer b", "bearer a"])
    expect(bearer(new Headers({ authorization }))).toBeUndefined();
});
