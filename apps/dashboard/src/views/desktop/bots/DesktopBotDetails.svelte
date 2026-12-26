<script lang="ts">
  import CaretLeftIcon from 'phosphor-svelte/lib/CaretLeftIcon'
  import { t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import type { BotDetailsProps } from '../../../components/bots/BotDetails.svelte'
  import BotAvatar from '../../../components/bots/BotAvatar.svelte'
  import BotTopicRows from '../../../components/bots/BotTopicRows.svelte'

  let { bot, profile, actions, editor, configuration, automation, management }: BotDetailsProps = $props()
</script>

<section class="mx-auto max-w-[1080px] text-sm">
  <nav class="mb-5 flex items-center gap-2 text-13">
    <button class="flex items-center gap-1 text-muted-foreground hover:text-heading" onclick={() => navigate('/bots')}>
      <CaretLeftIcon />{$t('bots.title')}
    </button>
    <span class="text-muted-foreground">/</span><span class="truncate">{bot.name}</span>
  </nav>
  <header class="border-b pb-6 flex flex-wrap items-start gap-4">
    <BotAvatar shape={bot.avatar_shape} color={bot.avatar_color} class="size-14" />
    <div class="min-w-0 flex-1 basis-48">
      {@render profile()}
    </div>
    <div class="flex items-center gap-2">{@render actions()}</div>
  </header>
  {#if editor}<section class="border-b py-6">{@render editor()}</section>{/if}
  <div class="grid gap-8 pt-6 lg:grid-cols-[minmax(0,1fr)_300px]">
    <section class="min-w-0"><BotTopicRows {bot} /></section>
    <aside class="min-w-0 divide-y text-13">
      {#if !editor}<section class="pb-5">{@render configuration()}</section>{/if}
      <section class="py-5 first:pt-0">{@render automation()}</section>
      <section class="pt-5">{@render management()}</section>
    </aside>
  </div>
</section>
