<script module lang="ts">
  export async function parse(data: ArrayBuffer, format: 'xlsx' | 'docx') {
    if (format === 'xlsx') return (await import('../../features/chat/workbook')).workbook(data)
    return (await import('../../features/chat/word')).word(data)
  }
</script>

<script lang="ts">
  import * as Table from '$lib/components/ui/table'
  import * as Tabs from '$lib/components/ui/tabs'
  import { useTranslator } from '$lib/i18n/context'

  const t = useTranslator()
  let { document }: { document: Awaited<ReturnType<typeof parse>> } = $props()
  let selected = $state('')
</script>

{#if typeof document === 'string'}
  <div data-file-preview-content class="min-h-0 flex-1 overflow-auto overscroll-contain">
    <article class="mx-auto max-w-3xl p-5 text-sm leading-7 wrap-anywhere sm:p-8">{@html document || $t('files.emptyFile')}</article>
  </div>
{:else}
  {@const name = selected || document.names[0]}
  {@const sheet = document.sheet(name)}
  <Tabs.Root value={name} onValueChange={value => selected = value} class="min-h-0 min-w-0 flex-1 gap-0">
    <div class="shrink-0 overflow-x-auto border-b p-2">
      <Tabs.List>
        {#each document.names as title (title)}
          <Tabs.Trigger value={title}>{title}</Tabs.Trigger>
        {/each}
      </Tabs.List>
    </div>
    {#key name}
      <Tabs.Content value={name} class="min-h-0 overflow-auto overscroll-contain [&>[data-slot=table-container]]:overflow-visible" data-file-preview-content>
        <p class="px-3 py-2 text-xs text-muted-foreground">
          {$t('files.tableSize', { rows: sheet.rowCount, columns: sheet.columnCount })}
          {#if sheet.rows.length < sheet.rowCount || sheet.columns.length < sheet.columnCount}
            {$t('files.tableLimit', { rows: sheet.rows.length, columns: sheet.columns.length })}
          {/if}
        </p>
        <Table.Root class="w-max min-w-full tabular-nums">
          <Table.Header class="sticky top-0 z-10 bg-muted">
            <Table.Row>
              <Table.Head class="w-10" />
              {#each sheet.columns as column (column)}
                <Table.Head class="border-l text-center">{column}</Table.Head>
              {/each}
            </Table.Row>
          </Table.Header>
          <Table.Body>
            {#each sheet.rows as row, index (index)}
              <Table.Row>
                <Table.Head scope="row" class="sticky left-0 bg-muted text-center text-xs text-muted-foreground">{index + 1}</Table.Head>
                {#each row as cell, i (i)}
                  <Table.Cell class="max-w-80 min-w-24 border-l px-3 whitespace-pre-wrap wrap-anywhere">{cell}</Table.Cell>
                {/each}
              </Table.Row>
            {/each}
          </Table.Body>
        </Table.Root>
      </Tabs.Content>
    {/key}
  </Tabs.Root>
{/if}

<style>
  article :global(:is(h1,h2,h3,h4,h5,h6)) { font-weight: 600; line-height: 1.3; margin-bottom: .6em; }
  article :global(h1) { font-size: 1.75rem; }
  article :global(h2) { font-size: 1.25rem; }
  article :global(:is(p,ol,ul,table)) { margin-bottom: 1em; }
  article :global(ul) { list-style: disc; padding-left: 1.5em; }
  article :global(ol) { list-style: decimal; padding-left: 1.5em; }
  article :global(table) { width: 100%; }
  article :global(:is(th,td)) { border: 1px solid var(--border); padding: .35em .75em; }
  article :global(:is(th,td) p) { margin: 0; }
</style>
