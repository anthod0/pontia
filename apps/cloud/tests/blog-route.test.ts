import { expect, test } from "bun:test";
import { mkdtempDisposable } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { mdsvex } from "mdsvex";
import { createServer } from "vite";

test("the numbered route loads the requested page in the URL locale and rejects invalid pages", async () => {
  await using cache = await mkdtempDisposable(join(tmpdir(), "pontia-blog-route-"));
  const server = await createServer({
    configFile: false,
    cacheDir: cache.path,
    plugins: [
      svelte({ configFile: false, extensions: [".svx"], preprocess: mdsvex({ highlight: false }) }),
    ],
    resolve: { alias: { $lib: fileURLToPath(new URL("../src/lib", import.meta.url)) } },
    server: { middlewareMode: true, hmr: false, watch: null },
  });
  try {
    const { load } = await server.ssrLoadModule("/src/routes/blog/page/[page]/+page.server.ts");
    const en = new URL("https://pontia.dev/blog/page/2");
    const ja = new URL("https://pontia.dev/ja/blog/page/2");
    const english = load({ url: en, params: { page: "2" } });
    const japanese = load({ url: ja, params: { page: "2" } });
    expect(english.start).toBe(7);
    expect(japanese.posts[0].slug).toBe(english.posts[0].slug);
    expect(japanese.posts[0].title).not.toBe(english.posts[0].title);
    expect(japanese.posts[0].cta.title).not.toBe(english.posts[0].cta.title);
    expect(japanese.posts[0].cta.href).toBe(english.posts[0].cta.href);
    expect(() => load({ url: en, params: { page: "1" } })).toThrow();
    expect(() => load({ url: en, params: { page: "99999" } })).toThrow();
  } finally {
    await server.close();
  }
}, 30_000);
