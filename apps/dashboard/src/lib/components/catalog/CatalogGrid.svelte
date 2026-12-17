<script lang="ts" generics="T extends { name: string; category: string | null }">
  import { onMount, type Snippet } from 'svelte'
  import { Button } from '$lib/components/ui/button'
  import * as Tabs from '$lib/components/ui/tabs'
  import { Input } from '$lib/components/ui/input'
  import MagnifyingGlassIcon from 'phosphor-svelte/lib/MagnifyingGlassIcon'

  let {
    cards,
    title,
    filters,
    copy,
    fields,
    card,
    empty,
    focus = false,
  }: {
    cards: readonly T[]
    title: string
    filters: { value: string; label: string }[]
    copy: { search: string; pagination: string; previous: string; next: string }
    fields: (entry: T) => string[]
    card: Snippet<[T]>
    empty: Snippet<[string]>
    focus?: boolean
  } = $props()
  let input = $state<HTMLInputElement | null>(null)
  onMount(() => {
    if (focus) input?.focus({ preventScroll: true })
  })
  const pageSize = 12
  let page = $state(1)
  let category = $state('all')
  let search = $state('')

  const query = $derived(search.trim().toLowerCase())
  const matches = $derived(
    cards.filter(
      (entry) =>
        (category === 'all' || !entry.category || entry.category === category) &&
        (!query || fields(entry).some((field) => field.toLowerCase().includes(query))),
    ),
  )
  const pageCount = $derived(Math.ceil(matches.length / pageSize))
</script>

<div class="mb-3 flex flex-wrap items-center justify-between gap-3">
  <h3 class="text-sm font-medium">{title}</h3>
  <div class="relative w-full sm:w-64">
    <MagnifyingGlassIcon
      class="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground"
    />
    <Input
      type="search"
      bind:ref={input}
      class="pl-9"
      aria-label={copy.search}
      placeholder={copy.search}
      bind:value={search}
      oninput={() => (page = 1)}
    />
  </div>
</div>
<Tabs.Root bind:value={category} onValueChange={() => (page = 1)} class="gap-4">
  <Tabs.List
    variant="line"
    class="max-w-full overflow-x-auto overflow-y-hidden pb-[5px] sm:flex-wrap justify-start gap-y-3 group-data-horizontal/tabs:h-auto"
    aria-label={title}
  >
    {#each filters as filter (filter.value)}
      <Tabs.Trigger class="h-7 flex-none px-2 text-xs" value={filter.value}>{filter.label}</Tabs.Trigger>
    {/each}
  </Tabs.List>
  <Tabs.Content value={category} class="grid grid-cols-[repeat(auto-fill,minmax(min(100%,17rem),1fr))] gap-3">
    {#each matches.slice((page - 1) * pageSize, page * pageSize) as preset (preset.name)}
      {@render card(preset)}
    {:else}
      {@render empty(search.trim())}
    {/each}
  </Tabs.Content>
</Tabs.Root>
{#if pageCount > 1}
  <nav aria-label={copy.pagination} class="mt-4 flex flex-wrap items-center justify-center gap-1">
    <Button size="sm" variant="ghost" disabled={page === 1} onclick={() => page--}>{copy.previous}</Button>
    {#each Array(pageCount) as _, index (index)}
      {@const number = index + 1}
      <Button
        size="icon-sm"
        variant={page === number ? 'default' : 'ghost'}
        aria-current={page === number ? 'page' : undefined}
        onclick={() => (page = number)}
      >
        {number}
      </Button>
    {/each}
    <Button size="sm" variant="ghost" disabled={page === pageCount} onclick={() => page++}>
      {copy.next}
    </Button>
  </nav>
{/if}
