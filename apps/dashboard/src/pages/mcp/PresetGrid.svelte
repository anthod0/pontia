<script lang="ts">
  import type { AppEntry } from '$lib/attachmentBlocks'
  import { serverConnected, missingSecrets } from './model'
  import { currentLocale, t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { Badge } from '$lib/components/ui/badge'
  import type { McpServerInput, McpServerView } from '../../api/types'
  import CatalogGrid from '$lib/components/catalog/CatalogGrid.svelte'
  import CatalogIcon from '$lib/components/catalog/CatalogIcon.svelte'
  import GuidedSetupDialog from './GuidedSetupDialog.svelte'
  import { type Card, type GuidedCard, cardsForLocale, categories, indexServers, loadCatalog, presetInput } from './catalog'

  let { servers, busy, connect, edit, saveSecret, entries }: {
    servers: McpServerView[]
    busy: boolean
    saveSecret: (input: McpServerInput) => Promise<string>
    connect: (target: McpServerInput | string) => void
    entries?: AppEntry[]
    edit?: (server: McpServerView) => void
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
  type Catalog = Awaited<ReturnType<typeof loadCatalog>>
  function cardTitle(card: Card, copy: Catalog) {
    const titles: Partial<Record<Card["name"], string>> = copy.titles
    return titles[card.name] ?? card.title
  }
</script>

{#await messages then copy}
  {@const keywords: Partial<Record<Card["name"], string>> = copy.keywords}
  {#if entries}
    {#each entries as entry}
      {@const preset = orderedCards.find(card => card.name === entry.id)}
      {#if preset}
        {@const server = installed.get(preset.name)}
        <div class="flex w-full max-w-md items-center gap-3 rounded-panel border bg-card p-3 text-card-foreground">
          <CatalogIcon name={preset.name} icon={preset.icon}/>
          <div class="grid min-w-0 flex-1 gap-0.5 [overflow-wrap:anywhere]">
            <span class="text-sm font-medium">{cardTitle(preset, copy)}</span>
            <span class="text-xs text-muted-foreground">{entry.note ?? copy.descriptions[preset.name]}</span>
          </div>
          {#if serverConnected(server)}
            <Badge variant="secondary">{$t('mcp.presetConnected')}</Badge>
          {:else}
            <Button size="sm" disabled={busy} onclick={() => server ? connect(server.id) : start(preset, copy)}>{$t('mcp.connect')}</Button>
          {/if}
        </div>
      {/if}
    {/each}
  {:else}
  <CatalogGrid cards={orderedCards} title={$t('mcp.quickConnect')} {copy}
    filters={filters.map(value => ({value,label:copy[value]}))}
    fields={entry => [cardTitle(entry,copy),copy[entry.category],copy.descriptions[entry.name],keywords[entry.name] ?? '']}>
    {#snippet card(preset)}
        {@const server = installed.get(preset.name)}
        {@const status = server?.oauth?.status}
        {@const connected = serverConnected(server)}
        <div class="flex flex-wrap items-center gap-2 rounded-panel border bg-card p-3">
          <CatalogIcon name={preset.name} icon={preset.icon}/>
          <div class="grid flex-1 gap-1">
            <span class="text-sm font-medium">{cardTitle(preset, copy)}</span>
            {#if connected}
              <Badge variant="secondary">{$t('mcp.presetConnected')}</Badge>
            {:else}
              <span class="text-xs text-muted-foreground">{preset.hostname}</span>
            {/if}
          </div>
          {#if server && (connected || !server.enabled || missingSecrets(server).length)}
            <Button variant="outline" size="sm" disabled={busy} onclick={() => edit?.(server)}>{$t('mcp.manage')}</Button>
          {:else}
            <Button variant="outline" size="sm" disabled={busy} onclick={() => server ? connect(server.id) : start(preset, copy)}>
              {$t(!server ? 'mcp.connect' : !status || status === 'unauthenticated' ? 'mcp.finishLogin' : 'mcp.reconnect')}
            </Button>
          {/if}
          <span class="w-full text-xs text-muted-foreground">{copy.descriptions[preset.name]}</span>
        </div>
    {/snippet}
    {#snippet empty()}<p role="status" class="text-sm text-muted-foreground">{copy.empty}</p>{/snippet}
  </CatalogGrid>
  {/if}
  {#if guided}
    {@const preset = guided}
    <GuidedSetupDialog {preset} copy={copy.guided} {busy}
      login={oauth => connect({ ...presetInput(preset, servers), oauth })}
      save={fields => saveSecret({ ...presetInput(preset, servers), ...fields })}
      dismiss={() => guided = undefined} />
  {/if}
{/await}
