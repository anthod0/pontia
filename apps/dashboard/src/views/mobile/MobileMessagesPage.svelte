<script lang="ts">
  import BotMessageDirectory from '../../components/bots/BotMessageDirectory.svelte'
  import { useMobileDirectory } from '../../features/bots/mobileDirectory'
  const directory = useMobileDirectory()!
</script>

<BotMessageDirectory {directory} mobile />
