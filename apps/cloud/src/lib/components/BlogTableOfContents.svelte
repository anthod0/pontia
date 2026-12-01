<script lang="ts">
  import { m } from "$lib/paraglide/messages";
  import CaretDownIcon from "phosphor-svelte/lib/CaretDownIcon";
  import { onMount } from "svelte";

  let { articleId, variant }: { articleId: string; variant: "inline" | "rail" } = $props();

  let headings = $state<{ id: string; title: string }[]>([]);
  let activeHeading = $state("");
  let open = $state(false);

  onMount(() => {
    const article = document.getElementById(articleId)!;
    const elements = [...article.querySelectorAll<HTMLElement>("h2[id]")];
    headings = elements.map((heading) => ({
      id: heading.id,
      title: heading.textContent?.trim() ?? "",
    }));
    if (variant !== "rail") return;

    function updateActiveHeading() {
      activeHeading =
        elements.findLast((heading) => heading.getBoundingClientRect().top <= 140)?.id ??
        elements[0]?.id ??
        "";
    }

    updateActiveHeading();
    window.addEventListener("scroll", updateActiveHeading, { passive: true });
    return () => window.removeEventListener("scroll", updateActiveHeading);
  });
</script>

{#if headings.length >= 3}
  {#if variant === "inline"}
    <details class="inline-toc" bind:open>
      <summary>
        <span>{m.docs_contents()}</span>
        <small>{m.blog_toc_sections({ count: headings.length })}</small>
        <CaretDownIcon size={14} />
      </summary>
      <nav aria-label={m.docs_contents()}>
        {#each headings as heading (heading.id)}
          <a href={`#${heading.id}`} onclick={() => (open = false)}>{heading.title}</a>
        {/each}
      </nav>
    </details>
  {:else}
    <nav class="rail-toc" aria-label={m.docs_contents()}>
      <span>{m.docs_contents()}</span>
      <div>
        {#each headings as heading (heading.id)}
          <a
            href={`#${heading.id}`}
            aria-current={activeHeading === heading.id ? "location" : undefined}>{heading.title}</a
          >
        {/each}
      </div>
    </nav>
  {/if}
{/if}

<style>
  .inline-toc {
    display: none;
  }
  .rail-toc {
    min-height: 0;
    overflow-y: auto;
  }
  .rail-toc > span {
    display: block;
    margin-bottom: 12px;
    color: var(--heading);
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.09em;
    text-transform: uppercase;
  }
  .rail-toc > div {
    display: grid;
    border-left: 1px solid var(--border);
  }
  .rail-toc a {
    margin-left: -1px;
    border-left: 1px solid transparent;
    padding: 5px 0 5px 16px;
    color: var(--muted-foreground);
    font-size: 13px;
    line-height: 1.4;
  }
  .rail-toc a:hover,
  .rail-toc a[aria-current="location"] {
    border-left-color: var(--primary);
    color: var(--primary);
  }

  @media (max-width: 1119px) {
    .inline-toc {
      display: block;
      margin-top: 16px;
      border-block: 1px solid var(--border);
    }
    .inline-toc summary {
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
    .inline-toc summary::-webkit-details-marker {
      display: none;
    }
    .inline-toc summary small {
      color: var(--muted-foreground);
      font-size: 12px;
      font-weight: 400;
    }
    .inline-toc summary :global(svg) {
      margin-left: auto;
      transition: transform 0.15s;
    }
    .inline-toc[open] summary :global(svg) {
      transform: rotate(180deg);
    }
    .inline-toc nav {
      display: grid;
      margin-bottom: 10px;
      border-left: 1px solid var(--border);
    }
    .inline-toc nav a {
      padding: 7px 16px;
      color: var(--muted-foreground);
      font-size: 13.5px;
      line-height: 1.45;
      text-decoration: none;
    }
    .inline-toc nav a:hover {
      color: var(--primary);
    }
  }
</style>
