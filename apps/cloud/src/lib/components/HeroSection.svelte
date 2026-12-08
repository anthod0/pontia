<script lang="ts">
	import ArrowRightIcon from 'phosphor-svelte/lib/ArrowRightIcon';
	import ArrowsInIcon from 'phosphor-svelte/lib/ArrowsInIcon';
	import ArrowsOutIcon from 'phosphor-svelte/lib/ArrowsOutIcon';
	import CheckIcon from 'phosphor-svelte/lib/CheckIcon';
	import CopyIcon from 'phosphor-svelte/lib/CopyIcon';
	import LockSimpleIcon from 'phosphor-svelte/lib/LockSimpleIcon';
	import DashboardDemo from '$lib/components/dashboard-demo/DashboardDemo.svelte';
	import { capturePublicEvent } from '$lib/analytics';
	import { m } from '$lib/paraglide/messages';
	import { localizeHref } from '$lib/paraglide/runtime';

	// Install command split into tokens so commands can be coloured; the copied text is their concatenation.
	const installTokens: { text: string; cmd?: boolean }[] = [
		{ text: 'npx', cmd: true },
		{ text: ' @pontia/cli init' }
	];
	const installCommand = installTokens.map((token) => token.text).join('');
	let copyStatus = $state<'idle' | 'copied' | 'error'>('idle');
	let demoFullscreen = $state(false);
	let demoActive = $state(false);
	let demoWindow = $state<HTMLDivElement>();
	let touchStart: { pointerId: number; x: number; y: number; time: number } | null = null;

	function withinDemo(target: EventTarget | null): boolean {
		return target instanceof Node && (demoWindow?.contains(target) || (target instanceof Element && Boolean(target.closest('.dashboard-demo-portal'))));
	}

	function handleDemoPointerDown(event: PointerEvent) {
		if (event.pointerType !== 'touch') {
			demoActive = true;
			return;
		}
		touchStart = { pointerId: event.pointerId, x: event.clientX, y: event.clientY, time: event.timeStamp };
	}

	function handleDemoPointerUp(event: PointerEvent) {
		if (!touchStart || event.pointerId !== touchStart.pointerId) return;
		const moved = Math.hypot(event.clientX - touchStart.x, event.clientY - touchStart.y);
		if (moved <= 10 && event.timeStamp - touchStart.time <= 500) demoActive = true;
		touchStart = null;
	}

	function deactivateAfterFocusLeaves() {
		queueMicrotask(() => {
			if (!withinDemo(document.activeElement)) demoActive = false;
		});
	}

	$effect(() => {
		if (!demoFullscreen) return;
		demoActive = true;

		const bodyOverflow = document.body.style.overflow;
		document.body.style.overflow = 'hidden';

		return () => {
			document.body.style.overflow = bodyOverflow;
		};
	});

	$effect(() => {
		const handlePointerDown = (event: PointerEvent) => {
			if (!withinDemo(event.target)) demoActive = false;
		};
		const handleFocus = (event: FocusEvent) => {
			demoActive = withinDemo(event.target);
		};
		const handleEscape = (event: KeyboardEvent) => {
			if (event.key !== 'Escape' || event.defaultPrevented || !demoActive) return;
			event.preventDefault();
			if (demoFullscreen) demoFullscreen = false;
			else demoActive = false;
		};
		const handleWindowBlur = () => {
			demoActive = false;
		};
		const handleWindowFocus = () => {
			if (demoFullscreen) demoActive = true;
		};
		document.addEventListener('pointerdown', handlePointerDown);
		document.addEventListener('focusin', handleFocus);
		window.addEventListener('keydown', handleEscape);
		window.addEventListener('blur', handleWindowBlur);
		window.addEventListener('focus', handleWindowFocus);

		return () => {
			document.removeEventListener('pointerdown', handlePointerDown);
			document.removeEventListener('focusin', handleFocus);
			window.removeEventListener('keydown', handleEscape);
			window.removeEventListener('blur', handleWindowBlur);
			window.removeEventListener('focus', handleWindowFocus);
		};
	});

	async function copyCommand() {
		try {
			await navigator.clipboard.writeText(installCommand);
			copyStatus = 'copied';
			void capturePublicEvent('install_command_copied', { placement: 'hero' });
		} catch {
			copyStatus = 'error';
		}
	}
</script>

<section class="hero" aria-labelledby="hero-title">
	<div class="backdrop" aria-hidden="true"></div>

	<div class="hero-copy page-width">
		<h1 id="hero-title">
			<span class="line enter" style="--d: 1">{m.hero_title_first()}</span>
			<span class="line accent enter" style="--d: 2">{m.hero_title_second()}</span>
		</h1>
		<p class="hero-description enter" style="--d: 3">{m.hero_description()}</p>

		<div class="install enter" style="--d: 4">
			<div id="install-command" class="install-command">
				<code><span class="prompt">$</span>{#each installTokens as token}{#if token.cmd}<span class="cmd">{token.text}</span>{:else}{token.text}{/if}{/each}</code>
				<button class="button" onclick={copyCommand} aria-label={copyStatus === 'copied' ? m.copy_install_command_again() : m.copy_install_command()} title={m.copy_install_command()}>
					{#if copyStatus === 'copied'}<CheckIcon size={16} />{m.copied_short()}{:else}<CopyIcon size={16} />{m.copy()}{/if}
				</button>
			</div>
			<p class="install-meta">
				<span class:copied={copyStatus === 'copied'} class:error={copyStatus === 'error'} aria-live="polite">{copyStatus === 'copied' ? m.hero_copied_hint() : copyStatus === 'error' ? m.hero_copy_failed() : m.hero_requirements()}</span>
				<span class="separator" aria-hidden="true"></span>
				<a href={localizeHref('/docs/getting-started')} data-analytics-event="get_started_clicked" data-analytics-placement="hero">{m.setup_guide()}<ArrowRightIcon size={12} /></a>
			</p>
			<a class="pkg-download" href="/download/macos" download="Pontia.pkg">{m.download_macos_pkg()}<ArrowRightIcon size={14} /></a>
			<p class="install-links">
				<span>{m.hero_installed()} <a href="https://app.pontia.dev" data-analytics-event="dashboard_link_clicked">{m.open_dashboard()}<ArrowRightIcon size={14} /></a></span>
				<span class="divider" aria-hidden="true"></span>
				<a class="github-link" href="https://github.com/anthod0/pontia" target="_blank" rel="noreferrer">
					<svg viewBox="0 0 24 24" width="18" height="18" fill="currentColor" aria-hidden="true">
						<path d="M12 .297c-6.63 0-12 5.373-12 12 0 5.303 3.438 9.8 8.205 11.385.6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.04-3.338.724-4.042-1.61-4.042-1.61C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729 1.205.084 1.838 1.236 1.838 1.236 1.07 1.835 2.809 1.305 3.495.998.108-.776.417-1.305.76-1.605-2.665-.3-5.466-1.332-5.466-5.93 0-1.31.465-2.38 1.235-3.22-.135-.303-.54-1.523.105-3.176 0 0 1.005-.322 3.3 1.23.96-.267 1.98-.399 3-.405 1.02.006 2.04.138 3 .405 2.28-1.552 3.285-1.23 3.285-1.23.645 1.653.24 2.873.12 3.176.765.84 1.23 1.91 1.23 3.22 0 4.61-2.805 5.625-5.475 5.92.42.36.81 1.096.81 2.22 0 1.606-.015 2.896-.015 3.286 0 .315.21.69.825.57C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12"></path>
					</svg>
					GitHub
				</a>
			</p>
		</div>
	</div>

	<figure class="dashboard-preview page-width enter" class:demo-expanded={demoFullscreen} style="--d: 5">
		<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
		<div
			bind:this={demoWindow}
			class="window"
			class:demo-active={demoActive}
			class:fullscreen={demoFullscreen}
			tabindex="0"
			role="group"
			aria-labelledby="hero-demo-caption"
			onfocusin={() => (demoActive = true)}
			onfocusout={deactivateAfterFocusLeaves}
			onpointerdown={handleDemoPointerDown}
			onpointerup={handleDemoPointerUp}
			onpointercancel={() => (touchStart = null)}
		>
			<div class="window-bar" aria-hidden="true">
				<span class="lights"><i></i><i></i><i></i></span>
				<span class="address"><LockSimpleIcon size={11} weight="bold" />app.pontia.dev/studio</span>
			</div>
			<button
				type="button"
				class="fullscreen-toggle"
				aria-label={demoFullscreen ? m.hero_demo_exit_fullscreen() : m.hero_demo_enter_fullscreen()}
				title={demoFullscreen ? m.hero_demo_exit_fullscreen() : m.hero_demo_enter_fullscreen()}
				onclick={() => (demoFullscreen = !demoFullscreen)}
			>
				{#if demoFullscreen}
					<ArrowsInIcon />
					<span>{m.hero_demo_exit_fullscreen()}</span>
					<kbd>Esc</kbd>
				{:else}
					<ArrowsOutIcon />
				{/if}
			</button>
			<div class="dashboard-frame"><DashboardDemo /></div>
		</div>
		<figcaption id="hero-demo-caption" class="sr-only">{m.hero_demo_caption()}</figcaption>
	</figure>
</section>

<style>
	.hero { position: relative; overflow: hidden; padding-top: 72px; --grid-dot: #dedbd4; --accent-1: #2f6f72; --accent-2: #458588; --accent-3: #6aa19a; --inset-highlight: rgb(255 255 255 / 80%); }
	:global(.dark) .hero { --grid-dot: #3c3836; --accent-1: #90b1a7; --accent-2: #83a598; --accent-3: #779d96; --inset-highlight: rgb(255 255 255 / 4%); }

	/* Dotted grid with a teal glow, fading out toward the demo. */
	.backdrop { position: absolute; z-index: -1; inset: 0 0 auto; height: 900px; pointer-events: none; background: radial-gradient(ellipse 45% 40% at 50% 30%, rgb(69 133 136 / 12%), transparent 70%), radial-gradient(circle at 1px 1px, var(--grid-dot) 1px, transparent 0) 0 0 / 22px 22px; mask-image: radial-gradient(ellipse 70% 65% at 50% 25%, #000 30%, transparent 75%); }

	.hero-copy { display: flex; flex-direction: column; align-items: center; text-align: center; }

	h1 { display: flex; flex-direction: column; font-size: clamp(44px, 7.4vw, 92px); font-weight: 500; line-height: 1; letter-spacing: -0.055em; }
	.accent { padding-bottom: 0.08em; background: linear-gradient(100deg, var(--accent-1) 10%, var(--accent-2) 45%, var(--accent-3) 60%, var(--accent-2) 75%); background-size: 220% 100%; background-clip: text; -webkit-background-clip: text; color: transparent; }
	.hero-description { max-width: 520px; margin-top: 24px; font-size: 18px; line-height: 1.6; color: var(--muted-foreground); text-wrap: balance; }

	.install { display: flex; flex-direction: column; align-items: center; width: min(100%, 540px); margin-top: 36px; }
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
	.install-meta a, .install-links a { display: inline-flex; align-items: center; gap: 4px; color: var(--foreground); font-weight: 500; }
	.install-meta a:hover, .install-links a:hover { color: var(--primary); }
	.pkg-download { display: inline-flex; align-items: center; gap: 4px; margin-top: 16px; color: var(--primary); font-size: 14px; font-weight: 500; }
	.pkg-download:hover { text-decoration: underline; }
	.install-links { display: flex; flex-wrap: wrap; align-items: center; justify-content: center; gap: 10px 22px; margin-top: 26px; font-size: 14px; color: var(--muted-foreground); }
	.install-links .divider { width: 1px; height: 14px; background: var(--border-strong); }
	.install-links .github-link { gap: 6px; }

	.dashboard-preview { margin: 88px auto 0; padding-bottom: 96px; }
	.dashboard-preview.demo-expanded { animation: none; }
	.window { position: relative; overflow: hidden; outline: none; border: 1px solid var(--border-strong); border-radius: 12px; background: var(--surface); box-shadow: 0 1px 0 var(--inset-highlight) inset, 0 40px 80px -40px rgb(40 60 60 / 35%), 0 12px 24px -12px rgb(60 56 54 / 12%); transition: border-color 140ms ease, box-shadow 140ms ease; }
	.window.demo-active { border-color: color-mix(in srgb, var(--primary) 45%, var(--border-strong)); box-shadow: 0 1px 0 var(--inset-highlight) inset, 0 0 0 2px color-mix(in srgb, var(--primary) 16%, transparent), 0 40px 80px -40px rgb(40 60 60 / 35%), 0 12px 24px -12px rgb(60 56 54 / 12%); }
	.window.fullscreen { --fullscreen-controls-height: 56px; position: fixed; z-index: 50; inset: 0; padding-top: var(--fullscreen-controls-height); border: 0; border-radius: 0; background: var(--muted); box-shadow: none; }
	.window:not(.demo-active):not(.fullscreen) :global(.dashboard-demo .demo-scroll),
	.window:not(.demo-active):not(.fullscreen) :global(.dashboard-demo .overflow-auto),
	.window:not(.demo-active):not(.fullscreen) :global(.dashboard-demo .overflow-x-auto),
	.window:not(.demo-active):not(.fullscreen) :global(.dashboard-demo .overflow-y-auto) { overflow: hidden !important; overscroll-behavior: auto !important; }
	.window-bar { display: grid; grid-template-columns: 1fr auto 1fr; align-items: center; height: 40px; padding-inline: 14px; border-bottom: 1px solid var(--border); background: var(--muted); }
	.lights { display: flex; gap: 7px; }
	.lights i { width: 10px; height: 10px; border-radius: 50%; background: var(--border-strong); }
	.address { display: inline-flex; align-items: center; gap: 6px; padding: 4px 14px; border-radius: 6px; background: var(--background); font: 11px var(--font-mono); color: var(--muted-foreground); }
	.address :global(svg) { color: var(--olive); }
	.fullscreen-toggle { position: absolute; z-index: 40; top: 6px; right: 8px; display: grid; place-items: center; width: 28px; height: 28px; border-radius: var(--radius-field); color: var(--muted-foreground); }
	.fullscreen-toggle:hover { background: var(--background); color: var(--foreground); }
	.fullscreen-toggle:focus-visible { outline: 2px solid var(--primary); outline-offset: 1px; }
	.fullscreen-toggle :global(svg) { width: 16px; height: 16px; }
	.dashboard-frame { height: 640px; overflow: hidden; }
	.fullscreen .window-bar { display: none; }
	.fullscreen .fullscreen-toggle { top: 8px; right: auto; left: 50%; display: flex; width: auto; height: 40px; padding: 0 8px 0 14px; transform: translateX(-50%); gap: 8px; border: 0; border-radius: 999px; background: var(--foreground); color: var(--background); box-shadow: 0 6px 20px rgb(0 0 0 / 24%); white-space: nowrap; }
	.fullscreen .fullscreen-toggle:hover { background: color-mix(in srgb, var(--foreground) 88%, var(--background)); color: var(--background); }
	.fullscreen .fullscreen-toggle:focus-visible { outline-offset: 2px; }
	.fullscreen .fullscreen-toggle kbd { padding: 3px 7px; border: 1px solid color-mix(in srgb, var(--background) 28%, transparent); border-radius: 999px; background: color-mix(in srgb, var(--background) 14%, transparent); font: 10px/1 var(--font-mono); }
	.fullscreen .dashboard-frame { height: calc(100dvh - var(--fullscreen-controls-height)); }

	/* Load sequence: copy rises in line by line, then the demo window.
	   `backwards` fill leaves no transform or filter behind, so text renders crisply afterwards. */
	.enter { animation: rise 0.9s var(--ease-out) backwards; animation-delay: calc(var(--d, 0) * 90ms); }
	.accent { animation: rise 0.9s var(--ease-out) backwards, sheen 6s ease-in-out 1.2s infinite; animation-delay: 180ms, 1.2s; }
	@keyframes rise { from { opacity: 0; transform: translateY(20px); filter: blur(6px); } to { opacity: 1; transform: none; filter: none; } }
	@keyframes sheen { 0%, 100% { background-position: 100% 0; } 50% { background-position: 0 0; } }

	@media (prefers-reduced-motion: reduce) {
		.enter, .accent { animation: none; }
	}
	@media (max-width: 760px) {
		.hero { padding-top: 48px; }
		.hero-description { font-size: 16px; }
		.dashboard-preview { margin-top: 72px; padding-bottom: 64px; }
		.dashboard-frame { height: 560px; }
		.address { display: none; }
	}
	@media (max-width: 600px) {
		h1 { font-size: clamp(36px, 11vw, 48px); }
		.hero-description { font-size: 15px; }
		.install { margin-top: 28px; }
		.install-command { gap: 8px; padding-left: 16px; }
		.install-command code { font-size: 12.5px; }
		.install-command button { min-height: 40px; padding: 8px 14px; font-size: 13px; }
		.install-links { margin-top: 20px; gap: 10px 16px; font-size: 13px; }
		/* On phones the demo renders inside a phone frame instead of a browser window. */
		.window { width: min(82%, 300px); margin-inline: auto; border: 4px solid #282828; border-radius: 34px; box-shadow: 0 0 0 1px #45433e, 0 40px 80px -40px rgb(40 60 60 / 45%), 0 12px 24px -12px rgb(60 56 54 / 18%); }
		.window-bar { display: none; }
		.dashboard-frame { height: min(540px, 130vw); }
		.fullscreen-toggle { top: 12px; right: 12px; width: 36px; height: 36px; border: 1px solid var(--border); border-radius: 50%; background: color-mix(in srgb, var(--background) 86%, transparent); color: var(--foreground); box-shadow: 0 4px 16px rgb(0 0 0 / 12%); backdrop-filter: blur(10px); }
		.window.fullscreen { width: auto; margin: 0; border: 0; border-radius: 0; box-shadow: none; }
		.fullscreen .dashboard-frame { height: calc(100dvh - var(--fullscreen-controls-height)); }
	}
</style>
