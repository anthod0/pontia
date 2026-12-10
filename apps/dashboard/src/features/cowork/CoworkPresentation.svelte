<script module lang="ts">
  import type { Team } from './types'
  import type { Snippet } from 'svelte'
  import * as Avatar from '$lib/components/ui/avatar'
  import * as Alert from '$lib/components/ui/alert'
  import * as Empty from '$lib/components/ui/empty'
  import { Skeleton } from '$lib/components/ui/skeleton'
  import { Button } from '$lib/components/ui/button'
  import { Badge } from '$lib/components/ui/badge'
  export { teamSummary, teamAvatar, countBadge, errorAlert, messageSkeleton, composerSkeleton, topicsSkeleton, emptyState }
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
{#snippet messageSkeleton(label: string, layout: 'channel' | 'dm' | 'mobile-channel' | 'mobile-dm' | 'opening')}
  {@const mobile = layout === 'mobile-channel' || layout === 'mobile-dm'}
  <div role="status" aria-label={label} class="grid gap-4">
    {#each (layout === 'opening' ? [0] : [0, 1, 2]) as row (row)}
      <div class="flex gap-3">
        {#if !mobile}<Skeleton class="size-9 shrink-0 rounded-full" />{/if}
        <div class={['min-w-0 flex-1', mobile && 'grid gap-1']}>
          <div class={['flex items-center gap-2', layout === 'channel' ? 'h-7' : 'h-5']}><Skeleton class="h-3.5 w-20"/><Skeleton class="h-3 w-12"/></div>
          <div class="flex items-center text-sm leading-relaxed h-[1lh]"><Skeleton class={row === 1 ? 'h-3.5 w-1/3' : 'h-3.5 w-2/3'}/></div>
          {#if layout === 'mobile-channel'}<div class="flex h-11 items-center px-2.5"><Skeleton class="h-3 w-16" /></div>{/if}
        </div>
      </div>
    {/each}
  </div>
{/snippet}
{#snippet composerSkeleton(mobile = false)}
  <div aria-hidden="true" class={['mx-auto flex w-full items-center gap-2 rounded-composer border bg-background', mobile ? 'min-h-[58px] p-1' : 'max-w-[760px] p-1.5']}>
    <Skeleton class={mobile ? 'mobile-icon mb-0.5 rounded-full' : 'size-8 rounded-full'} />
    <Skeleton class="h-3 w-28" />
    <Skeleton class={['ml-auto rounded-full', mobile ? 'mobile-icon mb-0.5' : 'h-9 w-9 sm:w-20']} />
  </div>
{/snippet}
{#snippet topicsSkeleton(mobile = false)}
  <div role="status" aria-label="Loading topics…">
    {#each [0, 1, 2] as row (row)}
      <div class={['grid gap-1 border-b py-2', mobile ? 'min-h-11' : 'px-3']}>
        <div class="flex h-5 items-center justify-between"><Skeleton class="h-3.5 w-1/3" /><Skeleton class="h-3 w-10" /></div>
        <Skeleton class="h-3 w-2/3" />
      </div>
    {/each}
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
