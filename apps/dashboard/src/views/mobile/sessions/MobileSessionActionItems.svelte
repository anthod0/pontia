<script lang="ts">
  import FileTextIcon from 'phosphor-svelte/lib/FileTextIcon'
  import GitBranchIcon from 'phosphor-svelte/lib/GitBranchIcon'
  import TreeStructureIcon from 'phosphor-svelte/lib/TreeStructureIcon'
  import NotePencilIcon from 'phosphor-svelte/lib/NotePencilIcon'
  import PencilSimpleIcon from 'phosphor-svelte/lib/PencilSimpleIcon'
  import PushPinSlashIcon from 'phosphor-svelte/lib/PushPinSlashIcon'
  import PushPinIcon from 'phosphor-svelte/lib/PushPinIcon'
  import BoxArrowUpIcon from 'phosphor-svelte/lib/BoxArrowUpIcon'
  import ArchiveIcon from 'phosphor-svelte/lib/ArchiveIcon'
  import StackSimpleIcon from 'phosphor-svelte/lib/StackSimpleIcon'
  import SignOutIcon from 'phosphor-svelte/lib/SignOutIcon'
  import type { Snippet } from 'svelte'
  import { t } from '$lib/i18n'
  import { compactionDisabledReason } from '$lib/session-chat/compaction'
  import { isTerminalSession } from '$lib/sessionState'
  import type { SessionView } from '../../../api/types'

  type Action = {
    disabled?: boolean
    destructive?: boolean
    select: () => void
  }

  let {
    session,
    fileCount,
    gitSummary,
    openFiles,
    openGit,
    openWorkflows,
    newSession,
    rename,
    pin,
    archive,
    compact,
    exit,
    compacting = false,
    busy = false,
    item,
  }: {
    session: SessionView
    fileCount: number
    gitSummary: string
    openFiles: () => void
    openGit: () => void
    openWorkflows?: () => void
    newSession: () => void
    rename: () => void
    pin: () => void
    archive: () => void
    compact: () => void
    exit: () => void
    compacting?: boolean
    busy?: boolean
    item: Snippet<[Action, Snippet]>
  } = $props()
</script>

{#snippet filesContent()}
  <FileTextIcon class="size-5 shrink-0" />{$t('files.title')}<span class="ml-auto">{fileCount}</span>
{/snippet}
{#snippet gitContent()}
  <GitBranchIcon class="size-5 shrink-0" />{$t('git.title')}<span class="ml-auto">{gitSummary}</span>
{/snippet}
{#snippet workflowsContent()}
  <TreeStructureIcon class="size-5 shrink-0" />{$t('workflows.title')}
{/snippet}
{#snippet newContent()}
  <NotePencilIcon class="size-5 shrink-0" />{$t('chat.newInWorkspace')}
{/snippet}
{#snippet renameContent()}
  <PencilSimpleIcon class="size-5 shrink-0" />{$t('common.rename')}
{/snippet}
{#snippet pinContent()}
  {@const Icon = session.pinned_at ? PushPinSlashIcon : PushPinIcon}
  <Icon class="size-5 shrink-0" />{$t(session.pinned_at ? 'sessions.unpin' : 'sessions.pin')}
{/snippet}
{#snippet archiveContent()}
  {@const Icon = session.archived_at ? BoxArrowUpIcon : ArchiveIcon}
  <Icon class="size-5 shrink-0" />{$t(session.archived_at ? 'common.unarchive' : 'common.archive')}
{/snippet}
{#snippet compactContent()}
  <StackSimpleIcon class="size-5 shrink-0" />{$t('compaction.action')}
{/snippet}
{#snippet exitContent()}
  <SignOutIcon class="size-5 shrink-0" />{$t('chat.endCurrent')}
{/snippet}

{@render item({ select: openFiles }, filesContent)}
{@render item({ select: openGit }, gitContent)}
{#if openWorkflows}{@render item({ select: openWorkflows }, workflowsContent)}{/if}
{@render item({ select: newSession }, newContent)}
{@render item({ select: rename }, renameContent)}
{#if !session.archived_at}
  {@render item({ select: pin, disabled: busy }, pinContent)}
{/if}
{@render item({ select: archive, disabled: busy }, archiveContent)}
{@render item({ select: compact, disabled: !!compactionDisabledReason(session, compacting, $t) }, compactContent)}
{@render item({ select: exit, disabled: isTerminalSession(session), destructive: true }, exitContent)}
