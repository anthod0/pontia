<script lang="ts">
  import HashIcon from 'phosphor-svelte/lib/HashIcon'
  import { t } from '$lib/i18n'

  let { title, id, class: spacing }: { title: string; id: string; class: string } = $props()
</script>

<div class={['flex min-w-0 shrink-0 items-center gap-1.5 text-13 leading-5 text-muted-foreground', spacing]} {title}>
  <HashIcon weight="bold" class="size-3.5 shrink-0 text-primary" aria-hidden="true" />
  <span class="truncate" aria-hidden="true">{title}</span>
  <span {id} class="sr-only">{$t('bots.toTopic', { topic: title })}</span>
</div>
