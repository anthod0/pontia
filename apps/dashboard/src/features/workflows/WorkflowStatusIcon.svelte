<script lang="ts">
  import CircleDashedIcon from 'phosphor-svelte/lib/CircleDashedIcon'
  import CircleNotchIcon from 'phosphor-svelte/lib/CircleNotchIcon'
  import ChatCircleDotsIcon from 'phosphor-svelte/lib/ChatCircleDotsIcon'
  import PauseCircleIcon from 'phosphor-svelte/lib/PauseCircleIcon'
  import HandPalmIcon from 'phosphor-svelte/lib/HandPalmIcon'
  import XCircleIcon from 'phosphor-svelte/lib/XCircleIcon'
  import ProhibitIcon from 'phosphor-svelte/lib/ProhibitIcon'
  import CheckCircleIcon from 'phosphor-svelte/lib/CheckCircleIcon'
  import WarningCircleIcon from 'phosphor-svelte/lib/WarningCircleIcon'
  import type { WorkflowNodeStatus } from '../../api/types'

  let { status, class: className = '' }: { status: WorkflowNodeStatus; class?: string } = $props()
</script>

{#if status === 'pending'}
  <CircleDashedIcon class={className} />
{:else if status === 'starting'}
  <CircleNotchIcon class={[className, 'animate-spin']} />
{:else if status === 'running'}
  <span class={['size-2 rounded-full bg-current shadow-[0_0_0_3px_color-mix(in_srgb,currentColor_22%,transparent)]', className]}></span>
{:else if status === 'waiting_for_interaction'}
  <ChatCircleDotsIcon weight="fill" class={className} />
{:else if status === 'paused'}
  <PauseCircleIcon class={className} />
{:else if status === 'blocked'}
  <HandPalmIcon weight="fill" class={className} />
{:else if status === 'failed'}
  <XCircleIcon weight="fill" class={className} />
{:else if status === 'cancelled'}
  <ProhibitIcon class={className} />
{:else if status === 'completed'}
  <CheckCircleIcon weight="fill" class={className} />
{:else}
  <WarningCircleIcon class={className} />
{/if}
