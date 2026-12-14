<script lang="ts">
  import MobileSwipeRow from '$lib/mobile/MobileSwipeRow.svelte'
  import { t } from '$lib/i18n'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import MinusIcon from 'phosphor-svelte/lib/MinusIcon'
  import ArrowCounterClockwiseIcon from 'phosphor-svelte/lib/ArrowCounterClockwiseIcon'
  import type { GitChangedFile } from '../../../api/types'
  import GitActionIcon from './GitActionIcon.svelte'
  import GitFileRow from './GitFileRow.svelte'
  import { changeKey } from './gitChanges'

  let { file, label, selected, touch, busy, onopen, onsheet, onstage, ondiscard }: {
    file: GitChangedFile; label: string; selected: boolean; touch: boolean; busy: boolean
    onopen: () => void; onsheet: () => void; onstage: () => void; ondiscard: () => void
  } = $props()
  const staged = $derived(file.group === 'staged')
  const action = $derived(staged ? 'unstage' : 'stage')
  const discardable = $derived(!staged && !file.path.endsWith('/'))
  const width = $derived(discardable ? 136 : 68)
  const enabled = $derived(!busy && file.group !== 'conflicted')
  let row: HTMLLIElement
  let actionsMounted = $state(false)
  $effect(() => {
    if (!touch || !enabled) return
    const button = row.querySelector('[data-git-row]')!
    button.setAttribute('aria-haspopup', 'dialog')
    return () => button.removeAttribute('aria-haspopup')
  })
</script>
<li bind:this={row} onpointerenter={() => actionsMounted = true} onfocusin={() => actionsMounted = true} class={['group/row relative', touch && 'overflow-hidden rounded-item']}>
  {#snippet content()}
    <GitFileRow {file} rowKey={changeKey(file)} {label} {selected} {onopen} />
  {/snippet}
  {#if enabled && touch}
    <MobileSwipeRow {width} onhold={onsheet} oncontextmenu={onsheet} onfullswipe={onstage}>
      {#snippet actions()}
        {#if discardable}<button class="flex w-[68px] shrink-0 flex-col items-center justify-center bg-destructive text-xs font-medium text-white" onclick={ondiscard}><ArrowCounterClockwiseIcon class="size-[18px]" />{$t('git.discardShort')}</button>{/if}
        <button class="flex w-[68px] shrink-0 flex-col items-center justify-center bg-primary-solid text-xs font-medium text-primary-foreground" onclick={onstage}>
          {#if staged}<MinusIcon class="size-[18px]" />{:else}<PlusIcon class="size-[18px]" />{/if}{$t(`git.${action}`)}
        </button>
      {/snippet}
      {@render content()}
    </MobileSwipeRow>
    <button class="sr-only focus-visible:not-sr-only" aria-haspopup="dialog" aria-label={$t('git.fileActions', { path: file.path })} onclick={onsheet}>{$t('git.moreActions')}</button>
  {:else}
    {@render content()}
  {/if}
  {#if enabled && !touch && actionsMounted}
    <div class="absolute top-[3px] right-1 hidden gap-0.5 rounded-full bg-muted pl-2 group-focus-within/row:flex group-hover/row:flex">
      {#if discardable}<GitActionIcon action="discard" label={$t('git.discard')} path={file.path} onclick={ondiscard} />{/if}
      <GitActionIcon {action} label={$t(`git.${action}`)} path={file.path} onclick={onstage} />
    </div>
  {/if}
</li>
