<script lang="ts">
  import type { Snippet } from 'svelte'
  import DownloadSimpleIcon from 'phosphor-svelte/lib/DownloadSimpleIcon'
  import { Button } from '$lib/components/ui/button'
  import { triggerSave } from '$lib/downloads/save'
  import { t } from '$lib/i18n'
  import { tableCsv } from './markdownTable'

  let { children, root, path, disabled }: {
    children?: Snippet
    root: HTMLDivElement | null
    path: string | null
    disabled: boolean
  } = $props()

  let table: HTMLTableElement

  function download() {
    if (!root || disabled) return
    const tables = root.querySelectorAll('[data-markdown-table] > table')
    const number = Array.from(tables).indexOf(table) + 1
    const stem = path?.split('/').pop()?.replace(/\.[^.]+$/, '')
    triggerSave(tableCsv(table), `${stem ? stem + '-' : ''}table-${number}.csv`)
  }
</script>

<div data-markdown-table class="w-fit min-w-0 max-w-full">
  <div class="mb-1 flex justify-end">
    <Button variant="ghost" size="icon-xs" class="text-muted-foreground focus-visible:text-foreground max-md:size-10 pointer-coarse:size-10"
      title={$t('chat.downloadCsv')} aria-label={$t('chat.downloadCsv')} {disabled} onclick={download}>
      <DownloadSimpleIcon class="size-4" />
    </Button>
  </div>
  <table bind:this={table} class="my-0!">{@render children?.()}</table>
</div>
