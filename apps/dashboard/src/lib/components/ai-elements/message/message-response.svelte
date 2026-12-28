<script lang="ts" module>
  import SvelteMarkdown, { allowHtmlOnly, defaultSanitizeAttributes, type SanitizeAttributesFn, defaultSanitizeUrl, type MarkedExtension, type SanitizeUrlFn } from '@humanspeak/svelte-markdown'
  import ArrowSquareOutIcon from 'phosphor-svelte/lib/ArrowSquareOutIcon'
  import { cn, type WithElementRef } from '$lib/utils.js'
  import type { HTMLAttributes } from 'svelte/elements'
  import { getContext } from 'svelte'
  import { deviceContext } from '../../../../device/context'
  import type { DeviceRuntime } from '../../../../device/runtime'
  import { parseLocalhostPreviewTarget } from '$lib/localhostPreview'
  import { useLocalhostPreview } from '../../../../components/chat/localhostPreviewContext'
  import LocalhostPreviewLink from './localhost-preview-link.svelte'
  import MarkdownTable from './MarkdownTable.svelte'
  import MarkdownImage from './markdown-image.svelte'
  import { imageDimension } from './markdownImage'
  import MarkdownAnchor from './markdown-anchor.svelte'
  import MarkdownCodeBlock from './markdown-code-block.svelte'
  import LocalFileLink from './local-file-link.svelte'
  import { normalizeLocalFileUrl, resolveLocalFileLink } from '$lib/downloads/localFilePath'
  import { setMarkdownRenderContext } from './markdownRenderContext'

  import { plainMentionParts, readMention } from '$lib/chatMention'
  import ChatMention from './chat-mention.svelte'

  export interface MessageResponseProps extends WithElementRef<HTMLAttributes<HTMLDivElement>, HTMLDivElement> {
    content: string
    filePreview?: boolean
    autoLoadImages?: boolean
    markdown?: boolean
    streaming?: boolean
    streamId?: string | number
    sessionId?: string
    /** Absolute path of the containing document, or a directory ending in `/`, used to resolve relative local links. */
    linkBase?: string | null
    variant?: 'default' | 'context' | 'user'
    deferHeavyRendering?: boolean
  }

  const mentionExtension: MarkedExtension = {
    extensions: [{
      name: 'chatMention',
      level: 'inline',
      tokenizer(source) {
        const mention = readMention(source)
        if (mention) return { type: 'chatMention', ...mention }
      },
    }],
  }

  const anchorExtension: MarkedExtension = {
    extensions: [{
      name: 'markdownAnchor',
      level: 'inline',
      tokenizer(source) {
        const match = /^<a\s+(?:id|name)\s*=\s*(["'])([\p{L}\p{M}\p{N}_.:-]+)\1\s*>\s*<\/a\s*>/iu.exec(source)
        if (match) return { type: 'markdownAnchor', raw: match[0], id: match[2] }
      },
    }],
  }

  const safeAttributes = new Set(['title', 'open', 'align', 'colspan', 'rowspan', 'start'])
  const sanitizeAttributes: SanitizeAttributesFn = (attributes, context, sanitize) => {
    const clean = defaultSanitizeAttributes(attributes, context, sanitize)
    return Object.fromEntries(Object.entries(clean).filter(([key]) =>
      safeAttributes.has(key) || (context.tag === 'a' && key === 'href') ||
      (context.tag === 'img' && ['src', 'alt', 'width', 'height'].includes(key))))
  }

  const renderers = {
    chatMention: ChatMention,
    markdownAnchor: MarkdownAnchor,
    code: MarkdownCodeBlock,
    html: allowHtmlOnly([
      'details', 'summary', 'kbd', 'sub', 'sup', 'mark', 'hr', 'p', 'div', 'span', 'a',
      'picture', 'source', 'table', 'thead', 'tbody', 'tr', 'th', 'td', 'ul', 'ol', 'li',
      'blockquote', 'code', 'pre', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'strong', 'em',
      'del', 'ins', 'figure', 'figcaption', 'dl', 'dt', 'dd',
    ]),
  }
</script>

<script lang="ts">
  import { onMount } from 'svelte'

  const device = getContext<DeviceRuntime | undefined>(deviceContext)
  const openPreview = useLocalhostPreview() ?? device?.access.openLocalhostPreview
  let {
    content,
    markdown = false,
    filePreview = false,
    autoLoadImages = filePreview,
    streaming = false,
    streamId,
    sessionId,
    linkBase = null,
    variant = 'default',
    deferHeavyRendering = false,
    class: className,
    ref = $bindable(null),
    ...restProps
  }: MessageResponseProps = $props()
  let deferredSource = $state('')
  let destroyed = false

  const sanitizeUrl: SanitizeUrlFn = (href, context) => {
    if (sessionId && (context.type === 'link' || context.tag === 'img')) {
      const normalized = normalizeLocalFileUrl(href)
      if (normalized !== href) return resolveLocalFileLink(normalized) ? normalized : ''
    }
    return defaultSanitizeUrl(href, context)
  }

  setMarkdownRenderContext({
    get deferHeavyRendering() { return deferHeavyRendering },
  })

  onMount(() => {
    if (!deferHeavyRendering) return
    void revealMarkdown(content)
    return () => { destroyed = true }
  })

  async function revealMarkdown(source: string): Promise<void> {
    let end = chunkEnd(source, 0)
    deferredSource = source.slice(0, end)
    while (end < source.length) {
      await nextTask()
      if (destroyed) return
      end = chunkEnd(source, end)
      deferredSource = source.slice(0, end)
    }
  }

  function chunkEnd(source: string, offset: number): number {
    const target = Math.min(offset + 2048, source.length)
    if (target === source.length) return target
    const newline = source.indexOf('\n', target)
    return newline === -1 ? source.length : newline + 1
  }

  function nextTask(): Promise<void> {
    return new Promise(resolve => setTimeout(resolve))
  }
</script>

<div
  bind:this={ref}
  class={cn(
    'size-full min-w-0 [&>*:first-child]:mt-0 [&>*:last-child]:mb-0',
    markdown && variant !== 'context'
      ? 'max-w-full overflow-x-auto text-sm leading-[1.85] [&_a]:text-primary [&_a]:underline [&_blockquote]:my-4 [&_blockquote]:border-l-2 [&_blockquote]:border-border [&_blockquote]:pl-3 [&_blockquote]:text-muted-foreground [&_code]:font-mono [&_code]:text-xs [&_code]:text-primary [&_code]:rounded-tooltip [&_code]:bg-muted [&_code]:px-1 [&_code]:py-0.5 [&_em]:italic [&_h1]:mb-4 [&_h1]:mt-6 [&_h1]:text-2xl [&_h1]:font-bold [&_h2]:mb-3 [&_h2]:mt-5 [&_h2]:text-xl [&_h2]:font-semibold [&_h3]:mb-2 [&_h3]:mt-4 [&_h3]:text-lg [&_h3]:font-semibold [&_h4]:mb-2 [&_h4]:mt-3 [&_h4]:font-semibold [&_hr]:my-6 [&_hr]:border-border [&_li]:my-1 [&_ol]:my-3 [&_ol]:list-decimal [&_ol]:pl-5 [&_p]:my-3 [&_strong]:font-semibold [&_[data-markdown-table]]:my-4 [&_table]:my-4 [&_table]:block [&_table]:max-w-full [&_table]:overflow-x-auto [&_table]:w-full [&_table]:border-collapse [&_table]:text-left [&_tbody_tr:last-child]:border-0 [&_td]:border [&_td]:border-border [&_td]:px-3 [&_td]:py-2 [&_th]:border [&_th]:border-border [&_th]:bg-muted [&_th]:px-3 [&_th]:py-2 [&_th]:font-semibold [&_thead_tr]:border-b [&_tr]:border-border [&_ul]:my-3 [&_ul]:list-disc [&_ul]:pl-5'
      : markdown
        ? 'max-w-full overflow-x-auto [&_a]:text-primary [&_a]:underline [&_a]:underline-offset-[3px] [&_blockquote]:my-3 [&_blockquote]:border-l-[3px] [&_blockquote]:border-border [&_blockquote]:py-0.5 [&_blockquote]:pl-3 [&_blockquote]:text-muted-foreground [&_code]:rounded-tooltip [&_code]:bg-muted [&_code]:px-1.5 [&_code]:py-0.5 [&_code]:font-mono [&_code]:text-[0.87em] [&_code]:text-primary [&_em]:italic [&_h1]:mt-[18px] [&_h1]:mb-2 [&_h1]:text-[1.2em] [&_h1]:leading-[1.5] [&_h1]:font-semibold [&_h2]:mt-[18px] [&_h2]:mb-2 [&_h2]:text-[1.13em] [&_h2]:leading-[1.5] [&_h2]:font-semibold [&_h3]:mt-[18px] [&_h3]:mb-2 [&_h3]:text-[1.06em] [&_h3]:leading-[1.5] [&_h3]:font-semibold [&_h4]:mt-3 [&_h4]:mb-2 [&_h4]:font-semibold [&_hr]:my-4 [&_hr]:border-border [&_li]:my-1 [&_li::marker]:text-muted-foreground [&_ol]:my-2.5 [&_ol]:list-decimal [&_ol]:pl-[1.4em] [&_p]:my-2.5 [&_strong]:font-semibold [&_[data-markdown-table]]:my-3 [&_table]:my-3 [&_table]:block [&_table]:max-w-full [&_table]:w-full [&_table]:overflow-x-auto [&_table]:rounded-item [&_table]:border [&_table]:border-border [&_table]:border-collapse [&_table]:text-left [&_table]:text-[0.93em] [&_tbody_tr:last-child_td]:border-b-0 [&_td]:border-b [&_td]:border-border [&_td]:px-3 [&_td]:py-[7px] [&_td]:whitespace-nowrap [&_th]:border-b [&_th]:border-border [&_th]:bg-muted [&_th]:px-3 [&_th]:py-[7px] [&_th]:font-semibold [&_th]:whitespace-nowrap [&_ul]:my-2.5 [&_ul]:list-disc [&_ul]:pl-[1.4em] [&_[data-code-block]]:my-3 [&_[data-code-block]]:rounded-item [&_[data-code-block-body]_.markdown-code-highlight]:text-[0.87em]'
      : 'whitespace-pre-wrap',
    markdown && variant === 'user' && 'size-auto text-[length:inherit] leading-[inherit] [overflow-wrap:anywhere] [&_a]:text-primary-solid-active dark:[&_a]:text-primary [&_blockquote]:border-muted-foreground [&_code]:text-foreground',
    className,
    deferHeavyRendering && 'deferred-markdown-rendering',
  )}
  {...restProps}
>
  {#if markdown}
    <svelte:boundary>
      <SvelteMarkdown
        source={deferHeavyRendering ? deferredSource : content}
        streaming={streaming || deferHeavyRendering}
        {streamId}
        options={{ breaks: variant === 'user' }}
        extensions={filePreview ? [anchorExtension] : [anchorExtension, mentionExtension]}
        {renderers}
        {sanitizeUrl}
        {sanitizeAttributes}
      >
        {#snippet table({ children })}
          <MarkdownTable
            {children}
            root={ref}
            path={filePreview ? linkBase : null}
            disabled={streaming || (deferHeavyRendering && deferredSource !== content)}
          />
        {/snippet}
        {#snippet link({ href, title, children })}
          {@const local = sessionId ? resolveLocalFileLink(href, linkBase) : null}
          {@const preview = openPreview && parseLocalhostPreviewTarget(href)}
          {#if sessionId && local && href}
            {#key `${sessionId}:${local.path}#${local.anchor}`}
              <LocalFileLink {sessionId} {href} path={local.path} anchor={local.anchor} {title} {children} />
            {/key}
          {:else if preview && openPreview}
            <LocalhostPreviewLink target={preview} open={openPreview} {title} {children} />
          {:else}
            <a {href} {title} target="_blank" rel="noopener noreferrer" class="pr-[18px]">
              {@render children?.()}<span class="relative select-none" aria-hidden="true">{'\u2060'}<ArrowSquareOutIcon data-testid="markdown-external-link-icon" class="absolute bottom-0.5 left-1 size-3.5" /></span>
            </a>
          {/if}
        {/snippet}
        {#snippet html_br()}
          <br />
        {/snippet}
        {#snippet html_img({ attributes })}
          {#if attributes}
            <MarkdownImage {autoLoadImages} href={String(attributes.src ?? '')} alt={String(attributes.alt ?? '')}
              title={typeof attributes.title === 'string' ? attributes.title : undefined}
              width={imageDimension(attributes.width)} height={imageDimension(attributes.height)}
              {sessionId} document={filePreview ? linkBase : null} />
          {/if}
        {/snippet}
        {#snippet image({ href, title, text })}
          {@const local = !filePreview && sessionId ? resolveLocalFileLink(href, linkBase) : null}
          {#if sessionId && local && href}
            {#key `${sessionId}:${local.path}`}
              <LocalFileLink {sessionId} {href} path={local.path} {title}>{text || local.path.slice(local.path.lastIndexOf('/') + 1)}</LocalFileLink>
            {/key}
          {:else}
            <MarkdownImage {autoLoadImages} {href} {title} alt={text} {sessionId} document={filePreview ? linkBase : null} />
          {/if}
        {/snippet}
      </SvelteMarkdown>
      {#snippet failed()}
        <div class="whitespace-pre-wrap [overflow-wrap:anywhere]">{content}</div>
      {/snippet}
    </svelte:boundary>
  {:else if filePreview}
    {content}
  {:else}
    {#each plainMentionParts(content, { inlineCode: true }) as part}{#if typeof part === 'string'}{part}{:else}<ChatMention {...part} />{/if}{/each}
  {/if}
</div>

<style>
  /* Align the chip with full-height glyphs above the x-height midpoint. */
  div :global([data-mention="bot"]) {
    position: relative;
    top: -0.125em;
  }

  div :global([data-mention="bot"] > span) {
    text-box: trim-both cap alphabetic;
  }

  .deferred-markdown-rendering > :global(*) {
    content-visibility: auto;
    contain-intrinsic-size: auto 3rem;
  }

  .deferred-markdown-rendering > :global([data-code-block]),
  .deferred-markdown-rendering > :global([data-markdown-table]),
  .deferred-markdown-rendering > :global(table) {
    contain-intrinsic-size: auto 32rem;
  }
</style>
