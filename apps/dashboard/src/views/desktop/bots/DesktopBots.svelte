<script lang="ts">
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import MagnifyingGlassIcon from 'phosphor-svelte/lib/MagnifyingGlassIcon'
  import { toast } from 'svelte-sonner'
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import LoadingRows from '$lib/components/LoadingRows.svelte'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { showErrorToast } from '$lib/errorToast'
  import { useDeviceRuntime } from '../../../device/context'
  import { createBotDirectoryData } from '../../../features/bots/botDirectory.svelte'
  import { openBotView } from '../../../features/bots/topicRoute'
  import FirstBotSetup from '../../../pages/FirstBotSetup.svelte'
  import BotSettingsDialog from '../../../components/bots/BotSettingsDialog.svelte'
  import BotDeleteDialog from '../../../components/bots/BotDeleteDialog.svelte'
  import type { Bot } from '../../../api/types'
  import BotCard from './BotCard.svelte'

  const directory = createBotDirectoryData(useDeviceRuntime())
  let search = $state('')
  let editing = $state<Bot | 'new' | null>(null)
  let deleting = $state<Bot | null>(null)

  async function reload(bot: Bot) {
    try {
      await directory.reload(bot.bot_id)
      toast.success($t('bots.reloadReady'))
    } catch (error) {
      showErrorToast(error)
    }
  }
</script>

{#if directory.listError}
  <ErrorToast message={directory.listError} retry={directory.retry} />
{:else if !directory.bots}
  <LoadingRows avatar />
{:else if !directory.bots.length}
  <section class="mx-auto flex min-h-[calc(100svh-6.5rem)] max-w-md flex-col justify-center gap-6 py-8">
    <FirstBotSetup onsaved={bot => void openBotView(bot.bot_id)} />
  </section>
{:else}
  <section class="mx-auto max-w-[1120px]">
    <header class="flex items-center justify-between gap-3">
      <h1 class="text-2xl font-semibold text-heading">{$t('bots.title')}</h1>
      <Button onclick={() => editing = 'new'}><PlusIcon />{$t('bots.create')}</Button>
    </header>
    <p class="mt-1 text-sm text-muted-foreground">{$t('bots.directoryHint')}</p>
    <div class="mt-7 mb-3 flex items-center justify-between gap-3">
      <h2 class="text-sm font-semibold text-heading">{$t('bots.all')} <span class="ml-1 text-xs font-normal text-muted-foreground">{directory.bots.length}</span></h2>
      <label class="relative w-60">
        <MagnifyingGlassIcon class="pointer-events-none absolute top-1.5 left-2.5 size-4 text-muted-foreground" />
        <Input type="search" class="h-7 pl-8" bind:value={search} aria-label={$t('bots.filter')} placeholder={$t('bots.filter')} />
      </label>
    </div>
    <div class="grid gap-4 lg:grid-cols-2">
      {#each directory.bots as bot, index (bot.bot_id)}
        <BotCard {bot} latest={directory.summaries[index]?.latest} filter={search.trim().toLowerCase()}
          edit={() => editing = bot} remove={() => deleting = bot}
          reload={() => void reload(bot)} reloading={directory.reloading === bot.bot_id} />
      {/each}
      <p class="hidden py-12 text-center text-sm text-muted-foreground only:col-span-full only:block">{$t('bots.noMatches')}</p>
    </div>
  </section>
{/if}

{#if editing}
  <BotSettingsDialog bot={editing === 'new' ? undefined : editing} onclose={() => editing = null} onsaved={() => editing = null} />
{/if}
{#if deleting}
  <BotDeleteDialog bot={deleting} onclose={() => deleting = null} ondone={() => deleting = null} />
{/if}
