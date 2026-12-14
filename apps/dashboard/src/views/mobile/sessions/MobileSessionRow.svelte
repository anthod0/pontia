<script lang="ts">
  import { sessionClientKey } from '../../../clients'
  import MobileSessionSwipe from './MobileSessionSwipe.svelte'
  import type { Snippet } from 'svelte'
  import * as ContextMenu from '$lib/components/ui/context-menu'
  import { t, currentLocale } from '$lib/i18n'
  import SessionStateDot from './SessionStateDot.svelte'
  import { navigate } from '$lib/navigation'
  import { sessionChatTitle } from '$lib/session-chat/sessionChat'
  import { clientSessionLabel } from '../../../clients'
  import ClientIcon from '../../../components/chat/ClientIcon.svelte'
  import {formatRelativeTime} from '$lib/format'
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  import type { SessionView } from '../../../api/types'
  let {
    session,
    menu,
    pin,
    archive,
    busy,
    contextMenu,
  }: {
    session: SessionView
    menu: () => void
    pin: () => void
    archive: () => void
    busy: boolean
    contextMenu: Snippet
  } = $props()
  const clientKey = $derived(sessionClientKey(session))
</script>

<MobileSessionSwipe pinned={!!session.pinned_at} archived={!!session.archived_at} {busy} {menu} {pin} {archive}>
  <ContextMenu.Root>
    <ContextMenu.Trigger>
      {#snippet child({ props })}
        <!-- MobileSessionSwipe handles long press instead of the context menu timer. -->
        <button
          {...props}
          onpointerdown={undefined}
          class="mobile-row bg-background pr-3"
          onclick={() => void navigate('/chat/' + encodeURIComponent(session.session_id))}
        >
          <ClientIcon clientType={session.client_type} {clientKey} class="size-8 shrink-0" />
          <span class="min-w-0 flex-1">
            <span class="flex items-center gap-1.5"
              >{#if session.pinned_at}<PushPinIcon class="size-4" />{/if}<strong class="flex-1 truncate"
                >{sessionChatTitle(session, $t)}</strong
              >
              <SessionStateDot state={session.state} />
            </span>
            <small class="flex justify-between text-muted-foreground"
              >{clientSessionLabel(session)}<time datetime={session.updated_at}>{formatRelativeTime(session.updated_at,$currentLocale)}</time></small
            >
          </span>
        </button>
      {/snippet}
    </ContextMenu.Trigger>
    <ContextMenu.Content aria-label={sessionChatTitle(session, $t)} class="min-w-44">
      {@render contextMenu()}
    </ContextMenu.Content>
  </ContextMenu.Root>
</MobileSessionSwipe>
