<script lang="ts">
  import ArrowsLeftRightIcon from 'phosphor-svelte/lib/ArrowsLeftRightIcon'
  import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon'
  import CaretUpIcon from 'phosphor-svelte/lib/CaretUpIcon'
  import { t } from '$lib/i18n'
  import { buttonVariants } from '$lib/components/ui/button'
  import { MessageResponse } from '$lib/components/ai-elements/message'
  import MessageTime from '$lib/components/MessageTime.svelte'
  import type { Bot } from '../../api/types'
  import BotAvatar from './BotAvatar.svelte'
  import type { PeerExchange } from './peerExchanges'

  type Identity = Pick<Bot, 'name' | 'avatar_shape' | 'avatar_color'>
  let { exchange, bot, peer, inTopic = false, mobile = false }: {
    exchange: PeerExchange; bot: Identity | null; peer?: Identity; inTopic?: boolean; mobile?: boolean
  } = $props()
  let expanded = $state(false)
  const messages = $derived(exchange.messages)
  const first = $derived(messages[0])
  const topic = $derived(first.from_topic_id ?? first.to_topic_id)
  const topicLabel = $derived('#' + (first.from_topic_title ?? first.to_topic_title ?? topic))
  const sameDirection = $derived(messages.every(message => message.from_topic_id === first.from_topic_id))
  const [beforePeer, afterPeer] = $derived($t('bots.peerExchange', { count: messages.length, peer: '{peer}' }).split('{peer}'))
</script>

{#snippet identity(person: Identity | null | undefined, id: string)}
  <span class="inline-flex min-w-0 max-w-full items-center gap-1.5">
    <BotAvatar shape={person?.avatar_shape ?? 'classic'} color={person?.avatar_color ?? 'blue'} class="size-4 shrink-0" />
    <span class="truncate font-medium text-foreground">{person?.name ?? id}</span>
  </span>
{/snippet}

{#snippet direction(fromTopic: boolean)}
  {#if inTopic}
    {@const [before, after] = $t(fromTopic ? 'bots.toMain' : 'bots.fromMain', { bot: '{bot}' }).split('{bot}')}
    <span class="inline-flex min-w-0 max-w-full items-center gap-1">
      {#if before}<span>{before}</span>{/if}
      {@render identity(bot, first.from_bot_id)}
      {#if after}<span>{after}</span>{/if}
    </span>
  {:else}
    {$t(fromTopic ? 'bots.fromTopic' : 'bots.toTopic', { topic: topicLabel })}
  {/if}
{/snippet}

<div class="flex flex-col items-center gap-2">
  <button type="button" aria-expanded={expanded} onclick={() => expanded = !expanded}
    class={['group flex max-w-full flex-wrap items-center justify-center gap-x-2 rounded-action text-center text-xs text-muted-foreground focus-visible:ring-2 focus-visible:ring-ring', mobile && 'min-h-11']}>
    <ArrowsLeftRightIcon class="size-4 shrink-0" />
    <span class="inline-flex max-w-full flex-wrap items-center justify-center gap-x-1">
      {#if topic && sameDirection}
        {@render direction(!!first.from_topic_id)} · {messages.length}
      {:else if topic}
        {beforePeer}
        {#if inTopic}{@render identity(bot, first.from_bot_id)}{:else}<strong>{topicLabel}</strong>{/if}
        {afterPeer}
      {:else}
        {beforePeer}{@render identity(peer, exchange.peerId)}{afterPeer}
      {/if}
    </span>
    <span class="inline-flex items-center gap-1">
      <MessageTime value={messages[0].created_at} class="px-0" />
      {#if messages.length > 1}– <MessageTime value={messages[messages.length - 1].created_at} class="px-0" />{/if}
    </span>
    <span class={buttonVariants({ variant: 'ghost', size: 'xs', class: 'text-primary group-hover:bg-muted group-aria-expanded:bg-muted' })}>
      {#if expanded}{$t('bots.hideExchange')}<CaretUpIcon class="size-3" />
      {:else}{$t('bots.showExchange')}<CaretDownIcon class="size-3" />{/if}
    </span>
  </button>
  {#if expanded}
    <div class="w-full max-w-[84%] space-y-3 rounded-panel bg-muted/50 px-4 py-3">
      {#each messages as message (message.id)}
        <article data-peer-message={message.id} class="space-y-0.5">
          <header class="flex items-center gap-1.5 text-xs leading-5">
            {#if topic}
              <span class="font-medium">{@render direction(!!message.from_topic_id)}</span>
            {:else}
              {@render identity(message.from_bot_id === exchange.peerId ? peer : bot, message.from_bot_id)}
            {/if}
            <MessageTime value={message.created_at} class="shrink-0 px-0 text-muted-foreground" />
          </header>
          <div class="pl-[22px]">
            <MessageResponse content={message.content} markdown variant="context"
              class="size-auto text-[length:var(--text-13)] leading-[1.7] text-foreground/80 [overflow-wrap:anywhere] [&_p]:my-1.5 [&_code]:bg-background [&_code]:text-foreground dark:[&_code]:bg-surface [&_[data-code-block]]:bg-background dark:[&_[data-code-block]]:bg-surface" />
          </div>
        </article>
      {/each}
    </div>
  {/if}
</div>
