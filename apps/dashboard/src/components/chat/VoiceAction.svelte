<script lang="ts">
  import { t } from '$lib/i18n'
  import { shortcuts } from '$lib/shortcuts/store.svelte'
  import type { VoiceComposer } from '../../features/chat/voiceComposer.svelte'
  import * as PromptInput from '$lib/components/ai-elements/prompt-input'
  import * as Popover from '$lib/components/ui/popover'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import { Button } from '$lib/components/ui/button'
  import LockedMicrophone from './LockedMicrophone.svelte'
  import MicrophoneIcon from 'phosphor-svelte/lib/MicrophoneIcon'
  import MicrophoneSlashIcon from 'phosphor-svelte/lib/MicrophoneSlashIcon'
  import SpinnerGapIcon from 'phosphor-svelte/lib/SpinnerGapIcon'
  import VoiceHoldOverlay from './VoiceHoldOverlay.svelte'
  import XIcon from 'phosphor-svelte/lib/XIcon'
  import PaperPlaneTiltIcon from 'phosphor-svelte/lib/PaperPlaneTiltIcon'
  import StopIcon from 'phosphor-svelte/lib/StopIcon'
  import { cn } from '$lib/utils'

  let { voice, disabled, mobile=false, pill=false }: {
    voice: VoiceComposer
    disabled: boolean
    mobile?: boolean
    pill?: boolean
  } = $props()
  let help = $state(false)
  const finishing = $derived(voice.state === 'finalizing')
  const size = $derived(mobile ? 'mobile-icon size-11' : pill ? 'size-9' : 'size-8')
  const timer = $derived(Math.floor(voice.seconds/60) + ':' + String(voice.seconds%60).padStart(2,'0'))
  let overlay = $state<VoiceHoldOverlay>()

  function down(event: PointerEvent & {currentTarget: HTMLElement}) {
    if (event.button !== 0 || !event.isPrimary || voice.keyboard) return
    event.preventDefault()
    event.currentTarget.setPointerCapture(event.pointerId)
    voice.begin(event.pointerId)
  }

  function move(event: PointerEvent & {currentTarget: HTMLElement}) {
    if (!voice.holding) return
    const top = mobile ? overlay?.top() : event.currentTarget.closest("form")?.getBoundingClientRect().top
    if (top !== undefined) voice.move(event.pointerId, event.clientY, top)
  }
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

{#if voice.state === 'denied' && !voice.locked}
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
  {#if voice.holding}
    {#if mobile}
      <VoiceHoldOverlay bind:this={overlay} {voice} {timer}/>
    {:else}
      <span class={cn('pointer-events-none absolute right-0 bottom-full z-10 mb-2 flex items-center gap-2 rounded-action bg-heading px-2.5 py-1.5 text-xs whitespace-nowrap text-background shadow-md', voice.cancelling && 'bg-destructive text-white')}>
        <span>{$t(voice.cancelling ? 'voice.releaseCancel' : 'voice.releaseStop')}</span>
        <span class="h-3 border-l border-current opacity-25"></span>
        <span class="opacity-70">{$t(voice.keyboard ? 'voice.escCancel' : voice.cancelling ? 'voice.moveBack' : 'voice.moveCancel')}</span>
      </span>
    {/if}
  {/if}
  <PromptInput.Submit type="button" variant="ghost" disabled={finishing || (!voice.pending && disabled)}
    ariaLabel={$t(voice.keyboard ? 'common.cancel' : voice.pending ? 'voice.stop' : voice.locked ? 'voice.setup' : 'voice.start')}
    tooltip={voice.holding ? undefined : voice.hint}
    shortcut={mobile ? undefined : shortcuts.label('toggleVoiceInput')}
    class={cn('relative touch-none select-none shrink-0 rounded-full bg-primary/13 p-0 text-primary transition-[width,background-color] duration-160 hover:bg-primary/22 hover:text-primary disabled:opacity-100 dark:bg-primary/20',
      voice.active && !mobile ? 'h-9 gap-2 pl-3 pr-1.5 tabular-nums' : size,
      voice.cancelling && 'bg-destructive/15! text-destructive!')}
    onpointerdown={down} onpointermove={move}
    onpointerup={event => { move(event); voice.release(event.pointerId) }}
    onpointercancel={event => voice.cancelPointer(event.pointerId)}
    onlostpointercapture={event => voice.cancelPointer(event.pointerId)}
    oncontextmenu={event => event.preventDefault()}
    onmousedown={event => event.preventDefault()}
    onclick={event => { if (event.detail === 0 || voice.keyboard) voice.toggle() }}>
    {#if voice.locked}
      <LockedMicrophone class="size-6!"/>
    {:else if !voice.active}
      <MicrophoneIcon class="size-5"/>
    {:else}
      {#if finishing}
        <SpinnerGapIcon class="size-5 animate-spin"/>
      {:else if !mobile}
        <span class="flex items-center gap-0.5" aria-hidden="true">
          {#each [5,9,12,8,4] as amplitude}
            <span class="w-[3px] rounded-full bg-current transition-[height] duration-75 motion-reduce:h-2!" style:height="{4+voice.level*amplitude}px"></span>
          {/each}
        </span>
      {/if}
      {#if !mobile}
        {finishing ? $t('voice.finishing') : timer}
      {/if}
      {#if !finishing}
        <span class={cn('grid place-items-center rounded-full bg-primary-solid text-primary-foreground motion-reduce:scale-100!', mobile ? 'size-[30px]' : 'size-6', voice.cancelling && 'bg-destructive text-white')}
          style:scale={mobile ? 1+voice.level*.08 : 1}>
          {#if voice.keyboard || voice.cancelling && !mobile}<XIcon class="size-4"/>
          {:else if mobile && voice.holding}<PaperPlaneTiltIcon weight="fill" class="size-3.5"/>
          {:else}<StopIcon weight="fill" class="size-3"/>{/if}
        </span>
      {/if}
    {/if}
  </PromptInput.Submit>
{/if}
