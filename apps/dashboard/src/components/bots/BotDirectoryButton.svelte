<script lang="ts">
  import { page } from '$app/state'
  import ArrowUpRightIcon from 'phosphor-svelte/lib/ArrowUpRightIcon'
  import { Button } from '$lib/components/ui/button'
  import { t } from '$lib/i18n'
  import { dashboardRelativePath, navigate } from '$lib/navigation'

  let { scope, onselect }: { scope?: string; onselect?: () => void } = $props()
  const path = $derived(dashboardRelativePath(page.url.pathname))
  const active = $derived((path === '/bots' || /^\/bots\/[^/]+\/manage$/.test(path)) && (!scope || page.url.pathname === scope + path))

  function open() {
    onselect?.()
    void navigate('/bots', undefined, { scope })
  }
</script>

<Button variant="ghost" size="icon-circle-xs" class="text-muted-foreground hover:bg-sidebar-accent hover:text-sidebar-accent-foreground aria-[current=page]:bg-sidebar-accent aria-[current=page]:text-sidebar-accent-foreground [&>svg]:size-[15px]"
  aria-label={$t('bots.title')} title={$t('bots.title')} aria-current={active ? 'page' : undefined} onclick={open}>
  <ArrowUpRightIcon />
</Button>
