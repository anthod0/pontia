<script lang="ts">
  import "$lib/styles/article.css";
  import { formatDate } from "$lib/blog";
  import LocaleLinks from "$lib/components/LocaleLinks.svelte";
  import SiteHeader from "$lib/components/SiteHeader.svelte";
  import SiteFooter from "$lib/components/SiteFooter.svelte";
  import { Badge } from "$lib/components/ui/badge";
  import { m } from "$lib/paraglide/messages";
  import { localizeHref } from "$lib/paraglide/runtime";
  import { siteOrigin } from "$lib/site";
  import LinkSimpleIcon from "phosphor-svelte/lib/LinkSimpleIcon";

  let { data } = $props();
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
  <meta property="og:url" content={siteOrigin + localizeHref("/changelog")} />
  <meta property="og:image" content={siteOrigin + "/og.png"} />
  <meta name="twitter:card" content="summary_large_image" />
</svelte:head>

<LocaleLinks />
<a class="skip-link" href="#changelog">{m.skip_to_content()}</a>
<SiteHeader showGetStarted />

<main id="changelog" class="page-width">
  <header>
    <h1 class="article-title">{m.changelog_heading()}</h1>
    <p>{description}</p>
  </header>
  {#each data.releases as release (release.version)}
    <section id={'v' + release.version}>
      <div class="stamp">
        <h2>
          <Badge href={'#v' + release.version} variant="outline" class="h-auto gap-2 bg-background px-3 py-1 font-mono text-base">
            v{release.version}<LinkSimpleIcon aria-hidden="true" />
          </Badge>
        </h2>
        <time datetime={release.date}>{formatDate(release.date)}</time>
      </div>
      <div class="article-content" lang="en">
        {@html release.html}
      </div>
    </section>
  {/each}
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
