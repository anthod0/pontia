<script lang="ts">
  import { navigate } from '$lib/navigation'
  import BotCreateTopicDialog from './BotCreateTopicDialog.svelte'

  let { topicBotId = $bindable(), scope }: { topicBotId?: string; scope?: string } = $props()
  function openTopic(botId: string, id: string) {
    topicBotId = undefined
    void navigate('/bots/' + encodeURIComponent(botId), { topic: id }, { scope, preserveSidePanel: true })
  }
</script>

{#if topicBotId}
  {@const botId = topicBotId}
  <BotCreateTopicDialog {botId} onclose={() => topicBotId = undefined} onopen={id => openTopic(botId, id)} />
{/if}
