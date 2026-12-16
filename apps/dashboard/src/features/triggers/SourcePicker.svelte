<script lang="ts">
  import { t } from '$lib/i18n'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import { Input } from '$lib/components/ui/input'
  import * as Popover from '$lib/components/ui/popover'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import Github from 'phosphor-svelte/lib/GithubLogoIcon'
  import Gauge from 'phosphor-svelte/lib/GaugeIcon'
  import Hook from 'phosphor-svelte/lib/WebhooksLogoIcon'
  import Check from 'phosphor-svelte/lib/CheckIcon'
  import CaretUpDown from 'phosphor-svelte/lib/CaretUpDownIcon'
  import Lock from 'phosphor-svelte/lib/LockIcon'
  import Search from 'phosphor-svelte/lib/MagnifyingGlassIcon'
  import type { Trigger } from '../../api/triggers'

  type Kind = Trigger['source_kind']
  let {
    value,
    readonly,
    disabled,
    onchange,
  }: {
    value: Kind
    readonly: boolean
    disabled: boolean
    onchange: (kind: Kind) => void
  } = $props()
  const uid = $props.id()
  const sources = $derived({
    github: {
      group: $t('trigger.codeGroup'),
      icon: Github,
      name: $t('github.name'),
      hint: $t('github.hint'),
      keywords: 'github git issue pr pull request release actions ci workflow push',
    },
    system_load: {
      group: $t('trigger.deviceGroup'),
      icon: Gauge,
      name: $t('trigger.load'),
      hint: $t('trigger.loadHint'),
      keywords: 'cpu memory disk load ' + $t('trigger.loadKeywords'),
    },
    webhook: {
      group: $t('trigger.genericGroup'),
      icon: Hook,
      name: 'Webhook',
      hint: $t('hook.hint'),
      keywords: 'http hmac ' + $t('trigger.webhookKeywords'),
    },
  })
  let open = $state(false)
  let query = $state('')
  const term = $derived(query.trim().toLowerCase())
  const matches = $derived(
    (Object.keys(sources) as Kind[]).filter((kind) => {
      const { group, name, hint, keywords } = sources[kind]
      return [group, name, hint, keywords].some((field) => field.toLowerCase().includes(term))
    }),
  )
  const groups = $derived(Map.groupBy(matches, (kind) => sources[kind].group))
  const options = $derived(matches.length ? Array.from(groups.values()).flat() : (['webhook'] as Kind[]))
  let active = $derived<Kind>(!term && options.includes(value) ? value : options[0])
  function choose(kind: Kind) {
    open = false
    if (kind !== value) onchange(kind)
  }
  function keydown(event: KeyboardEvent) {
    if (event.isComposing) return
    if (event.key === 'Enter') {
      event.preventDefault()
      choose(active)
    }
    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return
    event.preventDefault()
    const delta = event.key === 'ArrowDown' ? 1 : -1
    active = options[(options.indexOf(active) + delta + options.length) % options.length]
    document.getElementById(uid + active)?.scrollIntoView?.({ block: 'nearest' })
  }
  const trigger = $derived({
    disabled,
    class:
      'group flex w-full items-center gap-3 rounded-field border border-foreground/16 bg-background p-2.5 pl-3 text-left shadow-xs outline-none transition-colors data-[state=closed]:enabled:hover:border-foreground/30 focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/50 disabled:cursor-not-allowed disabled:opacity-50 data-[state=open]:border-primary data-[state=open]:ring-3 data-[state=open]:ring-ring/22',
    onclick: () => {
      query = ''
      active = value
    },
  })
</script>

{#snippet details(kind: Kind)}
  {@const source = sources[kind]}
  <span class="grid size-10 shrink-0 place-items-center rounded-item bg-muted text-foreground">
    <source.icon size={22} />
  </span>
  <span class="flex-1">
    <span class="block text-sm font-semibold">{source.name}</span>
    <span class="block text-sm text-muted-foreground">{source.hint}</span>
  </span>
{/snippet}
{#snippet summary()}
  {@render details(value)}
  <span class="sr-only">{$t('trigger.changeSource')}</span>
  <span
    class="grid size-8 shrink-0 place-items-center rounded-item group-hover:bg-muted group-data-[state=open]:bg-primary/16 group-data-[state=open]:text-primary"
  >
    <CaretUpDown size={18} weight="bold" />
  </span>
{/snippet}
{#snippet menu()}
  <div class="relative shrink-0">
    <Search class="absolute top-1/2 left-3 -translate-y-1/2 text-muted-foreground" />
    <Input
      role="combobox"
      aria-expanded="true"
      aria-controls={uid}
      aria-activedescendant={uid + active}
      aria-label={$t('trigger.searchSources')}
      placeholder={$t('trigger.searchSources')}
      class="bg-muted pl-9 max-md:h-11"
      bind:value={query}
      onkeydown={keydown}
    />
  </div>
  <div
    role="listbox"
    aria-label={$t('trigger.source')}
    id={uid}
    class="min-h-0 max-h-[50dvh] overflow-y-auto overscroll-contain"
  >
    {#each groups as [label, kinds]}
      <div role="group" aria-label={label}>
        <p class="px-2 pt-3 pb-1 text-xs font-medium text-muted-foreground">{label}</p>
        {#each kinds as kind}
          <button
            role="option"
            id={uid + kind}
            aria-selected={value === kind}
            tabindex="-1"
            class={[
              'flex w-full items-center gap-3 rounded-item p-2 text-left',
              active === kind && 'bg-accent',
            ]}
            onpointermove={() => (active = kind)}
            onclick={() => choose(kind)}
          >
            {@render details(kind)}
            {#if value === kind}<Check weight="bold" class="text-primary" />{/if}
          </button>
        {/each}
      </div>
    {:else}
      <p role="status" class="pt-6 text-center text-sm text-muted-foreground">{$t('trigger.noSources')}</p>
      <button
        role="option"
        aria-selected="false"
        id={uid + 'webhook'}
        tabindex="-1"
        class="mx-auto flex items-center gap-2 p-3 text-sm font-medium hover:underline"
        onclick={() => choose('webhook')}
      >
        <Hook />{$t('trigger.useWebhook')}
      </button>
    {/each}
  </div>
{/snippet}

{#if readonly}
  {@const selected = sources[value]}
  <div class="flex flex-wrap items-center gap-2">
    <selected.icon size={20} /><strong>{selected.name}</strong>
    <span class="flex items-center gap-1 text-13 text-muted-foreground">
      <Lock />{$t('trigger.typeLocked')}
    </span>
  </div>
{:else if isMobileShell()}
  <Sheet.Root bind:open>
    <Sheet.Trigger {...trigger}>{@render summary()}</Sheet.Trigger>
    <BottomSheet
      dismiss={() => (open = false)}
      class="max-h-[85dvh] overflow-hidden"
      onOpenAutoFocus={(e) => e.preventDefault()}
    >
      <Sheet.Title class="mb-3">{$t('trigger.changeSource')}</Sheet.Title>
      {@render menu()}
    </BottomSheet>
  </Sheet.Root>
{:else}
  <Popover.Root bind:open>
    <Popover.Trigger {...trigger}>{@render summary()}</Popover.Trigger>
    <Popover.Content
      aria-label={$t('trigger.changeSource')}
      sideOffset={10}
      align="start"
      class="w-(--bits-popover-anchor-width) gap-0 shadow-lg"
    >
      {@render menu()}
    </Popover.Content>
  </Popover.Root>
{/if}
