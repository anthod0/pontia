import {
  isValidEdgeHost,
  isGlobalUnicastIp,
  isEdgePort,
  edgeAuthority,
} from "@pontia/remote-access-core/edgeEndpoint";
import { base64url } from "jose";
import { capabilitySigningKey, signEdgeControlToken } from "./edge-auth";

const PROBE_TIMEOUT_MS = 5_000;
const MAX_PROBE_BYTES = 128;
const HEALTH_RESPONSE = "ok";
const DOH_ENDPOINT = "https://cloudflare-dns.com/dns-query";
const RELEASE_VERSION =
  /^\d+\.\d+\.\d+(?:-[\da-z-]+(?:\.[\da-z-]+)*)?(?:\+[\da-z-]+(?:\.[\da-z-]+)*)?$/i;
const OWNERSHIP_KEY_LABEL = "pontia-edge-ownership-key-v1\0";
const OWNERSHIP_PROOF_LABEL = "pontia-edge-ownership-v1\0";

export type EdgeNetworkIdentity = {
  id: string;
  tunnelUrl: string;
};

export type EdgeHealth =
  | { status: "healthy"; version: string | null; updateNonce?: string }
  | { status: "unreachable" };

type HttpFetcher = (input: string, init: RequestInit) => Promise<Response>;

function urlHostname(parsed: URL) {
  return parsed.hostname.startsWith("[") ? parsed.hostname.slice(1, -1) : parsed.hostname;
}

export function edgeHost(tunnelUrl: string): string | null {
  let parsed: URL;
  try {
    parsed = new URL(tunnelUrl);
  } catch {
    return null;
  }
  if (
    parsed.protocol !== "wss:" ||
    parsed.username !== "" ||
    parsed.password !== "" ||
    !isEdgePort(Number(parsed.port || 443)) ||
    parsed.pathname !== "/tunnel" ||
    parsed.search !== "" ||
    parsed.hash !== "" ||
    !isValidEdgeHost(urlHostname(parsed))
  ) {
    return null;
  }
  return urlHostname(parsed);
}

export function edgeApiOrigin(tunnelUrl: string): string | null {
  const hostname = edgeHost(tunnelUrl);
  if (!hostname) return null;
  const authority = edgeAuthority(hostname, Number(new URL(tunnelUrl).port || 443));
  if (tunnelUrl !== `wss://${authority}/tunnel`) return null;
  return `https://${authority}`;
}

export type PublicDnsResult = "public" | "non_public";

async function resolveAddresses(hostname: string, type: "A" | "AAAA", fetcher: HttpFetcher) {
  const response = await fetcher(
    `${DOH_ENDPOINT}?name=${encodeURIComponent(hostname)}&type=${type}`,
    {
      method: "GET",
      redirect: "manual",
      signal: AbortSignal.timeout(PROBE_TIMEOUT_MS),
      headers: { Accept: "application/dns-json" },
    },
  );
  if (response.status !== 200) throw new Error("DNS-over-HTTPS lookup failed");
  const body = JSON.parse(await boundedText(response, 65_536)) as unknown;
  if (typeof body !== "object" || body === null || !("Status" in body)) {
    throw new Error("invalid DNS-over-HTTPS response");
  }
  const { Status: status, Answer: answer } = body as { Status: unknown; Answer?: unknown };
  // NXDOMAIN is an empty answer; other failures must not be read as "no records".
  if (status === 3) return [];
  if (status !== 0) throw new Error("DNS-over-HTTPS lookup failed");
  if (answer === undefined) return [];
  if (!Array.isArray(answer)) throw new Error("invalid DNS-over-HTTPS response");
  const recordType = type === "A" ? 1 : 28;
  return answer
    .filter((record) => (record as { type?: unknown }).type === recordType)
    .map((record) => (record as { data?: unknown }).data);
}

/** Requires at least one A/AAAA answer and only public unicast addresses. */
export async function resolvesToPublicAddresses(
  hostname: string,
  fetcher: HttpFetcher,
): Promise<PublicDnsResult> {
  if (isGlobalUnicastIp(hostname)) return "public";
  const answers = await Promise.all(
    (["A", "AAAA"] as const).map((type) => resolveAddresses(hostname, type, fetcher)),
  );
  const addresses = answers.flat();
  return addresses.length > 0 &&
    addresses.every((address) => typeof address === "string" && isGlobalUnicastIp(address))
    ? "public"
    : "non_public";
}

function concat(...parts: Uint8Array[]) {
  const output = new Uint8Array(parts.reduce((size, part) => size + part.byteLength, 0));
  let offset = 0;
  for (const part of parts) {
    output.set(part, offset);
    offset += part.byteLength;
  }
  return output;
}

function buffer(value: Uint8Array): ArrayBuffer {
  return value.buffer.slice(value.byteOffset, value.byteOffset + value.byteLength) as ArrayBuffer;
}

async function ownershipKey(credentialSecret: string) {
  const encoder = new TextEncoder();
  const digest = await crypto.subtle.digest(
    "SHA-256",
    buffer(concat(encoder.encode(OWNERSHIP_KEY_LABEL), base64url.decode(credentialSecret))),
  );
  return crypto.subtle.importKey("raw", digest, { name: "HMAC", hash: "SHA-256" }, false, [
    "verify",
  ]);
}

export function ownershipMessage(edgeId: string, hostname: string, port: number, nonce: string) {
  return new TextEncoder().encode(
    `${OWNERSHIP_PROOF_LABEL}${edgeId}\0${hostname}\0${port}\0${nonce}`,
  );
}

/** Constant-time check of the edge's HMAC proof over this challenge. */
export async function verifyOwnershipProof(
  credentialSecret: string,
  message: Uint8Array,
  proof: string,
): Promise<boolean> {
  if (!/^[A-Za-z0-9_-]{43}$/.test(proof)) return false;
  let signature: Uint8Array;
  try {
    signature = base64url.decode(proof);
  } catch {
    return false;
  }
  if (signature.byteLength !== 32 || base64url.encode(signature) !== proof) return false;
  return crypto.subtle.verify(
    "HMAC",
    await ownershipKey(credentialSecret),
    buffer(signature),
    buffer(message),
  );
}

export type OwnershipChallenge = {
  edgeId: string;
  hostname: string;
  port: number;
  credentialSecret: string;
};

/** Asks the endpoint to prove it holds this edge's service credential over WebPKI HTTPS. */
export async function verifyEdgeOwnership(
  challenge: OwnershipChallenge,
  signingKey: string,
  fetcher: HttpFetcher,
  randomBytes: (length: number) => Uint8Array = (length) =>
    crypto.getRandomValues(new Uint8Array(length)),
): Promise<boolean> {
  const { edgeId, hostname, port, credentialSecret } = challenge;
  if (!isValidEdgeHost(hostname) || !isEdgePort(port)) return false;
  const bytes = randomBytes(32);
  if (bytes.length !== 32) throw new Error("nonce generator returned the wrong length");
  const nonce = base64url.encode(bytes);
  const token = await signEdgeControlToken(await capabilitySigningKey(signingKey), {
    purpose: "ownership",
    edgeId,
    nonce,
    hostname,
    port,
  });
  try {
    const response = await fetcher(
      `https://${edgeAuthority(hostname, port)}/__pontia/verify-ownership`,
      {
        method: "GET",
        redirect: "manual",
        signal: AbortSignal.timeout(PROBE_TIMEOUT_MS),
        headers: { Authorization: `Bearer ${token}`, Accept: "text/plain" },
      },
    );
    if (response.status !== 200) {
      await response.body?.cancel();
      return false;
    }
    const proof = await boundedText(response, MAX_PROBE_BYTES);
    return await verifyOwnershipProof(
      credentialSecret,
      ownershipMessage(edgeId, hostname, port, nonce),
      proof,
    );
  } catch {
    return false;
  }
}

async function boundedText(response: Response, maximum: number) {
  const declared = response.headers.get("content-length");
  if (declared !== null && Number(declared) > maximum) throw new Error("response too large");
  if (!response.body) return "";
  const reader = response.body.getReader();
  const chunks: Uint8Array[] = [];
  let size = 0;
  while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.byteLength;
    if (size > maximum) {
      await reader.cancel();
      throw new Error("response too large");
    }
    chunks.push(value);
  }
  const bytes = new Uint8Array(size);
  let offset = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return new TextDecoder().decode(bytes);
}

export async function probeEdgeHealth(
  identity: EdgeNetworkIdentity,
  signingKey: CryptoKey,
  fetcher: HttpFetcher,
): Promise<EdgeHealth> {
  const origin = edgeApiOrigin(identity.tunnelUrl);
  if (!origin) return { status: "unreachable" };
  const token = await signEdgeControlToken(signingKey, {
    purpose: "version",
    edgeId: identity.id,
  });
  try {
    const response = await fetcher(`${origin}/__pontia/version`, {
      method: "POST",
      redirect: "manual",
      signal: AbortSignal.timeout(PROBE_TIMEOUT_MS),
      headers: { Authorization: `Bearer ${token}`, Accept: "text/plain" },
    });
    if (
      response.status !== 200 ||
      (await boundedText(response, MAX_PROBE_BYTES)) !== HEALTH_RESPONSE
    ) {
      return { status: "unreachable" };
    }
    const nonce = response.headers.get("Pontia-Update-Nonce");
    const version = response.headers.get("Pontia-Edge-Version");
    return {
      status: "healthy",
      ...(nonce &&
      /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(nonce)
        ? { updateNonce: nonce }
        : {}),
      version: version && version.length <= 128 && RELEASE_VERSION.test(version) ? version : null,
    };
  } catch {
    return { status: "unreachable" };
  }
}
