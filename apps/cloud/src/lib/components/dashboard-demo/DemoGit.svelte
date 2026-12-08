<script lang="ts">
	import FolderIcon from 'phosphor-svelte/lib/FolderIcon';
	import GitBranchIcon from 'phosphor-svelte/lib/GitBranchIcon';
	import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon';
	import ArrowCounterClockwiseIcon from 'phosphor-svelte/lib/ArrowCounterClockwiseIcon';
	import DotsThreeVerticalIcon from 'phosphor-svelte/lib/DotsThreeVerticalIcon';
	import PlusIcon from 'phosphor-svelte/lib/PlusIcon';
	import CheckIcon from 'phosphor-svelte/lib/CheckIcon';
	import ArrowLeftIcon from 'phosphor-svelte/lib/ArrowLeftIcon';
	import CaretUpIcon from 'phosphor-svelte/lib/CaretUpIcon';
	import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon';
	import type FileIcon from 'phosphor-svelte/lib/FileIcon';
	import { Button } from '$lib/components/ui/button';
	import DemoMarkdownLine from './DemoMarkdownLine.svelte';
	import { gitChanges as changes } from './mockData';
	let { session }: { session: boolean } = $props();
	const commits = [
		{ title: 'Restore focus when a project closes', sha: 'a41c7f2', time: '1m ago' },
		{ title: 'Add the project directory', sha: '9d21b8e', time: '3m ago' }
	];
	let selected = $state<number | null>(null);
	let changesOpen = $state(true);
	let historyOpen = $state(true);
	let file = $derived(selected === null ? null : changes[selected]);
</script>
{#snippet icon(Icon: typeof FileIcon, label: string, action?: () => void, disabled = false)}
	<Button variant="ghost" size="icon-sm" class="rounded-full p-0" aria-label={label} title={label} aria-disabled={!action || disabled} {disabled} onclick={action}><Icon class="size-4" /></Button>
{/snippet}
{#snippet stats(item: typeof changes[number])}
	<span class="added">+{item.additions}</span>{#if item.deletions}<span class="deleted">−{item.deletions}</span>{/if}
{/snippet}
{#snippet stageActions()}
	<span class="flex items-center gap-0.5">
		{#each [[ArrowCounterClockwiseIcon, 'Discard changes'], [PlusIcon, 'Stage changes']] as const as [Icon, label]}
			<Button variant="ghost" size="icon-xs" class="rounded-full text-muted-foreground hover:bg-border hover:text-heading" aria-disabled="true" aria-label={label} title={label}><Icon class="size-3.5" /></Button>
		{/each}
	</span>
{/snippet}

<div class="git flex min-h-0 flex-1 flex-col">
	{#if file && selected !== null}
		<header class="flex h-[52px] shrink-0 items-center gap-2 border-b px-2">
			{@render icon(ArrowLeftIcon, 'Back to changes', () => selected = null)}
			<div class="min-w-0 flex-1"><h2 class="flex items-center gap-1.5 text-[13px] font-medium text-heading"><span class={['font-mono text-[11px]', file.status === 'A' ? 'added' : 'modified']}>{file.status}</span><span class="truncate">{file.name}</span></h2>
			<div class="flex gap-1 text-[11px] text-muted-foreground">Unstaged · {selected + 1} / {changes.length} · <span class="truncate font-mono">{file.dir}</span></div></div>
			<span class="flex gap-1.5 font-mono text-xs tabular-nums">{@render stats(file)}</span>
			{@render icon(CaretUpIcon, 'Previous file', () => selected = selected! - 1, selected === 0)}
			{@render icon(CaretDownIcon, 'Next file', () => selected = selected! + 1, selected === changes.length - 1)}
			{@render icon(ArrowClockwiseIcon, 'Refresh')}
		</header>
		<div class="min-h-0 flex-1 overflow-auto overscroll-contain font-mono text-xs leading-5"><div class="min-w-max">
			<div class="flex bg-muted/70 text-muted-foreground"><span class="w-[4ch]"></span><span class="px-3 py-0.5">{file.header}</span></div>
			{#each file.rows as row}
				<div class="diff-row flex" data-mark={row.mark}>
					<span class="gutter sticky left-0 w-[4ch] shrink-0 pr-[0.5ch] text-right text-[11px] text-muted-foreground/70 tabular-nums">{row.number}</span>
					<span class="mark w-5 shrink-0 text-center">{row.mark === '-' ? '−' : row.mark}</span><span class="pr-4 whitespace-pre">{#each row.tokens as token}{#if file.name.endsWith('.md')}<DemoMarkdownLine line={token.text} />{:else if token.tone === 'word'}<mark class="word">{token.text}</mark>{:else if token.tone === 'tag'}<span class="tag">{token.text}</span>{:else}{token.text}{/if}{/each}</span>
				</div>
			{/each}
		</div></div>
	{:else}
		<header class="flex h-11 shrink-0 items-center gap-1 border-b pr-2.5 pl-2 max-lg:h-[52px]">
			{#if !session}<button aria-disabled="true" class="flex h-7 min-w-0 items-center gap-2 rounded-chip px-2 text-[13px] font-medium text-heading hover:bg-muted"><FolderIcon class="size-3.5 text-muted-foreground" /><span class="truncate">atlas-studio</span><CaretDownIcon class="size-4 text-muted-foreground" /></button><span class="mx-1 h-4 w-px bg-border"></span>{/if}
			<span class="flex h-7 items-center gap-1.5 rounded-chip px-2 font-mono text-xs font-medium"><GitBranchIcon class="size-3.5 text-muted-foreground" />main</span>
			{#if session}<span class="upstream truncate font-mono text-[11px] text-muted-foreground">→ origin/main</span>{/if}
			<span class="flex-1"></span>{@render icon(ArrowClockwiseIcon, 'Refresh')}
			<Button variant="ghost" size="icon-sm" class="rounded-full p-0" aria-label="More actions" aria-disabled="true"><DotsThreeVerticalIcon class="size-[18px]" /></Button>
		</header>
		<div class="min-h-0 flex-1 overflow-auto overscroll-contain pb-3">
			<div class="px-2 pt-2 pb-1.5"><textarea rows="1" readonly aria-label="Commit message" placeholder="Message (Ctrl↵ to commit on main)" class="block min-h-[30px] w-full resize-none rounded-md border-0 bg-muted px-2 py-[5px] text-[13px] leading-5 placeholder:text-muted-foreground"></textarea>
			<Button aria-disabled="true" class="mt-1.5 h-7 w-full gap-1.5 rounded-md text-[13px]"><CheckIcon class="size-3.5" />Commit</Button></div>
			<div class="group sticky top-0 z-10 flex h-7 items-center bg-surface px-4 hover:bg-muted max-lg:h-10">
				<button aria-expanded={changesOpen} class="flex h-full flex-1 items-center gap-x-2 text-left text-xs font-semibold" onclick={() => changesOpen = !changesOpen}><span class="w-4"><CaretDownIcon class={['size-3', !changesOpen && '-rotate-90']} /></span>Changes <span class="font-normal text-muted-foreground">{changes.length}</span></button>
				<div class="opacity-0 group-hover:opacity-100 group-focus-within:opacity-100">{@render stageActions()}</div>
			</div>
			{#if changesOpen}<ul class="px-2 py-1.5">
				{#each changes as item, index}
					<li class="group relative"><button class="grid h-[30px] w-full grid-cols-[16px_minmax(0,1fr)_auto] items-center gap-x-2 rounded-item px-2 text-left text-[13px] hover:bg-muted max-lg:h-11" onclick={() => selected = index}>
						<span class={['text-center font-mono text-[11px] font-medium', item.status === 'A' ? 'added' : 'modified']}>{item.status}</span>
						<span class="flex min-w-0 items-baseline gap-2"><span class="max-w-[68%] truncate">{item.name}</span><span class="truncate text-xs text-muted-foreground">{item.dir}</span></span>
						<span class="flex gap-1.5 font-mono text-[11px] tabular-nums">{@render stats(item)}</span>
					</button><div class="absolute top-[3px] right-1 hidden rounded-full bg-muted pl-2 group-hover:flex group-focus-within:flex">{@render stageActions()}</div></li>
				{/each}
			</ul>{/if}
			<div class="sticky top-0 flex h-7 items-center border-t bg-surface px-4 hover:bg-muted max-lg:h-10">
				<button aria-expanded={historyOpen} class="flex h-full flex-1 items-center gap-x-2 text-xs" onclick={() => historyOpen = !historyOpen}><span class="w-4"><CaretDownIcon class={['size-3', !historyOpen && '-rotate-90']} /></span><strong class="font-semibold">History</strong></button>
				<button aria-disabled="true" class="flex h-[22px] items-center gap-1.5 rounded-chip px-[7px] font-mono text-[11px] font-medium text-muted-foreground"><GitBranchIcon class="size-3" />main<CaretDownIcon class="size-3" /></button>
			</div>
			{#if historyOpen}<ul class="@container px-2 pb-2">
				{#each commits as commit, index}
					<li class="grid h-[30px] grid-cols-[16px_minmax(0,1fr)_auto] items-center gap-x-2 rounded-item px-2 text-[13px] hover:bg-muted max-lg:h-11">
						<svg width="16" height="100%" aria-hidden="true"><line x1="8" x2="8" y1={index ? '0' : '50%'} y2={index ? '50%' : '100%'} stroke="var(--lane)" stroke-width="2.25" /><circle cx="8" cy="50%" r="4" fill="var(--lane)" stroke="var(--surface)" stroke-width="1.5" /></svg>
						<span class="flex min-w-0 items-center gap-1.5"><span class="truncate" title={commit.title}>{commit.title}</span>{#if !index}<span class="rounded-chip bg-selected px-1.5 font-mono text-[10px] text-primary">main</span>{/if}</span>
						<span class="flex items-center gap-2 text-right text-[11px] text-muted-foreground"><span class="hidden @min-[400px]:block">Atlas</span><span class="hidden font-mono @min-[400px]:block">{commit.sha}</span><time class="w-[4.8em] tabular-nums">{commit.time}</time></span>
					</li>
				{/each}
			</ul>{/if}
		</div>
	{/if}
</div>
<style>
	.git { container-type: inline-size; --added: #427b58; --modified: #b57614; --deleted: #cc241d; --diff-add: #689d6a; --lane: #8b7f74; }
	:global(.dark) .git { --added: #8ec07c; --modified: #fabd2f; --deleted: #fb4934; --diff-add: #8ec07c; --lane: #a89984; }
	.added, [data-mark="+"] .mark { color: var(--added); }
	.modified { color: var(--modified); }
	.deleted, [data-mark="-"] .mark { color: var(--deleted); }
	.diff-row[data-mark="+"] { background: color-mix(in srgb, var(--diff-add) 13%, transparent); }
	.diff-row[data-mark="-"] { background: color-mix(in srgb, var(--deleted) 9%, transparent); }
	.gutter { background: var(--surface); }
	.word { color: inherit; background: color-mix(in srgb, var(--diff-add) 30%, transparent); }
	[data-mark="-"] .word { background: color-mix(in srgb, var(--deleted) 24%, transparent); }
	.tag { color: #076678; }
	:global(.dark) .tag { color: #83a598; }
	[data-mark="+"] .gutter { border-left: 2px solid var(--added); background: color-mix(in srgb, var(--diff-add) 22%, var(--surface)); }
	[data-mark="-"] .gutter { border-left: 2px solid var(--deleted); background: color-mix(in srgb, var(--deleted) 16%, var(--surface)); }
	@container (width < 400px) { .upstream { display: none; } }
</style>
