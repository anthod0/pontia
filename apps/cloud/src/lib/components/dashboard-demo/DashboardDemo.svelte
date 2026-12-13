<script lang="ts">
	import SidebarSimpleIcon from 'phosphor-svelte/lib/SidebarSimpleIcon';
	import ArrowUpRightIcon from 'phosphor-svelte/lib/ArrowUpRightIcon';
	import HashIcon from 'phosphor-svelte/lib/HashIcon';
	import FunnelIcon from 'phosphor-svelte/lib/FunnelIcon';
	import NotePencilIcon from 'phosphor-svelte/lib/NotePencilIcon';
	import TimerIcon from 'phosphor-svelte/lib/TimerIcon';
	import BookmarkSimpleIcon from 'phosphor-svelte/lib/BookmarkSimpleIcon';
	import ArrowSquareOutIcon from 'phosphor-svelte/lib/ArrowSquareOutIcon';
	import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon';
	import FolderIcon from 'phosphor-svelte/lib/FolderIcon';
	import GitBranchIcon from 'phosphor-svelte/lib/GitBranchIcon';
	import DotsThreeVerticalIcon from 'phosphor-svelte/lib/DotsThreeVerticalIcon';
	import { ConversationFlow } from './conversationFlow';
	import CircleIcon from 'phosphor-svelte/lib/CircleIcon';
	import CheckCircleIcon from 'phosphor-svelte/lib/CheckCircleIcon';
	import CopyIcon from 'phosphor-svelte/lib/CopyIcon';
	import { onDestroy, tick } from 'svelte';
	import ArrowLeftIcon from 'phosphor-svelte/lib/ArrowLeftIcon';
	import ArrowUpIcon from 'phosphor-svelte/lib/ArrowUpIcon';
	import CaretLeftIcon from 'phosphor-svelte/lib/CaretLeftIcon';
	import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon';
	import TreeStructureIcon from 'phosphor-svelte/lib/TreeStructureIcon';
	import GearIcon from 'phosphor-svelte/lib/GearIcon';
	import PlusIcon from 'phosphor-svelte/lib/PlusIcon';
	import QuestionIcon from 'phosphor-svelte/lib/QuestionIcon';
	import BotAvatarMark from '../bot-story/BotAvatarMark.svelte';
	import DemoInline from './DemoInline.svelte';
	import DemoMessageMenu from './DemoMessageMenu.svelte';
	import ChatsTeardropIcon from 'phosphor-svelte/lib/ChatsTeardropIcon';
	import DemoPanel from './DemoPanel.svelte';
	import DemoPeerExchange from './DemoPeerExchange.svelte';
	import { bots, conversationBot, sessions, files, workflow, type Message, type Conversation, type Panel } from './mockData';

	let thread = $state.raw<Conversation>(bots[0]);
	let query = $state('archived');
	let filter = $state('All');
	let selected = $state.raw<Message | null>(null);
	let context = $state.raw<{ thread: Conversation; index: number } | null>(null);
	let highlighted = $state.raw<Message | null>(null);
	let highlightTimer: ReturnType<typeof setTimeout>;
	onDestroy(() => clearTimeout(highlightTimer));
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

	let owner = $derived(conversationBot(thread));
	const flow = new ConversationFlow();
	const view = $derived(flow.view(thread));

	$effect(() => {
		if (feed && view.messages.length > thread.messages.length) feed.scrollTop = feed.scrollHeight;
	});

	export function send() {
		void flow.send(thread, () => new Promise(resolve => setTimeout(resolve, 650)));
	}
	let badgeCount = $derived(1 + flow.saved(thread, 'Todo').length);

	function select(next: Conversation) {
		thread = next;
		context = null;
		highlighted = null;
		query = 'archived';
		filter = 'All';
		selected = null;
		tab = next.kind === 'Session' ? 'Files' : 'Messages';
		file = null;
		saved = 'Todo';
		workflowDetail = false;
		open = undefined;
	}
	function reveal(next: Panel) {
		tab = next;
		open = true;
	}
	function openFile(path: string) {
		recent = [path, ...recent.filter(item => item !== path)];
		file = path;
		reveal('Files');
	}
	function openPreview(target: string) {
		url = target;
		reveal('Preview');
	}
	function showContext(target: Conversation, index: number) {
		context = { thread: target, index };
		reveal('Context');
	}
	async function jump(target: Conversation, index: number) {
		if (target !== thread) {
			thread = target;
			file = null;
			workflowDetail = false;
		}
		if (width < 900) open = false;
		await tick();
		if (!feed) return;
		const row = feed.querySelector<HTMLElement>(`[data-message="${index}"]`);
		if (row) {
			highlighted = view.messages[index];
			clearTimeout(highlightTimer);
			highlightTimer = setTimeout(() => highlighted = null, 2000);
			feed.scrollTop += row.getBoundingClientRect().top - feed.getBoundingClientRect().top - (feed.clientHeight - row.clientHeight) / 2;
		}
	}
	function closePanel() {
		open = false;
	}
</script>

{#snippet avatar(size: string, color: string)}
	<span class={size}><BotAvatarMark shape="mochi" {color} /></span>
{/snippet}

{#snippet menu(message: Message, index: number)}
	<DemoMessageMenu actions={[
		{ label: 'Copy', icon: CopyIcon, run: () => navigator.clipboard.writeText(message.text) },
		{ label: 'Context', icon: ChatsTeardropIcon, run: () => showContext(thread, index) },
		{ label: flow.hasMark(message, 'Todo') ? 'Mark done' : 'Mark as todo', icon: flow.hasMark(message, 'Todo') ? CheckCircleIcon : CircleIcon, run: () => flow.toggleMark(message, 'Todo') },
		{ label: flow.hasMark(message, 'Bookmarks') ? 'Remove bookmark' : 'Bookmark', icon: BookmarkSimpleIcon, run: () => flow.toggleMark(message, 'Bookmarks') }
	]}>
		{#snippet trigger(props)}
			<button {...props} tabindex="-1" type="button" class="grid size-7 shrink-0 place-items-center self-end rounded-action text-muted-foreground opacity-0 transition-opacity pointer-coarse:opacity-100 group-hover:opacity-100 aria-expanded:opacity-100 hover:bg-muted hover:text-foreground" aria-label="More actions" title="More actions"><DotsThreeVerticalIcon class="size-4" weight="bold" /></button>
		{/snippet}
	</DemoMessageMenu>
{/snippet}

{#snippet todo()}
	<button tabindex="-1" type="button" class="inline-flex size-7 shrink-0 items-center justify-center self-end rounded-item text-primary hover:bg-muted" aria-label="Open todo" title="Todo" onclick={() => { saved = 'Todo'; reveal('Messages'); }}><span class="size-2 rounded-full bg-current"></span></button>
{/snippet}

<div class="dashboard-demo relative flex h-full overflow-hidden bg-surface text-left text-sm text-foreground" role="region" aria-labelledby="hero-demo-caption" bind:clientWidth={width}>
	<aside aria-label="Conversations" class="nav flex shrink-0 flex-col border-r border-border bg-background">
		<header class="flex h-14 shrink-0 items-center gap-3 border-b border-border px-4 font-semibold text-heading"><img src="/logo.svg" class="size-8" alt="" />Pontia<SidebarSimpleIcon class="ml-auto size-4" /></header>
		<nav tabindex="-1" class="min-h-0 flex-1 overflow-y-auto px-2">
			<div class="label mt-1 text-heading"><strong>Bots</strong><span class="actions"><ArrowUpRightIcon /><HashIcon /><PlusIcon /></span></div>
			{#each bots as bot}
				<button tabindex="-1" class="row h-12" aria-current={thread === bot ? 'page' : undefined} onclick={() => select(bot)}>{@render avatar('size-7 shrink-0', bot.color)}<i class="bot-dot"></i><strong class="font-semibold">{bot.title}</strong></button>
				{#if owner === bot && bot.topics.length}
					<div class="ml-5 border-l border-border pl-2">
						{#each bot.topics as item}
							<button tabindex="-1" class="row" aria-current={thread === item ? 'page' : undefined} onclick={() => select(item)}><span class="text-muted-foreground">#</span><span class="truncate" title={item.title}>{item.title}</span></button>
						{/each}
					</div>
				{/if}
			{/each}
			<div class="label mt-5"><span class="flex items-center gap-1">Sessions <CaretDownIcon /></span><span class="actions"><NotePencilIcon /><ArrowUpRightIcon /><FunnelIcon /></span></div>
			{#each sessions as item}
				<button tabindex="-1" class="row" aria-current={thread === item ? 'page' : undefined} onclick={() => select(item)}>
					<img class="size-4 shrink-0" src={`/client-logos/${item.client}.svg`} alt="" /><span class="truncate" title={item.title}>{item.title}</span><i class={["ml-auto size-2 shrink-0 rounded-full", item.status === "Working" ? "bg-busy" : item.status === "Completed" ? "bg-success" : "bg-interrupted"]}></i>
				</button>
			{/each}
		</nav>
		<div class="flex h-9 items-center gap-2 px-5 text-[13px]"><TimerIcon />Schedules</div>
		<div class="mb-3 flex h-9 items-center gap-2 px-5 text-[13px]"><GearIcon />Settings<QuestionIcon class="ml-auto" /></div>
	</aside>
	<section class="flex min-w-0 flex-1 flex-col" aria-label={thread.title}>
		<header class="flex h-12 shrink-0 items-center gap-2 px-4">
			<span class="flex h-8 min-w-0 items-center gap-1.5 rounded-chip border border-border bg-popover px-4">
				{#if owner}{@render avatar('size-5 shrink-0', owner.color)}{/if}
				<span title={owner?.title ?? thread.title} class={['truncate', thread.kind === 'Topic' && 'bot-name']}>{owner?.title ?? thread.title}</span>
			</span>
			{#if thread.kind === 'Topic' && owner}
				<span class="flex h-8 min-w-0 max-w-[28rem] items-center gap-0.5 rounded-chip border border-border bg-popover px-[3px]">
					<span class="flex h-[26px] min-w-0 items-center gap-1.5 rounded-chip px-2 text-heading"><span class="text-muted-foreground">#</span><span class="truncate" title={thread.title}>{thread.title}</span></span>
					<span class="h-4 w-px shrink-0 bg-border"></span>
					<button tabindex="-1" aria-label={`Return to ${owner.title} main chat`} title={`Return to ${owner.title} main chat`} class="grid size-6 shrink-0 place-items-center rounded-full text-muted-foreground hover:bg-muted hover:text-heading" onclick={() => owner && select(owner)}><ArrowLeftIcon class="size-3.5" /></button>
				</span>
			{/if}
			<button tabindex="-1" class={['relative mr-3 ml-auto grid size-8 shrink-0 place-items-center rounded-full ring-1 ring-foreground/10', visible ? 'bg-muted' : 'bg-popover']} aria-label="Sidebar" aria-expanded={visible} onclick={() => visible ? closePanel() : reveal(tab)}>
				{#if visible}<CaretRightIcon />{:else}<CaretLeftIcon />{/if}
				{#if owner}<span class="absolute -top-1 -right-1 grid h-4 min-w-4 place-items-center rounded-chip bg-primary-solid px-1 text-[10px] text-white">{badgeCount}</span>{/if}
			</button>
		</header>
		{#key thread}
			<div tabindex="-1" bind:this={feed} role="log" aria-label="Messages" class={['min-h-0 flex-1 overflow-y-auto', thread.kind === 'Topic' ? 'px-14' : thread.kind === 'Bot' ? 'px-9' : 'px-8']}>
				<ol class={['mx-auto flex max-w-3xl flex-col', thread.kind === 'Topic' ? 'gap-3.5 py-4' : 'gap-5 py-5']}>
					{#each view.messages as message, index}
						{@const peer = message.sender ? bots.find(bot => bot.title === message.sender) : undefined}
						{#if thread.kind === 'Topic' && index === 1}<li role="separator" class="flex items-center gap-3 text-xs text-muted-foreground before:h-px before:flex-1 before:bg-border/70 after:h-px after:flex-1 after:bg-border/70">End of imported context</li><li class="text-center text-xs text-muted-foreground">{view.messages.length - 1} {view.messages.length === 2 ? 'reply' : 'replies'} · December 10</li>{/if}
						{#if thread.kind === 'Session'}
							<li data-message={index} class={['flex min-w-0 flex-col gap-1.5', message.user ? 'ml-auto max-w-[min(95%,720px)] items-end' : 'w-full items-start']}>
								{#if index === 1}<span class="my-2 text-sm text-muted-foreground">2 steps ›</span>{/if}
								<div class={message.user ? 'rounded-item border border-border bg-background px-4 py-3 text-13 leading-relaxed text-heading' : 'w-full text-sm leading-[1.85]'}>
									<DemoInline text={message.text} onlink={openFile} onpreview={openPreview} />
								</div>
								<div class="flex items-center gap-0.5 text-xs text-muted-foreground">
									{#if !message.user && thread.status === 'Waiting for input' && index === thread.messages.length - 1}<span class="px-1">Waiting for interaction</span>{/if}
									<time class="px-1 tabular-nums">{message.time}</time><span class="grid size-7 place-items-center" aria-hidden="true"><CopyIcon class="size-3.5" /></span>
								</div>
							</li>
						{:else if peer}
							<li data-message={index} data-highlighted={highlighted === message || undefined} class="rounded-panel data-highlighted:ring-2 data-highlighted:ring-primary/50"><DemoPeerExchange {peer} text={message.text} inTopic={thread.kind === 'Topic'}>{@render menu(message, index)}</DemoPeerExchange></li>
						{:else}
							<li data-message={index} data-highlighted={highlighted === message || undefined} class={['group flex min-w-0 gap-1', message.user ? 'justify-end' : 'justify-start']}>
								{#if message.user}{@render menu(message, index)}{#if flow.hasMark(message, 'Todo')}{@render todo()}{/if}{/if}
								<div class="max-w-[90%] min-w-0 space-y-2">
									<div class={['rounded-panel px-4 py-3 text-sm break-words transition-shadow group-data-highlighted:ring-2 group-data-highlighted:ring-primary/50', message.user ? 'border border-border bg-background leading-6' : 'bg-muted leading-[1.85]']}>
										<DemoInline text={message.text} code={message.user ? undefined : 'bg-background text-primary'} onlink={openFile} onpreview={openPreview} />
									</div>
									<div class={['-mt-1 flex flex-wrap items-center gap-2 text-xs text-muted-foreground', message.user ? 'justify-end' : 'justify-start']}>
										{#if flow.hasMark(message, 'Bookmarks')}<BookmarkSimpleIcon class="size-3" weight="fill" /><span class="sr-only">Bookmarked</span>{/if}<time class="px-1 tabular-nums">{message.time}</time>
									</div>
								</div>
								{#if !message.user}{#if flow.hasMark(message, 'Todo')}{@render todo()}{/if}{@render menu(message, index)}{/if}
							</li>
						{/if}
						{#if message.workflow}
							<li class="flex justify-start">
								<div class="w-full max-w-sm space-y-1">
									<button tabindex="-1" class="flex w-full max-w-sm items-center gap-3 rounded-panel border border-border bg-background p-3 text-left transition-colors hover:bg-muted" onclick={() => { workflowDetail = true; reveal('Workflows'); }}>
										<span class="grid size-9 shrink-0 place-items-center rounded-item bg-primary/10 text-primary"><TreeStructureIcon class="size-5" /></span>
										<span class="min-w-0 flex-1"><span class="block text-xs font-medium text-muted-foreground">Running</span><span class="block truncate text-sm font-medium text-heading">{workflow}</span><span class="block text-11 text-muted-foreground tabular-nums">2/3 nodes</span></span>
										<ArrowSquareOutIcon class="size-4 shrink-0 text-muted-foreground" />
									</button>
									<div class="flex justify-start px-1 text-xs text-muted-foreground"><time class="px-1 tabular-nums">{message.time}</time></div>
								</div>
							</li>
						{/if}
					{/each}
					{#if view.pending && thread.kind !== 'Session'}
						<li aria-hidden="true" class="w-fit rounded-panel bg-muted px-4 py-3 text-sm text-muted-foreground"><span class="animate-pulse">•••</span></li>
					{/if}
				</ol>
			</div>
		{/key}
		<div class={['mx-auto mt-2 w-full max-w-3xl shrink-0 pb-4', thread.kind === 'Topic' ? 'px-14' : thread.kind === 'Bot' ? 'px-9' : 'px-8']}>
			{#if thread.kind === 'Session'}
				<div class="mb-2 flex items-center gap-2 overflow-hidden whitespace-nowrap px-2 font-mono text-[11px] text-muted-foreground">
					<img class="size-3.5" src={`/client-logos/${thread.client}.svg`} alt="" />{thread.client === 'codex' ? 'Codex' : 'Claude Code'}<FolderIcon />{thread.workspace}<GitBranchIcon />main <span class="text-success">+1</span><span class="text-busy">~1</span><span class="truncate">{thread.client === 'codex' ? 'GPT-5' : 'Claude Sonnet'}</span><DotsThreeVerticalIcon class="ml-auto shrink-0" />
				</div>
			{/if}
			<div class={['border border-border bg-background p-1.5 text-muted-foreground', thread.kind === 'Topic' ? 'rounded-panel' : 'rounded-3xl']}>
				{#if thread.kind === 'Topic' && owner}
					<div class="flex min-w-0 items-center gap-1.5 px-2 pt-1 text-13 leading-5">
						<span class="inline-grid w-3 shrink-0 place-items-center"><HashIcon weight="bold" class="size-3.5 text-primary" /></span><span class="truncate" title={thread.title}>{thread.title}</span>
						<button tabindex="-1" type="button" class="relative ml-auto -mr-1 grid size-5 shrink-0 place-items-center rounded-full text-muted-foreground/60 hover:bg-foreground/8 hover:text-foreground" aria-label="Back to chat" title="Back to chat" onclick={() => owner && select(owner)}><ArrowLeftIcon class="size-3" /></button>
					</div>
				{/if}
				<div data-composer class={['flex min-h-9 items-center gap-2 pl-2', thread.kind === 'Topic' && 'flex-wrap']}><PlusIcon class="size-5 shrink-0" />
					<output aria-label="Next message" class={['min-w-0 flex-1 text-base', view.prompt && 'text-foreground', thread.kind === 'Topic' && 'order-first basis-full py-2']}>{view.prompt || (view.pending ? 'Waiting for reply…' : 'Conversation complete')}</output>
					<button tabindex="-1" type="button" onclick={send} disabled={!view.prompt} class="ml-auto flex h-9 shrink-0 items-center gap-1 rounded-full bg-primary-solid px-3 font-medium text-white disabled:bg-muted disabled:text-muted-foreground">Send <ArrowUpIcon /></button>
				</div>
			</div>
		</div>
	</section>
	{#if visible}
		<aside aria-label="Conversation sidebar" class="panel flex min-w-0 flex-col border-l border-border bg-surface outline-none">
			{#key thread}
				<DemoPanel {flow} bind:query bind:filter bind:selected {thread} {context} bind:tab bind:file bind:saved bind:workflowDetail {url} {recent} onopenfile={openFile} onpreview={openPreview} onclearfiles={() => recent = []} oncontext={showContext} onjump={jump} onopensession={select} onclose={closePanel} />
			{/key}
		</aside>
	{/if}
</div>

<style>
	.dashboard-demo { container-type: inline-size; cursor: default; }
	.dashboard-demo :global(button:is(:disabled, [aria-disabled="true"])) { cursor: default; }
	.nav { width: min(240px, 24%); }
	.nav nav > .row:not(.h-12) { padding-right: 14px; }
	.panel { width: min(calc(100cqw - min(240px, 24cqw) - 480px), clamp(360px, 40cqw, 640px)); min-width: 300px; }
	.label { display: flex; align-items: center; justify-content: space-between; height: 32px; padding-inline: 8px; font-size: 12px; font-weight: 500; color: var(--muted-foreground); }
	.label :global(svg) { width: 14px; }
	.row { position: relative; display: flex; align-items: center; gap: 8px; width: 100%; min-height: 32px; padding: 4px 8px; border-radius: var(--radius-item); text-align: left; }
	.row:hover, .row[aria-current] { background: var(--muted); color: var(--foreground); }
	.actions { display: flex; gap: 14px; align-items: center; }
	.bot-dot { position: absolute; top: 5px; left: 29px; width: 8px; height: 8px; border-radius: 50%; background: var(--primary); }
	section[aria-label] { container-type: inline-size; }
	@container (width <= 480px) { .bot-name { display: none; } }
	@container (width < 900px) { .panel { position: absolute; inset: 0 0 0 auto; z-index: 2; width: min(448px, 100%); box-shadow: -8px 0 24px rgb(0 0 0 / 8%); } }
</style>
