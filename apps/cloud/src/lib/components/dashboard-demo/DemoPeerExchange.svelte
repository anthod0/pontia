<script lang="ts">
	import type { Snippet } from 'svelte';
	import ArrowsLeftRightIcon from 'phosphor-svelte/lib/ArrowsLeftRightIcon';
	import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon';
	import CaretUpIcon from 'phosphor-svelte/lib/CaretUpIcon';
	import BotAvatarMark from '../bot-story/BotAvatarMark.svelte';
	import DemoInline from './DemoInline.svelte';
	import type { Bot } from './mockData';

	/** A message from another Bot, shown like the Dashboard's Bot-to-Bot exchange row. A topic shows it as coming from its main chat. */
	let { peer, text, inTopic, children }: { peer: Bot; text: string; inTopic: boolean; children: Snippet } = $props();
	let expanded = $state(true);
</script>

{#snippet identity()}
	<span class="inline-flex max-w-full min-w-0 items-center gap-1.5">
		<span class="size-4 shrink-0"><BotAvatarMark shape="mochi" color={peer.color} /></span>
		<span class="truncate font-medium text-foreground">{peer.title}</span>
	</span>
{/snippet}

<div class="flex flex-col items-center gap-2">
	<button tabindex="-1" type="button" aria-expanded={expanded} onclick={() => (expanded = !expanded)} class="group flex max-w-full flex-wrap items-center justify-center gap-x-2 rounded-action text-center text-xs text-muted-foreground">
		<ArrowsLeftRightIcon class="size-4 shrink-0" />
		<span class="inline-flex max-w-full flex-wrap items-center justify-center gap-x-1">
			{#if inTopic}From {@render identity()} · 1{:else}Exchanged 1 message with {@render identity()}{/if}
		</span>
		<span class="inline-flex h-6 items-center gap-1 rounded-action px-2 font-medium text-primary group-hover:bg-muted group-aria-expanded:bg-muted">
			{#if expanded}Hide<CaretUpIcon class="size-3" />{:else}Show<CaretDownIcon class="size-3" />{/if}
		</span>
	</button>
	{#if expanded}
		<div class="w-full max-w-[84%] space-y-3 rounded-panel bg-muted/50 px-4 py-3">
			<article class="group space-y-0.5">
				<header class="flex items-center text-xs leading-5">
					{#if inTopic}<span class="inline-flex items-center gap-1 font-medium">From {@render identity()}</span>{:else}{@render identity()}{/if}
				<span class="ml-auto">{@render children()}</span>
				</header>
				<p class="pl-[22px] text-13 leading-[1.7] text-foreground/80 [overflow-wrap:anywhere]"><DemoInline {text} code="bg-background text-foreground dark:bg-surface" /></p>
			</article>
		</div>
	{/if}
</div>
