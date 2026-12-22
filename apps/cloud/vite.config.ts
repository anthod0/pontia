import tailwindcss from "@tailwindcss/vite";
import { sveltekit } from "@sveltejs/kit/vite";
import { fileURLToPath } from "node:url";
import { defineConfig, searchForWorkspaceRoot } from "vite";
import { mdsvex } from "mdsvex";
import rehypeSlug from "rehype-slug";
import { paraglideVitePlugin } from "@inlang/paraglide-js";
import { generateLlms } from "./scripts/generate-llms";
import { localeInfo } from "./src/lib/locales";
import { rehypeLocalizeLinks } from "./scripts/rehype-localize-links";
import { rehypeTableScroll } from "./scripts/rehype-table-scroll";
import { localeAdapter } from "./scripts/locale-adapter";

export default defineConfig({
  server: {
    allowedHosts: [".pontia.run"],
    fs: { allow: [searchForWorkspaceRoot(process.cwd()), "../../assets"] },
  },
  plugins: [
    {
      name: "generate-llms",
      apply: "build",
      async config() {
        await generateLlms();
      },
    },
    paraglideVitePlugin({ project: "./project.inlang" }),
    tailwindcss(),
    sveltekit({
      csp: { directives: { "script-src": ["self", "https://static.cloudflareinsights.com"] } },
      alias: { $assets: "../../assets" },
      extensions: [".svelte", ".svx"],
      preprocess: [
        {
          markup({ content, filename }) {
            if (!filename?.replaceAll("\\", "/").includes("/src/content/docs/")) return;
            const head = content.match(/<svelte:head>([\s\S]*?)<\/svelte:head>/)?.[1];
            const title = head?.match(/<title>([^<]+)<\/title>/)?.[1];
            const description = head?.match(/<meta\s+name="description"\s+content="([^"]+)"/)?.[1];
            if (!title || !description)
              throw new Error(`Missing documentation metadata: ${filename}`);
            const tags = `
              <meta property="og:title" content="${title.replaceAll('"', "&quot;")}" />
              <meta property="og:description" content="${description}" />
              <meta name="twitter:title" content="${title.replaceAll('"', "&quot;")}" />
              <meta name="twitter:description" content="${description}" />
            `;
            return { code: content.replace("</svelte:head>", () => tags + "</svelte:head>") };
          },
        },
        mdsvex({
          extensions: [".svx"],
          // Applies to `.svx` files under a `blog` directory; docs pages have no layout.
          layout: {
            blog: fileURLToPath(new URL("./src/lib/components/BlogPost.svelte", import.meta.url)),
          },
          layoutPropForwarding: "runes",
          highlight: { alias: { sh: "bash" } },
          rehypePlugins: [rehypeSlug, rehypeTableScroll, rehypeLocalizeLinks],
        }),
      ],
      compilerOptions: {
        // Force runes mode for the project, except for libraries. Can be removed in svelte 6.
        runes: ({ filename }) =>
          filename.split(/[/\\]/).includes("node_modules") ? undefined : true,
      },
      adapter: localeAdapter(),
      // Localized pages are found by crawling from each locale's home page.
      prerender: {
        entries: ["*", ...Object.values(localeInfo).map(({ prefix }) => `/${prefix}` as const)],
      },
    }),
  ],
});
