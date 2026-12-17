import { goto } from "$app/navigation";
import { page } from "$app/state";
import { tick, untrack } from "svelte";
import { panelTab, writePanel, type PanelItems } from "./sidePanelQuery";
import { MediaQuery } from "svelte/reactivity";

// Sampled when the URL changes. History traversal and page mounts have no pending toggle.
let toggle: { pathname: string; open: boolean } | undefined;

export function panelToggleRequested(pathname: string, open: boolean) {
  return toggle?.pathname === pathname && toggle.open === open;
}

async function togglePanel(open: boolean, navigate: () => Promise<void>) {
  const request = (toggle = { pathname: location.pathname, open });
  try {
    await navigate();
    await tick();
  } finally {
    if (toggle === request) toggle = undefined;
  }
}

/**
 * A right-hand side panel whose open state and tab live in the page URL, as `?panel=<tab>`,
 * so each page keeps its own panel across reloads and history. Wide screens replace the
 * history entry; the overlay on narrower screens adds one, so Back closes it.
 */
export class SidePanelRoute<Tab extends string> {
  #items: () => PanelItems;
  #tabs: readonly Tab[];
  /** The tab to open on; it follows the tab last chosen on this page. */
  #last: Tab;
  #closing: Promise<void> | null = null;
  #wide = new MediaQuery("min-width: 1024px");

  constructor(tabs: readonly [Tab, ...Tab[]], defaultTab: Tab, items: () => PanelItems) {
    this.#items = items;
    this.#tabs = tabs;
    this.#last = $state(defaultTab);
  }

  /** Restore a link or history entry, then keep changes to its active selection in this entry. */
  sync(restore: (tab: Tab, params: URLSearchParams) => void, jump?: (message: string) => void) {
    let previous: string | undefined;
    const pathname = location.pathname;
    $effect(() => {
      const url = page.url;
      if (url.pathname !== pathname || location.pathname !== pathname) return;
      const tab = this.tab;
      const message = jump && !url.searchParams.has("topic") && url.searchParams.get("message");
      if (url.search !== previous) {
        previous = url.search;
        if (message) untrack(() => jump(message));
        if (this.open) untrack(() => restore(tab, url.searchParams));
        // Subscribe to subsequent selection changes without rewriting the URL we just restored.
        if (!message && page.state.deviceSwitch) {
          if (this.open) this.#items();
          return;
        }
      }
      void this.#go(this.open ? tab : null, page.state, true, !!message);
    });
  }

  #selection() {
    return panelTab(
      page.url.searchParams,
      this.#tabs.some((tab) => tab === "automation"),
    );
  }

  /** Whether the panel sits beside the page instead of covering it. */
  get wide(): boolean {
    return this.#wide.current;
  }

  get open(): boolean {
    const value = this.#selection();
    return this.#tabs.some((tab) => tab === value);
  }

  /** The tab in the URL; the last chosen tab is used when reopening. */
  get tab(): Tab {
    const value = this.#selection();
    return this.#tabs.find((tab) => tab === value) ?? this.#last;
  }

  /** Chooses the tab, and shows it when the panel is open. */
  set tab(tab: Tab) {
    this.#last = tab;
    if (this.open) void this.show(tab);
  }

  /** Opens the panel on `tab`, or switches the open panel to it. */
  show(tab: Tab = this.tab): Promise<void> {
    this.#last = tab;
    if (this.#closing) return this.#closing;
    if (this.open) return this.#go(tab, page.state, true);
    const push = !this.wide;
    return togglePanel(true, () =>
      this.#go(tab, push ? { ...page.state, sidePanel: true } : page.state, !push),
    );
  }

  /** Closes the panel. The promise settles once the URL no longer opens it. */
  close(): Promise<void> {
    if (this.#closing) return this.#closing;
    if (!this.open) return Promise.resolve();
    this.#last = this.tab;
    return togglePanel(false, () => this.#close());
  }

  #close(): Promise<void> {
    if (!page.state.sidePanel) return this.#go(null, page.state, true);
    // The overlay added this history entry, so closing it goes back instead of adding another.
    const closing = (this.#closing = new Promise<void>((resolve) => {
      const stop = $effect.root(() => {
        $effect(() => {
          if (this.open) return;
          this.#closing = null;
          resolve();
          queueMicrotask(stop);
        });
      });
    }));
    history.back();
    return closing;
  }

  #go(
    tab: Tab | null,
    state: App.PageState,
    replaceState: boolean,
    clearMessage = false,
  ): Promise<void> {
    // Some code edits the address directly, which page.url does not see.
    const url = new URL(location.href);
    if (clearMessage) url.searchParams.delete("message");
    if (!(clearMessage && state.deviceSwitch))
      writePanel(url, tab, tab ? this.#items() : undefined);
    if (url.href === location.href) return Promise.resolve();
    return goto(`${url.pathname}${url.search}${url.hash}`, {
      replaceState,
      state,
      keepFocus: true,
      noScroll: true,
    });
  }
}
