<script lang="ts">
  import { tick, type Snippet } from 'svelte'
  import ArrowUp from 'phosphor-svelte/lib/ArrowUpIcon'
  import CircleNotch from 'phosphor-svelte/lib/CircleNotchIcon'
  import { Button } from '$lib/components/ui/button'
  import { Checkbox } from '$lib/components/ui/checkbox'
  import { Input } from '$lib/components/ui/input'
  import { Textarea } from '$lib/components/ui/textarea'
  import { t } from '$lib/i18n'
  import { cn } from '$lib/utils'
  import type { Interaction, InteractionResponse } from '../../api/types'

  let {
    interaction,
    mobile,
    single,
    collapsed,
    busy,
    controls,
    respond,
  }: {
    interaction: Interaction
    mobile: boolean
    single: boolean
    collapsed: boolean
    busy: boolean
    controls: Snippet
    respond: (response: InteractionResponse) => Promise<void>
  } = $props()
  let options = $derived(interaction.options)
  let primary = $derived(
    options.some((o) => o.intent === 'negative') ? options.find((o) => o.intent === 'positive') : undefined,
  )
  let compact = $derived(
    interaction.type === 'choice' &&
      !interaction.allows_custom_text &&
      options.length <= 3 &&
      options.every((o) => [...o.label].length <= (!mobile ? 24 : options.length === 3 ? 8 : 14)),
  )
  let buttons = $derived(primary ? options.toSorted((a, b) => rank(a) - rank(b)) : options)
  function rank(option: Interaction['options'][number]) {
    return option === primary ? 2 : Number(option.intent !== 'negative')
  }

  let selected = $state<string[]>([])
  let answer = $state('')
  let custom = $state(false)
  let input = $state<HTMLInputElement | null>(null)
  let otherButton = $state<HTMLButtonElement | null>(null)
  let expanded = $state(false)
  let overflowing = $state(false)
  let pendingOption = $state<string | null>(null)
  let multi = $derived(interaction.type === 'multi_select')
  let row = $derived(
    [
      'flex w-full items-center gap-2.5 px-3 text-left focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring/50',
      mobile ? 'min-h-11 py-2 text-[15px]' : 'min-h-8 py-1 text-13',
    ].join(' '),
  )

  function measure(node: HTMLElement) {
    const observer = new ResizeObserver(() => {
      if (!expanded) overflowing = node.scrollHeight > node.clientHeight
    })
    observer.observe(node)
    return { destroy: () => observer.disconnect() }
  }
  function choose(key: string) {
    if (busy) return
    if (multi) {
      selected = selected.includes(key) ? selected.filter((k) => k !== key) : [...selected, key]
      return
    }
    pendingOption = key
    void respond({ option_key: key })
  }
  function submit() {
    if (busy) return
    const text = answer.trim()
    pendingOption = null
    if (multi && (selected.length || text))
      void respond({ option_keys: selected, ...(text && { custom_text: text }) })
    else if (text) void respond(interaction.type === 'text' ? { text } : { custom_text: text })
  }
  async function toggleCustom(open: boolean) {
    custom = open
    if (!open) answer = ''
    await tick()
    if (open) input?.focus()
    else otherButton?.focus()
  }
  function fieldKey(event: KeyboardEvent) {
    if (event.isComposing) return
    if (event.key === 'Escape' && custom) {
      event.preventDefault()
      void toggleCustom(false)
    }
    if (event.key === 'Enter' && !event.shiftKey) {
      event.preventDefault()
      submit()
    }
  }
  function shortcut(event: KeyboardEvent) {
    if (
      mobile ||
      compact ||
      busy ||
      event.repeat ||
      event.isComposing ||
      event.ctrlKey ||
      event.altKey ||
      event.metaKey ||
      event.target instanceof HTMLInputElement ||
      event.target instanceof HTMLTextAreaElement ||
      !/^[1-9]$/.test(event.key)
    )
      return
    const option = options[Number(event.key) - 1]
    if (option) {
      event.preventDefault()
      choose(option.key)
    }
  }
</script>

{#snippet spinner()}<CircleNotch class="size-3.5 animate-spin" />{/snippet}
{#snippet field()}
  <div class="flex items-end gap-1 rounded-item border bg-background p-1 focus-within:border-primary">
    {#if interaction.type === 'text'}
      <Textarea
        rows={1}
        class="min-h-7 max-h-28 resize-none border-0 py-1 focus-visible:ring-0"
        aria-label={interaction.title}
        placeholder={$t('interaction.answer')}
        bind:value={answer}
        disabled={busy}
        onkeydown={fieldKey}
      />
    {:else}
      <Input
        class="border-0 focus-visible:ring-0"
        bind:ref={input}
        aria-label={$t('interaction.other')}
        bind:value={answer}
        disabled={busy}
        onkeydown={fieldKey}
      />
    {/if}
    {#if !multi}
      <Button
        size="icon-circle-sm"
        aria-label={$t('interaction.submit')}
        disabled={busy || !answer.trim()}
        onclick={submit}
      >
        {#if busy && pendingOption === null}{@render spinner()}{:else}<ArrowUp />{/if}
      </Button>
    {/if}
  </div>
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (region-local number shortcuts) -->
<section
  aria-label={$t('interaction.title')}
  aria-busy={busy}
  tabindex={mobile ? undefined : 0}
  onkeydown={shortcut}
  class={[
    'max-h-[55dvh] overflow-y-auto rounded-t-panel border bg-muted pt-2.5 focus-visible:ring-2 focus-visible:ring-ring/50',
    mobile ? 'px-3 pb-[34px]' : 'px-3.5 pb-8',
    compact && single && !mobile && 'flex items-center gap-3',
  ]}
>
  <div class="min-w-0 flex-1">
    <div class="flex items-center gap-2">
      <span class="size-1.5 shrink-0 rounded-full bg-interrupted"></span>
      <span
        class={[
          'min-w-0 flex-1 font-medium text-heading wrap-anywhere',
          mobile ? 'text-[15px]' : 'text-13',
          collapsed && 'truncate',
        ]}
      >
        {interaction.title}
      </span>
      <div class="flex shrink-0 items-center gap-0.5 font-mono text-[11px] text-muted-foreground">
        {@render controls()}
      </div>
    </div>
    {#if !collapsed && interaction.description}
      <div class="ml-3.5 mt-0.5">
        <p
          use:measure
          class={[
            'whitespace-pre-wrap wrap-anywhere text-13 text-muted-foreground',
            !expanded && (mobile ? 'line-clamp-2' : 'line-clamp-3'),
          ]}
        >
          {#each interaction.description.split(/(`[^`\n]+`)/g) as part, i}{#if i % 2}<code
                class="rounded-tooltip bg-background px-1 font-mono text-xs text-heading"
              >
                {part.slice(1, -1)}
              </code>{:else}{part}{/if}{/each}
        </p>
        {#if overflowing || expanded}<Button
            variant="link"
            size="xs"
            aria-expanded={expanded}
            onclick={() => (expanded = !expanded)}
          >
            {$t(expanded ? 'interaction.collapse' : 'interaction.expand')}
          </Button>{/if}
      </div>
    {/if}
  </div>
  {#if !collapsed}
    {#if compact}
      <div class={['flex flex-wrap justify-end gap-1.5', (!single || mobile) && 'mt-2']}>
        {#each buttons as option (option.key)}
          <Button
            size="sm"
            variant={option === primary ? 'default' : 'outline'}
            disabled={busy}
            class={cn(
              mobile && 'relative h-10 flex-1 after:absolute after:-inset-y-0.5 after:inset-x-0',
              busy && option.key === pendingOption && 'disabled:opacity-100',
              busy && option.key !== pendingOption && 'disabled:opacity-50',
            )}
            onclick={() => choose(option.key)}
          >
            {#if busy && pendingOption === option.key}{@render spinner()}{/if}{option.label}
          </Button>
        {/each}
      </div>
    {:else}
      <div class={['mt-2', !mobile && 'ml-3.5']}>
        {#if interaction.type === 'text'}
          {@render field()}
        {:else}
          <div class="divide-y overflow-hidden rounded-item border bg-background">
            {#each options as option, index (option.key)}
              {#if multi}
                <label class={[row, 'cursor-pointer', busy && 'opacity-50']}>
                  <Checkbox
                    class="size-3.5"
                    checked={selected.includes(option.key)}
                    disabled={busy}
                    onCheckedChange={() => choose(option.key)}
                  />
                  <span class="wrap-anywhere">{option.label}</span>
                </label>
              {:else}
                <button
                  class={[
                    row,
                    'hover:bg-muted',
                    option.intent === 'negative' && 'text-muted-foreground',
                    busy && pendingOption !== option.key && 'opacity-50',
                  ]}
                  disabled={busy}
                  onclick={() => choose(option.key)}
                >
                  {#if busy && pendingOption === option.key}{@render spinner()}{:else}<span
                      aria-hidden="true"
                      class={[
                        'font-mono text-[11px]',
                        option === primary ? 'text-primary' : 'text-muted-foreground',
                      ]}
                    >
                      {index + 1}
                    </span>{/if}
                  <span class={['wrap-anywhere', option === primary && 'font-semibold']}>{option.label}</span>
                </button>
              {/if}
            {/each}
            {#if interaction.allows_custom_text}
              {#if custom}{@render field()}{:else}<button
                  bind:this={otherButton}
                  class={[row, 'text-muted-foreground']}
                  disabled={busy}
                  onclick={() => toggleCustom(true)}
                >
                  {$t('interaction.other')}
                </button>{/if}
            {/if}
          </div>
          {#if multi}<div class="mt-2 flex justify-end">
              <Button size="sm" disabled={busy || !(selected.length || answer.trim())} onclick={submit}>
                {#if busy}{@render spinner()}{/if}{$t('interaction.submit')} · {selected.length}
              </Button>
            </div>{/if}
        {/if}
      </div>
    {/if}
  {/if}
</section>
