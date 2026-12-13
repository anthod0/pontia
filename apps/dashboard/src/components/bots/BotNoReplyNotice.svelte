<script lang="ts">
  import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon'
  import SpinnerGapIcon from 'phosphor-svelte/lib/SpinnerGapIcon'
  import { recoveryClass } from '$lib/components/failureActions'
  import { Button, buttonVariants } from '$lib/components/ui/button/index.js'
  import * as Tooltip from '$lib/components/ui/tooltip/index.js'
  import { t } from '$lib/i18n'

  let { retrying, mobile, retry }: {
    retrying: boolean; mobile: boolean; retry: () => Promise<void>
  } = $props()
</script>

{#snippet label()}
  {#if retrying}<SpinnerGapIcon class={mobile ? 'size-3.5 animate-spin' : 'size-3 animate-spin'} />
  {:else}<ArrowClockwiseIcon class={mobile ? 'size-3.5' : 'size-3'} />{/if}
  {$t('bots.noReplyRetry')}
{/snippet}

<div class="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
  <span class="size-1.5 shrink-0 rounded-full border border-current"></span>
  {$t('bots.noReply')}
  {#if mobile}
    <Button size="sm" variant="outline" class={recoveryClass}
      disabled={retrying} onclick={retry}>{@render label()}</Button>
  {:else}
    <Tooltip.Provider>
      <Tooltip.Root>
        <Tooltip.Trigger class={buttonVariants({ size: 'xs', variant: 'outline', class: recoveryClass })}
          disabled={retrying} onclick={retry}>{@render label()}</Tooltip.Trigger>
        <Tooltip.Content role="tooltip">{$t('bots.noReplyRetryHint')}</Tooltip.Content>
      </Tooltip.Root>
    </Tooltip.Provider>
  {/if}
</div>
