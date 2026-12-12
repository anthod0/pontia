<script lang="ts">
  import type { ReplyDraft } from '../../features/chat/replyDraft.svelte'
  import AttachmentTile from './AttachmentTile.svelte'
  import SecretInputDialog from './SecretInputDialog.svelte'

  let { draft }: { draft: ReplyDraft } = $props()
</script>

{#if draft.review.detected}
  <SecretInputDialog open={true} suggestion={draft.review.detected} onConfirm={draft.review.finishReview} onDismiss={() => draft.review.finishReview()} onClose={() => draft.input?.focus()} />
{/if}
{#if draft.secrets.length}
  <ul class="flex gap-2 overflow-x-auto">
    {#each draft.secrets as secret (secret.path)}
      <AttachmentTile name={secret.name} size={0} secret disabled={draft.sending} title={secret.masked_preview} onpreview={() => {}} onremove={() => draft.secrets = draft.secrets.filter(item => item.path !== secret.path)} />
    {/each}
  </ul>
{/if}
