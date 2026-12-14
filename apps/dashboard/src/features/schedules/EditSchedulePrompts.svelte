<script lang="ts">
  import { untrack } from 'svelte'
  import { createMutation } from '@tanstack/svelte-query'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { Button } from '$lib/components/ui/button'
  import * as Dialog from '$lib/components/ui/dialog'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import { Textarea } from '$lib/components/ui/textarea'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import { t } from '$lib/i18n'
  import type { Schedule } from '../../api/types'
  import { useDeviceRuntime } from '../../device/context'

  let { task, onclose }: { task: Schedule; onclose: () => void } = $props()
  const device = useDeviceRuntime()
  // Compare with the opening snapshot even if a background refresh replaces the row.
  const original = untrack(() => task)
  const nodes = original.workflow?.nodes ?? []
  const ordered: typeof nodes = []
  const remaining = new Map(nodes.map(node => [node.id, node]))
  while (remaining.size) {
    const ready = [...remaining.values()].filter(node => node.depends_on.every(id => !remaining.has(id)))
    if (!ready.length) break
    for (const node of ready) {
      ordered.push(node)
      remaining.delete(node.id)
    }
  }

  let prompt = $state(original.prompt ?? '')
  let drafts = $state(ordered.map(node => node.instructions))
  const changes = $derived(ordered.flatMap((node, i) =>
    drafts[i] === node.instructions ? [] : [{ id: node.id, instructions: drafts[i] }],
  ))
  const unchanged = $derived(original.workflow ? !changes.length : prompt === original.prompt)
  const blank = $derived(original.workflow ? drafts.some(value => !value.trim()) : !prompt.trim())
  const save = createMutation(
    () => ({
      mutationFn: () => device.api.updateSchedulePrompts(original.schedule_id, original.workflow ? { nodes: changes } : { prompt }),
      onSuccess: async () => {
        await device.queryClient.invalidateQueries({ queryKey: [device.id, 'schedules'] })
        onclose()
      },
    }),
    () => device.queryClient,
  )
  function close(open = false) {
    if (!open && !save.isPending) onclose()
  }
</script>

{#snippet editor()}
  <div class="-mx-1 min-h-0 flex-1 space-y-5 overflow-y-auto overscroll-contain p-1">
    {#if original.workflow}
      {#each ordered as node, i (node.id)}
        <section class="space-y-2 wrap-anywhere">
          <h3 class="font-medium">{i + 1}. {node.title} <code class="text-xs text-muted-foreground">{node.id}</code></h3>
          <p class="text-13 text-muted-foreground">
            {node.phase} · Profile {node.execution_profile_name ?? node.execution_profile_id} ·
            {$t('schedule.dependsOn')} {node.depends_on.join(', ') || $t('common.none')}
          </p>
          <Textarea class="field-sizing-fixed h-36" aria-label={node.title} bind:value={drafts[i]} aria-invalid={!drafts[i].trim()} disabled={save.isPending} />
          {#if !drafts[i].trim()}<p class="text-destructive">{$t('schedule.promptRequired')}</p>{/if}
        </section>
      {/each}
    {:else}
      <Textarea class="field-sizing-fixed h-[calc(100%-2rem)] min-h-40" aria-label={$t('schedule.prompt')} bind:value={prompt} aria-invalid={blank} disabled={save.isPending} />
      {#if blank}<p class="mt-1 text-destructive">{$t('schedule.promptRequired')}</p>{/if}
    {/if}
  </div>
  {#if save.error}<ErrorToast message={save.error} />{/if}
  <div class="flex justify-end gap-2">
    <Button variant="outline" disabled={save.isPending} onclick={onclose}>{$t('common.cancel')}</Button>
    <Button disabled={unchanged || blank || save.isPending} onclick={() => save.mutate()}>{$t('common.save')}</Button>
  </div>
{/snippet}

{#if isMobileShell()}
  <Sheet.Root open onOpenChange={close}>
    <BottomSheet dismiss={close} class="data-[side=bottom]:h-[90dvh] gap-3" onOpenAutoFocus={event => event.preventDefault()}>
      <Sheet.Title class="pr-10">{$t('schedule.editPrompt')}</Sheet.Title>
      <Sheet.Description>{$t('schedule.promptHint')}</Sheet.Description>
      {@render editor()}
    </BottomSheet>
  </Sheet.Root>
{:else}
  <Dialog.Root open onOpenChange={close}>
    <Dialog.Content class="flex h-[min(80dvh,44rem)] flex-col p-6 sm:max-w-2xl">
      <Dialog.Header>
        <Dialog.Title>{$t('schedule.editPrompt')}</Dialog.Title>
        <Dialog.Description>{$t('schedule.promptHint')}</Dialog.Description>
      </Dialog.Header>
      {@render editor()}
    </Dialog.Content>
  </Dialog.Root>
{/if}
