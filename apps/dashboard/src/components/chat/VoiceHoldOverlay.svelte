<script lang="ts">
  import { Portal } from '$lib/components/ui/dialog'
  import ArrowUpIcon from 'phosphor-svelte/lib/ArrowUpIcon'
  import XIcon from 'phosphor-svelte/lib/XIcon'
  import PaperPlaneTiltIcon from 'phosphor-svelte/lib/PaperPlaneTiltIcon'
  import { t } from '$lib/i18n'
  import type { VoiceComposer } from '../../features/chat/voiceComposer.svelte'

  let { voice, timer }: { voice: VoiceComposer; timer: string } = $props()
  let arc: HTMLDivElement
  export function top() { return arc.getBoundingClientRect().top }
</script>

<Portal>
  <div class="hold fixed inset-0 z-[100] touch-none overflow-hidden select-none" class:cancel={voice.cancelling} role="status">
    <div class="absolute inset-x-0 top-[39%] flex flex-col items-center gap-2">
      <div class="flex items-center gap-2 font-mono text-xs">
        <span class="dot size-2 rounded-full"></span>{timer}
      </div>
      <div class="bubble relative flex flex-col items-center justify-center gap-2.5 rounded-composer bg-primary-solid text-primary-foreground">
        <div class="flex h-[38px] items-center gap-[3px]" aria-hidden="true">
          {#each Array(29) as _, i}
            <i class="w-[3px] rounded-full bg-current transition-[height] duration-100 motion-reduce:transition-none"
              style:height="{4 + Math.sin((i+1)*Math.PI/30)*(voice.cancelling ? 3 : voice.level*(24+10*Math.sin(i*5+voice.level*7)))}px"></i>
          {/each}
        </div>
        {#if !voice.cancelling}
          <div class="live flex h-5 w-full justify-end overflow-hidden text-sm whitespace-nowrap opacity-80">{voice.preview?.committed}{voice.preview?.partial}</div>
        {/if}
      </div>
    </div>
    <div class="target absolute inset-x-0 flex flex-col items-center gap-2.5">
      <div class="disc grid size-16 place-items-center rounded-full"><XIcon class="size-6"/></div>
      <div class="flex items-center gap-1 text-[13px]">
        {#if voice.cancelling}{$t('voice.releaseCancel')}{:else}<ArrowUpIcon class="size-3.5"/>{$t('voice.slideCancel')}{/if}
      </div>
    </div>
    <div class="arc" bind:this={arc}></div>
    <div class="label absolute inset-x-0 flex items-center justify-center gap-2">
      {#if voice.cancelling}{$t('voice.slideBack')}{:else}<PaperPlaneTiltIcon weight="fill" class="size-[18px] text-primary-solid"/>{$t('voice.releaseSend')}{/if}
    </div>
  </div>
</Portal>

<style>
  .hold {
    --height: clamp(88px, 16.6dvh, 160px);
    --ink: white;
    --target: rgb(255 255 255 / 14%);
    --release: var(--card);
    --release-text: var(--heading);
    --red: #cc241d;
    color: rgb(255 255 255 / 64%);
    background: rgb(40 40 40 / 56%);
    backdrop-filter: blur(6px) saturate(.85);
  }
  :global(.dark) .hold {
    --ink: #fbf1c7;
    --target: rgb(251 241 199 / 13%);
    --release: #ebdbb2;
    --release-text: #282828;
    color: rgb(251 241 199 / 58%);
    background: rgb(0 0 0 / 52%);
  }
  .dot { background: var(--primary); box-shadow: 0 0 0 3px var(--target); }
  .bubble {
    width: min(236px, 90vw);
    min-height: 96px;
    padding: 18px 20px 14px;
    box-shadow: 0 10px 30px rgb(0 0 0 / 28%), inset 0 1px 0 rgb(255 255 255 / 12%);
    transition: width .22s cubic-bezier(.2,.8,.2,1), min-height .22s, background-color .16s;
  }
  .bubble::after {
    content: '';
    position: absolute;
    bottom: -7px;
    width: 16px;
    height: 16px;
    background: inherit;
    transform: rotate(45deg);
  }
  .live { mask-image: linear-gradient(90deg, transparent, black 32px) }
  .target { bottom: calc(var(--height) + 5dvh) }
  .disc, .arc {
    background: var(--target);
    border: 1px solid var(--target);
    color: var(--ink);
    transition: transform .16s, background-color .16s, box-shadow .16s;
  }
  .arc {
    position: absolute;
    top: calc(100% - var(--height));
    left: 50%;
    transform: translateX(-50%);
    width: 220%;
    height: 860px;
    border-radius: 50%;
    outline: 1px solid var(--target);
    outline-offset: 13px;
  }
  .label { bottom: calc(var(--height) * .5); font-size: 14px }
  .hold:not(.cancel) .arc {
    background: var(--release);
    outline-color: color-mix(in srgb, var(--primary) 55%, transparent);
    box-shadow: 0 -10px 40px rgb(0 0 0 / 18%);
  }
  .hold:not(.cancel) .label { color: var(--release-text); font-size: 16px; font-weight: 600 }
  .cancel .dot { background: #fb4934 }
  .cancel .bubble, .cancel .disc { background: var(--red); color: var(--ink) }
  .cancel .bubble { width: 140px; min-height: 84px }
  .cancel i { opacity: .6 }
  .cancel i:nth-child(-n+9), .cancel i:nth-last-child(-n+9) { display: none }
  .cancel .target { color: var(--ink); gap: 16px }
  .cancel .disc {
    transform: scale(1.18);
    box-shadow: 0 0 0 10px rgb(204 36 29 / 18%), 0 10px 28px rgb(204 36 29 / 35%);
  }
  @media (max-height: 640px) {
    .hold > div:first-child { top: max(4px, calc(100% - var(--height) - 280px)) }
  }
  @media (max-height: 380px) {
    .hold > div:first-child { left: 0; right: 40%; scale: .8 }
    .target { left: 60%; bottom: 45% }
  }
  @media (prefers-reduced-motion: reduce) {
    .bubble, .disc, .arc { transition: none }
  }
</style>
