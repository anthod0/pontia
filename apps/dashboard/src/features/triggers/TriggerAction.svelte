<script lang="ts">
  import { Input } from '$lib/components/ui/input'
  import { Textarea } from '$lib/components/ui/textarea'
  import { t } from '$lib/i18n'
  import type { TriggerInput } from '../../api/triggers'
  let {
    draft = $bindable(),
    custom = $bindable(),
    name,
    nameHint,
    example,
  }: { draft: TriggerInput; custom: boolean; name: string; nameHint?: string; example?: string } = $props()
</script>

<div class="grid gap-1.5">
  <label class="font-medium text-heading" for="trigger-name">{$t('trigger.name')}</label><Input
    id="trigger-name"
    required
    maxlength={120}
    value={name}
    oninput={(e) => {
      custom = true
      draft.name = e.currentTarget.value
    }}
  />
  {#if nameHint}<small class="text-muted-foreground">
      {nameHint}
    </small>{/if}
</div>
<div class="grid gap-1.5">
  <label class="font-medium text-heading" for="trigger-note">
    {$t('trigger.note')}
    <small class="font-normal text-muted-foreground">{$t('trigger.optional')}</small>
  </label><Textarea
    id="trigger-note"
    maxlength={1000}
    placeholder={example ?? ''}
    value={draft.action_config.note ?? ''}
    oninput={(e) => (draft.action_config.note = e.currentTarget.value || null)}
  />
  <small class="text-muted-foreground">{$t('trigger.noteHint')}</small>
</div>
