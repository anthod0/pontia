import { expect, test } from "bun:test";
import { generateKeyPairSync, sign } from "node:crypto";
import { macosDownload } from "../src/lib/server/macos-download";

const keys = generateKeyPairSync("ed25519");
const publicKey = keys.publicKey.export({ type: "spki", format: "der" }).toString("base64");
const target = "https://get.pontia.dev/releases/v1.2.3/Pontia.pkg";

function stable(artifact: string | null, tampered = false) {
  const manifest = Buffer.from(
    JSON.stringify({
      schema_version: 1,
      version: "v1.2.3",
      artifacts: artifact ? { "Pontia.pkg": { url: artifact } } : {},
    }),
  );
  const signature = sign(null, manifest, keys.privateKey);
  if (tampered) signature[0] ^= 1;
  return async (url: string) => {
    expect(url).toBe("https://get.pontia.dev/channels/stable.json");
    return Response.json({
      manifest: manifest.toString("base64"),
      signature: signature.toString("base64"),
    });
  };
}

test("redirects to the stable release's immutable macOS package", async () => {
  const response = await macosDownload(stable(target), publicKey);
  expect(response.status).toBe(302);
  expect(response.headers.get("location")).toBe(target);
});

test("returns a retryable error when the stable package is missing, invalid or unverifiable", async () => {
  for (const upstream of [
    stable(null),
    stable("https://example.org/Pontia.pkg"),
    stable(target, true),
    async () => new Response(null, { status: 404 }),
  ]) {
    const response = await macosDownload(upstream, publicKey);
    expect(response.status).toBe(503);
    expect(response.headers.has("location")).toBe(false);
  }
});
