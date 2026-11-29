<script lang="ts">
  import { onMount } from 'svelte'
  import More from 'phosphor-svelte/lib/DotsThreeIcon'
  import { t } from '$lib/i18n'
  import * as Menu from '$lib/components/ui/dropdown-menu'
  import { useMobileHeader } from '../../shell/mobile/header'
  let { title, copy }: { title: string; copy: () => void } = $props()
  const header = useMobileHeader()
  onMount(() => {
    header.title.set(heading)
    header.action.set(menu)
    return () => {
      header.title.set(null)
      header.action.set(null)
    }
  })
</script>

{#snippet heading()}<strong class="mobile-glass truncate rounded-chip px-4 py-2">{title}</strong>{/snippet}
{#snippet menu()}<Menu.Root>
    <Menu.Trigger class="mobile-glass mobile-icon" aria-label={$t('chat.actions')}><More /></Menu.Trigger>
    <Menu.Content><Menu.Item onSelect={copy}>{$t('schedule.copy')}</Menu.Item></Menu.Content>
  </Menu.Root>{/snippet}
