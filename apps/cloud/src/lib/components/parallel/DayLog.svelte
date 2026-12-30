<script lang="ts">
	import AskScene from './AskScene.svelte';
	import HelpersScene from './HelpersScene.svelte';
	import PhoneScene from './PhoneScene.svelte';
	import TopicScene from './TopicScene.svelte';
	import ReportScene from './ReportScene.svelte';
	import ArrowRightIcon from 'phosphor-svelte/lib/ArrowRightIcon';
	import { reveal } from '$lib/reveal';
	import { localizeHref } from '$lib/paraglide/runtime';
	import { m } from '$lib/paraglide/messages';

	const beats = [
		{ time: '09:12', title: m.parallel_ask_title, text: m.parallel_ask_text, scene: AskScene, href: '/docs/workspaces', link: m.docs_workspaces },
		{ time: '09:14', title: m.parallel_fan_title, text: m.parallel_fan_text, scene: HelpersScene, href: '/docs/bots/helpers', link: m.docs_bot_helpers },
		{ time: '11:40', title: m.parallel_todo_title, text: m.parallel_todo_text, scene: PhoneScene, href: '/docs/bots/chat', link: m.docs_bot_chat },
		{ time: '14:05', title: m.parallel_topic_title, text: m.parallel_topic_text, scene: TopicScene, href: '/docs/bots', link: m.docs_bots },
		{ time: '18:20', title: m.parallel_report_title, text: m.parallel_report_text, scene: ReportScene, href: '/docs/dashboard', link: m.docs_dashboard }
	];
</script>

<section class="day page-width" aria-labelledby="day-title">
	<header class="intro" {@attach reveal()}>
		<p class="kicker reveal">{m.parallel_day_kicker()}</p>
		<h2 id="day-title" class="section-title reveal" style="--i: 1">{m.parallel_day_title()}</h2>
		<p class="lede reveal" style="--i: 2">{m.parallel_day_intro()}</p>
	</header>

	<ol class="log">
		{#each beats as beat, index}
			<li class="beat" {@attach reveal()}>
				<time class="reveal">{beat.time}</time>
				<div class="copy reveal" style="--i: 1">
					<h3>{beat.title()}</h3>
					<p>{beat.text()}</p>
					<a href={localizeHref(beat.href)}>{beat.link()}<ArrowRightIcon size={12} /></a>
				</div>
				<div class={['stage reveal', index === 2 && 'stage-phone']} style="--i: 2" aria-hidden="true">
					<beat.scene />
				</div>
			</li>
		{/each}
	</ol>
</section>

<style>
	.day { padding-block: 120px 40px; }
	.intro { max-width: 640px; }
	.kicker { font: 12px var(--font-mono); letter-spacing: 0.08em; text-transform: uppercase; color: var(--primary); }
	.intro h2 { margin-top: 14px; }
	.lede { margin-top: 14px; font-size: 16px; line-height: 1.7; color: var(--muted-foreground); text-wrap: pretty; }

	/* A day log: timestamps sit on a rail, each entry pairs a short note with what was on screen. */
	.log { position: relative; margin: 64px 0 0; padding: 0; list-style: none; }
	.log::before { content: ''; position: absolute; top: 12px; bottom: 40px; left: 5px; width: 1px; background: linear-gradient(var(--border-strong), var(--border-strong) 85%, transparent); }
	.beat { position: relative; display: grid; grid-template-columns: 96px minmax(0, 0.78fr) minmax(0, 1.22fr); gap: 0 48px; align-items: start; padding-block: 0 96px; }
	time { position: relative; padding-left: 26px; font: 500 13px var(--font-mono); color: var(--primary); line-height: 26px; }
	time::before { content: ''; position: absolute; top: 8px; left: 0; width: 11px; height: 11px; border: 2px solid var(--primary); border-radius: 50%; background: var(--background); box-sizing: border-box; }
	.copy a { display: inline-flex; align-items: center; gap: 6px; margin-top: 18px; font-size: 13px; font-weight: 500; color: var(--link); }
	.copy a :global(svg) { transition: translate 0.15s; }
	.copy a:hover { color: var(--primary); }
	.copy a:hover :global(svg) { translate: 3px 0; }
	h3 { font-size: 24px; font-weight: 500; line-height: 1.25; letter-spacing: -0.025em; text-wrap: balance; }
	.copy p { margin-top: 14px; font-size: 15px; line-height: 1.75; color: var(--muted-foreground); text-wrap: pretty; }
	:global(:root:lang(zh-Hans)) :is(h3, .copy p, .lede, .intro h2) { word-break: keep-all; }
	:global(:root:lang(ja)) :is(h3, .copy p, .lede, .intro h2) { word-break: auto-phrase; }

	.stage { display: grid; grid-template-columns: minmax(0, 1fr); align-items: center; min-height: 320px; padding: 32px 28px; border: 1px solid var(--border); border-radius: var(--radius-panel); background: radial-gradient(circle at 1px 1px, var(--border) 1px, transparent 0) 0 0 / 22px 22px, var(--surface); }
	.stage-phone { padding-block: 36px; }

	/* Shared pieces of the product scenes. */
	.stage :global(.card) { border: 1px solid var(--border); border-radius: 12px; background: var(--card); box-shadow: 0 20px 40px -30px rgb(60 56 54 / 45%); }
	:global(.dark) .stage :global(.card) { box-shadow: 0 20px 40px -24px rgb(0 0 0 / 60%); }
	.stage :global(.mono) { font: 11px var(--font-mono); color: var(--muted-foreground); }
	.stage :global(.msg) { width: fit-content; max-width: 86%; padding: 8px 12px; border-radius: 14px; font-size: 13px; line-height: 1.5; }
	.stage :global(.msg.user) { align-self: flex-end; border-bottom-right-radius: 4px; background: var(--primary-solid); color: var(--primary-foreground); }
	.stage :global(.msg.bot) { align-self: flex-start; border: 1px solid var(--border); border-bottom-left-radius: 4px; background: var(--surface); color: var(--foreground); }
	.stage :global(.state) { display: inline-flex; flex: none; align-items: center; gap: 6px; font: 11px var(--font-mono); white-space: nowrap; }
	.stage :global(.state.running) { color: var(--color-busy); }
	.stage :global(.state.done) { color: var(--coverage-supported); }
	.stage :global(.dot) { width: 6px; height: 6px; border-radius: 50%; background: currentColor; animation: pulse 1.6s ease-out infinite; }

	@keyframes pulse { 0% { box-shadow: 0 0 0 0 rgb(215 153 33 / 50%); } 100% { box-shadow: 0 0 0 6px rgb(215 153 33 / 0%); } }
	@media (prefers-reduced-motion: reduce) { .stage :global(.dot) { animation: none; } }

	@media (max-width: 1000px) {
		.beat { grid-template-columns: 80px minmax(0, 1fr); gap: 20px 32px; }
		.stage { grid-column: 2; }
	}
	@media (max-width: 760px) {
		.day { padding-top: 88px; }
		.log { margin-top: 44px; }
		.log::before { left: 5px; }
		.beat { grid-template-columns: minmax(0, 1fr); gap: 12px; padding: 0 0 64px 28px; }
		time { margin-left: -28px; }
		.stage { grid-column: 1; min-height: 0; margin-top: 8px; padding: 18px 14px; }
		h3 { font-size: 21px; }
		.copy p { margin-top: 10px; }
	}
</style>
