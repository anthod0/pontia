<script lang="ts">
  import { untrack, type Snippet } from 'svelte'
  import { createQuery } from '@tanstack/svelte-query'
  import ChatCircleIcon from 'phosphor-svelte/lib/ChatCircleIcon'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import { t, currentLocale } from '$lib/i18n'
  import { formatRelativeTime } from '$lib/format'
  import { Button } from '$lib/components/ui/button'
  import type { Bot } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import { botSummaryOptions } from '../../features/bots/botDirectory.svelte'
  import { managementTopics } from '../../features/bots/managementTopics.svelte'
  import { openBotView } from '../../features/bots/topicRoute'
  import BotAvatar from './BotAvatar.svelte'
  import BotClientSummary from './BotClientSummary.svelte'
  let { bot, menu, details, restore }: { bot: Bot; menu: Snippet<[Bot]>; details: () => void; restore: () => void } =
    $props()
  const device = useDeviceRuntime()
  const id = untrack(() => bot.bot_id)
  const active = managementTopics(device, id, 'open')
  const archived = managementTopics(device, id, 'archived')
  const count = $derived(active.rows.length + archived.rows.length)
  const summary = createQuery(
    () => botSummaryOptions(device, id),
    () => device.queryClient,
  )
  const latest = $derived(
    [
      summary.data?.latest?.created_at ?? '',
      ...active.rows.map((t) => t.last_activity_at),
      ...archived.rows.map((t) => t.last_activity_at),
    ]
      .sort()
      .at(-1),
  )
</script>

<div
  class="group relative flex min-h-[72px] flex-wrap items-center gap-2 px-3 py-3 text-13 hover:bg-muted/50 md:gap-4 md:px-4"
>
  <button class="flex min-w-0 flex-1 items-center gap-3 text-left after:absolute after:inset-0" onclick={details}>
    <BotAvatar
      shape={bot.avatar_shape}
      color={bot.avatar_color}
      class={bot.archived_at ? 'size-9 grayscale' : 'size-9'}
    />
    <span class="min-w-0 flex-1">
      <span class="block truncate text-sm font-medium text-heading">{bot.name}</span>
      {#if bot.description}<span class="block truncate text-muted-foreground">{bot.description}</span>{/if}
    </span>
  </button>
  <div class="pointer-events-none min-w-0 max-lg:order-last max-lg:w-full max-lg:pl-12 lg:w-[27%]">
    <BotClientSummary {bot} />
  </div>
  <span class="pointer-events-none text-xs max-sm:order-last max-sm:ml-12 sm:w-20">
    {#if active.query.data && archived.query.data}{count
        ? $t('bots.allTopics', { n: count })
        : $t('bots.emptyTopics')}{:else}—{/if}
  </span>
  <span class="pointer-events-none text-xs text-muted-foreground max-md:order-last md:w-28">
    {#if bot.archived_at}{$t('bots.archivedOn', {
        date: new Date(bot.archived_at).toLocaleDateString($currentLocale, { month: 'short', day: 'numeric' }),
      })}
    {:else if latest}{formatRelativeTime(latest, $currentLocale)}{/if}
  </span>
  <div class="relative flex items-center gap-1">
    {#if bot.archived_at}
      <Button size="xs" variant="ghost" onclick={restore}>{$t('bots.unarchive')}</Button>
    {:else}
      <Button size="xs" variant="ghost" class="group-hover:border-border" onclick={() => openBotView(id)}>
        <ChatCircleIcon />{$t('bots.chat')}
      </Button>
    {/if}
    {@render menu(bot)}
  </div>
  <CaretRightIcon class="pointer-events-none size-3.5 text-muted-foreground" />
</div>
