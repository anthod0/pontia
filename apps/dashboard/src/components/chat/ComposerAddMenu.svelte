<script lang="ts">
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import { Button } from '$lib/components/ui/button'
  import { t } from '$lib/i18n'
  import * as Sheet from '$lib/components/ui/sheet'
  import BottomSheet from '$lib/components/ui/overlay/BottomSheet.svelte'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import type { VoiceComposer } from '../../features/chat/voiceComposer.svelte'
  import LockedMicrophone from './LockedMicrophone.svelte'
  import MicrophoneIcon from 'phosphor-svelte/lib/MicrophoneIcon'
  import { Kbd } from '$lib/components/ui/kbd'
  import { shortcuts } from '$lib/shortcuts/store.svelte'
  import PlusIcon from 'phosphor-svelte/lib/PlusIcon'
  import FileIcon from 'phosphor-svelte/lib/FileIcon'
  import KeyIcon from 'phosphor-svelte/lib/KeyIcon'
  import type { DeviceSecret } from '../../api/types'
  import SecretInputDialog from './SecretInputDialog.svelte'

  let {disabled, voice, onSelectFile, onUpload, onConfirm, onClose}: {
    disabled: boolean
    voice: VoiceComposer
    onSelectFile: () => void
    onUpload: (file: File) => void
    onConfirm: (secret: DeviceSecret) => void
    onClose: () => void
  } = $props()
  let menuOpen = $state(false)
  let secretOpen = $state(false)
  const stack = useMobileStack()
</script>

{#snippet voiceItem()}
  {#if voice.locked}
    <LockedMicrophone />{$t('voice.setup')}
  {:else}
    <MicrophoneIcon />{$t('voice.start')}
  {/if}
{/snippet}

{#if stack}
  <Sheet.Root bind:open={menuOpen}>
    <Sheet.Trigger {disabled}>
      {#snippet child({ props })}
        <Button {...props} type="button" variant="ghost" size="icon-sm" class="mobile-icon shrink-0" aria-label={$t('common.add')}>
          <PlusIcon class="size-4" />
        </Button>
      {/snippet}
    </Sheet.Trigger>
    <BottomSheet dismiss={() => (menuOpen = false)} aria-describedby={undefined}
      onCloseAutoFocus={event => { if (secretOpen) event.preventDefault() }}>
      <Sheet.Title class="mb-2 pr-12 text-lg font-semibold">{$t('common.add')}</Sheet.Title>
      <button type="button" class="mobile-row" onclick={() => { menuOpen = false; onSelectFile() }}>
        <FileIcon />{$t('secrets.file')}
      </button>
      <button type="button" class="mobile-row" onclick={() => stack.back(() => (secretOpen = true))}>
        <KeyIcon />{$t('secrets.secret')}
      </button>
      {#if voice.supported}
        <button type="button" class="mobile-row" onclick={() => { menuOpen = false; voice.toggle() }}>
          {@render voiceItem()}
        </button>
      {/if}
    </BottomSheet>
  </Sheet.Root>
{:else}
  <DropdownMenu.Root>
    <DropdownMenu.Trigger {disabled}>
      {#snippet child({ props })}
        <Button {...props} type="button" variant="ghost" size="icon-circle-lg" aria-label={$t('common.add')} title={$t('common.add')}>
          <PlusIcon class="size-5" />
        </Button>
      {/snippet}
    </DropdownMenu.Trigger>
    <DropdownMenu.Content aria-label={$t('common.add')} side="top" align="start"
      onCloseAutoFocus={event => { if (secretOpen) event.preventDefault() }}>
      <DropdownMenu.Item onSelect={onSelectFile}><FileIcon />{$t('secrets.file')}</DropdownMenu.Item>
      <DropdownMenu.Item onSelect={() => (secretOpen = true)}><KeyIcon />{$t('secrets.secret')}</DropdownMenu.Item>
      {#if voice.supported}
        <DropdownMenu.Item onSelect={voice.toggle}>
          {@render voiceItem()}
          {#if shortcuts.label('toggleVoiceInput')}<Kbd class="ml-auto">{shortcuts.label('toggleVoiceInput')}</Kbd>{/if}
        </DropdownMenu.Item>
      {/if}
    </DropdownMenu.Content>
  </DropdownMenu.Root>
{/if}
<SecretInputDialog bind:open={secretOpen} {onUpload} {onConfirm} {onClose} />
