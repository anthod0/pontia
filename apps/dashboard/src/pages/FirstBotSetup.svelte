<script lang="ts">
  import { t } from '$lib/i18n'
  import { navigate } from '$lib/navigation'
  import { dashboardPath } from '$lib/dashboardRoutes'
  import type { Bot } from '../api/types'
  import BotSettingsForm from '../components/bots/BotSettingsForm.svelte'
  import PontiaMascot from '../components/chat/PontiaMascot.svelte'
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'

  let { routeScope, onsaved }: { routeScope?: string; onsaved: (bot: Bot) => void } = $props()
</script>

<div class="flex items-center gap-3">
  <PontiaMascot class="size-12 shrink-0" />
  <h1 class="text-xl font-medium leading-snug">{$t('bots.setupFirst')}</h1>
</div>
<p class="text-sm text-muted-foreground">{$t('bots.setupDescription')}</p>
<BotSettingsForm onboarding={isMobileShell() ? 'mobile' : 'desktop'} {onsaved} />
<p class="text-sm text-muted-foreground">
  {$t('bots.workspaceHint')}
  <a class="text-primary underline underline-offset-4" href={routeScope === undefined ? dashboardPath('/chat') : `${routeScope}/chat`}
    onclick={(event) => { event.preventDefault(); void navigate('/chat', undefined, { scope: routeScope }) }}>
    {$t('bots.openWorkspaceSetup')}
  </a>
</p>
