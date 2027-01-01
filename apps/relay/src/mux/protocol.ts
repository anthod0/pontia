export const protocol = "pontia-tunnel-mux-v1";
export const methods = ["", "GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"];

export enum Pool {
  E2e = 1,
  Webhook,
  PreviewHttp,
  PreviewWs,
}
export type Fields = [string, string][];

export function route(path: string, method: string) {
  if (path.length > 8192 || !method || !methods.includes(method)) return;
  if (method === "POST") {
    if (/^\/e2e\/v1\/(sessions|requests)$/.test(path)) return Pool.E2e;
    const id = /^\/webhook\/v1\/([a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12})$/.exec(path)?.[1];
    if (id && /[1-9a-f]/.test(id)) return Pool.Webhook;
  }
  const match =
    /^\/preview\/v1\/(http|ws)\/([1-9]\d{0,4})\/([a-zA-Z0-9._~!$&'()*+,;=:@/?%-]*)$/.exec(path);
  if (!match || Number(match[2]) > 65535 || /%(?![a-fA-F0-9]{2})/.test(path)) return;
  if (match[1] === "http") return Pool.PreviewHttp;
  if (method === "POST") return Pool.PreviewWs;
}
const hop = new Set(
  "connection keep-alive proxy-connection proxy-authenticate proxy-authorization te trailer trailers transfer-encoding upgrade".split(
    " ",
  ),
);
const sensitive = new Set(
  "http2-settings content-length expect cookie cookie2 set-cookie host forwarded x-real-ip true-client-ip via origin referer x-api-key api-key x-auth-token x-access-token x-webhook-secret x-gitlab-token x-original-url x-rewrite-url".split(
    " ",
  ),
);
const response = [
  "content-type",
  "cache-control",
  "etag",
  "last-modified",
  "content-disposition",
  "retry-after",
  "allow",
];

export function filter(fields: Fields, pool: Pool, reply = false, trusted = false): Fields {
  const blocked = new Set(
    fields.flatMap(([k, v]) =>
      k === "connection"
        ? v
            .toLowerCase()
            .split(",")
            .map((x) => x.trim())
        : [],
    ),
  );
  return fields.filter(([k]) => {
    if (pool === Pool.E2e || (pool === Pool.Webhook && reply))
      return (
        reply ? response : ["accept", "content-type", "idempotency-key", "last-event-id"]
      ).includes(k);
    if (hop.has(k) || blocked.has(k)) return false;
    if (pool === Pool.Webhook)
      return !sensitive.has(k) && !/^(x-forwarded-|cf-|x-pontia-|sec-|x-auth-request-)/.test(k);
    if (k.startsWith("x-pontia-"))
      return (
        trusted &&
        (reply
          ? k === "x-pontia-preview-error"
          : ["x-pontia-preview-host", "x-pontia-preview-token"].includes(k))
      );
    return (
      pool !== Pool.PreviewWs ||
      k === "sec-websocket-protocol" ||
      (!reply && ["cookie", "origin", "user-agent", "accept-language"].includes(k))
    );
  });
}

export function fits(fields: Fields, pool: Pool) {
  let total = 0;
  return (
    fields.length <= (pool === Pool.Webhook ? 64 : 128) &&
    fields.every(
      ([k, v]) =>
        k.length <= 256 &&
        v.length <= 8192 &&
        /^[a-z0-9!#$%&'*+.^_`|~-]+$/.test(k) &&
        /^[\t\x20-\x7e\x80-\xff]*$/.test(v) &&
        (total += 32 + k.length + v.length) <= 32768,
    )
  );
}
