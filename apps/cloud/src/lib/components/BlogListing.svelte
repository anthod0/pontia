<script lang="ts">
  import { capturePublicEvent } from "$lib/analytics";
  import { onMount } from "svelte";
  import "$lib/styles/article.css";
  import { siteOrigin } from "$lib/site";
  import SiteFooter from "$lib/components/SiteFooter.svelte";
  import SiteHeader from "$lib/components/SiteHeader.svelte";
  import LocaleLinks from "$lib/components/LocaleLinks.svelte";
  import BlogDirectory from "$lib/components/BlogDirectory.svelte";
  import ListingPagination from "$lib/components/ListingPagination.svelte";
  import { blogPagePath, type blogListing } from "$lib/blog-listing";
  import { formatDate } from "$lib/blog";
  import { m } from "$lib/paraglide/messages";
  import { localizeHref } from "$lib/paraglide/runtime";

  let { data }: { data: ReturnType<typeof blogListing> } = $props();
  let list: HTMLUListElement;
  let active = $state<string>();
  const visible = $derived(new Set(data.posts.map(post => post.slug)));

  function trackPost() {
    const items = Array.from(list.children);
    active = (items.findLast(item => item.getBoundingClientRect().top <= 140) ?? items[0])?.id;
  }
  onMount(trackPost);

  const url = $derived(`${siteOrigin}${localizeHref(blogPagePath(data.page))}`);
  const title = m.blog_title();
  const description = m.blog_description();
</script>

<svelte:window onscroll={trackPost} />

<svelte:head>
  <title>{title}</title>
  <meta name="description" content={description} />
  <meta property="og:site_name" content="Pontia" />
  <meta property="og:title" content={title} />
  <meta property="og:description" content={description} />
  <meta property="og:type" content="website" />
  <meta property="og:url" content={url} />
  <meta property="og:image" content={`${siteOrigin}/og.png`} />
  <meta property="og:image:width" content="1200" />
  <meta property="og:image:height" content="630" />
  <meta name="twitter:card" content="summary_large_image" />
  <meta name="twitter:creator" content="@anthod0" />
  <meta name="twitter:title" content={title} />
  <meta name="twitter:description" content={description} />
  <meta name="twitter:image" content={`${siteOrigin}/og.png`} />
</svelte:head>

<LocaleLinks />

<a class="skip-link" href="#blog">{m.skip_to_content()}</a>

<SiteHeader showGetStarted opaque />

<main id="blog" class="blog page-width">
  <div class="column">
    <h1 class="article-title">{m.blog_heading()}</h1>
    <p class="intro">{description}</p>
    <BlogDirectory variant="inline" months={data.months} total={data.total} {visible} active={active ?? data.posts[0]?.slug} />
    <ul bind:this={list}>
      {#each data.posts as post (post.slug)}
        <li id={post.slug}>
          <a href={localizeHref(`/blog/${post.slug}`)} onclick={() => void capturePublicEvent("blog_post_clicked", { slug: post.slug })}>
            <time datetime={post.published}>{formatDate(post.published)}</time>
            <h2>{post.title}</h2>
            <p>{post.description}</p>
          </a>
        </li>
      {/each}
    </ul>
    <ListingPagination page={data.page} pageCount={data.pageCount} pagePath={blogPagePath} range={m.blog_range(data)} newerLabel={m.blog_newer()} olderLabel={m.blog_older()} />
  </div>
  <aside>
    <BlogDirectory variant="rail" months={data.months} total={data.total} {visible} active={active ?? data.posts[0]?.slug} />
  </aside>
</main>

<SiteFooter />

<style>
  .column { min-width: 0; }
  .blog { display: grid; max-width: 1024px; grid-template-columns: minmax(0, 720px) 248px; gap: 56px; padding-block: 64px 96px; }
  .intro { margin-top: 16px; color: var(--muted-foreground); font-size: 15px; line-height: 1.75; }
  ul { margin: 40px 0 0; padding: 0; list-style: none; border-top: 1px solid var(--border); }
  li { border-bottom: 1px solid var(--border); }
  li a { display: grid; gap: 8px; padding-block: 28px; }
  time { color: var(--muted-foreground); font: 12px var(--font-mono); }
  h2 { font-weight: 500; font-size: 21px; line-height: 1.35; letter-spacing: -0.02em; }
  li a:hover h2 { color: var(--primary); }
  li p { color: var(--muted-foreground); font-size: 14px; line-height: 1.7; }
  aside { position: sticky; top: 92px; align-self: start; margin-top: 8px; }
  @media (max-width: 1119px) {
    .blog { display: block; max-width: 720px; }
    aside { display: none; }
    ul { margin-top: 0; border-top: 0; }
  }
  @media (max-width: 760px) {
    .blog { padding-block: 32px 64px; }
    h2 { font-size: 19px; }
  }
</style>
