<script lang="ts">
	import ChatsCircleIcon from 'phosphor-svelte/lib/ChatsCircleIcon';
	import GitBranchIcon from 'phosphor-svelte/lib/GitBranchIcon';
	import HashIcon from 'phosphor-svelte/lib/HashIcon';
	import AgentLogo from './AgentLogo.svelte';
	import BotAvatarMark from '$lib/components/bot-story/BotAvatarMark.svelte';
	import { juno, opencode } from './agents';
	import { m } from '$lib/paraglide/messages';

	const topics = [
		{ title: m.parallel_topic_settings, selected: false, archived: false },
		{ title: m.parallel_topic_login, selected: true, archived: false },
		{ title: m.parallel_topic_notes, selected: false, archived: true }
	];
</script>

<div class="window card">
	<div class="bar">
		<span class="avatar"><BotAvatarMark shape={juno.shape} color={juno.color} /></span>
		<b>{juno.name}</b>
	</div>
	<div class="layout">
		<nav>
			<span class="row main"><ChatsCircleIcon size={15} />{m.parallel_main_chat()}</span>
			<span class="mono heading">{m.parallel_topics()}</span>
			{#each topics as topic}
				<span class={['row', topic.selected && 'selected', topic.archived && 'archived']}>
					<HashIcon size={14} />
					<span>{topic.title()}</span>
					{#if topic.archived}<small>{m.parallel_archived()}</small>{/if}
				</span>
			{/each}
		</nav>
		<div class="thread">
			<div class="head">
				<strong><HashIcon size={13} />{m.parallel_topic_login()}</strong>
				<span class="mono">{m.parallel_session({ number: 2 })}</span>
			</div>
			<div class="feed">
				<span class="time mono">14:05</span>
				<span class="msg user">{m.parallel_topic_ask()}</span>
				<span class="msg bot">{m.parallel_topic_reply()}</span>
				<div class="helper">
					<AgentLogo agent={opencode} size={20} />
					<span>{m.parallel_task_login()}</span>
					<code><GitBranchIcon size={11} />fix/login-redirect</code>
					<span class="state running"><i class="dot"></i>{m.parallel_state_working()}</span>
				</div>
			</div>
		</div>
	</div>
</div>

<style>
	.window { width: min(100%, 560px); margin-inline: auto; overflow: hidden; }
	.bar { display: flex; align-items: center; gap: 8px; height: 44px; padding-inline: 16px; border-bottom: 1px solid var(--border); font-size: 13px; color: var(--heading); }
	.bar b { font-weight: 600; }
	.avatar { width: 22px; height: 22px; }
	.layout { display: grid; grid-template-columns: 36% minmax(0, 1fr); }
	nav { display: grid; align-content: start; gap: 2px; padding: 10px 8px; border-right: 1px solid var(--border); background: var(--surface); }
	.heading { margin: 10px 10px 4px; }
	.row { display: grid; grid-template-columns: auto minmax(0, 1fr); align-items: center; gap: 2px 7px; padding: 7px 10px; border-radius: 8px; font-size: 12.5px; color: var(--muted-foreground); }
	.row > span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
	.row.main { display: flex; color: var(--foreground); }
	.row.selected { background: color-mix(in srgb, var(--interrupted) 14%, transparent); color: var(--heading); }
	.row.selected :global(svg) { color: var(--interrupted); }
	.row.archived { opacity: 0.7; }
	.row small { grid-column: 2; font-size: 10.5px; }
	.thread { display: flex; flex-direction: column; min-width: 0; }
	.head { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 11px 14px; border-bottom: 1px solid var(--border); }
	strong { display: inline-flex; align-items: center; gap: 4px; font-size: 13px; font-weight: 600; color: var(--heading); }
	strong :global(svg) { color: var(--interrupted); }
	.feed { display: flex; flex-direction: column; gap: 9px; padding: 14px; }
	.time { align-self: center; }
	.helper { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; gap: 4px 8px; padding: 9px 10px; border: 1px solid color-mix(in srgb, var(--interrupted) 35%, var(--border)); border-radius: 10px; background: var(--card); font-size: 12px; color: var(--heading); }
	.helper > span:nth-child(2) { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
	.helper code { grid-column: 2; display: inline-flex; align-items: center; gap: 4px; font-size: 10.5px; color: var(--muted-foreground); }
	.helper .state { grid-column: 3; grid-row: 1 / 3; }

	@media (max-width: 600px) {
		.layout { grid-template-columns: minmax(0, 1fr); }
		nav { grid-template-columns: repeat(2, minmax(0, 1fr)); border-right: 0; border-bottom: 1px solid var(--border); }
		.heading, .row.archived { display: none; }
	}
</style>
