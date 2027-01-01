<script lang="ts">
  import * as ContextMenu from '$lib/components/ui/context-menu'
  import { copyText } from '$lib/copyText'
  import { toast } from 'svelte-sonner'
  import CopyIcon from 'phosphor-svelte/lib/CopyIcon'
  import FileTextIcon from 'phosphor-svelte/lib/FileTextIcon'
  import CrosshairSimpleIcon from 'phosphor-svelte/lib/CrosshairSimpleIcon'
  import QuotesIcon from 'phosphor-svelte/lib/QuotesIcon'
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button/index.js'
  import type { RecentFile } from '$lib/botRecentFiles'
  import { isImagePath } from '$lib/downloads/localFilePath'
  import { fileKindOf } from '../fileKind'

  /** Files opened before in a side panel, newest first, to open again. */
  let { files, onopen, onclear, actions, beforeAction }: {
    files: RecentFile[]
    actions?: (file: RecentFile) => { locate?: () => void; quote?: () => void }
    beforeAction?: () => Promise<void>
    onopen: (file: RecentFile) => void
    onclear: () => void
  } = $props()
  const id = $props.id()
  let locate = $state<(() => void) | undefined>()
  let quote = $state<(() => void) | undefined>()

  function prepare(file: RecentFile, name: string) {
    const handlers = actions?.(file)
    locate = handlers?.locate
    const editor = document.querySelector('[data-chat-shortcut-focus-target="true"][contenteditable="true"]')
    if (!editor) {
      quote = undefined
      return
    }
    quote = handlers?.quote ?? (() => {
      editor.dispatchEvent(new CustomEvent('quote-file', { detail: { path: file.path, name, kind: 'file' } }))
    })
  }

  async function run(action?: () => void) {
    await beforeAction?.()
    action?.()
  }

  async function copy(text: string) {
    if (await copyText(text)) toast.success($t('common.copied'), { duration: 1500 })
    else toast.error($t('files.copyFailed'), { duration: 6000 })
  }
</script>

<section class="min-h-0 flex-1 overflow-auto overscroll-contain p-3" aria-labelledby={id}>
  <div class="flex items-center justify-between gap-2 pb-1 pl-2">
    <h2 {id} class="text-xs font-medium text-muted-foreground">{$t('files.recent')}</h2>
    <Button variant="ghost" size="xs" onclick={onclear}>{$t('files.clearRecent')}</Button>
  </div>
  <ul>
    {#each files as recent (recent.path)}
      {@const slash = recent.path.lastIndexOf('/')}
      {@const name = recent.path.slice(slash + 1)}
      {@const kind = fileKindOf(name)}
      <li>
        {#snippet row(props: Record<string, unknown>)}
          <button {...props} type="button" class="data-[state=open]:bg-muted flex w-full items-center gap-3 rounded-item p-2 text-left outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring"
            title={recent.path} aria-label={$t('files.previewNamed', { name })} onclick={() => onopen(recent)}>
            <span class={['grid size-9 shrink-0 place-items-center rounded-item', kind.tone]}><kind.icon class="size-5" weight="duotone" /></span>
            <span class="min-w-0 flex-1">
              <span class="block truncate text-sm font-medium">{name}</span>
              {#if slash > 0}<span class="block truncate text-xs text-muted-foreground" dir="rtl"><bdi>{recent.path.slice(0, slash)}</bdi></span>{/if}
            </span>
          </button>
        {/snippet}
        {#if actions}
          <ContextMenu.Root onOpenChange={open => { if (open) prepare(recent, name) }}>
            <ContextMenu.Trigger>
              {#snippet child({ props })}{@render row(props)}{/snippet}
            </ContextMenu.Trigger>
            <ContextMenu.Content aria-label={name} class="w-44">
              <ContextMenu.Item disabled={!locate} onSelect={() => void run(locate)}>
                <CrosshairSimpleIcon />{$t('files.locate')}
              </ContextMenu.Item>
              <ContextMenu.Item disabled={!quote} onSelect={() => void run(quote)}><QuotesIcon />{isImagePath(recent.path) ? $t('bots.quoteImage') : $t('bots.quoteFile')}</ContextMenu.Item>
              <ContextMenu.Separator />
              <ContextMenu.Item onSelect={() => void copy(name)}><FileTextIcon />{$t('files.copyName')}</ContextMenu.Item>
              <ContextMenu.Item onSelect={() => void copy(recent.path)}><CopyIcon />{$t('files.copyPath')}</ContextMenu.Item>
            </ContextMenu.Content>
          </ContextMenu.Root>
        {:else}
          {@render row({})}
        {/if}
      </li>
    {/each}
  </ul>
</section>
