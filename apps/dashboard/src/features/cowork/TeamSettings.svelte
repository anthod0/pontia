<script lang="ts">
  import { currentLocale } from '$lib/i18n'
  import { humanAvatar } from './MembersPanel.svelte'
  import ResponsiveDialog from '$lib/components/ui/overlay/ResponsiveDialog.svelte'
  import { loadingState, errorAlert, teamAvatar } from './CoworkPresentation.svelte'
  import CameraIcon from 'phosphor-svelte/lib/CameraIcon'
  import ArrowRightIcon from 'phosphor-svelte/lib/ArrowRightIcon'
  import DotsThreeIcon from 'phosphor-svelte/lib/DotsThreeIcon'
  import CaretLeftIcon from 'phosphor-svelte/lib/CaretLeftIcon'
  import { Label } from '$lib/components/ui/label'
  import { Badge } from '$lib/components/ui/badge'
  import * as Item from '$lib/components/ui/item'
  import * as Card from '$lib/components/ui/card'
  import * as RadioGroup from '$lib/components/ui/radio-group'
  import { provideEnglish } from '$lib/i18n/context'
  import { onMount, tick } from 'svelte'
  import { goto } from '$app/navigation'
  import { toast } from 'svelte-sonner'
  import * as Dialog from '$lib/components/ui/dialog'
  import * as AlertDialog from '$lib/components/ui/alert-dialog'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import { Input } from '$lib/components/ui/input'
  import { Textarea } from '$lib/components/ui/textarea'
  import { Button } from '$lib/components/ui/button'
  import { useCowork } from './context'
  import MyBotsDialog from './MyBotsDialog.svelte'
  import type { TeamInvite, TeamMember, TeamSnapshot } from './types'

  provideEnglish()

  let { slug }: { slug?: string } = $props()
  const access = useCowork()
  const { cowork, summary } = access
  let data = $state.raw<TeamSnapshot>()
  let invites = $state<TeamInvite[]>([])
  let banner = $state<{ id: string; url: string; reset: boolean }>()
  const team = $derived(data?.team)
  const owner = $derived(data?.team.role === 'owner')
  const path = $derived('/teams/' + team?.id)
  let busy = $state(false),
    error = $state(''),
    botsOpen = $state(false)
  let dialog = $state<'invite' | 'edit' | null>(null)
  let name = $state(''),
    description = $state(''),
    label = $state('')
  let expiry = $state<number | null>(7),
    limit = $state('none'),
    count = $state(1)
  let confirmation = $state<{
    title: string
    description: string
    action: string
    transfer?: boolean
    commit: () => Promise<void>
  }>()
  const controller = new AbortController()
  const read = <T,>(url: string) => cowork<T>(url, undefined, { signal: controller.signal })

  async function loadInvites(base: string) {
    invites = (await read<{ invites: TeamInvite[] }>(base + '/invites')).invites
  }
  async function load() {
    error = ''
    try {
      data = await read<TeamSnapshot>('/teams/' + slug + '/snapshot')
      if (owner) {
        await loadInvites(path)
        if (location.hash === '#invites') {
          await tick()
          document.getElementById('invites')?.scrollIntoView()
        }
      } else banner = undefined
    } catch (cause) {
      if (!controller.signal.aborted) error = String(cause)
    }
  }
  onMount(() => {
    void load()
    return () => controller.abort()
  })

  async function run(task: () => Promise<void>) {
    if (busy) return
    busy = true
    try {
      await task()
    } catch (cause) {
      toast.error(String(cause))
    } finally {
      busy = false
    }
  }
  async function refreshTeam() {
    await Promise.all([load(), summary.refresh()])
  }
  let avatarInput = $state<HTMLInputElement>()
  function changeAvatar(file?: File) {
    return run(async () => {
      if (file && file.size > 2 * 1024 * 1024) throw new Error('Choose an image up to 2 MiB.')
      await cowork(path + '/avatar', file, { method: file ? 'PUT' : 'DELETE' })
      await refreshTeam()
    })
  }
  function memberAction(member: TeamMember, transfer: boolean) {
    const who = member.display_name ?? member.user_id
    confirmation = {
      title: transfer ? `Transfer ${team!.name} to ${who}?` : `Remove ${who} from the team?`,
      description: transfer
        ? `You will become a member, and ${who} will become the sole owner.`
        : 'This member will lose access to the team. Their bots and default bot setting will also be removed.',
      action: transfer ? 'Transfer ownership' : 'Remove from team',
      transfer,
      async commit() {
        if (transfer) await cowork(path + '/transfer-owner', { member_user_id: member.user_id })
        else await cowork(path + '/members/' + member.user_id, undefined, { method: 'DELETE' })
        await refreshTeam()
      },
    }
  }
  function lifecycle(action: 'Leave team' | 'Archive team' | 'Delete team') {
    confirmation = {
      title: `${action} “${team!.name}”?`,
      action,
      description:
        action === 'Leave team'
          ? 'Your bots and default bot setting will be removed from this team.'
          : action === 'Archive team'
            ? 'This team will be removed from the list of active teams.'
            : 'Deleting this team is permanent.',
      async commit() {
        if (action === 'Archive team') await cowork(path + '/archive', {})
        else
          await cowork(action === 'Leave team' ? path + '/members/me' : path, undefined, {
            method: 'DELETE',
          })
        await summary.refresh()
        if (!controller.signal.aborted) await goto('/teams')
      },
    }
  }
  function openInvite() {
    label = ''
    expiry = 7
    limit = 'none'
    count = 1
    dialog = 'invite'
  }
  async function issueInvite(invite?: TeamInvite) {
    const result = invite
      ? await cowork<{ id: string; code: string }>(path + '/invites/' + invite.id + '/reset', {})
      : await cowork<{ id: string; code: string }>(path + '/invites', {
          label: label.trim(),
          expires_at: expiry === null ? null : new Date(Date.now() + expiry * 86400000).toISOString(),
          max_uses: limit === 'none' ? null : count,
        })
    banner = { id: result.id, url: location.origin + '/teams/join/' + result.code, reset: !!invite }
    dialog = null
    await loadInvites(path)
  }
  function revoke(invite: TeamInvite) {
    confirmation = {
      title: 'Revoke invite link?',
      description: 'People with this link will no longer be able to use it to join the team.',
      action: 'Revoke',
      async commit() {
        await cowork(path + '/invites/' + invite.id, undefined, { method: 'DELETE' })
        if (banner?.id === invite.id) banner = undefined
        await loadInvites(path)
      },
    }
  }
  async function submit(event: SubmitEvent) {
    event.preventDefault()
    await run(async () => {
      if (dialog === 'invite') await issueInvite()
      else {
        await cowork(path, { name: name.trim(), description: description.trim() }, { method: 'PATCH' })
        dialog = null
        await refreshTeam()
      }
    })
  }
</script>

<main class="h-svh overflow-y-auto bg-surface">
  <div class="mx-auto grid max-w-[760px] gap-4 px-5 py-8">
    <header class="grid gap-2">
      <Button href={'/teams/' + slug} variant="ghost" size="sm" class="w-fit">
        <CaretLeftIcon /> Back to team channels
      </Button>
      <h1 class="text-2xl font-semibold">Team settings</h1>
      {#if team}
        <div class="flex items-center gap-3">
          {#if owner}
            <Button
              variant="ghost"
              size="icon"
              class="relative size-12 rounded-field"
              aria-label="Change team avatar"
              title="Change team avatar"
              disabled={busy}
              onclick={() => avatarInput?.click()}
            >
              {@render teamAvatar(team.name, team.avatar_url, 'size-12')}
              <span class="absolute -right-1 -bottom-1 rounded-chip bg-surface p-1 shadow-sm">
                <CameraIcon class="size-3" />
              </span>
            </Button>
            <input
              type="file"
              hidden
              aria-label="Team avatar file"
              accept="image/png,image/jpeg,image/webp,image/gif"
              bind:this={avatarInput}
              onchange={(event) => {
                const file = event.currentTarget.files?.[0]
                event.currentTarget.value = ''
                if (file) void changeAvatar(file)
              }}
            />
          {:else}
            {@render teamAvatar(team.name, team.avatar_url, 'size-12')}
          {/if}
          <p class="min-w-0 flex-1 break-words">{team.name}</p>
          {#if owner && team.avatar_url}
            <Button variant="outline" size="sm" disabled={busy} onclick={() => changeAvatar()}>Clear avatar</Button>
          {/if}
        </div>
      {/if}
    </header>
    {#if error}{@render errorAlert(error, load)}
    {:else if !team || !data}{@render loadingState('Loading team settings…')}
    {:else}
      <Card.Root>
        <Card.Header>
          <Card.Title role="heading" aria-level={2}>My Bots</Card.Title><Card.Action>
            <Button variant="outline" onclick={() => (botsOpen = true)}>Configure</Button>
          </Card.Action>
        </Card.Header><Card.Content class="grid gap-4">
          <dl class="grid gap-4 text-sm">
            <div>
              <dt>
                Bots added to the team <small class="text-muted-foreground">Visible to all members</small>
              </dt>
              <dd>
                {data.bots
                  .filter((b) => b.owner_user_id === access.userId)
                  .map((b) => b.name)
                  .join(', ') || 'None'}
              </dd>
            </div>
            <div>
              <dt>
                My default bot <small class="text-muted-foreground">
                  Only visible to you. Handles mentions on your behalf.
                </small>
              </dt>
              <dd>{data.my_default_bot.bot?.name ?? 'Not set'}</dd>
            </div>
          </dl>
        </Card.Content>
      </Card.Root>
      <MyBotsDialog bind:open={botsOpen} {team} onSaved={load} />
      <Card.Root>
        <Card.Header>
          <Card.Title role="heading" aria-level={2}>Members and roles</Card.Title>
        </Card.Header><Card.Content>
          <ul class="divide-y">
            {#each data.members as member (member.user_id)}
              {@const who = member.display_name ?? member.user_id}
              <li>
                <Item.Root size="sm" class="px-0">
                  <Item.Media>{@render humanAvatar(member, 'size-8')}</Item.Media><Item.Content>
                    <Item.Title>{who}</Item.Title>
                  </Item.Content>{#if member.user_id === access.userId}<small class="text-muted-foreground">
                      You
                    </small>{/if}
                  <Item.Actions>
                    {#if member.role === 'owner'}<Badge variant="warning">Owner</Badge>{:else}Member{/if}
                    {#if owner && member.user_id !== access.userId && member.role === 'member'}
                      <DropdownMenu.Root>
                        <DropdownMenu.Trigger disabled={busy} aria-label={'Manage ' + who}>
                          {#snippet child({ props })}<Button {...props} variant="ghost" size="icon-sm">
                              <DotsThreeIcon />
                            </Button>{/snippet}
                        </DropdownMenu.Trigger>
                        <DropdownMenu.Content align="end">
                          <DropdownMenu.Item onSelect={() => memberAction(member, true)}>
                            Transfer ownership…
                          </DropdownMenu.Item>
                          <DropdownMenu.Item
                            variant="destructive"
                            onSelect={() => memberAction(member, false)}
                          >
                            Remove from team
                          </DropdownMenu.Item>
                        </DropdownMenu.Content>
                      </DropdownMenu.Root>
                    {/if}
                  </Item.Actions>
                </Item.Root>
              </li>
            {/each}
          </ul>
        </Card.Content>
      </Card.Root>
      {#if owner}
        <Card.Root id="invites">
          <Card.Header>
            <Card.Title role="heading" aria-level={2}>Invite links</Card.Title><Card.Action>
              <Button variant="outline" disabled={busy} onclick={openInvite}>New invite link</Button>
            </Card.Action>
          </Card.Header><Card.Content class="grid gap-4">
            {#if banner}<div
                class="grid gap-2 rounded-field border border-primary/30 bg-primary/10 p-3 text-sm text-primary"
              >
                {#if banner.reset}<p>The previous link is no longer valid.</p>{/if}
                <div class="flex items-center gap-2">
                  <span class="min-w-0 flex-1 break-all">{banner.url}</span>
                  <Button
                    variant="outline"
                    onclick={() =>
                      run(async () => {
                        await navigator.clipboard.writeText(banner!.url)
                        toast.success('Copied')
                      })}
                  >
                    Copy
                  </Button>
                </div>
              </div>{/if}
            <ul class="divide-y">
              {#each invites.filter((i) => !i.revoked_at) as invite (invite.id)}
                <li>
                  <Item.Root size="sm" class="px-0">
                    <Item.Content>
                      <Item.Title>
                        {invite.label || 'Invite link'}
                        <span class="text-muted-foreground">…{invite.code_hint}</span>
                      </Item.Title>
                      <Item.Description>
                        {invite.expires_at
                          ? new Date(invite.expires_at).toLocaleDateString($currentLocale)
                          : 'Never expires'} · {invite.use_count} / {invite.max_uses ?? 'Unlimited'}
                      </Item.Description>
                    </Item.Content><Item.Actions>
                      <Button
                        variant="outline"
                        size="sm"
                        disabled={busy}
                        onclick={() => run(() => issueInvite(invite))}
                      >
                        Reset
                      </Button>
                      <Button variant="destructive" size="sm" disabled={busy} onclick={() => revoke(invite)}>
                        Revoke
                      </Button>
                    </Item.Actions>
                  </Item.Root>
                </li>
              {:else}<li class="text-sm text-muted-foreground">No invite links yet</li>{/each}
            </ul>
          </Card.Content>
        </Card.Root>
      {/if}
      <Card.Root>
        <Card.Header>
          <Card.Title role="heading" aria-level={2}>Team</Card.Title><Card.Action>
            {#if owner}<Button
                variant="outline"
                disabled={busy}
                onclick={() => {
                  name = team!.name
                  description = team!.description ?? ''
                  dialog = 'edit'
                }}
              >
                Edit team profile
              </Button>{/if}
          </Card.Action>
        </Card.Header><Card.Content class="grid gap-4">
          {#if team.description}<Card.Description>{team.description}</Card.Description>{/if}
          <div class="flex flex-wrap gap-2 border-t pt-4">
            <Button
              variant="outline"
              disabled={busy || owner}
              aria-describedby="leave-note"
              onclick={() => lifecycle('Leave team')}
            >
              Leave team
            </Button>
            {#if owner}
              <Button variant="outline" disabled={busy} onclick={() => lifecycle('Archive team')}>
                Archive team
              </Button>
              <Button variant="destructive" disabled={busy} onclick={() => lifecycle('Delete team')}>
                Delete team
              </Button>
            {/if}
          </div>
          <p id="leave-note" class="text-xs text-muted-foreground">
            {owner
              ? 'Transfer ownership before leaving the team.'
              : 'Leaving removes your bots and default bot setting from this team.'}
          </p>
        </Card.Content>
      </Card.Root>
    {/if}
  </div>
</main>

<Dialog.Root
  open={!!dialog}
  onOpenChange={(open) => {
    if (!open && !busy) dialog = null
  }}
>
  <ResponsiveDialog
    mode="sheet"
    dismiss={() => {
      if (!busy) dialog = null
    }}
    aria-describedby={undefined}
  >
    <Dialog.Header class="max-sm:mb-4">
      <Dialog.Title>{dialog === 'invite' ? 'New invite link' : 'Edit team profile'}</Dialog.Title>
    </Dialog.Header>
    <form onsubmit={submit} class="grid gap-4">
      {#if dialog === 'invite'}
        <div class="grid gap-2">
          <Label for="settings-name">Name</Label><Input
            id="settings-name"
            maxlength={100}
            required
            bind:value={label}
          />
        </div>
        <fieldset class="grid gap-2">
          <legend>Expiration</legend>
          <RadioGroup.Root
            aria-label="Expiration"
            class="flex flex-wrap gap-4"
            value={expiry === null ? 'never' : String(expiry)}
            onValueChange={(value) => (expiry = value === 'never' ? null : Number(value))}
          >
            {#each [1, 3, 7] as days (days)}
              <div class="flex items-center gap-2">
                <RadioGroup.Item id={'expiry-' + days} value={String(days)} /><Label for={'expiry-' + days}>
                  {days === 1 ? '1 day' : days + ' days'}
                </Label>
              </div>
            {/each}
            {#if team?.allow_permanent_invites}<div class="flex items-center gap-2">
                <RadioGroup.Item id="expiry-never" value="never" /><Label for="expiry-never">
                  Never expires
                </Label>
              </div>{/if}
          </RadioGroup.Root>
        </fieldset>
        <fieldset class="grid gap-2">
          <legend>Usage limit</legend>
          <RadioGroup.Root aria-label="Usage limit" class="flex flex-wrap gap-4" bind:value={limit}>
            {#each ['none', 'count'] as value (value)}
              <div class="flex items-center gap-2">
                <RadioGroup.Item id={'usage-' + value} {value} /><Label for={'usage-' + value}>
                  {value === 'none' ? 'Unlimited' : 'Limit uses'}
                </Label>
              </div>
            {/each}
          </RadioGroup.Root>
          {#if limit === 'count'}<Input
              type="number"
              aria-label="Maximum uses"
              required
              min="1"
              step="1"
              bind:value={count}
            />{/if}
        </fieldset>
      {:else}
        <div class="grid gap-2">
          <Label for="settings-team-name">Team name</Label><Input
            id="settings-team-name"
            maxlength={100}
            required
            bind:value={name}
          />
        </div>
        <div class="grid gap-2">
          <Label for="settings-team-description">Team description</Label><Textarea
            id="settings-team-description"
            bind:value={description}
          />
        </div>
      {/if}
      <Dialog.Footer>
        <Button variant="outline" disabled={busy} onclick={() => (dialog = null)}>Cancel</Button>
        <Button type="submit" disabled={busy || !(dialog === 'invite' ? label : name).trim()}>
          {dialog === 'invite' ? 'Create' : 'Save'}
        </Button>
      </Dialog.Footer>
    </form>
  </ResponsiveDialog>
</Dialog.Root>
<AlertDialog.Root
  open={!!confirmation}
  onOpenChange={(open) => {
    if (!open && !busy) confirmation = undefined
  }}
>
  <AlertDialog.Content>
    <AlertDialog.Header>
      <AlertDialog.Title>{confirmation?.title}</AlertDialog.Title>
      <AlertDialog.Description>{confirmation?.description}</AlertDialog.Description>
    </AlertDialog.Header>
    {#if confirmation?.transfer}<p class="rounded-field bg-muted p-3 text-sm">
        Member <ArrowRightIcon class="inline size-4" /> Owner
      </p>{/if}
    <AlertDialog.Footer>
      <AlertDialog.Cancel disabled={busy}>Cancel</AlertDialog.Cancel>
      <AlertDialog.Action
        disabled={busy}
        variant={confirmation?.transfer ? 'default' : 'destructive'}
        onclick={() =>
          run(async () => {
            await confirmation!.commit()
            confirmation = undefined
          })}
      >
        {confirmation?.action}
      </AlertDialog.Action>
    </AlertDialog.Footer>
  </AlertDialog.Content>
</AlertDialog.Root>
