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
	import CopyIcon from 'phosphor-svelte/lib/CopyIcon';
	import { tick } from 'svelte';
	import XIcon from 'phosphor-svelte/lib/XIcon';
	import ArrowUpIcon from 'phosphor-svelte/lib/ArrowUpIcon';
	import CaretLeftIcon from 'phosphor-svelte/lib/CaretLeftIcon';
	import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon';
	import TreeStructureIcon from 'phosphor-svelte/lib/TreeStructureIcon';
	import GearIcon from 'phosphor-svelte/lib/GearIcon';
	import PlusIcon from 'phosphor-svelte/lib/PlusIcon';
	import QuestionIcon from 'phosphor-svelte/lib/QuestionIcon';
	import BotAvatarMark from '../bot-story/BotAvatarMark.svelte';
	import DemoInline from './DemoInline.svelte';
	import DemoPanel from './DemoPanel.svelte';
	import { bots, conversationBot, savedMessages, sessions, files, workflow, type Message, type Conversation, type Panel } from './mockData';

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
	const flow = new ConversationFlow();
	const view = $derived(flow.view(thread));

	$effect(() => {
		if (feed && view.messages.length > thread.messages.length) feed.scrollTop = feed.scrollHeight;
	});

	function send(event: SubmitEvent & { currentTarget: HTMLFormElement }) {
		event.preventDefault();
		event.currentTarget.focus({ preventScroll: true });
		void flow.send(thread, () => new Promise(resolve => setTimeout(resolve, 650)));
	}
	let badgeCount = $derived(1 + (owner ? savedMessages(owner, 'Todo').length : 0));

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
		<header class="flex h-14 shrink-0 items-center gap-3 border-b border-border px-4 font-semibold text-heading"><img src="/logo.svg" class="size-8" alt="" />Pontia<SidebarSimpleIcon class="ml-auto size-4" /></header>
		<nav class="min-h-0 flex-1 overflow-y-auto px-2">
			<div class="label mt-1 text-heading"><strong>Bots</strong><span class="actions"><ArrowUpRightIcon /><HashIcon /><PlusIcon /></span></div>
			{#each bots as bot}
				<button class="row h-12" aria-current={thread === bot ? 'page' : undefined} onclick={() => select(bot)}>{@render avatar('size-7 shrink-0', bot.color)}<i class="bot-dot"></i><strong class="font-semibold">{bot.title}</strong></button>
				{#if owner === bot && bot.topics.length}
					<div class="ml-5 border-l border-border pl-2">
						{#each bot.topics as item}
							<button class="row" aria-current={thread === item ? 'page' : undefined} onclick={() => select(item)}><span class="text-muted-foreground">#</span><span class="truncate">{item.title}</span></button>
						{/each}
					</div>
				{/if}
			{/each}
			<div class="label mt-5"><span class="flex items-center gap-1">Sessions <CaretDownIcon /></span><span class="actions"><NotePencilIcon /><ArrowUpRightIcon /><FunnelIcon /></span></div>
			{#each sessions as item}
				<button class="row" aria-current={thread === item ? 'page' : undefined} onclick={() => select(item)}>
					<img class="size-4 shrink-0" src={`/client-logos/${item.client}.svg`} alt="" /><span class="truncate">{item.title}</span><i class={["ml-auto size-2 shrink-0 rounded-full", item.status === "Working" ? "bg-busy" : item.status === "Completed" ? "bg-success" : "bg-interrupted"]}></i>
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
				<span class={['truncate', thread.kind === 'Topic' && 'bot-name']}>{owner?.title ?? thread.title}</span>
			</span>
			{#if thread.kind === 'Topic' && owner}
				<span class="flex h-8 min-w-0 items-center gap-1.5 rounded-chip border border-border bg-popover px-2">
					<span class="text-muted-foreground">#</span><span class="truncate">{thread.title}</span>
					<button aria-label={`Return to ${owner.title}`} class="border-l border-border pl-2 text-muted-foreground" onclick={() => owner && select(owner)}><XIcon /></button>
				</span>
			{/if}
			<button class={['relative mr-3 ml-auto grid size-8 shrink-0 place-items-center rounded-full ring-1 ring-foreground/10', visible ? 'bg-muted' : 'bg-popover']} bind:this={toggle} aria-label="Sidebar" aria-expanded={visible} onclick={() => visible ? closePanel() : reveal(tab)}>
				{#if visible}<CaretRightIcon />{:else}<CaretLeftIcon />{/if}
				{#if owner}<span class="absolute -top-1 -right-1 grid h-4 min-w-4 place-items-center rounded-chip bg-primary-solid px-1 text-[10px] text-white">{badgeCount}</span>{/if}
			</button>
		</header>
		{#key thread}
			<div bind:this={feed} role="log" aria-label="Messages" class={['min-h-0 flex-1 overflow-y-auto', thread.kind === 'Topic' ? 'px-14' : thread.kind === 'Bot' ? 'px-9' : 'px-8']}>
				<ol class="mx-auto flex max-w-3xl flex-col gap-5 py-5">
					{#each view.messages as message, index}
						{#if thread.kind === 'Topic' && index === 1}<li class="flex items-center gap-3 text-xs text-muted-foreground before:h-px before:flex-1 before:bg-border after:h-px after:flex-1 after:bg-border">End of imported context</li><li class="text-center text-xs text-muted-foreground">{view.messages.length - 1} {view.messages.length === 2 ? 'reply' : 'replies'} · December 10</li>{/if}
						<li data-message={index} tabindex="-1" class={['group relative flex w-fit min-w-0 max-w-[90%] flex-col gap-1', message.user ? 'items-end self-end' : 'items-start']}>
							{#if thread.kind === 'Session' && index === 1}<span class="my-2 text-sm text-muted-foreground">2 steps ›</span>{/if}
							<div class={['leading-6', (message.user || thread.kind !== 'Session') && 'rounded-panel px-4 py-3', message.user ? 'border border-border bg-background' : thread.kind !== 'Session' && 'bg-muted']}>
								{#if message.sender}<strong class="block text-xs font-medium text-primary">{message.sender}</strong>{/if}
								<DemoInline text={message.text} onlink={openFile} onpreview={openPreview} />
							</div>
							<div class="flex items-center gap-2 px-1 text-xs text-muted-foreground">{#if message.mark === 'Bookmarks'}<BookmarkSimpleIcon class="size-3" weight="fill" />{/if}{#if thread.kind === 'Session' && !message.user && thread.status === 'Waiting for input' && index === thread.messages.length - 1}Waiting for interaction · {/if}{message.time}{#if thread.kind === 'Session'}<CopyIcon class="size-3" />{/if}
								{#if !message.user && thread.kind !== 'Session'}
									<button class="opacity-0 group-hover:opacity-100 focus-visible:opacity-100" aria-label="View message context" title="View context" onclick={() => { contextIndex = index; void reveal('Context'); }}><DotsThreeVerticalIcon class="size-3.5" /></button>
								{/if}
								{#if message.mark === 'Todo'}<button class="absolute bottom-0 left-full grid size-7 place-items-center text-primary" aria-label="Open todo" onclick={() => { saved = 'Todo'; void reveal('Messages'); }}><i class="size-2 rounded-full bg-current"></i></button>{/if}
							</div>
						</li>
						{#if message.workflow}
							<li class="w-full max-w-sm space-y-1">
								<button class="flex w-full max-w-sm items-center gap-3 rounded-panel border border-border bg-background p-3 text-left text-sm leading-snug hover:bg-muted" onclick={() => { workflowDetail = true; void reveal('Workflows'); }}>
									<span class="grid size-9 shrink-0 place-items-center rounded-item bg-primary/10 text-primary"><TreeStructureIcon class="size-[1.25em]" /></span>
									<span class="min-w-0"><small class="block font-medium text-muted-foreground">Running</small><strong class="block truncate font-medium">{workflow}</strong><small class="block text-muted-foreground">2/3 nodes</small></span><ArrowSquareOutIcon class="ml-auto shrink-0" />
								</button>
								<div class="px-1 text-xs text-muted-foreground">{message.time}</div>
							</li>
						{/if}
					{/each}
				</ol>
			</div>
		{/key}
		<div class={['mx-auto mt-2 w-full max-w-3xl shrink-0 pb-4', thread.kind === 'Topic' ? 'px-14' : thread.kind === 'Bot' ? 'px-9' : 'px-8']}>
			{#if thread.kind === 'Session'}
				<div class="mb-2 flex items-center gap-2 overflow-hidden whitespace-nowrap px-2 font-mono text-[11px] text-muted-foreground">
					<img class="size-3.5" src={`/client-logos/${thread.client}.svg`} alt="" />{thread.client === 'codex' ? 'Codex' : 'Claude Code'}<FolderIcon />{thread.workspace}<GitBranchIcon />main <span class="text-success">+1</span><span class="text-busy">~1</span><span class="truncate">{thread.client === 'codex' ? 'GPT-5' : 'Claude Sonnet'}</span><DotsThreeVerticalIcon class="ml-auto shrink-0" />
				</div>
			{/if}
			<!-- svelte-ignore a11y_no_noninteractive_element_interactions (Enter sends the next prompt while focus stays on the composer between turns.) -->
			<form tabindex="-1" onsubmit={send} onkeydown={(event) => {
				if (event.key === 'Enter' && !(event.target instanceof HTMLButtonElement)) {
					event.preventDefault();
					if (!event.repeat) event.currentTarget.requestSubmit();
				}
			}} class={['border border-border bg-background p-1.5 text-muted-foreground outline-none', thread.kind === 'Topic' ? 'rounded-panel' : 'rounded-3xl']}>
				{#if thread.kind === 'Topic'}
					<div class="flex items-center gap-1.5 px-2 pt-1 text-[13px]"><HashIcon class="text-primary" />{thread.title}</div>
				{/if}
				<div class={['flex min-h-9 items-center gap-2 pl-2', thread.kind === 'Topic' && 'flex-wrap']}><PlusIcon class="size-5 shrink-0" />
					<textarea aria-label="Next message" readonly rows="1" value={view.prompt} disabled={!view.pending && !view.prompt} placeholder={view.pending ? 'Waiting for reply…' : 'Conversation complete'} class={['min-w-0 flex-1 resize-none bg-transparent text-base text-foreground [field-sizing:content] focus-visible:outline-primary', thread.kind === 'Topic' && 'order-first basis-full py-2']}></textarea>
					<button type="submit" disabled={!view.prompt} class="ml-auto flex h-9 shrink-0 items-center gap-1 rounded-full bg-primary-solid px-3 font-medium text-white disabled:bg-muted disabled:text-muted-foreground">Send <ArrowUpIcon /></button>
				</div>
			</form>
		</div>
	</section>
	{#if visible}
		<aside bind:this={panel} tabindex="-1" aria-label="Conversation sidebar" class="panel flex min-w-0 flex-col border-l border-border bg-surface outline-none">
			{#key thread}
				<DemoPanel {flow} bind:query bind:filter bind:selected {thread} {contextIndex} bind:tab bind:file bind:saved bind:workflowDetail {url} {recent} onopenfile={openFile} onpreview={openPreview} onclearfiles={() => recent = []} onjump={jump} onopensession={select} onclose={closePanel} />
			{/key}
		</aside>
	{/if}
</div>

<style>
	.dashboard-demo { container-type: inline-size; }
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
