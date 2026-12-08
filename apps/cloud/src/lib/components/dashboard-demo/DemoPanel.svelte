<script lang="ts">
	import TreeStructureIcon from 'phosphor-svelte/lib/TreeStructureIcon';
	import MagnifyingGlassIcon from 'phosphor-svelte/lib/MagnifyingGlassIcon';
	import { inlineTokens } from './text';
	import ChatTeardropDotsIcon from 'phosphor-svelte/lib/ChatTeardropDotsIcon';
	import FileTextIcon from 'phosphor-svelte/lib/FileTextIcon';
	import FlowArrowIcon from 'phosphor-svelte/lib/FlowArrowIcon';
	import GlobeIcon from 'phosphor-svelte/lib/GlobeIcon';
	import GitBranchIcon from 'phosphor-svelte/lib/GitBranchIcon';
	import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon';
	import ArrowLeftIcon from 'phosphor-svelte/lib/ArrowLeftIcon';
	import CheckCircleIcon from 'phosphor-svelte/lib/CheckCircleIcon';
	import CircleIcon from 'phosphor-svelte/lib/CircleIcon';
	import FolderIcon from 'phosphor-svelte/lib/FolderIcon';
	import * as Tabs from '$lib/components/ui/tabs';
	import DemoMarkdown from './DemoMarkdown.svelte';
	import DemoInline from './DemoInline.svelte';
	import BotAvatarMark from '../bot-story/BotAvatarMark.svelte';
	import { files, previewUrl, workflow, savedMessages, type Conversation, type Panel } from './mockData';

	let { thread, contextIndex, tab = $bindable(), file = $bindable(), saved = $bindable(), workflowDetail = $bindable(), url, onclose }: {
		thread: Conversation; contextIndex: number; tab: Panel; file: string | null; saved: 'Todo' | 'Bookmarks'; workflowDetail: boolean; url: string; onclose: () => void;
	} = $props();
	const icons = { Context: TreeStructureIcon, Search: MagnifyingGlassIcon, Files: FileTextIcon, Preview: GlobeIcon, Messages: ChatTeardropDotsIcon, Workflows: FlowArrowIcon, Git: GitBranchIcon };
	const botTabs: Panel[] = ['Files', 'Preview', 'Context', 'Messages', 'Workflows', 'Search', 'Git'];
	const sessionTabs: Panel[] = ['Files', 'Preview', 'Git', 'Workflows'];
	let query = $state('');
	const matches = $derived(thread.messages.filter(message => inlineTokens(message.text).map(part => part.value).join('').toLowerCase().includes(query.trim().toLowerCase())));
	const lists = ['Todo', 'Bookmarks'] as const;
	const todos = $derived(savedMessages(thread, 'Todo'));
	const bookmarks = $derived(savedMessages(thread, 'Bookmarks'));
</script>

<Tabs.Root bind:value={tab} class="min-h-0 flex-1 flex-col gap-0">
	<header class="flex h-12 shrink-0 items-center justify-between border-b border-border px-2">
		<Tabs.List variant="line" aria-label="Sidebar panels" class="h-full gap-0 p-0">
			{#each thread.kind === 'Session' ? sessionTabs : botTabs as name (name)}
				{@const Icon = icons[name]}
				<Tabs.Trigger value={name} aria-label={name} title={name} class="relative h-full min-w-9 px-0 after:inset-x-0 after:bottom-0! after:h-0.5 aria-selected:after:opacity-100">
					<Icon />
					{#if name === 'Workflows' || (name === 'Messages' && todos.length)}
						<span class="absolute top-1 left-[55%] rounded-full bg-primary px-1 text-[10px] leading-4 text-primary-foreground">{name === 'Workflows' ? 1 : todos.length}</span>
					{/if}
				</Tabs.Trigger>
			{/each}
		</Tabs.List>
		<button class="grid size-7 place-items-center rounded-full hover:bg-muted" aria-label="Close sidebar" onclick={onclose}><CaretRightIcon /></button>
	</header>
	<Tabs.Content value="Messages" class="min-h-0 overflow-y-auto p-3">
		<Tabs.Root bind:value={saved} class="flex-col">
			<Tabs.List aria-label="Saved messages" class="h-8 w-fit rounded-full">
				{#each lists as name}<Tabs.Trigger value={name} class="rounded-full px-3 aria-selected:bg-background aria-selected:text-heading">{name}<span class="text-xs text-muted-foreground">{name === 'Todo' ? todos.length : bookmarks.length}</span></Tabs.Trigger>{/each}
			</Tabs.List>
			{#each lists as name}
				<Tabs.Content value={name}>
					{#each name === 'Todo' ? todos : bookmarks as item}
						<article class="mb-2 rounded-item border border-border bg-background p-3">
							<div class="mb-2 flex items-center gap-1.5 text-xs text-muted-foreground"><span class="size-4"><BotAvatarMark shape="mochi" color="#458588" /></span>Atlas <time>{item.message.time}</time></div>
							<p class="text-[13px] leading-5"><DemoInline text={item.message.text} /></p>
							{#if item.thread.kind === 'Topic'}<small class="mt-2 block text-muted-foreground"># {item.thread.title}</small>{/if}
						</article>
					{:else}<p class="py-8 text-center text-muted-foreground">No open todos</p>{/each}
				</Tabs.Content>
			{/each}
		</Tabs.Root>
	</Tabs.Content>
	<Tabs.Content value="Context" class="min-h-0 overflow-y-auto p-4">
		<h3 class="mb-3 font-semibold">Message context</h3>
		{#each thread.messages.slice(0, contextIndex + 1) as item}
			<div class="mb-3 border-l-2 border-border pl-3"><small class="text-muted-foreground">{item.user ? 'You' : 'Atlas'} · {item.time}</small><p class="mt-1"><DemoInline text={item.text} /></p></div>
		{/each}
	</Tabs.Content>
	<Tabs.Content value="Search" class="min-h-0 overflow-y-auto p-4">
		<label class="flex items-center gap-2 rounded-field border border-border bg-background px-2 py-1"><MagnifyingGlassIcon /><input bind:value={query} placeholder="Search messages" aria-label="Search messages" class="min-w-0 flex-1 bg-transparent" /></label>
		{#if query.trim()}
			{#each matches as item}<p class="mt-3 border-b border-border pb-3"><DemoInline text={item.text} /></p>{:else}<p class="mt-3 text-muted-foreground">No matching messages</p>{/each}
		{/if}
	</Tabs.Content>
	<Tabs.Content value="Files" class="min-h-0 overflow-y-auto p-4">
		{#if file}
			<button class="mb-4 flex items-center gap-2 text-xs text-muted-foreground" onclick={() => file = null}><ArrowLeftIcon />Recently opened</button>
			<p class="mb-3 flex items-center gap-2 border-b border-border pb-3 font-mono text-xs"><FileTextIcon />{file}</p>
			<DemoMarkdown source={files[file]} />
		{:else}
			<h3 class="mb-3 font-semibold">Recently opened</h3>
			{#each Object.keys(files) as path}<button class="flex w-full items-center gap-2 rounded-item p-2 text-left hover:bg-muted" onclick={() => file = path}><FileTextIcon /><span>{path.split('/').at(-1)}<small class="block text-muted-foreground">notes/</small></span></button>{/each}
		{/if}
	</Tabs.Content>
	<Tabs.Content value="Preview" class="min-h-0 overflow-y-auto">
		<div class="m-3 flex items-center gap-2 rounded-field border border-border bg-background px-2 py-1.5 font-mono text-xs"><GlobeIcon />{url || previewUrl}</div>
		<div class="m-3 overflow-hidden rounded-panel border border-border bg-background">
			<div class="flex items-center gap-2 border-b border-border p-4 font-semibold"><span class="grid size-6 place-items-center rounded-field bg-primary text-primary-foreground">A</span> Atlas Studio</div>
			<div class="p-4">
				<p class="mb-1 text-xs text-muted-foreground">Workspace / Directory</p>
				<h3 class="mb-4 text-xl font-semibold">Projects</h3>
				{#each [['Design system','Maya','Publish components'],['Mobile app','Noah','Beta release'],['Developer portal','Alex','API walkthrough']] as [project, owner, milestone]}
					<div class="flex items-center gap-3 border-t border-border py-3"><FolderIcon class="size-5 text-primary" /><div><strong>{project}</strong><small class="block text-muted-foreground">{owner} · {milestone}</small></div></div>
				{/each}
			</div>
		</div>
	</Tabs.Content>
	<Tabs.Content value="Workflows" class="min-h-0 overflow-y-auto p-4">
		{#if workflowDetail}
			<button class="mb-4 flex items-center gap-2 text-xs text-muted-foreground" onclick={() => workflowDetail = false}><ArrowLeftIcon />Workflows</button>
			<h3 class="text-base font-semibold">{workflow}</h3><p class="mt-1 text-xs text-muted-foreground">Running · 2 of 3 nodes complete</p>
			<ol class="mt-3 w-full max-w-[21em] space-y-[0.4em] text-(length:--workflow-font-size) leading-snug">
				{#each ['Build the directory', 'Check focus restoration', 'Review the walkthrough'] as step, i}
					<li class="flex items-center gap-[0.6em] rounded-item border border-border bg-background px-[0.75em] py-[0.5em]">{#if i < 2}<CheckCircleIcon class="text-primary" />{:else}<CircleIcon />{/if}{step}</li>
				{/each}
			</ol>
		{:else}
			<h3 class="mb-3 font-semibold">Workflows</h3>
			<button class="flex w-full max-w-[21em] items-center gap-[0.6em] rounded-item border border-border bg-background px-[0.75em] py-[0.5em] text-left text-(length:--workflow-font-size) leading-snug hover:bg-muted" onclick={() => workflowDetail = true}><FlowArrowIcon class="size-[1.25em] shrink-0 text-primary" /><span><strong>{workflow}</strong><small class="block text-muted-foreground">Running · 2/3 nodes</small></span><CaretRightIcon class="ml-auto" /></button>
		{/if}
	</Tabs.Content>
	<Tabs.Content value="Git" class="min-h-0 overflow-y-auto p-4">
		<div class="flex items-center gap-2 border-b border-border pb-3"><FolderIcon />atlas-studio<span class="ml-auto flex items-center gap-1 font-mono text-xs text-muted-foreground"><GitBranchIcon />main</span></div>
		<h3 class="my-3 font-semibold">Changes <small class="text-muted-foreground">2</small></h3>
		{#each ['src/ProjectList.svelte','notes/directory-review.md'] as path, i}<div class="flex items-center gap-2 py-1.5 font-mono text-xs"><FileTextIcon />{path}<span class="ml-auto text-primary">{i ? 'A' : 'M'}</span></div>{/each}
		<h3 class="mt-6 mb-2 border-t border-border pt-3 font-semibold">History</h3>
		{#each [['a41c7f2','Restore focus when a project closes'], ['9d21b8e','Add the project directory']] as [hash, title]}<div class="flex items-start gap-2 py-2"><GitBranchIcon class="mt-0.5 text-primary" /><span>{title}<small class="block font-mono text-muted-foreground">{hash}</small></span></div>{/each}
	</Tabs.Content>
</Tabs.Root>
