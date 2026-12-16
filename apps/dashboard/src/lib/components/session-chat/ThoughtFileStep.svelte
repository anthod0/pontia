<script lang="ts">
  import { t } from '$lib/i18n';
  import type { SessionChatThoughtStep } from '$lib/session-chat/sessionChat'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import FileTextIcon from 'phosphor-svelte/lib/FileTextIcon'
  import FilePlusIcon from 'phosphor-svelte/lib/FilePlusIcon'
  import FileMagnifyingGlassIcon from 'phosphor-svelte/lib/FileMagnifyingGlassIcon'
  import * as Collapsible from '$lib/components/ui/collapsible/index.js'
  import { cn } from '$lib/utils.js'

  import ThoughtToolDetail from './ThoughtToolDetail.svelte'

  interface Props {
    operation: 'read' | 'write' | 'edit' | 'change'
    files: string[]
    steps: SessionChatThoughtStep[]
    workspace?: string | null
    connected?: boolean
  }

  let { operation, files, steps, workspace, connected = false }: Props = $props()
  let open = $state(false)

  const Icon = $derived(operation === 'read' ? FileMagnifyingGlassIcon : operation === 'write' ? FilePlusIcon : FileTextIcon)
  const label = $derived($t('chat.fileCount', { operation: operation === 'read' ? $t('files.read') : operation === 'write' ? $t('files.write') : operation === 'change' ? $t('files.change') : $t('common.edit'), count: files.length }))
</script>

<Collapsible.Root bind:open class="relative min-w-0">
  <Collapsible.Trigger
    class="group/file-step flex w-full min-w-0 gap-3 py-1.5 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
    aria-label={open ? $t('chat.hideDetails', { title: label }) : $t('chat.showDetails', { title: label })}
  >
    <span class="flex size-6 shrink-0 items-center justify-center text-muted-foreground">
      <Icon class="size-4 group-hover/file-step:hidden" aria-hidden="true" />
      <CaretRightIcon class={cn('hidden size-4 transition-transform group-hover/file-step:block', open && 'rotate-90')} aria-hidden="true" />
    </span>
    <span class="min-w-0 flex-1 pt-0.5 text-sm font-medium leading-5 text-foreground/75">{label}</span>
  </Collapsible.Trigger>

  {#if connected}
    <span class="absolute -bottom-2.5 left-[0.71875rem] top-7.5 w-px bg-border" aria-hidden="true"></span>
  {/if}

  <Collapsible.Content>
    {#if open}
      <div class="mb-3 ml-9 max-w-[calc(100%_-_2.25rem)] space-y-3">
        {#each steps as step (step.id)}
          <ThoughtToolDetail {step} {open} {workspace}/>
        {/each}
      </div>
    {/if}
  </Collapsible.Content>
</Collapsible.Root>
