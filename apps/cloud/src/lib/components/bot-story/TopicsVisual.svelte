<script lang="ts">
	import ArchiveIcon from 'phosphor-svelte/lib/ArchiveIcon';
	import ChatCircleIcon from 'phosphor-svelte/lib/ChatCircleIcon';
	import ArrowCounterClockwiseIcon from 'phosphor-svelte/lib/ArrowCounterClockwiseIcon';
	import BotAvatarMark from './BotAvatarMark.svelte';
	import type { Story } from '$lib/bot-stories';
	import { m } from '$lib/paraglide/messages';

	let { story, step }: { story: Story; step: number } = $props();
	const topics = [
		{ title: m.story_topics_notes, ask: m.story_topics_notes_ask, reply: m.story_topics_notes_reply },
		{ title: m.story_topics_login, ask: m.story_topics_login_ask, reply: m.story_topics_login_reply }
	];
	const archived = $derived(step === 3);
	const index = $derived(step === 2 || step === 4 ? 1 : 0);
	const topic = $derived(topics[index]);
</script>

<div class="topics" style:--bot={story.color}>
	<div class="window card">
		<div class="bar"><span class="avatar"><BotAvatarMark shape={story.shape} color={story.color} /></span>{story.name}</div>
		<div class="layout">
			<div class="sidebar">
				<span class="mono">{m.story_topics_heading()}</span>
				<ul>
					{#each topics.slice(0, step === 0 ? 1 : 2) as item, i (item)}
						<li class={['row enter', i === index && 'selected']}>
							{#if i === 1 && archived}<ArchiveIcon size={16} />{:else}<ChatCircleIcon size={16} />{/if}
							<span>{item.title()}</span>
							{#if i === 1 && archived}<small>{m.story_topics_archived()}</small>{/if}
						</li>
					{/each}
				</ul>
			</div>
			{#key topic}
				<div class="thread enter">
					<div class="header">
						<strong>{topic.title()}</strong>
						<span class="mono">{m.story_topics_session({ number: index + 1 })}</span>
					</div>
					<div class="feed">
						<span class="msg user">{topic.ask()}</span>
						<span class="msg bot">{topic.reply()}</span>
					</div>
					{#if step === 4}<span class="status mono"><ArrowCounterClockwiseIcon size={13} />{m.story_topics_reopened()}</span>{/if}
				</div>
			{/key}
		</div>
	</div>
</div>

<style>
	.topics { display: grid; place-items: center; }
	.window { width: min(100%, 720px); overflow: hidden; }
	.bar { display: flex; align-items: center; gap: 8px; height: 44px; padding-inline: 16px; border-bottom: 1px solid var(--border); font-size: 14px; font-weight: 500; color: var(--heading); }
	.avatar { width: 26px; height: 26px; }
	.layout { display: grid; grid-template-columns: 32% minmax(0, 1fr); }
	.sidebar { padding: 14px 10px; border-right: 1px solid var(--border); background: var(--surface); }
	.sidebar > span { margin-inline: 10px; }
	ul { display: grid; gap: 4px; margin: 8px 0 0; padding: 0; list-style: none; }
	.row { display: grid; grid-template-columns: auto 1fr; align-items: center; gap: 3px 8px; padding: 8px 10px; border-radius: 8px; font-size: 13px; color: var(--muted-foreground); }
	.selected { color: var(--heading); background: color-mix(in srgb, var(--bot) 16%, transparent); }
	small { grid-column: 2; font-size: 11px; }
	.thread { display: flex; flex-direction: column; min-height: 234px; }
	.header { display: flex; align-items: baseline; justify-content: space-between; flex-wrap: wrap; gap: 4px 12px; padding: 12px 16px; border-bottom: 1px solid var(--border); }
	strong { font-size: 13px; font-weight: 600; color: var(--heading); }
	.feed { display: flex; flex-direction: column; gap: 10px; padding: 20px 16px 10px; }
	.status { display: flex; align-items: center; gap: 5px; margin: 0 16px 12px; color: var(--coverage-supported); }

	@media (max-width: 760px) {
		.layout { grid-template-columns: minmax(0, 1fr); }
		.sidebar { border-right: 0; border-bottom: 1px solid var(--border); padding: 8px; }
		ul { grid-template-columns: repeat(2, minmax(0, 1fr)); }
		.thread { min-height: 200px; }
	}
</style>
