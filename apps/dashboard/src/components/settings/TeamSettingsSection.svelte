<script lang="ts">
  import { t } from '$lib/i18n'
  import * as Item from '$lib/components/ui/item'
  import { Button } from '$lib/components/ui/button'
  import { Switch } from '$lib/components/ui/switch'
  import { toast } from 'svelte-sonner'
  import { useDashboardHost } from '../../device/hostContext'

  const host = useDashboardHost()
  const device = $derived(host.activeDevice)
  const settings = $derived(device?.runtime?.systemSettings)
  let pending = $state<{ settings: typeof settings, enabled: boolean }>()
  async function change(enabled: boolean) {
    if (!settings || settings.saving) return
    const target = settings
    pending = { settings: target, enabled }
    try {
      await target.setEnabled(enabled)
    } catch {
      toast.error($t('teamSettings.saveFailed'))
    } finally {
      if (pending?.settings === target) pending = undefined
    }
  }
</script>

<section class="space-y-4" aria-labelledby="team-settings-title">
  <h2 id="team-settings-title" class="text-sm font-semibold text-heading">{$t('teamSettings.title')}</h2>
  <Item.Root class="px-0" size="sm">
    <Item.Content>
      <Item.Title><label for="enable-team">{$t('teamSettings.enable')}</label></Item.Title>
      <Item.Description id="enable-team-description">{$t('teamSettings.description')}</Item.Description>
      {#if device?.state !== 'online'}
        <Item.Description>{$t('teamSettings.offline')}</Item.Description>
      {:else if settings?.unsupported}
        <Item.Description>{$t('teamSettings.upgrade')}</Item.Description>
      {:else if settings?.failed && !settings.ready}
        <Button variant="outline" size="sm" onclick={() => settings?.refresh()}>{$t('common.retry')}</Button>
      {/if}
    </Item.Content>
    <Item.Actions>
      <Switch id="enable-team" aria-describedby="enable-team-description"
        disabled={device?.state !== 'online' || !settings?.ready || settings.unsupported || settings.saving}
        bind:checked={() => pending && pending.settings === settings ? pending.enabled : settings?.enabled ?? false, change} />
    </Item.Actions>
  </Item.Root>
</section>
