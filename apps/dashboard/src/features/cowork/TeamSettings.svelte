<script lang="ts">
  import { onMount, tick } from 'svelte'
  import { goto } from '$app/navigation'
  import { toast } from 'svelte-sonner'
  import * as Dialog from '$lib/components/ui/dialog'
  import * as AlertDialog from '$lib/components/ui/alert-dialog'
  import * as DropdownMenu from '$lib/components/ui/dropdown-menu'
  import { Input } from '$lib/components/ui/input'
  import { Textarea } from '$lib/components/ui/textarea'
  import { Button } from '$lib/components/ui/button'
  import { useCowork } from './context'
  import MyBotsDialog from './MyBotsDialog.svelte'
  import type { TeamInvite, TeamMember, TeamSnapshot } from './types'

  let { slug }: { slug?: string } = $props()
  const access = useCowork()
  const { cowork, summary } = access
  let data = $state.raw<TeamSnapshot>()
  let invites = $state<TeamInvite[]>([])
  let banner = $state<{ id: string; url: string; reset: boolean }>()
  const team = $derived(data?.team)
  const owner = $derived(data?.team.role === 'owner')
  const path = $derived('/teams/' + team?.id)
  let busy = $state(false),
    error = $state(''),
    botsOpen = $state(false)
  let dialog = $state<'invite' | 'edit' | null>(null)
  let name = $state(''),
    description = $state(''),
    label = $state('')
  let expiry = $state('none'),
    limit = $state('none'),
    date = $state(''),
    count = $state(1)
  let confirmation = $state<{
    title: string
    description: string
    action: string
    transfer?: boolean
    commit: () => Promise<void>
  }>()
  const controller = new AbortController()
  const read = <T,>(url: string) => cowork<T>(url, undefined, { signal: controller.signal })

  async function loadInvites(base: string) {
    invites = (await read<{ invites: TeamInvite[] }>(base + '/invites')).invites
  }
  async function load() {
    error = ''
    try {
      data = await read<TeamSnapshot>('/teams/' + slug + '/snapshot')
      if (owner) {
        await loadInvites(path)
        if (location.hash === '#invites') {
          await tick()
          document.getElementById('invites')?.scrollIntoView()
        }
      } else banner = undefined
    } catch (cause) {
      if (!controller.signal.aborted) error = String(cause)
    }
  }
  onMount(() => {
    void load()
    return () => controller.abort()
  })

  async function run(task: () => Promise<void>) {
    if (busy) return
    busy = true
    try {
      await task()
    } catch (cause) {
      toast.error(String(cause))
    } finally {
      busy = false
    }
  }
  async function refreshTeam() {
    await Promise.all([load(), summary.refresh()])
  }
  function memberAction(member: TeamMember, transfer: boolean) {
    const who = member.display_name ?? member.user_id
    confirmation = {
      title: transfer ? '把 ' + team!.name + ' 转让给 ' + who + '？' : '把 ' + who + ' 移出团队？',
      description: transfer
        ? '你将成为普通成员，' + who + ' 将成为团队唯一的 Owner。'
        : '该成员将失去团队访问权限，拉入的 Bot 和默认 Bot 设置也会移除。',
      action: transfer ? '转让所有权' : '移出团队',
      transfer,
      async commit() {
        if (transfer) await cowork(path + '/transfer-owner', { member_user_id: member.user_id })
        else await cowork(path + '/members/' + member.user_id, undefined, { method: 'DELETE' })
        await refreshTeam()
      },
    }
  }
  function lifecycle(action: '离开团队' | '归档团队' | '删除团队') {
    confirmation = {
      title: action + '「' + team!.name + '」？',
      action,
      description:
        action === '离开团队'
          ? '你拉入的 Bot 和默认 Bot 设置会一起移除。'
          : action === '归档团队'
            ? '团队将从活跃团队列表中移除。'
            : '删除后无法恢复团队。',
      async commit() {
        if (action === '归档团队') await cowork(path + '/archive', {})
        else
          await cowork(action === '离开团队' ? path + '/members/me' : path, undefined, {
            method: 'DELETE',
          })
        await summary.refresh()
        if (!controller.signal.aborted) await goto('/teams')
      },
    }
  }
  function openInvite() {
    label = ''
    expiry = 'none'
    limit = 'none'
    date = ''
    count = 1
    dialog = 'invite'
  }
  async function issueInvite(invite?: TeamInvite) {
    const result = invite
      ? await cowork<{ id: string; code: string }>(path + '/invites/' + invite.id + '/reset', {})
      : await cowork<{ id: string; code: string }>(path + '/invites', {
          label: label.trim(),
          expires_at: expiry === 'none' ? null : new Date(date + 'T23:59:59.999').toISOString(),
          max_uses: limit === 'none' ? null : count,
        })
    banner = { id: result.id, url: location.origin + '/teams/join/' + result.code, reset: !!invite }
    dialog = null
    await loadInvites(path)
  }
  function revoke(invite: TeamInvite) {
    confirmation = {
      title: '撤销邀请链接？',
      description: '撤销后，持有此链接的人将无法通过它加入团队。',
      action: '撤销',
      async commit() {
        await cowork(path + '/invites/' + invite.id, undefined, { method: 'DELETE' })
        if (banner?.id === invite.id) banner = undefined
        await loadInvites(path)
      },
    }
  }
  async function submit(event: SubmitEvent) {
    event.preventDefault()
    await run(async () => {
      if (dialog === 'invite') await issueInvite()
      else {
        await cowork(
          path,
          { name: name.trim(), description: description.trim() },
          { method: 'PATCH' },
        )
        dialog = null
        await refreshTeam()
      }
    })
  }
</script>

<main class="h-svh overflow-y-auto bg-surface">
  <div class="mx-auto grid max-w-[760px] gap-4 px-5 py-8">
    <header class="grid gap-2">
      <a href={'/teams/' + slug} class="w-fit text-sm text-muted-foreground hover:text-foreground">
        ← 返回团队频道
      </a>
      <h1 class="text-2xl font-semibold">团队设置</h1>
      {#if team}<p class="text-muted-foreground">{team.name}</p>{/if}
    </header>
    {#if error}<p role="alert">{error} <Button variant="outline" onclick={load}>重试</Button></p>
    {:else if !team || !data}<p role="status">正在加载团队设置…</p>
    {:else}
      <section class="grid gap-4 rounded-panel border bg-card p-5">
        <div class="flex items-center justify-between">
          <h2 class="font-semibold">我的 Bot</h2>
          <Button variant="outline" onclick={() => (botsOpen = true)}>配置</Button>
        </div>
        <dl class="grid gap-4 text-sm">
          <div>
            <dt>拉入团队的 Bot <small class="text-muted-foreground">所有成员可见</small></dt>
            <dd>
              {data.bots
                .filter((b) => b.owner_user_id === access.userId)
                .map((b) => b.name)
                .join('、') || '暂无'}
            </dd>
          </div>
          <div>
            <dt>
              我的默认 Bot <small class="text-muted-foreground">
                仅你可见 · 别人 @你 时由它代理
              </small>
            </dt>
            <dd>{data.my_default_bot.bot?.name ?? '未设置'}</dd>
          </div>
        </dl>
      </section>
      <MyBotsDialog bind:open={botsOpen} {team} onSaved={load} />
      <section class="rounded-panel border bg-card p-5">
        <h2 class="mb-3 font-semibold">成员与角色</h2>
        <ul class="divide-y">
          {#each data.members as member (member.user_id)}
            {@const who = member.display_name ?? member.user_id}
            <li class="flex items-center gap-3 py-2 text-sm">
              <span
                class="grid size-8 shrink-0 place-items-center overflow-hidden rounded-chip bg-muted"
              >
                {#if member.avatar_url}<img
                    src={member.avatar_url}
                    alt=""
                    class="size-full object-cover"
                  />{:else}{who.slice(0, 1)}{/if}
              </span>
              <span>{who}</span>{#if member.user_id === access.userId}<small
                  class="text-muted-foreground"
                >
                  你
                </small>{/if}
              <span class="ml-auto"></span>
              {#if member.role === 'owner'}<span
                  class="rounded-chip bg-warning/10 px-2 text-warning"
                >
                  Owner
                </span>{:else}成员{/if}
              {#if owner && member.user_id !== access.userId && member.role === 'member'}
                <DropdownMenu.Root>
                  <DropdownMenu.Trigger
                    disabled={busy}
                    aria-label={'管理 ' + who}
                    class="size-8 rounded-action hover:bg-muted"
                  >
                    ⋯
                  </DropdownMenu.Trigger>
                  <DropdownMenu.Content align="end">
                    <DropdownMenu.Item onSelect={() => memberAction(member, true)}>
                      转让所有权…
                    </DropdownMenu.Item>
                    <DropdownMenu.Item
                      variant="destructive"
                      onSelect={() => memberAction(member, false)}
                    >
                      移出团队
                    </DropdownMenu.Item>
                  </DropdownMenu.Content>
                </DropdownMenu.Root>
              {/if}
            </li>
          {/each}
        </ul>
      </section>
      {#if owner}
        <section id="invites" class="grid gap-4 rounded-panel border bg-card p-5">
          <div class="flex items-center justify-between">
            <h2 class="font-semibold">邀请链接</h2>
            <Button variant="outline" disabled={busy} onclick={openInvite}>新建链接</Button>
          </div>
          {#if banner}<div
              class="grid gap-2 rounded-field border border-primary/30 bg-primary/10 p-3 text-sm text-primary"
            >
              {#if banner.reset}<p>旧链接已失效</p>{/if}
              <div class="flex items-center gap-2">
                <span class="min-w-0 flex-1 break-all">{banner.url}</span>
                <Button
                  variant="outline"
                  onclick={() =>
                    run(async () => {
                      await navigator.clipboard.writeText(banner!.url)
                      toast.success('已复制')
                    })}
                >
                  复制
                </Button>
              </div>
            </div>{/if}
          <ul class="divide-y">
            {#each invites.filter((i) => !i.revoked_at) as invite (invite.id)}
              <li class="flex items-center gap-2 py-2 text-sm">
                <div class="mr-auto">
                  <p class="font-medium">
                    {invite.label || '邀请链接'}
                    <span class="text-muted-foreground">…{invite.code_hint}</span>
                  </p>
                  <p class="text-muted-foreground">
                    {invite.expires_at
                      ? new Date(invite.expires_at).toLocaleDateString()
                      : '不过期'} · {invite.use_count} / {invite.max_uses ?? '无限次'}
                  </p>
                </div>
                <Button
                  variant="outline"
                  size="sm"
                  disabled={busy}
                  onclick={() => run(() => issueInvite(invite))}
                >
                  重置
                </Button>
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={busy}
                  onclick={() => revoke(invite)}
                >
                  撤销
                </Button>
              </li>
            {:else}<li class="text-sm text-muted-foreground">暂无邀请链接</li>{/each}
          </ul>
        </section>
      {/if}
      <section class="grid gap-4 rounded-panel border bg-card p-5">
        <div class="flex items-center justify-between">
          <h2 class="font-semibold">团队</h2>
          {#if owner}<Button
              variant="outline"
              disabled={busy}
              onclick={() => {
                name = team!.name
                description = team!.description ?? ''
                dialog = 'edit'
              }}
            >
              编辑团队资料
            </Button>{/if}
        </div>
        {#if team.description}<p class="text-sm">{team.description}</p>{/if}
        <p class="text-sm text-muted-foreground">频道内容在服务端加密，Pontia 在技术上可以读取。</p>
        <div class="flex flex-wrap gap-2 border-t pt-4">
          <Button
            variant="outline"
            disabled={busy || owner}
            aria-describedby="leave-note"
            onclick={() => lifecycle('离开团队')}
          >
            离开团队
          </Button>
          {#if owner}
            <Button variant="outline" disabled={busy} onclick={() => lifecycle('归档团队')}>
              归档团队
            </Button>
            <Button variant="destructive" disabled={busy} onclick={() => lifecycle('删除团队')}>
              删除团队
            </Button>
          {/if}
        </div>
        <p id="leave-note" class="text-xs text-muted-foreground">
          {owner
            ? '唯一 Owner 需先转让所有权后再退出'
            : '离开后，你拉入的 Bot 和默认 Bot 设置会一起移除。'}
        </p>
      </section>
    {/if}
  </div>
</main>

<Dialog.Root
  open={!!dialog}
  onOpenChange={(open) => {
    if (!open && !busy) dialog = null
  }}
>
  <Dialog.Content>
    <Dialog.Header>
      <Dialog.Title>{dialog === 'invite' ? '新建链接' : '编辑团队资料'}</Dialog.Title>
    </Dialog.Header>
    <form onsubmit={submit} class="grid gap-4">
      {#if dialog === 'invite'}
        <label>名称<Input maxlength={100} required bind:value={label} /></label>
        <fieldset class="grid gap-2">
          <legend>有效期</legend>
          <div class="flex gap-4">
            <label><input type="radio" bind:group={expiry} value="none" /> 不过期</label>
            <label><input type="radio" bind:group={expiry} value="date" /> 指定日期</label>
          </div>
          {#if expiry === 'date'}<Input
              type="date"
              aria-label="截止日期"
              required
              bind:value={date}
            />{/if}
        </fieldset>
        <fieldset class="grid gap-2">
          <legend>次数上限</legend>
          <div class="flex gap-4">
            <label><input type="radio" bind:group={limit} value="none" /> 无限次</label>
            <label><input type="radio" bind:group={limit} value="count" /> 指定次数</label>
          </div>
          {#if limit === 'count'}<Input
              type="number"
              aria-label="最大使用次数"
              required
              min="1"
              step="1"
              bind:value={count}
            />{/if}
        </fieldset>
      {:else}
        <label>团队名称<Input maxlength={100} required bind:value={name} /></label>
        <label>团队描述<Textarea bind:value={description} /></label>
      {/if}
      <Dialog.Footer>
        <Button variant="outline" disabled={busy} onclick={() => (dialog = null)}>取消</Button>
        <Button type="submit" disabled={busy || !(dialog === 'invite' ? label : name).trim()}>
          {dialog === 'invite' ? '创建' : '保存'}
        </Button>
      </Dialog.Footer>
    </form>
  </Dialog.Content>
</Dialog.Root>
<AlertDialog.Root
  open={!!confirmation}
  onOpenChange={(open) => {
    if (!open && !busy) confirmation = undefined
  }}
>
  <AlertDialog.Content>
    <AlertDialog.Header>
      <AlertDialog.Title>{confirmation?.title}</AlertDialog.Title>
      <AlertDialog.Description>{confirmation?.description}</AlertDialog.Description>
    </AlertDialog.Header>
    {#if confirmation?.transfer}<p class="rounded-field bg-muted p-3 text-sm">成员 → Owner</p>{/if}
    <AlertDialog.Footer>
      <AlertDialog.Cancel disabled={busy}>取消</AlertDialog.Cancel>
      <AlertDialog.Action
        disabled={busy}
        variant={confirmation?.transfer ? 'default' : 'destructive'}
        onclick={() =>
          run(async () => {
            await confirmation!.commit()
            confirmation = undefined
          })}
      >
        {confirmation?.action}
      </AlertDialog.Action>
    </AlertDialog.Footer>
  </AlertDialog.Content>
</AlertDialog.Root>
