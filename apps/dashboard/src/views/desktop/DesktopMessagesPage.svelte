<script lang="ts">
  import { t } from '$lib/i18n'
  import BotMessageDirectory from '../../components/bots/BotMessageDirectory.svelte'
  import { createBotDirectory } from '../../features/bots/botDirectory.svelte'
  import { useDeviceRuntime } from '../../device/context'

  const device = useDeviceRuntime()
  const directory = createBotDirectory(device)
</script>

<section class="mx-auto grid max-w-4xl gap-5">
  <h1 class="text-2xl font-semibold">{$t('bots.messagesPanel')}</h1>
  <BotMessageDirectory {directory} />
</section>
