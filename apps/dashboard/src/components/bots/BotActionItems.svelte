<script lang="ts">
  import type { Snippet } from 'svelte'
  import { t } from '$lib/i18n'
  import ArrowClockwiseIcon from 'phosphor-svelte/lib/ArrowClockwiseIcon'
  import PencilSimpleIcon from 'phosphor-svelte/lib/PencilSimpleIcon'
  import TrashIcon from 'phosphor-svelte/lib/TrashIcon'

  import ArchiveIcon from 'phosphor-svelte/lib/ArchiveIcon'
  import InfoIcon from 'phosphor-svelte/lib/InfoIcon'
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
    edit,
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
    edit?: () => void
    reload: () => void
    remove: () => void
    reloading?: boolean
    item: Snippet<[Action, Snippet]>
    separator: Snippet
  } = $props()
</script>

{#snippet editContent()}<PencilSimpleIcon />{$t('bots.edit')}{/snippet}
{#snippet reloadContent()}<ArrowClockwiseIcon />{$t('bots.reload')}{/snippet}
{#snippet deleteContent()}<TrashIcon />{$t('bots.delete')}{/snippet}

{#snippet detailContent()}<InfoIcon />{$t('bots.details')}{/snippet}
{#snippet archiveContent()}<ArchiveIcon />{$t(archived ? 'bots.unarchive' : 'bots.archive')}{/snippet}

{#if details}{@render item({ select: details }, detailContent)}{/if}
{#if !archived}
  {#if edit}{@render item({ select: edit }, editContent)}{/if}
  {@render item({ select: reload, disabled: reloading }, reloadContent)}
{/if}
{#if archive}{@render item({ select: archive, disabled: last && !archived }, archiveContent)}{/if}
{@render separator()}
{@render item({ select: remove, destructive: true }, deleteContent)}
