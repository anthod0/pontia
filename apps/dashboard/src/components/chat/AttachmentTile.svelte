<script module lang="ts">
  export function formatSize(bytes: number) {
    const units = ['B', 'KB', 'MB', 'GB']
    let value = bytes
    let unit = 0
    while (value >= 1024 && unit < units.length - 1) { value /= 1024; unit++ }
    return `${unit === 0 ? value : value.toFixed(value < 10 ? 1 : 0)} ${units[unit]}`
  }
</script>

<script lang="ts">
  import type { Snippet } from 'svelte'
  import { useTranslator } from '$lib/i18n/context'
  import KeyIcon from 'phosphor-svelte/lib/KeyIcon'
  import { fileKind, fileKindOf } from './fileKind'
  import XIcon from 'phosphor-svelte/lib/XIcon'

  const t = useTranslator()

  let { name, size, thumbnail, secret, failed = false, disabled = false, title, children, onpreview, onremove }: {
    name: string
    size: number
    thumbnail?: string
    secret?: boolean
    failed?: boolean
    disabled?: boolean
    title?: string
    children?: Snippet
    onpreview: (src: string) => void
    onremove: () => void
  } = $props()
  const kind = $derived(fileKindOf(name))
  const unknownKind = fileKind('')
  function extension(name: string) {
    const dot = name.lastIndexOf('.')
    return dot > 0 ? name.slice(dot + 1) : ''
  }
</script>

<li class="relative size-16 shrink-0" title={title ?? `${name}\n${formatSize(size)}`}>
  <div class={['relative size-full overflow-hidden rounded-item', failed ? 'bg-destructive/10' : 'bg-muted']}>
    {#if secret}
      <div class="flex size-full flex-col items-center justify-center gap-1 text-muted-foreground">
        <KeyIcon class="size-6" />
        <span class="max-w-full truncate px-1.5 text-10 font-semibold leading-none">{name}</span>
      </div>
    {:else if thumbnail}
      <button type="button" class="block size-full cursor-zoom-in rounded-item focus-visible:outline-ring focus-visible:-outline-offset-2" aria-label={$t('files.enlargeNamed', { name })} onclick={() => onpreview(thumbnail!)}>
        <img src={thumbnail} alt={name} class="size-full object-cover" draggable="false" />
      </button>
    {:else}
      {@const Icon = kind.icon}
      {@const ext = extension(name)}
      <div class={['flex size-full flex-col items-center justify-center gap-1', failed ? 'text-destructive' : kind === unknownKind ? 'text-muted-foreground' : kind.tone]}>
        <Icon class="size-6" />
        {#if ext}<span class="max-w-full truncate px-1 text-10 font-semibold uppercase leading-none tracking-wide">{ext}</span>{/if}
      </div>
    {/if}
    {@render children?.()}
  </div>
  <button type="button" class="absolute -right-1.5 -top-1.5 z-10 grid size-5 place-items-center rounded-full bg-neutral-900/85 text-white shadow-sm ring-2 ring-background outline-none transition-colors before:absolute before:-inset-2 hover:bg-neutral-900 focus-visible:ring-ring dark:bg-neutral-950/90 dark:ring-white/25 dark:hover:bg-neutral-950 disabled:pointer-events-none disabled:opacity-50" {disabled} aria-label={$t('files.removeAttachment', { name })} title={$t('common.remove')} onclick={onremove}><XIcon class="size-3" weight="bold" /></button>
</li>
