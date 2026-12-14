<script lang="ts">
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import KeyIcon from 'phosphor-svelte/lib/KeyIcon'
  import EyeIcon from 'phosphor-svelte/lib/EyeIcon'
  import EyeSlashIcon from 'phosphor-svelte/lib/EyeSlashIcon'
  import type { Field } from './model'
  let { row, label, clear, onselect }: { row: Field; label?: string; clear: () => void; onselect?: () => void } = $props()
</script>
<div class="flex min-w-0 items-center gap-1">
  {#if row.saved !== undefined && !row.replacing}
    <Button
      variant="ghost"
      class="min-w-0 flex-1 justify-start bg-muted max-md:min-h-11"
      onclick={() => (onselect ? onselect() : (row.replacing = true))}
    >
      <KeyIcon class="text-primary" /><span class="truncate">{row.saved ? '••••••••' : $t('mcp.unset')}</span>
    </Button>
    <Button variant="ghost" size="xs" onclick={() => (row.replacing = true)}>{$t('mcp.replace')}</Button>
    {#if !onselect}<Button variant="ghost" size="xs" onclick={clear}>{$t('mcp.clear')}</Button>{/if}
  {:else}
    <div class="relative min-w-0 flex-1">
      <Input
        aria-label={label ?? $t('mcp.value')}
        type={row.secret && !row.visible ? 'password' : 'text'}
        autocomplete="off"
        class={row.secret ? 'pr-8' : 'font-mono'}
        required={!label && row.secret && !row.replacing}
        bind:value={row.value}
        placeholder={row.secret ? $t(row.replacing ? 'mcp.newValue' : 'mcp.paste') : ''}
      />
      {#if row.secret}
        <Button
          class="absolute top-1/2 right-0 -translate-y-1/2"
          size="icon-sm"
          variant="ghost"
          aria-label={$t(row.visible ? 'mcp.hide' : 'mcp.show')}
          onclick={() => (row.visible = !row.visible)}
        >
          {#if row.visible}<EyeSlashIcon />{:else}<EyeIcon />{/if}
        </Button>
      {/if}
    </div>
    {#if row.replacing}<Button
        variant="ghost"
        size="xs"
        onclick={() => Object.assign(row, { value: '', visible: false, replacing: false })}
      >
        {$t('mcp.undo')}
      </Button>{/if}
  {/if}
</div>
