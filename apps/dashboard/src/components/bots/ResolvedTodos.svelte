<script lang="ts">
  import type { Snippet } from 'svelte'
  import { currentLocale, t } from '$lib/i18n'
  import type { Bot, BotMessage } from '../../api/types'

  let { groups, row }: {
    groups: { bot: Bot; items: BotMessage[] }[]
    row: Snippet<[Bot, BotMessage]>
  } = $props()

  const rows = $derived(groups.flatMap(({ bot, items }) => items.flatMap(item =>
    item.todo?.state === 'done' ? [{ bot, item, date: new Date(item.todo.at) }] : []
  )).sort((a, b) => b.date.getTime() - a.date.getTime()))
  const days = $derived.by(() => {
    const days = new Map<string, typeof rows>()
    for (const row of rows) {
      const day = row.date.toDateString()
      const group = days.get(day)
      if (group) group.push(row)
      else days.set(day, [row])
    }
    return days
  })
  function dayLabel(date: Date, locale: string) {
    const today = new Date()
    if (date.toDateString() === today.toDateString()) return $t('bots.today')
    const yesterday = new Date(today)
    yesterday.setDate(today.getDate() - 1)
    if (date.toDateString() === yesterday.toDateString()) return $t('bots.yesterday')
    return date.toLocaleDateString(locale, { year: 'numeric', month: 'short', day: 'numeric' })
  }
</script>

{#each days as [day, entries] (day)}
  <section class="mb-4">
    <h3 class="px-1 py-1.5 text-xs font-medium text-muted-foreground">{dayLabel(entries[0].date, $currentLocale)}</h3>
    {#each entries as {bot, item} (bot.bot_id + ':' + item.id)}
      {@render row(bot, item)}
    {/each}
  </section>
{/each}
