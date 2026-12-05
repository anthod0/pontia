<script lang="ts">
  import { t } from '$lib/i18n';
  import type { SessionChatThoughtStep } from '$lib/session-chat/sessionChat'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import TerminalWindowIcon from 'phosphor-svelte/lib/TerminalWindowIcon'
  import ThoughtCommandDetail from './ThoughtCommandDetail.svelte'
  import * as Collapsible from '$lib/components/ui/collapsible/index.js'
  import { cn } from '$lib/utils.js'

  interface Props {
    title: string
    step: SessionChatThoughtStep
    connected?: boolean
  }

  let { title, step, connected = false }: Props = $props()
  let open = $state(false)
</script>

<Collapsible.Root bind:open class="relative min-w-0">
  <Collapsible.Trigger
    class="group/command flex w-full min-w-0 gap-3 py-1.5 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
    aria-label={open ? $t('chat.hideDetails', { title: title }) : $t('chat.showDetails', { title: title })}
  >
    <span class="relative z-10 flex size-6 shrink-0 items-center justify-center bg-background text-muted-foreground">
      <TerminalWindowIcon class="size-4 group-hover/command:hidden" aria-hidden="true" />
      <CaretRightIcon class={cn('hidden size-4 transition-transform group-hover/command:block', open && 'rotate-90')} aria-hidden="true" />
    </span>
    <span class="min-w-0 flex-1 pt-0.5 text-sm font-medium leading-5 text-foreground/75">{title}</span>
  </Collapsible.Trigger>

  {#if connected}
    <span class="absolute bottom-[-0.625rem] left-[0.71875rem] top-6 w-px bg-border" aria-hidden="true"></span>
  {/if}

  <Collapsible.Content>
    <div class="mb-3 ml-9 max-w-[calc(100%_-_2.25rem)]">
      <ThoughtCommandDetail {step} {open} />
    </div>
  </Collapsible.Content>
</Collapsible.Root>
