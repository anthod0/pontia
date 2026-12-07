<script lang="ts">
  import { blogPagePath } from "$lib/blog-listing";
  import { m } from "$lib/paraglide/messages";
  import { localizeHref } from "$lib/paraglide/runtime";
  import ArrowLeftIcon from "phosphor-svelte/lib/ArrowLeftIcon";
  import ArrowRightIcon from "phosphor-svelte/lib/ArrowRightIcon";

  let { page, pageCount, start, end, total }: {
    page: number; pageCount: number; start: number; end: number; total: number;
  } = $props();
</script>

<nav class="pager" aria-label={m.blog_pagination()}>
  <span class="range">{m.blog_range({ start, end, total })}</span>
  <div class="pages">
    {#snippet newer()}<ArrowLeftIcon size={13} />{m.blog_newer()}{/snippet}
    {#snippet older()}{m.blog_older()}<ArrowRightIcon size={13} />{/snippet}
    {#if page > 1}
      <a class="step" rel="prev" href={localizeHref(blogPagePath(page - 1))}>{@render newer()}</a>
    {:else}
      <span class="step" aria-disabled="true">{@render newer()}</span>
    {/if}
    <i class="sep"></i>
    {#each Array(pageCount) as _, index (index)}
      {#if index + 1 === page}
        <span class="num" aria-current="page">{page}</span>
      {:else}
        <a class="num" href={localizeHref(blogPagePath(index + 1))}>{index + 1}</a>
      {/if}
    {/each}
    <i class="sep"></i>
    {#if page < pageCount}
      <a class="step" rel="next" href={localizeHref(blogPagePath(page + 1))}>{@render older()}</a>
    {:else}
      <span class="step" aria-disabled="true">{@render older()}</span>
    {/if}
  </div>
</nav>

<style>
.pager {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  margin-top: 32px;
}
.range { color: var(--muted-foreground); font-size: 12.5px; }

.pages { display: flex; align-items: center; gap: 4px; }
.pages a,
.pages span {
  display: inline-flex;
  min-width: 34px;
  height: 34px;
  align-items: center;
  justify-content: center;
  gap: 6px;
  border: 1px solid transparent;
  border-radius: 4px;
  color: var(--muted-foreground);
  font-size: 13px;
  transition: background 0.15s, color 0.15s, border-color 0.15s;
}
.pages .num { font-family: var(--font-mono); font-size: 12.5px; }
.pages .step { padding-inline: 10px; color: var(--foreground); }
.pages a:hover { background: var(--muted); color: var(--primary); }
.pages [aria-current="page"] {
  border-color: var(--border-strong);
  background: var(--surface);
  color: var(--heading);
}
.pages [aria-disabled="true"] { color: var(--inactive); opacity: 0.5; }
.pages .sep { display: block; width: 1px; min-width: 0; height: 16px; margin-inline: 6px; background: var(--border); }

@media (max-width: 760px) {
  .pager { flex-direction: column-reverse; align-items: stretch; gap: 14px; }
  .range { text-align: center; }
  .pages { justify-content: space-between; }
  .pages .step { min-width: 0; }
  .pages .sep { display: none; }
}
</style>
