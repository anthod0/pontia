<script lang="ts">
	import ArrowRightIcon from 'phosphor-svelte/lib/ArrowRightIcon';
	import ChatsIcon from 'phosphor-svelte/lib/ChatsIcon';
	import DevicesIcon from 'phosphor-svelte/lib/DevicesIcon';
	import { Button } from '$lib/components/ui/button';
	import { m } from '$lib/paraglide/messages';
	import { localizeHref } from '$lib/paraglide/runtime';

	let { dashboard }: { dashboard: string } = $props();
</script>

<div class="approval">
	<section class="card">
		<div class="hero">
			<div class="mark" aria-hidden="true">
				<span class="mark-ring"></span>
				<span class="mark-halo"></span>
				<span class="mark-core">
					<svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round">
						<path d="M5 12.5l4.5 4.5L19 7.5" />
					</svg>
				</span>
			</div>
			<h1>{m.device_authorized_heading()}</h1>
			<p class="lead" role="status"><span>{m.device_linked()}</span> <span>{m.device_approved()}</span></p>
			<Button href={dashboard} size="lg" class="mt-7 h-11 w-full gap-2 motion-reduce:transition-none">
				{m.device_open_dashboard()} <ArrowRightIcon aria-hidden="true" />
			</Button>
		</div>
		<div class="next">
			<h2>{m.device_next_steps()}</h2>
			<ul>
				<li>
					<span class="tile" aria-hidden="true"><DevicesIcon size={18} /></span>
					<div>
						<h3>{m.device_view_devices()}</h3>
						<p>{m.device_view_devices_description()}</p>
					</div>
				</li>
				<li>
					<span class="tile" aria-hidden="true"><ChatsIcon size={18} /></span>
					<div>
						<h3>{m.device_follow_sessions()}</h3>
						<p>{m.device_follow_sessions_description()}</p>
					</div>
				</li>
			</ul>
		</div>
	</section>
	<p class="help">{m.device_help()} <a href={localizeHref('/docs/device-management')}>{m.device_management_guide()}</a></p>
</div>

<style>
	.approval {
		width: 100%;
		display: grid;
		justify-items: center;
		gap: 22px;
		padding: 48px 24px 72px;
	}
	.approval::before,
	.approval::after {
		content: "";
		position: fixed;
		inset: 0;
		z-index: -1;
		pointer-events: none;
	}
	.approval::before {
		background: radial-gradient(
			ellipse 46% 42% at 50% 46%,
			color-mix(in srgb, var(--primary-solid) 8%, transparent),
			transparent 72%
		);
	}
	.approval::after {
		background: radial-gradient(
				circle at 1px 1px,
				color-mix(in srgb, var(--heading) 9%, transparent) 1px,
				transparent 0
			)
			0 0 / 22px 22px;
		mask-image: radial-gradient(ellipse 52% 48% at 50% 46%, #000 20%, transparent 78%);
	}
	.card {
		width: min(480px, 100%);
		border: 1px solid var(--border);
		border-radius: var(--radius-panel);
		background: var(--card);
		box-shadow:
			0 1px 2px rgb(0 0 0 / 4%),
			0 24px 48px -28px rgb(0 0 0 / 18%);
		overflow: hidden;
	}
	.hero {
		padding: 44px 40px 32px;
		text-align: center;
	}

	:global(.dark) .card {
		box-shadow:
			0 1px 2px rgb(0 0 0 / 20%),
			0 24px 48px -28px rgb(0 0 0 / 60%);
	}
	.mark {
		position: relative;
		width: 76px;
		height: 76px;
		margin: 0 auto;
		display: grid;
		place-items: center;
	}
	.mark-halo {
		position: absolute;
		inset: 0;
		border-radius: 50%;
		background: color-mix(in srgb, var(--primary-solid) 10%, transparent);
		box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--primary-solid) 18%, transparent);
	}
	.mark-ring {
		position: absolute;
		inset: -10px;
		border-radius: 50%;
		border: 1px dashed color-mix(in srgb, var(--primary-solid) 24%, transparent);
	}
	.mark-core {
		position: relative;
		width: 48px;
		height: 48px;
		border-radius: 50%;
		display: grid;
		place-items: center;
		background: var(--primary-solid);
		color: var(--primary-foreground);
		box-shadow: 0 6px 16px -6px color-mix(in srgb, var(--primary-solid) 70%, transparent);
	}
	.mark-core svg path {
		stroke-dasharray: 30;
		stroke-dashoffset: 0;
	}

	.lead span {
		display: inline-block;
	}
	h1 {
		margin-top: 26px;
		font-size: 28px;
		font-weight: 600;
		letter-spacing: -0.025em;
		line-height: 1.2;
		color: var(--heading);
	}
	.lead {
		margin: 12px auto 0;
		max-width: 400px;
		font-size: 14px;
		line-height: 1.65;
		color: var(--muted-foreground);
		text-wrap: pretty;
	}

	.next {
		padding: 22px 40px 28px;
		border-top: 1px solid var(--border);
		background: var(--surface);
	}
	h2 {
		font-size: 12px;
		font-weight: 500;
		letter-spacing: 0.02em;
		color: var(--muted-foreground);
	}
	.next ul {
		list-style: none;
		margin: 14px 0 0;
		padding: 0;
		display: grid;
		gap: 16px;
	}
	.next li {
		display: grid;
		grid-template-columns: 34px minmax(0, 1fr);
		gap: 14px;
		align-items: start;
	}
	.tile {
		width: 34px;
		height: 34px;
		border-radius: 10px;
		display: grid;
		place-items: center;
		border: 1px solid var(--border);
		background: var(--card);
		color: var(--primary);
	}

	h3 {
		font-size: 14px;
		font-weight: 500;
		line-height: 1.4;
		color: var(--heading);
	}
	.next p {
		margin-top: 2px;
		font-size: 13px;
		line-height: 1.55;
		color: var(--muted-foreground);
	}

	.help {
		font-size: 13px;
		color: var(--muted-foreground);
		text-align: center;
	}
	.help a {
		color: var(--link);
		text-decoration: underline;
		text-decoration-color: var(--link-decoration);
		text-underline-offset: 3px;
	}
	.help a:hover {
		color: var(--primary);
		text-decoration-color: currentColor;
	}

	@media (prefers-reduced-motion: no-preference) {
		.mark-halo {
			animation: halo 0.6s var(--ease-out) both;
		}
		.mark-ring {
			animation: ring 0.9s var(--ease-out) 0.1s both;
		}
		.mark-core {
			animation: pop 0.45s var(--ease-out) both;
		}
		.mark-core svg path {
			stroke-dashoffset: 30;
			animation: draw 0.4s var(--ease-out) 0.25s forwards;
		}
		h1,
		.lead,
		.next,
		.help {
			animation: rise 0.6s var(--ease-out) 120ms both;
		}
	}
	@keyframes pop {
		from {
			transform: scale(0.6);
			opacity: 0;
		}
	}
	@keyframes halo {
		from {
			transform: scale(0.7);
			opacity: 0;
		}
	}
	@keyframes ring {
		from {
			transform: scale(0.85) rotate(-40deg);
			opacity: 0;
		}
	}
	@keyframes draw {
		to {
			stroke-dashoffset: 0;
		}
	}
	@keyframes rise {
		from {
			transform: translateY(10px);
			opacity: 0;
		}
	}

	@media (max-width: 600px) {
		.approval {
			align-self: start;
			padding: 28px 0 40px;
			gap: 20px;
		}
		.approval::before,
		.approval::after {
			content: none;
		}
		.card,
		:global(.dark) .card {
			width: 100%;
			border: none;
			border-radius: 0;
			background: transparent;
			box-shadow: none;
		}
		.hero {
			padding: 36px 24px 26px;
		}
		.mark {
			width: 68px;
			height: 68px;
		}
		.mark-core {
			width: 44px;
			height: 44px;
		}
		h1 {
			margin-top: 24px;
			font-size: 26px;
		}
		.next {
			padding: 24px;
			background: transparent;
		}
		.help {
			padding-inline: 24px;
		}
	}
</style>
