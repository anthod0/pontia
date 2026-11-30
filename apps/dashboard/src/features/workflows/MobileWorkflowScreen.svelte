<script lang="ts">
  import { createQuery } from '@tanstack/svelte-query'
  import { untrack } from 'svelte'
  import { navigate } from '$lib/navigation'
  import { useDeviceRuntime } from '../../device/context'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import type { WorkflowDetailView } from '../../api/types'
  import WorkflowPanel from './WorkflowPanel.svelte'

  type Target =
    | { kind: 'bot'; botId: string }
    | {
        kind: 'session'
        sessionId: string
        workflowId: string | null
        currentSessionNodeId: string | null
      }

  let { target, onquote }: { target: Target; onquote: (workflow: WorkflowDetailView) => void } = $props()

  const device = useDeviceRuntime()
  const stack = useMobileStack()!
  const workflows = createQuery(() => ({
    queryKey: ['workflows', device.id, target.kind, target.kind === 'bot' ? target.botId : target.sessionId],
    queryFn: ({ signal }) => device.api.listWorkflows(
      target.kind === 'bot' ? { botId: target.botId } : { sessionId: target.sessionId },
      signal,
    ),
  }), () => device.queryClient)
  let selectedId = $state<string | null>(untrack(() => target.kind === 'session' ? target.workflowId : null))

  function openSession(nodeSessionId: string): void {
    void navigate(`/chat/${encodeURIComponent(nodeSessionId)}`)
  }

  function quote(workflow: WorkflowDetailView): void {
    stack.back(() => onquote(workflow))
  }
</script>

<div class="flex h-full min-h-0 flex-col">
  <WorkflowPanel
    {device}
    items={workflows.data}
    listLoading={workflows.isPending}
    listError={workflows.error}
    active
    currentSessionId={target.kind === 'session' ? target.sessionId : null}
    currentSessionNodeId={target.kind === 'session' ? target.currentSessionNodeId : null}
    bind:selectedId
    onretry={() => void workflows.refetch()}
    onopensession={openSession}
    onquote={quote}
  />
</div>
