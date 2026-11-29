<script lang="ts">
  import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon'
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import SpinnerGapIcon from 'phosphor-svelte/lib/SpinnerGapIcon'
  import WarningCircleIcon from 'phosphor-svelte/lib/WarningCircleIcon'
  import MessageTime from '$lib/components/MessageTime.svelte'
  import { Button, buttonVariants } from '$lib/components/ui/button/index.js'
  import * as Tooltip from '$lib/components/ui/tooltip/index.js'
  import { t } from '$lib/i18n'

  let { createdAt, active, historical, idle, retrying, retried, retryable, mobile, retry }: {
    createdAt: string; active: boolean; historical: boolean; idle: boolean; retrying: boolean; retried: boolean;
    retryable: boolean; mobile: boolean; retry: () => Promise<void>
  } = $props()
</script>

{#snippet label()}
  {#if retrying}<SpinnerGapIcon class={mobile ? 'size-3.5 animate-spin' : 'size-3 animate-spin'} />
  {:else}<ArrowClockwiseIcon class={mobile ? 'size-3.5' : 'size-3'} />{/if}
  {$t('bots.noReplyRetry')}
{/snippet}

<div class="flex flex-wrap items-center justify-center gap-x-2 text-center text-xs text-muted-foreground">
  <WarningCircleIcon weight={historical ? 'regular' : 'fill'} class={['size-4 shrink-0', !historical && 'text-warning']} />
  {$t('bots.noReply')}
  <MessageTime value={createdAt} class="px-0" />
  {#if active && retried}
    <span class="inline-flex items-center gap-1"><CheckIcon class="size-3 text-success" />{$t('bots.noReplyRetried')}</span>
  {:else if active && idle && retryable}
    {#if mobile}
      <Button size="xs" variant="ghost" class="-my-2.5 min-h-11 min-w-11 text-13 text-primary hover:text-primary"
        disabled={retrying} onclick={retry}>{@render label()}</Button>
    {:else}
      <Tooltip.Provider>
        <Tooltip.Root>
          <Tooltip.Trigger class={buttonVariants({ size: 'xs', variant: 'ghost', class: 'text-primary hover:text-primary focus-visible:bg-muted' })}
            disabled={retrying} onclick={retry}>{@render label()}</Tooltip.Trigger>
          <Tooltip.Content role="tooltip">{$t('bots.noReplyRetryHint')}</Tooltip.Content>
        </Tooltip.Root>
      </Tooltip.Provider>
    {/if}
  {/if}
</div>
