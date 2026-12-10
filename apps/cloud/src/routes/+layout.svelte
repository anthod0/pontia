<script lang="ts">
	import { afterNavigate } from '$app/navigation';
	import { page } from '$app/state';
	import './layout.css';
	import { captureNavigation, capturePublicLinkClick } from '$lib/analytics';
	import { applyTheme, resolvedTheme } from '$lib/theme';
	import { onMount } from 'svelte';

	let { children } = $props();

	$effect(() => applyTheme($resolvedTheme));

	let previousStatus: number;
	let stopPageAnalytics: (() => void) | undefined;
	afterNavigate(({ to, from }) => {
		if (!to || (from?.url.pathname === to.url.pathname && previousStatus === page.status)) return;
		previousStatus = page.status;
		stopPageAnalytics?.();
		stopPageAnalytics = captureNavigation(to.url, page.status, from?.url ?? null);
	});

	onMount(() => {
		document.addEventListener('click', capturePublicLinkClick);
		return () => {
			stopPageAnalytics?.();
			document.removeEventListener('click', capturePublicLinkClick);
		};
	});
</script>

<svelte:head>
	<link rel="icon" type="image/svg+xml" href="/logo.svg" />
</svelte:head>

{@render children()}
