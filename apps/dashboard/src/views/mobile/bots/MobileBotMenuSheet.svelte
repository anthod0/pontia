<script lang="ts">
  import { isAbortError } from '../../../api/errors'
  import ChatTeardropDotsIcon from 'phosphor-svelte/lib/ChatTeardropDotsIcon'
  import MagnifyingGlassIcon from 'phosphor-svelte/lib/MagnifyingGlassIcon'
  import ShapesIcon from 'phosphor-svelte/lib/ShapesIcon'
  import GitBranchIcon from 'phosphor-svelte/lib/GitBranchIcon'
  import ArrowsClockwiseIcon from 'phosphor-svelte/lib/ArrowsClockwiseIcon'
  import MobileDeviceMenuItems from '../../../shell/mobile/MobileDeviceMenuItems.svelte'
  import type { Bot } from '../../../api/types'
  import { useDeviceRuntime } from '../../../device/context'
  import { t } from '$lib/i18n'
  import { toast } from 'svelte-sonner'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import BotSettingsForm from '../../../components/bots/BotSettingsForm.svelte'
  import BotDeleteDialog from '../../../components/bots/BotDeleteDialog.svelte'
  import BotAvatar from '../../../components/bots/BotAvatar.svelte'
  import BotActionItems from '../../../components/bots/BotActionItems.svelte'
  import AutomationSummary from '../../../features/automation/AutomationSummary.svelte'
  import MobileBotSheet from './MobileBotSheet.svelte'
  let {
    bot,
    topicId = null,
    count = 0,
    open = $bindable(false),
    onselect,

    onsaved,
  }: {
    topicId?: string | null
    count?: number
    bot: Bot
    open: boolean
    onselect?: (tab: 'todos' | 'search' | 'files' | 'git' | 'automation') => void
    onsaved?: () => void
  } = $props()
  import { navigate } from '$lib/navigation'
  const device = useDeviceRuntime()
  const stack = useMobileStack()!
  let deleting = $state(false)
  async function reload() {
    try {
      await device.api.reloadBot(bot.bot_id)
      toast.success($t('bots.reloadReady'))
    } catch (error) {
      if (!isAbortError(error)) toast.error(error instanceof Error ? error.message : String(error), { duration: 6000 })
    }
  }
</script>

{#snippet edit()}
  <BotSettingsForm {bot} oncancel={() => stack.back()} onsaved={() => stack.back(onsaved)}>
    {#snippet additionalSettings()}
      <button type="button" class="mobile-row text-destructive" onclick={() => stack.back(() => (deleting = true))}>{$t('bots.delete')}</button>
    {/snippet}
  </BotSettingsForm>
{/snippet}
<MobileBotSheet bind:open title={bot.name}>
  <p class="flex items-center gap-2 pb-3 text-muted-foreground">
    <BotAvatar shape={bot.avatar_shape} color={bot.avatar_color} class="size-9" />{bot.client_key} · {bot.model}
  </p>
  {#if onselect}
    <MobileDeviceMenuItems />
    {#each [
      ['todos', 'bots.messagesPanel', ChatTeardropDotsIcon],
      ['search', 'bots.search', MagnifyingGlassIcon],
      ['files', 'files.title', ShapesIcon],
      ['git', 'git.title', GitBranchIcon],
      ['automation', 'schedule.automation', ArrowsClockwiseIcon],
    ] as const as [key, label, Icon]}
      <button class="mobile-row" onclick={() => stack.back(() => onselect?.(key))}>
        <Icon class="size-5 shrink-0" />{$t(label)}{#if key === 'todos'}<span class="ml-auto text-muted-foreground tabular-nums">{count}</span>{:else if key==='automation' && open}<AutomationSummary botId={bot.bot_id} {topicId}/>{/if}
      </button>
    {/each}
  {/if}
  <BotActionItems
    archived={!!bot.archived_at}
    details={() => stack.back(() => void navigate('/bots/'+encodeURIComponent(bot.bot_id)+'/manage'))}
    edit={() => stack.back(() => stack.open({ content: edit, title: $t('bots.edit'), modal: true }))}
    reload={() => stack.back(reload)}
    remove={() => stack.back(() => (deleting = true))}
  >
    {#snippet item(action, children)}
      <button class:!text-destructive={action.destructive} class="mobile-row [&>svg]:size-5 [&>svg]:shrink-0" disabled={action.disabled} onclick={action.select}>
        {@render children()}
      </button>
    {/snippet}
    {#snippet separator()}<div class="h-px bg-border"></div>{/snippet}
  </BotActionItems>
</MobileBotSheet>
{#if deleting}<BotDeleteDialog {bot} onclose={() => (deleting = false)} ondone={() => (deleting = false)} />{/if}
