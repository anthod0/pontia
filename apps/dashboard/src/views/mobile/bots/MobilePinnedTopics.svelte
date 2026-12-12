<script lang="ts">
  import XIcon from 'phosphor-svelte/lib/XIcon'
  import { topicDotClass } from '../../../components/bots/topicDot'
  import { t } from '$lib/i18n'
  import type { BotTopicSummary } from '../../../api/types'
  import TopicActivity from '../../../components/bots/TopicActivity.svelte'

  let { topics, current, onselect }: {
    topics: BotTopicSummary[]
    current?: BotTopicSummary
    onselect: (id?: string) => void
  } = $props()

  let strip = $state<HTMLElement>()
  const chips = $derived(current ? [current, ...topics.filter(topic => topic.id !== current.id)] : topics)
  const currentId = $derived(current?.id)
  $effect(() => {
    if (currentId && strip) strip.scrollLeft = 0
  })
</script>

{#if chips.length}
  <nav bind:this={strip} aria-label={$t('botTopics.topics')}
    class="no-scrollbar pointer-events-auto -mx-4 flex scroll-px-4 gap-1.5 overflow-x-auto overscroll-x-contain px-4 pt-1 pb-1.5 mask-x-from-[calc(100%-1rem)] motion-safe:scroll-smooth">
    {#each chips as topic (topic.id)}
      {@const active = topic.id === currentId}
      <button
        class="flex max-w-48 shrink-0 items-center"
        aria-current={active ? 'page' : undefined}
        title={active ? $t('nav.backToChat') : undefined}
        onclick={() => onselect(active ? undefined : topic.id)}
      >
        <span class={['flex h-7 min-w-0 items-center gap-1 rounded-item px-2.5 text-13',
          active ? 'bg-primary/15 font-semibold text-primary ring-1 ring-inset ring-primary' : 'bg-muted text-heading']}>
          <span class={active ? undefined : 'text-muted-foreground'}>#</span>
          <span class="truncate">{topic.title}</span>
          {#if topic.work_status.kind !== 'idle'}
            <span class="flex text-busy"><TopicActivity {topic} /></span>
          {:else if topic.open_todo_count > 0}
            <span role="img" aria-label={$t('botTopics.todos', { n: topic.open_todo_count })} class="{topicDotClass} bg-primary"></span>
          {/if}
          {#if active}
            <XIcon class="size-3.5 shrink-0" weight="bold" aria-hidden="true" />
            <span class="sr-only">{$t('nav.backToChat')}</span>
          {/if}
        </span>
      </button>
    {/each}
  </nav>
{/if}
