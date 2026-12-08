<script lang="ts">
  import type { Snippet } from 'svelte'
  import * as ContextMenu from '$lib/components/ui/context-menu'
  import * as Menu from '$lib/components/ui/dropdown-menu'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import DotsThreeVerticalIcon from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import { Button } from '$lib/components/ui/button'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { t, type MessageKey } from '$lib/i18n'
  import BotTopicStatus from './BotTopicStatus.svelte'
  import MessageTime from '$lib/components/MessageTime.svelte'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import SlidersHorizontalIcon from 'phosphor-svelte/lib/SlidersHorizontalIcon'
  import DotsThreeIcon from 'phosphor-svelte/lib/DotsThreeIcon'
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  import PencilSimpleIcon from 'phosphor-svelte/lib/PencilSimpleIcon'
  import LinkIcon from 'phosphor-svelte/lib/LinkIcon'
  import ArchiveIcon from 'phosphor-svelte/lib/ArchiveIcon'
  import CrosshairIcon from 'phosphor-svelte/lib/CrosshairIcon'
  import type { BotChatController } from '../../features/bots/botChat.svelte'
  import type { BotTopicSummary } from '../../api/types'
  let {
    chat,
    topic,
    ontodos,
    children,
    sidebar = false,
    mobile = false,
  }: { children?: Snippet<[Snippet]>; chat: Pick<BotChatController, 'jumpTo' | 'updateTopic' | 'rename' | 'copyTopicLink'>; topic: BotTopicSummary; ontodos?: () => void; mobile?: boolean; sidebar?: boolean } = $props()
  const stack = useMobileStack()
  const items = $derived<Array<{ icon: typeof LinkIcon; label: MessageKey; run: () => unknown }>>([
    ...(topic.root_message_id ? [{ icon: CrosshairIcon, label: 'botTopics.locate' as const, run: () => chat.jumpTo(topic.root_message_id!) }] : []),
    {
      icon: PushPinIcon,
      label: topic.pinned ? 'botTopics.unpin' : 'botTopics.pin',
      run: () => chat.updateTopic(topic, { pinned: !topic.pinned }),
    },
    { icon: PencilSimpleIcon, label: 'botTopics.rename', run: () => chat.rename(topic) },
    { icon: LinkIcon, label: 'botTopics.copy', run: () => chat.copyTopicLink(topic.id) },
    {
      icon: ArchiveIcon,
      label: topic.status === 'archived' ? 'botTopics.reopen' : 'botTopics.archive',
      run: () => chat.updateTopic(topic, { status: topic.status === 'archived' ? 'open' : 'archived' }),
    },
  ])
  const fields = $derived([
    { label: $t('botTopics.messageCount'), value: $t('botTopics.messages', { n: topic.message_count }) },
    { label: $t('botTopics.todoShort'), value: $t('botTopics.todos', { n: topic.open_todo_count }), action: ontodos },
    { label: $t('botTopics.createdAt'), time: topic.created_at },
    { label: $t(topic.archived_at ? 'botTopics.archivedAt' : 'common.updated'), time: topic.archived_at ?? topic.last_activity_at },
  ])
</script>

{#snippet metadata()}
  <div class="pb-2 text-xs text-muted-foreground">
    <BotTopicStatus {topic} />{#if topic.pinned} · {$t('botTopics.pinned')}{/if}
  </div>
  <div class={mobile ? 'mb-2 grid grid-cols-2 gap-2' : ''}>
    {#each fields as field (field.label)}
      {@const action = field.action}
      {#snippet contents()}
        <span class="text-xs text-muted-foreground">{field.label}</span>
        <span class="flex items-center gap-1">{#if field.time}<MessageTime value={field.time} class="px-0" />{:else}{field.value}{/if}{#if action}<CaretRightIcon class="size-3.5" />{/if}</span>
      {/snippet}
      {@const classes = mobile ? 'flex flex-col items-start gap-1 rounded-item bg-muted p-2.5 text-sm' : 'flex min-h-6 items-center justify-between text-xs'}
      {#if action && mobile}
        <button class={classes} onclick={() => stack?.back(action)}>{@render contents()}</button>
      {:else if action}
        <Menu.Item class={classes + ' -mx-2 px-2 py-0'} onSelect={action}>{@render contents()}</Menu.Item>
      {:else}
        <div class={classes}>{@render contents()}</div>
      {/if}
    {/each}
  </div>
{/snippet}

{#snippet mobileItems()}
  {#each items as item (item.label)}<button class="mobile-row [&>svg]:size-5" onclick={() => stack?.back(item.run)}>
      <item.icon />{$t(item.label)}
    </button>{/each}
{/snippet}
{#snippet trigger()}
{#if ontodos && mobile}
  {@render metadata()}
  {@render mobileItems()}
{:else}
  <Menu.Root>
    {#if sidebar}
      <Sidebar.MenuAction class="opacity-0 peer-data-active/menu-button:text-sidebar-accent-foreground group-hover/topic:opacity-100 group-has-[:focus-visible]/topic:opacity-100 aria-expanded:opacity-100 touch-target:opacity-100 touch-target:top-0 touch-target:right-0 touch-target:size-11 touch-target:after:hidden"
        aria-label={$t('chat.actions')} title={$t('chat.actions')}>
        {#snippet child({ props })}
          <Menu.Trigger {...props}><DotsThreeVerticalIcon /></Menu.Trigger>
        {/snippet}
      </Sidebar.MenuAction>
    {:else}
      <Menu.Trigger>
        {#snippet child({ props })}
          <Button {...props} variant={ontodos ? 'outline' : 'ghost'} size={ontodos ? 'icon' : 'icon-xs'}
            class={ontodos ? 'bg-muted/70' : undefined}
            title={ontodos ? $t('botTopics.actions') : undefined} aria-label={$t(ontodos ? 'botTopics.actions' : 'chat.actions')}>
            {#if ontodos}<SlidersHorizontalIcon />{:else}<DotsThreeIcon />{/if}
          </Button>
        {/snippet}
      </Menu.Trigger>
    {/if}
    <Menu.Content align="end" class={ontodos ? 'w-72 rounded-panel' : undefined}>
      {#if ontodos}
        <div class="px-2 py-1.5">
          <p class="mb-1 truncate text-sm font-semibold"># {topic.title}</p>
          {@render metadata()}
        </div>
        <Menu.Separator />
      {/if}
      {#each items as item, i (item.label)}
        {#if ontodos && i === items.length - 1}<Menu.Separator />{/if}
        <Menu.Item onSelect={item.run}><item.icon />{$t(item.label)}</Menu.Item>
      {/each}
    </Menu.Content>
  </Menu.Root>
{/if}
{/snippet}

{#if children}
  <ContextMenu.Root>
    <ContextMenu.Trigger class="block min-w-0">
      {@render children(trigger)}
    </ContextMenu.Trigger>
    <ContextMenu.Content>
      {#each items as item (item.label)}
        <ContextMenu.Item onSelect={() => mobile && item.label === 'botTopics.locate' ? stack?.back(item.run) : item.run()}><item.icon />{$t(item.label)}</ContextMenu.Item>
      {/each}
    </ContextMenu.Content>
  </ContextMenu.Root>
{:else}
  {@render trigger()}
{/if}
