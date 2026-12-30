<script lang="ts" module>
  export type BotEditSection = 'profile' | 'runtime' | 'instructions'
</script>

<script lang="ts">
  import { tick, untrack } from 'svelte'
  import { toast } from 'svelte-sonner'
  import { createQuery } from '@tanstack/svelte-query'
  import * as Sheet from '$lib/components/ui/sheet'
  import * as Alert from '$lib/components/ui/alert-dialog'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import { Label } from '$lib/components/ui/label'
  import { Textarea } from '$lib/components/ui/textarea'
  import ResponsiveSelect from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { showErrorToast } from '$lib/errorToast'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import { currentLocale, t } from '$lib/i18n'
  import CaretLeftIcon from 'phosphor-svelte/lib/CaretLeftIcon'
  import CircleNotchIcon from 'phosphor-svelte/lib/CircleNotchIcon'
  import InfoIcon from 'phosphor-svelte/lib/InfoIcon'
  import type { Bot, BotAvatarColor, BotAvatarShape } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'
  import ClientIcon from '../chat/ClientIcon.svelte'
  import ModelEffortPicker from '../chat/ModelEffortPicker.svelte'
  import ModelSelectPlaceholder from '../chat/ModelSelectPlaceholder.svelte'
  import BotAvatar from './BotAvatar.svelte'
  import BotAvatarPicker from './BotAvatarPicker.svelte'

  let { bot, section, onclose }: { bot: Bot; section: BotEditSection; onclose: () => void } = $props()
  const id = $props.id()
  const device = useDeviceRuntime()
  const mobile = $derived(isMobileShell())
  const initial = untrack(() => bot)
  let origin = $state.raw(initial)

  const clients = createQuery(
    () => ({ queryKey: ['bot-clients'], queryFn: ({ signal }) => device.api.listBotClients(signal) }),
    () => device.queryClient,
  )
  const savedInstructions = createQuery(
    () => ({ queryKey: ['bot-instructions', initial.bot_id], queryFn: ({ signal }) => device.api.getBotInstructions(initial.bot_id, signal) }),
    () => device.queryClient,
  )

  let name = $state(initial.name)
  let description = $state(initial.description ?? '')
  let avatarShape = $state<BotAvatarShape>(initial.avatar_shape)
  let avatarColor = $state<BotAvatarColor>(initial.avatar_color)
  let model = $state(initial.model)
  let reasoningEffort = $state(initial.reasoning_effort ?? '')
  let modelAvailable = $state(false)
  let effortUnavailable = $state(false)
  let draft = $state<string>()
  const instructions = $derived(draft ?? savedInstructions.data)
  let saving = $state(false)
  let confirmDiscard = $state(false)
  let body = $state<HTMLElement>()

  const originClient = $derived(clients.data?.find((c) => c.client_type === origin.client_type && c.client_key === origin.client_key))

  let clientId = $derived(originClient?.id ?? '')
  const selected = $derived(clients.data?.find((c) => c.id === clientId))

  const changed = $derived({
    profile: name.trim() !== origin.name || (description.trim() || null) !== (origin.description ?? null)
      || avatarShape !== origin.avatar_shape || avatarColor !== origin.avatar_color,
    runtime: (!!selected && selected.id !== originClient?.id) || model !== origin.model
      || (reasoningEffort || null) !== (origin.reasoning_effort ?? null),
    instructions: draft !== undefined && draft !== savedInstructions.data,
  })
  const sectionNames = $derived({ profile: $t('bots.identity'), runtime: $t('bots.runtime'), instructions: $t('bots.instructions') })
  const dirtySections = $derived((Object.keys(changed) as BotEditSection[]).filter((key) => changed[key]))
  const sections = $derived(new Intl.ListFormat($currentLocale).format(dirtySections.map((key) => sectionNames[key])))
  const dirtyCount = $derived(dirtySections.length)
  const problem = $derived(
    !name.trim() ? $t('profiles.nameRequired')
      : selected && !modelAvailable ? $t('bots.chooseModel')
      : effortUnavailable ? $t('effort.unavailable')
      : '',
  )
  const canSave = $derived(dirtyCount > 0 && !problem && !saving && instructions !== undefined && !!selected)

  $effect(() => {
    if (section === 'profile' || !body) return
    void tick().then(() => body?.querySelector(`[data-section="${section}"]`)?.scrollIntoView({ block: 'start' }))
  })

  function requestClose() {
    if (saving) return
    if (dirtyCount) confirmDiscard = true
    else onclose()
  }

  async function save(event: SubmitEvent) {
    event.preventDefault()
    if (!canSave || !selected) return
    saving = true
    try {
      if (changed.profile || changed.runtime) {
        origin = await device.api.saveBot({
          name: name.trim(),
          description: description.trim() || null,
          avatar_shape: avatarShape,
          avatar_color: avatarColor,
          client_type: selected.client_type,
          client_key: selected.client_key,
          model: model.trim(),
          reasoning_effort: reasoningEffort || null,
        }, origin.bot_id)
        void device.queryClient.invalidateQueries({ queryKey: ['bots'] })
      }
      if (changed.instructions && instructions !== undefined) {
        await device.api.saveBotInstructions(origin.bot_id, instructions)
        device.queryClient.setQueryData(['bot-instructions', origin.bot_id], instructions)
      }
      toast.success($t('bots.saved', { name: name.trim() }))
      onclose()
    } catch (failure) {
      showErrorToast(failure)
    } finally {
      saving = false
    }
  }

  const lineCount = $derived(instructions?.trim() ? instructions.trim().split('\n').length : 0)
</script>

{#snippet heading(key: BotEditSection, hint: string)}
  <div class="mb-4">
    <h3 class="flex items-center gap-2 text-sm font-semibold text-heading">
      {sectionNames[key]}
      {#if changed[key]}<span class="size-1.5 rounded-full bg-warning" aria-label={$t('bots.modified')}></span>{/if}
    </h3>
    <p class="mt-0.5 text-xs text-muted-foreground">{hint}</p>
  </div>
{/snippet}

<Sheet.Root bind:open={() => true, (open) => { if (!open) requestClose() }}>
  <Sheet.Content
    side="right"
    showCloseButton={!mobile}
    aria-describedby={undefined}
    onOpenAutoFocus={(event) => { if (mobile || section !== 'profile') event.preventDefault() }}
    class={['gap-0 p-0', mobile ? 'data-[side=right]:w-full data-[side=right]:sm:max-w-none data-[side=right]:border-l-0 pt-[env(safe-area-inset-top)]' : 'data-[side=right]:w-[640px] data-[side=right]:sm:max-w-[640px]']}
  >
    <form class="flex h-full min-h-0 flex-col" onsubmit={save}>
      <header class={['flex shrink-0 items-center gap-3 border-b', mobile ? 'h-14 px-2' : 'px-6 py-4 pr-14']}>
        {#if mobile}
          <Button variant="ghost" size="icon" class="size-11" type="button" aria-label={$t('common.back')} onclick={requestClose}><CaretLeftIcon /></Button>
        {/if}
        <BotAvatar shape={avatarShape} color={avatarColor} class={mobile ? 'size-8' : 'size-10'} />
        <div class="min-w-0 flex-1">
          <Sheet.Title class="truncate text-base font-semibold text-heading">{$t('bots.edit')}</Sheet.Title>
          <p class="truncate text-13 text-muted-foreground">{name.trim() || origin.name}</p>
        </div>
        {#if mobile}
          <Button size="sm" type="submit" class="mr-2" disabled={!canSave}>
            {#if saving}<CircleNotchIcon class="animate-spin" />{/if}{$t('common.save')}
          </Button>
        {/if}
      </header>

      <div bind:this={body} class={['min-h-0 flex-1 overflow-y-auto overscroll-contain', mobile ? 'px-4 py-5' : 'px-6 py-6']}>
        <section data-section="profile" class="scroll-mt-6">
          {@render heading('profile', $t('bots.identityHint'))}
          <div class="grid gap-4">
            <div class="grid gap-2">
              <Label for={`${id}-name`}>{$t('bots.name')}</Label>
              <Input id={`${id}-name`} bind:value={name} required disabled={saving} aria-invalid={!name.trim()} />
              {#if !name.trim()}<p class="text-xs text-destructive">{$t('profiles.nameRequired')}</p>{/if}
            </div>
            <div class="grid gap-2">
              <Label for={`${id}-description`}>{$t('bots.description')} <span class="font-normal text-muted-foreground">· {$t('trigger.optional')}</span></Label>
              <Textarea id={`${id}-description`} bind:value={description} rows={2} disabled={saving} />
              <p class="text-xs text-muted-foreground">{$t('bots.descriptionHint')}</p>
            </div>
            <BotAvatarPicker bind:shape={avatarShape} bind:color={avatarColor} disabled={saving} showPreview={false} />
          </div>
        </section>

        <section data-section="runtime" class="mt-6 scroll-mt-6 border-t pt-6">
          {@render heading('runtime', $t('bots.runtimeHint'))}
          <div class={['grid gap-4', !mobile && 'grid-cols-2']}>
            <div class="grid content-start gap-2">
              <Label for={`${id}-client`}>{$t('clients.agentClient')}</Label>
              <ResponsiveSelect value={clientId} onValueChange={(value) => {
                clientId = value
                model = ''
                reasoningEffort = ''
                effortUnavailable = false
                modelAvailable = false
              }} disabled={saving || !clients.data?.length} label={$t('clients.agentClient')} triggerClass="w-full" id={`${id}-client`}
                loading={clients.isPending} options={clients.data ?? []} keyOf={(c) => c.id} labelOf={(c) => c.name}>
                {#snippet trigger()}
                  <span class="flex min-w-0 items-center gap-2">
                    {#if selected}<ClientIcon clientType={selected.client_type} clientKey={selected.client_key} class="size-4 text-foreground" />{/if}
                    <span class="truncate">{selected?.name ?? $t(clients.isPending ? 'common.loading' : 'clients.choose')}</span>
                  </span>
                {/snippet}
                {#snippet option(client)}
                  <ClientIcon clientType={client.client_type} clientKey={client.client_key} class="size-4 text-foreground" />{client.name}
                {/snippet}
              </ResponsiveSelect>
              {#if clients.isError}<ErrorToast message={clients.error} retry={() => clients.refetch()} />
              {:else if clients.data?.length === 0}<p class="text-sm text-muted-foreground">{$t('bots.noClients')}</p>{/if}
            </div>
            <div class="grid content-start gap-2">
              <Label for={`${id}-model`}>{$t('bots.model')}</Label>
              {#if selected}
                {#key clientId}
                  <ModelEffortPicker id={`${id}-model`} client={selected} bind:model bind:effort={reasoningEffort}
                    savedEffort={origin.model === model ? origin.reasoning_effort : null}
                    bind:available={modelAvailable} bind:effortUnavailable disabled={saving} />
                {/key}
              {:else}
                <ModelSelectPlaceholder id={`${id}-model`} label={$t('model.choose')} />
              {/if}
            </div>
          </div>
          {#if selected && originClient && selected.id !== originClient.id}
            <p class="mt-3 flex items-start gap-2 rounded-item bg-muted px-3 py-2 text-xs text-muted-foreground">
              <InfoIcon class="mt-px shrink-0" />{$t('bots.clientChanged', { from: originClient.name, to: selected.name })}
            </p>
          {/if}
        </section>

        <section data-section="instructions" class="mt-6 scroll-mt-6 border-t pt-6">
          {@render heading('instructions', $t('bots.instructionsHint'))}
          <div class="overflow-hidden rounded-field border bg-background focus-within:ring-2 focus-within:ring-ring/40">
            <div class="flex items-center justify-between border-b bg-muted/50 px-3 py-1.5 text-xs text-muted-foreground">
              <label for={`${id}-instructions`} class="font-mono text-foreground">AGENTS.md</label>
              <span>{instructions === undefined ? $t('common.loading') : $t('bots.lines', { count: lineCount })}</span>
            </div>
            <Textarea id={`${id}-instructions`} bind:value={() => instructions ?? '', (v) => (draft = v)} spellcheck={false}
              class={['field-sizing-fixed rounded-none border-0 px-3 py-3 font-mono text-13 leading-relaxed shadow-none focus-visible:ring-0', mobile ? 'min-h-64' : 'min-h-80']}
              disabled={saving || instructions === undefined} />
          </div>
          <p class="mt-2 text-xs text-muted-foreground">{$t('bots.instructionsDescription')}</p>
          {#if savedInstructions.error}<ErrorToast message={savedInstructions.error} retry={() => savedInstructions.refetch()} />{/if}
        </section>
      </div>

      <footer class={['flex shrink-0 items-center gap-3 border-t bg-popover', mobile ? 'px-4 pt-3 pb-[max(0.75rem,env(safe-area-inset-bottom))]' : 'px-6 py-3']}>
        <p class="min-w-0 flex-1 truncate text-xs" aria-live="polite">
          {#if saving}<span class="text-muted-foreground">{$t('common.saving')}</span>
          {:else if dirtyCount && problem}<span class="text-destructive">{problem}</span>
          {:else if dirtyCount}<span class="inline-flex items-center gap-1.5 text-foreground"><span class="size-1.5 rounded-full bg-warning"></span>{$t('bots.unsaved', { sections })}</span>
          {:else}<span class="text-muted-foreground">{$t('bots.unchanged')}</span>{/if}
        </p>
        {#if !mobile}
          <Button variant="outline" type="button" disabled={saving} onclick={requestClose}>{$t('common.cancel')}</Button>
          <Button type="submit" disabled={!canSave}>
            {#if saving}<CircleNotchIcon class="animate-spin" />{/if}{$t('common.save')}
          </Button>
        {:else if dirtyCount}
          <Button variant="ghost" size="sm" type="button" class="text-muted-foreground" disabled={saving} onclick={requestClose}>{$t('schedule.discardChanges')}</Button>
        {/if}
      </footer>
    </form>
  </Sheet.Content>
</Sheet.Root>

<Alert.Root bind:open={confirmDiscard}>
  <Alert.Content>
    <Alert.Header>
      <Alert.Title>{$t('schedule.discard')}</Alert.Title>
      <Alert.Description>{$t('bots.discardHint', { sections })}</Alert.Description>
    </Alert.Header>
    <Alert.Footer>
      <Alert.Cancel>{$t('schedule.keepEditing')}</Alert.Cancel>
      <Alert.Action variant="destructive" onclick={() => { confirmDiscard = false; onclose() }}>{$t('schedule.discardChanges')}</Alert.Action>
    </Alert.Footer>
  </Alert.Content>
</Alert.Root>
