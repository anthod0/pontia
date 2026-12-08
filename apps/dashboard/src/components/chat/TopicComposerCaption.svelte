<script lang="ts">
  import HashIcon from 'phosphor-svelte/lib/HashIcon'
  import { t } from '$lib/i18n'

  let { title, id, class: spacing }: { title: string; id: string; class?: string } = $props()
</script>

<div class={['flex min-w-0 shrink-0 items-center gap-1.5 text-13 leading-5 text-muted-foreground', spacing]} {title}>
  <span class="inline-grid w-3 shrink-0 place-items-center" aria-hidden="true"><HashIcon weight="bold" class="size-3.5 text-primary" /></span>
  <span class="truncate" aria-hidden="true">{title}</span>
  <span {id} class="sr-only">{$t('bots.toTopic', { topic: title })}</span>
</div>
