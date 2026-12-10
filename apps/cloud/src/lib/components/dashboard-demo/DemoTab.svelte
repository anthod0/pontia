<script lang="ts">
	import type { ComponentProps } from 'svelte';
	import * as Tabs from '$lib/components/ui/tabs';

	let { children, ...trigger }: ComponentProps<typeof Tabs.Trigger> = $props();
</script>

<Tabs.Trigger {...trigger}>
	{#snippet child({ props })}
		<button {...props} tabindex="-1">{@render children?.()}</button>
	{/snippet}
</Tabs.Trigger>
