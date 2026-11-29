<script lang="ts">
  import { laneColor, type Geometry, type GraphRow, type Slot } from './gitGraph'
  import { drawRow, straightRails } from './gitGraphDrawing'

  let { row, slots = [], geometry, focus, unpushed = false, fade = false }: {
    row?: GraphRow
    slots?: (Slot | null)[]
    geometry: Geometry
    focus: Set<number>
    unpushed?: boolean
    fade?: boolean
  } = $props()
  let bounds = $state<DOMRectReadOnly>()
  const height = $derived(bounds?.height ?? 0)
  const drawing = $derived(row && drawRow(row, geometry, height, focus))
</script>

<span aria-hidden="true" class="cell" class:fade class:focused={focus.size > 0} bind:contentRect={bounds}>
  {#if row && drawing && height}
    <svg width={geometry.width} {height} viewBox={`0 0 ${geometry.width} ${height}`}>
      {#snippet marker()}
        {#if row && drawing}
          {@const {x, cy, radius, core, active, endpoint, under} = drawing}
          {@const color = unpushed ? 'var(--primary)' : laneColor(row.color)}
          {#if active}<circle class="halo" cx={x} {cy} r={radius + 4} fill={laneColor(core?.color ?? row.color)} />{/if}
          {#if !under}<circle cx={x} {cy} r={radius + 2} fill="var(--row-bg, var(--surface))" />{/if}
          <g class:dim={!active && !endpoint} class:main={row.color < 0}>
            {#if core}
              <circle cx={x} {cy} r={radius} fill="none" stroke={color} stroke-width="1.75" />
              <circle cx={x} {cy} r="2.25" fill={laneColor(core.color)} />
            {:else}
              <circle cx={x} {cy} r={radius} fill={color} />
            {/if}
            {#if endpoint}<circle cx={x} {cy} r={radius + 3.5} fill="none" stroke={laneColor(endpoint.color)} stroke-width="1.25" />{/if}
          </g>
        {/if}
      {/snippet}
      {#each [drawing.base, drawing.overlay] as strokes, pass}
        {#each strokes as {d, color, role, active}}
          {#if role === 'gap'}
            <path {d} fill="none" stroke="var(--row-bg, var(--surface))" stroke-width="6" />
          {:else}
            {#if active}<path class="halo" {d} fill="none" stroke={laneColor(color)} stroke-width="7" />{/if}
            <path {d} fill="none" stroke={laneColor(role === 'fold' ? -1 : color)} class:dim={!active} class:main={color < 0}
              stroke-width={active || (color < 0 && role === 'rail') ? 2.25 : 1.6} stroke-dasharray={role === 'fold' ? '2 3' : undefined} />
          {/if}
        {/each}
        {#if drawing.under === (pass === 0)}{@render marker()}{/if}
      {/each}
    </svg>
  {:else if !row}
    <svg width={geometry.width} height="100%">
      {#each straightRails(slots, geometry, focus) as {x, color, active, folded}}
        {#if active}<line class="halo" x1={x} x2={x} y1="0" y2="100%" stroke={laneColor(color)} stroke-width="7" />{/if}
        <line x1={x} x2={x} y1="0" y2="100%" stroke={laneColor(folded ? -1 : color)} class:dim={!active} class:main={color < 0}
          stroke-width={active || color < 0 ? 2.25 : 1.6} stroke-dasharray={folded ? '2 3' : undefined} />
      {/each}
    </svg>
  {/if}
</span>

<style>
  .cell { position: relative; display: block; align-self: stretch; }
  svg { position: absolute; inset: 0; overflow: visible; }
  .fade { mask-image: linear-gradient(black, transparent); }
  .halo { opacity: var(--git-lane-halo); }
  .focused .dim { opacity: .28; }
  .focused .dim.main { opacity: .38; }
  .focused g.dim { opacity: .30; }
  .focused g.dim.main { opacity: .45; }
</style>
