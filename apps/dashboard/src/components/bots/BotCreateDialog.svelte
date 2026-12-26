<script lang="ts">
  import ResponsiveDialog from '$lib/components/ui/overlay/ResponsiveDialog.svelte'
  import { t } from '$lib/i18n'
  import type { Bot } from '../../api/types'
  import * as Dialog from '$lib/components/ui/dialog/index.js'
  import BotSettingsForm from './BotSettingsForm.svelte'

  let { onclose, onsaved }: { onclose: () => void; onsaved: (bot: Bot) => void } = $props()
  let saving = $state(false)
</script>

<Dialog.Root open onOpenChange={(open) => { if (!open && !saving) onclose() }}>
  <ResponsiveDialog mode="fullscreen" class="max-md:overflow-hidden sm:max-w-md" aria-describedby={undefined}>
    <Dialog.Header class="shrink-0 pr-11"><Dialog.Title>{$t('bots.create')}</Dialog.Title></Dialog.Header>
    <div class="grid min-h-0 gap-4 max-md:overflow-y-auto max-md:overscroll-contain">
      <BotSettingsForm bind:saving oncancel={onclose} {onsaved} />
    </div>
  </ResponsiveDialog>
</Dialog.Root>
