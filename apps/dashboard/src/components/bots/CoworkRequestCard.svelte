<script lang="ts">
  import type { HTMLAttributes } from 'svelte/elements'
  import UsersThreeIcon from 'phosphor-svelte/lib/UsersThreeIcon'
  import { t } from '$lib/i18n'
  import type { CoworkRequest } from '$lib/coworkRequest'
  import type { UploadedFile } from '$lib/uploads/message'
  import UploadedFiles from '../chat/files/UploadedFiles.svelte'

  let { request, files, sessionId, botName, class: className, ...rest }: HTMLAttributes<HTMLElement> & {
    request: CoworkRequest
    files: UploadedFile[]
    sessionId?: string
    botName: string
  } = $props()
  const location = $derived(request.channel === null ? $t('bots.coworkRequest.dm') : '#' + request.channel)
  const mention = $derived(new RegExp(`(?<![\\p{L}\\p{N}_])(@${botName.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')})(?![\\p{L}\\p{N}_])`, 'gu'))
</script>

{#snippet inline(text: string)}
  {#each text.split(/(`[^`\n]+`)/g) as part, i}
    {#if i % 2}
      <code class="rounded bg-muted px-1">{part.slice(1, -1)}</code>
    {:else if botName}
      {#each part.split(mention) as segment, index}{#if index % 2}<span class="font-medium text-primary">{segment}</span>{:else}{segment}{/if}{/each}
    {:else}{part}{/if}
  {/each}
{/snippet}

<article class={['min-w-0 overflow-hidden rounded-panel border border-border bg-background text-sm leading-6 [overflow-wrap:anywhere]', className]} {...rest} aria-label={$t('bots.coworkRequest.label', { team: request.team, channel: location, sender: request.sender })}>
  <div class="space-y-1 px-4 pt-2.5 pb-3 [.mobile-shell_&]:px-3.5">
    <header class="flex flex-wrap items-center gap-x-1.5 text-xs leading-5 text-muted-foreground">
      <span class="grid size-[18px] place-items-center rounded bg-primary/12 text-primary" title={$t('bots.coworkRequest.from')}><UsersThreeIcon class="size-3.5" /></span>
      <span>{request.team}</span><span class="opacity-50">/</span><span>{location}</span><span>·</span>
      <span aria-hidden="true" class="grid size-4 place-items-center rounded-full bg-muted text-[10px]">{Array.from(request.sender)[0]}</span><span class="font-medium text-foreground">{request.sender}</span>
    </header>
    <div data-bot-quote-source>
      {#each request.body.split(/^```[^`\n]*\n([\s\S]*?)^```[ \t]*(?:\r?\n|$)/gm) as block, index}
        {#if index % 2}<pre class="my-1 overflow-x-auto rounded-item bg-muted px-3 py-2.5 font-mono text-[12.5px] leading-relaxed"><code>{block.replace(/\r?\n$/, '')}</code></pre>{:else}<span class="whitespace-pre-wrap">{@render inline(block)}</span>{/if}
      {/each}
    </div>
    {#if files.length}<UploadedFiles {files} {sessionId} />{/if}
  </div>
  {#if request.ownerNote !== null}
    <footer class="border-t bg-muted/55 px-4 pt-2 pb-3">
      <p class="text-xs font-medium text-muted-foreground">{$t('bots.coworkRequest.ownerNote')}</p>
      <p class="whitespace-pre-wrap">{request.ownerNote}</p>
    </footer>
  {/if}
</article>
