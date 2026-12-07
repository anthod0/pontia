<script lang="ts">
  import * as Menu from '$lib/components/ui/dropdown-menu'
  import { Button } from '$lib/components/ui/button'
  import MobileBotSheet from '../../views/mobile/bots/MobileBotSheet.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { t, type MessageKey } from '$lib/i18n'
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
    detail = false,
    mobile = false,
  }: { chat: BotChatController; topic: BotTopicSummary; detail?: boolean; mobile?: boolean } = $props()
  const stack = useMobileStack()
  let open = $state(false)
  const items = $derived<Array<{ icon: typeof LinkIcon; label: MessageKey; run: () => unknown }>>([
    ...(detail
      ? [{ icon: CrosshairIcon, label: 'botTopics.locate' as const, run: () => chat.jumpTo(topic.root_message_id) }]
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
</script>

{#snippet mobileItems()}
  {#each items as item (item.label)}<button class="mobile-row" onclick={() => stack?.back(item.run)}>
      <item.icon />{$t(item.label)}
    </button>{/each}
{/snippet}
{#if detail && mobile}{@render mobileItems()}
{:else if detail}
  {#each items as item (item.label)}
    <Button variant="ghost" size="sm" class="w-full justify-start whitespace-normal text-left" onclick={item.run}>
      <item.icon />{$t(item.label)}
    </Button>
  {/each}
{:else if mobile}
  <button
    class="grid size-9 place-items-center rounded-chip hover:bg-muted"
    aria-label={$t('chat.actions')}
    onclick={() => (open = true)}
  >
    <DotsThreeIcon size={20} />
  </button>
  <MobileBotSheet bind:open title={topic.title}>{@render mobileItems()}</MobileBotSheet>
{:else}
  <Menu.Root>
    <Menu.Trigger>
      {#snippet child({ props })}<Button {...props} variant="ghost" size="icon-xs" aria-label={$t('chat.actions')}>
          <DotsThreeIcon />
        </Button>{/snippet}
    </Menu.Trigger>
    <Menu.Content align="end">
      {#each items as item (item.label)}<Menu.Item onSelect={item.run}><item.icon />{$t(item.label)}</Menu.Item>{/each}
    </Menu.Content>
  </Menu.Root>
{/if}
