<script lang="ts">
  import { page } from '$app/state'
  import InvitePreview from '../../../../features/cowork/InvitePreview.svelte'
</script>

{#key page.params.code}<InvitePreview code={page.params.code!} />{/key}
