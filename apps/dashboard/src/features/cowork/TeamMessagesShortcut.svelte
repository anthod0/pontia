<script lang="ts">
  import { registerShortcut } from '$lib/shortcuts/dispatch'
  let { open }: { open: () => void } = $props()
  registerShortcut('openTeamMessagesTab', () => open())
</script>
