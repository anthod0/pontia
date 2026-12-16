<script lang="ts">
  import { t } from '$lib/i18n';
  import type { SessionChatThoughtStep } from '$lib/session-chat/sessionChat'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import MagnifyingGlassIcon from 'phosphor-svelte/lib/MagnifyingGlassIcon'
  import * as Collapsible from '$lib/components/ui/collapsible/index.js'
  import { cn } from '$lib/utils.js'

  import ThoughtToolDetail from './ThoughtToolDetail.svelte'

  interface Props {
    query: string
    step: SessionChatThoughtStep
    connected?: boolean
  }

  let { query, step, connected = false }: Props = $props()
  let open = $state(false)
</script>

<Collapsible.Root bind:open class="relative min-w-0">
  <Collapsible.Trigger
    class="group/search flex w-full min-w-0 gap-3 py-1.5 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
    aria-label={open ? $t('chat.hideDetails', { title: query }) : $t('chat.showDetails', { title: query })}
  >
    <span class="flex size-6 shrink-0 items-center justify-center text-muted-foreground">
      <MagnifyingGlassIcon class="size-4 group-hover/search:hidden" aria-hidden="true" />
      <CaretRightIcon class={cn('hidden size-4 transition-transform group-hover/search:block', open && 'rotate-90')} aria-hidden="true" />
    </span>
    <span class="min-w-0 flex-1 whitespace-pre-wrap [overflow-wrap:anywhere] pt-0.5 text-sm font-medium leading-5 text-foreground/75">{query}</span>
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
