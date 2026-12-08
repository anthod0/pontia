<script lang="ts">
	let { line }: { line: string } = $props();
</script>

{#if line.startsWith('#')}
	{@const space = line.indexOf(' ')}
	<span class={line.startsWith('# ') ? 'title' : 'heading'}><span class="marker">{line.slice(0, space)}</span>{line.slice(space)}</span>
{:else}
	{#each line.split(/(\||^[- >])/g) as part}{#if part === '|' || part === '-' || part === '>'}<span class="marker">{part}</span>{:else}{part}{/if}{/each}
{/if}

<style>
	.marker { color: #7c6f64; }
	.title { color: #9d0006; font-weight: bold; }
	.heading { color: #af3a03; font-weight: bold; }
	:global(.dark) .marker { color: #a89984; }
	:global(.dark) .title { color: #ff6b5b; }
	:global(.dark) .heading { color: #fe8019; }
</style>
