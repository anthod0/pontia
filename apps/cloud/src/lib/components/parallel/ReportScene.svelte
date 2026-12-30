<script lang="ts">
	import CheckCircleIcon from 'phosphor-svelte/lib/CheckCircleIcon';
	import CheckIcon from 'phosphor-svelte/lib/CheckIcon';
	import GitPullRequestIcon from 'phosphor-svelte/lib/GitPullRequestIcon';
	import ArrowBendUpLeftIcon from 'phosphor-svelte/lib/ArrowBendUpLeftIcon';
	import BotAvatarMark from '$lib/components/bot-story/BotAvatarMark.svelte';
	import { juno } from './agents';
	import { m } from '$lib/paraglide/messages';
</script>

<div class="window card">
	<div class="bar">
		<span class="avatar"><BotAvatarMark shape={juno.shape} color={juno.color} /></span>
		<b>{juno.name}</b>
		<span class="mono">{m.parallel_main_chat()}</span>
	</div>
	<div class="feed">
		<span class="time mono">18:20</span>
		<span class="related"><ArrowBendUpLeftIcon size={11} />{m.parallel_ask_message()}</span>
		<div class="msg bot report">
			<span>{m.parallel_report_message()}</span>
			<div class="pr">
				<GitPullRequestIcon size={18} />
				<span class="pr-title"><b>#214 · {m.parallel_topic_settings()}</b><code>feat/settings-ui → main</code></span>
				<span class="diff"><ins>+312</ins><del>−48</del></span>
				<span class="checks"><CheckCircleIcon size={13} weight="fill" />{m.parallel_checks()}</span>
			</div>
		</div>
		<div class="closed">
			<span><CheckIcon size={11} weight="bold" />{m.parallel_helpers_closed({ count: 3 })}</span>
			<span><CheckIcon size={11} weight="bold" />{m.parallel_todo_closed()}</span>
		</div>
	</div>
</div>

<style>
	.window { width: min(100%, 480px); margin-inline: auto; }
	.bar { display: flex; align-items: center; gap: 8px; height: 44px; padding-inline: 16px; border-bottom: 1px solid var(--border); font-size: 13px; color: var(--heading); }
	.bar b { font-weight: 600; }
	.bar .mono { margin-left: auto; }
	.avatar { width: 22px; height: 22px; }
	.feed { display: flex; flex-direction: column; gap: 8px; padding: 16px; }
	.time { align-self: center; }
	.related { display: block; max-width: 86%; overflow: hidden; font-size: 11px; color: var(--muted-foreground); white-space: nowrap; text-overflow: ellipsis; }
	.related :global(svg) { margin-right: 4px; vertical-align: -1px; }
	.report { display: flex; flex-direction: column; gap: 10px; max-width: 96%; }
	.pr { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; gap: 6px 10px; padding: 10px 12px; border: 1px solid var(--border); border-radius: 10px; background: var(--card); }
	.pr > :global(svg) { color: var(--coverage-supported); }
	.pr-title { display: grid; min-width: 0; }
	.pr-title b { overflow: hidden; font-size: 12.5px; font-weight: 600; color: var(--heading); text-overflow: ellipsis; white-space: nowrap; }
	.pr-title code { overflow: hidden; font-size: 10.5px; color: var(--muted-foreground); text-overflow: ellipsis; white-space: nowrap; }
	.diff { display: inline-flex; gap: 6px; font: 11px var(--font-mono); }
	ins { color: var(--coverage-supported); text-decoration: none; }
	del { color: var(--destructive); text-decoration: none; }
	.checks { grid-column: 2 / -1; display: inline-flex; align-items: center; gap: 5px; padding-top: 6px; border-top: 1px dashed var(--border); font-size: 11px; color: var(--coverage-supported); }
	.closed { display: flex; flex-wrap: wrap; gap: 6px 14px; padding-left: 4px; }
	.closed span { display: inline-flex; align-items: center; gap: 5px; font: 11px var(--font-mono); color: var(--muted-foreground); }
	.closed :global(svg) { color: var(--coverage-supported); }
</style>
