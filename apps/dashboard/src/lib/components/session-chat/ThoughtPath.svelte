<script lang="ts">
  let { path, workspace }: { path: string; workspace?: string | null } = $props()
  const prefix = $derived(workspace ? workspace.replace(/\/+$/, '') + '/' : '')
  const full = $derived(path.startsWith('/') ? path : prefix + path)
  const display = $derived(prefix && full.startsWith(prefix) ? full.slice(prefix.length) : path)
  const split = $derived(display.lastIndexOf('/') + 1)
</script>

<span title={full}>
  <span class="text-muted-foreground">{display.slice(0, split)}</span>{display.slice(split)}
</span>
