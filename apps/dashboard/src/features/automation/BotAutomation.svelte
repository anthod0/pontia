<script lang="ts">
  import './automation.css'
  import { goto } from '$app/navigation'
  import { dashboardPath } from '$lib/navigation'
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { Skeleton } from '$lib/components/ui/skeleton'
  import * as Tabs from '$lib/components/ui/tabs'
  import * as Empty from '$lib/components/ui/empty'
  import * as Collapse from '$lib/components/ui/collapsible'
  import CountedTabsList from '$lib/components/CountedTabsList.svelte'
  import Caret from 'phosphor-svelte/lib/CaretRightIcon'
  import Plus from 'phosphor-svelte/lib/PlusIcon'
  import Automation from 'phosphor-svelte/lib/ArrowsClockwiseIcon'
  import Clock from 'phosphor-svelte/lib/ClockCountdownIcon'
  import Tree from 'phosphor-svelte/lib/TreeStructureIcon'
  import Lightning from 'phosphor-svelte/lib/LightningIcon'
  import WifiSlash from 'phosphor-svelte/lib/WifiSlashIcon'
  import Arrow from 'phosphor-svelte/lib/ArrowUpRightIcon'
  import type { Bot } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import { useDashboardHost } from '../../device/hostContext'
  import MobileAction from '../triggers/MobileAction.svelte'
  import WorkflowPanel from '../workflows/WorkflowPanel.svelte'
  import type { WorkflowReference } from '../workflows/reference'
  import AutomationItem from './AutomationItem.svelte'
  import WorkflowItem from './WorkflowItem.svelte'
  import { automationLists, kinds, titles, type Kind } from './model.svelte'

  let {
    bot,
    topicId,
    topicTitle,
    mobile = false,
    focus = $bindable(null),
    selectedId = $bindable(null),
    ondraft,
    onquote,
    onopensession,
  }: {
    bot: Bot
    topicId: string | null
    topicTitle?: string
    mobile?: boolean
    focus?: string | null
    selectedId?: string | null
    ondraft: (text: string, hint: string) => void
    onquote: (workflow: WorkflowReference) => void
    onopensession: (id: string) => void
  } = $props()
  const device = useDeviceRuntime()
  const host = useDashboardHost()
  const online = $derived(host.activeDevice?.state === 'online')
  const data = automationLists(
    () => bot.bot_id,
    () => topicId,
  )
  const { queries } = data
  const filter = $derived(kinds.find((k) => k === focus) ?? 'schedules')
  const tabs = $derived(kinds.map((value) => ({ value, label: $t(titles[value]) })))
  const place = $derived(topicId ? '# ' + (topicTitle ?? topicId) : $t('schedule.mainChat'))
  const target = $derived({ bot: bot.name, place })
  const scope = $derived($t('automation.scope', target))
  const empty = $derived(
    kinds.every((k) => queries[k].isSuccess && !data.sections[k].current.length && !data.sections[k].other.length) &&
      !data.finished.length,
  )
  const examples = $derived({
    schedules: $t('automation.scheduleExample'),
    triggers: 'GitHub, Stripe, Linear, Webhook, ' + $t('trigger.load') + '…',
    workflows: $t('automation.workflowExample'),
  })
  const icons = { schedules: Clock, triggers: Lightning, workflows: Tree }
  const labels = { schedules: 'automation.schedule', triggers: 'trigger.new', workflows: 'automation.workflow' } as const
  let expanded = $derived(filter !== 'workflows')
  let older = $state(false)
  function create(kind: Kind) {
    if (kind === 'triggers') {
      void goto(dashboardPath('/triggers/new'), {
        state: { triggerOrigin: { bot_id: bot.bot_id, topic_id: topicId ?? undefined }, mobileBack: mobile },
      })
    } else {
      ondraft(
        $t(kind === 'schedules' ? 'automation.scheduleDraft' : 'automation.workflowDraft'),
        $t(kind === 'schedules' ? 'automation.scheduleHint' : 'automation.workflowHint', target),
      )
    }
  }
  function open(id: string) {
    selectedId = id
  }
</script>

{#snippet rows(kind: Kind, other: boolean)}
  {@const section = data.sections[kind]}
  {@const items = other ? (kind === 'workflows' && older ? data.finished : section.other) : section.current}
  <div>
    {#each items as row ('workflow_id' in row ? row.workflow_id : 'schedule_id' in row ? row.schedule_id : row.trigger_id)}
      {#if 'workflow_id' in row}<WorkflowItem item={row} finished={other} {open} now={data.now} />
      {:else}<AutomationItem {row} {other} {open} {mobile} {online} now={data.now} botId={bot.bot_id} {topicId} />{/if}
    {/each}
  </div>
{/snippet}
{#snippet sectionList(kind: Kind)}
  {@const query = queries[kind]}
  {@const section = data.sections[kind]}
  {@const finished = kind === 'workflows'}
  {@const other = section.other.length}
  {@const title = $t(titles[kind])}
  <section>
    {#if query.error && (online || !query.data)}
      <div role="alert" class="flex min-h-7 items-center justify-between gap-2 px-2 text-xs text-destructive">
        {$t('automation.load', { kind: title, error: query.error.message })}<button
          class="shrink-0 text-primary pointer-coarse:min-h-11"
          onclick={() => query.refetch()}
        >
          ↻ {$t('common.retry')}
        </button>
      </div>
    {:else if query.isPending}
      {#each [1, 2] as i}<div class="grid grid-cols-[16px_1fr] gap-2 px-2 py-3">
          <Skeleton class="row-span-2 size-4 rounded-full" /><Skeleton class="h-3 w-2/3" /><Skeleton class="h-2.5 w-1/2" />
        </div>{/each}
    {:else}
      {@render rows(kind, false)}
      {#if !section.current.length}
        <div class="line">
          {finished && data.finished.length ? $t('automation.noActive') : $t('automation.empty', { kind: title, place })}
          <button class="min-h-7 text-primary pointer-coarse:min-h-11" onclick={() => create(kind)}>
            {$t('automation.new')}
          </button>
        </div>
      {/if}
      {#if other || (finished && data.finished.length)}
        <Collapse.Root bind:open={expanded}>
          <Collapse.Trigger class="line group">
            <Caret class="group-data-[state=open]:rotate-90" />
            {finished
              ? $t('automation.recent', { n: other })
              : $t(topicId ? 'automation.other' : 'automation.topics', { bot: bot.name, n: other })}
            {#if !expanded && section.otherAttention}<span class="text-warning">
                · {$t('automation.attention', { n: section.otherAttention })}
              </span>{/if}
          </Collapse.Trigger>
          <Collapse.Content>
            {@render rows(kind, true)}
            {#if finished && !older && data.finished.length > other}<button class="line" onclick={() => (older = true)}>
                {$t('workflows.showOlder')}
              </button>{/if}
          </Collapse.Content>
        </Collapse.Root>
      {/if}
      {#if !finished}<a class="line text-primary!" href={dashboardPath('/' + kind)}>
          {$t('automation.manage', { kind: title })}<Arrow />
        </a>{/if}
    {/if}
  </section>
{/snippet}
{#if selectedId}
  <WorkflowPanel
    {device}
    items={queries.workflows.data}
    listLoading={queries.workflows.isPending}
    listError={queries.workflows.error}
    active
    bind:selectedId
    backLabel={$t('schedule.automation')}
    onretry={() => queries.workflows.refetch()}
    {onopensession}
    {onquote}
  />
{:else}
  <div class={['automations min-h-0 overflow-y-auto overscroll-contain', mobile ? 'pt-2' : 'px-2 py-3']}>
    {#if empty && online}
      <Empty.Root>
        <Empty.Header>
          <Empty.Media variant="icon" class="size-10"><Automation /></Empty.Media><Empty.Title>
            {$t('automation.emptyTitle', target)}
          </Empty.Title><Empty.Description>{$t('automation.emptyBody', target)}</Empty.Description>
        </Empty.Header>
      </Empty.Root>
      <div>
        {#each kinds as kind}
          {@const Icon = icons[kind]}
          <button class="automation-row items-center" onclick={() => create(kind)}>
            <Icon class="size-4" />
            <span class="font-medium text-heading">
              {$t(titles[kind])}
              <span class="automation-meta block font-normal text-muted-foreground">{examples[kind]}</span>
            </span>
            <span class="flex items-center gap-1 text-xs text-primary">
              {$t(kind === 'triggers' ? 'trigger.chooseSource' : 'automation.draftInChat')}<Caret />
            </span>
          </button>
        {/each}
      </div>
      <p class="p-3 text-xs text-muted-foreground">{$t('automation.emptyTarget', target)}</p>
    {:else}
      <Tabs.Root value={filter} onValueChange={(value) => (focus = value)} class="gap-1.5">
        <div
          class={[
            'flex items-center justify-between gap-1',
            mobile
              ? '[&_[data-slot=tabs-list]]:w-full [&_[role=tab]]:flex-1! [&_[role=tab]]:px-0! [&_[role=tab]]:text-13'
              : 'px-1',
          ]}
        >
          <CountedTabsList label={$t('schedule.automation')} {tabs} />
          {#if mobile}
            <MobileAction label={$t('automation.new')} onclick={() => create(filter)} />
          {:else}
            <Button
              variant="ghost"
              size="sm"
              class="px-1"
              title={$t(labels[filter]) + ' · ' + scope}
              onclick={() => create(filter)}
            >
              <Plus />{$t('automation.new')}
            </Button>
          {/if}
        </div>
        <p class="truncate px-2 text-xs text-muted-foreground" title={scope}>{scope}</p>
        {#if !online}<p class="flex items-center gap-1 px-2 text-xs text-muted-foreground">
            <WifiSlash class="shrink-0" />{$t('automation.offline')}
          </p>{/if}
        <Tabs.Content value={filter}>
          {@render sectionList(filter)}
        </Tabs.Content>
      </Tabs.Root>
    {/if}
  </div>
{/if}
