<script lang="ts">
  import type { Snippet } from 'svelte'
  import { toast } from 'svelte-sonner'
  import DotsThreeIcon from 'phosphor-svelte/lib/DotsThreeIcon'
  import { Badge } from '$lib/components/ui/badge'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import * as Dialog from '$lib/components/ui/dialog'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import { useCowork } from './context'
  import type { Team, TopicDetail } from './types'

  let {team, detail, reload, heading, children, composer, jump, mobile = false}: {
    team: Team; detail?: TopicDetail; reload: () => Promise<void>
    mobile?: boolean; heading: Snippet; children: Snippet; composer: Snippet; jump?: () => void
  } = $props()
  const access = useCowork()
  const authorized = $derived(!!detail && (team.role === 'owner' || detail.topic.created_by === access.userId))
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
    } catch (cause) { toast.error(String(cause)) }
    finally { saving = false }
  }
  async function rename(event: SubmitEvent) {
    event.preventDefault()
    if (!detail) return
    try {
      await access.api.editChannel(team.id, detail.topic.id, {name: name.trim()})
      renaming = false
      await reload()
    } catch (cause) { toast.error(String(cause)) }
  }
  async function copyLink() {
    if (!detail) return
    try {
      await navigator.clipboard.writeText(new URL('/teams/' + team.slug + '/c/' + detail.topic.parent_channel_id + '/t/' + detail.topic.id, window.location.origin).href)
      toast.success('Copied')
    } catch (cause) { toast.error(String(cause)) }
  }
</script>

<header class={['flex shrink-0 items-center gap-3', mobile ? 'absolute left-16 right-4 top-[calc(env(safe-area-inset-top)+0.5rem)] h-11 bg-surface' : 'h-14 border-b bg-card px-5']}>
  {@render heading()}
  {#if detail}
    {#if detail.topic.archived_at}<Badge variant="secondary">Closed</Badge>{/if}
    <DropdownMenu.Root>
      <DropdownMenu.Trigger class="inline-flex size-11 items-center justify-center" aria-label="Topic actions"><DotsThreeIcon /></DropdownMenu.Trigger>
      <DropdownMenu.Content align="end">
        {#if authorized && !detail.parent_channel.archived_at}
          <DropdownMenu.Item onSelect={() => {name = detail!.topic.name; renaming = true}}>Rename</DropdownMenu.Item>
        {/if}
        <DropdownMenu.Item onSelect={copyLink}>Copy link</DropdownMenu.Item>
        {#if jump}<DropdownMenu.Item onSelect={jump}>Jump to message</DropdownMenu.Item>{/if}
        {#if authorized}
          <DropdownMenu.Item disabled={saving || !!detail.parent_channel.archived_at} onSelect={toggleClosed}>{detail.topic.archived_at ? 'Reopen topic' : 'Close topic'}</DropdownMenu.Item>
        {/if}
      </DropdownMenu.Content>
    </DropdownMenu.Root>
  {/if}
</header>
{@render children()}
{#if detail?.topic.archived_at}
  <div class="flex items-center justify-center gap-2 border-t p-3 text-sm">
    This topic is closed to new replies.
    {#if authorized && !detail.parent_channel.archived_at}<Button size="sm" variant="outline" disabled={saving} onclick={toggleClosed}>Reopen topic</Button>{/if}
  </div>
{:else if detail}
  {@render composer()}
{/if}
<Dialog.Root bind:open={renaming}><Dialog.Content aria-describedby={undefined}>
  <Dialog.Header><Dialog.Title>Rename topic</Dialog.Title></Dialog.Header>
  <form class="grid gap-3" onsubmit={rename}><Input aria-label="Topic title" required maxlength={100} bind:value={name} />
    <Button type="submit" disabled={!name.trim()}>Save</Button></form>
</Dialog.Content></Dialog.Root>
