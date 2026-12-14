<script lang="ts">
  import ListBullets from 'phosphor-svelte/lib/ListBulletsIcon'
  import { t } from '$lib/i18n'
  import { keyboardOpen } from '$lib/visualViewport'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { Button } from '$lib/components/ui/button'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import type { Schedule } from '../../api/types'
  import type { WorkflowStage } from '../workflows/model'

  type Node = NonNullable<Schedule['workflow']>['nodes'][number]
  let { stages, numbers, active, unsaved, jump, select }: {
    stages: (WorkflowStage<Node> & { phases: string })[]
    numbers: Map<string, number>
    active: string
    unsaved: number | null
    jump: (id: string) => void
    select: (id: string) => void
  } = $props()
  const stack = useMobileStack()!
  const current = $derived(stages.find(stage => stage.nodes.some(node => active === 'prompt-' + numbers.get(node.id))) ?? stages[0])
  let open = $state(false)
  let strip = $state<HTMLDivElement>()
  $effect(() => {
    if (!strip || !current) return
    const tab = strip.children[current.number - 1] as HTMLElement
    strip.scrollLeft = tab.offsetLeft - 16
  })
</script>

{#if !$keyboardOpen}
  <!-- The mobile scroller already reserves the header height as top padding. -->
  <nav class="sticky top-0 z-1 -mx-4 mt-4 flex h-11 items-center border-b bg-surface before:absolute before:inset-x-0 before:bottom-full before:h-4 before:bg-surface" aria-label={$t('schedule.nodes')}>
    <div bind:this={strip} class="relative flex h-full min-w-0 flex-1 gap-5 overflow-x-auto px-4 text-13 [scrollbar-width:none] [mask-image:linear-gradient(to_right,black_90%,transparent)]">
      {#each stages as stage}
        <button class="flex shrink-0 items-center gap-1 border-b-2 border-transparent aria-[current=location]:border-primary aria-[current=location]:text-primary"
          aria-current={stage === current ? 'location' : undefined}
          onclick={() => jump('prompt-' + numbers.get(stage.nodes[0].id))}>
          <strong>{$t('workflows.stage', { number: stage.number })}</strong>
          <span class="max-w-28 truncate opacity-80">{stage.phases}</span>
          {#if stage.nodes.some(node => numbers.get(node.id) === unsaved)}<span class="size-1.5 rounded-full bg-warning"></span>{/if}
        </button>
      {/each}
    </div>
    <Button variant="ghost" class="h-11 rounded-none pl-0 pr-4 text-13" onclick={() => open = true}>
      <span class="flex items-center gap-1 border-l py-1 pl-3"><ListBullets />{$t('schedule.toc')}</span>
    </Button>
  </nav>
{/if}

<Sheet.Root bind:open>
  <BottomSheet dismiss={() => open = false} showCloseButton={false} aria-describedby={undefined} onOpenAutoFocus={event => event.preventDefault()}>
    <Sheet.Title class="mt-1">{$t('schedule.toc')} <small class="ml-1 text-xs font-normal text-muted-foreground">{$t('schedule.structure', { nodes: numbers.size, stages: stages.length })}</small></Sheet.Title>
    <div class="flex shrink-0 gap-6 border-b py-1">
      {#each (['summary', 'history'] as const) as id}
        <button class="h-11" onclick={() => stack.back(() => jump(id))}>{$t(`schedule.${id}`)}</button>
      {/each}
    </div>
    <div class="-mx-2.5 overflow-y-auto overscroll-contain">
      {#each stages as stage}
        <p class="mt-3 px-2.5 text-xs text-muted-foreground wrap-anywhere">
          <strong class="text-foreground">{$t('workflows.stage', { number: stage.number })}</strong>
          · {stage.phases}
          {#if stage.nodes.length > 1} · {$t('workflows.parallel', { count: stage.nodes.length })}{/if}
        </p>
        {#each stage.nodes as node}
          {@const number = numbers.get(node.id)}
          {@const id = 'prompt-' + number}
          {@const highlighted = active === id || number === unsaved}
          <button class={['flex h-11 w-full items-center gap-3 rounded-item px-2.5', highlighted && 'bg-selected text-primary']}
            aria-current={active === id ? 'location' : undefined} onclick={() => stack.back(() => select(id))}>
            <span class={['grid size-5.5 shrink-0 place-items-center rounded-full text-xs font-semibold', highlighted ? 'bg-primary-solid text-primary-foreground' : 'bg-muted']}>{number}</span>
            <span class="truncate">{node.title}</span>
            {#if number === unsaved}<span class="ml-auto shrink-0 text-xs"><span class="inline-block size-1.5 rounded-full bg-warning align-middle"></span> {$t('schedule.unsaved')}</span>{/if}
          </button>
        {/each}
      {/each}
    </div>
  </BottomSheet>
</Sheet.Root>
