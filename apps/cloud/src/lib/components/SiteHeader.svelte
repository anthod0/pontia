<script lang="ts">
  import { afterNavigate } from "$app/navigation";
  import LanguageSwitcher from "$lib/components/LanguageSwitcher.svelte";
  import ThemeToggle from "$lib/components/ThemeToggle.svelte";
  import * as Collapsible from "$lib/components/ui/collapsible/index.js";
  import { capturePublicEvent } from "$lib/analytics";
  import { m } from "$lib/paraglide/messages";
  import { localizeHref } from "$lib/paraglide/runtime";
  import ListIcon from "phosphor-svelte/lib/ListIcon";
  import { onMount } from "svelte";

  let { showGetStarted = false, opaque = false }: { showGetStarted?: boolean; opaque?: boolean } = $props();

  let headerBar: HTMLElement;
  let menuButton = $state<HTMLButtonElement | null>(null);
  let isStuck = $state(false);
  let menuOpen = $state(false);

  function updateStuckState() {
    isStuck = window.scrollY > 8;
  }

  function handleWindowClick(event: MouseEvent) {
    if (menuOpen && event.target instanceof Node && !headerBar.contains(event.target)) {
      menuOpen = false;
    }
  }

  function handleKeydown(event: KeyboardEvent) {
    if (menuOpen && event.key === "Escape") {
      menuOpen = false;
      menuButton?.focus();
    }
  }

  afterNavigate(() => {
    menuOpen = false;
  });

  onMount(() => {
    updateStuckState();
    window.addEventListener("scroll", updateStuckState, { passive: true });
    return () => window.removeEventListener("scroll", updateStuckState);
  });
</script>

{#snippet getStartedLink()}
  <a
    class="button header-cta"
    href={localizeHref("/docs/getting-started")}
    data-analytics-event="get_started_clicked"
    data-analytics-placement="header">{m.get_started()}</a
  >
{/snippet}

<svelte:window onclick={handleWindowClick} onkeydown={handleKeydown} />

<div class="site-header-slot">
  <div class:opaque class:stuck={isStuck} class="site-header-bar" bind:this={headerBar}>
    <header class="site-header page-width">
      <a class="brand" href={localizeHref("/")} aria-label={m.home_link_label()}>
        <img src="/logo.svg" alt="" />
        <span>Pontia</span>
      </a>

      <nav class="desktop-navigation" aria-label={m.primary_navigation()}>
        <a class="nav-link" href={localizeHref("/docs")}>{m.nav_docs()}</a>
        <a class="nav-link" href={localizeHref("/blog")}>{m.nav_blog()}</a>
        <a
          class="nav-link"
          href={localizeHref("/settings/account")}
          onclick={() => void capturePublicEvent("account_link_clicked")}>{m.nav_account()}</a
        >
        <span class="header-controls">
          <LanguageSwitcher />
          <ThemeToggle />
        </span>
        {#if showGetStarted}
          {@render getStartedLink()}
        {/if}
      </nav>

      <div class="mobile-actions">
        {#if showGetStarted}
          {@render getStartedLink()}
        {/if}
        <Collapsible.Root class="mobile-menu-root" bind:open={menuOpen}>
          <Collapsible.Trigger
            bind:ref={menuButton}
            class="menu-toggle"
            aria-label={m.nav_menu()}
          >
            <ListIcon size={20} />
          </Collapsible.Trigger>
          <Collapsible.Content class="mobile-menu-panel">
            <nav class="page-width" aria-label={m.primary_navigation()}>
              <a href={localizeHref("/docs")} onclick={() => (menuOpen = false)}>{m.nav_docs()}</a>
              <a href={localizeHref("/blog")} onclick={() => (menuOpen = false)}>{m.nav_blog()}</a>
              <a
                href={localizeHref("/settings/account")}
                onclick={() => {
                  menuOpen = false;
                  void capturePublicEvent("account_link_clicked");
                }}>{m.nav_account()}</a
              >
              <div class="mobile-preferences">
                <span>{m.nav_preferences()}</span>
                <span class="header-controls">
                  <LanguageSwitcher />
                  <ThemeToggle />
                </span>
              </div>
            </nav>
          </Collapsible.Content>
        </Collapsible.Root>
      </div>
    </header>
  </div>
</div>

<style>
  .site-header-slot {
    --header-height: 90px;
    height: calc(var(--header-height) + 1px);
    position: sticky;
    top: 0;
    z-index: 30;
    pointer-events: none;
  }
  .site-header-bar {
    position: relative;
    pointer-events: auto;
    border-bottom: 1px solid transparent;
    transition:
      border-color 0.2s,
      background-color 0.2s;
  }
  .site-header-bar.opaque {
    background: var(--background);
  }
  .site-header-bar.stuck {
    border-color: var(--border);
  }
  .site-header-bar.stuck:not(.opaque) {
    background: color-mix(in srgb, var(--background) 86%, transparent);
    backdrop-filter: blur(10px);
  }
  .site-header {
    height: var(--header-height);
  }
  .site-header-bar.stuck :global(.site-header) {
    height: 60px;
    border-color: transparent;
  }
  .site-header-bar.stuck :global(.brand) {
    gap: 7px;
    font-size: 18px;
  }
  .site-header-bar.stuck :global(.brand img) {
    width: 30px;
    height: 30px;
  }
  :global(.site-header),
  :global(.brand),
  :global(.brand img) {
    transition:
      height 0.2s,
      width 0.2s,
      font-size 0.2s,
      gap 0.2s,
      border-color 0.2s;
  }
  .header-controls {
    display: inline-flex;
    gap: 4px;
  }
  .header-cta {
    min-height: 32px;
    padding: 6px 14px;
    font-size: 13px;
  }
  .mobile-actions {
    display: none;
    align-items: center;
    gap: 8px;
  }
  :global(.mobile-menu-root) {
    display: contents;
  }
  :global(.menu-toggle) {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 36px;
    height: 36px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: transparent;
    color: var(--foreground);
  }
  :global(.menu-toggle[data-state="open"]) {
    background: var(--muted);
    color: var(--primary);
  }
  :global(.mobile-menu-panel) {
    position: absolute;
    top: 100%;
    left: 0;
    width: 100%;
    border-bottom: 1px solid var(--border);
    background: var(--background);
    box-shadow: 0 10px 24px rgb(40 40 40 / 8%);
  }
  :global(.mobile-menu-panel nav) {
    display: grid;
  }
  :global(.mobile-menu-panel nav > a),
  .mobile-preferences {
    display: flex;
    min-height: 48px;
    align-items: center;
    border-bottom: 1px solid var(--border);
    font-size: 15px;
  }
  :global(.mobile-menu-panel nav > a:hover) {
    color: var(--primary);
  }
  .mobile-preferences {
    justify-content: space-between;
    border-bottom: 0;
    color: var(--muted-foreground);
    font-size: 13px;
  }

  @media (max-width: 760px) {
    .site-header-slot {
      --header-height: 76px;
    }
  }
  @media (max-width: 600px) {
    .site-header-slot {
      --header-height: 72px;
    }
    .desktop-navigation {
      display: none;
    }
    .mobile-actions {
      display: flex;
    }
    .site-header-bar.stuck :global(.site-header) {
      height: 52px;
    }
    .site-header-bar.stuck :global(.brand) {
      gap: 5px;
      font-size: 17px;
    }
    .site-header-bar.stuck :global(.brand img) {
      width: 26px;
      height: 26px;
    }
  }
</style>
