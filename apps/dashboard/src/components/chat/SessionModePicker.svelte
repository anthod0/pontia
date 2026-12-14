<script lang="ts">
  import ShieldCheckIcon from 'phosphor-svelte/lib/ShieldCheckIcon'
  import LightningIcon from 'phosphor-svelte/lib/LightningIcon'
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import InfoIcon from 'phosphor-svelte/lib/InfoIcon'
  import ResponsiveSelect from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import * as Sheet from '$lib/components/ui/sheet'
  import { t } from '$lib/i18n'
  import type { SessionCreationOption } from '../../api/types'
  import { targetLabelClass, targetSegmentClass } from './targetSegment'

  let { client, yolo = $bindable(), disabled, mobile = false }: {
    client: SessionCreationOption | undefined
    yolo: boolean
    disabled: boolean
    mobile?: boolean
  } = $props()
  let open = $state(false)
  const modes = $derived([
    { id: 'default', label: $t('chat.mode.default'), hint: $t('chat.mode.defaultHint'), disabled: false },
    { id: 'yolo', label: $t('chat.mode.yolo'), hint: client?.supports_yolo
        ? $t('chat.mode.yoloHint')
        : $t('chat.mode.unsupported', { client: client?.name ?? '' }), disabled: !client?.supports_yolo },
  ])
  const current = $derived(yolo ? modes[1] : modes[0])
</script>

{#snippet icon(active: boolean, size: string)}
  {#if active}
    <LightningIcon weight="fill" class={size + ' text-warning-foreground'} aria-hidden="true" />
  {:else}
    <ShieldCheckIcon class={size + ' text-muted-foreground'} aria-hidden="true" />
  {/if}
{/snippet}

{#snippet description(mode: typeof modes[number])}
  {@render icon(mode.id === 'yolo', mobile ? 'mt-0.5 size-5 shrink-0' : 'mt-0.5 size-4')}
  <span class="flex flex-col items-start! gap-px! whitespace-normal">
    <span class={mode.id === 'yolo' ? 'font-medium text-warning-foreground' : 'font-medium text-heading'}>{mode.label}</span>
    <span class={mobile ? 'text-13 text-muted-foreground' : 'text-xs text-muted-foreground'}>{mode.hint}</span>
  </span>
{/snippet}

{#snippet note()}
  <p class={['flex items-start gap-2 text-muted-foreground', mobile ? 'pt-3 pb-1 text-13' : 'mt-1 border-t px-2.5 pt-2 pb-1.5 text-xs']}>
    <InfoIcon class="mt-px size-4 shrink-0" aria-hidden="true" />{$t('chat.mode.remember')}
  </p>
{/snippet}

{#if client && client.client_type !== 'pi'}
  {#if mobile}
    <Sheet.Root bind:open>
      <Sheet.Trigger type="button" {disabled} aria-label={yolo ? $t('chat.mode.yoloLabel') : $t('chat.mode.defaultLabel')}
        class={['mobile-icon mobile-glass', yolo && 'border-warning/35! bg-[color-mix(in_srgb,var(--warning)_16%,var(--card))]!']}>
        {@render icon(yolo, 'size-5')}
      </Sheet.Trigger>
      <BottomSheet dismiss={() => open = false} aria-describedby={undefined}>
        <Sheet.Title class="mb-4 pr-12 text-lg font-semibold">{$t('chat.mode.label')}</Sheet.Title>
        <div class="overflow-y-auto">
          {#each modes as mode (mode.id)}
            <button type="button" class="mobile-row items-start! py-3 text-base disabled:opacity-50"
              disabled={mode.disabled} aria-pressed={current.id === mode.id}
              onclick={() => { yolo = mode.id === 'yolo'; open = false }}>
              {@render description(mode)}
              {#if current.id === mode.id}<CheckIcon class="ml-auto size-5 shrink-0 text-primary" />{/if}
            </button>
          {/each}
          {@render note()}
        </div>
      </BottomSheet>
    </Sheet.Root>
  {:else}
    <ResponsiveSelect value={current.id} onValueChange={value => yolo = value === 'yolo'}
      label={$t('chat.mode.label')} {disabled} side="top" align="end" contentClass="w-80 p-1"
      triggerClass={targetSegmentClass + (yolo ? ' bg-warning/14 text-warning-foreground hover:bg-warning/20 [&>svg:last-child]:text-warning-foreground' : '')}
      itemClass="items-start gap-2.5 py-2 pl-2.5" options={modes} keyOf={mode => mode.id}
      labelOf={mode => mode.label} disabledOption={mode => mode.disabled} footer={note}>
      {#snippet trigger()}
        {@render icon(yolo, 'size-3.5')}
        <span class={targetLabelClass}>{current.label}</span>
      {/snippet}
      {#snippet option(mode)}{@render description(mode)}{/snippet}
    </ResponsiveSelect>
  {/if}
{/if}
