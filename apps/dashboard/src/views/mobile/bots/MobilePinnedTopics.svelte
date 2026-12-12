<script lang="ts">
  import { topicDotClass } from '../../../components/bots/topicDot'
  import { t } from '$lib/i18n'
  import type { BotTopicSummary } from '../../../api/types'
  import TopicActivity from '../../../components/bots/TopicActivity.svelte'

  let { topics, current, onselect }: {
    topics: BotTopicSummary[]
    current: string | null
    onselect: (id: string) => void
  } = $props()

  let strip = $state<HTMLElement>()
  const selected = $derived(topics.findIndex(topic => topic.id === current))
  $effect(() => {
    if (selected >= 0) strip?.children[selected]?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  })
</script>

{#if topics.length}
  <nav bind:this={strip} aria-label={$t('botTopics.pinned')}
    class="no-scrollbar pointer-events-auto -mx-4 flex scroll-px-4 gap-1.5 overflow-x-auto overscroll-x-contain px-4 pt-1 pb-1.5 mask-x-from-[calc(100%-1rem)] motion-safe:scroll-smooth">
    {#each topics as topic (topic.id)}
      {@const active = topic.id === current}
      <button
        class="flex max-w-48 shrink-0 items-center"
        aria-current={active ? 'page' : undefined}
        onclick={() => onselect(topic.id)}
      >
        <span class={['flex h-7 min-w-0 items-center gap-1 rounded-item px-2.5 text-13',
          active ? 'bg-primary/15 font-semibold text-primary' : 'bg-muted text-heading']}>
          <span class={active ? undefined : 'text-muted-foreground'}>#</span>
          <span class="truncate">{topic.title}</span>
          {#if topic.work_status.kind !== 'idle'}
            <span class="flex text-busy"><TopicActivity {topic} /></span>
          {:else if topic.open_todo_count > 0}
            <span role="img" aria-label={$t('botTopics.todos', { n: topic.open_todo_count })} class="{topicDotClass} bg-primary"></span>
          {/if}
        </span>
      </button>
    {/each}
  </nav>
{/if}
