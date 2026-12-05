<script lang="ts">
  import { onDestroy } from 'svelte'
  import CopyIcon from 'phosphor-svelte/lib/CopyIcon'
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import SpinnerGapIcon from 'phosphor-svelte/lib/SpinnerGapIcon'
  import { Button } from '$lib/components/ui/button'
  import { copyText } from '$lib/copyText'
  import { t } from '$lib/i18n'
  import { executionStatusLabels, type SessionChatThoughtStep } from '$lib/session-chat/sessionChat'

  let { step, open }: { step: SessionChatThoughtStep; open: boolean } = $props()

  const shell = /^(?:(?:\/usr)?\/bin\/)?(?:bash|zsh|sh) -l?c '((?:[^']|'\\'')*)'$/
  const errorLine = /^\s*(?:error(?:\[\w+\])?:|thread .* panicked|test result: FAILED|.* \.\.\. FAILED\s*$)/i
  const wrapped = $derived(shell.exec(step.content))
  const command = $derived(wrapped ? wrapped[1]!.replaceAll("'\\''", "'") : step.content)
  const status = $derived(step.executionStatus ?? (step.result?.status === 'error' ? 'failed' : step.result ? 'succeeded' : 'generated'))
  const sections = $derived.by(() => {
    const process = tidy(step.processOutput?.text)
    const result = tidy(step.result?.content)
    if (!result || result === process) return process ? [process] : []
    return process ? [process, result] : [result]
  })
  const output = $derived(sections.join('\n\n'))
  const truncated = $derived(step.result?.truncated || step.processOutput?.truncated)
  let viewport = $state<HTMLDivElement>()
  let scrolled = $state(false)
  let copied = $state<'command' | 'output' | null>(null)
  let reset: ReturnType<typeof setTimeout>

  function tidy(text = '') {
    return text
      .replaceAll('\r\n', '\n')
      .replace(/^[^\S\n]+$/gm, '')
      .replace(/^\n+|\n+$/g, '')
      .replace(/\n{3,}/g, '\n\n')
  }

  async function copy(target: 'command' | 'output') {
    if (!(await copyText(target === 'command' ? command : output))) return
    copied = target
    clearTimeout(reset)
    reset = setTimeout(() => copied = null, 1200)
  }

  onDestroy(() => clearTimeout(reset))

  $effect(() => {
    const node = viewport
    if (!open || !output || !node) return
    const frame = requestAnimationFrame(() => {
      node.scrollTop = node.scrollHeight
      scrolled = node.scrollTop > 0
    })
    return () => cancelAnimationFrame(frame)
  })
</script>

{#snippet copyButton(target: 'command' | 'output')}
  {@const label = copied === target ? $t('common.copied') : $t(target === 'command' ? 'chat.copyCommand' : 'chat.copyOutput')}
  <Button variant="ghost" size="icon-xs" title={label} aria-label={label}
    class={['size-6 text-muted-foreground opacity-60 sm:pointer-fine:opacity-0 group-hover/detail:opacity-100 focus-visible:opacity-100', copied === target && 'opacity-100!', target === 'output' && 'absolute right-1 top-1 hidden sm:inline-flex']}
    onclick={() => copy(target)}>
    {#if copied === target}<CheckIcon />{:else}<CopyIcon />{/if}
  </Button>
{/snippet}

{#snippet outputText(section: string)}
  {#if status === 'failed'}
    {#each section.split('\n') as line, index}
      <span class:text-destructive={errorLine.test(line)}>{index ? '\n' : ''}{line}</span>
    {/each}
  {:else}
    {section}
  {/if}
{/snippet}

<div class="min-w-0 font-mono text-[11.5px] leading-relaxed sm:text-xs">
  <div class="group/detail flex items-start gap-2 pb-1.5">
    <span aria-hidden="true" class="select-none text-muted-foreground">$</span>
    <code class="min-w-0 flex-1 whitespace-pre-wrap [overflow-wrap:anywhere] text-foreground" title={step.content}>{command}</code>
    <span role="status" class={[
      'flex max-w-[45%] items-center gap-1.5 font-sans text-xs leading-5',
      status === 'failed' ? 'text-destructive' : status === 'running' ? 'text-primary' : 'text-muted-foreground',
    ]}>
      {#if status === 'running'}
        <SpinnerGapIcon class="size-3 shrink-0 motion-safe:animate-spin" />
      {:else}
        <span aria-hidden="true" class="size-1.5 shrink-0 rounded-full bg-current" class:text-success={status === 'succeeded'} class:text-interrupted={status === 'interrupted'}></span>
      {/if}
      <span>{$t(executionStatusLabels[status])}{#if status === 'failed' && step.exitCode != null} · {$t('chat.exitCode', { code: step.exitCode })}{/if}</span>
    </span>
    {@render copyButton('command')}
  </div>
  {#if output || truncated}
    <div class={['group/detail relative rounded-item border bg-muted/60 dark:bg-muted/70', status === 'failed' ? 'border-destructive/30' : 'border-border']}>
      {#if output}
        <div bind:this={viewport} onscroll={(event) => scrolled = event.currentTarget.scrollTop > 0}
          class="max-h-64 overflow-auto sm:max-h-80" class:fade={scrolled}>
          {#each sections as section, index}
            <pre class="m-0 whitespace-pre-wrap [overflow-wrap:anywhere] px-2.5 py-2 text-foreground/80 sm:pl-3 sm:pr-9" class:border-t={index > 0}>{@render outputText(section)}{#if status === 'running' && index === sections.length - 1}<span aria-hidden="true" class="ml-px inline-block h-3 w-1.5 align-middle bg-muted-foreground/50 motion-safe:animate-pulse"></span>{/if}</pre>
          {/each}
        </div>
        {@render copyButton('output')}
      {/if}
      {#if truncated}<div class="px-3 py-1 font-sans text-xs text-muted-foreground">{$t('chat.outputTruncated')}</div>{/if}
    </div>
  {/if}
</div>

<style>
  .fade { mask-image: linear-gradient(to bottom, transparent, black 28px); }
</style>
