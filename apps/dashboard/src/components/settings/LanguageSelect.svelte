<script lang="ts">
  import ResponsiveSelect from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import { t, languages, languagePreference, type LanguagePreference } from '$lib/i18n'

  let { triggerClass }: { triggerClass: string } = $props()
  const languageOptions = $derived([
    { value: 'system', label: $t('settings.browserLanguage') },
    ...languages,
  ])
</script>

<ResponsiveSelect value={$languagePreference} onValueChange={(value) => languagePreference.set(value as LanguagePreference)}
  label={$t('settings.language')} {triggerClass}
  options={languageOptions} keyOf={language => language.value} labelOf={language => language.label}>
  {#snippet trigger()}
    {languageOptions.find((language) => language.value === $languagePreference)?.label}
  {/snippet}
  {#snippet option(language)}{language.label}{/snippet}
</ResponsiveSelect>
