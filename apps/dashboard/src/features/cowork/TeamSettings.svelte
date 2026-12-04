<script lang="ts">
  import InviteDialog from './InviteDialog.svelte'
  import { currentLocale } from '$lib/i18n'
  import { humanAvatar } from './MembersPanel.svelte'
  import ResponsiveDialog from '$lib/components/ui/overlay/ResponsiveDialog.svelte'
  import { teamAvatar, errorAlert } from './CoworkPresentation.svelte'
  import TeamProfile from './TeamProfile.svelte'
  import TeamSettingsSection from './TeamSettingsSection.svelte'
  import UsersIcon from 'phosphor-svelte/lib/UsersIcon'
  import RobotIcon from 'phosphor-svelte/lib/RobotIcon'
  import LinkIcon from 'phosphor-svelte/lib/LinkIcon'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import UserPlusIcon from 'phosphor-svelte/lib/UserPlusIcon'
  import AtIcon from 'phosphor-svelte/lib/AtIcon'
  import WarningIcon from 'phosphor-svelte/lib/WarningIcon'
  import CameraIcon from 'phosphor-svelte/lib/CameraIcon'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import ArchiveIcon from 'phosphor-svelte/lib/ArchiveIcon'
  import SignOutIcon from 'phosphor-svelte/lib/SignOutIcon'
  import TrashIcon from 'phosphor-svelte/lib/TrashIcon'
  import ArrowRightIcon from 'phosphor-svelte/lib/ArrowRightIcon'
  import DotsThreeIcon from 'phosphor-svelte/lib/DotsThreeIcon'
  import { Badge } from '$lib/components/ui/badge'
  import * as Item from '$lib/components/ui/item'
  import { provideEnglish } from '$lib/i18n/context'
  import { onDestroy, tick } from 'svelte'
  import { toast } from 'svelte-sonner'
  import * as Dialog from '$lib/components/ui/dialog'
  import * as AlertDialog from '$lib/components/ui/alert-dialog'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import { Button } from '$lib/components/ui/button'
  import { useCowork } from './context'
  import MyBotsDialog from './MyBotsDialog.svelte'
  import type { TeamInvite, TeamMember, TeamSnapshot } from './types'

  provideEnglish()

  let {
    data = $bindable(),
    mobile = false,
    refresh,
    onExit,
  }: { data: TeamSnapshot; mobile?: boolean; refresh: () => Promise<void>; onExit: () => void } = $props()
  const access = useCowork()
  const { cowork, summary } = access
  let detail = $state<'profile' | 'members'>()
  let invites = $state<TeamInvite[]>([])
  let banner = $state<{ id: string; url: string; reset: boolean }>()
  const team = $derived(data.team)
  const owner = $derived(data.team.role === 'owner')
  const path = $derived('/teams/' + team.id)
  let busy = $state(false),
    error = $state(''),
    botsOpen = $state(false)
  let inviteOpen = $state(false)
  let confirmation = $state<{
    title: string
    description: string
    action: string
    transfer?: boolean
    commit: () => Promise<void>
  }>()
  const myBots = $derived(
    data.bots
      .filter((bot) => bot.owner_user_id === access.userId)
      .map((bot) => bot.name)
      .join(', ') || 'None',
  )
  const controller = new AbortController()

  async function loadInvites(base: string) {
    invites = (
      await cowork<{ invites: TeamInvite[] }>(base + '/invites', undefined, { signal: controller.signal })
    ).invites
  }
  async function load() {
    error = ''
    try {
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
  $effect(() => {
    void load()
  })
  onDestroy(() => controller.abort())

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
    await Promise.all([refresh(), summary.refresh()])
  }
  function memberAction(member: TeamMember, transfer: boolean) {
    const who = member.display_name ?? member.user_id
    confirmation = {
      title: transfer ? `Transfer ${team.name} to ${who}?` : `Remove ${who} from the team?`,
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
      title: `${action} “${team.name}”?`,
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
        if (!controller.signal.aborted) onExit()
        await summary.refresh()
      },
    }
  }
  async function resetInvite(invite: TeamInvite) {
    const result = await cowork<{ id: string; code: string }>(path + '/invites/' + invite.id + '/reset', {})
    banner = { id: result.id, url: location.origin + '/teams/join/' + result.code, reset: true }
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
</script>

{#snippet actionRow(action: 'Leave' | 'Archive' | 'Delete', consequence: string)}
  {#if mobile}
    <button
      class="mobile-row"
      class:text-destructive={action === 'Delete'}
      disabled={busy}
      onclick={() => lifecycle(`${action} team`)}
    >
      {#if action === 'Archive'}<ArchiveIcon />{:else if action === 'Delete'}<TrashIcon />{:else}<SignOutIcon
        />{/if}{action} team
    </button>
  {:else}
    <Item.Root class="flex-nowrap px-0 py-4">
      <Item.Content>
        <Item.Title>{action} team</Item.Title>
        <Item.Description class="line-clamp-none">{consequence}</Item.Description>
      </Item.Content>
      <Item.Actions>
        <Button
          variant={action === 'Delete' ? 'destructive' : 'outline'}
          disabled={busy}
          onclick={() => lifecycle(`${action} team`)}
        >
          {#if action === 'Archive'}<ArchiveIcon />{:else if action === 'Delete'}<TrashIcon
            />{:else}<SignOutIcon />{/if}
          {action}
        </Button>
      </Item.Actions>
    </Item.Root>
  {/if}
{/snippet}

{#snippet memberList(rows: TeamMember[])}
  <ul class="divide-y">
    {#each rows as member (member.user_id)}
      {@const who = member.display_name ?? member.user_id}
      <li>
        <Item.Root size="sm" class="px-0">
          <Item.Media>
            {@render humanAvatar(member, 'size-8', data.online_user_ids.includes(member.user_id))}
          </Item.Media><Item.Content>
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
                  <DropdownMenu.Item variant="destructive" onSelect={() => memberAction(member, false)}>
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
{/snippet}

<main class={mobile ? '' : 'flex min-w-0 flex-1 flex-col bg-surface'}>
  {#if error}{@render errorAlert(error, load)}
  {:else}
    {#snippet profileForm()}
      <TeamProfile
        {team}
        members={data.members}
        onUpdated={(profile) => {
          data = { ...data, team: { ...data.team, ...profile } }
        }}
      />
    {/snippet}
    {#if !mobile}
      <header class="flex h-14 shrink-0 items-center gap-2 border-b bg-card px-5 text-sm">
        {@render teamAvatar(team.name, team.avatar_url, 'size-6')}
        <span class="truncate text-muted-foreground">{team.name}</span><CaretRightIcon class="size-3" />
        <h1 class="shrink-0 text-base font-semibold">Team settings</h1>
        <Badge variant={owner ? 'warning' : 'secondary'}>{owner ? 'Owner' : 'Member'}</Badge>
      </header>
    {/if}
    <div class={mobile ? '' : 'min-h-0 overflow-y-auto px-5 py-6 xl:px-8'}>
      <div
        class={mobile
          ? 'grid gap-5'
          : 'mx-auto grid max-w-[760px] items-start gap-4 xl:max-w-[1104px] xl:grid-cols-[minmax(0,1.15fr)_minmax(0,1fr)]'}
      >
        <div class="grid min-w-0 gap-4">
          {#if mobile}
            <TeamSettingsSection {mobile} title="Team profile" icon={UsersIcon}>
              <div class="flex items-center gap-3 py-4">
                {#if owner}
                  <button
                    class="relative shrink-0"
                    aria-label="Edit team avatar"
                    onclick={() => (detail = 'profile')}
                  >
                    {@render teamAvatar(team.name, team.avatar_url, 'size-16', true)}
                    <span
                      class="absolute bottom-0 right-0 grid size-5 place-items-center rounded-full border bg-card"
                    >
                      <CameraIcon class="size-3" />
                    </span>
                  </button>
                {:else}{@render teamAvatar(team.name, team.avatar_url, 'size-16', true)}{/if}
                <div>
                  <strong class="text-lg">{team.name}</strong>{#if team.description}<p class="text-sm">
                      {team.description}
                    </p>{/if}
                </div>
              </div>
              {#if owner}<button class="mobile-row text-primary" onclick={() => (detail = 'profile')}>
                  Edit profile<CaretRightIcon class="ml-auto" />
                </button>{/if}
            </TeamSettingsSection>
          {:else}{@render profileForm()}{/if}

          {#snippet inviteMembers()}<Button variant="outline" href="#invites">
              <UserPlusIcon />Invite members
            </Button>{/snippet}
          <TeamSettingsSection
            {mobile}
            title="Members and roles"
            icon={UsersIcon}
            count={data.members.length}
            action={owner ? inviteMembers : undefined}
          >
            {@render memberList(mobile ? data.members.slice(0, 3) : data.members)}
            {#if mobile}<button class="mobile-row" onclick={() => (detail = 'members')}>
                <UsersIcon />All members<span class="ml-auto text-muted-foreground">
                  {data.members.length}
                </span><CaretRightIcon />
              </button>{/if}
          </TeamSettingsSection>
        </div>
        <div class="grid min-w-0 gap-4">
          {#if owner}
            {#snippet newInvite()}<Button variant="outline" onclick={() => (inviteOpen = true)}>
                <PlusIcon />New invite link
              </Button>{/snippet}
            <TeamSettingsSection
              {mobile}
              title="Invite links"
              icon={LinkIcon}
              id="invites"
              description="Anyone with an active link can join as a member."
              action={newInvite}
            >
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
                        {#if mobile}
                          <DropdownMenu.Root>
                            <DropdownMenu.Trigger
                              aria-label={'Manage ' + (invite.label || 'invite link')}
                              class="mobile-icon"
                            >
                              <DotsThreeIcon />
                            </DropdownMenu.Trigger>
                            <DropdownMenu.Content align="end">
                              <DropdownMenu.Item
                                disabled={busy}
                                onSelect={() => run(() => resetInvite(invite))}
                              >
                                Reset
                              </DropdownMenu.Item>
                              <DropdownMenu.Item
                                variant="destructive"
                                disabled={busy}
                                onSelect={() => revoke(invite)}
                              >
                                Revoke
                              </DropdownMenu.Item>
                            </DropdownMenu.Content>
                          </DropdownMenu.Root>
                        {:else}
                          <Button
                            variant="outline"
                            size="sm"
                            disabled={busy}
                            onclick={() => run(() => resetInvite(invite))}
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
                        {/if}
                      </Item.Actions>
                    </Item.Root>
                  </li>
                {:else}<li class="text-sm text-muted-foreground">No invite links yet</li>{/each}
              </ul>

              {#if mobile}<button class="mobile-row text-primary" onclick={() => (inviteOpen = true)}>
                  <PlusIcon />New invite link
                </button>{/if}
            </TeamSettingsSection>
          {/if}

          {#snippet configure()}<Button variant="outline" onclick={() => (botsOpen = true)}>
              Configure
            </Button>{/snippet}
          <TeamSettingsSection
            {mobile}
            title="My Bots"
            icon={RobotIcon}
            description="Your bots in this team."
            action={configure}
          >
            {#if mobile}
              <button class="mobile-row" onclick={() => (botsOpen = true)}>
                <RobotIcon />Bots in this team<span class="ml-auto truncate text-muted-foreground">
                  {myBots}
                </span><CaretRightIcon />
              </button>
              <button class="mobile-row" onclick={() => (botsOpen = true)}>
                <AtIcon />My default bot<span class="ml-auto truncate text-muted-foreground">
                  {data.my_default_bot.bot?.name ?? 'Not set'}
                </span><CaretRightIcon />
              </button>
            {:else}
              <dl class="grid gap-4 text-sm">
                <div>
                  <dt>
                    Bots added to the team <small class="text-muted-foreground">Visible to all members</small>
                  </dt>
                  <dd>
                    {myBots}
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
            {/if}
          </TeamSettingsSection>

          <TeamSettingsSection {mobile} title="Danger zone" icon={WarningIcon} destructive>
            {#if owner}
              {@render actionRow('Archive', 'Remove this team from the list of active teams.')}
              {@render actionRow('Delete', 'Permanently delete this team.')}
            {:else}
              {@render actionRow(
                'Leave',
                'Your bots and default bot setting will be removed from this team.',
              )}
            {/if}
          </TeamSettingsSection>
        </div>
      </div>
    </div>
    <MyBotsDialog bind:open={botsOpen} {team} onSaved={refresh} />
    {#if owner}<InviteDialog
        {team}
        bind:open={inviteOpen}
        onCreated={async (id, url) => {
          banner = { id, url, reset: false }
          await loadInvites(path)
        }}
      />{/if}
    {#if mobile}
      <Dialog.Root
        open={!!detail}
        onOpenChange={(open) => {
          if (!open) detail = undefined
        }}
      >
        <ResponsiveDialog
          mode="sheet"
          dismiss={() => (detail = undefined)}
          aria-describedby={undefined}
          class="max-h-[85dvh] overflow-auto"
        >
          <Dialog.Title>{detail === 'profile' ? 'Edit profile' : 'All members'}</Dialog.Title>
          {#if detail === 'profile'}{@render profileForm()}{:else}{@render memberList(data.members)}{/if}
        </ResponsiveDialog>
      </Dialog.Root>
    {/if}
  {/if}
</main>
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
