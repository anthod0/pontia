<script lang="ts">
  import type { Snippet } from 'svelte'
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import type { PresencePreference, Team } from './types'
  import type { TeamPresence } from './presence.svelte'

  let { team, mobile, preference, presence, rowClass, children }: {
    team: Team
    mobile: boolean
    preference: PresencePreference
    presence: TeamPresence
    rowClass: string
    children: Snippet
  } = $props()
  let open = $state(false)
  const title = $derived(`Status in ${team.name}`)
  const options = ['online', 'invisible'] as const
  function select(value: PresencePreference) {
    open = false
    if (value !== preference) void presence.select(team.id, value)
  }
</script>

{#snippet option(value: PresencePreference)}
  <span class={['size-2.5 shrink-0 rounded-full', value === 'online' ? 'bg-idle' : 'border-2 border-inactive']}></span>
  <span class="grid text-left">
    <span class={['font-medium', mobile && 'text-base']}>{value === 'online' ? 'Online' : 'Appear offline'}</span>
    <span class="text-xs text-muted-foreground">{value === 'online' ? 'Teammates see when you’re here' : 'Teammates see you as offline'}</span>
  </span>
{/snippet}

{#if mobile}
  <Sheet.Root bind:open>
    <Sheet.Trigger data-testid="my-presence" data-preference={preference} class={rowClass}>{@render children()}</Sheet.Trigger>
    <BottomSheet dismiss={() => (open = false)} aria-describedby={undefined} showCloseButton={false}>
      <Sheet.Title class="py-3 font-semibold">{title}</Sheet.Title>
      <fieldset aria-label={title} class="mb-3 divide-y rounded-panel border bg-card px-3">
        {#each options as value (value)}
          <label class="mobile-row relative min-h-16 gap-3 has-checked:text-primary has-focus-visible:outline">
            <input type="radio" disabled={presence.saving} name="team-presence" {value} checked={value === preference} onclick={() => select(value)} class="absolute inset-0 cursor-pointer opacity-0" />
            {@render option(value)}
            {#if preference === value}<CheckIcon class="ml-auto" />{/if}
          </label>
        {/each}
      </fieldset>
    </BottomSheet>
  </Sheet.Root>
{:else}
  <DropdownMenu.Root bind:open>
    <DropdownMenu.Trigger class={rowClass}>{@render children()}</DropdownMenu.Trigger>
    <DropdownMenu.Content side="bottom" align="end" class="w-[248px]">
      <DropdownMenu.Label>{title}</DropdownMenu.Label>
      <DropdownMenu.RadioGroup value={preference}>
        {#each options as value (value)}
          <DropdownMenu.RadioItem disabled={presence.saving} {value} onSelect={() => select(value)} class="gap-2 py-2 pr-6 [&_[data-slot=dropdown-menu-radio-item-indicator]]:text-primary">
            {@render option(value)}
          </DropdownMenu.RadioItem>
        {/each}
      </DropdownMenu.RadioGroup>
    </DropdownMenu.Content>
  </DropdownMenu.Root>
{/if}
