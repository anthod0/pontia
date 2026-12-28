<script lang="ts">
  import { Button } from '$lib/components/ui/button/index.js'
  import { t } from '$lib/i18n'
  import { registry, shortcutActionLabel, shortcutIds } from '$lib/shortcuts/registry'
  import { shortcuts } from '$lib/shortcuts/store.svelte'
  import ShortcutRecorder from './ShortcutRecorder.svelte'
</script>

<ShortcutRecorder>
  {#snippet children(controls, feedback, resetAll)}
    <section aria-label={$t('settings.shortcuts')} class="mx-auto max-w-4xl space-y-5">
      <header class="flex justify-end">
        <Button variant="outline" size="sm" disabled={!shortcutIds.some(id => shortcuts.changed(id))}
          onclick={resetAll}>{$t('shortcuts.resetAll')}</Button>
      </header>
      <div class="divide-y divide-foreground/6 dark:divide-foreground/7">
        {#each shortcutIds as id (id)}
          {@const action = registry[id]}
          {@const label = shortcutActionLabel(id, $t)}
          <div class="min-h-14 py-2.5">
            <div class="flex items-center justify-between gap-4">
              <div>
                <div class="text-sm font-medium">{label}</div>
                <div class="text-xs text-muted-foreground">{$t(`shortcuts.scope.${action.scope}`)}</div>
              </div>
              {@render controls(id)}
            </div>
            {@render feedback(id)}
          </div>
        {/each}
      </div>
    </section>
  {/snippet}
</ShortcutRecorder>
