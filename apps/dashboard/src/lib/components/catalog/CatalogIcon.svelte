<script lang="ts">
  import { base } from '$app/paths'
  import PresetMonogram from './PresetMonogram.svelte'
  let {
    name,
    icon,
  }: { name: string; icon: 'mono' | 'color' | 'badge' | { letter: string; colors: string } } = $props()
  const url = $derived(`${base}/mcp-icons/${name}.svg`)
</script>

{#if typeof icon !== 'string'}
  <PresetMonogram {icon} />
{:else if icon === 'mono'}
  <span
    aria-hidden="true"
    class="size-8 bg-current mask-contain mask-center mask-no-repeat"
    style:mask-image={`url("${url}")`}
  ></span>
{:else}
  <img
    src={url}
    alt=""
    loading="lazy"
    class={['size-8 object-contain', icon === 'badge' && 'rounded-action dark:bg-white dark:p-0.5']}
  />
{/if}
