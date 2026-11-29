<script lang="ts" module>
  import { t } from '$lib/i18n';
  import type { ButtonProps } from '$lib/components/ui/button/index.js'
  import ArrowUpIcon from 'phosphor-svelte/lib/ArrowUpIcon'
  export interface PromptInputSubmitProps extends ButtonProps {
    busy?: boolean
    label?: string
    ariaLabel?: string
    icon?: typeof ArrowUpIcon
    iconWeight?: 'fill'
    labelClass?: string
    pill?: boolean
    tooltip?: string
    shortcut?: string
    secondaryTooltip?: string
    secondaryShortcut?: string
    tooltipSide?: 'top' | 'left'
  }
</script>

<script lang="ts">
  import { Button } from '$lib/components/ui/button/index.js'
  import { cn } from '$lib/utils.js'
  import * as Tooltip from '$lib/components/ui/tooltip/index.js'
  import { Kbd } from '$lib/components/ui/kbd/index.js'
  import SpinnerGapIcon from 'phosphor-svelte/lib/SpinnerGapIcon'

  let {
    children,
    class: className,
    variant = 'default',
    disabled = false,
    busy = false,
    label = $t('common.send'),
    ariaLabel = label,
    icon: Icon = ArrowUpIcon,
    iconWeight,
    labelClass,
    pill = false,
    tooltip,
    shortcut,
    secondaryTooltip,
    secondaryShortcut,
    tooltipSide = 'top',
    ...restProps
  }: PromptInputSubmitProps = $props()
</script>

{#snippet button()}
  <Button
    type="submit"
    class={cn(
      pill
        ? 'h-9 min-w-20 justify-end gap-1.5 rounded-full pl-3.5 pr-2.5 text-sm font-semibold [interpolate-size:allow-keywords] transition-[width,background-color,color,border-color] [transition-duration:160ms] ease-out motion-reduce:transition-none max-sm:w-9 max-sm:min-w-9 max-sm:justify-center max-sm:px-0'
        : 'h-8 gap-1.5 px-4 text-xs font-semibold',
      busy && variant === 'default' && 'disabled:bg-primary-solid disabled:text-primary-foreground disabled:opacity-100',
      busy && variant === 'outline' && 'disabled:border-border disabled:bg-background disabled:text-foreground disabled:opacity-100',
      busy && variant === 'destructive' && 'disabled:bg-destructive/10 disabled:text-destructive disabled:opacity-100',
      className,
    )}
    {variant}
    disabled={disabled || busy}
    aria-disabled={disabled || busy}
    aria-busy={busy}
    aria-label={ariaLabel}
    {...restProps}
  >
    {#if children}
      {@render children()}
    {:else}
      {#key label}
        <span class={cn(pill && 'animate-in fade-in [animation-duration:120ms] motion-reduce:animate-none', labelClass)}>{label}</span>
      {/key}
      {#if busy}
        <SpinnerGapIcon class={pill ? 'size-4 animate-spin' : 'size-3.5 animate-spin'} weight="bold" aria-hidden="true" />
      {:else}
        <Icon class={pill ? 'size-4' : 'size-3.5'} weight={iconWeight} aria-hidden="true" />
      {/if}
    {/if}
  </Button>
{/snippet}

<Tooltip.Provider>
  <Tooltip.Root>
    <Tooltip.Trigger>
      {#snippet child({ props })}
        <span {...props} class="inline-flex">{@render button()}</span>
      {/snippet}
    </Tooltip.Trigger>
    {#if tooltip}
      <Tooltip.Content side={tooltipSide}>
        <span>{tooltip}</span>
        {#if shortcut}<Kbd>{shortcut}</Kbd>{/if}
        {#if secondaryTooltip}
          <span aria-hidden="true">·</span>
          <span>{secondaryTooltip}</span>
          {#if secondaryShortcut}<Kbd>{secondaryShortcut}</Kbd>{/if}
        {/if}
      </Tooltip.Content>
    {/if}
  </Tooltip.Root>
</Tooltip.Provider>
