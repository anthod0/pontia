<script lang="ts">
  import English from '$lib/i18n/English.svelte'
  import { onMount, type Snippet } from 'svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'

  let { title, children, dismiss }: { title: string; children: Snippet; dismiss: () => void } = $props()
  const stack = useMobileStack()!
  onMount(() => {
    stack.open({ backLabel: 'Back', singleLineTitle: () => title, content, dismiss })
  })
</script>

{#snippet content()}<English>{@render children()}</English>{/snippet}
