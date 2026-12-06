import { page } from "$app/state";
import { untrack } from "svelte";

export function openLinkedWorkflow(open: (id: string) => void) {
  const id = $derived(page.url.searchParams.get("workflow"));
  $effect(() => {
    if (id) untrack(() => open(id));
  });
}
