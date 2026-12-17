<script lang="ts">
  import { onMount } from 'svelte'
  import Plus from 'phosphor-svelte/lib/PlusIcon'
  import More from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import { useMobileHeader } from '../../shell/mobile/header'
  import { t } from '$lib/i18n'
  let { onclick, detail = false, label }: { label?: string; onclick: () => void; detail?: boolean } = $props()
  const header = useMobileHeader()
  onMount(() => {
    header.action.set(action)
    return () => header.action.set(null)
  })
</script>

{#snippet action()}
  <button class="mobile-icon mobile-glass" aria-label={label ?? $t(detail ? 'bots.moreActions' : 'trigger.new')} {onclick}>
    {#if detail}<More />{:else}<Plus />{/if}
  </button>
{/snippet}
