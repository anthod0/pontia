<script lang="ts">
  import type { HTMLButtonAttributes } from 'svelte/elements'
  import UsersThreeIcon from 'phosphor-svelte/lib/UsersThreeIcon'
  import CameraIcon from 'phosphor-svelte/lib/CameraIcon'
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import SpinnerGapIcon from 'phosphor-svelte/lib/SpinnerGapIcon'
  import TrashIcon from 'phosphor-svelte/lib/TrashIcon'
  import UploadSimpleIcon from 'phosphor-svelte/lib/UploadSimpleIcon'
  import WarningIcon from 'phosphor-svelte/lib/WarningIcon'
  import * as Card from '$lib/components/ui/card'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import { Label } from '$lib/components/ui/label'
  import { Input } from '$lib/components/ui/input'
  import { Textarea } from '$lib/components/ui/textarea'
  import { Button } from '$lib/components/ui/button'
  import { IsMobile } from '$lib/hooks/is-mobile.svelte'
  import { teamAvatar } from './CoworkPresentation.svelte'
  import { useCowork } from './context'
  import type { Team, TeamMember } from './types'

  type Profile = Pick<Team, 'name' | 'description' | 'avatar_url'>
  let {
    team,
    members,
    onUpdated,
  }: { team: Team; members: TeamMember[]; onUpdated: (profile: Profile) => void } = $props()
  const { cowork, summary } = useCowork()
  const mobile = new IsMobile(640)
  const owner = $derived(members.find((member) => member.role === 'owner'))
  let draftName = $state<string>()
  let draftDescription = $state<string>()
  const name = $derived(draftName ?? team.name)
  const description = $derived(draftDescription ?? team.description ?? '')
  const dirty = $derived(name.trim() !== team.name || description.trim() !== (team.description ?? ''))
  let pending = $state<'avatar' | 'profile' | null>(null)
  let error = $state('')
  let saved = $state(false)
  let avatarInput = $state<HTMLInputElement>()
  $effect(() => {
    if (!saved) return
    const timer = setTimeout(() => (saved = false), 2400)
    return () => clearTimeout(timer)
  })
  function clearStatus() {
    saved = false
    error = ''
  }
  function discard() {
    draftName = undefined
    draftDescription = undefined
    clearStatus()
  }
  async function update(kind: 'profile' | 'avatar', file?: File) {
    if (pending) return
    clearStatus()
    if (file && file.size > 2 * 1024 * 1024) {
      error = 'Choose an image up to 2 MB.'
      return
    }
    pending = kind
    const path = '/teams/' + team.id
    try {
      const profile =
        kind === 'avatar'
          ? await cowork<Profile>(path + '/avatar', file, { method: file ? 'PUT' : 'DELETE' })
          : await cowork<Profile>(
              path,
              { name: name.trim(), description: description.trim() },
              { method: 'PATCH' },
            )
      onUpdated(profile)
      if (kind === 'profile') discard()
      await summary.refresh()
      saved = kind === 'profile'
    } catch (cause) {
      error = String(cause)
    } finally {
      pending = null
    }
  }
</script>

<Card.Root>
  <Card.Header>
    <Card.Title id="team-profile-title" role="heading" aria-level={2} class="flex items-center gap-2"><UsersThreeIcon class="size-4" />Team profile</Card.Title>
    <Card.Description>Name, avatar and description shown to every member.</Card.Description>
  </Card.Header>
  {#if team.role === 'owner'}
    <form
      aria-labelledby="team-profile-title"
      class="grid gap-4"
      oninput={clearStatus}
      onsubmit={(event) => {
        event.preventDefault()
        if (dirty && name.trim()) void update('profile')
      }}
    >
      <Card.Content
        class="grid grid-cols-[auto_minmax(0,1fr)] items-start gap-6 max-sm:grid-cols-1 max-sm:gap-5"
      >
        <div class="max-sm:justify-self-center">
          {#snippet avatarButton(props: HTMLButtonAttributes)}
            <button
              {...props}
              type="button"
              disabled={!!pending}
              aria-label={team.avatar_url ? 'Change team avatar' : 'Upload team avatar'}
              class="group relative block rounded-panel focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:ring-offset-2"
            >
              {@render teamAvatar(team.name, team.avatar_url, 'size-22', true)}
              <span
                class={`absolute inset-0 grid place-items-center rounded-panel bg-black/45 text-white ${pending === 'avatar' ? '' : 'opacity-0 group-hover:opacity-100 group-focus-visible:opacity-100'}`}
              >
                {#if pending === 'avatar'}<SpinnerGapIcon class="size-6 animate-spin" />{:else}<CameraIcon
                    class="size-6"
                  />{/if}
              </span>
              {#if pending !== 'avatar'}<span
                  class="absolute right-1.5 bottom-1.5 grid size-[26px] place-items-center rounded-full border bg-card shadow-sm"
                >
                  <CameraIcon class="size-3.5" />
                </span>{/if}
            </button>
          {/snippet}
          {#if team.avatar_url}
            <DropdownMenu.Root>
              <DropdownMenu.Trigger disabled={!!pending}>
                {#snippet child({ props })}{@render avatarButton(props)}{/snippet}
              </DropdownMenu.Trigger>
              <DropdownMenu.Content align={mobile.current ? 'center' : 'start'}>
                <DropdownMenu.Item onSelect={() => avatarInput?.click()}>
                  <UploadSimpleIcon /> Upload new image…
                </DropdownMenu.Item>
                <DropdownMenu.Item variant="destructive" onSelect={() => void update('avatar')}>
                  <TrashIcon /> Remove image
                </DropdownMenu.Item>
              </DropdownMenu.Content>
            </DropdownMenu.Root>
          {:else}
            {@render avatarButton({ onclick: () => avatarInput?.click() })}
          {/if}
          <input
            hidden
            type="file"
            aria-label="Team avatar file"
            accept="image/png,image/jpeg,image/webp,image/gif"
            bind:this={avatarInput}
            onchange={(event) => {
              const file = event.currentTarget.files?.[0]
              event.currentTarget.value = ''
              if (file) void update('avatar', file)
            }}
          />
        </div>
        <div class="grid gap-4">
          <div class="grid gap-2">
            <Label for="profile-name">Name</Label><Input
              id="profile-name"
              class="max-sm:h-10 max-sm:text-base"
              required
              maxlength={100}
              disabled={pending === 'profile'}
              bind:value={() => name, (value) => (draftName = value)}
            />
          </div>
          <div class="grid gap-2">
            <Label for="profile-description">Description</Label><Textarea
              id="profile-description"
              class="field-sizing-fixed max-sm:text-base"
              rows={3}
              placeholder="What does this team work on?"
              disabled={pending === 'profile'}
              bind:value={() => description, (value) => (draftDescription = value)}
            />
          </div>
        </div>
      </Card.Content>
      <Card.Footer class="gap-2">
        <div
          class="mr-auto flex items-center gap-1.5 text-13 text-muted-foreground"
          role={error ? 'alert' : 'status'}
        >
          {#if pending}<SpinnerGapIcon class="size-4 animate-spin" />{pending === 'profile'
              ? 'Saving…'
              : 'Uploading image…'}
          {:else if error}<WarningIcon class="size-4 shrink-0 text-destructive" /><span
              class="text-destructive"
            >
              {error}
            </span>
          {:else if dirty}Unsaved changes
          {:else if saved}<CheckIcon class="size-4 text-success" /> Saved{/if}
        </div>
        {#if dirty && pending !== 'profile'}<Button
            variant="ghost"
            class="max-sm:h-9 pointer-coarse:min-h-11"
            disabled={!!pending}
            onclick={discard}
          >
            Discard
          </Button>{/if}
        <Button
          type="submit"
          class="max-sm:h-9 pointer-coarse:min-h-11"
          disabled={!!pending || !dirty || !name.trim()}
        >
          Save
        </Button>
      </Card.Footer>
    </form>
  {:else}
    <Card.Content
      class="grid grid-cols-[auto_minmax(0,1fr)] items-center gap-5 max-sm:grid-cols-1 max-sm:justify-items-center max-sm:text-center"
    >
      {@render teamAvatar(team.name, team.avatar_url, 'size-18', true)}
      <div class="grid min-w-0 gap-1 break-words">
        <h3 class="text-lg font-semibold text-heading">{team.name}</h3>
        {#if team.description}<p class="whitespace-pre-wrap text-sm">{team.description}</p>{/if}
        <p class="text-13 text-muted-foreground">
          {team.member_count}
          {team.member_count === 1 ? 'member' : 'members'}{#if owner}
            {' · Owned by '}{owner.display_name ?? owner.user_id}{/if}
        </p>
      </div>
    </Card.Content>
  {/if}
</Card.Root>
