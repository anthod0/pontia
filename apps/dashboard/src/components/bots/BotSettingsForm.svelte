<script lang="ts">
  import type { Snippet } from 'svelte'
  import * as Tabs from '$lib/components/ui/tabs'
  import { showErrorToast } from '$lib/errorToast'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import ResponsiveSelect from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import { createQuery } from '@tanstack/svelte-query'
  import { currentLocale, t } from '$lib/i18n'
  import { useDeviceRuntime } from '../../device/context'
  import type { Bot } from '../../api/types'
  import BotAvatarPicker from './BotAvatarPicker.svelte'
  import { randomAvatar } from './avatar'
  import ClientIcon from '../chat/ClientIcon.svelte'
  import ModelEffortPicker from '../chat/ModelEffortPicker.svelte'
  import ModelSelectPlaceholder from '../chat/ModelSelectPlaceholder.svelte'
  import { Button } from '$lib/components/ui/button/index.js'
  import { Input } from '$lib/components/ui/input/index.js'
  import { Label } from '$lib/components/ui/label/index.js'
  import { Textarea } from '$lib/components/ui/textarea/index.js'
  import { useAgentClientOnboardingStatus } from '../../features/onboarding/context.svelte'

  let { bot, onboarding, oncancel, onsaved, additionalSettings, saving = $bindable(false) }: {
    bot?: Bot
    onboarding?: 'desktop' | 'mobile'
    oncancel?: () => void
    onsaved: (bot: Bot) => void
    additionalSettings?: Snippet
    saving?: boolean
  } = $props()
  const id = $props.id()
  const device = useDeviceRuntime()
  const clientOnboarding = useAgentClientOnboardingStatus()
  const clients = createQuery(
    () => ({
      queryKey: ['bot-clients'],
      queryFn: ({ signal }) => device.api.listBotClients(signal),
    }),
    () => device.queryClient,
  )
  let name = $derived(bot?.name ?? (onboarding ? 'Pontia' : ''))
  let description = $derived(bot?.description ?? '')
  const botId = $derived(bot?.bot_id)
  let instructions = $state('')
  let loadedInstructions = $state<string>()
  let loadError = $state('')
  let loadAttempt = $state(0)
  const waitingForInstructions = $derived(!!bot && loadedInstructions === undefined)

  $effect(() => {
    void loadAttempt
    if (!botId) return
    const controller = new AbortController()
    loadedInstructions = undefined
    instructions = ''
    loadError = ''
    device.api.getBotInstructions(botId, controller.signal).then((content) => {
      if (controller.signal.aborted) return
      instructions = content
      loadedInstructions = content
    }).catch((error) => {
      if (!controller.signal.aborted) loadError = error instanceof Error ? error.message : String(error)
    })
    return () => controller.abort()
  })

  const initialAvatar = randomAvatar()
  let avatarShape = $derived(bot?.avatar_shape ?? initialAvatar.shape)
  let avatarColor = $derived(bot?.avatar_color ?? initialAvatar.color)
  let model = $derived(bot?.model ?? '')
  let reasoningEffort = $derived(bot?.reasoning_effort ?? '')
  let effortUnavailable = $state(false)
  let modelAvailable = $state(false)
  let clientId = $state('')

  const selected = $derived(clients.data?.find((client) => client.id === clientId))

  $effect(() => {
    if (!clientId && clients.data) {
      clientId = (bot
        ? clients.data.find((client) => client.client_type === bot?.client_type && client.client_key === bot?.client_key)?.id
        : clients.data[0]?.id) ?? ''
    }
  })

  async function save(event: SubmitEvent) {
    event.preventDefault()
    if (!selected || !name.trim() || !modelAvailable || effortUnavailable || waitingForInstructions || saving) return
    saving = true

    try {
      const input = {
        name: name.trim(),
        description: description.trim() || null,
        avatar_shape: avatarShape,
        avatar_color: avatarColor,
        client_type: selected.client_type,
        client_key: selected.client_key,
        model: model.trim(),
        reasoning_effort: reasoningEffort || null,
      }
      const saved = bot
        ? await device.api.saveBot(input, bot.bot_id)
        : await device.api.saveBot(input, undefined, $currentLocale)
      void device.queryClient.invalidateQueries({ queryKey: ['bots'] })
      if (bot && instructions !== loadedInstructions) {
        await device.api.saveBotInstructions(bot.bot_id, instructions)
        device.queryClient.setQueryData(['bot-instructions', bot.bot_id], instructions)
      }
      onsaved(saved)
    } catch (failure) {
      showErrorToast(failure)
    } finally {
      saving = false
    }
  }
</script>

{#snippet settings()}
  <BotAvatarPicker bind:shape={avatarShape} bind:color={avatarColor} disabled={saving} />
  {#if onboarding !== 'desktop'}
    <div class="grid gap-2">
      <Label for={`${id}-name`}>{$t('bots.name')}</Label>
      <Input id={`${id}-name`} bind:value={name} required />
    </div>
    {#if bot}
      <div class="grid gap-2">
        <Label for={`${id}-description`}>{$t('bots.description')}</Label>
        <Textarea id={`${id}-description`} bind:value={description} rows={2} />
      </div>
    {/if}
  {/if}
  <div class="grid gap-2">
    <Label for={`${id}-client`}>{$t('clients.agentClient')}</Label>
    <ResponsiveSelect value={clientId} onValueChange={(value) => {
      clientId = value
      model = ''
      reasoningEffort = ''
      effortUnavailable = false
      modelAvailable = false
    }} disabled={saving || clientOnboarding?.probing || (!clients.isPending && !clients.data?.length)}
      label={$t('clients.agentClient')} triggerClass="w-full" id={`${id}-client`}
      loading={clients.isPending} options={clients.data ?? []} keyOf={client => client.id} labelOf={client => client.name}>
      {#snippet trigger()}
        <span class="flex min-w-0 items-center gap-2">
          {#if selected}<ClientIcon clientType={selected.client_type} clientKey={selected.client_key} class="size-4 text-foreground" />{/if}
          <span class="truncate">{clientOnboarding?.probing ? $t('onboarding.clients.probingMobile') : selected?.name ?? $t(clients.isPending ? 'common.loading' : 'clients.choose')}</span>
        </span>
      {/snippet}
      {#snippet option(client)}
        <ClientIcon clientType={client.client_type} clientKey={client.client_key} class="size-4 text-foreground" />
        {client.name}
      {/snippet}
    </ResponsiveSelect>
    {#if clients.isError}<ErrorToast message={clients.error} retry={() => clients.refetch()} />
    {:else if clients.data?.length === 0}<p class="text-sm text-muted-foreground">{$t('bots.noClients')}</p>{/if}
  </div>
  <div class="grid gap-2">
    <Label for={`${id}-model`}>{$t('bots.model')}</Label>
    {#if selected}
      {#key clientId}
        <ModelEffortPicker id={`${id}-model`} client={selected} bind:model bind:effort={reasoningEffort} savedEffort={bot?.model === model ? bot.reasoning_effort : null}
          bind:available={modelAvailable} bind:effortUnavailable disabled={saving} />
      {/key}
    {:else}
      <ModelSelectPlaceholder id={`${id}-model`} label={$t('model.choose')} />
    {/if}
  </div>
{/snippet}

<form class={bot ? 'flex h-full min-h-0 min-w-0 flex-col gap-3' : 'grid gap-4'} onsubmit={save}>
  {#if bot}
    <Tabs.Root value="settings" class="min-h-0 flex-1 gap-3">
      <Tabs.List class="w-full shrink-0" aria-label={$t('bots.edit')}>
        <Tabs.Trigger value="settings">{$t('settings.title')}</Tabs.Trigger>
        <Tabs.Trigger value="instructions">{$t('bots.instructionsTab')}</Tabs.Trigger>
      </Tabs.List>
      <Tabs.Content value="settings" class="min-h-0 overflow-y-auto overscroll-contain px-1 py-1">
        <div class="grid gap-4">
          {@render settings()}
          {@render additionalSettings?.()}
        </div>
      </Tabs.Content>
      <Tabs.Content value="instructions" class="min-h-0">
        <div class="flex h-full min-h-0 flex-col gap-2">
          <Label for={`${id}-instructions`} class="font-mono">AGENTS.md</Label>
          <Textarea id={`${id}-instructions`} bind:value={instructions} spellcheck={false}
            class="field-sizing-fixed min-h-0 flex-1 resize-none px-3 py-3 font-mono leading-relaxed"
            disabled={saving || waitingForInstructions} aria-describedby={`${id}-instructions-hint`}
            placeholder={waitingForInstructions && !loadError ? $t('common.loading') : undefined} />
          <p id={`${id}-instructions-hint`} class="text-xs text-muted-foreground">{$t('bots.instructionsHint')}</p>
        </div>
      </Tabs.Content>
    </Tabs.Root>
    {#if loadError}<ErrorToast message={loadError} retry={() => { loadAttempt++ }} />{/if}
  {:else}
    {@render settings()}
  {/if}
  <div class={['flex justify-end gap-2 touch-target:[&_button]:min-h-11', bot ? 'shrink-0 border-t pt-3' : !onboarding && 'max-md:sticky max-md:bottom-0 max-md:bg-popover max-md:py-1']}>
    {#if oncancel}<Button variant="outline" type="button" disabled={saving} onclick={oncancel}>{$t('common.cancel')}</Button>{/if}
    <Button class={onboarding === 'mobile' ? 'w-full' : undefined} type="submit" disabled={saving || !selected || !name.trim() || !modelAvailable || effortUnavailable || waitingForInstructions}>
      {$t(bot ? 'common.save' : onboarding ? 'bots.startChat' : 'bots.create')}
    </Button>
  </div>
</form>
