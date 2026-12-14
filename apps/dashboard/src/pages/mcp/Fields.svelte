<script lang="ts">
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import ResponsiveSelect from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import KeyIcon from 'phosphor-svelte/lib/KeyIcon'
  import TextAaIcon from 'phosphor-svelte/lib/TextAaIcon'
  import EyeIcon from 'phosphor-svelte/lib/EyeIcon'
  import EyeSlashIcon from 'phosphor-svelte/lib/EyeSlashIcon'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import XIcon from 'phosphor-svelte/lib/XIcon'
  import { field, type Field } from './model'

  let { rows, stdio, mobile }: { rows: Field[]; stdio: boolean; mobile: boolean } = $props()
  let target = $state<Field>()
  const columns = 'grid items-center gap-2 md:grid-cols-[minmax(120px,30%)_minmax(0,1fr)_112px_28px]'
  function remove(row: Field) {
    rows.splice(rows.indexOf(row), 1)
    target = undefined
  }
  function changeType(row: Field, secret: boolean) {
    Object.assign(row, field(row.name), { secret, value: secret ? row.value : '' })
  }
</script>

{#snippet kind(secret: boolean)}
  <span class="flex items-center gap-1.5">
    {#if secret}<KeyIcon class="text-primary" />{:else}<TextAaIcon />{/if}
    {$t(secret ? 'mcp.secret' : 'mcp.plain')}
  </span>
{/snippet}
<section class="space-y-2">
  <h3 class="text-sm font-semibold">{$t(stdio ? 'mcp.env' : 'mcp.headers')}</h3>
  <p class="text-xs text-muted-foreground">{$t('mcp.secretHint')}</p>
  {#if rows.length}
    <div class="{columns} text-xs text-muted-foreground max-md:hidden">
      <span>{$t('profiles.name')}</span><span>{$t('mcp.value')}</span><span>{$t('mcp.type')}</span>
    </div>
  {/if}
  {#each rows as row (row)}
    <div class="{columns} max-md:grid-cols-[minmax(0,1fr)_112px] max-md:rounded-item max-md:border max-md:p-2">
      <Input
        class="font-mono max-md:col-span-2 max-md:col-start-1 max-md:row-start-1 max-md:w-[calc(100%-2.5rem)]"
        aria-label={$t('profiles.name')}
        bind:value={row.name}
        readonly={row.saved !== undefined}
        required
        pattern=".*\S.*"
      />
      <div class="flex min-w-0 items-center gap-1">
        {#if row.saved !== undefined && !row.replacing}
          <Button
            variant="ghost"
            class="min-w-0 flex-1 justify-start bg-muted max-md:min-h-11"
            onclick={() => (mobile ? (target = row) : (row.replacing = true))}
          >
            <KeyIcon class="text-primary" /><span class="truncate">{row.saved ? '••••••••' : $t('mcp.unset')}</span>
          </Button>
          <Button variant="ghost" size="xs" onclick={() => (row.replacing = true)}>{$t('mcp.replace')}</Button>
          {#if !mobile}<Button variant="ghost" size="xs" onclick={() => remove(row)}>{$t('mcp.clear')}</Button>{/if}
        {:else}
          <div class="relative min-w-0 flex-1">
            <Input
              aria-label={$t('mcp.value')}
              type={row.secret && !row.visible ? 'password' : 'text'}
              autocomplete="off"
              class={row.secret ? 'pr-8' : 'font-mono'}
              required={row.secret && !row.replacing}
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
      <ResponsiveSelect
        options={[false, true]}
        value={String(row.secret)}
        label={$t('mcp.type')}
        keyOf={String}
        labelOf={(secret) => $t(secret ? 'mcp.secret' : 'mcp.plain')}
        onValueChange={(v) => changeType(row, v === 'true')}
        triggerClass="w-full"
      >
        {#snippet trigger()}{@render kind(row.secret)}{/snippet}
        {#snippet option(secret)}{@render kind(secret)}{/snippet}
      </ResponsiveSelect>
      <Button
        class="justify-self-end text-muted-foreground max-md:col-start-2 max-md:row-start-1"
        variant="ghost"
        size="icon-sm"
        aria-label={$t('common.remove')}
        onclick={() => remove(row)}
      >
        <XIcon />
      </Button>
    </div>
  {/each}
  <Button size="sm" variant="ghost" onclick={() => rows.push(field())}>
    <PlusIcon />{$t(stdio ? 'mcp.addEnv' : 'mcp.addHeader')}
  </Button>
</section>
<Sheet.Root
  open={!!target}
  onOpenChange={(open) => {
    if (!open) target = undefined
  }}
>
  <BottomSheet dismiss={() => (target = undefined)}>
    <Sheet.Title>{target?.name}</Sheet.Title>
    <Button
      class="mt-4 h-11"
      onclick={() => {
        if (target) target.replacing = true
        target = undefined
      }}
    >
      {$t('mcp.replace')}
    </Button>
    <Button class="h-11" variant="ghost" onclick={() => target && remove(target)}>{$t('mcp.clear')}</Button>
  </BottomSheet>
</Sheet.Root>
