<script lang="ts">
	import ArrowUpIcon from 'phosphor-svelte/lib/ArrowUpIcon';
	import GitBranchIcon from 'phosphor-svelte/lib/GitBranchIcon';
	import AgentLogo from './AgentLogo.svelte';
	import BotAvatarMark from '$lib/components/bot-story/BotAvatarMark.svelte';
	import { claude, codex, juno, pi } from './agents';
	import { m } from '$lib/paraglide/messages';

	const plan = [
		{ agent: claude, title: m.parallel_task_ui, branch: 'feat/settings-ui' },
		{ agent: codex, title: m.parallel_task_api, branch: 'review/settings-api' },
		{ agent: pi, title: m.parallel_task_tests, branch: 'test/settings' }
	];
</script>

<div class="window card">
	<div class="bar">
		<span class="avatar"><BotAvatarMark shape={juno.shape} color={juno.color} /></span>
		<b>{juno.name}</b>
		<span class="mono">{m.parallel_main_chat()}</span>
	</div>
	<div class="feed">
		<span class="time mono">09:12</span>
		<span class="msg user">{m.parallel_ask_message()}</span>
		<div class="msg bot reply">
			<span>{m.parallel_ask_reply()}</span>
			<ul>
				{#each plan as item}
					<li>
						<AgentLogo agent={item.agent} size={22} />
						<span class="task">{item.title()}</span>
						<code><GitBranchIcon size={11} />{item.branch}</code>
					</li>
				{/each}
			</ul>
		</div>
	</div>
	<div class="composer">
		<span>{m.parallel_composer({ name: juno.name })}</span>
		<i><ArrowUpIcon size={12} weight="bold" /></i>
	</div>
</div>

<style>
	.window { display: flex; flex-direction: column; width: min(100%, 480px); margin-inline: auto; }
	.bar { display: flex; align-items: center; gap: 8px; height: 44px; padding-inline: 16px; border-bottom: 1px solid var(--border); font-size: 13px; color: var(--heading); }
	.bar b { font-weight: 600; }
	.bar .mono { margin-left: auto; }
	.avatar { width: 22px; height: 22px; }
	.feed { display: flex; flex-direction: column; gap: 10px; padding: 16px; }
	.time { align-self: center; }
	.reply { display: flex; flex-direction: column; gap: 10px; max-width: 94%; }
	ul { display: grid; gap: 2px; margin: 0; padding: 4px; border: 1px solid var(--border); border-radius: 10px; background: var(--card); list-style: none; }
	li { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; gap: 10px; padding: 6px 8px; border-radius: 7px; }
	li + li { border-top: 1px solid var(--border); border-radius: 0; }
	.task { overflow: hidden; font-size: 12.5px; font-weight: 500; color: var(--heading); text-overflow: ellipsis; white-space: nowrap; }
	code { display: inline-flex; align-items: center; gap: 4px; font-size: 11px; color: var(--muted-foreground); white-space: nowrap; }
	.composer { display: flex; align-items: center; justify-content: space-between; height: 38px; margin: 0 14px 14px; padding: 0 5px 0 14px; border: 1px solid var(--border); border-radius: 999px; font-size: 12px; color: var(--muted-foreground); }
	.composer i { display: grid; place-items: center; width: 28px; height: 28px; border-radius: 50%; background: var(--muted); color: var(--muted-foreground); }

	@media (max-width: 480px) {
		code { display: none; }
	}
</style>
