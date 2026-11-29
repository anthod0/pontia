<script lang="ts">
	import { afterNavigate } from '$app/navigation';
	import './layout.css';
	import { capturePageview, capturePublicLinkClick } from '$lib/analytics';
	import { applyTheme, resolvedTheme } from '$lib/theme';
	import { onMount } from 'svelte';

	let { children } = $props();

	$effect(() => applyTheme($resolvedTheme));

	afterNavigate(({ to }) => {
		if (to) void capturePageview(to.url);
	});

	onMount(() => {
		document.addEventListener('click', capturePublicLinkClick);
		return () => document.removeEventListener('click', capturePublicLinkClick);
	});
</script>

<svelte:head>
	<link rel="icon" type="image/svg+xml" href="/logo.svg" />
</svelte:head>

{@render children()}
