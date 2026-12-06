<script lang="ts">
  import { currentLocale, t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import PlayIcon from 'phosphor-svelte/lib/PlayIcon'
  import PauseIcon from 'phosphor-svelte/lib/PauseIcon'
  import { day, histogram, timeTicks } from './graphTime'
  let {
    times,
    time,
    start,
    end,
    today,
    seek,
  }: {
    times: number[]
    time: number
    start: number
    today: number
    end: number
    seek: (value: number) => void
  } = $props()
  let playing = $state(false)
  const span = $derived(end - start)
  const bins = $derived(histogram(times, start, end))
  const max = $derived(Math.max(1, ...bins))
  const pos = (v: number) => Math.max(0, Math.min(100, (100 * (v - start)) / span))
  const format = (v: number) => new Intl.DateTimeFormat($currentLocale,
    span <= day ? { hour: '2-digit', minute: '2-digit' } : { month: 'short', day: 'numeric' }
  ).format(v)
  const ticks = $derived(timeTicks(start, end, $currentLocale))
  function toggle() {
    if (!playing && time >= end) seek(start)
    playing = !playing
  }
  export function pause() {
    playing = false
  }
  $effect(() => {
    if (!playing) return
    const timer = setInterval(() => {
      const next = Math.min(end, time + span / 200)
      seek(next)
      if (next === end) pause()
    }, 50)
    return () => clearInterval(timer)
  })
</script>

<div
  class="graph-glass absolute inset-x-2 bottom-2 flex items-center gap-2 rounded-panel px-3 py-2 sm:inset-x-3 sm:bottom-3 sm:gap-4"
>
  <div class="shrink-0">
    <div class="hidden text-xs text-muted-foreground sm:block">{$t('graph.timeFocus')}</div>
    <div class="flex items-center gap-1">
      <Button
        size="icon-sm"
        class="rounded-full"
        aria-label={$t(playing ? 'graph.pause' : 'graph.play')}
        onclick={toggle}
      >
        {#if playing}<PauseIcon weight="fill" />{:else}<PlayIcon weight="fill" />{/if}
      </Button>
      <Button
        variant="ghost"
        size="xs"
        onclick={() => {
          pause()
          seek(today)
        }}
      >
        {$t('graph.today')}
      </Button>
    </div>
  </div>
  <div class="relative min-w-0 flex-1">
    <div class="relative h-9">
      <div
        class="absolute inset-y-0 bg-primary/10"
        style:width={pos(time) + '%'}
      ></div>
      <div class="absolute inset-0 flex items-end gap-px">
        {#each bins as count, i}
          {@const date = start + (i * (end - start)) / bins.length}
          <i
            class="min-w-0 flex-1"
            style:height={Math.max(2, (count / max) * 32) + 'px'}
            style:background={date <= time
              ? 'var(--primary)'
              : 'var(--edge)'}
          ></i>
        {/each}
      </div>
      <div class="absolute inset-y-0 w-0.5 bg-foreground" style:left={pos(time) + '%'}>
        <i
          class="absolute top-1/2 left-1/2 size-3 -translate-1/2 rounded-full border-2 border-foreground bg-background"
        ></i>
      </div>
      <input
        type="range"
        min={start}
        max={end}
        step={span / 1000}
        value={time}
        aria-label={$t('graph.timeFocus')}
        aria-valuetext={format(time)}
        oninput={(e) => {
          pause()
          seek(e.currentTarget.valueAsNumber)
        }}
        class="absolute inset-0 h-full w-full cursor-pointer opacity-0"
      />
    </div>
    <div class="relative h-4 font-mono text-[10px] text-muted-foreground">
      <span>{format(start)}</span>
      {#each ticks as tick}
        {@const position = pos(tick.time)}
        {#if position > 15 && position < 85}<span
            class="absolute border-l pl-1"
            style:left={position + '%'}
          >
            {tick.label}
          </span>{/if}
      {/each}
      <span class="absolute right-0">{format(end)}</span>
    </div>
  </div>
  <div class="hidden text-right sm:block">
    <div class="text-sm font-semibold">{format(time)}</div>
    <div class="text-xs text-muted-foreground">
      {new Date(time).toDateString() === new Date(today).toDateString()
        ? $t('graph.latest')
        : $t(time > today ? 'graph.daysAhead' : 'graph.daysAgo', {
            count: Math.round(Math.abs(today - time) / day),
          })}
    </div>
  </div>
</div>

<style>
  div:has(> input:focus-visible) {
    outline: 2px solid var(--ring);
  }
</style>
