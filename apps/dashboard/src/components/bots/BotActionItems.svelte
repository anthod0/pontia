<script lang="ts">
  import type { Snippet } from 'svelte'
  import { t } from '$lib/i18n'
  import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon'
  import TrashIcon from 'phosphor-svelte/lib/TrashIcon'

  import ArchiveIcon from 'phosphor-svelte/lib/ArchiveIcon'
  import GearIcon from 'phosphor-svelte/lib/GearIcon'
  type Action = {
    disabled?: boolean
    destructive?: boolean
    select: () => void
  }

  let {
    details,
    archive,
    archived = false,
    last = false,
    reload,
    remove,
    reloading = false,
    item,
    separator,
  }: {
    details?: () => void
    archive?: () => void
    archived?: boolean
    last?: boolean
    reload: () => void
    remove: () => void
    reloading?: boolean
    item: Snippet<[Action, Snippet]>
    separator: Snippet
  } = $props()
</script>

{#snippet reloadContent()}<ArrowClockwiseIcon />{$t('bots.reload')}{/snippet}
{#snippet deleteContent()}<TrashIcon />{$t('bots.delete')}{/snippet}

{#snippet settingsContent()}<GearIcon />{$t('bots.settings')}{/snippet}
{#snippet archiveContent()}<ArchiveIcon />{$t(archived ? 'bots.unarchive' : 'bots.archive')}{/snippet}

{#if details}{@render item({ select: details }, settingsContent)}{/if}
{#if !archived}
  {@render item({ select: reload, disabled: reloading }, reloadContent)}
{/if}
{#if archive}{@render item({ select: archive, disabled: last && !archived }, archiveContent)}{/if}
{@render separator()}
{@render item({ select: remove, destructive: true }, deleteContent)}
