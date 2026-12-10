<script lang="ts">
  import ArchiveIcon from 'phosphor-svelte/lib/ArchiveIcon'
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import CrownIcon from 'phosphor-svelte/lib/CrownIcon'
  import ChatsIcon from "phosphor-svelte/lib/ChatsIcon"
  import HashIcon from 'phosphor-svelte/lib/HashIcon'
  import InfoIcon from 'phosphor-svelte/lib/InfoIcon'
  import XIcon from 'phosphor-svelte/lib/XIcon'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import { Label } from '$lib/components/ui/label'
  import { Textarea } from '$lib/components/ui/textarea'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { useCowork } from './context'
  import type { ChannelSummary, Team } from './types'

  let {
    channel,
    team,
    mobile = false,
    onUpdated,
    onClose,
    onArchived,
  }: {
    channel: ChannelSummary
    team: Team
    mobile?: boolean
    onUpdated: (updated: ChannelSummary) => void
    onClose?: () => void
    onArchived: () => void
  } = $props()
  const { api } = useCowork()
  const stack = useMobileStack()
  let draftName = $state<string>()
  let draftTopic = $state<string>()
  const name = $derived(draftName ?? channel.name)
  const topic = $derived(draftTopic ?? channel.topic ?? '')
  const displayName = $derived((channel.kind === 'forum' ? '' : '#') + channel.name)
  const dirty = $derived(name.trim() !== channel.name || topic !== (channel.topic ?? ''))
  let busy = $state(false)
  let confirming = $state(false)
  let error = $state('')
  const canSave = $derived(!busy && dirty && !!name.trim() && name.length <= 100)

  function discard() {
    draftName = undefined
    draftTopic = undefined
    error = ''
  }
  async function save(event: SubmitEvent) {
    event.preventDefault()
    if (!canSave) return
    busy = true
    error = ''
    try {
      const updated = await api.editChannel(team.id, channel.id, { name: name.trim(), topic })
      onUpdated(updated)
      discard()
    } catch (cause) {
      error = String(cause)
    } finally {
      busy = false
    }
  }
  async function archive() {
    if (busy) return
    busy = true
    error = ''
    try {
      await api.archiveChannel(team.id, channel.id)
      if (mobile && stack && confirming) stack.back(onArchived)
      else onArchived()
    } catch (cause) {
      error = String(cause)
    } finally {
      busy = false
    }
  }
</script>

{#snippet fields()}
  <form class="grid gap-5" onsubmit={save}>
    <div class="grid gap-2">
      <Label for="channel-name">Name</Label>
      <div class="relative">
        <span class="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-muted-foreground">
          {#if channel.kind === "forum"}<ChatsIcon />{:else}#{/if}
        </span>
        <Input
          id="channel-name"
          maxlength={100}
          required
          disabled={busy}
          class={['pl-7', mobile && 'h-[52px] rounded-panel bg-card pr-16']}
          value={name}
          oninput={(e) => (draftName = e.currentTarget.value)}
        />
        {#if mobile}<small class="absolute right-3 top-1/2 -translate-y-1/2 text-muted-foreground">
            {name.length}/100
          </small>{/if}
      </div>
      <p class="flex justify-between text-xs text-muted-foreground">
        Shown in the channel list and in mentions.
        {#if !mobile}<span>{name.length}/100</span>{/if}
      </p>
    </div>
    <div class="grid gap-2">
      <Label for="channel-topic">
        Description <span class={['text-xs font-normal text-muted-foreground', mobile && 'ml-auto']}>Optional</span>
      </Label>
      <Textarea
        id="channel-topic"
        class={['min-h-[84px]', mobile && 'min-h-[104px] resize-none rounded-panel bg-card py-3']}
        disabled={busy}
        value={topic}
        oninput={(e) => (draftTopic = e.currentTarget.value)}
      />
      <p class="text-xs text-muted-foreground">Shown next to the channel name for everyone.</p>
    </div>
    {#if mobile}
      <button
        type="submit"
        class="mobile-glass absolute right-4 top-[calc(env(safe-area-inset-top)+0.5rem)] h-11 rounded-chip px-4 font-semibold text-primary disabled:text-muted-foreground"
        disabled={!canSave}
      >
        Save
      </button>
    {:else}
      <div class="flex items-center gap-2">
        <span role="status" class="mr-auto flex items-center gap-1.5 text-xs text-muted-foreground">
          {#if dirty}<span class="size-1.5 rounded-full bg-warning"></span>Unsaved changes{:else}<CheckIcon
              class="text-success"
            />All changes saved{/if}
        </span>
        {#if dirty}<Button variant="ghost" size="sm" disabled={busy} onclick={discard}>Cancel</Button>{/if}
        <Button type="submit" size="sm" disabled={!canSave}>Save</Button>
      </div>
    {/if}
  </form>
  {#if error && !(mobile && confirming)}<p role="alert" class="mt-3 text-sm">{error}</p>{/if}
{/snippet}

{#snippet consequences()}
  <ul class="my-3 list-inside list-disc space-y-1 text-sm text-muted-foreground">
    <li>It leaves the channel list for everyone</li>
    <li>No one can post in it, including bots</li>
    <li>Its messages stay readable</li>
  </ul>
{/snippet}
{#snippet archiveSection()}
  {#if channel.is_default}
    <p class="flex items-start gap-2 text-sm text-muted-foreground">
      <InfoIcon class="mt-0.5 shrink-0" />{displayName} is the team’s default channel. Every member joins it,
      so it can’t be archived.
    </p>
  {:else if mobile}
    <button
      class="mobile-row rounded-panel border bg-card px-3"
      disabled={busy}
      onclick={() => (confirming = true)}
    >
      <ArchiveIcon />Archive channel
    </button>
    <p class="mt-2 text-xs text-muted-foreground">
      Archived channels leave the channel list. Messages stay readable.
    </p>
    <Sheet.Root bind:open={confirming}>
      <BottomSheet dismiss={() => (confirming = false)} showCloseButton={false} aria-describedby={undefined}>
        <Sheet.Title>Archive {displayName}?</Sheet.Title>
        {@render consequences()}
        {#if error}<p role="alert">{error}</p>{/if}
        <Button
          class="mb-2 h-11 bg-destructive text-white hover:bg-destructive/90"
          variant="destructive"
          disabled={busy}
          onclick={archive}
        >
          <ArchiveIcon />Archive channel
        </Button>
        <Button class="h-11" variant="outline" disabled={busy} onclick={() => (confirming = false)}>
          Cancel
        </Button>
      </BottomSheet>
    </Sheet.Root>
  {:else if confirming}
    <div class="rounded-item bg-muted p-3.5">
      <h3 class="text-sm font-semibold">Archive {displayName}?</h3>
      {@render consequences()}
      <div class="flex justify-end gap-2">
        <Button size="sm" variant="outline" disabled={busy} onclick={() => (confirming = false)}>
          Cancel
        </Button>
        <Button
          size="sm"
          class="bg-destructive text-white hover:bg-destructive/90"
          variant="destructive"
          disabled={busy}
          onclick={archive}
        >
          <ArchiveIcon />Archive channel
        </Button>
      </div>
    </div>
  {:else}
    <div class="flex items-start justify-between gap-3">
      <div>
        <h3 class="text-sm font-semibold">Archive channel</h3>
        <p class="text-sm text-muted-foreground">Hide it from the channel list for everyone.</p>
      </div>
      <Button size="sm" variant="outline" disabled={busy} onclick={() => (confirming = true)}>
        <ArchiveIcon />Archive
      </Button>
    </div>
  {/if}
{/snippet}

{#if mobile}
  <div class="mb-6 mt-3 flex items-center gap-3">
    <span class="grid size-11 shrink-0 place-items-center rounded-item border bg-muted">{#if channel.kind === 'forum'}<ChatsIcon />{:else}<HashIcon />{/if}</span>
    <div class="min-w-0">
      <strong class="block truncate">{displayName}</strong><small class="text-muted-foreground">
        {team.member_count}
        {team.member_count === 1 ? 'member' : 'members'} · {team.name}
      </small>
    </div>
  </div>
  {@render fields()}
  <section class="mt-7">{@render archiveSection()}</section>
{:else}
  <aside aria-label="Channel settings" class="flex w-full shrink-0 md:w-[380px] flex-col border-l bg-card">
    <header class="flex h-12 shrink-0 items-center justify-between border-b pl-5 pr-3">
      <h2 class="text-sm font-semibold">Channel settings</h2>
      <Button variant="ghost" size="icon-sm" aria-label="Close channel settings" onclick={onClose}>
        <XIcon />
      </Button>
    </header>
    <div class="min-h-0 flex-1 overflow-auto px-5 py-6">
      {@render fields()}
      <section class="mt-6 border-t pt-6">{@render archiveSection()}</section>
    </div>
    <footer class="flex items-center gap-2 border-t px-5 py-4 text-xs text-muted-foreground">
      <CrownIcon />Only team owners see channel settings.
    </footer>
  </aside>
{/if}
