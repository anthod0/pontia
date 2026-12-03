<script lang="ts">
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
  let expiry = $state('none'),
    limit = $state('none'),
    date = $state(''),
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
    expiry = 'none'
    limit = 'none'
    date = ''
    count = 1
    dialog = 'invite'
  }
  async function issueInvite(invite?: TeamInvite) {
    const result = invite
      ? await cowork<{ id: string; code: string }>(path + '/invites/' + invite.id + '/reset', {})
      : await cowork<{ id: string; code: string }>(path + '/invites', {
          label: label.trim(),
          expires_at: expiry === 'none' ? null : new Date(date + 'T23:59:59.999').toISOString(),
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
        await cowork(
          path,
          { name: name.trim(), description: description.trim() },
          { method: 'PATCH' },
        )
        dialog = null
        await refreshTeam()
      }
    })
  }
</script>

<main class="h-svh overflow-y-auto bg-surface">
  <div class="mx-auto grid max-w-[760px] gap-4 px-5 py-8">
    <header class="grid gap-2">
      <a href={'/teams/' + slug} class="w-fit text-sm text-muted-foreground hover:text-foreground">
        ← Back to team channels
      </a>
      <h1 class="text-2xl font-semibold">Team settings</h1>
      {#if team}<p class="text-muted-foreground">{team.name}</p>{/if}
    </header>
    {#if error}<p role="alert">{error} <Button variant="outline" onclick={load}>Retry</Button></p>
    {:else if !team || !data}<p role="status">Loading team settings…</p>
    {:else}
      <section class="grid gap-4 rounded-panel border bg-card p-5">
        <div class="flex items-center justify-between">
          <h2 class="font-semibold">My Bots</h2>
          <Button variant="outline" onclick={() => (botsOpen = true)}>Configure</Button>
        </div>
        <dl class="grid gap-4 text-sm">
          <div>
            <dt>Bots added to the team <small class="text-muted-foreground">Visible to all members</small></dt>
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
      </section>
      <MyBotsDialog bind:open={botsOpen} {team} onSaved={load} />
      <section class="rounded-panel border bg-card p-5">
        <h2 class="mb-3 font-semibold">Members and roles</h2>
        <ul class="divide-y">
          {#each data.members as member (member.user_id)}
            {@const who = member.display_name ?? member.user_id}
            <li class="flex items-center gap-3 py-2 text-sm">
              <span
                class="grid size-8 shrink-0 place-items-center overflow-hidden rounded-chip bg-muted"
              >
                {#if member.avatar_url}<img
                    src={member.avatar_url}
                    alt=""
                    class="size-full object-cover"
                  />{:else}{who.slice(0, 1)}{/if}
              </span>
              <span>{who}</span>{#if member.user_id === access.userId}<small
                  class="text-muted-foreground"
                >
                  You
                </small>{/if}
              <span class="ml-auto"></span>
              {#if member.role === 'owner'}<span
                  class="rounded-chip bg-warning/10 px-2 text-warning"
                >
                  Owner
                </span>{:else}Member{/if}
              {#if owner && member.user_id !== access.userId && member.role === 'member'}
                <DropdownMenu.Root>
                  <DropdownMenu.Trigger
                    disabled={busy}
                    aria-label={'Manage ' + who}
                    class="size-8 rounded-action hover:bg-muted"
                  >
                    ⋯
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
            </li>
          {/each}
        </ul>
      </section>
      {#if owner}
        <section id="invites" class="grid gap-4 rounded-panel border bg-card p-5">
          <div class="flex items-center justify-between">
            <h2 class="font-semibold">Invite links</h2>
            <Button variant="outline" disabled={busy} onclick={openInvite}>New invite link</Button>
          </div>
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
              <li class="flex items-center gap-2 py-2 text-sm">
                <div class="mr-auto">
                  <p class="font-medium">
                    {invite.label || 'Invite link'}
                    <span class="text-muted-foreground">…{invite.code_hint}</span>
                  </p>
                  <p class="text-muted-foreground">
                    {invite.expires_at
                      ? new Date(invite.expires_at).toLocaleDateString('en')
                      : 'Never expires'} · {invite.use_count} / {invite.max_uses ?? 'Unlimited'}
                  </p>
                </div>
                <Button
                  variant="outline"
                  size="sm"
                  disabled={busy}
                  onclick={() => run(() => issueInvite(invite))}
                >
                  Reset
                </Button>
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={busy}
                  onclick={() => revoke(invite)}
                >
                  Revoke
                </Button>
              </li>
            {:else}<li class="text-sm text-muted-foreground">No invite links yet</li>{/each}
          </ul>
        </section>
      {/if}
      <section class="grid gap-4 rounded-panel border bg-card p-5">
        <div class="flex items-center justify-between">
          <h2 class="font-semibold">Team</h2>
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
        </div>
        {#if team.description}<p class="text-sm">{team.description}</p>{/if}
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
      </section>
    {/if}
  </div>
</main>

<Dialog.Root
  open={!!dialog}
  onOpenChange={(open) => {
    if (!open && !busy) dialog = null
  }}
>
  <Dialog.Content>
    <Dialog.Header>
      <Dialog.Title>{dialog === 'invite' ? 'New invite link' : 'Edit team profile'}</Dialog.Title>
    </Dialog.Header>
    <form onsubmit={submit} class="grid gap-4">
      {#if dialog === 'invite'}
        <label>Name<Input maxlength={100} required bind:value={label} /></label>
        <fieldset class="grid gap-2">
          <legend>Expiration</legend>
          <div class="flex gap-4">
            <label><input type="radio" bind:group={expiry} value="none" /> Never expires</label>
            <label><input type="radio" bind:group={expiry} value="date" /> Set a date</label>
          </div>
          {#if expiry === 'date'}<Input
              type="date"
              aria-label="Expiration date"
              required
              bind:value={date}
            />{/if}
        </fieldset>
        <fieldset class="grid gap-2">
          <legend>Usage limit</legend>
          <div class="flex gap-4">
            <label><input type="radio" bind:group={limit} value="none" /> Unlimited</label>
            <label><input type="radio" bind:group={limit} value="count" /> Limit uses</label>
          </div>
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
        <label>Team name<Input maxlength={100} required bind:value={name} /></label>
        <label>Team description<Textarea bind:value={description} /></label>
      {/if}
      <Dialog.Footer>
        <Button variant="outline" disabled={busy} onclick={() => (dialog = null)}>Cancel</Button>
        <Button type="submit" disabled={busy || !(dialog === 'invite' ? label : name).trim()}>
          {dialog === 'invite' ? 'Create' : 'Save'}
        </Button>
      </Dialog.Footer>
    </form>
  </Dialog.Content>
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
    {#if confirmation?.transfer}<p class="rounded-field bg-muted p-3 text-sm">Member → Owner</p>{/if}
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
