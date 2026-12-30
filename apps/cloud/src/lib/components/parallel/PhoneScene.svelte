<script lang="ts">
	import ArrowBendUpLeftIcon from 'phosphor-svelte/lib/ArrowBendUpLeftIcon';
	import ArrowUpIcon from 'phosphor-svelte/lib/ArrowUpIcon';
	import CheckIcon from 'phosphor-svelte/lib/CheckIcon';
	import LockSimpleIcon from 'phosphor-svelte/lib/LockSimpleIcon';
	import AgentLogo from './AgentLogo.svelte';
	import BotAvatarMark from '$lib/components/bot-story/BotAvatarMark.svelte';
	import { claude, codex, juno, pi } from './agents';
	import { m } from '$lib/paraglide/messages';

	const others = [
		{ agent: codex, title: m.parallel_task_api, done: true },
		{ agent: pi, title: m.parallel_task_tests, done: false }
	];
</script>

<div class="scene-phone">
	<div class="phone">
		<span class="notch"></span>
		<div class="top">
			<b>{m.parallel_messages()}</b>
			<span class="tabs"><span class="tab active">{m.parallel_trace_todo()}<i>1</i></span><span class="tab">{m.parallel_bookmarks()}</span></span>
		</div>

		<article class="todo card">
			<header>
				<span class="avatar"><BotAvatarMark shape={juno.shape} color={juno.color} /></span>
				<b>{juno.name}</b><span class="mono">11:40</span>
			</header>
			<p>{m.parallel_todo_question()}</p>
			<span class="from"><AgentLogo agent={claude} size={16} />{m.parallel_task_ui()}</span>
			<footer>
				<span class="action primary"><ArrowBendUpLeftIcon size={12} />{m.parallel_reply()}</span>
				<span class="action"><CheckIcon size={12} />{m.parallel_mark_done()}</span>
			</footer>
		</article>

		<div class="composer">
			<span class="quote">{m.parallel_todo_question()}</span>
			<span class="row"><span>{m.parallel_todo_answer()}</span><i><ArrowUpIcon size={11} weight="bold" /></i></span>
		</div>

		<span class="lock"><LockSimpleIcon size={11} weight="bold" />{m.parallel_encrypted()}</span>
	</div>

	<ul class="others" aria-hidden="true">
		{#each others as other}
			<li class="card">
				<AgentLogo agent={other.agent} size={20} />
				{#if other.done}
					<span class="state done"><CheckIcon size={10} weight="bold" />{m.parallel_state_done()}</span>
				{:else}
					<span class="state running"><i class="dot"></i>{m.parallel_state_working()}</span>
				{/if}
			</li>
		{/each}
	</ul>
</div>

<style>
	.scene-phone { position: relative; display: grid; place-items: center; }
	.phone { position: relative; z-index: 1; display: flex; flex-direction: column; gap: 12px; width: 268px; padding: 14px 14px 18px; border: 1px solid var(--border-strong); border-radius: 34px; background: var(--surface); box-shadow: 0 0 0 6px var(--card), 0 0 0 7px var(--border), 0 40px 60px -36px rgb(40 60 60 / 45%); }
	.notch { align-self: center; width: 72px; height: 6px; border-radius: 6px; background: var(--border-strong); }
	.top { display: flex; align-items: center; justify-content: space-between; padding: 2px 4px 0; }
	.top b { font-size: 15px; font-weight: 600; color: var(--heading); }
	.tabs { display: inline-flex; gap: 2px; padding: 2px; border-radius: 8px; background: var(--muted); font-size: 10.5px; }
	.tab { display: inline-flex; align-items: center; gap: 4px; padding: 3px 7px; border-radius: 6px; color: var(--muted-foreground); }
	.tab.active { background: var(--card); color: var(--heading); box-shadow: 0 1px 2px rgb(0 0 0 / 8%); }
	.tab i { display: grid; place-items: center; min-width: 14px; height: 14px; border-radius: 999px; background: var(--primary-solid); color: var(--primary-foreground); font-size: 9px; font-style: normal; }

	.todo { display: grid; gap: 8px; padding: 12px; border-color: color-mix(in srgb, var(--warning) 50%, var(--border)); }
	.todo header { display: flex; align-items: center; gap: 6px; font-size: 12px; color: var(--heading); }
	.todo header .mono { margin-left: auto; }
	.avatar { width: 18px; height: 18px; }
	.todo p { font-size: 12.5px; line-height: 1.5; color: var(--foreground); }
	.from { display: inline-flex; align-items: center; gap: 6px; font-size: 11px; color: var(--muted-foreground); }
	.todo footer { display: flex; gap: 6px; padding-top: 8px; border-top: 1px solid var(--border); }
	.action { display: inline-flex; align-items: center; gap: 4px; padding: 4px 9px; border: 1px solid var(--border); border-radius: 999px; font-size: 11px; color: var(--foreground); }
	.action.primary { border-color: transparent; background: var(--primary-solid); color: var(--primary-foreground); }

	.composer { display: grid; gap: 6px; padding: 8px 6px 6px 12px; border: 1px solid var(--border-stronger); border-radius: 18px; background: var(--card); font-size: 12px; }
	.quote { overflow: hidden; padding-left: 8px; border-left: 2px solid var(--primary); font-size: 10.5px; color: var(--muted-foreground); text-overflow: ellipsis; white-space: nowrap; }
	.row { display: flex; align-items: center; justify-content: space-between; gap: 8px; color: var(--heading); }
	.row span { animation: type 1.2s steps(22) 0.4s backwards; }
	.row i { display: grid; flex: none; place-items: center; width: 24px; height: 24px; border-radius: 50%; background: var(--primary-solid); color: var(--primary-foreground); }
	.lock { display: inline-flex; align-self: center; align-items: center; gap: 5px; font: 10.5px var(--font-mono); color: var(--olive); }

	/* The other Helpers, still at work beside the phone. */
	.others { position: absolute; z-index: 2; top: 30%; left: calc(50% + 112px); display: grid; justify-items: start; gap: 8px; margin: 0; padding: 0; list-style: none; }
	.others li { display: flex; align-items: center; gap: 8px; padding: 6px 10px 6px 6px; border-radius: 999px; }
	.others li:last-child { translate: 14px 0; }

	@keyframes type { from { clip-path: inset(0 100% 0 0); } }
	@media (prefers-reduced-motion: reduce) { .row span { animation: none; } }
	@media (max-width: 600px) {
		.scene-phone { gap: 14px; }
		.others { position: static; display: flex; flex-wrap: wrap; justify-content: center; }
		.others li:last-child { translate: none; }
	}
</style>
