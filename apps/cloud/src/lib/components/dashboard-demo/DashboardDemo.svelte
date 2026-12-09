<script lang="ts">
	import { tick } from 'svelte';
	import ChatsTeardropIcon from 'phosphor-svelte/lib/ChatsTeardropIcon';
	import XIcon from 'phosphor-svelte/lib/XIcon';
	import ArrowUpIcon from 'phosphor-svelte/lib/ArrowUpIcon';
	import CaretLeftIcon from 'phosphor-svelte/lib/CaretLeftIcon';
	import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon';
	import CaretUpDownIcon from 'phosphor-svelte/lib/CaretUpDownIcon';
	import DesktopIcon from 'phosphor-svelte/lib/DesktopIcon';
	import DotsThreeIcon from 'phosphor-svelte/lib/DotsThreeIcon';
	import TreeStructureIcon from 'phosphor-svelte/lib/TreeStructureIcon';
	import GearIcon from 'phosphor-svelte/lib/GearIcon';
	import PlusIcon from 'phosphor-svelte/lib/PlusIcon';
	import QuestionIcon from 'phosphor-svelte/lib/QuestionIcon';
	import BotAvatarMark from '../bot-story/BotAvatarMark.svelte';
	import DemoInline from './DemoInline.svelte';
	import DemoPanel from './DemoPanel.svelte';
	import { bots, conversationBot, sessions, files, workflow, type Message, type Conversation, type Panel } from './mockData';

	let thread = $state.raw<Conversation>(bots[0]);
	let query = $state('');
	let filter = $state('All');
	let selected = $state.raw<Message | null>(null);
	let contextIndex = $state<number | null>(null);
	let recent = $state(Object.keys(files));
	let feed = $state<HTMLElement>();
	let tab = $state<Panel>('Messages');
	let saved = $state<'Todo' | 'Bookmarks'>('Todo');
	let file = $state<string | null>(null);
	let url = $state('');
	let workflowDetail = $state(false);
	let width = $state(0);
	let open = $state<boolean | undefined>();
	let visible = $derived(open ?? width >= 900);
	let panel = $state<HTMLElement>();
	let toggle: HTMLButtonElement;

	let owner = $derived(conversationBot(thread));

	function select(next: Conversation) {
		thread = next;
		contextIndex = null;
		query = '';
		filter = 'All';
		selected = null;
		tab = next.kind === 'Session' ? 'Files' : 'Messages';
		file = null;
		saved = 'Todo';
		workflowDetail = false;
		open = undefined;
	}
	async function reveal(next: Panel) {
		tab = next;
		open = true;
		await tick();
		panel?.focus({ preventScroll: true });
	}
	function openFile(path: string) {
		recent = [path, ...recent.filter(item => item !== path)];
		file = path;
		void reveal('Files');
	}
	function openPreview(target: string) {
		url = target;
		void reveal('Preview');
	}
	async function jump(target: Conversation, index: number) {
		if (target !== thread) {
			thread = target;
			contextIndex = null;
			file = null;
			workflowDetail = false;
		}
		if (width < 900) open = false;
		await tick();
		if (!feed) return;
		const row = feed.querySelector<HTMLElement>(`[data-message="${index}"]`);
		if (row) {
			feed.scrollTop += row.getBoundingClientRect().top - feed.getBoundingClientRect().top - (feed.clientHeight - row.clientHeight) / 2;
			row.focus({ preventScroll: true });
		}
	}
	function closePanel() {
		open = false;
		toggle.focus({ preventScroll: true });
	}
</script>

{#snippet avatar(size: string, color: string)}
	<span class={size}><BotAvatarMark shape="mochi" {color} /></span>
{/snippet}

<div class="dashboard-demo relative flex h-full overflow-hidden bg-surface text-left text-sm text-foreground" role="region" aria-labelledby="hero-demo-caption" bind:clientWidth={width}>
	<aside aria-label="Conversations" class="nav flex shrink-0 flex-col border-r border-border bg-background">
		<header class="flex h-14 shrink-0 items-center gap-3 border-b border-border px-4 font-semibold text-heading"><img src="/logo.svg" class="size-8" alt="" />Pontia<CaretLeftIcon class="ml-auto size-4" /></header>
		<div class="flex h-12 shrink-0 items-center gap-2 px-4 font-medium"><DesktopIcon class="size-4" />Studio Mac<CaretUpDownIcon class="ml-auto size-4 text-muted-foreground" /></div>
		<nav class="min-h-0 flex-1 overflow-y-auto px-2">
			<div class="label">Bots <PlusIcon /></div>
			{#each bots as bot}
				<button class="row h-12" aria-current={thread === bot ? 'page' : undefined} onclick={() => select(bot)}>{@render avatar('relative size-7 shrink-0', bot.color)}<strong>{bot.title}</strong></button>
				{#if bot.topics.length}
					<div class="ml-5 border-l border-border pl-2">
						{#each bot.topics as item}
							<button class="row" aria-current={thread === item ? 'page' : undefined} onclick={() => select(item)}><span class="text-muted-foreground">#</span><span class="truncate">{item.title}</span></button>
						{/each}
					</div>
				{/if}
			{/each}
			<div class="label mt-5">Sessions <PlusIcon /></div>
			{#each sessions as item}
				<button class="row" aria-current={thread === item ? 'page' : undefined} onclick={() => select(item)}>
					<img class="size-4 shrink-0" src={`/client-logos/${item.client}.svg`} alt="" /><span class="truncate">{item.title}</span>
				</button>
			{/each}
		</nav>
		<div class="flex h-12 items-center gap-2 px-4"><GearIcon />Settings<QuestionIcon class="ml-auto" /></div>
	</aside>
	<section class="flex min-w-0 flex-1 flex-col" aria-label={thread.title}>
		<header class="flex h-12 shrink-0 items-center justify-between gap-2 px-3">
			<span class="flex h-8 min-w-0 items-center gap-2 rounded-full bg-popover px-3 ring-1 ring-foreground/10">
				{#if thread.kind === 'Bot'}{@render avatar('size-5 shrink-0', thread.color)}{/if}<span class="truncate">{thread.kind === 'Topic' ? '# ' : ''}{thread.title}</span>
				{#if thread.kind === 'Topic' && owner}<button aria-label={`Return to ${owner.title}`} class="border-l border-border pl-2 text-muted-foreground" onclick={() => owner && select(owner)}><XIcon /></button>{/if}
			</span>
			<button class="grid size-8 shrink-0 place-items-center rounded-full bg-popover ring-1 ring-foreground/10" bind:this={toggle} aria-label="Sidebar" aria-expanded={visible} onclick={() => visible ? closePanel() : reveal(tab)}>
				{#if visible}<CaretRightIcon />{:else}<CaretLeftIcon />{/if}
			</button>
		</header>
		{#if thread.kind === 'Session'}<p class="truncate px-4 pb-2 text-xs text-muted-foreground">{thread.workspace} · {thread.status}</p>{/if}
		{#key thread}
			<div bind:this={feed} role="log" aria-label="Messages" class="min-h-0 flex-1 overflow-y-auto px-4">
				<ol class="mx-auto flex max-w-3xl flex-col gap-4 py-3">
					{#each thread.messages as message, index}
						{#if thread.kind === 'Topic' && index === 1}<li class="text-center text-xs text-muted-foreground">{thread.messages.length - 1} {thread.messages.length === 2 ? 'reply' : 'replies'}</li>{/if}
						<li data-message={index} tabindex="-1" class={['relative flex max-w-[94%] flex-col gap-1', message.user ? 'items-end self-end' : 'items-start', thread.kind === 'Topic' && !message.user && 'pl-8']}>
							{#if thread.kind === 'Topic' && !message.user && owner}{@render avatar('absolute top-1 left-0 size-6', owner.color)}{/if}
							{#if thread.kind === 'Session' && index === 1}<span class="mb-1 text-xs text-muted-foreground">2 steps ›</span>{/if}
							<div class={['leading-6', (message.user || thread.kind !== 'Session') && 'rounded-panel px-4 py-2.5', message.user ? 'border border-border bg-background' : thread.kind !== 'Session' && 'bg-muted']}>
								<DemoInline text={message.text} onlink={openFile} onpreview={openPreview} />
							</div>
							{#if message.workflow}
								<button class="flex w-full max-w-[21em] items-center gap-[0.6em] rounded-item border border-border bg-background px-[0.75em] py-[0.5em] text-left text-(length:--workflow-font-size) leading-snug hover:bg-muted" onclick={() => { workflowDetail = true; void reveal('Workflows'); }}>
									<span class="grid size-[2.2em] shrink-0 place-items-center rounded-item bg-primary/10 text-primary"><TreeStructureIcon class="size-[1.25em]" /></span>
									<span><strong>{workflow}</strong><small class="block text-muted-foreground">Running · 2/3 nodes</small></span><CaretRightIcon class="ml-auto" />
								</button>
							{/if}
							<div class="flex items-center gap-2 px-1 text-xs text-muted-foreground">{message.time}
								{#if !message.user && thread.kind !== 'Session'}
									<button aria-label="View message context" title="View context" onclick={() => { contextIndex = index; void reveal('Context'); }}><ChatsTeardropIcon class="size-3.5" /></button>
								{/if}
								{#if message.mark === 'Todo'}<button class="text-primary" aria-label="Open todo" onclick={() => { saved = 'Todo'; void reveal('Messages'); }}>● Todo</button>{/if}
							</div>
						</li>
					{/each}
				</ol>
			</div>
		{/key}
		<div class="mx-3 mt-2 mb-4 rounded-panel border border-border bg-background p-3 text-muted-foreground" aria-hidden="true">
			<span>{thread.kind === 'Topic' ? 'Reply in topic…' : 'Write a message…'}</span>
			<div class="mt-3 flex items-center gap-2"><PlusIcon /><DotsThreeIcon /><span class="ml-auto grid size-7 place-items-center rounded-full bg-muted"><ArrowUpIcon /></span></div>
		</div>
	</section>
	{#if visible}
		<aside bind:this={panel} tabindex="-1" aria-label="Conversation sidebar" class:aligned={tab === 'Files' || tab === 'Context' || tab === 'Search' || tab === 'Git'} class="panel flex min-w-0 flex-col border-l border-border bg-surface outline-none">
			{#key thread}
				<DemoPanel bind:query bind:filter bind:selected {thread} {contextIndex} bind:tab bind:file bind:saved bind:workflowDetail {url} {recent} onopenfile={openFile} onpreview={openPreview} onclearfiles={() => recent = []} onjump={jump} onopensession={select} onclose={closePanel} />
			{/key}
		</aside>
	{/if}
</div>

<style>
	.dashboard-demo { container-type: inline-size; --workflow-font-size: clamp(0.75rem, 1.1cqi, 0.875rem); }
	.nav { width: clamp(168px, 20%, 240px); }
	.panel { width: clamp(300px, 32%, 448px); }
	.label { display: flex; align-items: center; justify-content: space-between; height: 32px; padding-inline: 8px; font-size: 12px; font-weight: 500; color: var(--muted-foreground); }
	.label :global(svg) { width: 14px; }
	.row { display: flex; align-items: center; gap: 8px; width: 100%; min-height: 32px; padding: 4px 8px; border-radius: var(--radius-item); text-align: left; }
	.row:hover, .row[aria-current] { background: var(--muted); color: var(--foreground); }
	@container (width >= 900px) { .panel.aligned { width: min(calc(100cqw - clamp(168px, 20cqw, 240px) - 480px), clamp(360px, 40cqw, 640px)); min-width: 320px; } }
	@container (width < 900px) { .panel { position: absolute; inset: 0 0 0 auto; z-index: 2; width: min(448px, 100%); box-shadow: -8px 0 24px rgb(0 0 0 / 8%); } }
</style>
