<script lang="ts">
	import type { Agent } from '$lib/bot-stories';
	let { agent, size = 26 }: { agent: Agent; size?: number } = $props();
</script>

<!-- A client mark in a round chip; Codex and OpenCode swap to their dark-theme marks. -->
<span class="logo" style:--size="{size}px" title={agent.client}>
	<img class:light-logo={agent.darkLogo} src={agent.logo} alt="" loading="lazy" />
	{#if agent.darkLogo}<img class="dark-logo" src={agent.darkLogo} alt="" loading="lazy" />{/if}
</span>

<style>
	.logo { display: grid; flex: none; place-items: center; width: var(--size); height: var(--size); border: 1px solid var(--border); border-radius: 50%; background: var(--surface); }
	img { width: 52%; height: 52%; object-fit: contain; }
	.dark-logo { display: none; }
	:global(.dark) .light-logo { display: none; }
	:global(.dark) .dark-logo { display: block; }
</style>
