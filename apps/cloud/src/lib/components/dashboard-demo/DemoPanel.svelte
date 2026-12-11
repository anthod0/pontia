<script lang="ts">
	import type { ConversationFlow } from './conversationFlow';
	import BookmarkSimpleIcon from 'phosphor-svelte/lib/BookmarkSimpleIcon';
	import CheckCircleIcon from 'phosphor-svelte/lib/CheckCircleIcon';
	import DemoMarkedMessage from './DemoMarkedMessage.svelte';
	import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon';
	import DesktopIcon from 'phosphor-svelte/lib/DesktopIcon';
	import ArrowSquareOutIcon from 'phosphor-svelte/lib/ArrowSquareOutIcon';
	import XIcon from 'phosphor-svelte/lib/XIcon';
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
	import DemoTab from './DemoTab.svelte';
	import * as Tabs from '$lib/components/ui/tabs';
	import { Badge } from '$lib/components/ui/badge';
	import * as Empty from '$lib/components/ui/empty';
	import { type Message, conversationBot, previewUrl, type Conversation, type Panel } from './mockData';

	let { flow, query = $bindable(), filter = $bindable(), selected = $bindable(), thread, context, tab = $bindable(), file = $bindable(), saved = $bindable(), workflowDetail = $bindable(), url, recent, onopenfile, onclearfiles, onpreview, oncontext, onjump, onopensession, onclose }: {
		flow: ConversationFlow;
		query: string; filter: string; selected: Message | null; thread: Conversation; context: { thread: Conversation; index: number } | null; recent: string[]; onopenfile: (path: string) => void; onclearfiles: () => void; onpreview: (url: string) => void; oncontext: (thread: Conversation, index: number) => void; onjump: (thread: Conversation, index: number) => void; tab: Panel; file: string | null; saved: 'Todo' | 'Bookmarks'; workflowDetail: boolean; url: string; onopensession: (session: Conversation) => void; onclose: () => void;
	} = $props();
	const icons = { Context: ChatsTeardropIcon, Search: MagnifyingGlassIcon, Files: FileTextIcon, Preview: GlobeIcon, Messages: ChatTeardropDotsIcon, Workflows: TreeStructureIcon, Git: GitBranchIcon };
	const botTabs: Panel[] = ['Files', 'Preview', 'Context', 'Messages', 'Workflows', 'Search', 'Git'];
	const sessionTabs: Panel[] = ['Files', 'Preview', 'Git', 'Workflows'];
	const lists = ['Todo', 'Bookmarks'] as const;
	let previewWidth = $state(0);
	const owner = $derived(conversationBot(thread));
	const todos = $derived(flow.saved(thread, 'Todo'));
	const bookmarks = $derived(flow.saved(thread, 'Bookmarks'));
</script>

<Tabs.Root bind:value={tab} class="min-h-0 flex-1 flex-col gap-0">
	<header class="flex h-12 shrink-0 items-center gap-1 border-b border-border px-2">
		<Tabs.List variant="line" aria-label="Sidebar panels" class="h-full! min-w-0 flex-1 justify-start gap-0 overflow-x-auto p-0 pr-2 [scrollbar-width:none]">
			{#each thread.kind === 'Session' ? sessionTabs : botTabs as name (name)}
				{@const Icon = icons[name]}
				<DemoTab value={name} onclick={() => { if (name === 'Workflows' && tab === name) workflowDetail = false; }} aria-label={name} title={name} class="relative h-full min-w-7 max-w-9 flex-1 px-0 after:inset-x-0 after:bottom-0! after:h-0.5 aria-selected:after:opacity-100">
					<Icon />
					{#if name === 'Workflows' || (name === 'Messages' && todos.length)}
						<Badge class="absolute top-1.5 left-[calc(50%+4px)] h-4 min-w-4 rounded-chip bg-primary-solid px-1 text-[10px] text-white tabular-nums ring-2 ring-surface">{name === 'Workflows' ? 1 : todos.length}</Badge>
					{/if}
				</DemoTab>
			{/each}
		</Tabs.List>
		<button tabindex="-1" class="grid size-7 shrink-0 place-items-center rounded-full hover:bg-muted" aria-label="Expand sidebar" aria-disabled="true"><CornersOutIcon class="size-4" /></button>
		<button tabindex="-1" class="grid size-7 shrink-0 place-items-center rounded-full hover:bg-muted" aria-label="Close sidebar" onclick={onclose}><CaretRightIcon class="size-4" /></button>
	</header>
	<Tabs.Content tabindex={-1} value="Messages" class="min-h-0 overflow-y-auto overscroll-contain px-2 py-3">
		<Tabs.Root bind:value={saved} class="min-w-0 flex-col gap-3">
			<Tabs.List aria-label="Messages" class="h-[30px] self-start rounded-action! p-0.5">
				{#each lists as name}<DemoTab value={name} class="h-full flex-none rounded-chip! px-2.5 text-xs aria-selected:bg-card aria-selected:shadow-sm dark:aria-selected:bg-[#45403d]">{name}<span class="text-muted-foreground tabular-nums">{name === 'Todo' ? todos.length : bookmarks.length}</span></DemoTab>{/each}
			</Tabs.List>
			{#each lists as name}
				<Tabs.Content tabindex={-1} value={name}>
					{#each name === 'Todo' ? todos : bookmarks as item (item.message)}
						{@const index = item.thread.messages.indexOf(item.message)}
						<DemoMarkedMessage message={item.message} bot={owner!} topic={item.thread.kind === 'Topic' && thread.kind === 'Bot' ? item.thread.title : undefined}
							onclear={() => flow.clearedMarks.add(item.message)} onjump={() => onjump(item.thread, index)} oncontext={() => oncontext(item.thread, index)} onlink={onopenfile} {onpreview} />
					{:else}
						<Empty.Root class="min-h-0 p-6"><Empty.Header>
							<Empty.Media variant="icon" class="rounded-item">{#if name === 'Todo'}<CheckCircleIcon />{:else}<BookmarkSimpleIcon />{/if}</Empty.Media>
							<Empty.Title>{name === 'Todo' ? 'No todos' : 'No bookmarks yet'}</Empty.Title>
							{#if name === 'Bookmarks'}<Empty.Description>Choose Bookmark in the message menu.</Empty.Description>{/if}
						</Empty.Header></Empty.Root>
					{/each}
				</Tabs.Content>
			{/each}
		</Tabs.Root>
	</Tabs.Content>
	<Tabs.Content tabindex={-1} value="Context" class="flex min-h-0 flex-col">
		<DemoContext {flow} thread={context?.thread ?? thread} selected={context?.index ?? null} {onjump} onlink={onopenfile} {onpreview} />
	</Tabs.Content>
	<Tabs.Content tabindex={-1} value="Search" class="flex min-h-0 flex-col">
		{#if owner}<DemoSearch {flow} bot={owner} bind:query bind:filter bind:selected {onjump} />{/if}
	</Tabs.Content>
	<Tabs.Content tabindex={-1} value="Files" class="flex min-h-0 flex-col">
		<DemoFiles bind:file {recent} onopen={onopenfile} onclear={onclearfiles} />
	</Tabs.Content>
	<Tabs.Content tabindex={-1} value="Preview" class="flex min-h-0 flex-col">
		<div class="flex h-12 shrink-0 items-center gap-2 border-b border-border px-2">
			<span class="min-w-0 flex-1 truncate rounded-field border border-border bg-background px-2 py-1">{url || previewUrl}</span>
			{#each [ArrowClockwiseIcon, DesktopIcon, ArrowSquareOutIcon, XIcon] as Icon}<span class="grid size-7 shrink-0 place-items-center"><Icon class="size-4" /></span>{/each}
		</div>
		<div class="min-h-0 flex-1 overflow-hidden bg-white text-stone-800" bind:clientWidth={previewWidth}>
		<div class="w-[1024px] origin-top-left" style:transform={`scale(${previewWidth / 1024})`}>
			<div class="flex items-center gap-2 border-b border-border p-4 font-semibold"><span class="grid size-6 place-items-center rounded-field bg-primary text-primary-foreground">A</span> Atlas Studio</div>
			<div class="p-4">
				<p class="mb-1 text-xs text-muted-foreground">Workspace / Directory</p>
				<h3 class="mb-4 text-xl font-semibold">Projects</h3>
				{#each [['Design system','Maya','Publish components'],['Mobile app','Noah','Beta release'],['Developer portal','Alex','API walkthrough']] as [project, owner, milestone]}
					<div class="flex items-center gap-3 border-t border-border py-3"><FolderIcon class="size-5 text-primary" /><div><strong>{project}</strong><small class="block text-muted-foreground">{owner} · {milestone}</small></div></div>
				{/each}
			</div>
		</div></div>
		<div class="flex h-7 shrink-0 items-center justify-between gap-2 border-t border-border px-3 text-xs text-muted-foreground"><span>Page not showing correctly?</span><span class="flex items-center gap-1 font-medium text-primary">Open in new tab <ArrowSquareOutIcon /></span></div>
	</Tabs.Content>
	<Tabs.Content tabindex={-1} value="Workflows" class="min-h-0 overflow-hidden">
		<DemoWorkflows bind:detail={workflowDetail} {thread} {onopensession} />
	</Tabs.Content>
	<Tabs.Content tabindex={-1} value="Git" class="flex min-h-0 flex-col">
		<DemoGit session={thread.kind === 'Session'} />
	</Tabs.Content>
</Tabs.Root>
