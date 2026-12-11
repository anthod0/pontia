<script lang="ts">
	import ArrowBendUpLeftIcon from 'phosphor-svelte/lib/ArrowBendUpLeftIcon';
	import BookmarkSimpleIcon from 'phosphor-svelte/lib/BookmarkSimpleIcon';
	import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon';
	import CaretUpIcon from 'phosphor-svelte/lib/CaretUpIcon';
	import ChatsTeardropIcon from 'phosphor-svelte/lib/ChatsTeardropIcon';
	import CheckCircleIcon from 'phosphor-svelte/lib/CheckCircleIcon';
	import CopyIcon from 'phosphor-svelte/lib/CopyIcon';
	import CrosshairSimpleIcon from 'phosphor-svelte/lib/CrosshairSimpleIcon';
	import DotsThreeIcon from 'phosphor-svelte/lib/DotsThreeIcon';
	import QuotesIcon from 'phosphor-svelte/lib/QuotesIcon';
	import { Button } from '$lib/components/ui/button';
	import * as Popover from '$lib/components/ui/popover';
	import BotAvatarMark from '../bot-story/BotAvatarMark.svelte';
	import DemoInline from './DemoInline.svelte';
	import type { Bot, Message } from './mockData';
	import { inlineTokens } from './text';

	let { message, bot, topic, onclear, onjump, oncontext, onlink, onpreview }: {
		message: Message; bot: Bot; topic?: string; onclear: () => void; onjump: () => void; oncontext: () => void; onlink: (path: string) => void; onpreview: (url: string) => void;
	} = $props();
	const id = $props.id();
	let expanded = $state(false);
	let menuOpen = $state(false);
	const author = $derived(message.user ? 'You' : bot.title);
	const status = $derived(message.mark === 'Bookmarks' ? 'Remove bookmark' : 'Mark done');
	const toggleLabel = $derived(expanded ? 'Show less' : 'Show more');
	const actionClass = 'min-w-0 shrink px-1.5 text-muted-foreground touch-target:h-11 touch-target:px-2 touch-target:text-13';
	const iconClass = 'size-3.5 touch-target:size-4';
	const iconButtonClass = 'size-6 p-0 text-muted-foreground touch-target:size-11';
	const actions = $derived([
		{ label: 'Show', icon: CrosshairSimpleIcon, title: `Show ${message.user ? 'your' : bot.title + "'s"} message from ${message.time} in chat`, run: onjump, hide: '@max-[17rem]/actions:hidden touch-target:@max-[21.5rem]/actions:hidden', overflow: '@max-[17rem]/actions:flex touch-target:@max-[21.5rem]/actions:flex' },
		{ label: 'Context', icon: ChatsTeardropIcon, run: oncontext, hide: '@max-[22rem]/actions:hidden touch-target:@max-[27rem]/actions:hidden', overflow: '@max-[22rem]/actions:flex touch-target:@max-[27rem]/actions:flex' },
		{ label: 'Quote', icon: QuotesIcon, hide: '@max-[26rem]/actions:hidden touch-target:@max-[31.5rem]/actions:hidden', overflow: '@max-[26rem]/actions:flex touch-target:@max-[31.5rem]/actions:flex' },
		{ label: 'Copy', icon: CopyIcon, run: () => navigator.clipboard.writeText(message.text), hide: '@max-[28rem]/actions:hidden touch-target:@max-[33rem]/actions:hidden', overflow: '@max-[28rem]/actions:flex touch-target:@max-[33rem]/actions:flex' }
	]);
</script>

<article class="marked-row relative mt-0.5 rounded-item py-2.5 pr-2 pl-2.5 touch-target:pr-1.5 touch-target:pb-3 touch-target:pl-3">
	<button tabindex="-1" type="button" class="block w-full min-w-0 text-left" aria-expanded={expanded} aria-controls={id} onclick={() => expanded = !expanded}>
		<span class="flex min-h-6 items-center gap-1 text-xs text-muted-foreground touch-target:text-13">
			{#if !message.user}<span class="size-4 shrink-0"><BotAvatarMark shape="mochi" color={bot.color} /></span>{/if}
			<span class="font-medium text-foreground">{author}</span> · <time class="tabular-nums">{message.time}</time>
		</span>
		{#if !expanded}<span class="line-clamp-3 text-13 leading-5 [overflow-wrap:anywhere] touch-target:text-[15px]">{inlineTokens(message.text).map(token => token.value).join('')}</span>{/if}
	</button>
	<div {id} class="text-13 leading-5 [overflow-wrap:anywhere] touch-target:text-[15px]">
		{#if expanded}<DemoInline text={message.text} {onlink} {onpreview} />{/if}
		{#if topic}<button tabindex="-1" type="button" class="mt-1 flex max-w-full items-center gap-1 text-xs text-muted-foreground hover:underline" onclick={onjump}><span>#</span><span class="truncate">{topic}</span></button>{/if}
	</div>
	<div class="@container/actions mt-1.5 -mr-0.5 -ml-1.5 touch-target:mt-0.5 touch-target:-mb-1.5 touch-target:-ml-2">
		<div class="flex items-center gap-0.5">
			<Button tabindex={-1} variant="ghost" size="xs" class={actionClass} title={status} onclick={onclear}>
				{#if message.mark === 'Bookmarks'}<BookmarkSimpleIcon weight="fill" class={iconClass} />{:else}<CheckCircleIcon class={iconClass} />{/if}<span class="truncate">{status}</span>
			</Button>
			<Button tabindex={-1} variant="ghost" size="xs" class={actionClass} aria-disabled="true"><ArrowBendUpLeftIcon class={iconClass} /><span class="truncate">Reply</span></Button>
			{#each actions as action}
				<Button tabindex={-1} variant="ghost" size="xs" class={[actionClass, action.hide]} aria-label={action.title} title={action.title ?? action.label} aria-disabled={!action.run || undefined} onclick={action.run}>
					<action.icon class={iconClass} /><span class="truncate">{action.label}</span>
				</Button>
			{/each}
			<div class="hidden @max-[28rem]/actions:flex touch-target:@max-[33rem]/actions:flex">
				<Popover.Root bind:open={menuOpen}>
					<Popover.Trigger>
						{#snippet child({props})}
							<Button {...props} tabindex={-1} variant="ghost" size="xs" aria-label="More actions" class={iconButtonClass}><DotsThreeIcon class="size-4" /></Button>
						{/snippet}
					</Popover.Trigger>
					<Popover.Content role="group" aria-label="More actions" tabindex={-1} align="end" portalProps={{ disabled: true }} onOpenAutoFocus={event => event.preventDefault()} onCloseAutoFocus={event => event.preventDefault()} class="w-max gap-0 p-1">
						{#each actions as action}
							<Button tabindex={-1} variant="ghost" size="sm" class={['hidden justify-start', action.overflow]} aria-label={action.title} aria-disabled={!action.run || undefined} onclick={() => { if (action.run) { menuOpen = false; void action.run(); } }}><action.icon />{action.label}</Button>
						{/each}
					</Popover.Content>
				</Popover.Root>
			</div>
			<Button tabindex={-1} variant="ghost" size="xs" class={[iconButtonClass, 'ml-auto aria-expanded:not-hover:bg-transparent']} aria-label={toggleLabel} title={toggleLabel} aria-expanded={expanded} aria-controls={id} onclick={() => expanded = !expanded}>
				{#if expanded}<CaretUpIcon class={iconClass} />{:else}<CaretDownIcon class={iconClass} />{/if}
			</Button>
		</div>
	</div>
</article>

<style>
	.marked-row { --hover: color-mix(in srgb, var(--muted) 50%, transparent); }
	:global(.marked-row) + .marked-row::before { content: ''; position: absolute; inset: -2px 8px auto; height: 1px; background: color-mix(in srgb, var(--border) 60%, transparent); }
	.marked-row:hover { background: var(--hover); }
	.marked-row:hover::before, :global(.marked-row:hover) + .marked-row::before { opacity: 0; }
</style>
