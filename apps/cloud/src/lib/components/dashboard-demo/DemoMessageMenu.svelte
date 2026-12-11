<script lang="ts">
	import type { Component, Snippet } from 'svelte';
	import * as Menu from '$lib/components/ui/dropdown-menu';

	let { actions, trigger, onOpenChange }: {
		actions: { label: string; title?: string; icon: Component; run?: () => void }[];
		trigger: Snippet<[Record<string, unknown>]>;
		onOpenChange?: (open: boolean) => void;
	} = $props();

	// The demo window owns keyboard focus, including while pointer menus are open.
	function keepWindowFocus(event: Event) { event.preventDefault(); }
</script>

<Menu.Root {onOpenChange}>
	<Menu.Trigger>
		{#snippet child({ props })}{@render trigger(props)}{/snippet}
	</Menu.Trigger>
	<Menu.Content aria-label="More actions" align="end" class="w-max p-1 shadow-lg"
		portalProps={{ disabled: true }} preventScroll={false} onOpenAutoFocus={keepWindowFocus} onCloseAutoFocus={keepWindowFocus}
		onpointermovecapture={keepWindowFocus} onpointerleavecapture={keepWindowFocus}>
		{#each actions as action}
			<Menu.Item aria-label={action.title} disabled={!action.run} onSelect={action.run} class="hover:bg-accent">
				<action.icon />{action.label}
			</Menu.Item>
		{/each}
	</Menu.Content>
</Menu.Root>
