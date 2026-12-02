<script lang="ts">
  import GlobeIcon from 'phosphor-svelte/lib/GlobeIcon'
  import { Button } from '$lib/components/ui/button/index.js'
  import { t } from '$lib/i18n'
  import type { LocalhostPreviewTarget } from '$lib/localhostPreview'

  let { previews, onopen, onclear }: {
    previews: LocalhostPreviewTarget[]
    onopen: (preview: LocalhostPreviewTarget) => void
    onclear: () => void
  } = $props()
  const id = $props.id()
</script>

<section class="min-h-0 flex-1 overflow-auto overscroll-contain p-3" aria-labelledby={id}>
  <div class="flex items-center justify-between gap-2 pb-1 pl-2">
    <h2 {id} class="text-xs font-medium text-muted-foreground">{$t('preview.recent')}</h2>
    <Button variant="ghost" size="xs" onclick={onclear}>{$t('preview.clearRecent')}</Button>
  </div>
  <ul>
    {#each previews as recent (recent.rawHref)}
      {@const url = new URL(recent.rawHref)}
      {@const location = url.pathname + url.search + url.hash}
      <li>
        <button type="button" class="flex w-full items-center gap-3 rounded-item p-2 text-left outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring"
          title={recent.rawHref} aria-label={$t('preview.openNamed', { address: recent.rawHref })} onclick={() => onopen(recent)}>
          <span class="grid size-9 shrink-0 place-items-center rounded-item bg-muted text-muted-foreground"><GlobeIcon class="size-5" weight="duotone" /></span>
          <span class="min-w-0 flex-1">
            <span class="block truncate text-sm font-medium">{url.host}</span>
            <span class="block truncate text-xs text-muted-foreground">{location}</span>
          </span>
        </button>
      </li>
    {/each}
  </ul>
</section>
