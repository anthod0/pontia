<script lang="ts">
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import MobileAction from '../shell/mobile/MobileAction.svelte'
  import { toast } from 'svelte-sonner'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import ArchiveIcon from 'phosphor-svelte/lib/ArchiveIcon'
  import MagnifyingGlassIcon from 'phosphor-svelte/lib/MagnifyingGlassIcon'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import DotsThreeIcon from 'phosphor-svelte/lib/DotsThreeIcon'
  import DotsThreeVerticalIcon from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import LinkIcon from 'phosphor-svelte/lib/LinkIcon'
  import { t } from '$lib/i18n'
  import { navigate, dashboardPath } from '$lib/navigation'
  import { copyText } from '$lib/copyText'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import * as Menu from '$lib/components/ui/dropdown-menu'
  import LoadingRows from '$lib/components/LoadingRows.svelte'
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { showErrorToast } from '$lib/errorToast'
  import { useDeviceRuntime } from '../device/context'
  import { createAllBots } from '../features/bots/botDirectory.svelte'
  import { unarchiveBot } from '../features/bots/archiveBot'
  import { openBotView } from '../features/bots/topicRoute'
  import FirstBotSetup from './FirstBotSetup.svelte'
  import BotCreateDialog from '../components/bots/BotCreateDialog.svelte'
  import BotDeleteDialog from '../components/bots/BotDeleteDialog.svelte'
  import BotActionItems from '../components/bots/BotActionItems.svelte'
  import BotListRow from '../components/bots/BotListRow.svelte'
  import BotDetails from '../components/bots/BotDetails.svelte'
  import type { Bot } from '../api/types'

  let { botId }: { botId?: string } = $props()
  const MenuIcon = $derived(botId ? DotsThreeIcon : DotsThreeVerticalIcon)
  const device = useDeviceRuntime()
  const list = createAllBots(device)
  let search = $state('')
  let expanded = $state(false)
  let creating = $state(false)
  let confirmation = $state<{ bot: Bot; archive: boolean } | null>(null)
  let reloading = $state<string>()
  const selected = $derived(list.data?.find((b) => b.bot_id === botId))
  const active = $derived(device.botOrder.sorted((list.data ?? []).filter((b) => !b.archived_at)))
  const last = $derived(active.length === 1)
  const matches = (b: Bot) =>
    [b.name, b.description].some((value) => value?.toLowerCase().includes(search.trim().toLowerCase()))
  const visible = $derived(active.filter(matches))
  const archived = $derived((list.data ?? []).filter((b) => b.archived_at && matches(b)))
  $effect(() => {
    if (list.data) device.botOrder.prune(list.data)
  })
  function details(bot: Bot) {
    void navigate('/bots/' + encodeURIComponent(bot.bot_id) + '/manage')
  }
  function archive(bot: Bot) {
    if (bot.archived_at) void unarchiveBot(device, bot.bot_id)
    else confirmation = { bot, archive: true }
  }
  async function copy(bot: Bot) {
    const url = new URL(dashboardPath('/bots/' + encodeURIComponent(bot.bot_id)), location.origin)
    if (await copyText(url.href)) toast.success($t('common.copied'))
    else toast.error($t('files.copyFailed'))
  }
  async function reload(bot: Bot) {
    reloading = bot.bot_id
    try {
      await device.api.reloadBot(bot.bot_id)
      toast.success($t('bots.reloadReady'))
    } catch (error) {
      showErrorToast(error)
    } finally {
      reloading = undefined
    }
  }
</script>

{#snippet menu(bot: Bot)}
  <Menu.Root>
    <Menu.Trigger>
      {#snippet child({ props })}
        <Button {...props} size="icon-sm" variant="ghost" aria-label={$t('bots.actions')}><MenuIcon /></Button>
      {/snippet}
    </Menu.Trigger>
    <Menu.Content align="end" class="w-max min-w-40">
      {#if botId}<Menu.Item onSelect={() => void copy(bot)}><LinkIcon />{$t('bots.copyLink')}</Menu.Item>{/if}
      <BotActionItems
        {last}
        archived={!!bot.archived_at}
        archive={() => archive(bot)}
        details={!botId ? () => details(bot) : undefined}
        remove={() => (confirmation = { bot, archive: false })}
        reload={() => void reload(bot)}
        reloading={reloading === bot.bot_id}
      >
        {#snippet item(action, children)}
          <Menu.Item
            disabled={action.disabled}
            variant={action.destructive ? 'destructive' : 'default'}
            onSelect={action.select}
          >
            {@render children()}
          </Menu.Item>
        {/snippet}
        {#snippet separator()}<Menu.Separator />{/snippet}
      </BotActionItems>
    </Menu.Content>
  </Menu.Root>
{/snippet}

{#snippet rows(bots: Bot[])}
  <div class="divide-y divide-foreground/6 dark:divide-foreground/7">
    {#each bots as bot (bot.bot_id)}
      <BotListRow {bot} {menu} details={() => details(bot)} restore={() => archive(bot)} />
    {/each}
  </div>
{/snippet}

{#if list.error}
  <ErrorToast message={list.error} retry={() => list.refetch()} />
{:else if !list.data}
  <LoadingRows avatar />
{:else if botId}
  {#if selected}
    <BotDetails
      bot={selected}
      {menu}
      {last}
      archive={() => archive(selected!)}
      remove={() => (confirmation = { bot: selected!, archive: false })}
    />
  {:else}
    <p>{$t('bots.missing')}</p>
    <Button variant="link" onclick={() => navigate('/bots')}>{$t('bots.title')}</Button>
  {/if}
{:else if !list.data.length}
  <section class="mx-auto flex min-h-[calc(100svh-6.5rem)] max-w-md flex-col justify-center gap-6 py-8">
    <FirstBotSetup onsaved={(bot) => void openBotView(bot.bot_id)} />
  </section>
{:else}
  <section class="mx-auto w-full max-w-4xl">
    {#if isMobileShell()}
      <MobileAction label={$t('bots.create')} onclick={() => (creating = true)} />
    {:else}
      <header class="flex items-center justify-between gap-3">
        <h1 class="text-2xl font-semibold text-heading">{$t('bots.title')}</h1>
        <Button onclick={() => (creating = true)}><PlusIcon />{$t('bots.create')}</Button>
      </header>
    {/if}
    <p class="mt-1 text-sm text-muted-foreground">{$t('bots.directoryHint')}</p>
    <div class="mt-7 mb-3 flex items-center justify-between gap-3">
      <h2 class="text-sm font-semibold text-heading">
        {$t('bots.all')} <span class="ml-1 text-xs font-normal text-muted-foreground">{visible.length}</span>
      </h2>
      <label class="relative w-1/2 max-w-56">
        <MagnifyingGlassIcon class="pointer-events-none absolute top-1.5 left-2.5 size-4 text-muted-foreground" />
        <Input
          type="search"
          class="h-7 pl-8"
          bind:value={
            () => search,
            (value) => {
              search = value
              expanded = !!value.trim()
            }
          }
          aria-label={$t('bots.filter')}
          placeholder={$t('bots.filter')}
        />
      </label>
    </div>
    {#if visible.length}{@render rows(visible)}
    {:else if !archived.length}<p class="py-8 text-center text-sm text-muted-foreground">{$t('bots.noMatches')}</p>{/if}
    {#if archived.length}
      <div class="mt-4 border-t border-dashed pt-1">
        <button
          class="flex w-full items-center gap-2 rounded-item px-2 py-3 text-13 text-muted-foreground hover:bg-muted"
          aria-expanded={expanded}
          onclick={() => (expanded = !expanded)}
        >
          <ArchiveIcon />{$t('botTopics.archived')}
          {archived.length}
          <CaretRightIcon class={['ml-auto', expanded && 'rotate-90']} />
        </button>
        {#if expanded}{@render rows(archived)}{/if}
      </div>
    {/if}
  </section>
{/if}
{#if creating}
  <BotCreateDialog onclose={() => (creating = false)} onsaved={() => (creating = false)} />
{/if}
{#if confirmation}
  <BotDeleteDialog {...confirmation} onclose={() => (confirmation = null)} ondone={() => (confirmation = null)} />
{/if}
