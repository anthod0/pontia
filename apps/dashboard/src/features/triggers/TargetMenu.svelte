<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte'
  import { SvelteMap } from 'svelte/reactivity'
  import { fly } from 'svelte/transition'
  import type { InfiniteData, CreateInfiniteQueryResult } from '@tanstack/svelte-query'
  import { t } from '$lib/i18n'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import * as Sheet from '$lib/components/ui/sheet'
  import { Input } from '$lib/components/ui/input'
  import LoadingRows from '$lib/components/LoadingRows.svelte'
  import BotAvatar from '../../components/bots/BotAvatar.svelte'
  import type { Bot, BotTopicSummary, BotTopicListPage } from '../../api/types'
  import type { Destination } from '../../api/triggers'
  import TargetTopics from './TargetTopics.svelte'
  import MagnifyingGlass from 'phosphor-svelte/lib/MagnifyingGlassIcon'
  import Check from 'phosphor-svelte/lib/CheckIcon'
  import CaretRight from 'phosphor-svelte/lib/CaretRightIcon'
  import CaretLeft from 'phosphor-svelte/lib/CaretLeftIcon'
  import ChatCircle from 'phosphor-svelte/lib/ChatCircleIcon'
  import PushPin from 'phosphor-svelte/lib/PushPinIcon'
  import CircleNotch from 'phosphor-svelte/lib/CircleNotchIcon'
  let {
    bots,
    loading,
    mobile,
    target,
    choose,
    tabOut,
    expanded = $bindable(''),
  }: {
    expanded?: string
    bots: Bot[]
    loading: boolean
    mobile: boolean
    target: Destination
    choose: (bot: Bot, topic?: BotTopicSummary) => void
    tabOut: () => void
  } = $props()
  const stack = useMobileStack()
  const uid = $props.id()
  const queries = new SvelteMap<string, CreateInfiniteQueryResult<InfiniteData<BotTopicListPage>>>()
  let search = $state('')
  const term = $derived(search.trim().toLowerCase())
  const groups = $derived(
    bots.map((bot) => {
      const query = queries.get(bot.bot_id)
      const topics = query?.data?.pages.flatMap((p) => p.topics) ?? []
      const match = bot.name.toLowerCase().includes(term)
      const pending = !query || query.isPending
      return {
        bot,
        query,
        topics,
        match,
        results: match ? topics : topics.filter((t) => t.title.toLowerCase().includes(term)),
        pending,
        expandable: pending || topics.length > 0 || !!query?.error,
      }
    }),
  )
  type Group = (typeof groups)[number]

  const sub = $derived(groups.find((g) => g.bot.bot_id === expanded))
  let panel = $state<HTMLDivElement>()
  let list = $state<HTMLDivElement>()
  let submenu = $state<HTMLDivElement>()
  let minHeight = $state(0)
  let top = $state(0)
  let left = $state(false)
  let active = $state('')
  let timer: ReturnType<typeof setTimeout>
  let hovering = ''
  function cancel() {
    clearTimeout(timer)
    hovering = ''
  }
  onDestroy(cancel)
  function lock() {
    if (mobile && panel && !minHeight) minHeight = panel.offsetHeight
  }
  function back() {
    cancel()
    active = expanded
    expanded = ''
  }
  $effect(() => {
    if (sub && !sub.expandable) back()
  })
  $effect(() => {
    if (mobile && expanded && stack) {
      const id = untrack(() => stack.open({ dismiss: back }))
      return () => stack.release(id)
    }
  })

  function position() {
    if (!submenu || !panel || mobile) return
    const rect = panel.getBoundingClientRect()
    const row = document.getElementById(uid + expanded)
    if (!row) return
    left = rect.right + 278 > window.innerWidth
    top = Math.max(
      8 - rect.top,
      Math.min(
        row.getBoundingClientRect().top - rect.top - 7,
        window.innerHeight - rect.top - submenu.offsetHeight - 8,
      ),
    )
  }
  function reveal(el?: HTMLElement | null) {
    if (!el) return
    active = el.id.slice(uid.length)
    el.scrollIntoView?.({ block: 'nearest', container: 'nearest' } as ScrollIntoViewOptions)
  }
  function enter(g: Group, preview = false) {
    cancel()
    const id = g.bot.bot_id
    active = id
    if (!g.expandable) {
      expanded = ''
      if (!preview) choose(g.bot)
      return
    }
    lock()
    expanded = id
    void tick().then(() => {
      position()
      if (!preview && !mobile)
        reveal(submenu?.querySelector('[aria-selected=true]') ?? submenu?.querySelector('button'))
    })
  }
  function hover(g: Group) {
    if (mobile || hovering === g.bot.bot_id || (expanded === g.bot.bot_id && !hovering)) return
    cancel()
    hovering = g.bot.bot_id
    timer = setTimeout(
      () => {
        const current = groups.find((group) => group.bot.bot_id === hovering)
        if (current) enter(current, true)
      },
      expanded ? 140 : 80,
    )
  }
  $effect(() => {
    if (!mobile && sub && active === 'more' && !sub.query?.hasNextPage) {
      const next = sub.query?.data?.pages.at(-1)?.topics[0]
      reveal(document.getElementById(uid + expanded + '/' + (next?.id ?? '')))
    }
  })
  function keepFocus(e: MouseEvent) {
    if (!mobile) e.preventDefault()
  }
  function keydown(e: KeyboardEvent) {
    if (e.isComposing || mobile) return
    cancel()
    if (e.key === 'Tab') {
      tabOut()
      return
    }
    if (expanded && ['Escape', 'ArrowLeft'].includes(e.key)) {
      e.preventDefault()
      e.stopPropagation()
      back()
      return
    }
    const current = document.getElementById(uid + active)
    if (e.key === 'ArrowRight' && !term) {
      const g = groups.find((g) => g.bot.bot_id === active)
      if (g?.expandable) {
        e.preventDefault()
        enter(g)
      }
    } else if (e.key === 'Enter') {
      e.preventDefault()
      current?.click()
    } else if (['ArrowUp', 'ArrowDown'].includes(e.key)) {
      e.preventDefault()
      const inside = current && submenu?.contains(current)
      if (!inside && expanded) back()
      const items = Array.from((inside ? submenu : list)?.querySelectorAll('button') ?? [])
      const index = items.findIndex((el) => el === current)
      reveal(items[(index + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length])
    }
  }
  $effect(() => {
    if (!list || mobile || !groups.length) return
    const id = term ? '' : target.delivery_target_id
    const root = list
    void tick().then(() => {
      if (!expanded && (!active || !root.contains(document.getElementById(uid + active))))
        reveal((id && document.getElementById(uid + id)) || root.querySelector('button'))
    })
  })
  const rowClass = $derived(
    'flex w-full items-center gap-2 rounded-item px-2 text-left leading-none aria-selected:font-medium aria-selected:text-heading ' +
      (mobile ? 'min-h-12 text-base active:bg-muted' : 'h-9 text-sm data-[highlighted=true]:bg-muted'),
  )
</script>

{#each bots as bot (bot.bot_id)}
  <TargetTopics id={bot.bot_id} {queries} />
{/each}
{#snippet title(text: string)}
  {@const i = term ? text.toLowerCase().indexOf(term) : -1}
  <span class="min-w-0 flex-1 truncate leading-none">
    {#if i < 0}{text}{:else}{text.slice(0, i)}<strong class="font-semibold text-primary">
        {text.slice(i, i + term.length)}
      </strong>{text.slice(i + term.length)}{/if}
  </span>
{/snippet}
{#snippet destination(bot: Bot, topic?: BotTopicSummary)}
  {@const key = bot.bot_id + '/' + (topic?.id ?? '')}
  {@const selected =
    target.delivery_target_id === bot.bot_id && target.delivery_topic_id === (topic?.id ?? null)}
  <button
    type="button"
    role="option"
    onmousedown={keepFocus}
    tabindex={mobile ? 0 : -1}
    id={uid + key}
    aria-selected={selected}
    class={rowClass}
    data-highlighted={active === key}
    onpointermove={() => {
      cancel()
      active = key
    }}
    onclick={() => choose(bot, topic)}
  >
    {#if topic}<span class="w-4 text-center text-muted-foreground">#</span>{:else}<ChatCircle
        size={16}
        class="text-muted-foreground"
      />{/if}
    {@render title(topic?.title ?? $t('schedule.mainChat'))}
    {#if topic?.pinned}<PushPin size={13} class="text-muted-foreground" />{/if}
    {#if selected}<Check class="text-primary" size={mobile ? 20 : 16} />{/if}
  </button>
{/snippet}
{#snippet topics(g: Group)}
  {@render destination(g.bot)}
  {#if g.pending}<LoadingRows compact />
  {:else if g.topics.length}
    <div class="mt-1 border-t px-2 pt-2 pb-1 text-xs text-muted-foreground">{$t('trigger.activeTopics')}</div>
    {#each g.topics as topic (topic.id)}{@render destination(g.bot, topic)}{/each}
  {/if}
  {#if g.query?.hasNextPage}
    <button
      type="button"
      id={uid + 'more'}
      class={rowClass}
      data-highlighted={active === 'more'}
      onmousedown={keepFocus}
      onpointermove={() => (active = 'more')}
      onclick={() => g.query?.fetchNextPage()}
    >
      {$t('common.loadMore')}
    </button>
  {/if}
{/snippet}
<div
  bind:this={panel}
  class="relative flex min-h-0 flex-col"
  style:min-height={minHeight ? minHeight + 'px' : undefined}
  role="group"
>
  {#if mobile}
    <Sheet.Title class="flex min-h-11 shrink-0 items-center gap-2 pr-12">
      {#if sub}
        <button
          type="button"
          class="-ml-2 grid size-11 place-items-center"
          aria-label={$t('trigger.backToBots')}
          onclick={back}
        >
          <CaretLeft />
        </button>
        <BotAvatar shape={sub.bot.avatar_shape} color={sub.bot.avatar_color} class="size-[22px]" /><span
          class="truncate"
        >
          {sub.bot.name}
        </span>
      {:else}{$t('schedule.deliver')}{/if}
    </Sheet.Title>
  {/if}
  {#if !mobile || !sub}
    {#if bots.length > 8}
      <div class="relative mb-1.5 shrink-0">
        <MagnifyingGlass class="absolute top-1/2 left-2.5 -translate-y-1/2 text-muted-foreground" size={14} />
        <Input
          onkeydown={keydown}
          role="combobox"
          aria-expanded="true"
          aria-controls={sub ? uid + 'list ' + uid + 'sub' : uid + 'list'}
          aria-activedescendant={active ? uid + active : undefined}
          aria-label={$t('trigger.searchTarget')}
          placeholder={$t('trigger.searchTarget')}
          class={['border-0 bg-muted pl-8 focus-visible:ring-0', mobile ? 'h-11' : 'rounded-item']}
          bind:value={search}
          oninput={() => {
            lock()
            back()
            active = ''
          }}
        />
      </div>
    {/if}
    <div
      bind:this={list}
      id={uid + 'list'}
      aria-owns={sub ? uid + 'sub' : undefined}
      onkeydown={keydown}
      role="listbox"
      aria-label={$t('schedule.deliver')}
      tabindex={bots.length > 8 ? -1 : 0}
      aria-activedescendant={active ? uid + active : undefined}
      class={['min-h-0 overflow-y-auto overscroll-contain outline-none', !mobile && 'max-h-[306px]']}
      onscroll={position}
      in:fly={{ x: -24, duration: mobile ? 220 : 0 }}
    >
      {#if loading}<LoadingRows compact />
      {:else if term}
        {#each groups.filter((g) => g.match || g.results.length) as g (g.bot.bot_id)}
          <div class="flex items-center gap-1.5 px-2 py-2 text-xs font-medium text-muted-foreground">
            <BotAvatar
              shape={g.bot.avatar_shape}
              color={g.bot.avatar_color}
              class="size-3.5"
            />{@render title(g.bot.name)}
          </div>
          {#if g.match}{@render destination(g.bot)}{/if}
          {#each g.results as topic (topic.id)}{@render destination(g.bot, topic)}{/each}
        {:else}<p role="status" class="p-2 text-muted-foreground">{$t('trigger.noTarget')}</p>{/each}
      {:else}
        {#each groups as g (g.bot.bot_id)}
          {@const b = g.bot}
          {@const selected = b.bot_id === target.delivery_target_id}
          {@const count = g.topics.length + (g.query?.hasNextPage ? '+' : '')}
          <button
            type="button"
            role="option"
            onmousedown={keepFocus}
            tabindex={mobile ? 0 : -1}
            id={uid + b.bot_id}
            class={rowClass}
            data-highlighted={expanded === b.bot_id || active === b.bot_id}
            aria-selected={selected}
            aria-label={g.topics.length ? b.name + ', ' + $t('trigger.topicCount', { n: count }) : b.name}
            onpointermove={() => hover(g)}
            onclick={() => enter(g)}
          >
            <BotAvatar shape={b.avatar_shape} color={b.avatar_color} class={mobile ? 'size-6' : 'size-5'} />
            {@render title(b.name)}
            {#if g.pending}<CircleNotch class="animate-spin text-muted-foreground" size={14} />
            {:else if selected}<Check size={mobile ? 20 : 16} class="text-primary" />
            {:else if g.topics.length}<span class="text-xs text-muted-foreground tabular-nums">
                {count}
              </span>{/if}
            {#if g.topics.length || g.query?.error}<CaretRight
                class="text-muted-foreground"
                size={mobile ? 16 : 14}
              />{/if}
          </button>
        {:else}<p role="status" class="p-2 text-muted-foreground">{$t('trigger.noTarget')}</p>{/each}
      {/if}
    </div>
  {/if}
  {#if sub}
    <div
      onkeydown={keydown}
      role="listbox"
      tabindex="-1"
      aria-label={sub.bot.name}
      id={uid + 'sub'}
      bind:this={submenu}
      onpointermove={cancel}
      bind:offsetHeight={null, position}
      class={[
        'min-h-0 overflow-y-auto overscroll-contain',
        !mobile && 'absolute max-h-80 w-[264px] rounded-panel border bg-popover p-1.5',
        !mobile && (left ? 'right-[calc(100%+13px)]' : 'left-[calc(100%+13px)]'),
      ]}
      style:top={mobile ? undefined : top + 'px'}
      in:fly={{ x: 24, duration: mobile ? 220 : 0 }}
    >
      {@render topics(sub)}
    </div>
  {/if}
</div>
