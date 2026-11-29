<script lang="ts">
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button/index.js'
  import * as Alert from '$lib/components/ui/alert/index.js'
  import { createInteractions } from '../../features/sessions/interactions.svelte'
  let { sessionId }: { sessionId: string } = $props()
  const model = createInteractions(() => sessionId)
</script>

{#if model.interactions.length}
  <section aria-label={$t('interaction.title')} class="max-h-[32dvh] overflow-y-auto">
    {#each model.interactions as interaction (interaction.interaction_id)}
      <Alert.Root class="mb-3">
        <Alert.Title>{interaction.title}</Alert.Title>
        <Alert.Description>
          {#if interaction.description}<p class="whitespace-pre-wrap break-words">{interaction.description}</p>{/if}
          <div class="mt-3 flex flex-wrap gap-2">
            {#each interaction.options as option (option.key)}
              <Button class="h-auto max-w-full whitespace-normal py-1.5 text-left [overflow-wrap:anywhere]" variant={option.intent === 'positive' ? 'default' : 'destructive'} onclick={() => model.respond(interaction, option.key)}>{option.label}</Button>
            {/each}
          </div>
        </Alert.Description>
      </Alert.Root>
    {/each}
  </section>
{/if}
