<script lang="ts">
	import ArrowRightIcon from 'phosphor-svelte/lib/ArrowRightIcon';
	import ArrowUpRightIcon from 'phosphor-svelte/lib/ArrowUpRightIcon';
	import { serializeJsonLd, siteOrigin } from '$lib/site';
	import { reveal } from '$lib/reveal';
	import { stories } from '$lib/bot-stories';
	import AgentLogo from '$lib/components/parallel/AgentLogo.svelte';
	import DayLog from '$lib/components/parallel/DayLog.svelte';
	import Trace from '$lib/components/parallel/Trace.svelte';
	import { clients } from '$lib/components/parallel/agents';
	import StoryTabAvatar from '$lib/components/bot-story/StoryTabAvatar.svelte';
	import SiteFooter from '$lib/components/SiteFooter.svelte';
	import SiteHeader from '$lib/components/SiteHeader.svelte';
	import LocaleLinks from '$lib/components/LocaleLinks.svelte';
	import { m } from '$lib/paraglide/messages';
	import { getLocale, localizeHref } from '$lib/paraglide/runtime';

	const url = `${siteOrigin}${localizeHref('/use-cases/parallel-coding-bots')}`;
	const image = `${siteOrigin}/og.png`;
	const title = `${m.parallel_label()} — Pontia`;
	const description = m.parallel_description();
	const repository = 'https://github.com/anthod0/pontia';

	const structuredData = {
		'@context': 'https://schema.org',
		'@type': 'WebPage',
		name: title,
		url,
		description,
		inLanguage: getLocale(),
		about: { '@type': 'SoftwareApplication', name: 'Pontia', applicationCategory: 'DeveloperApplication', operatingSystem: 'Linux, macOS' }
	};

	const jsonLd = `<script type="application/ld+json">${serializeJsonLd(structuredData)}\x3c/script>`;

	const specs = [
		[m.parallel_local_title, m.parallel_local_text],
		[m.parallel_e2ee_title, m.parallel_e2ee_text],
		[m.parallel_anywhere_title, m.parallel_anywhere_text],
		[m.parallel_open_title, m.parallel_open_text]
	];
	const clientList = new Intl.ListFormat(getLocale(), { type: 'disjunction' }).format(clients.map((client) => client.client));
	const questions = [
		[m.parallel_os(), m.parallel_clients({ clients: clientList })],
		[m.parallel_repo_q(), m.parallel_repo_a()],
		[m.parallel_remote(), m.parallel_access()],
		[m.parallel_price(), m.parallel_license()]
	];
	const docs = [
		['/docs/bots', m.docs_bots()],
		['/docs/bots/helpers', m.docs_bot_helpers()],
		['/docs/bots/chat', m.docs_bot_chat()],
		['/docs/remote-access', m.docs_remote_access()]
	];
</script>

<svelte:head>
	<title>{title}</title>
	<meta name="description" content={description} />
	<meta property="og:site_name" content="Pontia" />
	<meta property="og:title" content={title} />
	<meta property="og:description" content={description} />
	<meta property="og:type" content="website" />
	<meta property="og:url" content={url} />
	<meta property="og:image" content={image} />
	<meta property="og:image:width" content="1200" />
	<meta property="og:image:height" content="630" />
	<meta property="og:image:alt" content={title} />
	<meta name="twitter:card" content="summary_large_image" />
	<meta name="twitter:creator" content="@anthod0" />
	<meta name="twitter:title" content={title} />
	<meta name="twitter:description" content={description} />
	<meta name="twitter:image" content={image} />
	{@html jsonLd}
</svelte:head>

{#snippet github()}
	<svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">
		<path d="M12 .297c-6.63 0-12 5.373-12 12 0 5.303 3.438 9.8 8.205 11.385.6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.04-3.338.724-4.042-1.61-4.042-1.61C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729 1.205.084 1.838 1.236 1.838 1.236 1.07 1.835 2.809 1.305 3.495.998.108-.776.417-1.305.76-1.605-2.665-.3-5.466-1.332-5.466-5.93 0-1.31.465-2.38 1.235-3.22-.135-.303-.54-1.523.105-3.176 0 0 1.005-.322 3.3 1.23.96-.267 1.98-.399 3-.405 1.02.006 2.04.138 3 .405 2.28-1.552 3.285-1.23 3.285-1.23.645 1.653.24 2.873.12 3.176.765.84 1.23 1.91 1.23 3.22 0 4.61-2.805 5.625-5.475 5.92.42.36.81 1.096.81 2.22 0 1.606-.015 2.896-.015 3.286 0 .315.21.69.825.57C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12"></path>
	</svg>
{/snippet}

{#snippet actions(placement: string)}
	<div class="actions">
		<a class="button" href={localizeHref('/docs/getting-started')} data-analytics-event="get_started_clicked" data-analytics-placement={placement}>{m.parallel_quickstart()}<ArrowRightIcon size={16} /></a>
		<a class="button button-secondary" href="https://app.pontia.dev" data-analytics-event="dashboard_link_clicked">{m.open_dashboard()}</a>
		<a class="github" href={repository} target="_blank" rel="noreferrer">{@render github()}{m.parallel_github()}<ArrowUpRightIcon size={12} /></a>
	</div>
{/snippet}

<LocaleLinks />

<div class="landing">
	<a class="skip-link" href="#main">{m.skip_to_content()}</a>

	<SiteHeader />

	<main id="main">
		<section class="hero" aria-labelledby="title">
			<div class="backdrop" aria-hidden="true"></div>
			<div class="page-width">
				<p class="kicker enter">{m.parallel_eyebrow()}</p>
				<h1 id="title">
					<span class="enter" style="--d: 1">{m.parallel_title_first()}</span>
					<span class="accent enter" style="--d: 2">{m.parallel_title_second()}</span>
				</h1>
				<div class="hero-foot enter" style="--d: 3">
					<p class="lede">{m.parallel_lede()}</p>
					{@render actions('hero')}
				</div>
				<div class="trace-wrap enter" style="--d: 5"><Trace /></div>
			</div>
		</section>

		<DayLog />

		<section class="agents page-width" aria-labelledby="agents-title" {@attach reveal()}>
			<div class="agents-copy reveal">
				<p class="kicker">{m.parallel_agents_kicker()}</p>
				<h2 id="agents-title" class="section-title">{m.parallel_agents_title()}</h2>
				<p class="lede">{m.parallel_agents_text()}</p>
			</div>
			<ul class="roster">
				{#each clients as client, index}
					<li class="reveal" style:--i={index + 1}>
						<a href={localizeHref(`/docs/agent-clients/${client.docs}`)}>
							<AgentLogo agent={client} size={44} />
							<span>{client.client}</span>
							<ArrowUpRightIcon size={14} />
						</a>
					</li>
				{/each}
			</ul>
		</section>

		<section class="page-width trust-wrap" aria-labelledby="trust-title" {@attach reveal()}>
			<div class="trust">
				<div class="trust-copy reveal">
					<h2 id="trust-title" class="section-title">{m.parallel_trust_title()}</h2>
					<p>{m.parallel_trust_text()}</p>
					<a class="trust-link" href={localizeHref('/docs/security')}>{m.parallel_security_link()}<ArrowRightIcon size={12} /></a>
				</div>
				<dl>
					{#each specs as [term, detail], index}
						<div class="reveal" style:--i={index + 1}>
							<dt><span>0{index + 1}</span>{term()}</dt>
							<dd>{detail()}</dd>
						</div>
					{/each}
				</dl>
			</div>
		</section>

		<section class="faq page-width" aria-labelledby="faq-title" {@attach reveal()}>
			<div class="faq-side reveal">
				<h2 id="faq-title" class="section-title">{m.parallel_faq()}</h2>
				<nav aria-label={m.nav_docs()}>
					{#each docs as [href, label]}<a href={localizeHref(href)}>{label}<ArrowRightIcon size={12} /></a>{/each}
				</nav>
			</div>
			<dl>
				{#each questions as [question, answer], index}
					<div class="reveal" style:--i={index + 1}>
						<dt>{question}</dt>
						<dd>{answer}</dd>
					</div>
				{/each}
			</dl>
		</section>

		<section class="closing page-width" aria-labelledby="closing-title" {@attach reveal()}>
			<div class="cast reveal" aria-hidden="true">
				{#each stories as story}
					<span class="mascot"><StoryTabAvatar shape={story.shape} color={story.color} working /></span>
				{/each}
			</div>
			<h2 id="closing-title" class="section-title reveal" style="--i: 1">{m.parallel_cta_title()}</h2>
			<p class="reveal" style="--i: 2">{m.parallel_cta_text()}</p>
			<div class="reveal" style="--i: 3">{@render actions('footer')}</div>
		</section>
	</main>
	<SiteFooter />
</div>

<style>
	.landing :global(:is(a.button, .skip-link)) { border-radius: var(--radius-action); }
	:global(:root:lang(zh-Hans)) .landing :is(h1, h2, .lede, dd, .closing p) { word-break: keep-all; }
	:global(:root:lang(ja)) .landing :is(h1, h2, .lede, dd, .closing p) { word-break: auto-phrase; }

	.kicker { font: 12px var(--font-mono); letter-spacing: 0.08em; text-transform: uppercase; color: var(--primary); }
	.lede { font-size: 16px; line-height: 1.7; color: var(--muted-foreground); text-wrap: pretty; }

	/* Hero: a left-aligned headline over the day's trace. */
	.hero { position: relative; padding-top: 64px; overflow: hidden; --accent-1: #2f6f72; --accent-2: #458588; --accent-3: #6aa19a; --grid-dot: #dedbd4; }
	:global(.dark) .hero { --accent-1: #90b1a7; --accent-2: #83a598; --accent-3: #779d96; --grid-dot: #3c3836; }
	.backdrop { position: absolute; z-index: -1; inset: 0 0 auto; height: 760px; pointer-events: none; background: radial-gradient(ellipse 40% 45% at 22% 18%, rgb(69 133 136 / 11%), transparent 70%), radial-gradient(circle at 1px 1px, var(--grid-dot) 1px, transparent 0) 0 0 / 22px 22px; mask-image: radial-gradient(ellipse 75% 70% at 30% 10%, #000 25%, transparent 72%); }
	h1 { display: flex; flex-direction: column; margin-top: 22px; font-size: clamp(42px, 6.6vw, 80px); font-weight: 500; line-height: 1.02; letter-spacing: -0.05em; text-wrap: balance; }
	.accent { padding-bottom: 0.08em; background: linear-gradient(100deg, var(--accent-1) 10%, var(--accent-2) 45%, var(--accent-3) 60%, var(--accent-2) 75%); background-size: 220% 100%; background-clip: text; -webkit-background-clip: text; color: transparent; }
	.hero-foot { display: grid; grid-template-columns: minmax(0, 560px) auto; align-items: end; justify-content: space-between; gap: 28px 48px; margin-top: 32px; }
	.hero-foot .lede { font-size: 17px; }
	.trace-wrap { margin-top: 64px; }

	.actions { display: flex; flex-wrap: wrap; align-items: center; gap: 10px 12px; }
	.actions .button { gap: 10px; }
	.actions .button-secondary { background: var(--background); }
	.actions .button :global(svg) { transition: transform 0.2s var(--ease-out); }
	.actions .button:not(.button-secondary):hover :global(svg) { transform: translateX(3px); }
	.github { display: inline-flex; align-items: center; gap: 7px; padding: 8px 6px; font-size: 14px; font-weight: 500; color: var(--foreground); }
	.github :global(svg:last-child) { color: var(--muted-foreground); transition: translate 0.15s; }
	.github:hover { color: var(--primary); }
	.github:hover :global(svg:last-child) { translate: 2px -2px; color: var(--primary); }

	.enter { animation: rise 0.9s var(--ease-out) backwards; animation-delay: calc(var(--d, 0) * 90ms); }
	.accent.enter { animation: rise 0.9s var(--ease-out) backwards, sheen 6s ease-in-out 1.2s infinite; animation-delay: 180ms, 1.2s; }
	@keyframes rise { from { opacity: 0; transform: translateY(18px); filter: blur(6px); } to { opacity: 1; transform: none; filter: none; } }
	@keyframes sheen { 0%, 100% { background-position: 100% 0; } 50% { background-position: 0 0; } }

	/* Agent Clients: a roster of the CLIs one Bot can mix. */
	.agents { display: grid; grid-template-columns: minmax(0, 0.9fr) minmax(0, 1.1fr); gap: 40px 72px; align-items: center; padding-block: 72px 120px; border-top: 1px solid var(--border); }
	.agents h2 { margin-top: 14px; }
	.agents .lede { margin-top: 14px; }
	.roster { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); margin: 0; padding: 0; border-top: 1px solid var(--border); list-style: none; }
	.roster li { border-bottom: 1px solid var(--border); }
	.roster li:nth-child(odd) { border-right: 1px solid var(--border); }
	.roster li:last-child { grid-column: 1 / -1; border-right: 0; }
	.roster a { display: flex; align-items: center; gap: 14px; padding: 16px 18px; font-size: 19px; font-weight: 500; letter-spacing: -0.02em; color: var(--heading); transition: background 0.15s, color 0.15s; }
	.roster a > :global(svg) { margin-left: auto; color: var(--muted-foreground); opacity: 0; transition: opacity 0.15s, translate 0.15s; translate: -4px 4px; }
	.roster a:hover { background: var(--surface); color: var(--primary); }
	.roster a:hover > :global(svg) { opacity: 1; translate: 0 0; color: var(--primary); }

	/* Trust: a dark spec sheet, matching the homepage's open-source panel. */
	.trust { display: grid; grid-template-columns: minmax(0, 0.9fr) minmax(0, 1.1fr); gap: 40px 72px; padding: 64px 56px; overflow: hidden; border: 1px solid #45433e; border-radius: var(--radius-panel); background: radial-gradient(ellipse 60% 80% at 0% 0%, rgb(142 192 124 / 12%), transparent 60%), #282828; color: #d5c4a1; }
	:global(.dark) .trust { background: radial-gradient(ellipse 60% 80% at 0% 0%, rgb(142 192 124 / 10%), transparent 60%), #1d2021; }
	.trust h2 { color: #fbf1c7; }
	.trust-copy p { margin-top: 16px; max-width: 400px; font-size: 15px; line-height: 1.75; color: #bdae93; text-wrap: pretty; }
	.trust-link { display: inline-flex; align-items: center; gap: 5px; margin-top: 28px; font-size: 13px; font-weight: 500; color: #ebdbb2; }
	.trust-link:hover { text-decoration: underline; text-underline-offset: 3px; }
	.trust-link:focus-visible { outline-color: #8ec07c; }
	.trust dl { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 0 32px; margin: 0; }
	.trust dl div { padding-block: 20px 24px; border-top: 1px solid #45433e; }
	.trust dt { display: flex; align-items: baseline; gap: 10px; font-size: 16px; font-weight: 500; color: #fbf1c7; }
	.trust dt span { font: 11px var(--font-mono); color: #8ec07c; }
	.trust dd { margin: 8px 0 0; font-size: 14px; line-height: 1.7; color: #a89984; text-wrap: pretty; }

	.faq { display: grid; grid-template-columns: minmax(0, 0.9fr) minmax(0, 1.1fr); gap: 32px 72px; padding-block: 120px 96px; }
	.faq nav { display: grid; justify-items: start; gap: 10px; margin-top: 28px; font-size: 14px; }
	.faq nav a { display: inline-flex; align-items: center; gap: 6px; color: var(--link); }
	.faq nav a :global(svg) { transition: translate 0.15s; }
	.faq nav a:hover { color: var(--primary); }
	.faq nav a:hover :global(svg) { translate: 3px 0; }
	.faq dl { margin: 0; }
	.faq dl div { padding-block: 22px; border-top: 1px solid var(--border); }
	.faq dl div:last-child { border-bottom: 1px solid var(--border); }
	.faq dt { font-size: 16px; font-weight: 500; color: var(--heading); }
	.faq dd { margin: 8px 0 0; font-size: 15px; line-height: 1.7; color: var(--muted-foreground); }

	.closing { display: flex; flex-direction: column; align-items: center; padding-block: 72px 120px; text-align: center; }
	.cast { display: flex; gap: 10px; margin-bottom: 28px; }
	.mascot { width: 40px; height: 40px; }
	.closing h2 { font-size: 44px; }
	.closing p { max-width: 520px; margin: 14px 0 32px; font-size: 16px; line-height: 1.7; color: var(--muted-foreground); text-wrap: balance; }
	.closing .actions { justify-content: center; }

	@media (prefers-reduced-motion: reduce) {
		.enter, .accent.enter { animation: none; }
	}
	@media (max-width: 1000px) {
		.hero-foot { grid-template-columns: minmax(0, 1fr); }
		.agents, .trust, .faq { grid-template-columns: minmax(0, 1fr); }
		.trust { padding: 48px 40px; }
	}
	@media (max-width: 760px) {
		.hero { padding-top: 40px; }
		.hero-foot .lede { font-size: 16px; }
		.trace-wrap { margin-top: 44px; }
		.agents { padding-block: 64px 88px; }
		.faq { padding-block: 88px 64px; }
		.closing h2 { font-size: 32px; }
	}
	@media (max-width: 600px) {
		h1 { font-size: clamp(38px, 11vw, 52px); }
		.actions .button { min-height: 43px; padding-inline: 16px; font-size: 13px; }
		.roster { grid-template-columns: minmax(0, 1fr); }
		.roster li:nth-child(odd) { border-right: 0; }
		.roster a { padding: 12px 6px; font-size: 17px; }
		.roster a > :global(svg) { opacity: 1; translate: none; }
		.trust { padding: 36px 22px; }
		.trust dl { grid-template-columns: minmax(0, 1fr); }
		.cast { gap: 6px; }
		.mascot { width: 34px; height: 34px; }
		.closing { padding-block: 56px 88px; }
	}
</style>
