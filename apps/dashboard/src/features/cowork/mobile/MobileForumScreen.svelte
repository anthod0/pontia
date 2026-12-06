<script lang="ts">
  import { onMount } from 'svelte'
  import { t } from '$lib/i18n'
  import TopicFilter from '../TopicFilter.svelte'
  import { Button } from '$lib/components/ui/button'
  import MessageTime from '$lib/components/MessageTime.svelte'
  import { errorAlert, emptyState, loadingState } from '../CoworkPresentation.svelte'
  import { useCowork } from '../context'
  import type { createTeamSession } from '../teamSession.svelte'
  import type { ChannelSummary, Team, TopicStatus, TopicSummary } from '../types'

  let { team, channel, session, openTopic, openNew }: {
    team: Team
    channel: ChannelSummary
    session: ReturnType<typeof createTeamSession>
    openTopic: (topic: TopicSummary) => void
    openNew: () => void
  } = $props()
  const { api } = useCowork()
  let topics = $state.raw<TopicSummary[]>([])
  let status = $state<TopicStatus>('open')
  let cursor = $state<string | null>(null)
  let loading = $state(true)
  let error = $state('')
  let controller: AbortController
  async function load(more = false) {
    controller?.abort()
    controller = new AbortController()
    const { signal } = controller
    loading = true
    error = ''
    try {
      const rows = more ? [...topics] : []
      let next = more ? cursor : null
      do {
        const page = await api.topics(team.id, channel.id, signal, next ?? undefined, status)
        rows.push(...page.topics)
        next = page.next_cursor
      } while (next && rows.length < topics.length && !signal.aborted)
      if (!signal.aborted) {
        topics = rows
        cursor = next
      }
    } catch (cause) {
      if (!signal.aborted) error = String(cause)
    } finally {
      if (!signal.aborted) loading = false
    }
  }
  onMount(() => {
    void load()
    const stop = session.subscribe(channel.id, () => void load())
    return () => { controller.abort(); stop() }
  })
</script>

<TopicFilter {status} select={next => { status = next; topics = []; cursor = null; void load() }} />
<Button class="my-2 min-h-11" onclick={openNew}>New topic</Button>
{#if error}{@render errorAlert(error, () => load())}{/if}
{#each topics as topic (topic.id)}
  <button class="grid min-h-11 w-full grid-cols-[1fr_auto] items-center gap-x-2 border-b py-2 text-left" onclick={() => openTopic(topic)}>
    <strong class="truncate">{topic.name}</strong>
    <MessageTime value={topic.last_message_at} class="text-xs text-muted-foreground" />
    {#if topic.latest_reply}<small class="col-span-2 truncate">{topic.latest_reply.body || 'Attachment'}</small>{/if}
  </button>
{:else}{#if loading}{@render loadingState('Loading topics…')}
{:else if !error}{@render emptyState($t(status === 'open' ? 'cowork.noOpenTopics' : 'cowork.noClosedTopics'))}{/if}{/each}
{#if cursor}<Button variant="ghost" disabled={loading} onclick={() => load(true)}>Load more topics</Button>{/if}
