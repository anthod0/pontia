<script lang="ts">
  import { onMount, type Snippet } from 'svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'

  let { title, children, dismiss }: { title: string; children: Snippet; dismiss: () => void } = $props()
  const stack = useMobileStack()!
  onMount(() => {
    stack.open({ backLabel: 'Back', singleLineTitle: () => title, content: children, dismiss })
  })
</script>
