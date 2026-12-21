<script lang="ts">
  import type { Component } from 'svelte'
  import BellSimpleIcon from 'phosphor-svelte/lib/BellSimpleIcon'
  import BotAvatar from '../bots/BotAvatar.svelte'
  import { createBotList } from '../../features/bots/botDirectory.svelte'
  import ClockCountdownIcon from 'phosphor-svelte/lib/ClockCountdownIcon'
  import HandshakeIcon from 'phosphor-svelte/lib/HandshakeIcon'
  import LightningIcon from 'phosphor-svelte/lib/LightningIcon'
  import { dashboardPath } from '$lib/navigation'
  import InfoIcon from 'phosphor-svelte/lib/InfoIcon'
  import MoonStarsIcon from 'phosphor-svelte/lib/MoonStarsIcon'
  import RobotIcon from 'phosphor-svelte/lib/RobotIcon'
  import TreeStructureIcon from 'phosphor-svelte/lib/TreeStructureIcon'
  import UsersThreeIcon from 'phosphor-svelte/lib/UsersThreeIcon'
  import UserIcon from 'phosphor-svelte/lib/UserIcon'
  import { t, type MessageKey } from '$lib/i18n'
  import type { SourceHeader } from '$lib/sourceHeader'
  import { useDeviceRuntime } from '../../device/context'

  let { header }: { header: SourceHeader } = $props()

  const device = useDeviceRuntime()
  const senderBot = $derived(header.type === 'bot' ? header.senderBotId : undefined)
  const bots = createBotList(device, () => !!senderBot)
  const bot = $derived(senderBot ? bots.data?.find((entry) => entry.bot_id === senderBot) : undefined)
  const sources: Record<string, { icon: Component; label: MessageKey }> = {
    cowork: { icon: UsersThreeIcon, label: 'bots.coworkRequest.from' },
    user: { icon: UserIcon, label: 'sourceHeader.you' },
    bot: { icon: RobotIcon, label: 'sourceHeader.bot' },
    helper: { icon: HandshakeIcon, label: 'sourceHeader.helper' },
    system_notification: { icon: BellSimpleIcon, label: 'sourceHeader.system' },
    trigger: { icon: LightningIcon, label: 'sourceHeader.trigger' },
    schedule: { icon: ClockCountdownIcon, label: 'sourceHeader.schedule' },
    dreaming: { icon: MoonStarsIcon, label: 'sourceHeader.dreaming' },
    workflow: { icon: TreeStructureIcon, label: 'sourceHeader.workflow' },
  }
  const source = $derived(Object.hasOwn(sources, header.type) ? sources[header.type] : undefined)
  const Icon = $derived(source?.icon ?? InfoIcon)
  const label = $derived((header.type === 'trigger' && header.triggerName) || (header.type === 'bot' && (bot?.name || header.senderName)) || (source ? $t(source.label) : header.type))
</script>

<span class="-mb-1 inline-flex min-w-0 max-w-full items-center gap-1 self-end px-1 text-[11px] leading-[14px] text-muted-foreground" data-source-header={header.type}>
  {#if bot}
    <BotAvatar shape={bot.avatar_shape} color={bot.avatar_color} class="size-3" />
  {:else}
    <Icon class="size-3 shrink-0" />
  {/if}
  {#if header.cowork}
    <span class="truncate">{header.cowork.team} / {header.cowork.channel ? '#' + header.cowork.channel : $t('bots.coworkRequest.dm')} · {header.cowork.sender}</span>
  {:else if header.type === 'trigger' && header.triggerId}
    <a class="truncate hover:underline" href={dashboardPath('/triggers') + '?id=' + encodeURIComponent(header.triggerId)}>{label} ↗</a>
  {:else}
    <span class="truncate">{label}</span>
  {/if}
</span>
