<script lang="ts">
  import * as Sidebar from '$lib/components/ui/sidebar'
  import { t } from '$lib/i18n'

  let { showIcon = false }: { showIcon?: boolean } = $props()
</script>

<div role="status" aria-label={$t('botTopics.loadingTopics')} class="grid gap-1">
  {#each Array(3) as _}
    <Sidebar.MenuSkeleton {showIcon} class="h-[30px] touch-target:min-h-11"/>
  {/each}
</div>
