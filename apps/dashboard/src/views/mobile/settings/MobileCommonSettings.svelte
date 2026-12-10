<script lang="ts">
  import CommonSettings from '$dashboard-mode/SettingsCommonPage.svelte'
  import LanguageSelect from '../../../components/settings/LanguageSelect.svelte'
  import { t } from '$lib/i18n'
  import { themePreference, type ThemePreference } from '$lib/theme'
  import * as ToggleGroup from '$lib/components/ui/toggle-group'
</script>

<div class="mobile-common">
  <CommonSettings showAbout={false}>
    {#snippet appearance()}
      <section class="grid gap-3" aria-label={$t('settings.appearance')}>
        <h2 class="font-semibold">{$t('settings.appearance')}</h2>
        <p>{$t('settings.theme')}</p>
        <ToggleGroup.Root
          type="single"
          variant="outline"
          class="w-full"
          value={$themePreference}
          aria-label={$t('settings.theme')}
          onValueChange={(value) => {
            if (value) themePreference.set(value as ThemePreference)
          }}
        >
          {#each ['system', 'light', 'dark'] as const as theme (theme)}
            <ToggleGroup.Item value={theme} class="flex-auto">{$t(`settings.${theme}`)}</ToggleGroup.Item>
          {/each}
        </ToggleGroup.Root>
        <p>{$t('settings.language')}</p>
        <LanguageSelect triggerClass="w-full" />
      </section>
    {/snippet}
  </CommonSettings>
</div>

<style>
  .mobile-common :global([data-slot='card']) {
    gap: 0.75rem;
    padding-block: 1rem;
  }
  .mobile-common :global(button:not([data-slot='switch'])),
  .mobile-common :global(a) {
    min-height: 44px;
  }
  .mobile-common :global([data-slot='switch']::after) {
    inset-block: 50% auto;
    height: 44px;
    transform: translateY(-50%);
  }
</style>
