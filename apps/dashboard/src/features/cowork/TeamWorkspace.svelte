<script lang="ts">
  import { onMount } from 'svelte'
  import { goto } from '$app/navigation'
  import { toast } from 'svelte-sonner'
  import { Button } from '$lib/components/ui/button'
  import { Input } from '$lib/components/ui/input'
  import * as Dialog from '$lib/components/ui/dialog'
  import CaretUpDownIcon from 'phosphor-svelte/lib/CaretUpDownIcon'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import * as Sidebar from '$lib/components/ui/sidebar'
  import { returnToLastPage } from '$lib/lastPage'
  import AppSidebar from '../../components/layout/AppSidebar.svelte'
  import { useDashboardHost } from '../../device/hostContext'
  import { useCowork } from './context'
  import type { Team } from './types'
  import Channel from './Channel.svelte'

  const { cowork } = useCowork()

  let { slug }: { slug?: string } = $props()
  const host = useDashboardHost()
  let teams = $state<Team[]>([])
  let ready = $state(false)
  let error = $state('')
  let creating = $state(false)
  let busy = $state(false)
  let name = $state('')
  const current = $derived(teams.find((team) => team.slug === slug || team.id === slug))

  async function load() {
    try {
      teams = (await cowork<{ teams: Team[] }>('/teams')).teams
      if (!slug && teams.length) await goto('/teams/' + teams[0].slug, { replaceState: true })
      error = ''
    } catch (e) {
      error = String(e)
    }
    ready = true
  }
  onMount(() => {
    void load()
  })

  async function create(event: SubmitEvent) {
    event.preventDefault()
    if (!name.trim() || busy) return
    busy = true
    try {
      const team = await cowork<Pick<Team, 'slug'>>('/teams', { name: name.trim() })
      creating = false
      await goto('/teams/' + team.slug)
    } catch (e) {
      toast.error(String(e))
    } finally {
      busy = false
    }
  }
</script>

<Sidebar.Provider class="h-svh overflow-hidden">
  <AppSidebar showSchedule={false} onSettings={host.openSettings} settingsDisabled={!host.routeScope}>
    {#snippet deviceSwitcher()}
      <div class="grid gap-2 px-3 py-4">
        <a href={host.routeScope || '/'} onclick={returnToLastPage} class="text-sm text-muted-foreground">
          ← 返回聊天
        </a>
        <DropdownMenu.Root>
          <DropdownMenu.Trigger
            class="flex h-12 items-center gap-2 rounded-field px-2 text-left hover:bg-muted"
          >
            <span class="grid size-8 place-content-center rounded-field bg-primary/10 text-primary">
              {current?.name.slice(0, 2) ?? '团'}
            </span>
            <span class="flex-1">
              <strong class="block text-sm">{current?.name ?? '我的团队'}</strong>{#if current}<small>
                  {current.member_count} 位成员
                </small>{/if}
            </span><CaretUpDownIcon />
          </DropdownMenu.Trigger>
          <DropdownMenu.Content class="min-w-52" align="start">
            <DropdownMenu.Label>我的团队</DropdownMenu.Label>
            <DropdownMenu.RadioGroup value={current?.slug} onValueChange={(value) => goto('/teams/' + value)}>
              {#each teams as team (team.id)}<DropdownMenu.RadioItem value={team.slug}>
                  {team.name}{#if team.pending_inbox_count}<small
                      class="ml-auto rounded-full bg-warning/10 px-2 text-warning"
                    >
                      {team.pending_inbox_count}
                    </small>{/if}
                </DropdownMenu.RadioItem>{/each}
            </DropdownMenu.RadioGroup>
            <DropdownMenu.Separator /><DropdownMenu.Item onSelect={() => (creating = true)}>
              创建团队
            </DropdownMenu.Item>
          </DropdownMenu.Content>
        </DropdownMenu.Root>
      </div>
    {/snippet}
    {#snippet groups()}
      {#if current}<Sidebar.Group>
          <Sidebar.GroupLabel>频道</Sidebar.GroupLabel><Sidebar.MenuButton isActive>
            # general
          </Sidebar.MenuButton>
        </Sidebar.Group>{/if}
    {/snippet}
  </AppSidebar>
  {#if current}
    <Channel team={current} />
  {:else}
    <main class="grid flex-1 place-content-center justify-items-center gap-3 bg-surface">
      {#if error}<p role="alert">{error}</p>
        <Button onclick={load}>重新加载</Button>
      {:else if !ready}<p role="status">正在加载团队…</p>
      {:else if slug}<h1>找不到这个团队</h1>
        <a href="/teams">我的团队</a>
      {:else}<h1 class="text-xl font-semibold">你还没有加入团队</h1>
        <p>使用邀请链接加入，或创建自己的团队。</p>
        <Button onclick={() => (creating = true)}>创建团队</Button>{/if}
    </main>
  {/if}
</Sidebar.Provider>
<Dialog.Root bind:open={creating}>
  <Dialog.Content>
    <Dialog.Header><Dialog.Title>创建团队</Dialog.Title></Dialog.Header>
    <form class="grid gap-4" onsubmit={create}>
      <label>团队名称<Input required maxlength={100} bind:value={name} /></label><Button
        type="submit"
        disabled={busy || !name.trim()}
      >
        创建团队
      </Button>
    </form>
  </Dialog.Content>
</Dialog.Root>
