<script lang="ts">
  import TopBar from '../../src/components/layout/TopBar.svelte'
  import { provideTopBarTopic } from '../../src/components/layout/topBarAction'
  import BotChatPage from '../../src/pages/BotChatPage.svelte'

  let { botId }: { botId: string } = $props()
  provideTopBarTopic()
</script>

<TopBar />
<BotChatPage {botId} />
