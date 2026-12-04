<script lang="ts">
  import type { Snippet, Component } from 'svelte'
  import * as Card from '$lib/components/ui/card'
  let {
    mobile,
    title,
    icon: Icon,
    description,
    count,
    id,
    destructive = false,
    action,
    children,
  }: {
    mobile: boolean
    title: string
    icon: Component<{ class?: string }>
    description?: string
    count?: number
    id?: string
    destructive?: boolean
    action?: Snippet
    children: Snippet
  } = $props()
</script>

{#if mobile}
  <section>
    <h2 class="mb-2 flex items-center justify-between text-sm font-medium text-muted-foreground">
      {title}
      {#if count !== undefined}<span>{count} {count === 1 ? 'member' : 'members'}</span>{/if}
    </h2>
    <div {id} class="divide-y rounded-panel border bg-card px-3">{@render children()}</div>
  </section>
{:else}
  <Card.Root {id}>
    <Card.Header>
      <Card.Title
        role="heading"
        aria-level={2}
        class={['flex items-center gap-2', destructive && 'text-destructive']}
      >
        <Icon class="size-4 shrink-0" />{title}{#if count !== undefined}<small class="text-muted-foreground">
            {count}
          </small>{/if}
      </Card.Title>
      {#if description}<Card.Description>{description}</Card.Description>{/if}
      {#if action}<Card.Action>{@render action()}</Card.Action>{/if}
    </Card.Header>
    <Card.Content class="divide-y">{@render children()}</Card.Content>
  </Card.Root>
{/if}
