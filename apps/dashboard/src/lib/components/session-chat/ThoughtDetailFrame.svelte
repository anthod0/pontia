<script lang="ts">
  import { onDestroy, type Snippet } from 'svelte'
  import CopyIcon from 'phosphor-svelte/lib/CopyIcon'
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import SpinnerGapIcon from 'phosphor-svelte/lib/SpinnerGapIcon'
  import { Button } from '$lib/components/ui/button'
  import ThoughtOutputBox from './ThoughtOutputBox.svelte'
  import { copyText } from '$lib/copyText'
  import { t, type MessageKey } from '$lib/i18n'
  import { executionStatusLabels, type SessionChatThoughtStep } from '$lib/session-chat/sessionChat'

  let {
    step,
    open,
    header,
    prefix,
    input = '',
    inputLabel = 'common.copy',
    process = '',
    result = '',
    body,
    stream = false,
    showStatus = true,
    failed = false,
    truncated = false,
    command = false,
  }: {
    step: SessionChatThoughtStep
    open: boolean
    header?: Snippet
    prefix?: Snippet
    input?: string
    inputLabel?: MessageKey
    process?: string
    result?: string
    body?: Snippet
    stream?: boolean
    showStatus?: boolean
    failed?: boolean
    truncated?: boolean
    command?: boolean
  } = $props()
  const status = $derived(
    step.executionStatus ??
      (step.result?.status === 'error' ? 'failed' : step.result ? 'succeeded' : 'generated'),
  )
  const sections = $derived(
    process && result && process !== result ? [process, result] : [result || process].filter(Boolean),
  )
  const output = $derived(sections.join('\n\n'))
  let copied = $state<'command' | 'output' | null>(null)
  let reset: ReturnType<typeof setTimeout>

  async function copy(target: 'command' | 'output') {
    if (!(await copyText(target === 'command' ? input : output))) return
    copied = target
    clearTimeout(reset)
    reset = setTimeout(() => (copied = null), 1200)
  }

  onDestroy(() => clearTimeout(reset))
</script>

{#snippet copyButton(target: 'command' | 'output')}
  {@const label =
    copied === target ? $t('common.copied') : $t(target === 'command' ? inputLabel : 'chat.copyOutput')}
  <Button
    variant="ghost"
    size="icon-xs"
    title={label}
    aria-label={label}
    class={[
      'size-6 text-muted-foreground opacity-60 sm:pointer-fine:opacity-0 group-hover/detail:opacity-100 focus-visible:opacity-100',
      copied === target && 'opacity-100!',
      target === 'output' && 'absolute right-1 top-1 hidden sm:inline-flex',
    ]}
    onclick={() => copy(target)}
  >
    {#if copied === target}<CheckIcon />{:else}<CopyIcon />{/if}
  </Button>
{/snippet}

<div class="min-w-0 font-mono text-[11.5px] leading-relaxed sm:text-xs">
  {#if header}
    <div class="group/detail flex items-start gap-2 pb-1.5">
      {@render prefix?.()}
      <div class="min-w-0 flex-1 whitespace-pre-wrap [overflow-wrap:anywhere] text-foreground">
        {@render header()}
      </div>
      {#if showStatus}
        <span
          role="status"
          class={[
            'flex max-w-[45%] items-center gap-1.5 font-sans text-xs leading-5',
            status === 'failed'
              ? 'text-destructive'
              : status === 'running'
                ? 'text-primary'
                : 'text-muted-foreground',
          ]}
        >
          {#if status === 'running'}
            <SpinnerGapIcon class="size-3 shrink-0 motion-safe:animate-spin" />
          {:else}
            <span
              aria-hidden="true"
              class="size-1.5 shrink-0 rounded-full bg-current"
              class:text-success={status === 'succeeded'}
              class:text-interrupted={status === 'interrupted'}
            ></span>
          {/if}
          <span>
            {$t(executionStatusLabels[status])}{#if status === 'failed' && command && step.exitCode != null}
              · {$t('chat.exitCode', { code: step.exitCode })}{/if}
          </span>
        </span>
      {/if}
      {@render copyButton('command')}
    </div>
  {/if}
  <ThoughtOutputBox content={output} {open} {stream} {failed} {truncated}>
    {#snippet action()}{@render copyButton('output')}{/snippet}
    {#each sections as section, index}
      {#if body && section === result}
        <div class:border-t={index > 0}>{@render body()}</div>
      {:else}
        <pre
          class="m-0 whitespace-pre-wrap [overflow-wrap:anywhere] px-2.5 py-2 sm:pl-3 sm:pr-9 {failed &&
          !command &&
          section === result
            ? 'text-destructive'
            : 'text-foreground/80'}"
          class:border-t={index > 0}>{#if failed && command}{#each section.split('\n') as line, i}<span
                class:text-destructive={/^\s*(?:error(?:\[\w+\])?:|thread .* panicked|test result: FAILED|.* \.\.\. FAILED\s*$)/i.test(
                  line,
                )}>{i ? '\n' : ''}{line}</span
              >{/each}{:else}{section}{/if}{#if stream && status === 'running' && index === sections.length - 1}<span
              aria-hidden="true"
              class="ml-px inline-block h-3 w-1.5 align-middle bg-muted-foreground/50 motion-safe:animate-pulse"
            ></span>{/if}</pre>
      {/if}
    {/each}
  </ThoughtOutputBox>
</div>
