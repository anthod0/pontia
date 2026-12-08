const origin = "https://get.pontia.dev";
// Ed25519 release verification key used by the stable installer.
const releaseKey = "MCowBQYDK2VwAyEAFg9NXrmnbFNdwOtPQiOzp5ZPhFTaSjiEPq/RFcPwq4c=";

function decode(value: string) {
  return Uint8Array.from(atob(value), (char) => char.charCodeAt(0));
}

export async function macosDownload(
  fetchManifest: (url: string) => Promise<Response>,
  publicKey = releaseKey,
) {
  try {
    const response = await fetchManifest(origin + "/channels/stable.json");
    if (!response.ok) throw new Error();
    const envelope = (await response.json()) as { manifest: string; signature: string };
    const payload = decode(envelope.manifest);
    const key = await crypto.subtle.importKey("spki", decode(publicKey), "Ed25519", false, [
      "verify",
    ]);
    if (!(await crypto.subtle.verify("Ed25519", key, decode(envelope.signature), payload))) {
      throw new Error();
    }
    const manifest = JSON.parse(new TextDecoder().decode(payload));
    const target = origin + "/releases/" + manifest.version + "/Pontia.pkg";
    if (
      manifest.schema_version !== 1 ||
      !/^v\d+\.\d+\.\d+(?:-[\w.-]+)?(?:\+[\w.-]+)?$/.test(manifest.version) ||
      manifest.artifacts?.["Pontia.pkg"]?.url !== target
    ) {
      throw new Error();
    }
    return new Response(null, {
      status: 302,
      headers: { location: target, "cache-control": "no-store" },
    });
  } catch {
    return new Response("macOS installer temporarily unavailable", {
      status: 503,
      headers: { "cache-control": "no-store" },
    });
  }
}
