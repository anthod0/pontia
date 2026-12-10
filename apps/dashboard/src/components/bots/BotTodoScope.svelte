<script lang="ts">
  import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import { t } from '$lib/i18n'

  let { topicId, topicTitle, controlsWidth, scope = $bindable() }: {
    topicId: string
    topicTitle?: string
    controlsWidth: number
    scope: string | null
  } = $props()
</script>

<DropdownMenu.Root>
  <DropdownMenu.Trigger class="ml-auto flex shrink-0 items-center gap-1 rounded-item px-2 py-1 text-xs text-muted-foreground hover:bg-muted">
    # {$t(scope ? 'botTopics.scope' : 'common.all')} <CaretDownIcon />
  </DropdownMenu.Trigger>
  <DropdownMenu.Content align="end" class="w-64 min-w-0" style={`max-width: ${controlsWidth}px`}>
    <DropdownMenu.RadioGroup value={scope ? 'topic' : 'all'} onValueChange={value => scope = value === 'topic' ? topicId : null}>
      <DropdownMenu.RadioItem value="topic"><span class="min-w-0">{$t('botTopics.scope')}{#if topicTitle}<small class="block truncate text-muted-foreground"># {topicTitle}</small>{/if}</span></DropdownMenu.RadioItem>
      <DropdownMenu.RadioItem value="all"><span class="min-w-0">{$t('common.all')}<small class="block truncate text-muted-foreground">{$t('bots.allMessagesHint')}</small></span></DropdownMenu.RadioItem>
    </DropdownMenu.RadioGroup>
  </DropdownMenu.Content>
</DropdownMenu.Root>
