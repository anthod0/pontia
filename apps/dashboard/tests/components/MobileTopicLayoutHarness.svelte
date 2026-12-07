<script lang="ts">
  import type { ComponentProps } from 'svelte'
  import MobileScreen from '../../src/shell/mobile/MobileScreen.svelte'
  import { provideMobileHeader } from '../../src/shell/mobile/header'
  import TopicLayout from '../../src/features/cowork/TopicLayout.svelte'

  let props: ComponentProps<typeof TopicLayout> = $props()
  provideMobileHeader(() => {})
</script>

<MobileScreen singleLine title="" back={() => {}} backLabel="Back">
  <TopicLayout {...props} mobile />
</MobileScreen>
