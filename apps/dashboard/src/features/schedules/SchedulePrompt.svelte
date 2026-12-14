<script lang="ts">
  import { longInstructions } from './format'
  import { tick } from 'svelte'
  import { createMutation } from '@tanstack/svelte-query'
  import Pencil from 'phosphor-svelte/lib/PencilSimpleIcon'
  import Chat from 'phosphor-svelte/lib/ChatTeardropTextIcon'
  import Dependency from 'phosphor-svelte/lib/ArrowElbowDownRightIcon'
  import Profile from 'phosphor-svelte/lib/UserIcon'
  import { Button } from '$lib/components/ui/button'
  import { Kbd } from '$lib/components/ui/kbd'
  import { Textarea } from '$lib/components/ui/textarea'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { t } from '$lib/i18n'
  import type { Schedule } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'

  let { task, node, numbers, editing = $bindable(), dirty = $bindable(), expanded = $bindable() }: {
    task: Schedule
    node?: NonNullable<Schedule['workflow']>['nodes'][number]
    numbers: Map<string, number>
    editing: number | null
    dirty: boolean
    expanded?: boolean
  } = $props()
  const device = useDeviceRuntime()
  const number = $derived(node ? numbers.get(node.id)! : 0)
  const active = $derived(editing === number)
  const title = $derived(node?.title ?? $t('schedule.sessionPrompt'))
  const text = $derived(node?.instructions ?? task.prompt ?? '')
  const long = $derived(node && longInstructions(text))
  let original = $state('')
  let value = $state('')
  let field = $state<HTMLTextAreaElement | null>(null)
  const blank = $derived(!value.trim())
  const save = createMutation(
    () => ({
      mutationFn: () => device.api.updateSchedulePrompts(task.schedule_id,
        node ? { nodes: [{ id: node.id, instructions: value }] } : { prompt: value }),
      onSuccess: async () => {
        await device.queryClient.invalidateQueries({ queryKey: [device.id, 'schedules'] })
        close()
      },
    }),
    () => device.queryClient,
  )
  async function edit() {
    original = value = text
    editing = number
    await tick()
    field?.focus()
  }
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

<section id={'prompt-' + number} data-location class={['flex scroll-mt-28 gap-3 py-4.5 wrap-anywhere', active && '-mx-3 rounded-panel bg-primary/7 px-3']}>
  <span class={['mt-0.5 grid size-5.5 shrink-0 place-items-center rounded-full text-xs font-semibold', active ? 'bg-primary-solid text-primary-foreground' : 'bg-muted']}>
    {#if node}{number}{:else}<Chat class="size-3.5" />{/if}
  </span>
  <div class="min-w-0 flex-1">
    <div class="flex items-center justify-between gap-2">
      <h3 class="font-semibold">{title} {#if node}<code class="ml-1 text-11 font-normal text-muted-foreground">{node.id}</code>{/if}</h3>
      {#if active}
        <span class="shrink-0 text-xs text-primary">{#if dirty}<span class="inline-block size-1.5 rounded-full bg-warning align-middle"></span> {/if}{$t(dirty ? 'schedule.dirty' : 'schedule.editing')}</span>
      {:else}
        <Button size="xs" variant="ghost" class="text-muted-foreground" onclick={edit} disabled={editing !== null}><Pencil />{$t('common.edit')}</Button>
      {/if}
    </div>
    <div class="mt-1 flex flex-wrap items-center gap-1 text-xs text-muted-foreground">
      <Profile class="size-3.5" /> Profile <span class="text-foreground">{node?.execution_profile_name ?? node?.execution_profile_id ?? task.profile_name ?? task.profile_id}</span>
      {#if node}
        <Dependency class="ml-3 size-3.5" />{$t('schedule.dependsOn')}
        {#each node.depends_on as id}
          <code class="rounded-action bg-muted px-1.5 py-0.5 text-11 text-foreground">{numbers.get(id)} {id}</code>
        {:else}
          {$t('common.none')}
        {/each}
      {/if}
    </div>
    {#if active}
      <Textarea class="mt-3 max-h-[60vh] min-h-40 bg-background leading-6 focus:border-primary focus:ring-2 focus:ring-primary/30"
        bind:ref={field} aria-label={title} aria-invalid={blank} disabled={save.isPending}
        bind:value={() => value, (next) => { value = next; dirty = next !== original }} onkeydown={keydown} />
      {#if blank}<p class="mt-2 text-xs text-destructive">{$t('schedule.promptRequired')}</p>{/if}
      {#if save.error}<ErrorToast message={save.error} />{/if}
      <div class="mt-3 flex items-center gap-2 text-xs text-muted-foreground">
        <div class="mr-auto flex flex-wrap items-center gap-1">
          Markdown · {$t('schedule.promptHint')}
          <Kbd>Ctrl</Kbd><Kbd>Enter</Kbd>{$t('common.save')} <Kbd>Esc</Kbd>{$t('common.cancel')}
        </div>
        <Button size="sm" variant="outline" disabled={save.isPending} onclick={close}>{$t('common.cancel')}</Button>
        <Button size="sm" disabled={blank || !dirty || save.isPending} onclick={() => save.mutate()}>{$t(save.isPending ? 'common.saving' : 'common.save')}</Button>
      </div>
    {:else}
      <p class="mt-2.5 leading-6 whitespace-pre-wrap" class:line-clamp-4={long && !expanded}>{text}</p>
      {#if long}
        <button class="mt-1 text-xs text-primary" onclick={() => (expanded = !expanded)}>{expanded ? $t('interaction.collapse') : $t('schedule.expand', { lines: text.split('\n').length })}</button>
      {/if}
    {/if}
  </div>
</section>
