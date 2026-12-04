<script lang="ts">
  import type { Snippet } from 'svelte'
  let { children }: { children: Snippet } = $props()
</script>

<ul class="flex gap-3 px-3 pb-1 pt-3 max-sm:overflow-x-auto max-sm:[scrollbar-width:none] sm:flex-wrap">
  {@render children()}
</ul>
