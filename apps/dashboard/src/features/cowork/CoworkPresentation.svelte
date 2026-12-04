<script module lang="ts">
  import type { Team } from './types'
  import type { Snippet } from 'svelte'
  import * as Avatar from '$lib/components/ui/avatar'
  import * as Alert from '$lib/components/ui/alert'
  import * as Empty from '$lib/components/ui/empty'
  import { Skeleton } from '$lib/components/ui/skeleton'
  import { Button } from '$lib/components/ui/button'
  import { Badge } from '$lib/components/ui/badge'
  export { teamSummary, teamAvatar, countBadge, errorAlert, loadingState, emptyState }
</script>

{#snippet teamAvatar(name: string, image?: string | null, size = 'size-8', profile = false)}
  <Avatar.Root
    class={`${profile ? 'rounded-panel! after:rounded-panel!' : 'rounded-field! after:rounded-field!'} overflow-hidden ${size}`}
  >
    {#if image}<Avatar.Image src={image} alt="" class="rounded-none" />{/if}
    <Avatar.Fallback
      class={`rounded-none bg-primary/10 text-primary ${profile ? 'text-2xl font-semibold' : ''}`}
    >
      {profile
        ? name
            .trim()
            .split(/\s+/)
            .slice(0, 2)
            .map((word) => Array.from(word)[0])
            .join('')
            .toUpperCase()
        : name.slice(0, 2)}
    </Avatar.Fallback>
  </Avatar.Root>
{/snippet}
{#snippet teamSummary(team: Team)}
  <div class="flex min-w-0 items-center gap-3 px-2 py-2">
    {@render teamAvatar(team.name, team.avatar_url, 'size-10')}
    <div class="min-w-0">
      <strong class="block truncate text-sm">{team.name}</strong>
      <small class="text-muted-foreground">{team.member_count} {team.member_count === 1 ? 'member' : 'members'} · {team.role === 'owner' ? 'Owner' : 'Member'}</small>
    </div>
  </div>
{/snippet}
{#snippet countBadge(count: number, pending = false)}
  <Badge
    class={`ml-auto h-4 min-w-4 rounded-chip px-1 text-10 text-white tabular-nums ${pending ? 'bg-warning' : ''}`}
  >
    {count > 99 ? '99+' : count}
  </Badge>
{/snippet}
{#snippet errorAlert(message: string, retry?: () => void, label = 'Retry')}
  <Alert.Root
    variant="destructive"
    class="flex flex-wrap items-center justify-between gap-2 has-data-[slot=alert-action]:pr-2.5"
  >
    <Alert.Description class="min-w-0 flex-1 break-words">{message}</Alert.Description>
    {#if retry}<Alert.Action class="static">
        <Button variant="outline" size="sm" class="pointer-coarse:min-h-11" onclick={retry}>{label}</Button>
      </Alert.Action>{/if}
  </Alert.Root>
{/snippet}
{#snippet loadingState(label: string)}
  <div role="status" class="grid w-full gap-2 p-3">
    <span class="sr-only">{label}</span><Skeleton class="h-4 w-32" /><Skeleton class="h-4 w-48 max-w-full" />
  </div>
{/snippet}
{#snippet emptyState(title: string, description?: string, icon?: Snippet)}
  <Empty.Root>
    <Empty.Header>
      {#if icon}<Empty.Media class="size-12 rounded-item bg-muted">{@render icon()}</Empty.Media>{/if}
      <Empty.Title>{title}</Empty.Title>
      {#if description}<Empty.Description>{description}</Empty.Description>{/if}
    </Empty.Header>
  </Empty.Root>
{/snippet}
