<script lang="ts">
  import { onDestroy, untrack } from 'svelte'
  import { toast } from 'svelte-sonner'
  import { createQuery } from '@tanstack/svelte-query'
  import * as Dialog from '$lib/components/ui/dialog'
  import ResponsiveDialog from '$lib/components/ui/overlay/ResponsiveDialog.svelte'
  import { Input } from '$lib/components/ui/input'
  import { Textarea } from '$lib/components/ui/textarea'
  import { Switch } from '$lib/components/ui/switch'
  import { Button } from '$lib/components/ui/button'
  import { t, currentLocale } from '$lib/i18n'
  import { useMobileStack } from '$lib/mobile/overlayStack.svelte'
  import { messageText } from '$lib/botQuote'
  import { useDeviceRuntime } from '../../device/context'
  import { ApiError } from '../../api/errors'
  import type { BotMessage } from '../../api/types'
  let {
    botId,
    message,
    onclose,
    onopen,
  }: { botId: string; message?: BotMessage; onclose: () => void; onopen: (id: string) => void } = $props()
  const device = useDeviceRuntime()
  const stack = useMobileStack()
  let open = $state(true)
  let mounted = true
  onDestroy(() => {
    mounted = false
  })
  function openResult(id: string) {
    if (!mounted) return
    open = false
    if (stack?.layers.length) stack.back(() => onopen(id))
    else onopen(id)
  }
  const preview = $derived(message ? messageText(message) : '')
  let title = $state(
    untrack(() => {
      const line = preview.trim().split('\n')[0]
      const sentence =
        new Intl.Segmenter($currentLocale, { granularity: 'sentence' }).segment(line).containing(0)?.segment ?? line
      return Array.from(sentence.trim()).slice(0, 60).join('')
    }),
  )
  let firstMessage = $state('')
  let include = $state(false)
  let busy = $state(false)
  let error = $state('')
  const context = createQuery(
    () => ({
      queryKey: ['bot-message-context', botId, message?.id],
      enabled: !!message,
      queryFn: ({ signal }) => device.api.getBotMessageContext(botId, message!.id, signal),
    }),
    () => device.queryClient,
  )
  async function submit() {
    if (!open || busy || !title.trim() || Array.from(title.trim()).length > 60) return
    busy = true
    try {
      const { topic } = await device.api.createBotTopic(botId, {
        ...(message ? { root_message_id: message.id, include_context: include } : { first_message: firstMessage.trim() || undefined }),
        title: title.trim(),
      })
      void device.queryClient.invalidateQueries({ queryKey: ['bot-topics', botId] })
      toast.success($t('botTopics.created'))
      openResult(topic.id)
    } catch (e) {
      if (e instanceof ApiError && e.code === 'topic_already_exists' && typeof e.meta?.topic_id === 'string')
        openResult(e.meta.topic_id)
      else error = e instanceof Error ? e.message : String(e)
    } finally {
      busy = false
    }
  }
</script>

<Dialog.Root
  bind:open
  onOpenChange={(next) => {
    if (!next) onclose()
  }}
>
  <ResponsiveDialog mode="sheet" dismiss={onclose}>
    <Dialog.Title>{$t(message ? 'botTopics.create' : 'botTopics.new')}</Dialog.Title>
    <form
      class="grid gap-4 py-3"
      onsubmit={(e) => {
        e.preventDefault()
        void submit()
      }}
    >
      <label class="grid gap-2 text-sm font-medium">{$t('botTopics.title')}<Input bind:value={title} required /></label>
      {#if message}
        <Dialog.Description class="line-clamp-3 rounded-item bg-muted p-3 text-sm">{preview}</Dialog.Description>
        {#if context.data && context.data.messages.length > 1}
          <label class="flex items-center gap-2 text-sm">
            <Switch bind:checked={include} />{$t('botTopics.context', {
              n: context.data.truncated ? '50+' : context.data.messages.length - 1,
            })}
          </label>
        {:else if context.error}<p role="alert">
            {context.error.message}
            <Button type="button" variant="ghost" onclick={() => context.refetch()}>{$t('common.retry')}</Button>
          </p>{/if}
      {:else}
        <label class="grid gap-2 text-sm font-medium">{$t('botTopics.firstMessage')}<Textarea bind:value={firstMessage} rows={3}/></label>
      {/if}
      {#if error}<p role="alert">{error}</p>{/if}
      <Button type="submit" disabled={busy || !title.trim() || Array.from(title.trim()).length > 60}>
        {$t('botTopics.confirm')}
      </Button>
    </form>
  </ResponsiveDialog>
</Dialog.Root>
