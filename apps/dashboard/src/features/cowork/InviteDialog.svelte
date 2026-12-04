<script lang="ts">
  import ResponsiveDialog from '$lib/components/ui/overlay/ResponsiveDialog.svelte'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import { Label } from '$lib/components/ui/label'
  import * as Dialog from '$lib/components/ui/dialog'
  import * as RadioGroup from '$lib/components/ui/radio-group'
  import { toast } from 'svelte-sonner'
  import { useCowork } from './context'
  import type { Team } from './types'
  let {
    team,
    open = $bindable(false),
    onCreated,
  }: { team: Team; open?: boolean; onCreated?: (id: string, url: string) => Promise<void> } = $props()
  const { cowork } = useCowork()
  let busy = $state(false)
  let url = $state('')
  let label = $state('')
  let expiry = $state<number | null>(7)
  let limit = $state('none')
  let count = $state(1)
  function close() {
    open = false
    url = ''
    label = ''
    expiry = 7
    limit = 'none'
    count = 1
  }
  async function create() {
    if (busy) return
    busy = true
    try {
      const result = await cowork<{ id: string; code: string }>('/teams/' + team.id + '/invites', {
        label: label.trim(),
        expires_at: expiry === null ? null : new Date(Date.now() + expiry * 86400000).toISOString(),
        max_uses: limit === 'none' ? null : count,
      })
      url = location.origin + '/teams/join/' + result.code
      if (onCreated) {
        const link = url
        close()
        await onCreated(result.id, link)
      }
    } catch (error) {
      toast.error(String(error))
    } finally {
      busy = false
    }
  }
  async function copy() {
    try {
      await navigator.clipboard.writeText(url)
      toast.success('Copied')
    } catch (error) {
      toast.error(String(error))
    }
  }
</script>

<Dialog.Root
  {open}
  onOpenChange={(open) => {
    if (!open && !busy) close()
  }}
>
  <ResponsiveDialog
    mode="sheet"
    dismiss={() => {
      if (!busy) close()
    }}
    aria-describedby={undefined}
  >
    <Dialog.Header class="max-sm:mb-4">
      <Dialog.Title>New invite link</Dialog.Title>
    </Dialog.Header>
    {#if url}<div class="grid gap-3">
        <p class="break-all">{url}</p>
        <Button onclick={copy}>Copy</Button>
      </div>{:else}
      <form
        onsubmit={(event) => {
          event.preventDefault()
          void create()
        }}
        class="grid gap-4"
      >
        <div class="grid gap-2">
          <Label for="settings-name">Name</Label><Input
            id="settings-name"
            maxlength={100}
            required
            bind:value={label}
          />
        </div>
        <fieldset class="grid gap-2">
          <legend>Expiration</legend>
          <RadioGroup.Root
            aria-label="Expiration"
            class="flex flex-wrap gap-4"
            value={expiry === null ? 'never' : String(expiry)}
            onValueChange={(value) => (expiry = value === 'never' ? null : Number(value))}
          >
            {#each [1, 3, 7] as days (days)}
              <div class="flex items-center gap-2">
                <RadioGroup.Item id={'expiry-' + days} value={String(days)} /><Label for={'expiry-' + days}>
                  {days === 1 ? '1 day' : days + ' days'}
                </Label>
              </div>
            {/each}
            {#if team.allow_permanent_invites}<div class="flex items-center gap-2">
                <RadioGroup.Item id="expiry-never" value="never" /><Label for="expiry-never">
                  Never expires
                </Label>
              </div>{/if}
          </RadioGroup.Root>
        </fieldset>
        <fieldset class="grid gap-2">
          <legend>Usage limit</legend>
          <RadioGroup.Root aria-label="Usage limit" class="flex flex-wrap gap-4" bind:value={limit}>
            {#each ['none', 'count'] as value (value)}
              <div class="flex items-center gap-2">
                <RadioGroup.Item id={'usage-' + value} {value} /><Label for={'usage-' + value}>
                  {value === 'none' ? 'Unlimited' : 'Limit uses'}
                </Label>
              </div>
            {/each}
          </RadioGroup.Root>
          {#if limit === 'count'}<Input
              type="number"
              aria-label="Maximum uses"
              required
              min="1"
              step="1"
              bind:value={count}
            />{/if}
        </fieldset>
        <Dialog.Footer>
          <Button variant="outline" disabled={busy} onclick={() => close()}>Cancel</Button>
          <Button type="submit" disabled={busy || !label.trim()}>Create</Button>
        </Dialog.Footer>
      </form>{/if}
  </ResponsiveDialog>
</Dialog.Root>
