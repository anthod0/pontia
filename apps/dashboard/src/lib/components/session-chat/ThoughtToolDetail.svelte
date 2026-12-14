<script lang="ts">
  import { t } from '$lib/i18n'
  import type { SessionChatThoughtStep } from '$lib/session-chat/sessionChat'
  import { highlightCodeLines } from '$lib/components/ai-elements/message/markdownHighlighter'
  import GitDiffContent from '../../../components/chat/git/GitDiffContent.svelte'
  import { gitStatusTone, countDiffLines } from '../../../components/chat/git/gitChanges'
  import ThoughtDetailFrame from './ThoughtDetailFrame.svelte'
  import ThoughtCommandDetail from './ThoughtCommandDetail.svelte'
  import ThoughtPlanEntries from './ThoughtPlanEntries.svelte'
  import ThoughtParameters from './ThoughtParameters.svelte'
  import ThoughtCode from './ThoughtCode.svelte'
  import ThoughtPath from './ThoughtPath.svelte'
  import { fileDiff, searchResults, fallbackResult } from './toolDetail'

  let { step, open, workspace }: { step: SessionChatThoughtStep; open: boolean; workspace?: string | null } =
    $props()
  const input = $derived(step.managedToolUse?.input)
  const result = $derived(step.result?.content ?? '')
  const process = $derived(step.processOutput?.text ?? '')
  const failed = $derived(step.executionStatus === 'failed' || step.result?.status === 'error')
  // Collapsible keeps hidden children mounted. Large tool responses can produce
  // tens of thousands of syntax tokens even for a single line.
  function shouldHighlight(text: string) {
    return open && !failed && text.length <= 32 * 1024
  }
  const truncated = $derived(step.processOutput?.truncated || step.result?.truncated)
</script>

{#if step.kind === 'tool_result'}
  <ThoughtDetailFrame
    {step}
    {open}
    result={step.content}
    failed={step.status === 'error'}
    truncated={step.truncated}
  />
{:else if input?.type === 'bash'}
  <ThoughtCommandDetail {step} {open} />
{:else if input?.type === 'plan'}
  <ThoughtPlanEntries entries={input.entries} />
{:else if input?.type === 'file_changes'}
  {@const hideSummary = !failed && (!step.executionStatus || step.executionStatus === 'succeeded')}
  <div class="space-y-3">
    {#each input.changes as change, i}
      {@const diff = fileDiff(change)}
      {@const status = { add: 'A', update: 'M', delete: 'D' }[change.operation]}
      <ThoughtDetailFrame
        {step}
        {open}
        input={change.path}
        inputLabel="files.copyPath"
        showStatus={i === 0}
        result={diff.hunks.length ? change.diff : ''}
      >
        {#snippet prefix()}<span class={gitStatusTone(status)}>{status}</span>{/snippet}
        {#snippet header()}<ThoughtPath path={change.path} {workspace} />{#if change.move_path}
            → <ThoughtPath path={change.move_path} {workspace} />{/if}
          <span class="whitespace-nowrap">
            <span class="text-git-added">+{countDiffLines(diff, 'add')}</span>
            <span class="text-git-deleted">−{countDiffLines(diff, 'delete')}</span>
          </span>{/snippet}
        {#snippet body()}<GitDiffContent
            path={change.path}
            {diff}
            error={null}
            onretry={() => {}}
            compact
            wrap
          />{/snippet}
      </ThoughtDetailFrame>
    {/each}
    <ThoughtDetailFrame
      {step}
      {open}
      process={hideSummary && process === result ? '' : process}
      stream={!!process}
      result={hideSummary ? '' : result}
      {failed}
      truncated={(process !== result && step.processOutput?.truncated) || (!hideSummary && truncated)}
    />
  </div>
{:else if input?.type === 'read' || input?.type === 'write' || input?.type === 'edit'}
  <ThoughtDetailFrame
    {step}
    {open}
    input={input.path}
    inputLabel="files.copyPath"
    {process}
    {result}
    {failed}
    {truncated}
    stream={!!process}
    body={shouldHighlight(result) && input.type !== 'write' ? code : undefined}
  >
    {#snippet header()}<ThoughtPath
        path={input.path}
        {workspace}
      />{#if input.type === 'read' && (input.start_line != null || input.end_line != null)}<span
          class="text-muted-foreground"
        >
          :{input.start_line ?? 1}{input.end_line != null ? '-' + input.end_line : ''}
        </span>{:else if input.type === 'edit' && input.edits_count > 1}
        <span class="ml-2 font-sans text-muted-foreground">
          {$t('chat.editCount', { count: input.edits_count })}
        </span>{/if}{/snippet}
  </ThoughtDetailFrame>
  {#snippet code()}<ThoughtCode
      source={result}
      path={input.path}
      start={input.type === 'read' ? (input.start_line ?? 1) : 1}
      edit={input.type === 'edit'}
    />{/snippet}
{:else if input?.type === 'web_search'}
  {@const search = failed ? null : searchResults(result)}
  <ThoughtDetailFrame
    {step}
    {open}
    input={input.query}
    {process}
    {result}
    {failed}
    {truncated}
    stream={!!process}
    body={search ? results : undefined}
  >
    {#snippet header()}<span class="font-sans text-muted-foreground">
        {$t('chat.searchResultCount', { count: search?.links.length ?? 0 })}
      </span>{/snippet}
  </ThoughtDetailFrame>
  {#snippet results()}
    {#if search}
      <ol class="py-1">
        {#each search.links as link, index}<li>
            <a
              class="flex items-baseline gap-2 px-3 py-1 hover:bg-muted"
              href={link.href}
              target="_blank"
              rel="noopener noreferrer"
            >
              <span class="text-muted-foreground">{index + 1}.</span><span
                class="min-w-0 flex-1 [overflow-wrap:anywhere]"
              >
                {link.title}
              </span><span class="max-w-[40%] truncate text-muted-foreground">{link.domain}</span>
            </a>
          </li>{/each}
      </ol>
      {#if search.summary}<pre
          class="whitespace-pre-wrap [overflow-wrap:anywhere] border-t px-3 py-2 text-foreground/80">{search.summary}</pre>{/if}
    {/if}
  {/snippet}
{:else}
  {@const formatted = fallbackResult(result)}
  {@const html = formatted.json && shouldHighlight(formatted.text) ? highlightCodeLines(formatted.text, 'json') : null}
  <ThoughtDetailFrame
    {step}
    {open}
    input={step.content}
    process={result && process === result ? '' : process}
    result={formatted.text}
    {failed}
    {truncated}
    stream={!!process}
    body={html ? json : undefined}
  >
    {#snippet header()}<ThoughtParameters raw={step.content} />{/snippet}
  </ThoughtDetailFrame>
  {#snippet json()}<pre
      class="shiki whitespace-pre-wrap [overflow-wrap:anywhere] px-3 py-2 sm:pr-9">{@html html?.join(
        '\n',
      )}</pre>{/snippet}
{/if}
