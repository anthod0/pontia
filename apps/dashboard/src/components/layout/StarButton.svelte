<script lang="ts">
  import StarIcon from 'phosphor-svelte/lib/StarIcon'
  import ArrowSquareOutIcon from 'phosphor-svelte/lib/ArrowSquareOutIcon'
  import { Button } from '$lib/components/ui/button'
  import { githubStar, repositoryUrl } from '$lib/githubStar.svelte'
  import { useTranslator } from '$lib/i18n/context'
  let {class: className, onstar}: {class?: string; onstar?: () => void} = $props()
  const t = useTranslator()
</script>

<Button href={repositoryUrl} target="_blank" rel="noopener" variant="outline" size="sm" class={className}
  onclick={() => { void githubStar.finish('clicked'); onstar?.() }}>
  <StarIcon />{$t('star.action')}<ArrowSquareOutIcon />
</Button>
