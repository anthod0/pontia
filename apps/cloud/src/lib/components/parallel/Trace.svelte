<script lang="ts">
	import CheckIcon from 'phosphor-svelte/lib/CheckIcon';
	import GitPullRequestIcon from 'phosphor-svelte/lib/GitPullRequestIcon';
	import HashIcon from 'phosphor-svelte/lib/HashIcon';
	import DeviceMobileIcon from 'phosphor-svelte/lib/DeviceMobileIcon';
	import type { Agent } from '$lib/bot-stories';
	import AgentLogo from './AgentLogo.svelte';
	import BotAvatarMark from '$lib/components/bot-story/BotAvatarMark.svelte';
	import { claude, codex, juno, opencode, pi } from './agents';
	import { m } from '$lib/paraglide/messages';

	// One working day on a 09:00–19:00 axis. Each lane is one row of the board.
	const START = 9;
	const HOURS = 10;
	const frac = (time: string) => {
		const [hour, minute] = time.split(':').map(Number);
		return (hour + minute / 60 - START) / HOURS;
	};
	const at = (time: string) => `${frac(time) * 100}%`;

	// The playhead replays the day from 09:12 to 18:20, holds, then loops. One clock, --trace-p,
	// advances in axis fractions at a constant rate; every beat derives its state from it in CSS.
	const SWEEP_S = 8.6;
	const HOLD_S = 2.2;
	const P0 = frac('09:12');
	const P_END = frac('18:20');
	const RATE = (P_END - P0) / SWEEP_S;
	const clock = [
		`--p0: ${P0}`,
		`--p-end: ${P_END}`,
		`--p-max: ${P_END + HOLD_S * RATE}`,
		`--p-rest: ${P_END + 1.2 * RATE}`,
		`--s: ${RATE}`,
		`--cycle: ${SWEEP_S + HOLD_S}s`
	].join('; ');

	type Lane = { agent: Agent; title: () => string; from: string; to: string; branch: string; topic?: () => string };
	const lanes: Lane[] = [
		{ agent: claude, title: m.parallel_task_ui, from: '09:13', to: '15:40', branch: 'feat/settings-ui' },
		{ agent: codex, title: m.parallel_task_api, from: '09:13', to: '11:05', branch: 'review/settings-api' },
		{ agent: pi, title: m.parallel_task_tests, from: '09:14', to: '16:30', branch: 'test/settings' },
		{ agent: opencode, title: m.parallel_task_login, from: '14:05', to: '15:25', branch: 'fix/login-redirect', topic: m.parallel_topic_login }
	];
	const hours = ['09:00', '11:00', '13:00', '15:00', '17:00'];
</script>

<!-- Focusable so keyboard users can pause the loop the same way hovering does. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<figure class="trace" style={clock} style:--bot={juno.color} aria-labelledby="trace-caption" tabindex="0">
	<div class="head">
		<span class="who">
			<span class="avatar"><BotAvatarMark shape={juno.shape} color={juno.color} /></span>
			<b>{juno.name}</b><span class="mono">· {m.parallel_trace_day()}</span>
		</span>
		<ul class="legend" aria-hidden="true">
			<li><i class="key key-bot"></i>{m.parallel_trace_bot()}</li>
			<li><i class="key key-helper"></i>{m.parallel_trace_helper()}</li>
			<li><i class="key key-topic"></i>{m.parallel_trace_topic()}</li>
			<li><i class="key key-todo"></i>{m.parallel_trace_todo()}</li>
		</ul>
	</div>

	<div class="board" aria-hidden="true">
		<div class="grid">
			{#each hours as hour}<i style:left={at(hour)}></i>{/each}
			<span class="link link-helpers" style:left={at('09:13')} style:--c={frac('09:13')}></span>
			<span class="link link-topic" style:left={at('14:05')} style:--c={frac('14:05')}></span>
		</div>
		<div class="sweep"><span class="playhead"></span></div>

		<div class="label bot-label">
			<span class="avatar"><BotAvatarMark shape={juno.shape} color={juno.color} /></span>
			<span><b>{juno.name}</b><small>{m.parallel_trace_persistent()}</small></span>
		</div>
		<div class="track bot-track">
			<span class="thread" style:--from={at('09:00')} style:--to={at('19:00')}></span>
			{#each ['09:12', '11:05', '14:05', '15:25', '15:40', '16:30'] as time}<i class="tick" style:left={at(time)} style:--c={frac(time)}></i>{/each}
			<span class="todo" style:left={at('11:40')} style:--c={frac('11:40')}>
				<i class="diamond"></i>
				<span class="callout"><DeviceMobileIcon size={12} />{m.parallel_trace_answered()}</span>
			</span>
			<span class="pr" style:left={at('18:20')}>
				<span class="callout"><GitPullRequestIcon size={12} />{m.parallel_trace_ready()}</span>
			</span>
		</div>

		{#each lanes as lane}
			<div class="label">
				<AgentLogo agent={lane.agent} />
				<span>
					<b>{lane.title()}</b>
					<small>{#if lane.topic}<HashIcon size={11} />{lane.topic()}{:else}{lane.agent.client}{/if}</small>
				</span>
			</div>
			<div class="track">
				<span class={['bar', lane.topic && 'topic']} style:--from={at(lane.from)} style:--to={at(lane.to)} style:--f={frac(lane.from)} style:--e={frac(lane.to)}>
					<code>{lane.branch}</code>
					<CheckIcon size={11} weight="bold" />
				</span>
			</div>
		{/each}

		<div class="axis">
			{#each hours as hour}<span style:left={at(hour)}>{hour}</span>{/each}
		</div>
	</div>
	<figcaption id="trace-caption" class="sr-only">{m.parallel_trace_caption()}</figcaption>
</figure>

<style>
	.trace { --label: 236px; --row: 54px; --bot-row: 78px; --bot-y: 50px; position: relative; margin: 0; padding: 18px 24px 26px; border: 1px solid var(--border-strong); border-radius: var(--radius-panel); background: var(--card); box-shadow: 0 1px 0 rgb(255 255 255 / 70%) inset, 0 40px 80px -48px rgb(40 60 60 / 38%), 0 12px 24px -16px rgb(60 56 54 / 12%); }
	:global(.dark) .trace { box-shadow: 0 1px 0 rgb(255 255 255 / 4%) inset, 0 40px 80px -40px rgb(0 0 0 / 60%); }
	.trace:focus-visible { outline: 2px solid color-mix(in srgb, var(--primary) 55%, transparent); outline-offset: 3px; }

	/* Replay clock. --trace-p is the playhead position in axis fractions; past --p-end it keeps
	   counting through the hold so end-of-day beats can animate too. --s is clock units per second. */
	@property --trace-p { syntax: '<number>'; inherits: true; initial-value: 1; }
	.trace {
		--trace-p: var(--p-rest);
		--x: min(var(--trace-p), var(--p-end));
		--fade: clamp(0, (var(--p-max) - var(--trace-p)) / (0.45 * var(--s)), 1);
		animation: clock var(--cycle) linear 1s infinite backwards;
	}
	.trace:hover, .trace:focus-within { animation-play-state: paused; }
	@keyframes clock { from { --trace-p: var(--p0); } to { --trace-p: var(--p-max); } }
	/* --on ramps 0 → 1 once the playhead reaches --c, over --ramp seconds. */
	.link, .tick, .todo, .pr { --on: clamp(0, (var(--trace-p) - var(--c)) / (var(--ramp, 0.3) * var(--s)), 1); }

	.head { display: flex; align-items: center; justify-content: space-between; gap: 12px 24px; flex-wrap: wrap; padding-bottom: 16px; border-bottom: 1px solid var(--border); }
	.who { display: inline-flex; align-items: center; gap: 8px; font-size: 14px; color: var(--heading); }
	.who b { font-weight: 600; }
	.mono { font: 12px var(--font-mono); color: var(--muted-foreground); }
	.avatar { flex: none; width: 22px; height: 22px; }
	.legend { display: flex; flex-wrap: wrap; gap: 6px 18px; margin: 0; padding: 0; list-style: none; font: 11px var(--font-mono); color: var(--muted-foreground); }
	.legend li { display: inline-flex; align-items: center; gap: 7px; }
	.key { display: inline-block; }
	.key-bot { width: 14px; height: 2px; border-radius: 2px; background: var(--primary); }
	.key-helper, .key-topic { width: 14px; height: 8px; border-radius: 3px; border-left: 2px solid var(--primary); background: color-mix(in srgb, var(--primary) 22%, transparent); }
	.key-topic { border-color: var(--interrupted); background: color-mix(in srgb, var(--interrupted) 22%, transparent); }
	.key-todo { width: 8px; height: 8px; rotate: 45deg; border-radius: 1px; background: var(--warning); }

	.board { position: relative; display: grid; grid-template-columns: var(--label) minmax(0, 1fr); grid-template-rows: var(--bot-row) repeat(4, var(--row)) 30px; }
	.axis { grid-column: 2; position: relative; font: 11px var(--font-mono); color: var(--muted-foreground); }
	.axis span { position: absolute; top: 12px; translate: -50% 0; }
	.grid { position: absolute; z-index: 0; inset: 10px 0 30px var(--label); pointer-events: none; }
	.grid i { position: absolute; top: 0; bottom: -4px; width: 1px; background: var(--border); }

	/* Connectors from the Bot thread to the Helpers it starts. */
	.link { position: absolute; top: calc(var(--bot-y) - 10px); width: 0; border-left: 1px dashed color-mix(in srgb, var(--primary) 55%, transparent); --ramp: 0.4; transform-origin: top; scale: 1 var(--on); opacity: var(--fade); }
	.link-helpers { height: calc(var(--bot-row) - var(--bot-y) + var(--row) * 2.5); }
	.link-topic { height: calc(var(--bot-row) - var(--bot-y) + var(--row) * 3.5); border-color: color-mix(in srgb, var(--interrupted) 60%, transparent); }

	/* The playhead is a full-width box translated by the clock, clipped to the track area. Its final
	   position, 18:20, is the "now" marker of the static picture. */
	.sweep { position: absolute; z-index: 2; top: calc(var(--bot-y) - 4px); bottom: 26px; left: var(--label); right: 0; overflow: clip; pointer-events: none; }
	.playhead { position: absolute; inset: 4px 0 0; translate: calc(var(--x) * 100%) 0; border-left: 1px solid var(--primary); opacity: calc(clamp(0, (var(--trace-p) - var(--p0)) / (0.4 * var(--s)), 1) * var(--fade)); }
	.playhead::before { content: ''; position: absolute; top: -3px; left: -4px; width: 7px; height: 7px; border-radius: 50%; background: var(--primary); box-shadow: 0 0 0 3px color-mix(in srgb, var(--primary) 18%, transparent); }
	.playhead::after { content: ''; position: absolute; top: 0; bottom: 0; right: 100%; width: 56px; background: linear-gradient(90deg, transparent, color-mix(in srgb, var(--primary) 7%, transparent)); opacity: calc(1 - clamp(0, (var(--trace-p) - var(--p-end)) / (0.5 * var(--s)), 1)); }

	.label { grid-column: 1; display: flex; align-items: center; gap: 10px; min-width: 0; padding-right: 18px; }
	.label > span:last-child { display: grid; min-width: 0; }
	.label b { overflow: hidden; font-size: 13px; font-weight: 500; color: var(--heading); text-overflow: ellipsis; white-space: nowrap; }
	.label small { display: inline-flex; align-items: center; gap: 3px; font: 11px var(--font-mono); color: var(--muted-foreground); }
	.bot-label { align-self: start; padding-top: calc(var(--bot-y) - 18px); }
	.bot-label .avatar { width: 24px; height: 24px; }

	.track { grid-column: 2; position: relative; z-index: 1; }
	.thread { position: absolute; top: var(--bot-y); left: var(--from); right: calc(100% - var(--to)); height: 2px; translate: 0 -50%; border-radius: 2px; background: linear-gradient(90deg, transparent, var(--primary) 6%, var(--primary) 94%, transparent); }
	.tick { position: absolute; top: var(--bot-y); width: 7px; height: 7px; translate: -50% -50%; border: 2px solid var(--primary); border-radius: 50%; background: var(--card); --st: calc(var(--on) * var(--fade)); opacity: calc(0.35 + 0.65 * var(--st)); scale: calc(0.6 + 0.4 * var(--st)); }
	.todo, .pr { position: absolute; top: var(--bot-y); --st: calc(var(--on) * var(--fade)); --hit: clamp(0, (var(--trace-p) - var(--c)) / (0.02 * var(--s)), 1); }
	.todo { --ramp: 0.35; --k: clamp(0, (var(--trace-p) - var(--c)) / (1.1 * var(--s)), 1); }
	.pr { --c: var(--p-end); --ramp: 0.4; --k: clamp(0, (var(--trace-p) - var(--c)) / (1.2 * var(--s)), 1); }
	.diamond { position: absolute; width: 11px; height: 11px; translate: -50% -50%; rotate: 45deg; border-radius: 2px; background: var(--warning); opacity: calc(0.4 + 0.6 * var(--st)); scale: calc(0.7 + 0.3 * var(--st)); box-shadow: 0 0 0 calc(4px * var(--st) + 3px * (1 - var(--k)) * var(--hit)) color-mix(in srgb, var(--warning) 22%, transparent); }
	/* One soft ring expands from the Todo when it is answered. */
	.diamond::after { content: ''; position: absolute; inset: -1px; border: 1.5px solid var(--warning); border-radius: 3px; scale: calc(1 + 1.6 * var(--k)); opacity: calc((1 - var(--k)) * var(--hit) * 0.8); }
	.callout { position: absolute; bottom: 12px; display: inline-flex; align-items: center; gap: 5px; translate: -50% 0; padding: 3px 8px; border: 1px solid var(--border); border-radius: 999px; background: var(--card); font-size: 11px; font-weight: 500; color: var(--heading); white-space: nowrap; box-shadow: 0 6px 16px -10px rgb(60 56 54 / 40%); opacity: var(--st); transform: translateY(calc((1 - var(--st)) * 4px)); }
	.todo .callout :global(svg) { color: var(--warning); }
	.pr .callout { translate: -100% 0; margin-left: 10px; border-color: color-mix(in srgb, var(--primary) 45%, var(--border)); background: color-mix(in srgb, var(--primary) 7%, var(--card)); }
	.pr .callout::after { content: ''; position: absolute; inset: -1px; border-radius: inherit; box-shadow: 0 0 0 calc(10px * var(--k)) color-mix(in srgb, var(--primary) 30%, transparent); opacity: calc((1 - var(--k)) * var(--hit)); }
	.pr .callout :global(svg) { color: var(--primary); }

	/* Each bar's right edge follows the playhead from its start to its end time. */
	.bar { --r: clamp(0, (var(--x) - var(--f)) / (var(--e) - var(--f)), 1); position: absolute; top: 50%; left: var(--from); right: calc(100% - var(--to)); display: flex; align-items: center; justify-content: space-between; gap: 6px; height: 24px; min-width: 0; padding: 0 8px 0 10px; translate: 0 -50%; overflow: hidden; border-left: 2px solid var(--primary); border-radius: 3px 7px 7px 3px; background: color-mix(in srgb, var(--primary) 16%, var(--card)); color: var(--primary); clip-path: inset(0 calc((1 - var(--r)) * 100%) 0 0 round 3px 7px 7px 3px); opacity: var(--fade); }
	.bar code { overflow: hidden; font-size: 11px; color: color-mix(in srgb, var(--primary) 80%, var(--heading)); text-overflow: ellipsis; white-space: nowrap; }
	.bar :global(svg) { flex: none; }
	.bar.topic { border-color: var(--interrupted); background: color-mix(in srgb, var(--interrupted) 16%, var(--card)); color: var(--interrupted); }
	.bar.topic code { color: color-mix(in srgb, var(--interrupted) 75%, var(--heading)); }

	@media (prefers-reduced-motion: reduce) { .trace { animation: none; } }

	/* Narrow screens: each lane puts its label above its track and the connectors drop away. The
	   playhead shrinks to a marker riding the Bot thread so it never crosses the lane labels. */
	@media (max-width: 760px) {
		.trace { --row: 34px; padding: 14px 14px 18px; }
		.legend { display: none; }
		.board { grid-template-columns: minmax(0, 1fr); grid-template-rows: none; grid-auto-rows: auto; }
		.axis { grid-column: 1; height: 26px; }
		.axis span { top: 8px; }
		.axis span:first-child { translate: 0 0; }
		.grid { inset: 8px 0 26px 0; }
		.sweep { grid-column: 1; grid-row: 2; top: 38px; bottom: auto; left: 0; height: 14px; }
		.playhead::after { display: none; }
		.link, .grid i { display: none; }
		.axis { border-top: 1px solid var(--border); margin-top: 10px; }
		.todo .callout { translate: -24px 0; }
		.label, .track { grid-column: 1; }
		.label { padding: 12px 0 0; gap: 8px; }
		.track { height: var(--row); }
		.bot-track { height: 76px; }
		.bot-track .thread, .bot-track .tick, .bot-track .todo, .bot-track .pr { top: 42px; }
		.pr .callout { top: 12px; bottom: auto; }
		.callout { bottom: 10px; padding: 2px 7px; font-size: 10px; }
		.bar code { font-size: 10px; }
	}
	@media (max-width: 480px) {
		.bar code { display: none; }
		.bar { justify-content: flex-end; }
	}
</style>
