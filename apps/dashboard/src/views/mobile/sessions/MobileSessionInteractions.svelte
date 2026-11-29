<script lang="ts">
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button/index.js'
  import * as Alert from '$lib/components/ui/alert/index.js'
  import { createInteractions } from '../../../features/sessions/interactions.svelte'
  let { sessionId }: { sessionId: string } = $props()
  const model = createInteractions(() => sessionId)
</script>

{#if model.interactions.length}
  <section aria-label={$t('interaction.title')} class="mx-auto w-full max-w-[760px] max-h-[32dvh] overflow-auto">
    {#if model.error}<p role="alert" class="text-13 text-destructive">{model.error}</p>{/if}
    {#each model.interactions as interaction (interaction.interaction_id)}
      <Alert.Root class="mb-1">
        <Alert.Title>{interaction.title}</Alert.Title>
        <Alert.Description>
          {#if interaction.description}<p class="whitespace-pre-wrap break-words">
              {interaction.description}
            </p>{/if}
          <div class="mt-3 flex flex-col gap-2">
            {#each interaction.options as option, index (option.key)}
              <Button
                class="min-h-11 justify-start max-w-full whitespace-normal py-1.5 text-left [overflow-wrap:anywhere]"
                variant={option.intent === 'positive' ? 'default' : 'destructive'}
                onclick={() => model.respond(interaction, option.key)}>{index + 1}. {option.label}</Button
              >
            {/each}
          </div>
        </Alert.Description>
      </Alert.Root>
    {/each}
  </section>
{/if}
