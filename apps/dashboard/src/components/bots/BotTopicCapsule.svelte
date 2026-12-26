<script lang="ts">
  import ArchiveIcon from 'phosphor-svelte/lib/ArchiveIcon'
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  import ArrowLeftIcon from 'phosphor-svelte/lib/ArrowLeftIcon'
  import { Button } from '$lib/components/ui/button'
  import * as Menu from '$lib/components/ui/dropdown-menu'
  import { t } from '$lib/i18n'
  import type { BotChatController } from '../../features/bots/botChat.svelte'
  import { openBotView } from '../../features/bots/topicRoute'
  import BotTopicActions from './BotTopicActions.svelte'

  let { chat, botName }: { chat: BotChatController; botName: string } = $props()
  const statusId = $props.id()
  const topic = $derived(chat.detail.topic)
  const archived = $derived(topic?.status === 'archived')
  const closeLabel = $derived($t('botTopics.returnToChat', { name: botName }))
</script>

<div class="pointer-events-auto flex h-8 min-w-0 max-w-[28rem] items-center gap-0.5 rounded-chip border border-border bg-popover px-[3px]">
  {#if topic}
    <BotTopicActions readonly={!!chat.timeline.bot?.archived_at} {chat} {topic}>
      {#snippet capsuleTrigger()}
        <Menu.Trigger>
          {#snippet child({ props })}
            <Button {...props} variant="ghost" class="h-[26px] min-w-0 shrink gap-1.5 rounded-chip px-2 text-sm font-normal text-heading"
              aria-describedby={archived || topic.pinned ? statusId : undefined}
              title={topic.title} aria-label={$t('botTopics.actionsNamed', { title: topic.title })}>
              {#if archived}<ArchiveIcon class="size-3.5 text-muted-foreground" />{:else}<span class="text-muted-foreground">#</span>{/if}
              <span class={['min-w-0 truncate', archived && 'text-muted-foreground']}>{topic.title}</span>
              {#if archived}
                <span id={statusId} class="shrink-0 rounded-chip bg-muted px-1.5 text-11 font-medium text-muted-foreground">{$t('botTopics.archived')}</span>
              {:else if topic.pinned}
                <span id={statusId} class="sr-only">{$t('botTopics.pinned')}</span>
                <PushPinIcon class="size-3.5 text-muted-foreground" />
              {/if}
            </Button>
          {/snippet}
        </Menu.Trigger>
      {/snippet}
    </BotTopicActions>
  {:else}
    <span class="mx-2 h-3 w-24 rounded-chip bg-muted"></span>
  {/if}
  <span class="h-4 w-px shrink-0 bg-border"></span>
  <Button variant="ghost" size="icon-circle-xs" class="text-muted-foreground hover:text-heading"
    title={closeLabel} aria-label={closeLabel} onclick={() => openBotView(chat.botId)}>
    <ArrowLeftIcon class="size-3.5" />
  </Button>
</div>
