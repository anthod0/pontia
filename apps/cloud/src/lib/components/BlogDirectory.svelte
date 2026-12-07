<script lang="ts">
  import type { blogListing } from "$lib/blog-listing";
  import { m } from "$lib/paraglide/messages";
  import { localizeHref } from "$lib/paraglide/runtime";
  import CaretDownIcon from "phosphor-svelte/lib/CaretDownIcon";

  let { variant, months, total, visible, active }: {
    variant: "rail" | "inline";
    months: ReturnType<typeof blogListing>["months"];
    total: number;
    visible: Set<string>;
    active?: string;
  } = $props();
  let viewportHeight = $state(0);
  let contentHeight = $state(0);
  let scrollTop = $state(0);
</script>

{#snippet directory()}
  {#each months as group (group.month)}
    <section class="month">
      <h3><span>{group.label}</span><span>{group.posts.length}</span></h3>
      <div>
        {#each group.posts as post (post.slug)}
          <a href={localizeHref(`/blog/${post.slug}`)} title={post.title}
            class:here={visible.has(post.slug)} aria-current={active === post.slug ? "location" : undefined}>
            <span>{post.title}</span>
          </a>
        {/each}
      </div>
    </section>
  {/each}
{/snippet}

{#if variant === "inline"}
  <details class="inline">
    <summary><span>{m.docs_contents()}</span><small>· {m.blog_post_count({count: total})}</small><CaretDownIcon size={14}/></summary>
    <nav aria-label={m.docs_contents()}>{@render directory()}</nav>
  </details>
{:else}
  <nav class="rail" aria-label={m.docs_contents()} bind:clientHeight={viewportHeight}
    onscroll={(event) => scrollTop = event.currentTarget.scrollTop}
    class:fade={contentHeight - scrollTop > viewportHeight + 1}>
    <div bind:clientHeight={contentHeight}>
      <div class="directory-head"><span>{m.docs_contents()}</span><small>{m.blog_post_count({count: total})}</small></div>
      {@render directory()}
    </div>
  </nav>
{/if}

<style>
.rail { max-height: calc(100vh - 124px); min-height: 0; overflow-y: auto; padding-right: 4px; }
.directory-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  margin-bottom: 14px;
}
.directory-head > span {
  color: var(--heading);
  font-size: 10px;
  font-weight: 600;
  letter-spacing: 0.09em;
  text-transform: uppercase;
}
.directory-head small { color: var(--muted-foreground); font-size: 11.5px; }
.month + .month { margin-top: 18px; }
.month h3 {
  display: flex;
  justify-content: space-between;
  margin-bottom: 6px;
  color: var(--muted-foreground);
  font-size: 11.5px;
  font-variant-numeric: tabular-nums;
}
.month > div { display: grid; border-left: 1px solid var(--border); }
.month a {
  display: block;
  margin-left: -1px;
  border-left: 1px solid transparent;
  padding: 5px 0 5px 16px;
  color: var(--muted-foreground);
  font-size: 13px;
  line-height: 1.4;
}
.month a > span {
  display: -webkit-box;
  overflow: hidden;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
  line-clamp: 2;
}

.month a.here { color: var(--foreground); }
.month a:hover,
.month a[aria-current="location"] { border-left-color: var(--primary); color: var(--primary); }
.rail.fade { mask-image: linear-gradient(to bottom, #000 calc(100% - 48px), transparent); }

.inline { display: none; }

@media (max-width: 1119px) {
  .inline { display: block; margin-top: 20px; border-block: 1px solid var(--border); }
  .inline summary {
    display: flex;
    min-height: 44px;
    align-items: center;
    gap: 8px;
    color: var(--heading);
    font-size: 13px;
    font-weight: 500;
    cursor: pointer;
    list-style: none;
  }
  .inline summary::-webkit-details-marker { display: none; }
  .inline summary small { color: var(--muted-foreground); font-size: 12px; font-weight: 400; }
  .inline summary :global(svg) { margin-left: auto; transition: transform 0.15s; }
  .inline[open] summary :global(svg) { transform: rotate(180deg); }
  .inline .month { margin-bottom: 14px; }
  .inline .month a { padding: 7px 16px; font-size: 13.5px; line-height: 1.45; }
}
</style>
