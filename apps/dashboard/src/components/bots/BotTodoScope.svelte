<script lang="ts">
  import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import { t } from '$lib/i18n'

  let { topicId, topicTitle, botName, scope = $bindable() }: {
    topicId: string
    topicTitle?: string
    botName: string
    scope: string | null
  } = $props()
</script>

<DropdownMenu.Root>
  <DropdownMenu.Trigger class="ml-auto flex shrink-0 items-center gap-1 rounded-item px-2 py-1 text-xs text-muted-foreground hover:bg-muted">
    # {$t(scope ? 'botTopics.scope' : 'common.all')} <CaretDownIcon />
  </DropdownMenu.Trigger>
  <DropdownMenu.Content align="end">
    <DropdownMenu.RadioGroup value={scope ? 'topic' : 'all'} onValueChange={value => scope = value === 'topic' ? topicId : null}>
      <DropdownMenu.RadioItem value="topic"><span>{$t('botTopics.scope')}{#if topicTitle}<small class="block text-muted-foreground"># {topicTitle}</small>{/if}</span></DropdownMenu.RadioItem>
      <DropdownMenu.RadioItem value="all"><span>{$t('common.all')}<small class="block text-muted-foreground">{$t('bots.allMessagesHint', { name: botName })}</small></span></DropdownMenu.RadioItem>
    </DropdownMenu.RadioGroup>
  </DropdownMenu.Content>
</DropdownMenu.Root>
