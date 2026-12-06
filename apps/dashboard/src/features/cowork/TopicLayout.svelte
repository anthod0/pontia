<script lang="ts">
  import type { Snippet } from 'svelte'
  import { toast } from 'svelte-sonner'
  import DotsThreeIcon from 'phosphor-svelte/lib/DotsThreeIcon'
  import { Badge } from '$lib/components/ui/badge'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import * as Dialog from '$lib/components/ui/dialog'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import { t } from '$lib/i18n'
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
      toast.success($t('common.copied'))
    } catch (cause) { toast.error(String(cause)) }
  }
</script>

<header class={['flex shrink-0 items-center gap-3', mobile ? 'absolute left-16 right-4 top-[calc(env(safe-area-inset-top)+0.5rem)] h-11 bg-surface' : 'h-14 border-b bg-card px-5']}>
  {@render heading()}
  {#if detail}
    {#if detail.topic.archived_at}<Badge variant="secondary">{$t('cowork.topicClosed')}</Badge>{/if}
    <DropdownMenu.Root>
      <DropdownMenu.Trigger class="inline-flex size-11 items-center justify-center" aria-label={$t('cowork.topicActions')}><DotsThreeIcon /></DropdownMenu.Trigger>
      <DropdownMenu.Content align="end">
        {#if authorized && !detail.parent_channel.archived_at}
          <DropdownMenu.Item onSelect={() => {name = detail!.topic.name; renaming = true}}>{$t('common.rename')}</DropdownMenu.Item>
        {/if}
        <DropdownMenu.Item onSelect={copyLink}>{$t('cowork.copyLink')}</DropdownMenu.Item>
        {#if jump}<DropdownMenu.Item onSelect={jump}>{$t('cowork.jumpToMessage')}</DropdownMenu.Item>{/if}
        {#if authorized}
          <DropdownMenu.Item disabled={saving || !!detail.parent_channel.archived_at} onSelect={toggleClosed}>{$t(detail.topic.archived_at ? 'cowork.reopenTopic' : 'cowork.closeTopic')}</DropdownMenu.Item>
        {/if}
      </DropdownMenu.Content>
    </DropdownMenu.Root>
  {/if}
</header>
{@render children()}
{#if detail?.topic.archived_at}
  <div class="flex items-center justify-center gap-2 border-t p-3 text-sm">
    {$t('cowork.closedTopicNotice')}
    {#if authorized && !detail.parent_channel.archived_at}<Button size="sm" variant="outline" disabled={saving} onclick={toggleClosed}>{$t('cowork.reopenTopic')}</Button>{/if}
  </div>
{:else if detail}
  {@render composer()}
{/if}
<Dialog.Root bind:open={renaming}><Dialog.Content aria-describedby={undefined}>
  <Dialog.Header><Dialog.Title>{$t('cowork.renameTopic')}</Dialog.Title></Dialog.Header>
  <form class="grid gap-3" onsubmit={rename}><Input aria-label={$t('cowork.topicTitle')} required maxlength={100} bind:value={name} />
    <Button type="submit" disabled={!name.trim()}>{$t('common.save')}</Button></form>
</Dialog.Content></Dialog.Root>
