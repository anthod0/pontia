<script lang="ts">
  import InviteDialog from './InviteDialog.svelte'
  import { currentLocale } from '$lib/i18n'
  import { humanAvatar } from './MembersPanel.svelte'
  import { teamAvatar, errorAlert } from './CoworkPresentation.svelte'
  import TeamProfile from './TeamProfile.svelte'
  import TeamSettingsSection from './TeamSettingsSection.svelte'
  import UsersIcon from 'phosphor-svelte/lib/UsersIcon'
  import RobotIcon from 'phosphor-svelte/lib/RobotIcon'
  import LinkIcon from 'phosphor-svelte/lib/LinkIcon'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import UserPlusIcon from 'phosphor-svelte/lib/UserPlusIcon'
  import AtIcon from 'phosphor-svelte/lib/AtIcon'
  import CaretRightIcon from 'phosphor-svelte/lib/CaretRightIcon'
  import ArchiveIcon from 'phosphor-svelte/lib/ArchiveIcon'
  import SignOutIcon from 'phosphor-svelte/lib/SignOutIcon'
  import TrashIcon from 'phosphor-svelte/lib/TrashIcon'
  import ArrowRightIcon from 'phosphor-svelte/lib/ArrowRightIcon'
  import DotsThreeIcon from 'phosphor-svelte/lib/DotsThreeIcon'
  import { Badge } from '$lib/components/ui/badge'
  import * as Item from '$lib/components/ui/item'
  import { provideEnglish } from '$lib/i18n/context'
  import { onDestroy, type Snippet } from 'svelte'
  import { page } from '$app/state'
  import { goto } from '$app/navigation'
  import * as Tabs from '$lib/components/ui/tabs'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  import { toast } from 'svelte-sonner'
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
  const stack = useMobileStack()
  const tabs = [
    { name: 'General', hash: '' },
    { name: 'Members', hash: '#members' },
    { name: 'Invites', hash: '#invites' },
    { name: 'My Bots', hash: '#bots' },
  ]
  const tab = $derived(tabs.find((item) => item.hash === page.url.hash)?.name ?? 'General')
  function selectTab(name: string) {
    const url = new URL(page.url)
    url.hash = tabs.find((item) => item.name === name)!.hash
    void goto(url, { replaceState: true, noScroll: true, keepFocus: true })
  }
  function openDetail(title: string, content: Snippet) {
    stack?.open({ singleLineTitle: () => title, content, backLabel: 'Back' })
  }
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
  const myBots = $derived(data.bots.filter((bot) => bot.owner_user_id === access.userId))
  const links = $derived(invites.filter((invite) => !invite.revoked_at))
  const activeInviteCount = $derived(
    links.filter(
      (link) =>
        (!link.expires_at || Date.parse(link.expires_at) > Date.now()) &&
        (link.max_uses == null || link.use_count < link.max_uses),
    ).length,
  )
  const teamOwner = $derived(data.members.find((member) => member.role === 'owner'))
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
      class:text-destructive={action !== 'Archive'}
      disabled={busy}
      onclick={() => lifecycle(`${action} team`)}
    >
      {#if action === 'Archive'}<ArchiveIcon />{:else if action === 'Delete'}<TrashIcon />{:else}<SignOutIcon
        />{/if}{action} team
    </button>
  {:else}
    <Item.Root class="flex-nowrap px-0 py-2.5">
      <Item.Content>
        <Item.Title>{action} team</Item.Title>
        <Item.Description class="line-clamp-none">{consequence}</Item.Description>
      </Item.Content>
      <Item.Actions>
        <Button
          variant={action === 'Delete' ? 'destructive' : 'outline'}
          class={action === 'Leave' ? 'text-destructive border-destructive/30' : ''}
          size="sm"
          disabled={busy}
          onclick={() => lifecycle(`${action} team`)}
        >
          {#if action === 'Archive'}<ArchiveIcon />{:else if action === 'Delete'}<TrashIcon
            />{:else}<SignOutIcon />{/if}
          {action === 'Leave' ? 'Leave team' : action}
        </Button>
      </Item.Actions>
    </Item.Root>
  {/if}
{/snippet}

{#snippet memberList(rows: TeamMember[])}
  <ul class={mobile ? 'divide-y' : !owner ? 'grid grid-cols-2 gap-x-6' : ''}>
    {#each rows as member (member.user_id)}
      {@const who = member.display_name ?? member.user_id}
      <li>
        <Item.Root size="sm" class={mobile ? 'min-h-[52px] px-0' : 'px-0'}>
          <Item.Media>
            {@render humanAvatar(member, 'size-8', data.online_user_ids.includes(member.user_id))}
          </Item.Media><Item.Content>
            <Item.Title class="min-w-0">
              <span class="truncate">{who}</span>{#if member.user_id === access.userId}<small
                  class="text-muted-foreground"
                >
                  You
                </small>{/if}
            </Item.Title>
          </Item.Content>
          <Item.Actions>
            {#if member.role === 'owner'}<Badge variant="warning">Owner</Badge>{:else}<small
                class="text-muted-foreground"
              >
                Member
              </small>{/if}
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

{#snippet profile()}
  {#if owner}
    <TeamSettingsSection
      {mobile}
      title="Profile"
      description="Name, avatar and description shown to every member."
    >
      <TeamProfile
        {team}
        onUpdated={(profile) => {
          data = { ...data, team: { ...team, ...profile } }
        }}
      />
    </TeamSettingsSection>
  {/if}
{/snippet}

{#snippet overview()}
  <section class={mobile ? 'rounded-panel border bg-card p-4' : ''}>
    <div class="flex items-center gap-4">
      {@render teamAvatar(team.name, team.avatar_url, mobile ? 'size-14' : 'size-16', true)}
      <div class="min-w-0">
        <h2 class={['truncate font-semibold text-heading', mobile ? 'text-lg' : 'text-xl']}>{team.name}</h2>
        {#if !mobile && team.description}<p class="whitespace-pre-wrap break-words text-sm">
            {team.description}
          </p>{/if}
        <p class="text-13 text-muted-foreground">
          {data.members.length}
          {data.members.length === 1 ? 'member' : 'members'}{#if owner}
            · Owner{:else if !mobile && teamOwner}
            · Owned by {teamOwner.display_name ?? teamOwner.user_id}{/if}
        </p>
      </div>
      {#if owner}<Button
          class="ml-auto min-h-11 rounded-chip px-4"
          variant="secondary"
          onclick={() => openDetail('Edit profile', profile)}
        >
          Edit
        </Button>{/if}
    </div>
    {#if mobile && team.description}<p class="mt-3 whitespace-pre-wrap break-words text-sm">
        {team.description}
      </p>{/if}
  </section>
{/snippet}

{#snippet members()}
  {#snippet inviteMembers()}<Button
      variant="outline"
      size="sm"
      onclick={() => (mobile ? openDetail('Invite links', inviteLinks) : selectTab('Invites'))}
    >
      <UserPlusIcon />Invite members
    </Button>{/snippet}
  <TeamSettingsSection
    {mobile}
    title={mobile ? `${data.members.length} ${data.members.length === 1 ? 'member' : 'members'}` : 'Members'}
    count={mobile ? undefined : data.members.length}
    description={owner ? 'Owners manage the team profile, members and invite links.' : undefined}
    action={owner ? inviteMembers : undefined}
  >
    {@render memberList(data.members)}
  </TeamSettingsSection>
  {#if mobile && owner}<p class="mx-1 mt-2 text-13 text-muted-foreground">
      Tap ⋯ to transfer ownership or remove a member.
    </p>{/if}
{/snippet}

{#snippet inviteLinks()}
  {#if owner}
    {#snippet newInvite()}<Button variant="outline" size="sm" onclick={() => (inviteOpen = true)}>
        <PlusIcon />New invite link
      </Button>{/snippet}
    <TeamSettingsSection
      {mobile}
      title={mobile ? 'Manage links' : 'Invite links'}
      count={links.length}
      description="Anyone with an active link can join as a member."
      action={mobile ? undefined : newInvite}
    >
      {#if banner}<div
          class="grid gap-2 rounded-field border border-primary/30 bg-primary/10 p-3 text-sm text-primary"
        >
          {#if banner.reset}<p>The previous link is no longer valid.</p>{:else}<p>
              Link created. Copy it and share it with the people you want to invite.
            </p>{/if}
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
      <ul class={mobile ? 'divide-y' : ''}>
        {#each links as invite (invite.id)}
          <li>
            <Item.Root size="sm" class="px-0">
              {#if !mobile}<span class="grid size-8 place-items-center rounded-full bg-muted">
                  <LinkIcon class="size-4" />
                </span>{/if}<Item.Content>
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
                      <DropdownMenu.Item disabled={busy} onSelect={() => run(() => resetInvite(invite))}>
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
                    variant="ghost"
                    class="text-destructive"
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
    {#if mobile}<p class="mx-1 mt-2 text-13 text-muted-foreground">
        Anyone with an active link can join as a member. Reset or revoke a link from its ⋯ menu.
      </p>{/if}
  {/if}
{/snippet}

{#snippet botNames(bots: typeof myBots, empty: string)}
  {#each bots as bot (bot.id)}
    <span
      class={[
        'inline-flex min-w-0 max-w-full items-center gap-1.5',
        !mobile && 'rounded-chip border bg-card px-2.5 py-1 text-13',
      ]}
    >
      <BotAvatar
        shape={bot.avatar_shape ?? 'classic'}
        color={bot.avatar_color ?? 'aqua'}
        class="size-4 shrink-0"
      /><span class="truncate">{bot.name}</span>
    </span>
  {:else}{empty}{/each}
{/snippet}
{#snippet bots()}
  {#snippet configure()}<Button variant="outline" size="sm" onclick={() => (botsOpen = true)}>
      Configure
    </Button>{/snippet}
  <TeamSettingsSection
    {mobile}
    title="My Bots"
    description="Your bots in this team. Only you can change these."
    action={mobile ? undefined : configure}
  >
    {#each [{ label: mobile ? 'Bots in this team' : 'Bots added to the team', description: 'Visible to all members, who can @mention them.', icon: RobotIcon, entries: myBots, empty: 'None' }, { label: 'My default bot', description: 'Only visible to you. Handles mentions on your behalf.', icon: AtIcon, entries: data.my_default_bot.bot ? [data.my_default_bot.bot] : [], empty: 'Not set' }] as { label, description, icon: Icon, entries, empty } (label)}
      {#if mobile}
        <button class="mobile-row" onclick={() => (botsOpen = true)}>
          <Icon /><span class="shrink-0">{label}</span>
          <span class="ml-auto flex min-w-0 items-center gap-1 overflow-hidden text-muted-foreground">
            {@render botNames(entries, empty)}
          </span><CaretRightIcon />
        </button>
      {:else}
        <div class="flex items-center justify-between gap-5 py-2.5 text-sm">
          <div>
            <strong class="font-medium">{label}</strong>
            <p class="text-13 text-muted-foreground">
              {description}
            </p>
          </div>
          <div class="flex min-w-0 flex-wrap justify-end gap-1.5">
            {@render botNames(entries, empty)}
          </div>
        </div>
      {/if}
    {/each}
  </TeamSettingsSection>
{/snippet}

{#snippet lifecycleSection()}
  <section>
    <TeamSettingsSection
      {mobile}
      title={owner && !mobile ? 'Danger zone' : undefined}
      description="Only owners can archive or delete the team."
    >
      {#if owner}
        {@render actionRow('Archive', 'Remove this team from the list of active teams.')}
        {@render actionRow('Delete', "Permanently delete this team. This can't be undone.")}
      {:else}
        {@render actionRow('Leave', 'Your bots and default bot setting will be removed from this team.')}
      {/if}
    </TeamSettingsSection>
    {#if owner && mobile}<p class="mx-1 mt-2 text-13 text-muted-foreground">
        Archived teams leave the active team list. Deleting is permanent.
      </p>{/if}
  </section>
{/snippet}

<main class={mobile ? '' : 'flex min-w-0 flex-1 flex-col bg-surface'}>
  {#if error}{@render errorAlert(error, load)}
  {:else}
    {#if mobile}
      <div class="grid gap-5 pt-2">
        {@render overview()}
        {#if owner}
          <TeamSettingsSection {mobile} title="Manage">
            <button class="mobile-row" onclick={() => openDetail('Members', members)}>
              <UsersIcon />Members<span class="ml-auto flex items-center gap-2 text-muted-foreground">
                <span class="flex -space-x-2">
                  {#each data.members.slice(0, 3) as member (member.user_id)}{@render humanAvatar(
                      member,
                      'size-5',
                    )}{/each}
                </span>{data.members.length}
              </span><CaretRightIcon />
            </button>
            <button class="mobile-row" onclick={() => openDetail('Invite links', inviteLinks)}>
              <LinkIcon />Invite links<span class="ml-auto text-muted-foreground">
                {activeInviteCount} active
              </span><CaretRightIcon />
            </button>
            <button class="mobile-row" onclick={() => openDetail('My Bots', bots)}>
              <RobotIcon />My Bots<span
                class="ml-auto flex min-w-0 gap-1 overflow-hidden text-muted-foreground"
              >
                {@render botNames(myBots, 'None')}
              </span><CaretRightIcon />
            </button>
          </TeamSettingsSection>
        {:else}
          <TeamSettingsSection {mobile} title="Members" count={data.members.length}>
            {@render memberList(data.members.slice(0, 4))}
            <button class="mobile-row" onclick={() => openDetail('Members', members)}>
              <UsersIcon />All members<span class="ml-auto text-muted-foreground">
                {data.members.length}
              </span><CaretRightIcon />
            </button>
          </TeamSettingsSection>
          {@render bots()}
        {/if}
        {@render lifecycleSection()}
      </div>
    {:else}
      <header class="flex h-14 shrink-0 items-center gap-2 border-b bg-card px-5 text-sm">
        {@render teamAvatar(team.name, team.avatar_url, 'size-6')}
        <span class="truncate text-muted-foreground">{team.name}</span><CaretRightIcon class="size-3" />
        <h1 class="shrink-0 text-base font-semibold">{owner ? 'Team settings' : 'Team info'}</h1>
        {#if owner}<Badge variant="warning">Owner</Badge>{/if}
      </header>
      <div class="min-h-0 overflow-y-auto px-6 lg:px-10">
        <div class="mx-auto max-w-[720px] pb-10">
          {#if owner}
            <Tabs.Root value={tab} onValueChange={selectTab} class="gap-0 pt-5">
              <Tabs.List
                variant="line"
                class="w-full justify-start gap-6 border-b px-0 group-data-horizontal/tabs:h-10"
              >
                {#each tabs as { name: label } (label)}
                  <Tabs.Trigger value={label} class="flex-none px-0">
                    {label}{#if label === 'Members' || label === 'Invites'}<span
                        class="font-normal text-muted-foreground"
                      >
                        {label === 'Members' ? data.members.length : links.length}
                      </span>{/if}
                  </Tabs.Trigger>
                {/each}
              </Tabs.List>
              <Tabs.Content value="General" class="pt-8">
                {@render profile()}
                <div class="mt-8 border-t pt-8">{@render lifecycleSection()}</div>
              </Tabs.Content>
              <Tabs.Content value="Members" class="pt-8">{@render members()}</Tabs.Content>
              <Tabs.Content value="Invites" class="pt-8">{@render inviteLinks()}</Tabs.Content>
              <Tabs.Content value="My Bots" class="pt-8">{@render bots()}</Tabs.Content>
            </Tabs.Root>
          {:else}
            <div class="space-y-8 pt-9 [&>section+section]:border-t [&>section+section]:pt-8">
              {@render overview()}{@render members()}{@render bots()}{@render lifecycleSection()}
            </div>
          {/if}
        </div>
      </div>
    {/if}
    <MyBotsDialog bind:open={botsOpen} {team} onSaved={refresh} />
    {#if owner}<InviteDialog
        {team}
        bind:open={inviteOpen}
        onCreated={async (id, url) => {
          banner = { id, url, reset: false }
          await loadInvites(path)
        }}
      />{/if}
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
