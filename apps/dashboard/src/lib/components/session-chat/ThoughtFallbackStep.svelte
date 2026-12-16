<script lang="ts">
  import { t } from '$lib/i18n';
  import type { SessionChatThoughtStep } from '$lib/session-chat/sessionChat'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import WrenchIcon from 'phosphor-svelte/lib/WrenchIcon'
  import * as Collapsible from '$lib/components/ui/collapsible/index.js'
  import { cn } from '$lib/utils.js'

  import ThoughtToolDetail from './ThoughtToolDetail.svelte'

  interface Props {
    title: string
    step: SessionChatThoughtStep
    detailsLabel?: 'parameters' | 'result'
    error?: boolean
    connected?: boolean
  }

  let { title, step, detailsLabel = 'parameters', error = false, connected = false }: Props = $props()
  let open = $state(false)
</script>

<Collapsible.Root bind:open class="relative min-w-0">
  <Collapsible.Trigger
    class="group/fallback-step flex w-full min-w-0 gap-3 py-1.5 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
    aria-label={open ? $t('chat.hideToolDetails', { title, details: detailsLabel }) : $t('chat.showToolDetails', { title, details: detailsLabel })}
  >
    <span class="flex size-6 shrink-0 items-center justify-center text-muted-foreground">
      <WrenchIcon class="size-4 group-hover/fallback-step:hidden" aria-hidden="true" />
      <CaretRightIcon class={cn('hidden size-4 transition-transform group-hover/fallback-step:block', open && 'rotate-90')} aria-hidden="true" />
    </span>
    <span class={cn("min-w-0 flex-1 break-words pt-0.5 text-sm font-medium leading-5", error ? "text-destructive" : "text-foreground/75")}>{title}{detailsLabel === 'result' ? $t('chat.resultSuffix') : ''}</span>
  </Collapsible.Trigger>

  {#if connected}
    <span class="absolute -bottom-2.5 left-[0.71875rem] top-7.5 w-px bg-border" aria-hidden="true"></span>
  {/if}

  <Collapsible.Content>
    {#if open}
      <div class="mb-3 ml-9 max-w-[calc(100%_-_2.25rem)] space-y-3">
        <ThoughtToolDetail {step} {open}/>
      </div>
    {/if}
  </Collapsible.Content>
</Collapsible.Root>
