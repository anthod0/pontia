<script lang="ts">
  import { m } from "$lib/paraglide/messages";
  import { localizeHref } from "$lib/paraglide/runtime";
  import ArrowLeftIcon from "phosphor-svelte/lib/ArrowLeftIcon";
  import ArrowRightIcon from "phosphor-svelte/lib/ArrowRightIcon";

  let { page, pageCount, range, pagePath, newerLabel, olderLabel }: {
    page: number; pageCount: number; range: string; pagePath: (page: number) => string; newerLabel: string; olderLabel: string;
  } = $props();
  const numbers = $derived(Array.from({ length: pageCount }, (_, index) => index + 1)
    .filter(n => pageCount <= 7 || n === 1 || n === pageCount || Math.abs(n - page) <= 1));
</script>

<nav class="pager" aria-label={m.blog_pagination()}>
  <span class="range">{range}</span>
  <div class="pages">
    {#snippet newer()}<ArrowLeftIcon size={13} />{newerLabel}{/snippet}
    {#snippet older()}{olderLabel}<ArrowRightIcon size={13} />{/snippet}
    {#if page > 1}
      <a class="step" rel="prev" href={localizeHref(pagePath(page - 1))}>{@render newer()}</a>
    {:else}
      <span class="step" aria-disabled="true">{@render newer()}</span>
    {/if}
    <i class="sep"></i>
    {#each numbers as number, index (number)}
      {#if index > 0 && number - numbers[index - 1] > 1}
        <i class="ellipsis" aria-hidden="true">…</i>
      {/if}
      {#if number === page}
        <span class="num" aria-current="page">{page}</span>
      {:else}
        <a class="num" href={localizeHref(pagePath(number))}>{number}</a>
      {/if}
    {/each}
    <i class="sep"></i>
    {#if page < pageCount}
      <a class="step" rel="next" href={localizeHref(pagePath(page + 1))}>{@render older()}</a>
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
.ellipsis { color: var(--muted-foreground); font-style: normal; }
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
  .pages { justify-content: center; flex-wrap: wrap; }
  .pages .step { min-width: 0; }
  .pages .sep { display: none; }
}
</style>
