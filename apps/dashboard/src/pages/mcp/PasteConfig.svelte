<script lang="ts">
  import CheckIcon from 'phosphor-svelte/lib/CheckIcon'
  import { Button } from '$lib/components/ui/button'
  import ClipboardTextIcon from 'phosphor-svelte/lib/ClipboardTextIcon'
  import { Textarea } from '$lib/components/ui/textarea'
  import ResponsiveSelect from '$lib/components/ui/overlay/ResponsiveSelect.svelte'
  import { t } from '$lib/i18n'
  import { parseConfig, type ConfigImport } from './import'
  import { draft, field } from './model'

  let { apply }: { apply: (next: ReturnType<typeof draft>) => void } = $props()
  let config = $state.raw<ConfigImport | null>()
  let source = $state('')
  let selected = $state('')
  let placeholders = $state(false)

  function fields(values: Record<string, string>) {
    return Object.entries(values).map(([name, value]) => ({
      ...field(name), value,
      secret: !!value && /authorization|cookie|key|token|secret|password/i.test(name)
    }))
  }

  function parse(text: string) {
    config = parseConfig(text)
    if (config) populate(config.servers[0].name)
  }

  function populate(name: string) {
    const server = config?.servers.find(s => s.name === name)
    if (!server) return
    selected = name
    placeholders = /\$\{|\{env:/.test(JSON.stringify(server))
    const form = draft()
    form.name = name
    form.transport = server.transport
    if (server.transport === 'stdio') {
      form.command = server.command
      form.args = server.args.map(value => ({ value }))
      form.env = fields(server.env)
    } else {
      form.url = server.url
      form.headers = fields(server.headers)
    }
    apply(form)
  }
</script>

<section class="grid gap-2 border-b pb-5">
  <div class="flex items-center justify-between gap-2">
    <label for="mcp-config" class="flex items-center gap-2 font-semibold">
      <ClipboardTextIcon class="size-4" />{$t('mcp.import')}
    </label>
    <Button type="button" variant="outline" size="sm" disabled={!source.trim()} onclick={() => parse(source)}>
      {$t('mcp.parse')}
    </Button>
  </div>
  <Textarea
    id="mcp-config"
    bind:value={source}
    class="max-h-36 bg-surface font-mono placeholder:font-sans"
    autocomplete="off"
    spellcheck={false}
    placeholder={$t('mcp.importHint')}
    aria-invalid={config === null}
    oninput={(event) => {
      if ('inputType' in event && event.inputType === 'insertFromPaste') parse(event.currentTarget.value)
      else config = undefined
    }}
  />
  {#if config}
    <div class="flex flex-wrap items-center gap-2">
      {#key config}
        <span role="status" class="flex min-w-0 flex-1 items-center gap-1.5 text-xs wrap-anywhere text-muted-foreground motion-safe:animate-in motion-safe:fade-in-0 motion-safe:slide-in-from-top-1 motion-safe:duration-200">
          <CheckIcon class="size-3.5 shrink-0 text-success" />
          {$t('mcp.detected', { format: config.format, name: selected })}
        </span>
      {/key}
      {#if config.servers.length > 1}
        <ResponsiveSelect
          label={$t('mcp.pickServer')}
          options={config.servers}
          value={selected}
          keyOf={s => s.name}
          labelOf={s => s.name}
          onValueChange={populate}
          triggerClass="max-w-full"
        >
          {#snippet trigger()}<span class="truncate">{selected}</span>{/snippet}
          {#snippet option(s)}{s.name}{/snippet}
        </ResponsiveSelect>
      {/if}
    </div>
    {#if placeholders}<p class="text-xs text-muted-foreground">{$t('mcp.placeholders')}</p>{/if}
  {:else if config === null}
    <p role="alert" class="text-xs text-destructive">{$t('mcp.importError')}</p>
  {/if}
</section>
