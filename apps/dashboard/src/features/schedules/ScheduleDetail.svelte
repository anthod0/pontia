<script lang="ts">
  import { onMount, type Snippet } from 'svelte'
  import { beforeNavigate, goto } from '$app/navigation'
  import ArrowLeft from 'phosphor-svelte/lib/ArrowLeftIcon'
  import Tree from 'phosphor-svelte/lib/TreeStructureIcon'
  import Chat from 'phosphor-svelte/lib/ChatTeardropTextIcon'
  import { t, currentLocale } from '$lib/i18n'
  import { dashboardPath, navigate } from '$lib/navigation'
  import { Button } from '$lib/components/ui/button'
  import { Badge } from '$lib/components/ui/badge'
  import * as Alert from '$lib/components/ui/alert-dialog'
  import type { Schedule } from '../../api/types'
  import { workflowStages } from '../workflows/model'
  import { cadence, longInstructions, runStatus, scheduleTitle, scheduleTopicPath, slot } from './format'
  import SchedulePrompt from './SchedulePrompt.svelte'

  let { task, target, abnormal, controls, records }: {
    task: Schedule
    target: string
    abnormal: boolean
    controls: Snippet
    records: Snippet
  } = $props()
  const stages = $derived(workflowStages(task.workflow?.nodes ?? []))
  const nodes = $derived(stages.flatMap(stage => stage.nodes))
  const numbers = $derived(new Map(nodes.map((node, i) => [node.id, i + 1])))
  const long = $derived(nodes.filter(node => longInstructions(node.instructions)))
  let expanded = $state<Record<string, boolean>>({})
  const all = $derived(long.every(node => expanded[node.id]))
  const topic = $derived(scheduleTopicPath(task))
  const destination = $derived(task.target_name ?? task.delivery_target_id)
  const period = $derived(cadence(task.cron_expr, $currentLocale, $t))
  const count = $derived($t('schedule.structure', { nodes: nodes.length, stages: stages.length }))
  const heading = $derived($t(task.workflow ? 'schedule.nodes' : 'schedule.prompt'))
  let editing = $state<number | null>(null)
  let dirty = $state(false)
  let destinationUrl = $state<URL | null>(null)
  let active = $state('summary')
  let body: HTMLElement

  beforeNavigate(event => {
    if (!dirty) return
    event.cancel()
    if (!event.willUnload && event.to) destinationUrl = event.to.url
  })

  function discard() {
    dirty = false
    if (destinationUrl) void goto(destinationUrl)
  }

  function jump(id: string) {
    document.getElementById(id)?.scrollIntoView({ block: 'start' })
    active = id
  }

  function locate() {
    const sections = body.querySelectorAll<HTMLElement>('[data-location]')
    const visible = Array.from(sections).filter(section => section.getBoundingClientRect().top <= 124)
    const current = visible.at(-1)?.id
    active = current === 'prompt-0' ? 'prompts' : current ?? 'summary'
    if (window.scrollY > 0 && window.scrollY + window.innerHeight >= document.documentElement.scrollHeight - 1) active = 'history'
  }
  $effect(() => {
    if (editing !== null) active = editing ? 'prompt-' + editing : 'prompts'
  })
  onMount(locate)
</script>

<svelte:window onscroll={locate} />

{#snippet fact(label: string, value: string)}
  <div><dt>{label}</dt><dd>{value}</dd></div>
{/snippet}
{#snippet link(id: string, label: string, number?: number)}
  {@const current = active === id}
  <button class={['flex w-full items-center gap-2 border-l-2 py-1.5 pl-3 text-left hover:text-primary', current ? 'border-primary text-primary' : 'border-transparent']}
    aria-current={current ? 'location' : undefined} onclick={() => jump(id)}>
    {#if number}<span class={['min-w-5 rounded-full text-center text-11 font-semibold', current ? 'bg-primary-solid text-primary-foreground' : 'bg-muted']}>{number}</span>{/if}
    <span class="truncate">{label}</span>
    {#if dirty && (number === editing || (id === 'prompts' && !task.workflow))}<span class="inline-block size-1.5 shrink-0 rounded-full bg-warning align-middle"></span>{/if}
  </button>
{/snippet}

<article class="@container pb-12 text-sm wrap-anywhere">
  <Button class="-ml-2 text-muted-foreground" variant="ghost" size="sm" onclick={() => navigate('/schedules', undefined, { replaceState: true })}>
    <ArrowLeft />{$t('schedule.title')}
  </Button>
  <header class="sticky top-0 z-20 flex flex-wrap items-center gap-4 bg-surface py-3">
    <div class="mr-auto flex min-w-0 flex-1 items-center gap-3">
      <h1 class="line-clamp-2 text-2xl font-semibold text-heading" title={scheduleTitle(task)}>{scheduleTitle(task)}</h1>
      <Badge variant={task.enabled ? 'success' : 'secondary'} class={task.enabled ? 'bg-success/14' : 'bg-muted text-muted-foreground'}>
        <span class="size-1.5 rounded-full bg-current"></span>{$t(task.enabled ? 'schedule.enabled' : 'schedule.disabled')}
      </Badge>
    </div>
    {@render controls()}
  </header>
  <div class="flex flex-wrap items-center gap-1.5 border-b pb-5 text-13 text-muted-foreground">
    {#if task.workflow}<Tree /> Workflow · {count}{:else}<Chat /> Session · {task.profile_name ?? task.profile_id}{/if}
    · {period} · → {destination}
  </div>
  <div class="mt-8 grid gap-16 @[1100px]:grid-cols-[minmax(0,1fr)_216px]">
    <div bind:this={body} class="min-w-0 space-y-11">
      <section id="summary" data-location class="scroll-mt-24">
        <h2 class="text-base font-semibold">{$t('schedule.summary')}</h2>
        <dl class="mt-4 grid grid-cols-2 gap-4 text-13 @[720px]:grid-cols-4 [&_dt]:mb-1 [&_dt]:text-xs [&_dt]:text-muted-foreground">
          <div><dt>{$t('schedule.cadence')}</dt><dd>{period} {#if period !== task.cron_expr}<code class="text-xs text-muted-foreground">{task.cron_expr}</code>{/if}</dd></div>
          {@render fact($t('schedule.next'), slot(task.next_run_at, task.device_timezone, $currentLocale))}
          {@render fact($t('schedule.last'), task.last_run ? slot(task.last_run.created_at, task.device_timezone, $currentLocale) + ' · ' + runStatus(task.last_run, $t) : '—')}
          <div>
            <dt>{$t('schedule.deliver')}</dt>
            <dd>{destination} <span class="text-muted-foreground">({target})</span>
              {#if topic}<a class="text-primary hover:underline" href={dashboardPath(topic)}>#{task.topic_title}</a>
                {#if task.topic_status === 'archived'} · {$t('botTopics.archived')}{/if}
              {:else if task.delivery_topic_id}#{task.delivery_topic_id} · {$t('schedule.deletedTarget')}{/if}
            </dd>
          </div>
          {@render fact('Workspace', task.workspace_name ?? '—')}
          {@render fact($t('schedule.policy'), $t(`schedule.policy.${task.overlap_policy}`))}
          {@render fact($t('schedule.execution'), $t('schedule.mode'))}
          {@render fact($t('schedule.zone'), task.device_timezone)}
        </dl>
        {#if abnormal}<p class="mt-3 text-warning">{$t('schedule.warning')}</p>{/if}
      </section>

      <section id="prompts" data-location class="scroll-mt-24">
        <div class="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
          <h2 class="text-base font-semibold text-heading">{heading}</h2>
          {#if task.workflow}{count}{/if}
          <span class="ml-auto">{$t(task.workflow ? 'schedule.nodeHint' : 'schedule.promptHint')}</span>
          {#if long.length}
            <Button size="xs" variant="ghost" onclick={() => (expanded = Object.fromEntries(long.map(node => [node.id, !all])))}>
              {$t(all ? 'files.collapseAll' : 'files.expandAll')}
            </Button>
          {/if}
        </div>
        {#if task.workflow}
          <nav class="sticky top-20 z-10 flex gap-2 overflow-x-auto bg-surface py-2 @[1100px]:hidden">
            {#each stages as stage}
              <Button size="xs" variant="ghost" class={stage.nodes.some(n => active === 'prompt-' + numbers.get(n.id)) ? 'text-primary bg-muted' : ''}
                onclick={() => jump('prompt-' + numbers.get(stage.nodes[0].id))}>
                {$t('workflows.stage', { number: stage.number })}
                {#if dirty && stage.nodes.some(n => editing === numbers.get(n.id))}<span class="inline-block size-1.5 shrink-0 rounded-full bg-warning align-middle"></span>{/if}
              </Button>
            {/each}
          </nav>
          {#each stages as stage}
            {@const phases = [...new Set(stage.nodes.map(node => node.phase))].join(', ')}
            <div class="mt-5">
              <h3 class="mb-1 flex items-center gap-2 text-xs text-muted-foreground">
                <strong class="shrink-0 text-foreground">{$t('workflows.stage', { number: stage.number })}</strong>
                {phases} {#if stage.nodes.length > 1} · {$t('workflows.parallel', { count: stage.nodes.length })}{/if}
                <span class="flex-1 border-t border-border/70"></span>
              </h3>
              <div class="divide-y divide-border/70">
                {#each stage.nodes as node (node.id)}
                  <SchedulePrompt {task} {node} {numbers} bind:editing bind:dirty bind:expanded={expanded[node.id]} />
                {/each}
              </div>
            </div>
          {/each}
        {:else}
          <SchedulePrompt {task} {numbers} bind:editing bind:dirty />
        {/if}
      </section>
      <section id="history" data-location class="scroll-mt-24">{@render records()}</section>
    </div>
    <nav class="sticky top-24 hidden max-h-[calc(100dvh-7rem)] self-start overflow-y-auto border-l text-13 @[1100px]:block" aria-label={$t('schedule.contents')}>
      <p class="mb-2 pl-3 text-xs text-muted-foreground">{$t('schedule.contents')}</p>
      {@render link('summary', $t('schedule.summary'))}
      {@render link('prompts', heading)}
      {#each stages as stage}
        <p class="mt-2 mb-1 pl-5 text-11 text-muted-foreground">
          <strong class="text-foreground">{$t('workflows.stage', { number: stage.number })}</strong>
          · {[...new Set(stage.nodes.map(node => node.phase))].join(', ')}
        </p>
        {#each stage.nodes as node}
          {@render link('prompt-' + numbers.get(node.id), node.title, numbers.get(node.id))}
        {/each}
      {/each}
      {@render link('history', $t('schedule.history'))}
      {#if dirty}
        <button class="mt-4 pl-3 text-left text-xs text-muted-foreground" onclick={() => jump(editing ? 'prompt-' + editing : 'prompts')}>
          <span class="inline-block size-1.5 shrink-0 rounded-full bg-warning align-middle"></span> {editing ? $t('schedule.unsavedNode', { number: editing }) : $t('schedule.unsavedPrompt')}
        </button>
      {/if}
    </nav>
  </div>
</article>

<Alert.Root open={!!destinationUrl} onOpenChange={open => { if (!open) destinationUrl = null }}>
  <Alert.Content>
    <Alert.Title>{$t('schedule.discard')}</Alert.Title>
    <Alert.Description>{editing ? $t('schedule.unsavedNode', { number: editing }) : $t('schedule.unsavedPrompt')}</Alert.Description>
    <Alert.Footer>
      <Alert.Cancel>{$t('common.cancel')}</Alert.Cancel>
      <Alert.Action variant="destructive" onclick={discard}>{$t('git.discardShort')}</Alert.Action>
    </Alert.Footer>
  </Alert.Content>
</Alert.Root>
