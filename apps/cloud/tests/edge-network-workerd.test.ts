import { expect, test } from "bun:test";
import { mkdtempDisposable } from "node:fs/promises";
import type { IncomingMessage, ServerResponse } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Miniflare } from "miniflare";

test("workerd accepts a 200 DoH answer and rejects a redirect without following it", async () => {
  await using root = await mkdtempDisposable(join(tmpdir(), "pontia-edge-network-"));
  const bundle = await Bun.build({
    entrypoints: [new URL("../src/lib/server/edge-network.ts", import.meta.url).pathname],
    target: "browser",
  });
  const requests: string[] = [];
  const runtime = new Miniflare({
    resourcePersistencePath: join(root.path, "storage"),
    resourceTmpPath: join(root.path, "tmp"),
    workers: [
      {
        config: {
          type: "worker",
          name: "edge-network-test",
          compatibilityDate: "2026-08-11",
          manifest: {
            mainModule: "index.js",
            modulesRoot: root.path,
            modules: {
              "edge-network.js": { type: "esm", contents: await bundle.outputs[0].text() },
              "index.js": {
                type: "esm",
                contents: `
              import { resolvesToPublicAddresses } from "./edge-network.js";
              export default {
                async fetch(request) {
                  try {
                    return new Response(await resolvesToPublicAddresses(new URL(request.url).pathname.slice(1), fetch));
                  } catch (error) {
                    return new Response(error.message, { status: 502 });
                  }
                }
              };
            `,
              },
            },
          },
        },
        dev: {
          outboundService: {
            type: "node-handler",
            handler(req: IncomingMessage, res: ServerResponse) {
              const url = new URL(req.url!, "https://cloudflare-dns.com");
              requests.push(url.pathname);
              if (url.searchParams.get("name") === "redirect.example.com") {
                res.writeHead(302, { Location: "https://cloudflare-dns.com/redirected" }).end();
                return;
              }
              res.end(JSON.stringify({ Status: 0, Answer: [{ type: 1, data: "8.8.8.8" }] }));
            },
          },
        },
      },
    ],
  });
  try {
    const success = await runtime.dispatchFetch("http://worker/public.example.com");
    expect(success.status).toBe(200);
    expect(await success.text()).toBe("public");
    const redirect = await runtime.dispatchFetch("http://worker/redirect.example.com");
    expect(redirect.status).toBe(502);
    expect(await redirect.text()).toBe("DNS-over-HTTPS lookup failed");
    expect(requests).not.toContain("/redirected");
  } finally {
    await runtime.dispose();
  }
});
