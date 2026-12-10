<script lang="ts">
	import FileTextIcon from 'phosphor-svelte/lib/FileTextIcon';
	import EyeIcon from 'phosphor-svelte/lib/EyeIcon';
	import CodeIcon from 'phosphor-svelte/lib/CodeIcon';
	import CopyIcon from 'phosphor-svelte/lib/CopyIcon';
	import XIcon from 'phosphor-svelte/lib/XIcon';
	import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon';
	import DownloadSimpleIcon from 'phosphor-svelte/lib/DownloadSimpleIcon';
	import { Button } from '$lib/components/ui/button';
	import DemoTab from './DemoTab.svelte';
	import * as Tabs from '$lib/components/ui/tabs';
	import * as Empty from '$lib/components/ui/empty';
	import { files } from './mockData';
	import DemoMarkdownLine from './DemoMarkdownLine.svelte';
	import DemoMarkdown from './DemoMarkdown.svelte';
	let { file = $bindable(), recent, onopen, onclear }: { file: string | null; recent: string[]; onopen: (path: string) => void; onclear: () => void } = $props();
	const actions = [[ArrowClockwiseIcon, 'Refresh'], [CopyIcon, 'Copy'], [DownloadSimpleIcon, 'Download']] as const;
</script>

{#if file}
	{#key file}
		<Tabs.Root value="preview" class="min-h-0 flex-1 flex-col gap-0">
			<header class="flex shrink-0 items-center gap-1 border-b px-2 py-2">
				<div class="min-w-0 flex-1">
					<h2 class="truncate text-sm font-medium" title={file.split('/').at(-1)}>{file.split('/').at(-1)}</h2>
					<p class="truncate font-mono text-xs text-muted-foreground" title={file}>{file}</p>
				</div>
				<Tabs.List aria-label="File view" class="shrink-0 rounded-action">
					<DemoTab value="preview" class="size-6 flex-none rounded-full p-0 aria-selected:bg-background aria-selected:text-foreground" aria-label="Preview"><EyeIcon /></DemoTab>
					<DemoTab value="source" class="size-6 flex-none rounded-full p-0 aria-selected:bg-background aria-selected:text-foreground" aria-label="Source"><CodeIcon /></DemoTab>
				</Tabs.List>
				{#each actions as [Icon, label] (label)}
					<Button tabindex={-1} variant="ghost" size="icon-sm" class="rounded-full p-0" aria-disabled="true" aria-label={label} title={label}><Icon class="size-4" /></Button>
				{/each}
				<Button tabindex={-1} variant="ghost" size="icon-sm" class="rounded-full p-0" aria-label="Close file" onclick={() => file = null}><XIcon /></Button>
			</header>
			<Tabs.Content tabindex={-1} value="preview" class="min-h-0 overflow-auto overscroll-contain p-4"><DemoMarkdown source={files[file]} /></Tabs.Content>
			<Tabs.Content tabindex={-1} value="source" class="min-h-0 overflow-auto overscroll-contain p-4"><pre class="font-mono text-xs leading-relaxed">{#each files[file].split('\n') as line, i}{i ? '\n' : ''}<DemoMarkdownLine {line} />{/each}</pre></Tabs.Content>
		</Tabs.Root>
	{/key}
{:else if recent.length}
	<section tabindex="-1" class="min-h-0 flex-1 overflow-auto overscroll-contain p-3">
		<div class="flex items-center justify-between gap-2 pb-1 pl-2">
			<h2 class="text-xs font-medium text-muted-foreground">Recently opened</h2>
			<Button tabindex={-1} variant="ghost" size="xs" onclick={onclear}>Clear list</Button>
		</div>
		<ul>
			{#each recent as path (path)}
				<li><button tabindex="-1" class="flex w-full items-center gap-3 rounded-item p-2 text-left hover:bg-muted" title={path} onclick={() => onopen(path)}>
					<span class="grid size-9 shrink-0 place-items-center rounded-item bg-primary/12 text-primary"><FileTextIcon class="size-5" weight="duotone" /></span>
					<span class="min-w-0 flex-1"><span class="block truncate text-sm font-medium">{path.split('/').at(-1)}</span><span class="block truncate text-xs text-muted-foreground" dir="rtl"><bdi>{path.slice(0,path.lastIndexOf('/'))}</bdi></span></span>
				</button></li>
			{/each}
		</ul>
	</section>
{:else}
	<Empty.Root class="min-h-0 p-8"><Empty.Header><Empty.Media class="size-12 rounded-item bg-muted text-muted-foreground"><FileTextIcon class="size-6" /></Empty.Media><Empty.Title>No open file</Empty.Title></Empty.Header></Empty.Root>
{/if}
