<script lang="ts">
	import { m } from '$lib/paraglide/messages';
	import * as Tabs from '$lib/components/ui/tabs';
	import { installCommands } from '$lib/install-commands';

	let { label }: { label: string } = $props();
</script>

<Tabs.Root value="npx" class="flex-col gap-2">
	<Tabs.List aria-label={label} variant="line" class="h-9">
		{#each ['macOS', ...Object.keys(installCommands)] as method (method)}
			<Tabs.Trigger value={method} class="px-3 font-mono aria-selected:border-b-primary aria-selected:text-foreground">{method}</Tabs.Trigger>
		{/each}
	</Tabs.List>
	<Tabs.Content value="macOS">
		<a href="/download/macos" download="Pontia.pkg">{m.download_macos_pkg()}</a>
	</Tabs.Content>
	{#each Object.entries(installCommands) as [method, command] (method)}
		<Tabs.Content value={method}>
			<pre><code>{command}</code></pre>
		</Tabs.Content>
	{/each}
</Tabs.Root>

<style>
	pre {
		margin-block: 0;
	}
</style>
