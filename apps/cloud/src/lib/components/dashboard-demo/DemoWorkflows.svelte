<script lang="ts">
	import ArrowElbowDownRightIcon from 'phosphor-svelte/lib/ArrowElbowDownRightIcon';
	import ArrowSquareOutIcon from 'phosphor-svelte/lib/ArrowSquareOutIcon';
	import ArrowLeftIcon from 'phosphor-svelte/lib/ArrowLeftIcon';
	import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon';
	import CaretUpIcon from 'phosphor-svelte/lib/CaretUpIcon';
	import CheckCircleIcon from 'phosphor-svelte/lib/CheckCircleIcon';
	import ClockIcon from 'phosphor-svelte/lib/ClockIcon';
	import FolderIcon from 'phosphor-svelte/lib/FolderIcon';
	import PauseIcon from 'phosphor-svelte/lib/PauseIcon';
	import QuotesIcon from 'phosphor-svelte/lib/QuotesIcon';
	import StopIcon from 'phosphor-svelte/lib/StopIcon';
	import DemoTab from './DemoTab.svelte';
	import * as Tabs from '$lib/components/ui/tabs';
	import { workflow, sessions, type Conversation } from './mockData';

	let { detail = $bindable(), thread, onopensession }: { detail: boolean; thread: Conversation; onopensession: (session: Conversation) => void } = $props();
	let expanded = $state<string | null>(null);
	type DemoNode = {
		id: string;
		title: string;
		session: Conversation | null;
		done: boolean;
		inputs: string[];
		client: string;
	};
	const stages: { phase: string; nodes: DemoNode[] }[] = [
		{ phase: 'Prepare', nodes: [
			{ id: 'layout', title: sessions[0].title, session: sessions[0], done: true, inputs: [], client: 'Codex' },
			{ id: 'focus', title: sessions[1].title, session: sessions[1], done: true, inputs: [], client: 'Claude Code' }
		] },
		{ phase: 'Review', nodes: [
			{ id: 'review', title: 'Review the walkthrough', session: null, done: false, inputs: ['layout', 'focus'], client: 'Codex' }
		] }
	];
	const nodes = stages.flatMap(stage => stage.nodes);
	const completed = nodes.filter(node => node.done).length;
</script>

{#snippet status()}
	<span class="inline-flex shrink-0 items-center gap-1.5 text-xs font-medium text-busy"><span class="size-1.5 rounded-full bg-current"></span>Running</span>
{/snippet}

{#snippet progress()}
	<div class="flex h-[0.3em] gap-0.5" role="img" aria-label={completed + ' of ' + nodes.length + ' nodes complete'}>
		{#each nodes as node}<span class={['flex-1 rounded-[1px]', node.done ? 'bg-success' : 'bg-busy']}></span>{/each}
	</div>
{/snippet}

<div class="flex h-full min-h-0 flex-col text-sm leading-snug">
	{#if detail}
		<div class="flex min-h-[3.1em] shrink-0 items-center gap-1 px-2 text-xs whitespace-nowrap text-heading">
			<button tabindex="-1" class="mr-auto inline-flex items-center gap-1 rounded-action px-1 py-1 hover:bg-muted" onclick={() => { detail = false; expanded = null; }}><ArrowLeftIcon />All workflows</button>
			<span class="inline-flex items-center gap-1"><QuotesIcon />Quote</span>
			<span class="inline-flex items-center gap-1 rounded-full border border-border bg-background px-2 py-1"><PauseIcon weight="fill" />Pause</span>
			<span class="inline-flex items-center gap-1 text-muted-foreground"><StopIcon weight="fill" />Cancel</span>
		</div>
		<header class="shrink-0 border-b border-border px-[1.1em] pt-1 pb-[1em]">
			<div class="mb-[0.65em] flex items-start justify-between gap-2"><h3 class="text-[1.08em] font-semibold text-heading">{workflow}</h3><span class="text-[0.87em]">{@render status()}</span></div>
			{@render progress()}
			<div class="mt-1.5 flex flex-wrap items-center gap-x-1.5 text-[0.87em] text-muted-foreground">
				<span>{completed} of {nodes.length} done</span> · <span>1 active</span> · <span class="inline-flex items-center gap-1"><ClockIcon />8m</span> · <span class="inline-flex items-center gap-1"><FolderIcon />atlas-studio</span>
			</div>
		</header>
		<div tabindex="-1" class="min-h-0 flex-1 overflow-y-auto overscroll-contain">
			{#each stages as stage, index}
				<section class="border-b border-border last:border-0">
					<div class="sticky top-0 z-1 flex h-[2.6em] items-center gap-1.5 bg-surface px-[1.3em] text-[0.87em] text-muted-foreground">
						<strong class="font-semibold text-foreground">Stage {index + 1}</strong> · {stage.phase}
						{#if stage.nodes.length > 1} · {stage.nodes.length} in parallel{/if}
						<span class="ml-auto tabular-nums">{stage.nodes.filter(node => node.done).length}/{stage.nodes.length}</span>
					</div>
					<div class="px-[0.55em] pb-1">
						{#each stage.nodes as node}
							<div class={['rounded-item', expanded === node.id ? 'bg-selected' : 'hover:bg-muted']}>
								<button tabindex="-1" class="grid w-full grid-cols-[1.15em_minmax(0,1fr)_1em] items-start gap-[0.65em] p-[0.6em] text-left" aria-expanded={expanded === node.id} onclick={() => expanded = expanded === node.id ? null : node.id}>
									<span class="grid h-[1.4em] place-items-center">{#if node.done}<CheckCircleIcon weight="fill" class="size-[1.15em] text-success" />{:else}<span class="size-3.5 rounded-full bg-busy ring-2 ring-busy/25"></span>{/if}</span>
									<span class="min-w-0">
										<span class="flex items-baseline gap-1"><span class="flex-1 truncate font-medium text-heading" title={node.title}>{node.title}</span><span class={['text-[0.87em] font-medium', node.done ? 'text-success' : 'text-busy']}>{node.done ? 'Done' : 'Running'}</span></span>
										<span class="mt-0.5 flex flex-wrap items-center gap-1 text-[0.82em] text-muted-foreground"><code class="text-foreground">{node.id}</code>{#if node.inputs.length} · <ArrowElbowDownRightIcon /><code>{node.inputs.join(', ')}</code>{/if}{#if thread === node.session} · <span class="text-primary">This session</span>{/if}</span>
									</span>
									<span class="grid h-[1.5em] place-items-center text-muted-foreground">{#if expanded === node.id}<CaretUpIcon />{:else}<CaretDownIcon />{/if}</span>
								</button>
								{#if expanded === node.id}
									<dl class="-mx-1 grid grid-cols-[5em_1fr] items-center gap-x-2 gap-y-1.5 pt-1 pr-2 pb-3 pl-[2.6em] text-[0.87em]">
										<dt>Session</dt><dd class="flex items-center gap-1.5"><span class={['size-1.5 rounded-full', node.done ? 'bg-inactive' : 'bg-busy']}></span>{node.done ? 'Exited' : 'Working'}</dd>
										<dt>Client</dt><dd class="flex items-center gap-1.5"><img class="size-[1em]" alt="" src={node.client === 'Codex' ? '/client-logos/codex.svg' : '/client-logos/claude-code.svg'} />{node.client}</dd>
										<dt>Model</dt><dd>{node.client === 'Codex' ? 'GPT-5' : 'Claude Sonnet'}</dd>
										<dt>Profile</dt><dd>Atlas Studio</dd>
										<dt>{node.inputs.length ? 'Inputs' : 'Feeds into'}</dt>
										<dd class="flex flex-wrap gap-1">
											{#each nodes.filter(other => node.inputs.includes(other.id) || other.inputs.includes(node.id)) as related}
												<button tabindex="-1" class="inline-flex items-center gap-1 rounded-chip bg-muted px-1.5 py-0.5 font-mono" onclick={() => expanded = related.id}><span class={['size-1 rounded-full', related.done ? 'bg-success' : 'bg-busy']}></span>{related.id}</button>
											{/each}
										</dd>
									</dl>
									{#if node.session}
										<button tabindex="-1" class="mb-3 ml-[2.6em] inline-flex items-center gap-1 rounded-full border border-border bg-background px-2 py-0.5 text-[0.87em]" onclick={() => onopensession(node.session!)}><ArrowSquareOutIcon />Open session</button>
									{/if}
								{/if}
							</div>
						{/each}
					</div>
				</section>
			{/each}
		</div>
	{:else}
		<Tabs.Root value="active" class="min-w-0 flex-col gap-3 p-3">
			<Tabs.List aria-label="Workflows" class="h-[30px] self-start rounded-full! p-0.5">
				<DemoTab value="active" class="h-full rounded-full! px-2.5 text-xs">Active <span class="text-muted-foreground">1</span></DemoTab>
				<DemoTab value="finished" class="h-full rounded-full! px-2.5 text-xs">Finished <span class="text-muted-foreground">0</span></DemoTab>
			</Tabs.List>
			<Tabs.Content tabindex={-1} value="active" class="-mx-1 grid grid-cols-[minmax(0,1fr)_2.75rem] items-center rounded-item hover:bg-muted">
				<button tabindex="-1" class="min-w-0 space-y-1.5 rounded-item px-2 py-2.5 text-left" onclick={() => { expanded = null; detail = true; }}>
					<span class="flex items-center gap-1"><strong class="min-w-0 flex-1 truncate font-medium text-heading">{workflow}</strong>{@render status()}</span>
					{@render progress()}
					<span class="block truncate text-xs text-muted-foreground">{completed}/{nodes.length} done · 1 active · Review · 8m</span>
				</button>
				<QuotesIcon class="justify-self-center" />
			</Tabs.Content>
			<Tabs.Content tabindex={-1} value="finished" class="px-1 text-muted-foreground">last 7 days</Tabs.Content>
		</Tabs.Root>
	{/if}
</div>

<style>
	dt { color: var(--muted-foreground); }
</style>
