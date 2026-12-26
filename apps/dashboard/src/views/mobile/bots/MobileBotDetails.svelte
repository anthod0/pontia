<script lang="ts">
  import type { BotDetailsProps } from '../../../components/bots/BotDetails.svelte'
  import BotAvatar from '../../../components/bots/BotAvatar.svelte'
  import BotTopicRows from '../../../components/bots/BotTopicRows.svelte'

  let { bot, profile, actions, editor, configuration, automation, management }: BotDetailsProps = $props()
</script>

<section class="divide-y text-sm">
  <header class="py-4">
    <div class="flex items-start gap-3">
      <BotAvatar shape={bot.avatar_shape} color={bot.avatar_color} class="size-11" />
      <div class="min-w-0 flex-1">{@render profile()}</div>
    </div>
    <div class="mt-4 flex items-center gap-2 [&>button]:h-10 [&>button:not([aria-haspopup])]:flex-1">{@render actions()}</div>
  </header>
  {#if editor}<section class="py-4">{@render editor()}</section>{/if}
  <section class="py-4"><BotTopicRows {bot} /></section>
  {#if !editor}<section class="py-4">{@render configuration()}</section>{/if}
  <section class="py-4">{@render automation()}</section>
  <section class="py-4">{@render management()}</section>
</section>
