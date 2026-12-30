<script lang="ts">
	import CheckIcon from 'phosphor-svelte/lib/CheckIcon';
	import FileMagnifyingGlassIcon from 'phosphor-svelte/lib/FileMagnifyingGlassIcon';
	import GitBranchIcon from 'phosphor-svelte/lib/GitBranchIcon';
	import PencilSimpleIcon from 'phosphor-svelte/lib/PencilSimpleIcon';
	import TerminalWindowIcon from 'phosphor-svelte/lib/TerminalWindowIcon';
	import ChatCircleTextIcon from 'phosphor-svelte/lib/ChatCircleTextIcon';
	import AgentLogo from './AgentLogo.svelte';
	import { claude, codex, pi } from './agents';
	import { m } from '$lib/paraglide/messages';

	// Three native Sessions, cascaded like windows on a desk. The front one is the newest.
	const sessions = [
		{ agent: claude, title: m.parallel_task_ui, branch: 'feat/settings-ui', done: false, steps: [
			{ icon: FileMagnifyingGlassIcon, text: m.parallel_step_read },
			{ icon: PencilSimpleIcon, text: m.parallel_step_edit, file: 'routes/settings/+page.svelte' }
		] },
		{ agent: codex, title: m.parallel_task_api, branch: 'review/settings-api', done: true, steps: [
			{ icon: FileMagnifyingGlassIcon, text: m.parallel_step_diff },
			{ icon: ChatCircleTextIcon, text: m.parallel_step_notes }
		] },
		{ agent: pi, title: m.parallel_task_tests, branch: 'test/settings', done: false, steps: [
			{ icon: PencilSimpleIcon, text: m.parallel_step_cases },
			{ icon: TerminalWindowIcon, text: m.parallel_step_run, file: 'bun test settings' }
		] }
	];
</script>

<ol class="stack">
	{#each sessions as session, index}
		<li class="session card" style:--i={index}>
			<div class="head">
				<AgentLogo agent={session.agent} size={24} />
				<span class="title"><b>{session.title()}</b><small>{session.agent.client}</small></span>
				{#if session.done}
					<span class="state done"><CheckIcon size={11} weight="bold" />{m.parallel_state_done()}</span>
				{:else}
					<span class="state running"><i class="dot"></i>{m.parallel_state_working()}</span>
				{/if}
			</div>
			<ul>
				{#each session.steps as step, stepIndex}
					<li class={[!session.done && stepIndex === session.steps.length - 1 && 'live']}>
						<step.icon size={14} />
						<span>{step.text()}</span>
						{#if step.file}<code>{step.file}</code>{/if}
					</li>
				{/each}
			</ul>
			<code class="branch"><GitBranchIcon size={11} />{session.branch}</code>
		</li>
	{/each}
</ol>

<style>
	.stack { position: relative; display: grid; gap: 12px; width: min(100%, 500px); margin: 0 auto; padding: 0; list-style: none; }
	.session { position: relative; padding: 12px 14px 12px; margin-left: calc(var(--i) * 22px); margin-right: calc((2 - var(--i)) * 22px); }
	.head { display: flex; align-items: center; gap: 10px; }
	.title { display: grid; flex: 1; min-width: 0; }
	.title b { overflow: hidden; font-size: 13px; font-weight: 500; color: var(--heading); text-overflow: ellipsis; white-space: nowrap; }
	.title small { font: 11px var(--font-mono); color: var(--muted-foreground); }
	ul { display: grid; gap: 6px; margin: 10px 0 0 34px; padding: 0; list-style: none; }
	ul li { display: flex; align-items: center; gap: 7px; min-width: 0; font-size: 12px; color: var(--muted-foreground); }
	ul li :global(svg) { flex: none; color: var(--olive); }
	ul li.live { color: var(--foreground); }
	ul li.live :global(svg) { color: var(--color-busy); }
	ul code { overflow: hidden; font-size: 11px; color: var(--muted-foreground); text-overflow: ellipsis; white-space: nowrap; }
	.branch { display: flex; align-items: center; gap: 4px; margin: 10px 0 0 34px; padding-top: 8px; border-top: 1px dashed var(--border); font-size: 10.5px; color: var(--muted-foreground); }

	@media (max-width: 600px) {
		.session { margin-inline: 0; }
		ul, .branch { margin-left: 0; }
	}
</style>
