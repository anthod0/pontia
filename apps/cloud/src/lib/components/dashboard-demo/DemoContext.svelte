<script lang="ts">
	import type { ConversationFlow } from './conversationFlow';
	import CrosshairSimpleIcon from 'phosphor-svelte/lib/CrosshairSimpleIcon';
	import ChatsTeardropIcon from 'phosphor-svelte/lib/ChatsTeardropIcon';
	import { Button } from '$lib/components/ui/button';
	import { Badge } from '$lib/components/ui/badge';
	import * as Empty from '$lib/components/ui/empty';
	import BotAvatarMark from '../bot-story/BotAvatarMark.svelte';
	import DemoInline from './DemoInline.svelte';
	import { conversationBot, type Conversation } from './mockData';
	let { flow, thread, selected, onjump, onlink, onpreview }: { flow: ConversationFlow; thread: Conversation; selected: number | null; onjump: (thread: Conversation, index: number) => void; onlink: (path: string) => void; onpreview: (url: string) => void } = $props();
	const messages = $derived(flow.view(thread).messages);
	let owner = $derived(conversationBot(thread));
	let scroller = $state<HTMLElement>();
	$effect(() => {
		const row = scroller?.querySelector<HTMLElement>(`[data-row="${selected}"]`);
		if (row && scroller) scroller.scrollTop = row.offsetTop - (scroller.clientHeight - row.offsetHeight) / 2;
	});
</script>

{#if selected === null}
	<Empty.Root class="min-h-0 p-8"><Empty.Header><Empty.Media class="size-12 rounded-item bg-muted text-muted-foreground"><ChatsTeardropIcon class="size-6" /></Empty.Media><Empty.Title>No message selected</Empty.Title><Empty.Description class="text-sm/relaxed">Choose View context from a message's menu.</Empty.Description></Empty.Header></Empty.Root>
{:else}
	<div tabindex="-1" bind:this={scroller} class="relative min-h-0 flex-1 overflow-auto overscroll-contain bg-surface pb-8">
		<div class="sticky top-0 z-20 bg-surface px-2.5"><div class="flex items-center gap-2 px-3 pt-3 pb-2 text-[13px] text-muted-foreground"><ChatsTeardropIcon class="size-4" />{messages.length} messages · {messages[0].time} – {messages.at(-1)?.time}</div></div>
		<ol>
			{#each messages as message, index}
				<li data-row={index} aria-current={index === selected || undefined} class={['relative px-[22px] py-3.5', index === selected && 'bg-selected before:absolute before:inset-y-0 before:left-0 before:w-[3px] before:bg-primary']}>
					{#if index < messages.length - 1}<span class="absolute top-11 -bottom-2 left-[33.5px] w-px bg-border"></span>{/if}
					<article class="relative grid grid-cols-[1.5rem_minmax(0,1fr)] gap-3">
						<span class="relative grid size-6 place-items-center rounded-full">{#if message.user}<span class="grid size-6 place-items-center rounded-full bg-border text-[11px] font-semibold text-heading">Y</span>{:else}<BotAvatarMark shape="mochi" color={owner!.color} />{/if}</span>
						<div class="min-w-0"><header class="flex min-h-6 items-center gap-2 text-sm">
							<span class="font-semibold text-heading">{message.user ? 'You' : message.sender ?? owner?.title}</span><time class="text-[13px] whitespace-nowrap text-muted-foreground tabular-nums">{message.time}</time>
							{#each [index === selected && 'This message', flow.mark(message) === 'Todo' && 'Todo'].filter(Boolean) as badge}
								<Badge variant="secondary" class="h-5 rounded-item bg-primary/14 px-1.5 text-xs font-medium text-primary">{badge}</Badge>
							{/each}
							<Button tabindex={-1} variant="ghost" size="sm" class="ml-auto h-7 gap-1 rounded-chip px-2.5 text-[13px] font-normal text-muted-foreground" onclick={() => onjump(thread, index)}><CrosshairSimpleIcon class="size-[15px]" />Show</Button>
						</header>
						<div class="mt-1 text-[15px] leading-[1.75] [overflow-wrap:anywhere]"><DemoInline text={message.text} {onlink} {onpreview} /></div></div>
					</article>
				</li>
			{/each}
		</ol>
	</div>
{/if}
