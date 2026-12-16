<script lang="ts">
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

<section class="grid gap-2 rounded-item border bg-muted/30 p-4">
  <label class="grid gap-2">
    <span class="flex items-center gap-2 font-semibold">
      <ClipboardTextIcon class="size-4" />{$t('mcp.import')}
    </span>
    <Textarea
      bind:value={source}
      class="max-h-36 bg-surface font-mono placeholder:font-sans"
      autocomplete="off"
      spellcheck={false}
      placeholder={$t('mcp.importHint')}
      aria-invalid={config === null}
      oninput={(event) => {
        const box = event.currentTarget
        config = box.value.trim() ? parseConfig(box.value) : undefined
        if (config) {
          populate(config.servers[0].name)
          if ('inputType' in event && event.inputType === 'insertFromPaste') source = ''
        }
      }}
    />
  </label>
  {#if config}
    <div class="flex flex-wrap items-center gap-2">
      <span role="status" class="text-xs text-muted-foreground">{$t('mcp.detected', { format: config.format })}</span>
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
