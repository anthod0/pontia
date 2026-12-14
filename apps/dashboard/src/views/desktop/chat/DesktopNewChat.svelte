<script lang="ts">
  import type { Snippet } from 'svelte'
  import type { NewChatController } from '../../../features/chat/newChat.svelte'
  import NewChatLayout from '../../../components/chat/NewChatLayout.svelte'
  import NewChatPanel from '../../../components/chat/NewChatPanel.svelte'
  let { chat, deviceSelector }: { chat: NewChatController; deviceSelector?: Snippet<[boolean]> } = $props()
  const chatDraft = $derived(chat.chatDraft)
</script>

<NewChatLayout>
  <NewChatPanel
    bind:prompt={$chatDraft}
    bind:workspaceId={chat.workspaceId}
    bind:reasoningEffort={chat.reasoningEffort}
    bind:yolo={chat.yolo}
    bind:model={chat.model}
    bind:creationOptionId={chat.creationOptionId}
    creating={chat.creating}
    {deviceSelector}
    canCreate={chat.canCreate}
    autofocus={chat.autofocus}
    workspaces={chat.workspaces}
    workspacesLoading={chat.workspacesLoading}
    selectedWorkspace={chat.selectedWorkspace}
    creationOptions={chat.creationOptions}
    placement="bottom"
    onStartChat={(text) => chat.startChat(text)}
  />
</NewChatLayout>
