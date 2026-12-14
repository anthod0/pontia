<script lang="ts">
  import { longInstructions } from './format'
  import { tick } from 'svelte'
  import { createMutation, createQuery } from '@tanstack/svelte-query'
  import Pencil from 'phosphor-svelte/lib/PencilSimpleIcon'
  import Chat from 'phosphor-svelte/lib/ChatTeardropTextIcon'
  import ChatCircle from 'phosphor-svelte/lib/ChatCircleIcon'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import { keyboardOpen } from '$lib/visualViewport'
  import Dependency from 'phosphor-svelte/lib/ArrowElbowDownRightIcon'
  import Profile from 'phosphor-svelte/lib/UserIcon'
  import { Button } from '$lib/components/ui/button'
  import { Kbd } from '$lib/components/ui/kbd'
  import { Textarea } from '$lib/components/ui/textarea'
  import ResponsiveSelect from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { t } from '$lib/i18n'
  import type { Schedule, ScheduleProfile } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'

  let { task, node, numbers, editing = $bindable(), dirty = $bindable(), expanded = $bindable() }: {
    task: Schedule
    node?: NonNullable<Schedule['workflow']>['nodes'][number]
    numbers: Map<string, number>
    editing: number | null
    dirty: boolean
    expanded?: boolean
  } = $props()
  const mobile = $derived(isMobileShell())
  const device = useDeviceRuntime()
  const number = $derived(node ? numbers.get(node.id)! : 0)
  const active = $derived(editing === number)
  const title = $derived(node?.title ?? $t('schedule.sessionPrompt'))
  const text = $derived(node?.instructions ?? task.prompt ?? '')
  const long = $derived(node && longInstructions(text))
  const profiles = createQuery(
    () => ({
      queryKey: [device.id, 'schedules', 'profiles'],
      enabled: active,
      queryFn: ({ signal }) => device.api.listScheduleProfiles(signal),
    }),
    () => device.queryClient,
  )
  let originalProfile = $state('')
  let profileId = $state('')
  const selected = $derived(profiles.data?.find(p => p.profile_id === profileId))
  const profileName = $derived(node?.execution_profile_name ?? node?.execution_profile_id ?? task.profile_name ?? task.profile_id)
  function summary(profile: ScheduleProfile) {
    const client = profile.client_key === 'default' ? profile.client_type : profile.client_type + '/' + profile.client_key
    return client + ' · ' + (profile.model ?? $t('clients.defaultModel'))
  }
  let original = $state('')
  let value = $state('')
  let field = $state<HTMLTextAreaElement | null>(null)
  const blank = $derived(!value.trim())
  const save = createMutation(
    () => ({
      mutationFn: () => {
        const prompt = value !== original ? value : undefined
        const profile = profileId !== originalProfile ? profileId : undefined
        return device.api.updateSchedulePrompts(task.schedule_id, node
          ? { nodes: [{ id: node.id, instructions: prompt, execution_profile_id: profile }] }
          : { prompt, profile_id: profile })
      },
      onSuccess: async () => {
        await device.queryClient.invalidateQueries({ queryKey: [device.id, 'schedules'] })
        if (active) close()
      },
    }),
    () => device.queryClient,
  )
  async function edit() {
    original = value = text
    originalProfile = profileId = node?.execution_profile_id ?? task.profile_id ?? ''
    editing = number
    await tick()
    if (!mobile) field?.focus()
  }
  $effect(() => {
    if (active) dirty = value !== original || profileId !== originalProfile
  })
  $effect(() => {
    if (mobile && active && $keyboardOpen) field?.scrollIntoView({ block: 'center' })
  })
  function close() {
    dirty = false
    editing = null
    save.reset()
  }
  function keydown(event: KeyboardEvent) {
    if (event.isComposing || save.isPending) return
    if (event.key === 'Escape') close()
    if ((event.ctrlKey || event.metaKey) && event.key === 'Enter') {
      event.preventDefault()
      if (!blank && dirty) save.mutate()
    }
  }
</script>

{#snippet profileLabel(profile: ScheduleProfile)}
  <span class="min-w-0 text-left">
    <span class="block truncate">{profile.name}</span>
    <span class="block truncate text-xs text-muted-foreground">{summary(profile)}</span>
  </span>
{/snippet}

<section id={'prompt-' + number} data-location class={['flex gap-3 py-4.5 wrap-anywhere', mobile ? 'scroll-mt-[calc(var(--mobile-header-h)+52px)]' : 'scroll-mt-28', active && (mobile ? '-mx-2.5 rounded-panel bg-selected px-2.5' : '-mx-3 rounded-panel bg-primary/7 px-3')]}>
  <span class={['mt-0.5 grid size-5.5 shrink-0 place-items-center rounded-full text-xs font-semibold', active ? 'bg-primary-solid text-primary-foreground' : 'bg-muted']}>
    {#if node}{number}{:else if mobile}<ChatCircle class="size-3.5" />{:else}<Chat class="size-3.5" />{/if}
  </span>
  <div class="min-w-0 flex-1">
    <div class="flex items-center justify-between gap-2">
      <h3 class="font-semibold">{title} {#if node && !mobile}<code class="ml-1 text-11 font-normal text-muted-foreground">{node.id}</code>{/if}</h3>
      {#if active}
        <span class="shrink-0 text-xs text-primary">{#if dirty}<span class="inline-block mr-1 size-1.5 rounded-full bg-warning align-middle"></span> {/if}{$t(dirty ? 'schedule.dirty' : 'schedule.editing')}</span>
      {:else}
        <Button size="xs" variant="ghost" class={mobile ? "-my-3 -mr-2 h-11 text-sm text-muted-foreground" : "text-muted-foreground"} onclick={edit} disabled={editing !== null}><Pencil />{$t('common.edit')}</Button>
      {/if}
    </div>
    {#if mobile && node}<code class="mt-1 block text-11 text-muted-foreground">{node.id}</code>{/if}
    <div class="mt-1 flex flex-wrap items-center gap-1 text-xs text-muted-foreground">
      <Profile class="size-3.5" /> {$t('schedule.profile')}
      {#if !active}<span class="text-foreground">{profileName}</span>{/if}
      {#if node}
        <span class={mobile ? "flex max-w-full flex-wrap items-center gap-1" : "contents"}>
          <Dependency class={mobile ? "size-3.5" : "ml-3 size-3.5"} />{$t('schedule.dependsOn')}
          {#each node.depends_on as id}
            <code class="rounded-action bg-muted px-1.5 py-0.5 text-11 text-foreground">{numbers.get(id)} {id}</code>
          {:else}
            {$t('common.none')}
          {/each}
        </span>
      {/if}
    </div>
    {#if active}
      <ResponsiveSelect label={$t('schedule.profile')} bind:value={profileId} options={profiles.data ?? []}
        keyOf={p => p.profile_id} labelOf={p => p.name + ' ' + summary(p)}
        disabled={save.isPending || !profiles.data?.length} triggerClass="mt-2 w-full bg-background data-[size=default]:h-auto">
        {#snippet trigger()}
          {#if selected}{@render profileLabel(selected)}{:else}{profileName}{/if}
        {/snippet}
        {#snippet option(profile)}{@render profileLabel(profile)}{/snippet}
      </ResponsiveSelect>
      {#if profiles.error}
        <ErrorToast message={profiles.error} retry={() => profiles.refetch()} />
      {:else if profiles.data && !selected}
        <p class="mt-1 text-xs text-warning">{$t('schedule.profileUnavailable')}</p>
      {/if}
      <Textarea class={['mt-3 max-h-[60vh] bg-background leading-6 focus:border-primary focus:ring-2 focus:ring-primary/30', mobile ? 'min-h-44 resize-none text-[16px] md:text-[16px]' : 'min-h-40']}
        bind:ref={field} aria-label={title} aria-invalid={blank} disabled={save.isPending}
        bind:value onkeydown={keydown} />
      {#if blank}<p class="mt-2 text-xs text-destructive">{$t('schedule.promptRequired')}</p>{/if}
      {#if save.error}<ErrorToast message={save.error} />{/if}
      <div class="mt-3 flex items-center gap-2 text-xs text-muted-foreground" class:flex-wrap={mobile}>
        {#if mobile}<p class="w-full">{$t('schedule.markdownHint')}</p>{:else}
          <div class="mr-auto flex flex-wrap items-center gap-1">
            Markdown · {$t('schedule.promptHint')}
            <Kbd>Ctrl</Kbd><Kbd>Enter</Kbd>{$t('common.save')} <Kbd>Esc</Kbd>{$t('common.cancel')}
          </div>
        {/if}
        <Button size="sm" class={mobile ? "h-11 flex-1 rounded-chip text-base text-foreground" : ""} variant="outline" disabled={save.isPending} onclick={close}>{$t('common.cancel')}</Button>
        <Button size="sm" class={mobile ? "h-11 flex-1 rounded-chip text-base" : ""} disabled={blank || !dirty || save.isPending} onclick={() => save.mutate()}>{$t(save.isPending ? 'common.saving' : 'common.save')}</Button>
      </div>
    {:else}
      <p class="mt-2.5 leading-6 whitespace-pre-wrap" class:line-clamp-4={long && !expanded}>{text}</p>
      {#if long}
        <button class="mt-1 text-xs text-primary" onclick={() => (expanded = !expanded)}>{expanded ? $t('interaction.collapse') : $t('schedule.expand', { lines: text.split('\n').length })}</button>
      {/if}
    {/if}
  </div>
</section>
