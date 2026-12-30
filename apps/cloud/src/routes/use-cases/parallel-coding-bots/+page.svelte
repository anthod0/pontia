<script lang="ts">
	import DesktopIcon from 'phosphor-svelte/lib/DesktopIcon';
	import LockSimpleIcon from 'phosphor-svelte/lib/LockSimpleIcon';
	import TerminalIcon from 'phosphor-svelte/lib/TerminalIcon';
	import { serializeJsonLd, siteOrigin } from '$lib/site';
	import ArrowRightIcon from 'phosphor-svelte/lib/ArrowRightIcon';
	import RobotIcon from 'phosphor-svelte/lib/RobotIcon';
	import ListChecksIcon from 'phosphor-svelte/lib/ListChecksIcon';
	import InstallCommand from '$lib/components/InstallCommand.svelte';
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

	const steps = [
		[m.parallel_delegate(), m.parallel_context()],
		[m.parallel_split(), m.parallel_topics()],
		[m.parallel_review(), m.parallel_messages()]
	];
	const trust = [
		{ icon: DesktopIcon, title: m.parallel_local(), text: m.parallel_code() },
		{ icon: LockSimpleIcon, title: m.parallel_secure(), text: m.parallel_traffic() },
		{ icon: TerminalIcon, title: m.parallel_cli(), text: m.parallel_plans() }
	];
	const clients = new Intl.ListFormat(getLocale(), { type: 'disjunction' }).format([
		'Claude Code', 'Codex', 'OpenCode', 'Antigravity', 'Grok Build', 'Kiro', 'Pi'
	]);
	const questions = [
		[m.parallel_os(), m.parallel_clients({ clients })],
		[m.parallel_remote(), m.parallel_access()],
		[m.parallel_price(), m.parallel_license()]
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

<LocaleLinks />

<div class="landing">
	<a class="skip-link" href="#main">{m.skip_to_content()}</a>

	<SiteHeader />

	<main id="main">
		<section class="page-width intro" aria-labelledby="title">
			<div>
				<p class="eyebrow">{m.parallel_eyebrow()}</p>
				<h1 id="title">{m.parallel_title()}</h1>
				<p class="subtitle">{description}</p>
				<InstallCommand />
				<div class="actions">
					<a class="button" href={localizeHref('/docs/getting-started')} data-analytics-event="get_started_clicked" data-analytics-placement="hero">{m.parallel_quickstart()}<ArrowRightIcon size={18} /></a>
					<a class="button button-secondary" href="https://app.pontia.dev" data-analytics-event="dashboard_link_clicked">{m.open_dashboard()}</a>
				</div>
			</div>
			<figure class="diagram">
				<div class="bot"><RobotIcon size={22} />{m.parallel_bot()}</div>
				<div class="helpers">
					{#each ['Claude Code', 'Codex', 'OpenCode'] as client}
						<div class="helper"><strong>Helper</strong>{client}</div>
					{/each}
				</div>
				<div class="todo">
					<ListChecksIcon size={24} />
					<div><strong>{m.story_todo_badge()}</strong>{m.parallel_todo()}</div>
				</div>
			</figure>
		</section>

		<section class="page-width workflow" aria-labelledby="workflow">
			<h2 class="section-title" id="workflow">{m.parallel_workflow()}</h2>
			<ol class="cards">
				{#each steps as [heading, text], index}
					<li>
						<div class="scene">
							{#if index === 0}
								<p class="reply">{m.story_todo_ask()}</p>
								<div class="row">
									<span class="avatar"><StoryTabAvatar shape="cloud" color="var(--primary)" working={false} /></span>
									{m.story_todo_plan()}
								</div>
							{:else if index === 1}
								{#each [m.story_task_ui(), m.story_task_api(), m.story_task_tests()] as task}
									<div class="row"><i></i>{task}<small>{m.story_state_running()}</small></div>
								{/each}
							{:else}
								<div class="question"><strong>{m.story_todo_badge()}</strong> {m.story_todo_question()}</div>
								<p class="reply">{m.story_todo_answer()}</p>
							{/if}
						</div>
						<h3><span>0{index + 1}</span>{heading}</h3>
						<p>{text}</p>
					</li>
				{/each}
			</ol>
		</section>

		<section class="cards page-width section-block">
			{#each trust as item}
				<div class="trust">
					<item.icon size={24} />
					<h3>{item.title}</h3>
					<p>{item.text}</p>
				</div>
			{/each}
		</section>

		<section class="page-width section-block faq" aria-labelledby="faq">
			<h2 class="section-title" id="faq">{m.parallel_faq()}</h2>
			<dl>
				{#each questions as [question, answer]}
					<dt>{question}</dt>
					<dd>{answer}</dd>
				{/each}
			</dl>
			<nav aria-label={m.nav_docs()}>
				<a href={localizeHref('/docs/bots')}>{m.docs_bots()}</a>
				<a href={localizeHref('/docs/bots/helpers')}>{m.docs_bot_helpers()}</a>
				<a href={localizeHref('/docs/remote-access')}>{m.docs_remote_access()}</a>
			</nav>
		</section>
	</main>
	<SiteFooter />
</div>

<style>
	.landing :global(:is(button, [role="button"], a.button, .skip-link):not(.install-command button)) { border-radius: var(--radius-action); }
	.intro { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); align-items: center; gap: 5%; padding-block: 36px 48px; }
	.eyebrow { font: 13px var(--font-mono); letter-spacing: 0.08em; text-transform: uppercase; color: var(--primary); }
	h1 { margin-top: 12px; font-size: clamp(36px, 4.5vw, 54px); line-height: 1.08; letter-spacing: -0.045em; font-weight: 500; text-wrap: balance; }
	.subtitle { margin: 16px 0 20px; font-size: 17px; line-height: 1.55; color: var(--muted-foreground); }
	.actions { display: flex; flex-wrap: wrap; gap: 10px; margin-top: 16px; }

	.diagram { display: grid; justify-items: center; padding: 32px 5%; font-size: 14px; }
	.bot, .todo { display: flex; align-items: center; gap: 10px; padding: 12px 20px; }
	.bot { background: var(--primary-solid); color: var(--primary-foreground); border-radius: var(--radius-chip); font-weight: 500; }
	.helpers { position: relative; display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); width: 100%; padding-block: 40px; }
	.helpers::before, .helpers::after { content: ''; position: absolute; inset-inline: calc(100% / 6); height: 20px; border: 1px solid var(--primary); }
	.helpers::before { top: 20px; border-bottom: 0; border-radius: var(--radius-item) var(--radius-item) 0 0; }
	.helpers::after { bottom: 20px; border-top: 0; border-radius: 0 0 var(--radius-item) var(--radius-item); }
	.helper, .todo { background: var(--background); border: 1px solid var(--border-strong); border-radius: var(--radius-item); }
	.helper { position: relative; margin-inline: 4px; padding: 14px 2px; text-align: center; font-weight: 500; }
	.helper:nth-child(2)::before, .helper:nth-child(2)::after { content: ''; position: absolute; left: 50%; height: 40px; width: 1px; background: var(--primary); }
	.helper:nth-child(2)::before { bottom: calc(100% + 1px); }
	.helper:nth-child(2)::after { top: calc(100% + 1px); }
	.todo { border-color: var(--primary); }
	.todo :global(svg) { color: var(--primary); }
	h2 { text-align: center; }
	.cards { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 20px; }
	ol { margin-top: 32px; }
	li { display: grid; grid-template-rows: 1fr auto auto; }
	.scene { display: flex; flex-direction: column; justify-content: center; gap: 10px; min-height: 208px; padding: 20px; font-size: 13px; }
	.scene, .diagram { border: 1px solid var(--border); border-radius: var(--radius-panel); background: radial-gradient(circle at 1px 1px, var(--border) 1px, transparent 0) 0 0 / 22px 22px, var(--surface); }
	.reply, .row, .question { padding: 9px 12px; border-radius: 10px; background: var(--background); border: 1px solid var(--border); }
	.reply { align-self: flex-end; border-bottom-right-radius: 4px; background: var(--primary-solid); color: var(--primary-foreground); }
	.row { display: flex; gap: 8px; align-items: center; }
	.avatar { flex: none; width: 36px; }
	i { flex: none; width: 6px; height: 6px; border-radius: 50%; background: var(--color-busy); }
	small, h3 span, strong { font: 12px var(--font-mono); color: var(--primary); }
	small { margin-left: auto; }
	strong { display: block; margin-bottom: 4px; }
	h3 { display: flex; align-items: center; gap: 10px; margin: 20px 0 8px; font-size: 19px; font-weight: 500; letter-spacing: -0.02em; }
	h3 + p, dd { color: var(--muted-foreground); font-size: 15px; line-height: 1.65; }
	.trust { border-top: 1px solid var(--border); padding-top: 24px; }
	.trust :global(svg) { color: var(--primary); }
	.faq { display: flex; flex-direction: column; align-items: center; border-top: 1px solid var(--border); }
	dl { width: min(100%, 680px); margin: 24px auto 36px; }
	dt { font-weight: 500; margin: 24px 0 6px; }
	nav { display: flex; flex-wrap: wrap; justify-content: center; gap: 12px 24px; font-size: 14px; color: var(--primary); }
	nav a:hover { text-decoration: underline; }
	@media (max-width: 850px) {
		.intro { padding-top: 24px; }
		.intro, .cards { grid-template-columns: minmax(0, 1fr); gap: 32px; max-width: 520px; margin-inline: auto; }
		.scene { min-height: 0; }
	}
	@media (max-width: 600px) {
		.intro { padding-bottom: 44px; }
		.actions .button { padding-inline: 12px; gap: 6px; font-size: 13px; }
		.diagram { padding: 22px 6px; font-size: 12px; }
		.helper { margin-inline: 2px; }
	}
</style>
