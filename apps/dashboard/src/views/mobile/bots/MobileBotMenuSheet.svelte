<script lang="ts">
  import BotTopicActions from '../../../components/bots/BotTopicActions.svelte'
  import {Switch} from "$lib/components/ui/switch"
  import ListChecksIcon from 'phosphor-svelte/lib/ListChecksIcon'
  import MagnifyingGlassIcon from 'phosphor-svelte/lib/MagnifyingGlassIcon'
  import FileTextIcon from 'phosphor-svelte/lib/FileTextIcon'
  import GitBranchIcon from 'phosphor-svelte/lib/GitBranchIcon'
  import FlowArrowIcon from 'phosphor-svelte/lib/FlowArrowIcon'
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
  import MobileBotSheet from './MobileBotSheet.svelte'
  let {
    bot,
    open = $bindable(false),
    onselect,
    chat,

    onsaved,
  }: {
    bot: Bot
    open: boolean
    chat?: import("../../../features/bots/botChat.svelte").BotChatController
    onselect?: (tab: 'todos' | 'search' | 'files' | 'git' | 'workflows') => void
    onsaved?: () => void
  } = $props()
  const device = useDeviceRuntime()
  const stack = useMobileStack()!
  let deleting = $state(false)
  async function reload() {
    try {
      await device.api.reloadBot(bot.bot_id)
      toast.success($t('bots.reloadReady'))
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error), { duration: 6000 })
    }
  }
</script>

{#snippet edit()}<BotSettingsForm {bot} oncancel={() => stack.back()} onsaved={() => stack.back(onsaved)} />
  <button class="mobile-row text-destructive" onclick={() => stack.back(() => (deleting = true))}>{$t('bots.delete')}</button>{/snippet}
<MobileBotSheet bind:open title={bot.name}>
  <p class="flex items-center gap-2 pb-3 text-muted-foreground">
    <BotAvatar shape={bot.avatar_shape} color={bot.avatar_color} class="size-9" />{bot.client_key} · {bot.model}
  </p>
  {#if chat?.detail.topic}<BotTopicActions {chat} topic={chat.detail.topic} detail mobile/>{:else if chat?.view.mode==='stream'}
    <label class="mobile-row justify-between"><span>{$t('botTopics.hide')}<small class="block text-muted-foreground">{$t('botTopics.filterHint')}</small></span><Switch checked={chat.timeline.hideTopicReplies} onCheckedChange={chat.toggleFilter}/></label>
  {/if}
  {#if onselect}
    <MobileDeviceMenuItems />
    {#each [
      ['todos', 'bots.todos', ListChecksIcon],
      ['search', 'bots.search', MagnifyingGlassIcon],
      ['files', 'files.title', FileTextIcon],
      ['git', 'git.title', GitBranchIcon],
      ['workflows', 'workflows.title', FlowArrowIcon],
    ] as const as [key, label, Icon]}
      <button class="mobile-row" onclick={() => stack.back(() => onselect?.(key))}>
        <Icon class="size-5 shrink-0" />{$t(label)}
      </button>
    {/each}
  {/if}
  <BotActionItems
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
