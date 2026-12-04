<script lang="ts">
  import type { Snippet } from 'svelte'
  let {
    mobile,
    title,
    description,
    count,
    action,
    children,
  }: {
    mobile: boolean
    title?: string
    description?: string
    count?: number
    action?: Snippet
    children: Snippet
  } = $props()
</script>

<section>
  {#if title}
    <header class={['flex items-start justify-between gap-3', mobile ? 'mb-2 px-1' : 'mb-4']}>
      <div class="flex-1">
        <h2
          class={[
            'flex items-baseline gap-2 text-sm font-semibold',
            mobile ? 'justify-between text-muted-foreground' : 'text-heading',
          ]}
        >
          {title}
          {#if count !== undefined}<span class="font-normal text-muted-foreground">{count}</span>{/if}
        </h2>
        {#if !mobile && description}<p class="mt-0.5 text-13 text-muted-foreground">{description}</p>{/if}
      </div>
      {@render action?.()}
    </header>
  {/if}
  <div class={mobile ? 'divide-y rounded-panel border bg-card px-3' : ''}>{@render children()}</div>
</section>
