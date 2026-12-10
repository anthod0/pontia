<script lang="ts">
  import { untrack } from 'svelte'
  import { formatRelativeTime } from '$lib/format'
  import type { Bot, BotTopicSummary } from '../../api/types'
  import BotAvatar from './BotAvatar.svelte'
  import { botWorkStatusLabel } from '$lib/i18n/status'
  import { currentLocale, t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  import { useDeviceRuntime } from '../../device/context'
  import { createTopicCommands } from '../../features/bots/topicCommands.svelte'
  import BotRenameTopicDialog from './BotRenameTopicDialog.svelte'
  import BotTopicActions from './BotTopicActions.svelte'
  import TopicActivity from './TopicActivity.svelte'
  let { topic, bot, href, scope, active, onselect }: {
    topic: BotTopicSummary
    bot?: Bot
    href: string
    scope?: string
    active: boolean
    onselect?: () => void
  } = $props()
  const workStatus = $derived(topic.status === 'open' && topic.work_status.kind !== 'idle' ? topic.work_status : null)
  const showStatusSlot = $derived(!bot || (!workStatus && topic.open_todo_count > 0))
  const device = useDeviceRuntime()
  function select(params: Record<string,string>) {
    onselect?.()
    return navigate('/bots/' + encodeURIComponent(topic.bot_id), params, {scope, preserveSidePanel:true})
  }
  const commands = createTopicCommands(device, untrack(() => topic.bot_id), () => href)
  const actions = {...commands, jumpTo: (id: string) => select({message:id})}
</script>

<Sidebar.MenuSubItem class="group/topic relative">
  <BotTopicActions sidebar chat={actions} {topic}>
    {#snippet children(trigger)}
      <Sidebar.MenuSubButton href={href + '?' + new URLSearchParams({topic:topic.id})} class={'relative h-[30px] gap-1.5 text-13 peer/menu-button touch-target:min-h-11 touch-target:pr-11' + (showStatusSlot ? ' pr-1' : '')} isActive={active}
        aria-current={active ? 'page' : undefined} onclick={event => {event.preventDefault(); void select({topic:topic.id})}}>
        {#if bot}
          <span role="img" aria-label={bot.name} title={bot.name} class="shrink-0"><BotAvatar class="size-5" shape={bot.avatar_shape} color={bot.avatar_color} working={!!workStatus}/></span>
        {:else}
          <span class="text-muted-foreground">#</span>
        {/if}
        <span class="truncate">{topic.title}</span>
        {#if topic.pinned}<PushPinIcon class="size-3! text-muted-foreground"/>{/if}
        <span class="ml-auto flex shrink-0 items-center gap-2 transition-opacity group-hover/topic:opacity-0 group-has-[:focus-visible]/topic:opacity-0 group-has-[[aria-expanded=true]]/topic:opacity-0">
          {#if bot}
            {#if workStatus}<span class="sr-only">{botWorkStatusLabel(workStatus, $t)}</span>{/if}
            <time class="text-xs text-muted-foreground" datetime={topic.last_activity_at}>{formatRelativeTime(topic.last_activity_at, $currentLocale)}</time>
          {/if}
          {#if showStatusSlot}
            <span class="flex w-5 justify-center text-busy">
              {#if workStatus}
                <TopicActivity {topic}/>
              {:else if topic.open_todo_count > 0}
                <span role="img" aria-label={$t('botTopics.todos', { n: topic.open_todo_count })} class="size-2 rounded-full bg-primary max-md:size-2.5"></span>
              {/if}
            </span>
          {/if}
        </span>
      </Sidebar.MenuSubButton>
      {@render trigger()}
    {/snippet}
  </BotTopicActions>
</Sidebar.MenuSubItem>
{#if commands.renaming}<BotRenameTopicDialog chat={commands} topic={commands.renaming}/>{/if}
