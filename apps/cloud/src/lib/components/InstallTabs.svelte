<script lang="ts">
	import { m } from '$lib/paraglide/messages';
	import * as Tabs from '$lib/components/ui/tabs';
	import { addCodeCopyButtons } from '$lib/code-copy';
	import { installCommands } from '$lib/install-commands';

	import { Button, buttonVariants } from '$lib/components/ui/button';
	import * as Collapsible from '$lib/components/ui/collapsible';
	import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon';
	import CopyIcon from 'phosphor-svelte/lib/CopyIcon';

	let { label, prompt }: {
		label: string;
		prompt?: { tab: string; hint: string; copy: string; show: string; hide: string; text: string };
	} = $props();
	let open = $state(false);
	let feedback = $state('');
	let reset: ReturnType<typeof setTimeout>;

	async function copyPrompt(text: string) {
		try {
			await navigator.clipboard.writeText(text);
			feedback = m.code_copied();
		} catch {
			feedback = m.code_copy_failed();
		}
		clearTimeout(reset);
		reset = setTimeout(() => feedback = '', 2000);
	}
</script>

<Tabs.Root value={prompt ? "ai" : "npx"} class="flex-col gap-2">
	<Tabs.List aria-label={label} variant="line" class="max-w-full flex-wrap justify-start group-data-horizontal/tabs:h-auto">
		{#if prompt}
			<Tabs.Trigger value="ai" class="h-8 px-2 sm:px-3 aria-selected:border-b-primary aria-selected:text-foreground">{prompt.tab}</Tabs.Trigger>
		{/if}
		{#each ['macOS', ...Object.keys(installCommands)] as method (method)}
			<Tabs.Trigger value={method} class="h-8 px-1.5 sm:px-3 font-mono aria-selected:border-b-primary aria-selected:text-foreground">{method}</Tabs.Trigger>
		{/each}
	</Tabs.List>
	<Tabs.Content value="macOS">
		<p><a href="/download/macos" download="Pontia.pkg">{m.download_macos_pkg()}</a></p>
	</Tabs.Content>
	{#each Object.entries(installCommands) as [method, command] (method)}
		<Tabs.Content value={method}>
			<div {@attach (root) => addCodeCopyButtons(root, "docs_code")}><pre><code>{command}</code></pre></div>
		</Tabs.Content>
	{/each}
	{#if prompt}
		{@const content = prompt}
		<Tabs.Content value="ai">
			<Collapsible.Root bind:open>
				<div class="mb-3 flex flex-wrap items-center gap-2">
					<Button size="lg" class="px-4" onclick={() => copyPrompt(content.text)}>
						<CopyIcon /><span aria-live="polite">{feedback || content.copy}</span>
					</Button>
					<Collapsible.Trigger class={buttonVariants({ variant: 'ghost', size: 'sm' })}>
						<CaretDownIcon class={open ? 'rotate-180' : ''} />
						{open ? content.hide : content.show}
					</Collapsible.Trigger>
				</div>
				<div class="rounded-md border bg-muted/40 p-4">
					<p class="text-sm">{content.hint}</p>
					<Collapsible.Content forceMount class="data-[state=closed]:hidden mt-4 border-t pt-4 font-mono text-13 leading-relaxed whitespace-pre-wrap wrap-anywhere">{content.text}</Collapsible.Content>
				</div>
			</Collapsible.Root>
		</Tabs.Content>
	{/if}
</Tabs.Root>

<style>
	p,
	pre {
		margin-block: 0;
	}
</style>
