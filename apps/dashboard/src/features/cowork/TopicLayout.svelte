<script lang="ts">
  import { assertSecretFree } from '@pontia/cowork-contract/secret-scan'
  import { showCoworkError } from './errorToast'
  import { onMount, untrack, type Snippet } from 'svelte'
  import { toast } from 'svelte-sonner'
  import DotsThreeVerticalIcon from 'phosphor-svelte/lib/DotsThreeVerticalIcon'
  import LockSimpleIcon from 'phosphor-svelte/lib/LockSimpleIcon'
  import LockSimpleOpenIcon from 'phosphor-svelte/lib/LockSimpleOpenIcon'
  import PencilSimpleIcon from 'phosphor-svelte/lib/PencilSimpleIcon'
  import LinkSimpleIcon from 'phosphor-svelte/lib/LinkSimpleIcon'
  import ArrowBendUpLeftIcon from 'phosphor-svelte/lib/ArrowBendUpLeftIcon'
  import { useMobileHeader } from '../../shell/mobile/header'
  import { Badge } from '$lib/components/ui/badge'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import * as Tooltip from '$lib/components/ui/tooltip'
  import * as Dialog from '$lib/components/ui/dialog'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import { useCowork } from './context'
  import type { Team, TopicDetail } from './types'

  let {team, detail, reload, heading, children, composer, jump, mobile = false, creatorName}: {
    team: Team; detail?: TopicDetail; reload: () => Promise<void>
    mobile?: boolean; creatorName?: string; heading: Snippet; children: Snippet; composer: Snippet; jump?: () => void
  } = $props()
  const access = useCowork()
  const authorized = $derived(!!detail && (team.role === 'owner' || detail.topic.created_by === access.userId))
  const mobileHeader = untrack(() => mobile ? useMobileHeader() : undefined)
  onMount(() => {
    if (mobileHeader) {
      mobileHeader.title.set(heading)
      mobileHeader.action.set(menu)
      return () => { mobileHeader.title.set(null); mobileHeader.action.set(null) }
    }
  })
  let renaming = $state(false)
  let name = $state('')
  let saving = $state(false)

  async function toggleClosed() {
    if (!detail || saving) return
    saving = true
    try {
      if (detail.topic.archived_at) await access.api.reopenTopic(team.id, detail.topic.id)
      else await access.api.archiveChannel(team.id, detail.topic.id)
      await reload()
    } catch (cause) { showCoworkError(cause) }
    finally { saving = false }
  }
  async function rename(event: SubmitEvent) {
    event.preventDefault()
    if (!detail) return
    try {
      assertSecretFree(name)
      await access.api.editChannel(team.id, detail.topic.id, {name: name.trim()})
      renaming = false
      await reload()
    } catch (cause) { showCoworkError(cause) }
  }
  async function copyLink() {
    if (!detail) return
    try {
      await navigator.clipboard.writeText(new URL('/teams/' + team.slug + '/c/' + detail.topic.parent_channel_id + '/t/' + detail.topic.id, window.location.origin).href)
      toast.success('Copied')
    } catch (cause) { showCoworkError(cause) }
  }
</script>

{#snippet lifecycleAction()}
  {#if detail?.topic.archived_at}<LockSimpleOpenIcon /> Reopen topic{:else}<LockSimpleIcon /> Close topic{/if}
{/snippet}

{#snippet menu()}
  {#if detail}
    <DropdownMenu.Root>
      <DropdownMenu.Trigger aria-label="More topic actions">
        {#snippet child({ props })}
          {#if mobile}
            <button {...props} class="mobile-icon mobile-glass"><DotsThreeVerticalIcon /></button>
          {:else}
            <Tooltip.Provider>
              <Tooltip.Root>
                <Tooltip.Trigger>
                  {#snippet child({ props: tooltip })}
                    <span {...tooltip} class="inline-flex">
                      <Button {...props} variant="outline" size="icon-sm"><DotsThreeVerticalIcon /></Button>
                    </span>
                  {/snippet}
                </Tooltip.Trigger>
                <Tooltip.Content>More topic actions</Tooltip.Content>
              </Tooltip.Root>
            </Tooltip.Provider>
          {/if}
        {/snippet}
      </DropdownMenu.Trigger>
      <DropdownMenu.Content align="end" class={mobile ? 'w-64' : 'w-56'}>
        {#if mobile}
          <DropdownMenu.Label>{detail.topic.archived_at ? 'Closed' : 'Open'} · started by {creatorName}</DropdownMenu.Label>
        {/if}
        {#if authorized && !detail.parent_channel.archived_at}
          <DropdownMenu.Item onSelect={() => {name = detail!.topic.name; renaming = true}}><PencilSimpleIcon /> Rename topic</DropdownMenu.Item>
        {/if}
        <DropdownMenu.Item onSelect={copyLink}><LinkSimpleIcon /> Copy link</DropdownMenu.Item>
        {#if jump}<DropdownMenu.Item onSelect={jump}><ArrowBendUpLeftIcon /> Jump to message</DropdownMenu.Item>{/if}
        {#if mobile && authorized}
          <DropdownMenu.Separator />
          <DropdownMenu.Item disabled={saving || !!detail.parent_channel.archived_at} onSelect={toggleClosed}>{@render lifecycleAction()}</DropdownMenu.Item>
        {/if}
      </DropdownMenu.Content>
    </DropdownMenu.Root>
  {/if}
{/snippet}

{#if !mobile}
  <header class="flex h-14 shrink-0 items-center gap-3 border-b bg-card px-5">
    {@render heading()}
    {#if detail}
      {#if detail.topic.archived_at}<Badge variant="secondary"><LockSimpleIcon /> Closed</Badge>{/if}
      {#if authorized}
        <Button variant="outline" size="sm" disabled={saving || !!detail.parent_channel.archived_at} onclick={toggleClosed}>{@render lifecycleAction()}</Button>
      {/if}
      {@render menu()}
    {/if}
  </header>
{/if}
{@render children()}
{#if detail?.topic.archived_at}
  <div class="flex items-center justify-center gap-2 border-t p-3 text-sm">
    This topic is closed to new replies.
    {#if authorized && !detail.parent_channel.archived_at}<Button size="sm" variant="outline" disabled={saving} onclick={toggleClosed}>Reopen topic</Button>{/if}
  </div>
{:else}
  {@render composer()}
{/if}
<Dialog.Root bind:open={renaming}><Dialog.Content aria-describedby={undefined}>
  <Dialog.Header><Dialog.Title>Rename topic</Dialog.Title></Dialog.Header>
  <form class="grid gap-3" onsubmit={rename}><Input aria-label="Topic title" required maxlength={100} bind:value={name} />
    <Button type="submit" disabled={!name.trim()}>Save</Button></form>
</Dialog.Content></Dialog.Root>
