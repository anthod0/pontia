<script lang="ts">
  import { t } from '$lib/i18n'
  import Info from 'phosphor-svelte/lib/InfoIcon'
  import { automationLists } from './model.svelte'
  let { botId, topicId }: { botId: string; topicId: string | null } = $props()
  const data = automationLists(
    () => botId,
    () => topicId,
  )
  const sections = $derived(data.sections)
  const attention = $derived(Object.values(sections).reduce((n, s) => n + s.attention, 0))
  const active = $derived(sections.workflows.current.length)
  const enabled = $derived([...sections.schedules.current, ...sections.triggers.current].filter((r) => r.enabled).length)
</script>

<span class="ml-auto flex items-center gap-1 text-13 text-muted-foreground" class:text-warning={attention > 0}>
  {#if attention}<Info />{$t('automation.attention', { n: attention })}
  {:else if active}{$t('automation.active', { n: active })}
  {:else if enabled}{$t('automation.enabled', { n: enabled })}{/if}
</span>
