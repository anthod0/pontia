<script lang="ts">
  import ArrowSquareOutIcon from 'phosphor-svelte/lib/ArrowSquareOutIcon'
  import { currentLocale, t, type Locale } from '$lib/i18n'

  let {
    detail,
    class: linkClass = 'inline-flex items-center gap-1 underline underline-offset-3',
  }: { detail?: string | null; class?: string } = $props()
  const prefixes = { en: '', ja: '/ja', 'zh-CN': '/zh-Hans' } satisfies Record<Locale, string>
</script>

{#if detail}<p>{detail}</p>{/if}
<a href={`https://pontia.dev${prefixes[$currentLocale]}/changelog`} target="_blank" rel="noopener noreferrer" class={linkClass}>
  <span>{$t('about.changelog')}</span><ArrowSquareOutIcon aria-hidden="true" class="size-3 opacity-60" />
</a>
