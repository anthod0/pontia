<script lang="ts">
  import { untrack } from 'svelte'
  import { Tween } from 'svelte/motion'
  import { cubicOut } from 'svelte/easing'
  import { t } from '$lib/i18n'
  import type { MemoryGraph } from '../../api/types'
  import { graphLayout, placeLabels, type Point, type GraphNode } from './graph'
  import { memoryKindLabel } from './kinds'
  let {
    data,
    grouping,
    mobile,
    selected,
    peek,
    matches,
    filtering,
    workspaceName,
    select,
  }: {
    data: MemoryGraph
    grouping: 'topic' | 'workspace'
    mobile: boolean
    selected: string | null
    peek: string | null
    matches: Set<string>
    filtering: boolean
    workspaceName: (id: string | null) => string | null
    select: (id: string | null) => void
  } = $props()
  let width = $state(0),
    height = $state(0),
    svg: SVGSVGElement
  let hover = $state<string | null>(null)
  const layout = $derived(graphLayout(data, grouping, mobile))
  const focused = $derived(layout.nodes.get(selected ?? hover ?? ''))
  const camera = new Tween({ x: 0, y: 0, k: 1 }, { duration: 340, easing: cubicOut })
  const view = $derived(camera.current)
  const screen = (p: Point) => ({ x: p.x * view.k + view.x, y: p.y * view.k + view.y })
  const radius = (node: GraphNode) => node.radius * Math.sqrt(view.k)
  function fit(points: Point[], details: boolean, animate: boolean) {
    if (!points.length || !width || !height) return
    const left = Math.min(...points.map((p) => p.x)),
      right = Math.max(...points.map((p) => p.x)),
      top = Math.min(...points.map((p) => p.y)),
      bottom = Math.max(...points.map((p) => p.y))
    const w = Math.max(90, width - (details && !mobile ? 408 : 0)),
      h = Math.max(90, height - (details && mobile ? 190 : 0))
    const k = Math.max(
      0.06,
      Math.min(
        details ? 2.6 : 2.2,
        (w - 48) / Math.max(1, right - left),
        (h - 90) / Math.max(1, bottom - top),
      ),
    )
    void camera.set(
      { k, x: w / 2 - ((right + left) / 2) * k, y: h / 2 - ((top + bottom) / 2) * k },
      { duration: animate && !matchMedia('(prefers-reduced-motion: reduce)').matches ? 340 : 0 },
    )
  }
  export function fitAll(animate = true) {
    fit(
      layout.clouds.flatMap((g) => [
        { x: g.x - g.radius, y: g.y - g.radius - 8 },
        { x: g.x + g.radius, y: g.y + g.radius },
      ]),
      false,
      animate,
    )
  }
  export function fitMatches() {
    fit(
      [...layout.nodes.values()].filter((n) => matches.has(n.memory.id)),
      !!selected,
      true,
    )
  }
  export function zoom(factor: number, x = width / 2, y = height / 2) {
    const k = Math.max(0.06, Math.min(8, view.k * factor)),
      ratio = k / view.k
    void camera.set({ k, x: x - (x - view.x) * ratio, y: y - (y - view.y) * ratio }, { duration: 0 })
  }
  $effect(() => {
    const target = layout.nodes.get(selected ?? '')
    if (!width || !height) return
    untrack(() =>
      target
        ? fit([target, ...[...target.neighbors].map((id) => layout.nodes.get(id)!)], true, true)
        : fitAll(false),
    )
  })
  const pointers = new Map<number, Point>()
  let dragged = false
  let start: Point
  function down(event: PointerEvent) {
    if (event.button !== 0) return
    const point = { x: event.clientX, y: event.clientY }
    if (!pointers.size) {
      start = point
      dragged = false
    }
    pointers.set(event.pointerId, point)
    if (pointers.size > 1) dragged = true
    svg.setPointerCapture(event.pointerId)
  }
  function move(event: PointerEvent) {
    const previous = pointers.get(event.pointerId)
    if (!previous) return
    const next = { x: event.clientX, y: event.clientY }
    if (!dragged && Math.hypot(next.x - start.x, next.y - start.y) < 4) return
    dragged = true
    hover = null
    pointers.set(event.pointerId, next)
    const other = [...pointers].find(([id]) => id !== event.pointerId)?.[1]
    if (other) {
      const oldDistance = Math.hypot(previous.x - other.x, previous.y - other.y)
      if (!oldDistance) return
      const bounds = svg.getBoundingClientRect()
      zoom(
        Math.hypot(next.x - other.x, next.y - other.y) / oldDistance,
        other.x - bounds.left,
        other.y - bounds.top,
      )
    } else {
      void camera.set(
        { ...view, x: view.x + next.x - previous.x, y: view.y + next.y - previous.y },
        { duration: 0 },
      )
    }
  }
  function up(event: PointerEvent) {
    if (!pointers.delete(event.pointerId)) return
    if (!dragged) {
      const target = document.elementFromPoint(event.clientX, event.clientY)
      select(target?.closest('[data-node]')?.getAttribute('data-node') ?? null)
    }
  }
  function wheel(node: SVGSVGElement) {
    const scroll = (event: WheelEvent) => {
      event.preventDefault()
      const r = node.getBoundingClientRect()
      zoom(Math.exp(-event.deltaY * 0.0015), event.clientX - r.left, event.clientY - r.top)
    }
    node.addEventListener('wheel', scroll, { passive: false })
    return { destroy: () => node.removeEventListener('wheel', scroll) }
  }
  const color = (n: GraphNode) => 'var(--kind-' + n.memory.kind + ')'
  const active = (id: string) => focused?.memory.id === id || focused?.neighbors.has(id)
  const title = (g: (typeof layout.clouds)[number]) =>
    g.key === 'isolated'
      ? $t('graph.isolated')
      : grouping === 'workspace'
        ? workspaceName(g.title) || $t('graph.noWorkspace')
        : g.title || $t('graph.topic')
  let measure: CanvasRenderingContext2D | null
  function textWidth(text: string) {
    measure ??= document.createElement('canvas').getContext('2d')
    if (!measure) return text.length * 12
    measure.font = '11.5px "IBM Plex Sans",sans-serif'
    return measure.measureText(text).width
  }
  const labels = $derived.by(() => {
    if (!width || !height) return []
    const nodes = [...layout.nodes.values()]
    const occupied = nodes.map((n) => {
      const p = screen(n),
        r = radius(n)
      return { x: p.x - r, y: p.y - r, w: r * 2, h: r * 2 }
    })
    if (selected)
      occupied.push(
        mobile
          ? { x: 0, y: height - 170, w: width, h: 170 }
          : { x: width - 402, y: 0, w: 402, h: height },
      )
    for (const g of layout.clouds) {
      const p = screen(g),
        w = textWidth(title(g) + ' · ' + g.nodes.length) * 1.15
      occupied.push({ x: p.x - w / 2, y: p.y - g.radius * view.k - 17, w, h: 17 })
    }
    function rank(n: GraphNode) {
      const id = n.memory.id
      return (
        (peek === id ? 20000 : 0) +
        (focused?.memory.id === id ? 10000 : 0) +
        (active(id) ? 5000 : 0) +
        (filtering && matches.has(id) ? 2000 : 0) +
        n.radius
      )
    }
    const candidates = nodes
      .sort((a, b) => rank(b) - rank(a))
      .map((n) => {
        const id = n.memory.id,
          chars = [...n.memory.content],
          text = chars.slice(0, 12).join('') + (chars.length > 12 ? '…' : '')
        return {
          ...screen(n),
          id,
          text,
          width: textWidth(text),
          radius: radius(n),
          pill: !!active(id) || peek === id,
        }
      })
    return placeLabels(candidates, occupied, width, height)
  })
  const tip = $derived(!selected && !mobile ? layout.nodes.get(hover ?? '') : undefined)
</script>

<div
  class="canvas absolute inset-0"
  bind:clientWidth={width}
  bind:clientHeight={height}
  style:background-size={Math.max(8, 20 * view.k) + 'px ' + Math.max(8, 20 * view.k) + 'px'}
  style:background-position={view.x + 'px ' + view.y + 'px'}
>
  <svg
    bind:this={svg}
    use:wheel
    class="h-full w-full touch-none select-none"
    role="group"
    aria-label={$t('graph.graph')}
    onpointerdown={down}
    onpointermove={move}
    onpointerup={up}
    onpointercancel={(e) => pointers.delete(e.pointerId)}
    onpointerleave={() => (hover = null)}
  >
    <defs>
      <radialGradient id="memory-cloud">
        <stop stop-color="var(--terr)" stop-opacity="var(--terr-a)" /><stop
          offset="1"
          stop-color="var(--terr)"
          stop-opacity="0"
        />
      </radialGradient>
    </defs>
    {#each layout.clouds as g (g.key)}
      {@const p = screen(g)}
      <circle cx={p.x} cy={p.y} r={g.radius * view.k} fill="url(#memory-cloud)" />
      <text
        x={p.x}
        y={p.y - g.radius * view.k - 3}
        text-anchor="middle"
        font-size="12.5"
        font-weight="500"
        fill="var(--label)"
        opacity={filtering && !g.nodes.some((n) => matches.has(n.memory.id)) ? 0.25 : 1}
      >
        {title(g)} · {g.nodes.length}
      </text>
    {/each}
    {#each layout.edges as edge, i}
      {@const a = screen(edge.a)}{@const b = screen(edge.b)}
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
      <path
        d={'M' +
          a.x +
          ' ' +
          a.y +
          'Q' +
          ((a.x + b.x) / 2 - (b.y - a.y) * edge.bend) +
          ' ' +
          ((a.y + b.y) / 2 + (b.x - a.x) * edge.bend) +
          ' ' +
          b.x +
          ' ' +
          b.y}
        fill="none"
        stroke={lit ? 'url(#memory-edge-' + i + ')' : 'var(--edge)'}
        stroke-width={lit ? 1.6 : 1}
        opacity={lit ? 1 : focused || filtering ? 0.06 : edge.a.group === edge.b.group ? 0.6 : 0.22}
      />
    {/each}
    {#each layout.nodes.values() as n (n.memory.id)}
      {@const p = screen(n)}{@const r = radius(n)}{@const id = n.memory.id}
      <g
        data-node={id}
        role="button"
        tabindex="0"
        aria-label={n.memory.content}
        aria-pressed={selected === id}
        transform={'translate(' + p.x + ' ' + p.y + ')'}
        style:color={color(n)}
        class="cursor-pointer outline-none"
        opacity={filtering && !matches.has(id)
          ? 0.14
          : focused && !active(id)
            ? selected
              ? 0.16
              : 0.42
            : 1}
        onpointerenter={(e) => {
          if (e.pointerType === 'mouse' && !pointers.size) hover = id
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
        <g opacity={filtering && !matches.has(l.id) ? 0.16 : focused && !active(l.id) ? 0.26 : 1}>
          {#if l.pill}<rect
              x={l.x}
              y={l.y}
              width={l.w}
              height={l.h}
              rx="11"
              fill={l.id === selected ? 'var(--heading)' : 'var(--glass-strong)'}
              stroke="var(--glass-line)"
            /><circle cx={l.x + 8} cy={l.y + l.h / 2} r="3" fill={color(layout.nodes.get(l.id)!)} />{/if}
          <text
            x={l.x + (l.pill ? 15 : 2)}
            y={l.y + l.h / 2}
            dominant-baseline="central"
            fill={selected === l.id ? 'var(--canvas)' : 'var(--label)'}
            stroke={l.pill ? 'none' : 'var(--canvas)'}
            stroke-width="3"
            paint-order="stroke"
          >
            {l.text}
          </text>
        </g>
      {/each}
    </g>
  </svg>
  {#if tip}
    {@const p = screen(tip)}
    <div
      class="graph-glass pointer-events-none absolute w-56 rounded-panel p-3 text-sm"
      style:left={Math.max(4, Math.min(width - 230, p.x + 16)) + 'px'}
      style:top={Math.max(4, Math.min(height - 110, p.y + 16)) + 'px'}
    >
      <p>{[...tip.memory.content].slice(0, 58).join('')}</p>
      <p class="mt-1 text-xs text-muted-foreground">
        {$t(memoryKindLabel(tip.memory.kind))} · {workspaceName(tip.memory.workspace_id) ??
          $t('graph.noWorkspace')} · {$t('graph.links', { count: tip.neighbors.size })}
      </p>
    </div>
  {/if}
</div>

<style>
  .canvas {
    background-color: var(--canvas);
    background-image: radial-gradient(var(--grid-dot) 1px, transparent 1px);
    box-shadow: inset 0 0 65px color-mix(in srgb, var(--terr) 6%, transparent);
  }
  [data-node]:focus-visible circle:first-child { stroke: var(--primary); stroke-width: 2px; }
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
