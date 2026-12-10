<script lang="ts">
  import ErrorToast from '$lib/components/ErrorToast.svelte'
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import CaretDown from 'phosphor-svelte/lib/CaretDownIcon'
  import CaretUp from 'phosphor-svelte/lib/CaretUpIcon'
  import CaretLeft from 'phosphor-svelte/lib/CaretLeftIcon'
  import CaretRight from 'phosphor-svelte/lib/CaretRightIcon'
  import { createInteractions } from '../../features/sessions/interactions.svelte'
  import InteractionItem from './InteractionItem.svelte'

  let { sessionId, mobile = false }: { sessionId: string; mobile?: boolean } = $props()
  const model = createInteractions(() => sessionId)
  let items = $derived(
    model.interactions.toSorted((a, b) => Date.parse(a.requested_at) - Date.parse(b.requested_at)),
  )
  let index = $state(0)
  let selectedId = $state<string>()
  let selectedIndex = $derived(
    items.findIndex((entry) => entry.interaction_id === (model.submitting ?? selectedId)),
  )
  let position = $derived(selectedIndex >= 0 ? selectedIndex : Math.min(index, items.length - 1))
  function page(next: number) {
    index = next
    selectedId = items[next].interaction_id
  }
  let item = $derived(items[position])
  let collapsedIds = $state<string[]>([])
  let collapsed = $derived(
    mobile && items.length > 0 && items.every((entry) => collapsedIds.includes(entry.interaction_id)),
  )
  $effect(() => {
    if (!collapsed && collapsedIds.length) collapsedIds = []
    if (item) {
      selectedId = item.interaction_id
      index = position
    } else {
      selectedId = undefined
      index = 0
    }
  })
</script>

{#if mobile && model.error}<ErrorToast message={model.error} />{/if}
{#if item}
  <div
    class={[
      'relative isolate',
      mobile ? 'mx-2.5 -mb-6' : 'mx-3 -mb-[22px]',
      !collapsed && items.length > 1 && 'mt-2',
    ]}
  >
    {#if !collapsed && items.length > 2}<div
        class="absolute inset-x-7 -top-2 -z-2 h-5 rounded-t-panel border bg-muted"
      ></div>{/if}
    {#if !collapsed && items.length > 1}<div
        class="absolute inset-x-3.5 -top-1 -z-1 h-5 rounded-t-panel border bg-muted"
      ></div>{/if}
    {#key item.interaction_id}
      <InteractionItem
        interaction={item}
        {mobile}
        {collapsed}
        single={items.length === 1}
        busy={!!model.submitting}
        respond={(response) => model.respond(item, response)}
      >
        {#snippet controls()}
          {#if items.length > 1 && !collapsed}
            <Button
              size="icon-xs"
              variant="ghost"
              aria-label={$t('interaction.previous')}
              disabled={position === 0 || !!model.submitting}
              onclick={() => page(position - 1)}
            >
              <CaretLeft />
            </Button>
            <span aria-hidden="true">{position + 1}/{items.length}</span>
            <span class="sr-only">{$t('interaction.position', { i: position + 1, n: items.length })}</span>
            <Button
              size="icon-xs"
              variant="ghost"
              aria-label={$t('interaction.next')}
              disabled={position === items.length - 1 || !!model.submitting}
              onclick={() => page(position + 1)}
            >
              <CaretRight />
            </Button>
          {/if}
          {#if mobile}
            {#if collapsed}<span>{$t('interaction.count', { n: items.length })}</span>{/if}
            <Button
              size="icon-xs"
              variant="ghost"
              disabled={!!model.submitting}
              aria-expanded={!collapsed}
              aria-label={$t(collapsed ? 'interaction.expand' : 'interaction.collapse')}
              onclick={() => (collapsedIds = collapsed ? [] : items.map((entry) => entry.interaction_id))}
            >
              {#if collapsed}<CaretUp />{:else}<CaretDown />{/if}
            </Button>
          {/if}
        {/snippet}
      </InteractionItem>
    {/key}
  </div>
{/if}
