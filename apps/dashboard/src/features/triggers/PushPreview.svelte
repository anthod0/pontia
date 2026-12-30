<script lang="ts">
  import { t, currentLocale } from '$lib/i18n'
  import { date, missingSigningSecret } from './model'
  import type { Trigger, TriggerInput } from '../../api/triggers'
  import { sourceFor } from './catalog'
  let {
    row,
    draft,
    name,
    target,
    summary,
  }: { row?: Trigger; draft: TriggerInput; name: string; target: string; summary?: string } = $props()
  const source = $derived(sourceFor(draft.source_kind, $t))
  const received = $derived(row?.webhook ? row.webhook.last_received_at : row?.last_triggered_at)
</script>

<div class="grid gap-2">
  <h2 class="font-semibold">{$t('trigger.status')}</h2>
  <p class="text-muted-foreground">
    {missingSigningSecret(draft)
      ? $t(draft.source_kind === 'webhook' && draft.source_config.auth.mode === 'header_token' ? 'hook.tokenPending' : 'hook.pending')
      : received
      ? $t(row?.webhook ? 'hook.received' : 'trigger.last') + ' · ' + date(received, $currentLocale)
      : row
        ? $t('trigger.waiting')
        : $t('trigger.afterCreate')}
  </p>
  <h3 class="mt-2 font-medium">{$t('trigger.sample')}</h3>
  <div class="space-y-1 border-l-2 pl-3">
    <div class="text-xs text-muted-foreground">{source.title} → {target || '—'}</div>
    <strong>{name}</strong>
    <p>{summary ?? source.hint}</p>
    <p class="whitespace-pre-wrap">{draft.action_config.note}</p>
  </div>
  <small class="text-muted-foreground">{$t('trigger.sampleHint')}</small>
</div>
