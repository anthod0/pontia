<script lang="ts">
  import { isConnected } from './model'
  import { currentLocale, t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { Badge } from '$lib/components/ui/badge'
  import type { McpServerInput, McpServerView } from '../../api/types'
  import PresetMonogram from './PresetMonogram.svelte'
  import { base } from '$app/paths'
  import * as Tabs from '$lib/components/ui/tabs'
  import { Input } from '$lib/components/ui/input'
  import MagnifyingGlassIcon from 'phosphor-svelte/lib/MagnifyingGlassIcon'
  import GuidedSetupDialog from './GuidedSetupDialog.svelte'
  import { type Card, type GuidedCard, cardsForLocale, categories, indexServers, loadCatalog, presetInput } from './catalog'

  let { servers, busy, connect, edit, saveSecret }: {
    servers: McpServerView[]
    busy: boolean
    saveSecret: (input: McpServerInput) => Promise<string>
    connect: (target: McpServerInput | string) => void
    edit: (server: McpServerView) => void
  } = $props()

  let guided = $state.raw<GuidedCard>()
  function start(card: Card, copy: Catalog) {
    if (card.setup.kind === 'guided_secret') guided = { ...card, title: cardTitle(card, copy), setup: card.setup }
    else connect(presetInput(card, servers))
  }

  const installed = $derived(indexServers(servers))
  const messages = $derived(loadCatalog($currentLocale))
  const orderedCards = $derived(cardsForLocale($currentLocale))
  const filters = ['all', ...categories] as const
  const pageSize = 12
  let page = $state(1)
  let category = $state('all')
  let search = $state('')
  type Catalog = Awaited<ReturnType<typeof loadCatalog>>
  function cardTitle(card: Card, copy: Catalog) {
    const titles: Partial<Record<Card["name"], string>> = copy.titles
    return titles[card.name] ?? card.title
  }
  function filteredCards(copy: Catalog) {
    const keywords: Partial<Record<Card["name"], string>> = copy.keywords
    const query = search.trim().toLowerCase()
    return orderedCards.filter(card => {
      if (category !== 'all' && category !== card.category) return false
      return !query || [cardTitle(card, copy), copy[card.category], copy.descriptions[card.name], keywords[card.name] ?? '']
        .some(value => value.toLowerCase().includes(query))
    })
  }
</script>

{#await messages then copy}
  {@const matches = filteredCards(copy)}
  {@const pageCount = Math.ceil(matches.length / pageSize)}
  <div class="mb-3 flex flex-wrap items-center justify-between gap-3">
    <h3 class="text-sm font-medium">{$t('mcp.quickConnect')}</h3>
    <div class="relative w-full sm:w-64">
      <MagnifyingGlassIcon class="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground" />
      <Input type="search" class="pl-9" aria-label={copy.search} placeholder={copy.search} bind:value={search} oninput={() => page = 1} />
    </div>
  </div>
  <Tabs.Root bind:value={category} onValueChange={() => page = 1} class="gap-4">
    <Tabs.List variant="line" class="max-w-full flex-wrap justify-start gap-y-3 group-data-horizontal/tabs:h-auto" aria-label={$t('mcp.quickConnect')}>
      {#each filters as filter (filter)}
        <Tabs.Trigger class="h-7 flex-none px-2 text-xs" value={filter}>{copy[filter]}</Tabs.Trigger>
      {/each}
    </Tabs.List>
    <Tabs.Content value={category} class="grid grid-cols-[repeat(auto-fill,minmax(min(100%,17rem),1fr))] gap-3">
      {#each matches.slice((page - 1) * pageSize, page * pageSize) as preset (preset.name)}
        {@const server = installed.get(preset.name)}
        {@const status = server?.oauth?.status}
        {@const connected = server?.auth_mode === 'none' || isConnected(status)}
        {@const icon = `${base}/mcp-icons/${preset.name}.svg`}
        <div class="flex flex-wrap items-center gap-2 rounded-panel border bg-card p-3">
          {#if typeof preset.icon !== 'string'}
            <PresetMonogram icon={preset.icon} />
          {:else if preset.icon === 'mono'}
            <span aria-hidden="true" class="size-8 bg-current mask-contain mask-center mask-no-repeat" style:mask-image={`url("${icon}")`}></span>
          {:else}
            <img src={icon} alt="" loading="lazy" class={['size-8 object-contain', preset.icon === 'badge' && 'rounded-action dark:bg-white dark:p-0.5']} />
          {/if}
          <div class="grid flex-1 gap-1">
            <span class="text-sm font-medium">{cardTitle(preset, copy)}</span>
            {#if connected}
              <Badge variant="secondary">{$t('mcp.presetConnected')}</Badge>
            {:else}
              <span class="text-xs text-muted-foreground">{preset.hostname}</span>
            {/if}
          </div>
          {#if server && connected}
            <Button variant="outline" size="sm" disabled={busy} onclick={() => edit(server)}>{$t('mcp.manage')}</Button>
          {:else}
            <Button variant="outline" size="sm" disabled={busy} onclick={() => server ? connect(server.id) : start(preset, copy)}>
              {$t(!server ? 'mcp.connect' : !status || status === 'unauthenticated' ? 'mcp.finishLogin' : 'mcp.reconnect')}
            </Button>
          {/if}
          <span class="w-full text-xs text-muted-foreground">{copy.descriptions[preset.name]}</span>
        </div>
      {:else}
        <p role="status" class="text-sm text-muted-foreground">{copy.empty}</p>
      {/each}
    </Tabs.Content>
  </Tabs.Root>
  {#if pageCount > 1}
    <nav aria-label={copy.pagination} class="mt-4 flex flex-wrap items-center justify-center gap-1">
      <Button size="sm" variant="ghost" disabled={page === 1} onclick={() => page--}>{copy.previous}</Button>
      {#each Array(pageCount) as _, index (index)}
        {@const number = index + 1}
        <Button size="icon-sm" variant={page === number ? 'default' : 'ghost'}
          aria-current={page === number ? 'page' : undefined} onclick={() => page = number}>
          {number}
        </Button>
      {/each}
      <Button size="sm" variant="ghost" disabled={page === pageCount} onclick={() => page++}>{copy.next}</Button>
    </nav>
  {/if}
  {#if guided}
    {@const preset = guided}
    <GuidedSetupDialog {preset} copy={copy.guided} {busy}
      login={oauth => connect({ ...presetInput(preset, servers), oauth })}
      save={fields => saveSecret({ ...presetInput(preset, servers), ...fields })}
      dismiss={() => guided = undefined} />
  {/if}
{/await}
