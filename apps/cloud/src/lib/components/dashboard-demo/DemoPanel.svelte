<script lang="ts">
	import ChatsTeardropIcon from 'phosphor-svelte/lib/ChatsTeardropIcon';
	import MagnifyingGlassIcon from 'phosphor-svelte/lib/MagnifyingGlassIcon';
	import CornersOutIcon from 'phosphor-svelte/lib/CornersOutIcon';
	import ChatTeardropDotsIcon from 'phosphor-svelte/lib/ChatTeardropDotsIcon';
	import FileTextIcon from 'phosphor-svelte/lib/FileTextIcon';
	import TreeStructureIcon from 'phosphor-svelte/lib/TreeStructureIcon';
	import GlobeIcon from 'phosphor-svelte/lib/GlobeIcon';
	import GitBranchIcon from 'phosphor-svelte/lib/GitBranchIcon';
	import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon';
	import DemoContext from './DemoContext.svelte';
	import DemoFiles from './DemoFiles.svelte';
	import DemoSearch from './DemoSearch.svelte';
	import DemoGit from './DemoGit.svelte';
	import DemoWorkflows from './DemoWorkflows.svelte';
	import FolderIcon from 'phosphor-svelte/lib/FolderIcon';
	import * as Tabs from '$lib/components/ui/tabs';
	import { Badge } from '$lib/components/ui/badge';
	import DemoInline from './DemoInline.svelte';
	import BotAvatarMark from '../bot-story/BotAvatarMark.svelte';
	import { type Message, conversationBot, previewUrl, savedMessages, type Conversation, type Panel } from './mockData';

	let { query = $bindable(), filter = $bindable(), selected = $bindable(), thread, contextIndex, tab = $bindable(), file = $bindable(), saved = $bindable(), workflowDetail = $bindable(), url, recent, onopenfile, onclearfiles, onpreview, onjump, onopensession, onclose }: {
		query: string; filter: string; selected: Message | null; thread: Conversation; contextIndex: number | null; recent: string[]; onopenfile: (path: string) => void; onclearfiles: () => void; onpreview: (url: string) => void; onjump: (thread: Conversation, index: number) => void; tab: Panel; file: string | null; saved: 'Todo' | 'Bookmarks'; workflowDetail: boolean; url: string; onopensession: (session: Conversation) => void; onclose: () => void;
	} = $props();
	const icons = { Context: ChatsTeardropIcon, Search: MagnifyingGlassIcon, Files: FileTextIcon, Preview: GlobeIcon, Messages: ChatTeardropDotsIcon, Workflows: TreeStructureIcon, Git: GitBranchIcon };
	const botTabs: Panel[] = ['Files', 'Preview', 'Context', 'Messages', 'Workflows', 'Search', 'Git'];
	const sessionTabs: Panel[] = ['Files', 'Preview', 'Git', 'Workflows'];
	const lists = ['Todo', 'Bookmarks'] as const;
	const owner = $derived(conversationBot(thread));
	const todos = $derived(savedMessages(thread, 'Todo'));
	const bookmarks = $derived(savedMessages(thread, 'Bookmarks'));
</script>

<Tabs.Root bind:value={tab} class="min-h-0 flex-1 flex-col gap-0">
	<header class="flex h-12 shrink-0 items-center gap-1 border-b border-border px-2">
		<Tabs.List variant="line" aria-label="Sidebar panels" class="h-full! min-w-0 flex-1 justify-start gap-0 overflow-x-auto p-0 pr-2 [scrollbar-width:none]">
			{#each thread.kind === 'Session' ? sessionTabs : botTabs as name (name)}
				{@const Icon = icons[name]}
				<Tabs.Trigger value={name} onclick={() => { if (name === 'Workflows' && tab === name) workflowDetail = false; }} aria-label={name} title={name} class="relative h-full min-w-7 max-w-9 flex-1 px-0 after:inset-x-0 after:bottom-0! after:h-0.5 aria-selected:after:opacity-100">
					<Icon />
					{#if name === 'Workflows' || (name === 'Messages' && todos.length)}
						<Badge class="absolute top-1.5 left-[calc(50%+4px)] h-4 min-w-4 rounded-chip bg-primary-solid px-1 text-[10px] text-white tabular-nums ring-2 ring-surface">{name === 'Workflows' ? 1 : todos.length}</Badge>
					{/if}
				</Tabs.Trigger>
			{/each}
		</Tabs.List>
		<button class="grid size-7 shrink-0 place-items-center rounded-full hover:bg-muted" aria-label="Expand sidebar" aria-disabled="true"><CornersOutIcon class="size-4" /></button>
		<button class="grid size-7 shrink-0 place-items-center rounded-full hover:bg-muted" aria-label="Close sidebar" onclick={onclose}><CaretRightIcon class="size-4" /></button>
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
							<div class="mb-2 flex items-center gap-1.5 text-xs text-muted-foreground"><span class="size-4"><BotAvatarMark shape="mochi" color={owner!.color} /></span>{owner!.title} <time>{item.message.time}</time></div>
							<p class="text-[13px] leading-5"><DemoInline text={item.message.text} /></p>
							{#if item.thread.kind === 'Topic'}<small class="mt-2 block text-muted-foreground"># {item.thread.title}</small>{/if}
						</article>
					{:else}<p class="py-8 text-center text-muted-foreground">No open todos</p>{/each}
				</Tabs.Content>
			{/each}
		</Tabs.Root>
	</Tabs.Content>
	<Tabs.Content value="Context" class="flex min-h-0 flex-col">
		<DemoContext {thread} selected={contextIndex} {onjump} onlink={onopenfile} {onpreview} />
	</Tabs.Content>
	<Tabs.Content value="Search" class="flex min-h-0 flex-col">
		{#if owner}<DemoSearch bot={owner} bind:query bind:filter bind:selected {onjump} />{/if}
	</Tabs.Content>
	<Tabs.Content value="Files" class="flex min-h-0 flex-col">
		<DemoFiles bind:file {recent} onopen={onopenfile} onclear={onclearfiles} />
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
	<Tabs.Content value="Workflows" class="min-h-0 overflow-hidden">
		<DemoWorkflows bind:detail={workflowDetail} {thread} {onopensession} />
	</Tabs.Content>
	<Tabs.Content value="Git" class="flex min-h-0 flex-col">
		<DemoGit session={thread.kind === 'Session'} />
	</Tabs.Content>
</Tabs.Root>
