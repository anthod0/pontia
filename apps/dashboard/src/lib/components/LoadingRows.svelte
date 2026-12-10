<script lang="ts">
  import { Skeleton } from '$lib/components/ui/skeleton'
  import { useTranslator } from '$lib/i18n/context'

  let { compact = false, avatar = false, trailing = false }: { compact?: boolean; avatar?: boolean; trailing?: boolean } = $props()
  const t = useTranslator()
</script>

<div role="status" aria-label={$t('common.loading')} class="w-full px-2">
  {#each ['w-2/5', 'w-1/3', 'w-1/2'] as width (width)}
    <div class={['flex items-center gap-3', compact ? 'h-8' : 'min-h-16 border-b']}>
      {#if avatar}<Skeleton class="size-10 shrink-0 rounded-full" />{/if}
      <div class="grid flex-1 gap-2">
        <Skeleton class={['h-3', width]} />
        {#if !compact}<Skeleton class="h-3 w-3/5" />{/if}
      </div>
      {#if trailing}<Skeleton class="h-5 w-9 rounded-full" />{/if}
    </div>
  {/each}
</div>
