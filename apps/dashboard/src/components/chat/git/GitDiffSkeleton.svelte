<script lang="ts">
  import { t } from '$lib/i18n'
  import { Skeleton } from '$lib/components/ui/skeleton'
  const skeletonLines = [42, 68, 55, 0, 74, 61, 83, 36, 0, 58, 70, 47]
</script>

    <div role="status" aria-label={$t('git.loadingDiff')} class="space-y-2.5 p-4">
      {#each skeletonLines as width, index (index)}
        <Skeleton class="h-3 rounded-tooltip" style="width: {width}%; {width ? '' : 'visibility: hidden'}" />
      {/each}
    </div>
