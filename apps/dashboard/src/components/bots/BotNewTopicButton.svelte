<script lang="ts">
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import { Button } from '$lib/components/ui/button'
  import { t } from '$lib/i18n'
  import BotCreateTopicDialog from './BotCreateTopicDialog.svelte'

  let { botId, mobile = false, onopen }: { botId: string; mobile?: boolean; onopen: (id: string) => void } = $props()
  let creating = $state(false)
</script>

<Button variant="outline" size="sm" class={mobile ? 'relative h-8 min-h-0! rounded-chip before:absolute before:inset-x-0 before:-inset-y-1.5' : undefined}
  aria-label={$t('botTopics.new')} title={$t('botTopics.new')} onclick={() => creating = true}>
  <PlusIcon />{$t('botTopics.new')}
</Button>
{#if creating}
  <BotCreateTopicDialog {botId} onclose={() => creating = false} onopen={id => { creating = false; onopen(id) }}/>
{/if}
