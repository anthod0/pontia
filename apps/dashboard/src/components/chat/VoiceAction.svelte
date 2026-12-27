<script lang="ts">
  import { t } from '$lib/i18n'
  import { shortcuts } from '$lib/shortcuts/store.svelte'
  import { listVoiceModels } from '$lib/voice'
  import { voiceActivity } from '$lib/voice/models.svelte'
  import type { VoiceComposer } from '../../features/chat/voiceComposer.svelte'
  import * as PromptInput from '$lib/components/ai-elements/prompt-input'
  import * as Popover from '$lib/components/ui/popover'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import { Button } from '$lib/components/ui/button'
  import MicrophoneIcon from 'phosphor-svelte/lib/MicrophoneIcon'
  import MicrophoneSlashIcon from 'phosphor-svelte/lib/MicrophoneSlashIcon'
  import SpinnerGapIcon from 'phosphor-svelte/lib/SpinnerGapIcon'
  import StopIcon from 'phosphor-svelte/lib/StopIcon'
  import { cn } from '$lib/utils'

  let { voice, disabled, mobile=false, pill=false }: {
    voice: VoiceComposer
    disabled: boolean
    mobile?: boolean
    pill?: boolean
  } = $props()
  let first = $state(false)
  let help = $state(false)
  const finishing = $derived(voice.state === 'finalizing')
  const progress = $derived(voice.progress)
  const ratio = $derived(progress ? (voice.switching ? progress.packLoaded/progress.packBytes : progress.loaded/progress.total) : 0)
  const size = $derived(mobile ? 'mobile-icon size-11' : pill ? 'size-9' : 'size-8')
  const timer = $derived(Math.floor(voice.seconds/60) + ':' + String(voice.seconds%60).padStart(2,'0'))

  $effect(() => {
    if (mobile || voice.pending) return
    void voiceActivity.revision
    let current = true
    void listVoiceModels().then(models => { if (current) first = !models.totalBytes }, () => {})
    return () => { current = false }
  })
</script>

{#snippet denied()}
  <Button type="button" variant="ghost" size="icon-sm" class={cn(size,'rounded-full text-muted-foreground')} {disabled} aria-label={$t('voice.deniedTitle')} onclick={() => help = true}>
    <MicrophoneSlashIcon class="size-5"/>
  </Button>
{/snippet}
{#snippet recovery()}
  <div class="mt-3 flex justify-end gap-2">
    <Button variant="ghost" onclick={() => help = false}>{$t('common.close')}</Button>
    <Button onclick={() => { help = false; voice.toggle() }}>{$t('common.retry')}</Button>
  </div>
{/snippet}

{#if voice.state === 'denied'}
  {#if mobile}
    {@render denied()}
    <Sheet.Root bind:open={help}>
      <BottomSheet dismiss={() => help = false}>
        <Sheet.Title>{$t('voice.deniedTitle')}</Sheet.Title>
        <Sheet.Description>{$t('voice.deniedBodyMobile')}</Sheet.Description>
        {@render recovery()}
      </BottomSheet>
    </Sheet.Root>
  {:else}
    <Popover.Root bind:open={help}>
      <Popover.Trigger class={cn(size,'grid place-items-center rounded-full text-muted-foreground')} {disabled} aria-label={$t('voice.deniedTitle')}><MicrophoneSlashIcon class="size-5"/></Popover.Trigger>
      <Popover.Content side="top">
        <Popover.Title>{$t('voice.deniedTitle')}</Popover.Title>
        <Popover.Description>{$t('voice.deniedBody')}</Popover.Description>
        {@render recovery()}
      </Popover.Content>
    </Popover.Root>
  {/if}
{:else}
  <PromptInput.Submit type="button" variant="ghost" disabled={finishing || (!voice.pending && disabled)}
    ariaLabel={$t(voice.pending ? 'voice.stop' : 'voice.start')}
    tooltip={voice.hint}
    shortcut={mobile ? undefined : shortcuts.label('toggleVoiceInput')}
    secondaryTooltip={first && !voice.pending ? $t('voice.firstDownload',{size:'42 MB'}) : undefined}
    class={cn('relative shrink-0 rounded-full bg-primary/13 p-0 text-primary transition-[width,background-color] duration-160 hover:bg-primary/22 hover:text-primary disabled:opacity-100 dark:bg-primary/20',
      voice.active && !mobile ? 'h-9 gap-2 pl-3 pr-1.5 tabular-nums' : size)}
    onmousedown={event => event.preventDefault()} onclick={voice.toggle}>
    {#if !voice.pending}
      <MicrophoneIcon class="size-5"/>
    {:else if voice.state === 'requesting'}
      <SpinnerGapIcon class="size-5 animate-spin"/>
    {:else}
      {#if progress || voice.switching || voice.state === 'preparing'}
        <svg viewBox="0 0 24 24" class={mobile ? 'absolute size-10! -rotate-90' : 'size-4 -rotate-90'} fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
          <circle cx="12" cy="12" r="10" opacity=".2"/>
          <circle cx="12" cy="12" r="10" pathLength="100" stroke-dasharray="{ratio*100} 100"/>
        </svg>
      {:else if finishing}
        <SpinnerGapIcon class="size-5 animate-spin"/>
      {:else if !mobile}
        <span class="flex items-center gap-0.5" aria-hidden="true">
          {#each [5,9,12,8,4] as amplitude}
            <span class="w-[3px] rounded-full bg-current transition-[height] duration-75 motion-reduce:h-2!" style:height="{4+voice.level*amplitude}px"></span>
          {/each}
        </span>
      {/if}
      {#if !mobile}
        {finishing ? $t('voice.finishing') : voice.state === 'preparing' ? $t('voice.preparing') : timer}
      {/if}
      {#if !finishing}
        <span class={cn('grid place-items-center rounded-full bg-primary-solid text-primary-foreground motion-reduce:scale-100!', mobile ? 'size-[30px]' : 'size-6')}
          style:scale={mobile && voice.state==='listening' ? 1+voice.level*.08 : 1}>
          <StopIcon weight="fill" class="size-3"/>
        </span>
      {/if}
    {/if}
  </PromptInput.Submit>
{/if}
