<script lang="ts">
  import { onMount } from 'svelte'
  import { githubStar, today } from '$lib/githubStar.svelte'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import { useTranslator } from '$lib/i18n/context'
  import * as Tooltip from '$lib/components/ui/tooltip'
  import StarIcon from 'phosphor-svelte/lib/StarIcon'
  import XIcon from 'phosphor-svelte/lib/XIcon'
  import StarButton from './StarButton.svelte'
  import { useDashboardHost } from '../../device/hostContext'

  const host = useDashboardHost()
  const mobile = $derived(isMobileShell())
  let ready = $state(false)
  let modal = $state(false)
  let section = $state<HTMLElement>()
  let visible = $state(false)

  onMount(() => {
    const refresh = () => {
      modal = !!document.querySelector('[role="dialog"]:not([data-state="closed"]), [role="alertdialog"]:not([data-state="closed"]), dialog[open]')
      ready = !document.hidden
    }
    refresh()
    const observer = new MutationObserver(refresh)
    observer.observe(document.body, {subtree: true, childList: true, attributes: true, attributeFilter: ['open', 'role', 'data-state']})
    document.addEventListener('visibilitychange', refresh)
    return () => { observer.disconnect(); document.removeEventListener('visibilitychange', refresh) }
  })

  $effect(() => {
    void githubStar.checkDay($today)
  })
  $effect(() => {
    if (!section) return
    const observer = new IntersectionObserver(([entry]) => { visible = entry.isIntersecting })
    observer.observe(section)
    return () => { observer.disconnect(); visible = false }
  })
  $effect(() => {
    if (ready && !modal && visible && githubStar.available($today)) void githubStar.shown($today)
  })
  const t = useTranslator()
</script>

{#if ready && !modal && host.activeDevice?.state === 'online' && (githubStar.thanks || githubStar.available($today))}
  <section bind:this={section} aria-label={$t('star.title')}
    class={mobile ? 'star-card relative my-3 grid gap-2 rounded-panel border bg-card p-4' : 'star-card relative grid gap-2 rounded-item border bg-surface p-3'}>
    <div class={`flex items-center gap-2 font-semibold text-heading ${mobile ? 'text-15 pr-8' : 'text-13 pr-3'}`}>
      <StarIcon weight="fill" class="size-4 shrink-0 text-warning" />
      {githubStar.thanks ? $t('star.thanks') : $t('star.title')}
    </div>
    {#if !githubStar.thanks}
      <Tooltip.Provider><Tooltip.Root><Tooltip.Trigger aria-label={$t('star.dismiss')}
        class={`absolute right-1 top-1 grid place-items-center rounded-action text-muted-foreground hover:bg-muted ${mobile ? 'size-11' : 'size-6'}`}
        onclick={() => void githubStar.finish('dismissed')}><XIcon class="size-4" /></Tooltip.Trigger>
        <Tooltip.Content>{$t('star.dismiss')}</Tooltip.Content></Tooltip.Root></Tooltip.Provider>
      <p class={`text-muted-foreground ${mobile ? 'text-13' : 'text-xs'}`}>{$t('star.body')}</p>
      <StarButton class={mobile ? 'h-11 w-full' : 'h-7 w-full'} onstar={() => { githubStar.thanks = true }} />
    {/if}
  </section>
{/if}

<style>
  @media (prefers-reduced-motion: no-preference) {
    .star-card { animation: appear 200ms ease-out; }
    @keyframes appear { from { opacity: 0; transform: translateY(4px); } }
  }
</style>
