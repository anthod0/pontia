<script lang="ts">
  import { createInfiniteQuery } from '@tanstack/svelte-query'
  import { tick, untrack } from 'svelte'
  import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon'
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  import { t } from '$lib/i18n'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { useDeviceRuntime } from '../../../device/context'
  import type { BotChatController } from '../../../features/bots/botChat.svelte'
  import type { BotTopicFilter } from '../../../api/types'
  import { topicListOptions } from '../../../features/bots/botTopicDetail.svelte'
  import { navigationTopics } from '../../../features/bots/topicNavigation'
  import { openBotView } from '../../../features/bots/topicRoute'
  import TopicActivity from '../../../components/bots/TopicActivity.svelte'
  import BotNewTopicButton from '../../../components/bots/BotNewTopicButton.svelte'
  import BotTopicList from '../../../components/bots/BotTopicList.svelte'
  import MobileBotSheet from './MobileBotSheet.svelte'
  let {chat, name}: {chat: BotChatController; name: string} = $props()
  const device = useDeviceRuntime()
  const stack = useMobileStack()!
  const topics = createInfiniteQuery(() => topicListOptions(device,chat.botId,'open'), () => device.queryClient)
  const first = $derived(topics.data?.pages[0])
  const rows = $derived(navigationTopics(first?.topics ?? [],8,chat.detail.topic))
  let sheet = $state(false)
  let filter = $state<BotTopicFilter>('open')
  let strip: HTMLElement
  $effect(() => {
    if (chat.view.mode === 'list') {
      filter = chat.view.filter
      untrack(() => void openBotView(chat.botId, {}, true).then(() => sheet = true))
    }
  })
  $effect(() => {
    const selected = chat.view.topic
    if (selected && rows.some(t => t.id === selected)) void tick().then(() => strip?.querySelector<HTMLElement>('[aria-current=page]')?.scrollIntoView?.({inline:'nearest', block:'nearest'}))
  })
  const chip = 'flex h-9 shrink-0 items-center gap-1 rounded-chip px-3 text-13 font-medium'
  const selected = 'bg-heading text-background'
</script>

<nav class="pointer-events-auto flex min-w-0 items-center gap-1 bg-surface/60 px-2 backdrop-blur-sm" aria-label={$t('botTopics.topics')}>
  <div bind:this={strip} class="flex min-w-0 flex-1 items-center gap-1.5 overflow-x-auto py-1 pr-7 [mask-image:linear-gradient(to_right,black_calc(100%-28px),transparent)] [scrollbar-width:none]">
    <button class={[chip,!chat.view.topic ? selected : 'mobile-glass']} aria-current={!chat.view.topic ? 'page' : undefined} onclick={() => openBotView(chat.botId)}>{$t('botTopics.stream')}</button>
    {#each rows as topic (topic.id)}
      <button class={[chip,chat.view.topic === topic.id ? selected : 'mobile-glass']} aria-current={chat.view.topic === topic.id ? 'page' : undefined} onclick={() => openBotView(chat.botId,{topic:topic.id})}>
        <span>#</span><span class="max-w-[98px] truncate">{topic.title}</span>{#if topic.pinned}<PushPinIcon class="size-3"/>{/if}<TopicActivity {topic}/>
      </button>
    {/each}
  </div>
  <button class={[chip, sheet ? selected : 'mobile-glass']} aria-haspopup="dialog" aria-expanded={sheet} onclick={() => {filter='open'; sheet=true}}>
    {$t('botTopics.all')} {first?.open_count ?? ''}<CaretDownIcon class={['size-3', sheet && 'rotate-180']}/>
  </button>
  <BotNewTopicButton botId={chat.botId} onopen={id => openBotView(chat.botId,{topic:id})}/>
</nav>
<MobileBotSheet bind:open={sheet} fixed title={$t('botTopics.namedTopics',{name})}>
  <BotTopicList {chat} initialFilter={filter} onselect={id => stack.back(() => void openBotView(chat.botId,id ? {topic:id} : {}))}/>
</MobileBotSheet>
