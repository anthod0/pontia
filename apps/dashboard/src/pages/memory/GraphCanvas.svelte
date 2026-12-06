<script lang="ts">
  import { untrack } from 'svelte'
  import { Tween } from 'svelte/motion'
  import { cubicOut } from 'svelte/easing'
  import { t, currentLocale } from '$lib/i18n'
  import {
    graphLayout,
    placeLabels,
    memoryTime,
    type Point,
    type GraphNode,
  } from './graph'
  import { farDepth as far, graphDepth, timeTicks } from './graphTime'
  import type { MemoryGraph } from '../../api/types'
  let {
    data,
    mobile,
    time,
    start,
    span,
    selected,
    peek,
    matches,
    filtering,
    select,
    seek,
  }: {
    data: MemoryGraph
    mobile: boolean
    time: number
    start: number
    span: number
    selected: string | null
    peek: string | null
    matches: Set<string>
    filtering: boolean
    select: (id: string | null) => void
    seek: (t: number) => void
  } = $props()
  let width = $state(0),
    height = $state(0),
    svg: SVGSVGElement
  let hover = $state<string | null>(null),
    camera = $state({ x: 0, y: 0 })
  let offsets = $state<Record<string, Point>>({})
  const layout = $derived(graphLayout(data))
  const focused = $derived(layout.nodes.get(selected ?? hover ?? ''))
  const active = (id: string) => focused?.memory.id === id || focused?.neighbors.has(id)
  const color = (n: GraphNode) => 'var(--kind-' + n.memory.kind + ')'
  const scale = $derived(Math.min(width / 1320, height / 880))
  const verticalStretch = $derived(mobile && width ? Math.min(2.6, height / 880 / scale) : 1)
  function project(x: number, y: number, z: number) {
    const k = (620 / (620 + z)) * scale,
      parallax = 1 - z / 760
    return {
      x: width / 2 - (selected && !mobile ? width * 0.15 : 0) + (x - camera.x * parallax) * k,
      y: height * 0.44 + (y - camera.y * parallax) * k * verticalStretch,
      k,
    }
  }
  const depthTime = new Tween(
    untrack(() => time),
    { duration: 220, easing: cubicOut },
  )
  $effect(() => {
    void depthTime.set(time, {
      duration: width && !matchMedia('(prefers-reduced-motion: reduce)').matches ? 220 : 0,
    })
  })
  const sceneTime = $derived(width ? depthTime.current : time)
  const windowNodes = $derived([...layout.nodes.values()].filter(n => memoryTime(n.memory) >= start))
  const world = $derived(
    new Map(
      windowNodes.map((n) => {
        const offset = offsets[n.memory.id]
        return [
          n,
          {
            x: n.x + (offset?.x ?? 0),
            y: n.y + (offset?.y ?? 0),
            z: graphDepth(sceneTime - memoryTime(n.memory), span),
          },
        ]
      }),
    ),
  )
  const near = -300
  const visible = $derived.by(() => {
    const points = []
    for (const [n, position] of world) {
      const { x, y, z } = position
      if (z <= near || z > far) continue
      const p = project(x, y, z)
      points.push({
        ...p,
        n,
        z,
        r: Math.max(2, n.radius * 1.8 * p.k),
        opacity: Math.min(1, 1 - z / near, 0.3 + (far - z) / 300) * (1 - (0.55 * Math.max(0, z)) / far),
      })
    }
    return points.sort((a, b) => b.z - a.z)
  })
  const byId = $derived(new Map(visible.map((p) => [p.n.memory.id, p])))
  function clipped(from: Point & { z: number }, to: Point & { z: number }) {
    const z = Math.max(near, Math.min(far, from.z))
    const ratio = z === from.z ? 0 : (z - from.z) / (to.z - from.z)
    return project(from.x + (to.x - from.x) * ratio, from.y + (to.y - from.y) * ratio, z)
  }
  const segments = $derived.by(() => {
    const lines = []
    for (const edge of layout.edges) {
      const a = world.get(edge.a), b = world.get(edge.b)
      if (!a || !b) continue
      if (Math.min(a.z, b.z) > far || Math.max(a.z, b.z) < near) continue
      lines.push({ edge, a: clipped(a, b), b: clipped(b, a) })
    }
    return lines
  })
  const ticks = $derived(timeTicks(start, start + span, $currentLocale))
  const frames = $derived(ticks.filter(tick => tick.time <= sceneTime).map(tick => ({
    ...project(-610, -352, graphDepth(sceneTime - tick.time, span)),
    label: tick.label,
  })))
  const focusedCloud = $derived.by(() => {
    if (!focused) return
    const cloud = layout.clouds.find((g) => g.key === focused.group)!
    return { cloud, position: project(cloud.x * 1.2, cloud.y * 1.24 + 6, 60) }
  })
  const labels = $derived.by(() => {
    if (!focused) return []
    const candidates = visible
      .filter((p) => active(p.n.memory.id))
      .sort((a, b) => Number(b.n === focused) - Number(a.n === focused) || b.r - a.r)
      .slice(0, 14)
    const occupied = visible.map((p) => ({ x: p.x - p.r, y: p.y - p.r, w: 2 * p.r, h: 2 * p.r }))
    if (focusedCloud) {
      const { cloud, position: p } = focusedCloud
      const w = Math.max(48, cloud.title.length * 9)
      occupied.push({ x: p.x - w / 2, y: p.y - 13, w, h: 29 })
    }
    if (selected && !mobile)
      occupied.push({ x: width - Math.min(340, width * 0.45) - 12, y: 52, w: 350, h: height - 140 })
    return placeLabels(
      candidates.map((p) => {
        const chars = [...p.n.memory.content],
          text = chars.slice(0, 18).join('') + (chars.length > 18 ? '…' : '')
        return {
          ...p,
          id: p.n.memory.id,
          text,
          width: [...text].reduce((w, c) => w + (c.charCodeAt(0) > 255 ? 12 : 7), 0),
          radius: p.r,
          focused: p.n === focused,
        }
      }),
      occupied,
      width,
      height - 80,
    )
  })
  let drag: {
    id: string | null
    pointer: number
    x: number
    y: number
    offset: Point
    k: number
    time: number
    moved: boolean
  } | null = null
  function down(e: PointerEvent) {
    if (e.button !== 0 || drag) return
    const id = (e.target as Element).closest('[data-node]')?.getAttribute('data-node') ?? null
    drag = {
      id,
      pointer: e.pointerId,
      x: e.clientX,
      y: e.clientY,
      offset: offsets[id ?? ''] ?? { x: 0, y: 0 },
      k: byId.get(id ?? '')?.k ?? 1,
      time,
      moved: false,
    }
    svg.setPointerCapture(e.pointerId)
  }
  function move(e: PointerEvent) {
    if (!drag) {
      if (e.pointerType === 'mouse' && !matchMedia('(prefers-reduced-motion: reduce)').matches) {
        const rect = svg.getBoundingClientRect()
        camera = {
          x: ((e.clientX - rect.left) / width - 0.5) * 100,
          y: ((e.clientY - rect.top) / height - 0.5) * 62,
        }
      }
      return
    }
    if (e.pointerId !== drag.pointer) return
    const dx = e.clientX - drag.x,
      dy = e.clientY - drag.y
    if (!drag.moved && Math.hypot(dx, dy) < 4) return
    drag.moved = true
    if (drag.id)
      offsets[drag.id] = {
        x: drag.offset.x + dx / drag.k,
        y: drag.offset.y + dy / (drag.k * verticalStretch),
      }
    else seek(drag.time - dy * span / 530)
  }
  function up(e: PointerEvent) {
    if (drag?.pointer !== e.pointerId) return
    if (!drag.moved) select(drag.id)
    drag = null
  }
  function wheel(node: SVGSVGElement) {
    const scroll = (e: WheelEvent) => {
      e.preventDefault()
      seek(time - e.deltaY * (e.deltaMode === 1 ? 16 : 1) * span / 2100)
    }
    node.addEventListener('wheel', scroll, { passive: false })
    return { destroy: () => node.removeEventListener('wheel', scroll) }
  }
  export function reset() {
    offsets = {}
    camera = { x: 0, y: 0 }
  }
</script>

<div class="canvas absolute inset-0" bind:clientWidth={width} bind:clientHeight={height}>
  <svg
    bind:this={svg}
    use:wheel
    class="h-full w-full touch-none select-none cursor-ns-resize"
    role="group"
    aria-label={$t('graph.graph')}
    onpointerdown={down}
    onpointermove={move}
    onpointerup={up}
    onpointercancel={() => (drag = null)}
    onpointerleave={() => (hover = null)}
  >
    {#each [[-610, -352], [0, -352], [610, -352], [-610, 0], [610, 0], [-610, 352], [0, 352], [610, 352]] as [x, y]}
      {@const a = project(x, y, -210)}{@const b = project(x, y, far)}
      <line x1={a.x} y1={a.y} x2={b.x} y2={b.y} stroke="var(--terr)" opacity=".12" />
    {/each}
    {#each frames as f}
      <rect
        x={f.x}
        y={f.y}
        width={1220 * f.k}
        height={704 * f.k * verticalStretch}
        rx={30 * f.k}
        fill="none"
        stroke="var(--terr)"
        opacity=".35"
      />
      <text
        x={f.x + 12}
        y={f.y + 704 * f.k * verticalStretch - 8}
        fill="var(--label)"
        font-size="11"
      >
        {f.label}
      </text>
    {/each}
    {#if focusedCloud}
      {@const { cloud: g, position: p } = focusedCloud}
      <text
        x={p.x}
        y={p.y}
        text-anchor="middle"
        fill="var(--label)"
        font-size="12"
        opacity=".85"
      >
        {g.title || $t(g.key === 'isolated' ? 'graph.isolated' : 'graph.topic')}
        <tspan x={p.x} dy="14" font-size="10">
          {g.nodes.filter((n) => {
            const z = byId.get(n.memory.id)?.z
            return z !== undefined && z > -40 && z < 700
          }).length}
        </tspan>
      </text>
    {/if}
    {#each segments as { edge, a, b }, i}
      {@const lit = focused === edge.a || focused === edge.b}
      {#if lit}<defs>
          <linearGradient
            id={'memory-edge-' + i}
            gradientUnits="userSpaceOnUse"
            x1={a.x}
            y1={a.y}
            x2={b.x}
            y2={b.y}
          >
            <stop stop-color={color(edge.a)} /><stop offset="1" stop-color={color(edge.b)} />
          </linearGradient>
        </defs>{/if}
      <line
        x1={a.x}
        y1={a.y}
        x2={b.x}
        y2={b.y}
        stroke={lit ? 'url(#memory-edge-' + i + ')' : 'var(--edge)'}
        stroke-width={lit ? 1.7 : 1}
        opacity={lit ? 1 : focused || filtering ? 0.14 : 0.65}
      />
    {/each}
    {#each visible as p (p.n.memory.id)}
      {@const n = p.n}{@const r = p.r}{@const id = n.memory.id}
      <g
        data-node={id}
        role="button"
        tabindex="0"
        aria-label={n.memory.content}
        aria-pressed={selected === id}
        transform={'translate(' + p.x + ' ' + p.y + ')'}
        style:color={color(n)}
        style:filter={p.z > 700 ? 'blur(' + Math.min(1.8, (p.z - 700) / 650) + 'px)' : undefined}
        class="cursor-grab outline-none active:cursor-grabbing"
        opacity={p.opacity *
          (filtering && !matches.has(id)
            ? 0.14
            : focused && !active(id)
              ? selected
                ? 0.16
                : 0.42
              : 1)}
        onpointerenter={(e) => {
          if (e.pointerType === 'mouse' && !drag) hover = id
        }}
        onpointerleave={() => (hover = null)}
        onkeydown={(e) => {
          if (e.key === 'Enter' || e.key === ' ') {
            e.preventDefault()
            select(id)
          }
        }}
      >
        <circle r={Math.max(12, r + 3)} fill="transparent" />
        {#if n.neighbors.size >= 4 || n.memory.importance === 'high' || id === selected}<circle
            r={r + 5}
            fill="currentColor"
            class:pulse={id === selected}
            class="halo"
          />{/if}
        <circle
          {r}
          fill={n.memory.organized ? 'currentColor' : 'var(--canvas)'}
          stroke="var(--canvas)"
          stroke-width="2.5"
        />
        {#if !n.memory.organized}<circle
            {r}
            fill="currentColor"
            fill-opacity="0.22"
            stroke="currentColor"
            stroke-width="1.5"
          />{/if}
        {#if selected === id || peek === id || (filtering && matches.has(id))}<circle
            r={r + 3}
            fill="none"
            stroke={peek === id ? 'var(--primary)' : 'var(--heading)'}
            stroke-width={peek === id ? 2.5 : 1.5}
          />{/if}
      </g>
    {/each}
    <g pointer-events="none" font-size="11.5">
      {#each labels as l (l.id)}
        <g opacity={filtering && !matches.has(l.id) ? 0.16 : 1}>
          <rect
            x={l.x}
            y={l.y}
            width={l.w}
            height={l.h}
            rx="11"
            fill={l.id === selected ? 'var(--heading)' : 'var(--glass-strong)'}
            stroke="var(--glass-line)"
          />
          <circle
            cx={l.x + 8}
            cy={l.y + l.h / 2}
            r="3"
            fill={color(layout.nodes.get(l.id)!)}
          />
          <text
            x={l.x + 15}
            y={l.y + l.h / 2}
            dominant-baseline="central"
            fill={selected === l.id ? 'var(--canvas)' : 'var(--label)'}
          >
            {l.text}
          </text>
        </g>
      {/each}
    </g>
  </svg>
</div>

<style>
  .canvas {
    background-color: var(--canvas);
    background-image: radial-gradient(
      ellipse at 50% 44%,
      color-mix(in srgb, var(--primary) 8%, transparent),
      transparent 65%
    );
    box-shadow: inset 0 0 65px color-mix(in srgb, var(--terr) 6%, transparent);
  }
  [data-node]:focus-visible circle:first-child {
    stroke: var(--primary);
    stroke-width: 2px;
  }
  .halo {
    opacity: var(--halo-a);
    filter: blur(var(--halo-blur));
  }
  @media (prefers-reduced-motion: no-preference) {
    .pulse {
      animation: breathe 2.8s ease-in-out infinite alternate;
    }
    @keyframes breathe {
      to {
        opacity: 0.5;
      }
    }
  }
</style>
