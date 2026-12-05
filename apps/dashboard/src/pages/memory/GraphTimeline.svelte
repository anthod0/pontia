<script lang="ts">
  import { currentLocale, t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import PlayIcon from 'phosphor-svelte/lib/PlayIcon'
  import PauseIcon from 'phosphor-svelte/lib/PauseIcon'
  import { day, depthDays, memoryTime } from './graph'
  import type { MemoryView } from '../../api/types'
  let {
    all,
    time,
    start,
    end,
    today,
    seek,
  }: {
    all: MemoryView[]
    time: number
    start: number
    today: number
    end: number
    seek: (value: number) => void
  } = $props()
  let playing = $state(false)
  const bins = $derived.by(() => {
    const result = Array<number>(
      Math.min(90, Math.max(1, Math.ceil((end - start) / day / 3))),
    ).fill(0)
    for (const memory of all) {
      const i = Math.floor(((memoryTime(memory) - start) / (end - start)) * result.length)
      result[Math.min(result.length - 1, i)]++
    }
    return result
  })
  const max = $derived(Math.max(1, ...bins))
  const pos = (v: number) => Math.max(0, Math.min(100, (100 * (v - start)) / (end - start)))
  const format = (v: number) =>
    new Date(v).toLocaleDateString($currentLocale, { month: 'short', day: 'numeric' })
  const months = $derived.by(() => {
    const date = new Date(start)
    date.setDate(1)
    date.setHours(0, 0, 0, 0)
    const ticks = []
    const stride = Math.max(1, Math.ceil((end - start) / (day * 30 * 6)))
    for (
      date.setMonth(date.getMonth() + 1);
      date.getTime() < end;
      date.setMonth(date.getMonth() + stride)
    ) {
      ticks.push({
        pos: pos(date.getTime()),
        label: date.toLocaleDateString($currentLocale, { month: 'short' }),
      })
    }
    return ticks
  })
  function toggle() {
    if (!playing && time >= end - day) seek(start)
    playing = !playing
  }
  export function pause() {
    playing = false
  }
  $effect(() => {
    if (!playing) return
    const timer = setInterval(() => {
      const next = Math.min(end, time + day / 2)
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
        style:left={pos(time - depthDays * day) + '%'}
        style:width={pos(time) - pos(time - depthDays * day) + '%'}
      ></div>
      <div class="absolute inset-0 flex items-end gap-px">
        {#each bins as count, i}
          {@const date = start + (i * (end - start)) / bins.length}
          <i
            class="min-w-0 flex-1"
            style:height={Math.max(2, (count / max) * 32) + 'px'}
            style:background={date <= time && date >= time - depthDays * day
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
        step={day / 10}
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
      {#each months as tick}
        {#if tick.pos > 15 && tick.pos < 85}<span
            class="absolute border-l pl-1"
            style:left={tick.pos + '%'}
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
