<script lang="ts">
  import { topicDotClass } from './topicDot'
  import { untrack } from 'svelte'
  import type { BotTopicSummary } from '../../api/types'
  import { t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  import { useDeviceRuntime } from '../../device/context'
  import { createTopicCommands } from '../../features/bots/topicCommands.svelte'
  import BotRenameTopicDialog from './BotRenameTopicDialog.svelte'
  import BotTopicActions from './BotTopicActions.svelte'
  import TopicActivity from './TopicActivity.svelte'
  let { topic, href, scope, active, onselect }: {
    topic: BotTopicSummary
    href: string
    scope?: string
    active: boolean
    onselect?: () => void
  } = $props()
  const workStatus = $derived(topic.status === 'open' && topic.work_status.kind !== 'idle' ? topic.work_status : null)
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
      <Sidebar.MenuSubButton href={href + '?' + new URLSearchParams({topic:topic.id})} class="relative h-[30px] gap-1.5 pr-1 text-13 peer/menu-button touch-target:min-h-11 touch-target:pr-11" isActive={active}
        aria-current={active ? 'page' : undefined} onclick={event => {event.preventDefault(); void select({topic:topic.id})}}>
        <span class="text-muted-foreground">#</span>
        <span class="truncate">{topic.title}</span>
        {#if topic.pinned}<PushPinIcon class="size-3! text-muted-foreground"/>{/if}
        <span class="ml-auto flex shrink-0 items-center gap-2 transition-opacity group-hover/topic:opacity-0 group-has-[:focus-visible]/topic:opacity-0 group-has-[[aria-expanded=true]]/topic:opacity-0">
          <span class="flex w-5 justify-center text-busy">
            {#if workStatus}
              <TopicActivity {topic}/>
            {:else if topic.open_todo_count > 0}
              <span role="img" aria-label={$t('botTopics.todos', { n: topic.open_todo_count })} class="{topicDotClass} bg-primary"></span>
            {/if}
          </span>
        </span>
      </Sidebar.MenuSubButton>
      {@render trigger()}
    {/snippet}
  </BotTopicActions>
</Sidebar.MenuSubItem>
{#if commands.renaming}<BotRenameTopicDialog chat={commands} topic={commands.renaming}/>{/if}
