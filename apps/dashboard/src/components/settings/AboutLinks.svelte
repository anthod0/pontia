<script lang="ts">
  import ChangelogLink from './ChangelogLink.svelte'
  import type { Snippet } from 'svelte'
  import ArrowSquareOutIcon from 'phosphor-svelte/lib/ArrowSquareOutIcon'
  import ChatCircleDotsIcon from 'phosphor-svelte/lib/ChatCircleDotsIcon'
  import StarIcon from 'phosphor-svelte/lib/StarIcon'
  import { githubStar, repositoryUrl } from '$lib/githubStar.svelte'
  import { t } from '$lib/i18n'

  let { version, firstRow }: { version?: string | null; firstRow?: Snippet } = $props()
  const list = $derived(!!firstRow)
  const mode = import.meta.env.VITE_DASHBOARD_MODE === 'public' ? 'Public' : 'Local'
  const feedbackUrl = $derived.by(() => {
    const url = new URL(repositoryUrl + '/issues/new')
    const environment = 'Dashboard: ' + import.meta.env.VITE_PONTIA_VERSION + ' (' + mode + ')'
    url.searchParams.set('body', '\n\n---\n' + environment + (version ? '\npontiad: ' + version : ''))
    return url.href
  })
  const linkClass = $derived(list
    ? 'mobile-row last:border-b-0'
    : 'group -mx-1.5 inline-flex h-7 items-center gap-1.5 rounded-action px-1.5 text-13 text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/50 hover:[&>span]:underline decoration-current/40 underline-offset-3')
  const trailingClass = $derived(list ? 'ml-auto text-muted-foreground' : 'size-3 opacity-60')
</script>

<div class={list ? 'divide-y rounded-panel border bg-card px-3' : 'flex flex-wrap items-center gap-x-4'}>
  {@render firstRow?.()}
  <ChangelogLink class={list ? linkClass + ' justify-between' : linkClass} />
  {#if !list}<span aria-hidden="true" class="h-3 w-px bg-border"></span>{/if}
  <a href={repositoryUrl} target="_blank" rel="noopener" class={linkClass} onclick={() => void githubStar.finish('clicked')}>
    <StarIcon class={list ? 'text-warning' : 'size-4 text-warning group-hover:hidden'} />
    {#if !list}<StarIcon weight="fill" class="hidden size-4 text-warning group-hover:block" />{/if}
    <span>{$t('star.action')}</span><ArrowSquareOutIcon class={trailingClass} />
  </a>
  {#if !list}<span aria-hidden="true" class="h-3 w-px bg-border"></span>{/if}
  <a href={feedbackUrl} target="_blank" rel="noopener" class={linkClass}>
    <ChatCircleDotsIcon class={list ? 'text-muted-foreground' : 'size-4'} />
    <span>{$t('feedback.action')}</span><ArrowSquareOutIcon class={trailingClass} />
  </a>
</div>
