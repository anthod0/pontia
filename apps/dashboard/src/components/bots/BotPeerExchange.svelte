<script lang="ts">
  import ArrowsLeftRightIcon from 'phosphor-svelte/lib/ArrowsLeftRightIcon'
  import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon'
  import CaretUpIcon from 'phosphor-svelte/lib/CaretUpIcon'
  import { t } from '$lib/i18n'
  import { Button, buttonVariants } from '$lib/components/ui/button'
  import { MessageResponse } from '$lib/components/ai-elements/message'
  import type { Bot, BotPeerMessage } from '../../api/types'
  import BotAvatar from './BotAvatar.svelte'
  import type { PeerExchange } from './botFeedRows'

  type Identity = Pick<Bot, 'bot_id' | 'name' | 'avatar_shape' | 'avatar_color'>
  let { exchange, botId, topicId = null, bots = [], mobile = false }: {
    exchange: PeerExchange; botId: string; topicId?: string | null; bots?: Identity[]; mobile?: boolean
  } = $props()
  let expanded = $state(false)
  let toggle = $state<HTMLButtonElement>()
  const messages = $derived(exchange.messages)
  const first = $derived(messages[0])
  const localFrom = $derived(first.from_bot_id === botId && first.from_topic_id === topicId)
  const localTo = $derived(first.to_bot_id === botId && first.to_topic_id === topicId)
  const hasTopic = $derived(first.from_topic_id !== null || first.to_topic_id !== null)
  const sameDirection = $derived(messages.every(message => message.from_bot_id === first.from_bot_id && message.from_topic_id === first.from_topic_id))
  const [beforePeer, afterPeer] = $derived($t('bots.peerExchange', { count: messages.length, peer: '{peer}' }).split('{peer}'))
</script>

{#snippet identity(message: BotPeerMessage, from: boolean)}
  {@const id = from ? message.from_bot_id : message.to_bot_id}
  {@const person = bots.find(bot => bot.bot_id === id)}
  {@const topic = from ? message.from_topic_title ?? message.from_topic_id : message.to_topic_title ?? message.to_topic_id}
  <span class="inline-flex min-w-0 max-w-full items-center gap-1.5">
    <BotAvatar shape={person?.avatar_shape ?? 'classic'} color={person?.avatar_color ?? 'blue'} class="size-4 shrink-0" />
    <span class="truncate font-medium text-foreground">{person?.name ?? id}</span>
    {#if topic}<span class="truncate font-medium text-foreground">#{topic}</span>{/if}
  </span>
{/snippet}

{#snippet direction(outgoing: boolean)}
  {@const [before, after] = $t(outgoing ? 'bots.exchangeTo' : 'bots.exchangeFrom', { bot: '{bot}' }).split('{bot}')}
  <span class="inline-flex min-w-0 max-w-full items-center gap-1">
    {#if before}<span>{before}</span>{/if}
    {@render identity(first, localTo)}
    {#if after}<span>{after}</span>{/if}
  </span>
{/snippet}

<div class="flex flex-col items-center gap-2">
  <button bind:this={toggle} type="button" aria-expanded={expanded} onclick={() => expanded = !expanded}
    class={['group flex max-w-full flex-wrap items-center justify-center gap-x-2 rounded-action text-center text-xs text-muted-foreground focus-visible:ring-2 focus-visible:ring-ring', mobile && 'min-h-11']}>
    <ArrowsLeftRightIcon class="size-4 shrink-0" />
    <span class="inline-flex max-w-full flex-wrap items-center justify-center gap-x-1">
      {#if !localFrom && !localTo}
        {@render identity(first, true)} ↔ {@render identity(first, false)} · {messages.length}
      {:else if hasTopic && sameDirection}
        {@render direction(localFrom)} · {messages.length}
      {:else}
        {beforePeer}{@render identity(first, localTo)}{afterPeer}
      {/if}
    </span>
    {#if messages.some(message => message.delivery_status === 'failed')}
      <span class="text-destructive">{$t('bots.sendFailed')}</span>
    {/if}
    <span class={buttonVariants({ variant: 'ghost', size: 'xs', class: 'text-primary group-hover:bg-muted group-aria-expanded:bg-muted' })}>
      {#if expanded}{$t('bots.hideExchange')}<CaretUpIcon class="size-3" />
      {:else}{$t('bots.showExchange')}<CaretDownIcon class="size-3" />{/if}
    </span>
  </button>
  {#if expanded}
    <div class="w-full max-w-[84%] space-y-3 rounded-panel bg-muted/50 px-4 py-3">
      {#each messages as message (message.id)}
        <article data-peer-message={message.id} class="space-y-0.5">
          <header class="flex items-center text-xs leading-5">
            {@render identity(message, true)}

          </header>
          <div class="pl-[22px]">
            <MessageResponse content={message.content} markdown variant="context"
              class="size-auto text-[length:var(--text-13)] leading-[1.7] text-foreground/80 [overflow-wrap:anywhere] [&_p]:my-1.5 [&_code]:bg-background [&_code]:text-foreground dark:[&_code]:bg-surface [&_[data-code-block]]:bg-background dark:[&_[data-code-block]]:bg-surface" />
            {#if message.delivery_status === 'failed'}
              <p class="break-words text-xs text-destructive">{message.failure?.summary ?? $t('bots.sendFailed')}</p>
            {/if}
          </div>
        </article>
      {/each}
      <footer class="flex justify-center">
        <!-- Focus returns to the header toggle so collapsing a long transcript lands where it started. -->
        <Button variant="ghost" size="xs" class={['text-muted-foreground hover:bg-background dark:hover:bg-surface', mobile && 'h-11 px-4']}
          onclick={() => { expanded = false; toggle?.focus() }}>
          {$t('bots.hideExchange')}<CaretUpIcon class="size-3" />
        </Button>
      </footer>
    </div>
  {/if}
</div>
