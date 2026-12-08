<script lang="ts">
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import { Button } from '$lib/components/ui/button'
  import { t } from '$lib/i18n'
  import BotCreateTopicDialog from './BotCreateTopicDialog.svelte'

  let { botId, label = false, onopen }: { botId: string; label?: boolean; onopen: (id: string) => void } = $props()
  let creating = $state(false)
</script>

<Button variant={label ? 'outline' : 'ghost'} size={label ? 'sm' : 'icon-sm'}
  aria-label={$t('botTopics.new')} title={$t('botTopics.new')} onclick={() => creating = true}>
  <PlusIcon />{#if label}{$t('botTopics.new')}{/if}
</Button>
{#if creating}
  <BotCreateTopicDialog {botId} onclose={() => creating = false} onopen={id => { creating = false; onopen(id) }}/>
{/if}
