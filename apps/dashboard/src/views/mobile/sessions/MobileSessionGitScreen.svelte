<script lang="ts">
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { t } from '$lib/i18n'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import type { DeviceRuntime } from '../../../device/runtime'
  import { useSessionPanel } from '../../../components/chat/sessionPanel/sessionPanelContext.svelte'
  import { displayChangeGroup, groupChanges, splitChangePath, changeDirLabel, shortSha } from '../../../components/chat/git/gitChanges'
  import GitPanel from '../../../components/chat/git/GitPanel.svelte'
  import MobileGitDiffScreen from './MobileGitDiffScreen.svelte'
  let { device, workspaceId }: { device: DeviceRuntime; workspaceId: string } = $props()
  const git = useSessionPanel()!.git
  const stack = useMobileStack()!
  let changeFiles = $state<import('../../../api/types').GitChangedFile[]>([])
  let commitFiles = $state<import('../../../api/types').GitCommitFile[]>([])
  let statusError = $state<Error>()
  let panel = $state<GitPanel>()
</script>

{#snippet diff()}{#if git.diff}<MobileGitDiffScreen {device} {workspaceId} target={{ file: git.diff }} files={changeFiles} />{/if}{/snippet}
{#snippet commitDiff()}{#if git.commit && git.commitFile}<MobileGitDiffScreen {device} {workspaceId} target={{ sha: git.commit, file: git.commitFile }} files={commitFiles} />{/if}{/snippet}
<GitPanel bind:this={panel} {device} {workspaceId} {git}
  onstatuserror={(error) => (statusError = error)}
  onopen={(file, files) => {
    git.diff = file
    changeFiles = groupChanges(files).flatMap(group => group.files)
    const group = displayChangeGroup(file.group)
    stack.open({
      dismiss: () => (git.diff = null), content: diff, title: splitChangePath(file.path).name,
      subtitle: [file.status, $t(group.label), changeDirLabel(file)].filter(Boolean).join(' · '),
    })
  }}
  oncommitfile={(sha, file, files) => {
    git.commit = sha
    git.commitFile = file
    commitFiles = files
    stack.open({
      dismiss: () => (git.commitFile = null), content: commitDiff, title: splitChangePath(file.path).name,
      subtitle: [file.status, shortSha(sha), changeDirLabel(file)].filter(Boolean).join(' · '),
    })
  }}
/>
{#if statusError}<ErrorToast message={statusError.message} retry={() => { statusError = undefined; void panel?.refresh() }} />{/if}
