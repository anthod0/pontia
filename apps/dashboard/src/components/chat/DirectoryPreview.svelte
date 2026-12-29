<script lang="ts">
  import FolderIcon from 'phosphor-svelte/lib/FolderIcon'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import { t } from '$lib/i18n'
  import * as Empty from '$lib/components/ui/empty/index.js'
  import type { DirectoryListing } from '../../api/sessionFiles'
  import { fileKindOf } from './fileKind'
  import LocalPathOpener from './LocalPathOpener.svelte'

  let { sessionId, revealPath, listing, breadcrumbs, goBack }: {
    sessionId: string
    revealPath?: string
    listing: DirectoryListing
    breadcrumbs: string[]
    goBack: (steps: number) => void
  } = $props()
</script>

<nav aria-label={$t('files.folderPath')} class="flex flex-wrap items-center gap-1 border-b px-3 py-2 text-xs">
  <FolderIcon class="size-4 text-primary" weight="duotone" />
  {#each breadcrumbs as path, index (path)}
    {@const name = path.split('/').at(-1) || '/'}
    {#if index}<CaretRightIcon class="size-3 text-muted-foreground" />{/if}
    {#if index === breadcrumbs.length - 1}
      <span aria-current="page" class="max-w-full truncate px-1 font-medium" title={path}>{name}</span>
    {:else}
      <button type="button" class="max-w-full truncate rounded-item px-1 py-1 text-muted-foreground hover:bg-muted hover:text-foreground" title={path} onclick={() => goBack(breadcrumbs.length - 1 - index)}>{name}</button>
    {/if}
  {/each}
</nav>
<div class="min-h-0 flex-1 overflow-auto overscroll-contain p-2" data-file-preview-content>
  <LocalPathOpener {sessionId}>
    {#snippet children(open)}
      {#if listing.truncated}
        <p role="status" class="px-3 py-2 text-xs text-muted-foreground">{$t('files.folderTruncated', { count: listing.entries.length })}</p>
      {/if}
      {#if !listing.entries.length}
        <Empty.Root>
          <Empty.Header>
            <Empty.Media variant="icon"><FolderIcon /></Empty.Media>
            <Empty.Title>{$t('files.emptyFolder')}</Empty.Title>
          </Empty.Header>
        </Empty.Root>
      {:else}
        <ul>
          {#each listing.entries as entry (entry.path)}
            {@const folder = entry.kind === 'directory'}
            {@const kind = fileKindOf(entry.name)}
            <li>
              <button type="button" title={entry.name}
                aria-current={entry.path === revealPath ? 'true' : undefined}
                {@attach node => { if (entry.path === revealPath) node.scrollIntoView({ block: 'center' }) }}
                class="aria-[current=true]:bg-primary/10 aria-[current=true]:text-primary flex min-h-11 w-full items-center gap-3 rounded-item px-3 py-1.5 text-left text-sm hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring" onclick={() => open(entry.path, null, breadcrumbs)}>
                <span class={['grid size-8 shrink-0 place-items-center rounded-item', folder ? 'bg-primary/10 text-primary' : kind.tone]}>
                  {#if folder}<FolderIcon class="size-5" weight="duotone" /><span class="sr-only">{$t('files.folder')}</span>
                  {:else}<kind.icon class="size-5" weight="duotone" />{/if}
                </span>
                <bdi class="min-w-0 flex-1 truncate">{entry.name}</bdi>
                {#if folder}<CaretRightIcon class="size-4 shrink-0 text-muted-foreground" />{/if}
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    {/snippet}
  </LocalPathOpener>
</div>
