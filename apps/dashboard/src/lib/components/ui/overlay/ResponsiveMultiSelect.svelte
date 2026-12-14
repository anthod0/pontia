<script lang="ts" generics="T extends string">
  import type { Snippet } from 'svelte'
  import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon'
  import { Button } from '$lib/components/ui/button'
  import { Checkbox } from '$lib/components/ui/checkbox'
  import { Input } from '$lib/components/ui/input'
  import { selectTriggerClass } from '$lib/components/ui/select'
  import * as Popover from '$lib/components/ui/popover'
  import * as Sheet from '$lib/components/ui/sheet'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { IsMobile } from '$lib/hooks/is-mobile.svelte'
  import { cn } from '$lib/utils'
  import { useTranslator } from '$lib/i18n/context'
  import BottomSheet from './BottomSheet.svelte'

  let {
    label,
    hint,
    all,
    future,
    options,
    value = $bindable(),
    summary,
    icon,
    footer
  }: {
    label: string
    hint: string
    all: string
    future: string
    options: readonly { id: T; label: string; detail?: string; mono?: boolean }[]
    value: T[] | null
    summary: Snippet
    icon: Snippet<[T]>
    footer?: Snippet
  } = $props()
  const t = useTranslator()
  const stack = useMobileStack()
  const mobile = new IsMobile()
  const prefix = $props.id()
  let open = $state(false)
  let search = $state('')
  $effect(() => {
    if (!open) search = ''
  })
  const filtered = $derived(options.filter((item) => item.label.toLowerCase().includes(search.trim().toLowerCase())))
  const selected = $derived(value ?? options.map((item) => item.id))
  const invalid = $derived(value?.length === 0)
  const row = 'flex items-center gap-2.5 rounded-item px-2 py-2 hover:bg-muted cursor-pointer max-md:min-h-12'
  const trigger = cn(selectTriggerClass, 'w-full min-w-0 max-md:min-h-11')
  function toggle(id: T, checked: boolean) {
    value = checked ? [...selected, id] : selected.filter((key) => key !== id)
  }
</script>

{#snippet content()}
  {#if options.length > 8}
    <Input
      type="search"
      bind:value={search}
      aria-label={$t('common.searchOptions')}
      placeholder={$t('common.searchOptions')}
      class="mb-2 shrink-0"
    />
  {/if}
  <div role="group" aria-label={label} class="min-h-0 overflow-y-auto overscroll-contain">
    <label class={row}>
      <Checkbox
        checked={value === null}
        indeterminate={!!value?.length}
        onCheckedChange={(checked) => (value = checked ? null : [])}
      />
      <span>{all}<small class="block text-xs text-muted-foreground">{future}</small></span>
    </label>
    <hr class="my-1" />
    {#each filtered as item (item.id)}
      {@const checked = selected.includes(item.id)}
      <label class={row} for={prefix + item.id}>
        <Checkbox id={prefix + item.id} {checked} onCheckedChange={(next) => toggle(item.id, next)} />
        {@render icon(item.id)}
        <span class="min-w-0" class:text-muted-foreground={!checked}>
          <span class="block truncate">{item.label}</span>
          {#if item.detail}<small class="block truncate text-xs text-muted-foreground" class:font-mono={item.mono}>
              {item.detail}
            </small>{/if}
        </span>
      </label>
    {:else}{#if search}
        <p role="status" class="p-2 text-muted-foreground">{$t('common.noMatchingOptions')}</p>{/if}
    {/each}
    {@render footer?.()}
  </div>
{/snippet}

<div class="grid min-w-0 gap-1.5">
  <span class="text-sm font-medium">{label}</span>
  {#if stack || mobile.current}
    <Sheet.Root bind:open>
      <Sheet.Trigger type="button" aria-label={label} aria-invalid={invalid} class={trigger}>
        <span class="truncate">{@render summary()}</span><CaretDownIcon class="text-muted-foreground" />
      </Sheet.Trigger>
      <BottomSheet dismiss={() => (open = false)}>
        <Sheet.Title class="flex min-h-11 items-center text-base">{label}</Sheet.Title>
        <Sheet.Description class="mb-2">{hint}</Sheet.Description>
        {@render content()}
        <Button class="mt-3 min-h-11 w-full" onclick={() => (open = false)}>{$t('common.done')}</Button>
      </BottomSheet>
    </Sheet.Root>
  {:else}
    <Popover.Root bind:open>
      <Popover.Trigger type="button" aria-label={label} aria-invalid={invalid} data-size="default" class={trigger}>
        <span class="truncate">{@render summary()}</span><CaretDownIcon class="text-muted-foreground" />
      </Popover.Trigger>
      <Popover.Content class="w-(--bits-popover-anchor-width) gap-0 p-1" aria-label={label}>
        {@render content()}
      </Popover.Content>
    </Popover.Root>
  {/if}
  <p class={invalid ? 'text-xs text-destructive' : 'text-xs text-muted-foreground'}>
    {invalid ? $t('mcp.required') : hint}
  </p>
</div>
