<script lang="ts">
  import type { Snippet } from 'svelte'
  import * as ContextMenu from '$lib/components/ui/context-menu'
  import * as Menu from '$lib/components/ui/dropdown-menu'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import DotsThreeVerticalIcon from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import { Button } from '$lib/components/ui/button'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { t, type MessageKey } from '$lib/i18n'
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  import PencilSimpleIcon from 'phosphor-svelte/lib/PencilSimpleIcon'
  import ChatCircleIcon from 'phosphor-svelte/lib/ChatCircleIcon'
  import LinkIcon from 'phosphor-svelte/lib/LinkIcon'
  import ArchiveIcon from 'phosphor-svelte/lib/ArchiveIcon'
  import CrosshairIcon from 'phosphor-svelte/lib/CrosshairIcon'
  import type { BotChatController } from '../../features/bots/botChat.svelte'
  import type { BotTopicSummary } from '../../api/types'
  let {
    chat,
    topic,
    children,
    capsuleTrigger,
    readonly = false,
    onopen,
    sidebar = false,
    mobile = false,
  }: {
    readonly?: boolean
    onopen?: () => void
    capsuleTrigger?: Snippet
    children?: Snippet<[Snippet]>
    chat: Pick<BotChatController, 'jumpTo' | 'updateTopic' | 'rename' | 'copyTopicLink'>
    topic: BotTopicSummary
    mobile?: boolean
    sidebar?: boolean
  } = $props()
  let contextOpen = $state(false)
  const stack = useMobileStack()
  const items = $derived<Array<{ icon: typeof LinkIcon; label: MessageKey; run: () => unknown }>>([
    ...(onopen ? [{ icon: ChatCircleIcon, label: 'botTopics.open' as const, run: onopen }] : []),
    ...(topic.root_message_id
      ? [{ icon: CrosshairIcon, label: 'botTopics.locate' as const, run: () => chat.jumpTo(topic.root_message_id!) }]
      : []),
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
  const visible = $derived(
    readonly
      ? items.filter(
          (item) =>
            item.label === 'botTopics.copy' || item.label === 'botTopics.open' || item.label === 'botTopics.locate',
        )
      : items,
  )
</script>

{#snippet mobileItems()}
  {#each visible as item (item.label)}<button class="mobile-row [&>svg]:size-5" onclick={() => stack?.back(item.run)}>
      <item.icon /><span class="truncate">{$t(item.label)}</span>
    </button>{/each}
{/snippet}
{#snippet trigger()}
  {#if !children && mobile}
    {@render mobileItems()}
  {:else}
    <Menu.Root>
      {#if capsuleTrigger}
        {@render capsuleTrigger()}
      {:else if sidebar}
        <Sidebar.MenuAction
          class="opacity-0 peer-data-active/menu-button:text-sidebar-accent-foreground group-hover/topic:opacity-100 group-has-[:focus-visible]/topic:opacity-100 aria-expanded:opacity-100 touch-target:opacity-100 touch-target:top-0 touch-target:right-0 touch-target:size-11 touch-target:after:hidden"
          aria-label={$t('chat.actions')}
          title={$t('chat.actions')}
        >
          {#snippet child({ props })}
            <Menu.Trigger {...props}><DotsThreeVerticalIcon /></Menu.Trigger>
          {/snippet}
        </Sidebar.MenuAction>
      {:else}
        <Menu.Trigger>
          {#snippet child({ props })}
            <Button {...props} variant="ghost" size="icon-xs" aria-label={$t('chat.actions')}>
              <DotsThreeVerticalIcon />
            </Button>
          {/snippet}
        </Menu.Trigger>
      {/if}
      <Menu.Content align={capsuleTrigger ? 'start' : 'end'} class="w-max min-w-40">
        {#each visible as item, i (item.label)}
          {#if capsuleTrigger && i === visible.length - 1}<Menu.Separator />{/if}
          <Menu.Item onSelect={item.run}><item.icon /><span class="truncate">{$t(item.label)}</span></Menu.Item>
        {/each}
      </Menu.Content>
    </Menu.Root>
  {/if}
{/snippet}

{#if children}
  <ContextMenu.Root bind:open={contextOpen}>
    <ContextMenu.Trigger
      class="block min-w-0"
      ontouchend={(event) => {
        if (mobile && contextOpen) event.preventDefault()
      }}
    >
      {@render children(trigger)}
    </ContextMenu.Trigger>
    <ContextMenu.Content class="w-max max-w-(--bits-context-menu-content-available-width)">
      {#each visible as item (item.label)}
        <ContextMenu.Item
          onSelect={() => (mobile && item.label === 'botTopics.locate' ? stack?.back(item.run) : item.run())}
        >
          <item.icon /><span class="truncate">{$t(item.label)}</span>
        </ContextMenu.Item>
      {/each}
    </ContextMenu.Content>
  </ContextMenu.Root>
{:else}
  {@render trigger()}
{/if}
