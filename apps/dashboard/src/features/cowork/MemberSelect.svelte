<script lang="ts">
  import ResponsiveSelect from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import { Label } from '$lib/components/ui/label'
  import { humanAvatar } from './MembersPanel.svelte'
  import type { TeamMember } from './types'
  let {
    value = $bindable(''),
    members,
    online,
  }: { value?: string; members: TeamMember[]; online: string[] } = $props()
  const id = $props.id()
  const selected = $derived(members.find((member) => member.user_id === value))
</script>

<div class="grid gap-2">
  <Label for={id}>Select a member</Label>
  <ResponsiveSelect
    {id}
    label="Select a member"
    bind:value
    options={members}
    keyOf={(m) => m.user_id}
    labelOf={(m) => m.display_name ?? m.user_id}
    triggerClass="w-full"
  >
    {#snippet trigger()}{selected?.display_name ?? selected?.user_id ?? 'Choose a member'}{/snippet}
    {#snippet option(m)}{@render humanAvatar(m, 'size-6', online.includes(m.user_id))}{m.display_name ??
        m.user_id}{/snippet}
  </ResponsiveSelect>
</div>
