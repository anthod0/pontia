<script lang="ts">
  import type { Snippet } from 'svelte'
  import { provideEnglish } from './context'

  let { children }: { children: Snippet } = $props()
  provideEnglish()
</script>

{@render children()}
