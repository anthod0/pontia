<script lang="ts">
  import { Combobox } from 'bits-ui'
  import CaretDownIcon from 'phosphor-svelte/lib/CaretDownIcon'
  import XIcon from 'phosphor-svelte/lib/XIcon'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import * as Select from '$lib/components/ui/select'
  import { useTranslator } from '$lib/i18n/context'

  let { label, optional, placeholder, items, value = $bindable() }: {
    label: string
    optional?: string
    placeholder: string
    items: string[]
    value: string[]
  } = $props()
  const t = useTranslator()
  const accessibleLabel = $derived(optional ? label + ' ' + optional : label)
  let input = $state<HTMLInputElement | null>(null)
  let open = $state(false)
  let search = $state('')
  const query = $derived(search.trim().toLowerCase())
  const matches = $derived(items.filter((item) => item.toLowerCase().includes(query)))
</script>

<div class="grid min-w-0 gap-1.5">
  <span class="font-medium text-heading">
    {label}
    {#if optional}<small class="font-normal text-muted-foreground">{optional}</small>{/if}
  </span>
  {#if value.length}
    <div class="flex min-w-0 flex-wrap gap-1.5">
      {#each value as item (item)}
        <Button
          variant="secondary"
          size="xs"
          class="max-w-full rounded-full pointer-coarse:h-8"
          aria-label={$t('common.removeOption', { item })}
          title={item}
          onclick={() => {
            value = value.filter((selected) => selected !== item)
            input?.focus()
          }}
        >
          <span class="truncate">{item}</span>
          <XIcon class="text-muted-foreground" />
        </Button>
      {/each}
    </div>
  {/if}
  <Combobox.Root
    type="multiple"
    bind:value
    bind:open
    onOpenChange={(next) => {
      if (!next) search = ''
    }}
  >
    <div class="relative">
      <Combobox.Input
        bind:ref={input}
        aria-label={accessibleLabel}
        autocomplete="off"
        placeholder={open || value.length ? $t('common.searchOptions') : placeholder}
        onclick={() => (open = true)}
        onkeydown={(event) => {
          if (event.key === 'Backspace' && !event.isComposing && !search && value.length) {
            event.preventDefault()
            value = value.slice(0, -1)
          }
        }}
        oninput={(event) => {
          open = true
          search = event.currentTarget.value
        }}
      >
        {#snippet child({ props })}
          <Input {...props} value={search} class="truncate pr-9 pointer-coarse:h-11" />
        {/snippet}
      </Combobox.Input>
      <Combobox.Trigger aria-label={accessibleLabel} class="absolute inset-y-0 right-0 px-2">
        <CaretDownIcon class="size-4 text-muted-foreground" />
      </Combobox.Trigger>
    </div>
    <Combobox.Portal>
      <Combobox.Content
        side="bottom"
        sideOffset={4}
        collisionPadding={8}
        class="z-(--layer-menu) max-h-[min(12rem,var(--bits-combobox-content-available-height))] w-(--bits-combobox-anchor-width) rounded-panel border bg-popover text-popover-foreground"
      >
        <Combobox.Viewport class="overscroll-contain p-1">
          {#each matches as item (item)}
            <Select.Item value={item} label={item} class="break-all">{item}</Select.Item>
          {:else}
            <p role="status" class="p-2 text-muted-foreground">{$t('common.noMatchingOptions')}</p>
          {/each}
        </Combobox.Viewport>
      </Combobox.Content>
    </Combobox.Portal>
  </Combobox.Root>
</div>
