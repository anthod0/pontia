<script lang="ts">
  import * as Sidebar from '../../../src/lib/components/ui/sidebar/index.js'
  import AppSidebar from '../../../src/components/layout/AppSidebar.svelte'

  import { provideTopicColumn, TopicColumn } from '../../../src/features/bots/topicColumn.svelte'
  provideTopicColumn(new TopicColumn(() => true, () => true))
  let { scheduleHandle, showSchedule = true }: { scheduleHandle?: string; showSchedule?: boolean } = $props()
</script>

<Sidebar.Provider>
  <AppSidebar {scheduleHandle} {showSchedule} />
</Sidebar.Provider>
