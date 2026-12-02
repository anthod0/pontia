import { expect, test } from "bun:test";
import { secureResponse } from "../src/lib/server/security-headers";

test.each([200, 302, 404])("secures HTTPS responses including status %i", (status) => {
  const response = secureResponse(
    new Request("https://pontia.dev/device"),
    new Response(null, { status }),
  );
  expect(response.status).toBe(status);
  expect(response.headers.get("content-security-policy")).toContain("frame-ancestors 'none'");
  expect(response.headers.get("x-frame-options")).toBe("DENY");
  expect(response.headers.get("x-content-type-options")).toBe("nosniff");
  expect(response.headers.get("referrer-policy")).toBe("strict-origin");
  expect(response.headers.get("strict-transport-security")).toBe(
    "max-age=31536000; includeSubDomains",
  );
  expect(response.headers.get("permissions-policy")).toContain("camera=()");
});

test("allows development responses to be embedded", () => {
  const response = secureResponse(new Request("http://localhost:5173/device"), new Response(null), {
    allowEmbedding: true,
  });

  expect(response.headers.get("content-security-policy")).not.toContain("frame-ancestors");
  expect(response.headers.get("x-frame-options")).toBeNull();
  expect(response.headers.get("x-content-type-options")).toBe("nosniff");
});

test("allows the production analytics endpoints", () => {
  const response = secureResponse(
    new Request("https://pontia.dev"),
    new Response(null, { status: 200 }),
  );
  const directives = Object.fromEntries(
    response.headers
      .get("content-security-policy")!
      .split(";")
      .map((directive) => directive.trim().split(" "))
      .map(([name, ...sources]) => [name, sources]),
  );

  expect(directives["script-src"]).toEqual([
    "'self'",
    "'unsafe-inline'",
    "https://static.cloudflareinsights.com",
  ]);
  expect(directives["connect-src"]).toEqual([
    "'self'",
    "wss:",
    "https://b.pontia.dev",
    "https://cloudflareinsights.com",
  ]);
});

test("preserves the SvelteKit script policy and skips HSTS on HTTP", () => {
  const headers = { "content-security-policy": "script-src 'self' 'nonce-page'" };
  const response = secureResponse(new Request("http://localhost"), new Response(null, { headers }));
  expect(response.headers.get("content-security-policy")).toContain(
    "script-src 'self' 'nonce-page'",
  );
  expect(response.headers.get("strict-transport-security")).toBeNull();
});
