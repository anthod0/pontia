<script lang="ts">
	import type { ConversationFlow } from './conversationFlow';
	import { onMount } from 'svelte';
	import * as ToggleGroup from '$lib/components/ui/toggle-group';
	import MagnifyingGlassIcon from 'phosphor-svelte/lib/MagnifyingGlassIcon';
	import FileIcon from 'phosphor-svelte/lib/FileIcon';
	import ImageIcon from 'phosphor-svelte/lib/ImageIcon';
	import XIcon from 'phosphor-svelte/lib/XIcon';
	import { Input } from '$lib/components/ui/input';
	import * as Empty from '$lib/components/ui/empty';
	import BotAvatarMark from '../bot-story/BotAvatarMark.svelte';
	import type { Bot, Conversation, Message } from './mockData';
	import { inlineTokens } from './text';

	let { flow, bot, query = $bindable(), filter = $bindable(), selected = $bindable(), onjump }: { flow: ConversationFlow; bot: Bot; query: string; filter: string; selected: Message | null; onjump: (thread: Conversation, index: number) => void } = $props();
	let field = $state<HTMLInputElement | null>(null);
	onMount(() => field?.focus({ preventScroll: true }));
	const options = ['All', 'Files', 'Images'];
	const hits = $derived([bot, ...bot.topics].flatMap(thread => flow.view(thread).messages.map((message, index) => {
		const tokens = inlineTokens(message.text);
		return { thread, message, index, text: tokens.map(token => token.value).join(''), paths: tokens.flatMap(token => token.kind === 'link' ? [token.path] : []) };
	})).sort((a,b) => b.message.time.localeCompare(a.message.time)));
	const needle = $derived(query.trim().toLowerCase());
	const results = $derived(hits.flatMap(hit => {
		if (filter === 'Images') return [];
		if (filter === 'Files') return hit.paths.filter(path => path.toLowerCase().includes(needle)).map(path => ({ ...hit, path }));
		const first = hit.text.toLowerCase().indexOf(needle);
		return first < 0 ? [] : [{ ...hit, text: first > 40 ? '…' + hit.text.slice(first - 40) : hit.text, path: '' }];
	}));
	function parts(text: string) {
		const spans = [];
		let start = 0;
		let match = needle ? text.toLowerCase().indexOf(needle) : -1;
		while (match !== -1) {
			spans.push({ text: text.slice(start, match), match: false }, { text: text.slice(match, match + needle.length), match: true });
			start = match + needle.length;
			match = text.toLowerCase().indexOf(needle, start);
		}
		return [...spans, { text: text.slice(start), match: false }];
	}
</script>
{#snippet marked(text: string)}
	{#each parts(text) as part}{#if part.match}<mark class="rounded-tooltip bg-primary/15 px-0.5 text-foreground">{part.text}</mark>{:else}{part.text}{/if}{/each}
{/snippet}

<div class="shrink-0 space-y-2 border-b p-3">
	<div class="relative">
		<MagnifyingGlassIcon class="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
		<Input bind:ref={field} type="search" bind:value={query} aria-label="Search" placeholder="Search this chat" maxlength={200} class="pr-8 pl-8 [&::-webkit-search-cancel-button]:hidden" onkeydown={e => { if (e.key === 'Escape') query = ''; }} />
		{#if query}<button class="absolute top-1/2 right-1.5 grid size-[18px] -translate-y-1/2 place-items-center rounded-full text-muted-foreground hover:bg-muted" aria-label="Clear" onclick={() => query = ''}><XIcon class="size-3.5" /></button>{/if}
	</div>
	<ToggleGroup.Root type="single" size="sm" variant="outline" value={filter} onValueChange={value => { if (value) filter = value; }} aria-label="Search in" class="flex w-full">
		{#each options as option}<ToggleGroup.Item value={option} class="flex-1">
			{#if option === 'Files'}<FileIcon class="size-3.5" />{:else if option === 'Images'}<ImageIcon class="size-3.5" />{/if}{option}
		</ToggleGroup.Item>{/each}
	</ToggleGroup.Root>
</div>
<div class="min-h-0 flex-1 overflow-auto overscroll-contain p-3">
	{#if filter === 'All' && !needle}<p class="px-2 py-6 text-center text-sm text-muted-foreground">Find messages from you and this Bot</p>
	{:else if !results.length}
		<Empty.Root class="min-h-0 p-6"><Empty.Header><Empty.Media class="size-12 rounded-item bg-muted text-muted-foreground">
			{#if filter === 'Images'}<ImageIcon class="size-6" />{:else if filter === 'Files'}<FileIcon class="size-6" />{:else}<MagnifyingGlassIcon class="size-6" />{/if}
		</Empty.Media><Empty.Title>No matching {filter === 'All' ? 'messages' : filter.toLowerCase()}</Empty.Title></Empty.Header></Empty.Root>
	{:else}
		<ul class="space-y-1" aria-label="Search results">
			{#each results as hit}
				<li><button class={['flex w-full gap-2.5 rounded-item p-2 text-left hover:bg-muted', hit.path && 'items-center', selected === hit.message && 'bg-muted']} onclick={() => { selected = hit.message; onjump(hit.thread, hit.index); }}>
					{#if hit.path}<span class="grid size-10 shrink-0 place-items-center rounded-item border bg-muted text-muted-foreground"><FileIcon class="size-5" /></span>
					{:else if hit.message.user}<span class="grid size-5 shrink-0 place-items-center rounded-full bg-border text-[10px] font-semibold text-heading">Y</span>
					{:else}<span class="size-5 shrink-0"><BotAvatarMark shape="mochi" color={bot.color} /></span>{/if}
					<span class="min-w-0 flex-1">
						{#if hit.path}<span class="block truncate text-[13px] leading-5 font-medium text-heading">{@render marked(hit.path.split('/').at(-1)!)}</span><span class="block truncate text-xs text-muted-foreground">{@render marked(hit.path)}</span>{/if}
						<span class="flex items-center gap-1.5 text-xs text-muted-foreground"><span class={!hit.path ? 'font-medium text-heading' : ''}>{hit.message.user ? 'You' : hit.message.sender ?? bot.title}</span><time class="ml-auto tabular-nums">{hit.message.time}</time></span>
						{#if !hit.path}<span class="line-clamp-3 text-[13px] leading-5 [overflow-wrap:anywhere]">{@render marked(hit.text)}</span>{/if}
					</span>
				</button>
				{#if !hit.path && hit.thread.kind === 'Topic'}<button class="inline-flex gap-1 rounded-chip bg-muted px-2 py-0.5 text-xs text-muted-foreground hover:bg-border" onclick={() => onjump(hit.thread, hit.index)}># {hit.thread.title}</button>{/if}</li>
			{/each}
		</ul>
	{/if}
</div>
