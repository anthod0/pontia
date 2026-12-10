<script lang="ts">
  import CountedTabsList from '$lib/components/CountedTabsList.svelte'
  import { t } from '$lib/i18n'
  let { todos, bookmarks, onPopover = false }: { todos?: number; bookmarks?: number; onPopover?: boolean } = $props()
</script>

<CountedTabsList label={$t('bots.messagesPanel')} {onPopover} tabs={[
      { value: 'todo', label: $t('bots.todos'), count: todos },
      { value: 'bookmarks', label: $t('bots.bookmarks'), count: bookmarks },
    ]} />
