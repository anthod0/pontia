<script lang="ts">
	import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon';
	import ArrowLeftIcon from 'phosphor-svelte/lib/ArrowLeftIcon';
	import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon';
	import CaretUpIcon from 'phosphor-svelte/lib/CaretUpIcon';
	import DotsThreeIcon from 'phosphor-svelte/lib/DotsThreeIcon';
	import CheckIcon from 'phosphor-svelte/lib/CheckIcon';
	import { Button } from '$lib/components/ui/button';
	import { historyRows } from './gitGraph';
	import CopyIcon from 'phosphor-svelte/lib/CopyIcon';
	import GitBranchIcon from 'phosphor-svelte/lib/GitBranchIcon';
	import type { Snippet } from 'svelte';
	import type { DemoChange, DemoCommit, DemoGit } from './mockData';

	let { git, heading, file = $bindable(null) }: { git: DemoGit; heading: Snippet; hint: string; file?: DemoChange | null } = $props();
	let commit = $state<DemoCommit | null>(null);
	let commitFile = $state<DemoCommit['files'][number] | null>(null);
	let changesOpen = $state(true);
	let historyOpen = $state(true);

	const unstaged = $derived(git.changes.filter((item) => item.group === 'unstaged' || item.group === 'untracked'));
	const staged = $derived(git.changes.filter((item) => item.group === 'staged'));
	const groups = $derived([
		{ label: 'Staged', files: staged },
		{ label: 'Unstaged', files: unstaged }
	].filter((group) => group.files.length));
	let panel: HTMLDivElement;
	let width = $state(0);
	const wide = $derived(width >= 720);
	const rows = $derived(historyRows(git.commits));
	const graphWidth = $derived(16 + (Math.max(1, ...rows.map(row => row.rails.length)) - 1) * 14);
	const current = $derived(commitFile ?? file);
	const context = $derived(commitFile ? `Commit ${commit?.hash}` : file?.group === 'staged' ? 'Staged' : 'Unstaged');
	const changes = $derived(groups.flatMap(group => group.files));
	const files = $derived(commitFile && commit ? commit.files : changes);
	$effect(() => {
		if (wide && !file && !commit) {
			if (changes.length) file = changes[0];
			else commit = git.commits[0] ?? null;
		}
	});
	const index = $derived(current ? files.indexOf(current) : -1);

	function selectFile(index: number) {
		if (commitFile && commit) commitFile = commit.files[index];
		else file = changes[index];
	}

	function x(column: number) { return 8 + column * 14; }
	function color(column: number) { return column === 0 ? 'var(--lane-main)' : 'var(--lane-branch)'; }
	const currentDiff = $derived(current?.diff);
	const statusTone: Record<string, string> = { M: 'text-(--git-modified)', A: 'text-(--git-added)', D: 'text-(--git-deleted)', '?': 'text-(--git-added)' };

	export function goBack(): boolean {
		if (commitFile) { panel.focus(); commitFile = null; return true; }
		if (!wide && file) { panel.focus(); file = null; return true; }
		return false;
	}

	export function title(): { title: string; subtitle?: string } | null {
		if (!current) return null;
		return { title: split(current.path).name, subtitle: [current.status, context, split(current.path).dir].filter(Boolean).join(' · ') };
	}

	function split(path: string): { name: string; dir: string } {
		const slash = path.lastIndexOf('/');
		return slash < 0 ? { name: path, dir: '' } : { name: path.slice(slash + 1), dir: path.slice(0, slash) };
	}

	function count(diff: string, mark: '+' | '-'): number { return diff.split('\n').filter((line) => line.startsWith(mark)).length; }

	type DiffLine = { kind: '@' | '+' | '-' | ' '; text: string; old: number | null; new: number | null };
	function diffLines(diff: string): DiffLine[] {
		let oldLine = 0;
		let newLine = 0;
		return diff.split('\n').map((line) => {
			if (line.startsWith('@@')) {
				const match = line.match(/-(\d+)(?:,\d+)? \+(\d+)/);
				oldLine = Number(match?.[1] ?? 0); newLine = Number(match?.[2] ?? 0);
				return { kind: '@', text: line, old: null, new: null };
			}
			const kind = line[0] === '+' || line[0] === '-' ? line[0] : ' ';
			const entry: DiffLine = { kind, text: line.slice(1), old: kind === '+' ? null : oldLine, new: kind === '-' ? null : newLine };
			if (kind !== '+') oldLine++; if (kind !== '-') newLine++;
			return entry;
		});
	}
</script>

{#snippet fileRow(item: Omit<DemoChange, 'group'>, onopen: () => void, selected = false)}
	{@const parts = split(item.path)}
	<button type="button" class={['grid h-[30px] w-full grid-cols-[16px_minmax(0,1fr)_auto] items-center gap-x-2 rounded-item px-2 text-left text-[13px] hover:bg-muted @max-3xl/demo:h-11', selected && 'bg-selected']} onclick={onopen}>
		<span class={['text-center font-mono text-[11px]', statusTone[item.status]]}>{item.status}</span>
		<span class="flex min-w-0 gap-2"><span class="max-w-[68%] truncate">{parts.name}</span><span class="truncate text-xs text-muted-foreground" dir="rtl">{parts.dir}</span></span>
		<span class="flex gap-1.5 font-mono text-[11px]">{#if count(item.diff, '+')}<span class="text-(--git-added)">+{count(item.diff, '+')}</span>{/if}{#if count(item.diff, '-')}<span class="text-(--git-deleted)">−{count(item.diff, '-')}</span>{/if}</span>
	</button>
{/snippet}

{#snippet sectionTitle(kind: 'changes' | 'history', title: string, open: boolean, toggle: () => void)}
	<div class={['sticky z-20 grid h-7 grid-cols-[16px_minmax(0,1fr)_auto] items-center gap-x-2 border-border bg-surface px-4 text-xs font-semibold @max-3xl/demo:h-10', kind === 'changes' ? 'top-0' : 'top-7 bottom-[-12px] border-t @max-3xl/demo:top-10']} role="button" tabindex="0" onclick={toggle} onkeydown={(event) => { if (event.key === 'Enter') toggle(); }}>
		<CaretDownIcon class={['size-3', !open && '-rotate-90']} /><span>{title}{#if kind === 'changes'} <span class="ml-1 font-normal text-muted-foreground">{git.changes.length}</span>{/if}</span>
		{#if kind === 'history'}<span class="flex h-[22px] items-center gap-1 rounded-full px-2 font-mono text-[11.5px] font-medium text-muted-foreground hover:bg-muted"><GitBranchIcon class="size-3" />{git.branch}<CaretDownIcon class="size-2.5" /></span>{/if}
	</div>
{/snippet}

{#snippet lists()}
	<div class="demo-scroll min-h-0 flex-1 overflow-auto pb-3">
		{#if git.changes.length}
			<div class="px-2 pt-2 pb-1.5">
				<textarea disabled rows="1" aria-label="Commit message" placeholder={`Message (Ctrl↵ to commit on ${git.branch})`} class="block h-[30px] w-full resize-none rounded-md bg-muted px-2 py-[5px] text-[13px] leading-5"></textarea>
				<Button disabled size="sm" class="mt-1.5 w-full rounded-md"><CheckIcon />Commit</Button>
			</div>
		{/if}
		{@render sectionTitle('changes', 'Changes', changesOpen, () => (changesOpen = !changesOpen))}
		{#if changesOpen}<div class="px-2 py-1">{#each groups as group}{#if groups.length > 1}<div class="grid h-[26px] grid-cols-[16px_1fr] items-center gap-x-2 px-2 text-[11.5px] text-muted-foreground"><span></span>{group.label} {group.files.length}</div>{/if}{#each group.files as item}<div>{@render fileRow(item, () => { panel.focus(); file = item; commit = null; commitFile = null; }, file === item)}</div>{/each}{/each}</div>{/if}
		{@render sectionTitle('history', 'History', historyOpen, () => (historyOpen = !historyOpen))}
		{#if historyOpen}
			<ul aria-label="Commit history" class="@container px-2 pb-2" style:--graph-width={graphWidth + 'px'}>
				{#each rows as { commit: item, column, edges, rails }, i (item.hash)}
					<li>
						<button type="button" class={['grid h-[30px] w-full grid-cols-[var(--graph-width)_minmax(0,1fr)_auto] items-center gap-2 rounded-item px-2 text-left hover:bg-muted @max-3xl/demo:h-11', commit === item && 'bg-selected']} aria-expanded={wide ? undefined : commit === item}
							onclick={() => { commit = !wide && commit === item ? null : item; file = null; commitFile = null; }}>
							<svg aria-hidden="true" width={graphWidth} class="h-full" viewBox={`0 0 ${graphWidth} 30`} preserveAspectRatio="none">
								{#each edges as edge}
									{@const start = edge.half === 'bottom' ? 15 : 0}
									{@const end = edge.half === 'top' ? 15 : 30}
									<path d={`M${x(edge.from)} ${start} C${x(edge.from)} ${(start+end)/2},${x(edge.to)} ${(start+end)/2},${x(edge.to)} ${end}`} fill="none" stroke={color(edge.lane)} stroke-width={edge.lane === 0 ? 2.25 : 1.75} />
								{/each}
								<circle cx={x(column)} cy="15" r="5" fill={item.pushed ? color(column) : 'var(--primary)'} />
								{#if item.parents.length > 1}<circle cx={x(column)} cy="15" r="2.5" fill="var(--lane-branch)" />{/if}
							</svg>
							<span class="flex min-w-0 items-center gap-1.5"><span class="truncate text-[13px]" title={item.subject}>{item.subject}</span>
								{#if i === 0 || (i === git.ahead && git.ahead > 0 && !git.behind)}<span class="max-w-[45%] shrink-0 truncate rounded-chip bg-muted px-1.5 font-mono text-[10px]">{i === 0 ? git.branch : git.upstream}</span>{/if}
							</span>
							<span class="flex items-center gap-2 text-[11px] text-muted-foreground"><span class="hidden @min-[400px]:block">{item.author.split(' ')[0]}</span><span class="hidden font-mono @min-[400px]:block">{item.hash}</span><time title={item.day}>{item.day === 'today' ? item.time : item.day}</time></span>
						</button>
						{#if !wide && commit === item}
							<div class="grid grid-cols-[var(--graph-width)_minmax(0,1fr)] gap-2 pl-2">
								<svg aria-hidden="true" width={graphWidth} height="100%">{#each rails as lane}{#if lane !== null}<line x1={x(lane)} x2={x(lane)} y2="100%" stroke={color(lane)} stroke-width="2" />{/if}{/each}</svg>
								<div class="min-w-0 rounded-item bg-muted/50 p-3">{@render commitDetails(item)}</div>
							</div>
						{/if}
					</li>
				{/each}
			</ul>
		{/if}
	</div>
{/snippet}

{#snippet commitDetails(item: DemoCommit)}
	<p class="text-[13px] font-medium">{item.subject}</p>
	{#if item.body}<p class="mt-1 text-xs leading-5 text-muted-foreground">{item.body}</p>{/if}
	<p class="my-2 text-xs text-muted-foreground"><span class="font-mono">{item.hash}</span> · {item.author} · {item.day}, {item.time}</p>
	<p class="mb-1 text-xs font-medium">{item.files.length} {item.files.length === 1 ? 'file' : 'files'}</p>
	{#each item.files as changed}{@render fileRow(changed, () => { panel.focus(); commitFile = changed; })}{/each}
{/snippet}

{#snippet detail()}
	{#if currentDiff && current}
		<header class="flex h-[52px] shrink-0 items-center gap-2 border-b px-2">
			{#if !wide || commitFile}<Button variant="ghost" size="icon-sm" aria-label="Back to files" onclick={goBack}><ArrowLeftIcon /></Button>{/if}
			<div class="min-w-0 flex-1">
				<h2 class="flex gap-1.5 truncate text-[13px] font-medium"><span class={statusTone[current.status]}>{current.status}</span>{split(current.path).name}</h2>
				<div class="truncate text-[11.5px] text-muted-foreground">{context} · {index + 1} of {files.length} · <span class="font-mono">{split(current.path).dir}</span></div>
			</div>
			{#if count(currentDiff, '+')}<span class="font-mono text-xs text-(--git-added)">+{count(currentDiff, '+')}</span>{/if}
			{#if count(currentDiff, '-')}<span class="font-mono text-xs text-(--git-deleted)">−{count(currentDiff, '-')}</span>{/if}
			{#if files.length > 1}
				<Button variant="ghost" size="icon-sm" aria-label="Previous file" disabled={index === 0} onclick={() => selectFile(index - 1)}><CaretUpIcon /></Button>
				<Button variant="ghost" size="icon-sm" aria-label="Next file" disabled={index === files.length - 1} onclick={() => selectFile(index + 1)}><CaretDownIcon /></Button>
			{/if}
		</header>
		<div class="demo-scroll min-h-0 flex-1 overflow-auto font-mono text-xs leading-5">{#each diffLines(currentDiff) as line}{#if line.kind === '@'}<div class="flex bg-muted/70 text-muted-foreground"><span class="sticky left-0 w-[8ch] bg-muted/70"></span><span class="px-3 py-0.5">{line.text}</span></div>{:else}<div class={['flex', line.kind === '+' ? 'bg-[color-mix(in_srgb,var(--diff-add)_13%,transparent)]' : line.kind === '-' ? 'bg-[color-mix(in_srgb,var(--diff-del)_9%,transparent)]' : '']}><span class={['sticky left-0 flex w-[8ch] shrink-0 border-l-2 bg-surface text-right text-muted-foreground/70', line.kind === '+' ? 'border-(--git-added)' : line.kind === '-' ? 'border-(--git-deleted)' : 'border-transparent']}><span class="w-[4ch]">{line.old ?? ''}</span><span class="w-[4ch]">{line.new ?? ''}</span></span><span class={['w-5 text-center', line.kind === '+' ? 'text-(--git-added)' : line.kind === '-' ? 'text-(--git-deleted)' : '']}>{line.kind === '-' ? '−' : line.kind}</span><span class="pr-4 whitespace-pre">{line.text}</span></div>{/if}{/each}</div>
	{:else if commit}
		<header class="flex h-[52px] items-center gap-2 border-b px-3 text-[13px] font-medium">Commit <span class="ml-auto rounded-full bg-muted px-2 font-mono text-[11.5px]">{commit.hash} <CopyIcon class="inline size-3" /></span></header><div class="demo-scroll overflow-auto p-4">{@render commitDetails(commit)}</div>
	{/if}
{/snippet}

<div bind:this={panel} bind:clientWidth={width} tabindex="-1" class="git-demo flex min-h-0 flex-1 flex-col outline-none">
	{#if wide || !current}
	<header class="flex h-11 shrink-0 items-center gap-1 border-b px-2"><div class="flex min-w-0 items-center">{@render heading()}</div><span class="mx-1 h-4 w-px bg-border"></span><span class="flex h-7 items-center gap-1.5 rounded-full px-2"><GitBranchIcon class="size-3.5 text-muted-foreground" /><span class="font-mono text-xs font-medium">{git.branch}</span>{#if git.ahead}<span class="font-mono text-xs text-primary">↑{git.ahead}</span>{/if}{#if git.behind}<span class="font-mono text-xs text-(--demo-git-behind)">↓{git.behind}</span>{/if}</span><span class="truncate font-mono text-[11.5px] text-muted-foreground">→ {git.upstream}</span><span class="flex-1"></span><ArrowClockwiseIcon class="mx-1.5 size-4" /><DotsThreeIcon class="mx-1.5 size-4" /></header>
	{/if}
	{#if wide}
		<div class="grid min-h-0 flex-1 grid-cols-[360px_minmax(0,1fr)]">
			<div class="flex min-h-0 flex-col border-r">{@render lists()}</div>
			<div class="flex min-h-0 min-w-0 flex-col">{@render detail()}</div>
		</div>
	{:else if current}
		{@render detail()}
	{:else}
		{@render lists()}
	{/if}
</div>

<style>
	.git-demo { --lane-main: #8b7f74; --lane-branch: oklch(0.585 0.115 252); --git-modified: #b57614; --git-added: #427b58; --git-deleted: #cc241d; --diff-add: #689d6a; --diff-del: #cc241d; }
	:global(.dark) .git-demo { --lane-main: #a89984; --lane-branch: oklch(0.72 0.095 250); --git-modified: #fabd2f; --git-added: #8ec07c; --git-deleted: #fb4934; --diff-add: #8ec07c; --diff-del: #fb4934; }
</style>
