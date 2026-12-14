<script lang="ts">
  import { untrack } from 'svelte'
  import { t } from '$lib/i18n'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import { Badge } from '$lib/components/ui/badge'
  import { Checkbox } from '$lib/components/ui/checkbox'
  import * as ToggleGroup from '$lib/components/ui/toggle-group'
  import ResponsiveMultiSelect from '$lib/components/ui/overlay/ResponsiveMultiSelect.svelte'
  import ClientIcon from '../../components/chat/ClientIcon.svelte'
  import CaretLeftIcon from 'phosphor-svelte/lib/CaretLeftIcon'
  import FolderIcon from 'phosphor-svelte/lib/FolderIcon'
  import GlobeIcon from 'phosphor-svelte/lib/GlobeIcon'
  import TerminalIcon from 'phosphor-svelte/lib/TerminalIcon'
  import BroadcastIcon from 'phosphor-svelte/lib/BroadcastIcon'
  import TrashIcon from 'phosphor-svelte/lib/TrashIcon'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import XIcon from 'phosphor-svelte/lib/XIcon'
  import type { McpServerInput, McpServerView, WorkspaceView } from '../../api/types'
  import { clients, draft, excluded, input, validUrl } from './model'
  import Fields from './Fields.svelte'

  let {
    server,
    workspaces,
    mobile,
    busy,
    error,
    save,
    cancel,
    remove
  }: {
    server?: McpServerView
    workspaces: WorkspaceView[]
    mobile: boolean
    busy: boolean
    error: string
    save: (body: McpServerInput) => void
    cancel: () => void
    remove: () => void
  } = $props()
  const form = $state(draft(untrack(() => server)))
  const stdio = $derived(form.transport === 'stdio')
  const options = $derived(
    workspaces.map((w) => ({
      id: w.workspace_id,
      label: w.name ?? w.display_path,
      detail: mobile ? undefined : w.canonical_path,
      mono: true
    }))
  )
  const clientOptions = $derived(clients.map((c) => ({ ...c, detail: c.id === 'acp' ? $t('mcp.acp') : undefined })))
  const omitted = $derived(excluded(form.clients ?? []))
  const names = $derived((stdio ? form.env : form.headers).map((row) => row.name))
  const invalid = $derived(form.workspace_ids?.length === 0 || form.clients?.length === 0)
  const problem = $derived(
    !stdio && form.url && !validUrl(form.url)
      ? $t('mcp.invalidUrl')
      : new Set(names).size !== names.length
        ? $t('mcp.duplicate')
        : ''
  )
  const hint = 'text-xs font-normal text-muted-foreground'
  const label = 'grid gap-1.5 text-sm font-medium'
</script>

<form
  class="mx-auto w-full max-w-[784px] space-y-5 text-sm [&_input]:max-md:min-h-11"
  onsubmit={(event) => {
    event.preventDefault()
    if (!invalid && !problem && !busy) save(input(form))
  }}
>
  {#if !mobile}
    <div>
      <Button variant="ghost" size="sm" class="-ml-2 text-muted-foreground" disabled={busy} onclick={cancel}>
        <CaretLeftIcon />{$t('mcp.title')}
      </Button>
      <h2 class="mt-2 text-xl font-semibold wrap-anywhere">
        {server ? $t('mcp.edit', { name: server.name }) : $t('mcp.add')}
      </h2>
    </div>
  {/if}
  <label class={label}>
    {$t('profiles.name')}
    <Input class="font-mono" required pattern=".*\S.*" bind:value={form.name} />
    <span class={hint}>{$t('mcp.nameHint')}</span>
  </label>
  <div class={label}>
    {$t('mcp.transport')}
    <ToggleGroup.Root
      type="single"
      variant="outline"
      size="sm"
      aria-label={$t('mcp.transport')}
      class="max-md:w-full"
      bind:value={
        () => form.transport,
        (v) => {
          if (v === 'stdio' || v === 'http' || v === 'sse') form.transport = v
        }
      }
    >
      <ToggleGroup.Item value="stdio" class="max-md:h-11 max-md:flex-1"><TerminalIcon />stdio</ToggleGroup.Item>
      <ToggleGroup.Item value="http" class="max-md:h-11 max-md:flex-1"><GlobeIcon />HTTP</ToggleGroup.Item>
      <ToggleGroup.Item value="sse" class="max-md:h-11 max-md:flex-1"><BroadcastIcon />SSE</ToggleGroup.Item>
    </ToggleGroup.Root>
    <p class={hint}>{$t(`mcp.${form.transport}`)}</p>
  </div>
  {#if stdio}
    <label class={label}>
      {$t('mcp.command')}<Input class="font-mono" required pattern=".*\S.*" bind:value={form.command} />
    </label>
    <div class={label}>
      {$t('mcp.args')}
      {#each form.args as arg, i (arg)}
        <div class="flex items-center gap-2">
          <Input class="font-mono" aria-label={$t('mcp.args')} bind:value={arg.value} />
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label={$t('common.remove')}
            onclick={() => form.args.splice(i, 1)}
          >
            <XIcon />
          </Button>
        </div>
      {/each}
      <Button class="justify-self-start" variant="ghost" size="sm" onclick={() => form.args.push({ value: '' })}>
        <PlusIcon />{$t('mcp.addArg')}
      </Button>
    </div>
  {:else}
    <label class={label}>URL<Input type="url" class="font-mono" required bind:value={form.url} /></label>
  {/if}
  <hr />
  <Fields rows={stdio ? form.env : form.headers} {stdio} {mobile} />
  <hr />
  <section>
    <h3 class="font-semibold">{$t('mcp.scope')}</h3>
    <p class="mt-1 mb-4 {hint}">{$t('mcp.scopeHint')}</p>
    <div class="grid gap-5 md:grid-cols-2">
      <ResponsiveMultiSelect
        label={$t('mcp.workspaces')}
        hint={$t('mcp.workspaceHint')}
        all={$t('mcp.allWorkspaces')}
        future={$t('mcp.futureWorkspaces')}
        {options}
        bind:value={form.workspace_ids}
      >
        {#snippet icon()}<FolderIcon class="size-4 shrink-0" />{/snippet}
        {#snippet summary()}
          {#if !form.workspace_ids}{$t('mcp.allWorkspaces')}
          {:else if !form.workspace_ids.length}{$t('mcp.noWorkspaces')}
          {:else}<span class="text-muted-foreground">
              {$t('mcp.selected', { count: form.workspace_ids.length })}
            </span>{form.workspace_ids
              .map((id) => options.find((o) => o.id === id)?.label ?? id)
              .join($t('mcp.join'))}{/if}
        {/snippet}
      </ResponsiveMultiSelect>
      <ResponsiveMultiSelect
        label={$t('mcp.clients')}
        hint={$t('mcp.clientHint')}
        all={$t('mcp.allClients')}
        future={$t('mcp.futureClients')}
        options={clientOptions}
        bind:value={form.clients}
      >
        {#snippet icon(id)}<ClientIcon clientType={id} />{/snippet}
        {#snippet summary()}
          {#if !form.clients}{$t('mcp.allClients')}
          {:else if !form.clients.length}{$t('mcp.noClients')}
          {:else}{clients
              .filter((c) => form.clients?.includes(c.id))
              .map((c) => c.label)
              .join($t('mcp.join'))}
            {#if omitted.length === 1}<span class="text-muted-foreground">
                ({$t('mcp.except', { names: omitted[0].label })})
              </span>{/if}
          {/if}
        {/snippet}
        {#snippet footer()}
          <hr class="my-1" />
          <div class="flex items-center gap-2.5 px-2 py-2 text-muted-foreground">
            <Checkbox disabled aria-label="OpenCode" /><ClientIcon clientType="opencode" />
            <span class="flex-1">OpenCode<small class="block text-xs">{$t('mcp.unsupportedHint')}</small></span>
            <Badge variant="secondary">{$t('mcp.unsupported')}</Badge>
          </div>
        {/snippet}
      </ResponsiveMultiSelect>
    </div>
  </section>
  <hr />
  {#if server && mobile}{@render deleteButton()}{/if}
  <div class="max-md:sticky max-md:-bottom-4 max-md:z-10 max-md:bg-surface max-md:pt-3 max-md:pb-4">
    {#if problem || error}<p role="alert" class="mb-3 text-destructive">{problem || error}</p>{/if}
    <div class="flex items-center gap-2">
      {#if !mobile}
        {#if server}{@render deleteButton()}{/if}
        <span class="ml-auto {hint}">{$t('mcp.effective')}</span>
        <Button variant="outline" disabled={busy} onclick={cancel}>{$t('common.cancel')}</Button>
      {/if}
      <Button type="submit" class="max-md:h-11 max-md:w-full" disabled={busy || invalid || !!problem}>
        {$t('common.save')}
      </Button>
    </div>
  </div>
</form>
{#snippet deleteButton()}
  <Button variant="ghost" class="text-destructive" disabled={busy} onclick={remove}>
    <TrashIcon />{$t('mcp.delete')}
  </Button>
{/snippet}
