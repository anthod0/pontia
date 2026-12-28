import { expect, test } from "bun:test";
import { mkdtempDisposable } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { createServer } from "vite";

test("Agent installation comes first and is selected when a prompt is available", async () => {
  await using cache = await mkdtempDisposable(join(tmpdir(), "pontia-install-tabs-"));
  const server = await createServer({
    configFile: false,
    cacheDir: cache.path,
    plugins: [svelte({ configFile: false })],
    resolve: { alias: { $lib: fileURLToPath(new URL("../src/lib", import.meta.url)) } },
    server: { middlewareMode: true, hmr: false, watch: null },
  });
  try {
    const { default: InstallTabs } = await server.ssrLoadModule(
      "/src/lib/components/InstallTabs.svelte",
    );
    const { render } = await server.ssrLoadModule("svelte/server");
    const label = "Installation method";
    const prompt = {
      tab: "Install with Agent",
      copy: "Copy prompt",
      show: "Show prompt",
      hint: "Paste here",
      text: "Install Pontia",
      hide: "Hide prompt",
    };
    const { body } = render(InstallTabs, { props: { label, prompt } });
    async function selectedTab(html: string) {
      const selected: string[] = [];
      await new HTMLRewriter()
        .on('[role="tab"][aria-selected="true"]', {
          text(chunk) {
            selected.push(chunk.text);
          },
        })
        .transform(new Response(html))
        .text();
      return selected.join("");
    }
    expect(await selectedTab(body)).toBe(prompt.tab);
    expect(body.indexOf(prompt.tab)).toBeLessThan(body.indexOf("macOS"));
    expect(body).toContain(prompt.copy);
    expect(body).toContain(prompt.show);
    expect(body).toContain(prompt.text);
    expect(body.indexOf(prompt.copy)).toBeLessThan(body.indexOf(prompt.show));
    expect(await selectedTab(render(InstallTabs, { props: { label } }).body)).toBe("npx");
  } finally {
    await server.close();
  }
}, 30_000);
