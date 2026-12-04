<script lang="ts">
  import { teamAvatar, errorAlert, loadingState } from './CoworkPresentation.svelte'
  import CaretLeftIcon from 'phosphor-svelte/lib/CaretLeftIcon'
  import * as Card from '$lib/components/ui/card'
  import { goto } from '$app/navigation'
  import { onMount } from 'svelte'
  import LinkBreakIcon from 'phosphor-svelte/lib/LinkBreakIcon'
  import { Button } from '$lib/components/ui/button'
  import { useDashboardHost } from '../../device/hostContext'
  import { useCowork, CoworkError } from './context'

  const { cowork, profile } = useCowork()
  let { code }: { code: string } = $props()
  const host = useDashboardHost()
  const path = $derived('/invites/' + encodeURIComponent(code))
  let preview = $state<{
    name: string
    avatar_url: string | null
    member_count: number
    inviter: string
    status: string
    already_member: boolean
    team_id: string
  }>()
  const existing = $derived(
    !host.signInUrl && (preview?.already_member || preview?.status === 'already_member'),
  )
  let error = $state('')
  let invalid = $state(false)
  let busy = $state(false)
  let displayName = $state<string | null>(null)
  $effect(() => {
    if (!host.listConfirmed || host.signInUrl) return
    const request = new AbortController()
    void profile(request.signal)
      .then((p) => {
        if (!request.signal.aborted) displayName = p.displayName
      })
      .catch(() => {})
    return () => request.abort()
  })
  async function load() {
    error = ''
    try {
      preview = await cowork(path)
      invalid = !!preview && !['active', 'already_member', 'team_full'].includes(preview.status)
    } catch (e) {
      if (e instanceof CoworkError && [404, 410].includes(e.status)) {
        preview = undefined
        invalid = true
      } else error = String(e)
    }
  }
  onMount(() => {
    void load()
  })
  async function join() {
    if (host.signInUrl) {
      location.assign(host.signInUrl)
      return
    }
    busy = true
    try {
      if (existing && preview) {
        await goto('/teams/' + preview.team_id)
        return
      }
      const result = await cowork<{ team_id: string }>(path + '/join', {})
      await goto('/teams/' + result.team_id)
    } catch (e) {
      if (e instanceof CoworkError && e.message === 'invalid_invite') await load()
      else if (e instanceof CoworkError && e.message === 'member_removed' && preview) {
        preview.status = 'removed'
      } else if (e instanceof CoworkError && e.message === 'team_full' && preview) {
        preview.status = 'team_full'
      } else error = String(e)
    } finally {
      busy = false
    }
  }
</script>

<div class="flex min-h-svh flex-col bg-surface">
  <a href="/" class="flex items-center gap-2 p-5 font-semibold">
    <img src="/logo.svg" alt="" class="size-8" />Pontia
  </a>
  <main class="grid flex-1 place-items-center p-4">
    <Card.Root class="w-full max-w-[460px]">
      <Card.Content class="grid justify-items-center gap-4 text-center">
        {#if preview?.status === 'removed'}
          <h1 class="text-2xl font-semibold">{preview.name}</h1>
          {@render errorAlert('You were removed from this team and cannot rejoin.')}
          <Button class="h-10 w-full" disabled>Join team</Button>
          <Button variant="ghost" size="sm" href="/"><CaretLeftIcon />Back to Pontia</Button>
        {:else if invalid}<LinkBreakIcon class="size-10 text-destructive" />
          <h1 class="text-lg font-semibold text-destructive">This invite link is no longer valid</h1>
          <p>
            {preview?.status === 'exhausted'
              ? 'This link has reached its usage limit.'
              : preview?.status === 'expired'
                ? 'This link has expired.'
                : preview?.status === 'revoked'
                  ? 'This link has been revoked.'
                  : 'This link is invalid.'}
          </p>
          <p class="text-sm text-muted-foreground">Ask the person who invited you for a new link.</p>
          <Button variant="ghost" size="sm" href="/"><CaretLeftIcon />Back to Pontia</Button>
        {:else if preview}
          <p>{preview.inviter} invited you to join</p>
          {@render teamAvatar(preview.name, preview.avatar_url, 'size-16 text-2xl')}
          <h1 class="text-2xl font-semibold">{preview.name}</h1>
          <p>{preview.member_count} {preview.member_count === 1 ? 'member' : 'members'}</p>
          <p class="text-sm text-muted-foreground">
            Join to view team channels and start direct messages with teammates.
          </p>
          {#if preview.status === 'team_full'}
            <p role="status">This team has reached its member limit.</p>
          {:else if host.signInUrl}
            <p class="text-sm">Sign in to join</p>
          {:else if displayName}<p class="text-sm">
              {existing ? 'Signed in as' : 'Joining as'}
              {displayName} ·
              <Button
                variant="link"
                size="sm"
                href="https://pontia.dev/settings/account"
                target="_blank"
                rel="noopener"
              >
                Switch account
              </Button>
            </p>{/if}
          {#if !existing}<p class="text-sm text-muted-foreground">
              Your devices and bots won’t be added automatically.
            </p>{/if}
          <Button
            class="h-10 w-full"
            disabled={preview.status === 'team_full' || busy || (!host.signInUrl && !host.listConfirmed)}
            onclick={join}
          >
            {host.signInUrl ? 'Sign in and join' : existing ? 'Open team' : 'Join team'}
          </Button><Button variant="link" href="/">Maybe later</Button>
        {:else if !error}{@render loadingState('Loading invite…')}{/if}
        {#if error || (!host.signInUrl && host.loadError)}{@render errorAlert(
            error || String(host.loadError),
            () => {
              host.retryActiveOrRefresh()
              void load()
            },
          )}{/if}
      </Card.Content>
    </Card.Root>
  </main>
</div>
