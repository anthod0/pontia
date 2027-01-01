<script lang="ts">
  import { isMobileShell } from '$lib/hooks/shellMode.svelte'
  import DesktopSessions from '../views/desktop/sessions/DesktopSessions.svelte'
</script>

{#if !isMobileShell()}<DesktopSessions />{/if}
