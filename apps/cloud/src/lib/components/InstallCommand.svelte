<script lang="ts">
	import ArrowRightIcon from 'phosphor-svelte/lib/ArrowRightIcon';
	import { m } from '$lib/paraglide/messages';
	import { localizeHref } from '$lib/paraglide/runtime';
	import CheckIcon from 'phosphor-svelte/lib/CheckIcon';
	import CopyIcon from 'phosphor-svelte/lib/CopyIcon';
	import { capturePublicEvent } from '$lib/analytics';

	let { hero = false }: { hero?: boolean } = $props();

	// Install command split into tokens so commands can be coloured; the copied text is their concatenation.
	const installTokens: { text: string; cmd?: boolean }[] = [
		{ text: 'npx', cmd: true },
		{ text: ' @pontia/cli init' }
	];
	const installCommand = installTokens.map((token) => token.text).join('');
	let copyStatus = $state<'idle' | 'copied' | 'error'>('idle');

	async function copyCommand() {
		try {
			await navigator.clipboard.writeText(installCommand);
			copyStatus = 'copied';
			if (hero) void capturePublicEvent('install_command_copied', { placement: 'hero' });
		} catch {
			copyStatus = 'error';
		}
	}
</script>

<div class="install" class:hero>
	<div id="install-command" class="install-command">
		<code><span class="prompt">$</span>{#each installTokens as token}{#if token.cmd}<span class="cmd">{token.text}</span>{:else}{token.text}{/if}{/each}</code>
		<button class="button" onclick={copyCommand} aria-label={copyStatus === 'copied' ? m.copy_install_command_again() : m.copy_install_command()} title={m.copy_install_command()}>
			{#if copyStatus === 'copied'}<CheckIcon size={16} /><span>{m.copied_short()}</span>{:else}<CopyIcon size={16} /><span>{m.copy()}</span>{/if}
		</button>
	</div>
	<p class="install-meta" class:sr-only={!hero && copyStatus !== 'error'}>
		<span class:copied={copyStatus === 'copied'} class:error={copyStatus === 'error'} aria-live="polite">{copyStatus === 'copied' ? m.hero_copied_hint() : copyStatus === 'error' ? m.hero_copy_failed() : m.hero_requirements()}</span>
		{#if hero}
			<span class="separator" aria-hidden="true"></span>
			<a href={localizeHref('/docs/getting-started')} data-analytics-event="get_started_clicked" data-analytics-placement="hero">{m.setup_guide()}<ArrowRightIcon size={12} /></a>
		{/if}
	</p>
</div>

<style>
	.install { display: flex; flex-direction: column; align-items: center; width: min(100%, 540px); }
	.install:not(.hero) { container-type: inline-size; }
	.hero { margin-top: 28px; }
	.install-command { display: flex; align-items: center; gap: 12px; width: 100%; padding: 6px 6px 6px 24px; background: var(--code-bg); border: 1px solid var(--code-border); border-radius: var(--radius-action); color: var(--code-fg); text-align: left; box-shadow: 0 18px 36px -22px rgb(40 60 60 / 55%); }
	:global(.dark) .install-command { background: var(--code-panel); border-color: var(--border-strong); }
	.install-command code { flex: 1; min-width: 0; font-size: 15px; line-height: 1.6; white-space: nowrap; }
	.install-command .prompt { margin-right: 10px; color: var(--code-muted); user-select: none; }
	.install-command .cmd { color: var(--code-aqua); }
	.install-command button { flex: none; min-height: 44px; padding: 10px 18px; border-radius: var(--radius-action); gap: 8px; }
	.install-command button:focus-visible { outline-color: var(--code-aqua); }
	.install-meta { display: flex; align-items: center; justify-content: center; gap: 10px; margin-top: 14px; font-size: 12px; color: var(--muted-foreground); }
	.install-meta .separator { width: 3px; height: 3px; border-radius: 50%; background: var(--border-stronger); }
	.install-meta .copied { color: var(--primary); }
	.install-meta .error { color: var(--destructive); }
	.install-meta a { display: inline-flex; align-items: center; gap: 4px; color: var(--foreground); font-weight: 500; }
	.install-meta a:hover { color: var(--primary); }

	@media (max-width: 600px) {
		.install-command { gap: 8px; padding-left: 16px; }
		.install-command code { font-size: 12.5px; }
		.install-command button { min-height: 40px; padding: 8px 14px; font-size: 13px; }
	}
	@container (max-width: 390px) {
		.install-command button { padding-inline: 12px; }
		.install-command button span { display: none; }
	}
</style>
