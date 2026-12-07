<script lang="ts">
  import "$lib/styles/article.css";
  import { formatDate } from "$lib/blog";
  import LocaleLinks from "$lib/components/LocaleLinks.svelte";
  import SiteHeader from "$lib/components/SiteHeader.svelte";
  import SiteFooter from "$lib/components/SiteFooter.svelte";
  import { m } from "$lib/paraglide/messages";
  import { localizeHref } from "$lib/paraglide/runtime";
  import { siteOrigin } from "$lib/site";
  import LinkSimpleIcon from "phosphor-svelte/lib/LinkSimpleIcon";

  import { afterNavigate, goto } from "$app/navigation";
  import { changelogPath } from "$lib/changelog-pagination";
  import ListingPagination from "$lib/components/ListingPagination.svelte";
  import type { PageProps } from "./$types";

  let { data }: PageProps = $props();
  afterNavigate(({ to }) => {
    const hash = to?.url.hash;
    if (!hash?.startsWith("#v")) return;
    const page = data.versionPages[hash.slice(2)];
    if (typeof page === "number" && page !== data.page) {
      void goto(localizeHref(changelogPath(page)) + hash, { replaceState: true });
    }
  });
  const title = `${m.changelog_heading()} · Pontia`;
  const description = m.changelog_description();
</script>

<svelte:head>
  <title>{title}</title>
  <meta name="description" content={description} />
  <meta property="og:site_name" content="Pontia" />
  <meta property="og:title" content={title} />
  <meta property="og:description" content={description} />
  <meta property="og:type" content="website" />
  <meta property="og:url" content={siteOrigin + localizeHref(changelogPath(data.page))} />
  <meta property="og:image" content={siteOrigin + "/og.png"} />
  <meta name="twitter:card" content="summary_large_image" />
</svelte:head>

<LocaleLinks />
<a class="skip-link" href="#changelog">{m.skip_to_content()}</a>
<SiteHeader showGetStarted />

{#snippet pager()}
  {#if data.pageCount > 1}
    <ListingPagination page={data.page} pageCount={data.pageCount} pagePath={changelogPath}
      range={m.changelog_range(data)} newerLabel={m.changelog_newer()} olderLabel={m.changelog_older()} />
  {/if}
{/snippet}

<main id="changelog" class="page-width">
  <header>
    <h1 class="article-title">{m.changelog_heading()}</h1>
    <p>{description}</p>
    {@render pager()}
  </header>
  {#each data.releases as release (release.version)}
    <section id={'v' + release.version}>
      <div class="stamp">
        <h2>
          <a href={'#v' + release.version} class="inline-flex items-center gap-2 font-mono text-base font-medium text-foreground underline-offset-4 hover:underline">
            v{release.version}<LinkSimpleIcon size={12} aria-hidden="true" />
          </a>
        </h2>
        <time datetime={release.date}>{formatDate(release.date)}</time>
      </div>
      <div class="article-content" lang="en">
        {@html release.html}
      </div>
    </section>
  {/each}
  {@render pager()}
</main>

<SiteFooter />

<style>
  main { max-width: 900px; padding-block: 64px 96px; }
  header { margin-bottom: 42px; }
  header p { color: var(--muted-foreground); line-height: 1.7; }
  section {
    display: grid;
    grid-template-columns: 172px minmax(0, 1fr);
    gap: 24px;
    padding-block: 32px;
    border-top: 1px solid var(--border);
    scroll-margin-top: 76px;
  }
  .stamp { display: flex; flex-direction: column; align-items: start; gap: 9px; }
  time { color: var(--muted-foreground); font: 12px var(--font-mono); }
  .article-content { border-left: 2px solid var(--border); padding-left: 28px; overflow-wrap: anywhere; }
  section:first-of-type .article-content { border-color: var(--primary); }
  .article-content :global(h3:first-child), .article-content :global(p:first-child) { margin-top: 0; }
  .article-content :global(:last-child) { margin-bottom: 0; }
  .article-content :global(ul) { list-style: disc; padding-left: 20px; }
  .article-content :global(li::marker) { color: var(--primary); }
  @media (max-width: 680px) {
    main { padding-block: 32px 64px; }
    header { margin-bottom: 28px; }
    section { grid-template-columns: minmax(0, 1fr); gap: 20px; padding-block: 24px; }
    .stamp { flex-direction: row; align-items: center; gap: 14px; }
    .article-content { padding-left: 18px; }
  }
</style>
