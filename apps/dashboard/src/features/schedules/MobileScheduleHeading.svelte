<script lang="ts">
  import { onMount } from 'svelte'
  import { useMobileHeader } from '../../shell/mobile/header'
  let { title }: { title: string } = $props()
  const header = useMobileHeader()
  onMount(() => {
    header.title.set(heading)
    return () => {
      header.title.set(null)
    }
  })
</script>

{#snippet heading()}<strong class="mobile-glass truncate rounded-chip px-4 py-2">{title}</strong>{/snippet}
