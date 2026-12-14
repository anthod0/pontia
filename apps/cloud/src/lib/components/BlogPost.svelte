<script lang="ts">
  import { page } from "$app/state";
  import { addCodeCopyButtons } from "$lib/code-copy";
  import { blogRailCta, formatDate, type BlogPostMetadata } from "$lib/blog";
  import LocaleLinks from "$lib/components/LocaleLinks.svelte";
  import BlogTableOfContents from "$lib/components/BlogTableOfContents.svelte";
  import SiteFooter from "$lib/components/SiteFooter.svelte";
  import SiteHeader from "$lib/components/SiteHeader.svelte";
  import { m } from "$lib/paraglide/messages";
  import { getLocale, localizeHref } from "$lib/paraglide/runtime";
  import { author, serializeJsonLd, siteOrigin } from "$lib/site";
  import "$lib/styles/article.css";
  import ArrowLeftIcon from "phosphor-svelte/lib/ArrowLeftIcon";
  import ArrowRightIcon from "phosphor-svelte/lib/ArrowRightIcon";
  import GithubLogoIcon from "phosphor-svelte/lib/GithubLogoIcon";
  import { onMount, type Snippet } from "svelte";

  let { title, description, published, updated, cta, children }: BlogPostMetadata & {
    children: Snippet;
  } = $props();

  const rail = $derived(blogRailCta(cta));
  const url = $derived(`${siteOrigin}${page.url.pathname}`);
  const image = `${siteOrigin}/og.png`;
  const pontia = { "@type": "Organization", name: "Pontia", url: `${siteOrigin}/` };
  const structuredData = $derived({
    "@context": "https://schema.org",
    "@type": "Article",
    headline: title,
    inLanguage: getLocale(),
    description,
    datePublished: published,
    dateModified: updated ?? published,
    image,
    url,
    mainEntityOfPage: url,
    author,
    publisher: { ...pontia, logo: { "@type": "ImageObject", url: `${siteOrigin}/logo.svg` } },
  });

  let article: HTMLElement;
  onMount(() => {
    addCodeCopyButtons(article, "blog_code");
    for (const link of article.querySelectorAll<HTMLAnchorElement>("a")) {
      link.dataset.analyticsPlacement = "blog_body";
    }
  });
</script>

<svelte:head>
  <title>{title}</title>
  <meta name="description" content={description} />
  <meta property="og:site_name" content="Pontia" />
  <meta property="og:title" content={title} />
  <meta property="og:description" content={description} />
  <meta property="og:type" content="article" />
  <meta property="og:url" content={url} />
  <meta property="og:image" content={image} />
  <meta property="og:image:width" content="1200" />
  <meta property="og:image:height" content="630" />
  <meta property="article:published_time" content={published} />
  <meta property="article:modified_time" content={updated ?? published} />
  <meta name="twitter:card" content="summary_large_image" />
  <meta name="twitter:creator" content="@anthod0" />
  <meta name="twitter:title" content={title} />
  <meta name="twitter:description" content={description} />
  <meta name="twitter:image" content={image} />
  {@html `<script type="application/ld+json">${serializeJsonLd(structuredData)}</script>`}
</svelte:head>

<LocaleLinks />

<a class="skip-link" href="#post">{m.skip_to_content()}</a>

<SiteHeader showGetStarted opaque />

<main id="post" class="post page-width">
  <div class="post-column">
    <a class="back" href={localizeHref("/blog")}
      ><ArrowLeftIcon size={14} />{m.nav_blog()}</a
    >
    <article id="blog-article" class="article-content" bind:this={article}>
      <header>
        <h1>{title}</h1>
        <p class="dates">
          <time datetime={published}>{formatDate(published)}</time>
          {#if updated}
            <span>· <time datetime={updated}>{m.blog_updated({ date: formatDate(updated) })}</time></span>
          {/if}
        </p>
        <BlogTableOfContents articleId="blog-article" variant="inline" />
      </header>
      {@render children()}
    </article>
  </div>

  <aside class="rail">
    <BlogTableOfContents articleId="blog-article" variant="rail" />
    <section class="rail-card">
      <div class="rail-brand"><img src="/logo.svg" alt="" /><span>Pontia</span></div>
      <h2>{rail.title}</h2>
      <p>{rail.text}</p>
      <a
        class="button"
        href={rail.href}
        data-analytics-event="get_started_clicked"
        data-analytics-placement="blog_rail"
        >{rail.action}<ArrowRightIcon size={13} /></a
      >
      <a
        class="button button-secondary"
        href="https://github.com/anthod0/pontia"
        target="_blank"
        rel="noopener noreferrer"
        ><GithubLogoIcon size={16} weight="fill" aria-hidden="true" />{m.blog_rail_github()}</a
      >
    </section>
  </aside>
</main>

<SiteFooter />

<style>
  .post {
    display: grid;
    max-width: 1024px;
    grid-template-columns: minmax(0, 720px) 248px;
    justify-content: space-between;
    gap: 56px;
    padding-block: 56px 96px;
  }
  .post-column {
    min-width: 0;
  }
  .back {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-bottom: 28px;
    color: var(--muted-foreground);
    font-size: 13px;
  }
  .back:hover {
    color: var(--primary);
  }
  header {
    margin-bottom: 32px;
  }
  .article-content .dates {
    margin: 0;
    color: var(--muted-foreground);
    font: 12px var(--font-mono);
  }
  .article-content :global(h2) {
    scroll-margin-top: 84px;
  }
  .rail {
    position: sticky;
    top: 92px;
    display: flex;
    max-height: calc(100vh - 124px);
    flex-direction: column;
    align-self: start;
    gap: 28px;
    margin-top: 52px;
  }
  .rail-card {
    flex: none;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--surface);
    padding: 16px;
  }
  .rail-brand {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--heading);
    font-size: 13px;
    font-weight: 600;
  }
  .rail-brand img {
    width: 22px;
    height: 22px;
  }
  .rail-card h2 {
    margin-top: 12px;
    font-size: 14px;
    font-weight: 500;
    line-height: 1.45;
  }
  .rail-card p {
    margin-top: 8px;
    color: var(--muted-foreground);
    font-size: 12.5px;
    line-height: 1.55;
  }
  .rail-card .button {
    width: 100%;
    min-height: 36px;
    margin-top: 14px;
    padding: 7px 10px;
    font-size: 13px;
  }

  .rail-card .button-secondary {
    margin-top: 8px;
  }

  @media (max-width: 1119px) {
    .post {
      display: block;
      max-width: 720px;
    }
    .rail {
      display: none;
    }
  }

  @media (max-width: 760px) {
    .post {
      padding-block: 32px 64px;
    }
  }
  @media (max-width: 600px) {
    .article-content :global(h2) {
      scroll-margin-top: 72px;
    }
  }
</style>
