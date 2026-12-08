<script lang="ts" module>
  export const topicHeaderButton = {
    variant: 'ghost',
    size: 'icon-circle-xs',
    class: 'text-muted-foreground hover:bg-sidebar-accent hover:text-sidebar-accent-foreground [&>svg]:size-[15px]',
  } as const
</script>

<script lang="ts">
  import ArrowUpRightIcon from 'phosphor-svelte/lib/ArrowUpRightIcon'
  import { Button } from '$lib/components/ui/button'
  import { t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'

  let { botId, scope, onselect }: { botId?: string; scope?: string; onselect?: () => void } = $props()

  function open() {
    if (!botId) return
    onselect?.()
    void navigate('/bots/' + encodeURIComponent(botId), { view: 'topics' }, { scope, preserveSidePanel: true })
  }
</script>

<Button {...topicHeaderButton}
  aria-label={$t('botTopics.allTopics')} title={$t('botTopics.allTopics')} disabled={!botId} onclick={open}>
  <ArrowUpRightIcon />
</Button>
