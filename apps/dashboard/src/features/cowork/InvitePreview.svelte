<script lang="ts">
  import { goto } from '$app/navigation'
  import { onMount } from 'svelte'
  import LockIcon from 'phosphor-svelte/lib/LockIcon'
  import LinkBreakIcon from 'phosphor-svelte/lib/LinkBreakIcon'
  import { Button } from '$lib/components/ui/button'
  import { useDashboardHost } from '../../device/hostContext'
  import { useCowork, CoworkError } from './context'

  const { cowork, profile } = useCowork()
  let { code }: { code: string } = $props()
  const host = useDashboardHost()
  const path = $derived('/invites/' + encodeURIComponent(code))
  let preview = $state<{
    name: string
    member_count: number
    inviter: string
    status: string
    already_member: boolean
    team_id: string
  }>()
  const existing = $derived(
    !host.signInUrl && (preview?.already_member || preview?.status === 'already_member'),
  )
  let error = $state('')
  let invalid = $state(false)
  let busy = $state(false)
  let displayName = $state<string | null>(null)
  $effect(() => {
    if (!host.listConfirmed || host.signInUrl) return
    const request = new AbortController()
    void profile(request.signal)
      .then((p) => {
        if (!request.signal.aborted) displayName = p.displayName
      })
      .catch(() => {})
    return () => request.abort()
  })
  async function load() {
    error = ''
    try {
      preview = await cowork(path)
      invalid = preview?.status !== 'active' && preview?.status !== 'already_member'
    } catch (e) {
      if (e instanceof CoworkError && [404, 410].includes(e.status)) {
        preview = undefined
        invalid = true
      } else error = String(e)
    }
  }
  onMount(() => {
    void load()
  })
  async function join() {
    if (host.signInUrl) {
      location.assign(host.signInUrl)
      return
    }
    busy = true
    try {
      if (existing && preview) {
        await goto('/teams/' + preview.team_id)
        return
      }
      const result = await cowork<{ team_id: string }>(path + '/join', {})
      await goto('/teams/' + result.team_id)
    } catch (e) {
      if (e instanceof CoworkError && e.message === 'invalid_invite') await load()
      else error = String(e)
    } finally {
      busy = false
    }
  }
</script>

<div class="flex min-h-svh flex-col bg-surface">
  <a href="/" class="flex items-center gap-2 p-5 font-semibold">
    <img src="/logo.svg" alt="" class="size-8" />Pontia
  </a>
  <main class="grid flex-1 place-items-center p-4">
    <section
      class="grid w-full max-w-[460px] justify-items-center gap-4 rounded-panel border bg-card p-8 text-center"
    >
      {#if invalid}<LinkBreakIcon class="size-10 text-destructive" />
        <h1 class="text-lg font-semibold text-destructive">这个邀请链接已失效</h1>
        <p>
          {preview?.status === 'exhausted'
            ? '加入次数已达上限'
            : preview?.status === 'expired'
              ? '链接已过期'
              : preview?.status === 'revoked'
                ? '链接已撤销'
                : '无法识别此链接'}
        </p>
        <p class="text-sm text-muted-foreground">请向邀请人索取新的链接。</p>
        <a href="/">返回 Pontia</a>
      {:else if preview}
        <p>{preview.inviter} 邀请你加入团队</p>
        <span
          class="grid size-16 place-items-center rounded-field bg-primary/10 text-2xl text-primary"
        >
          {preview.name.slice(0, 2)}
        </span>
        <h1 class="text-2xl font-semibold">{preview.name}</h1>
        <p>{preview.member_count} 位成员</p>
        <p class="text-sm text-muted-foreground">
          <LockIcon class="inline size-4" /> 加入后才能阅读频道；私聊只有双方可见
        </p>
        {#if host.signInUrl}<p class="text-sm">登录后加入</p>{:else if displayName}<p
            class="text-sm"
          >
            {existing ? '当前账号' : '你将以'}
            {displayName}{existing ? '' : ' 的身份加入'} ·
            <a
              class="text-primary"
              href="https://pontia.dev/settings/account"
              target="_blank"
              rel="noopener"
            >
              切换账号
            </a>
          </p>{/if}
        {#if !existing}<p class="text-sm text-muted-foreground">
            你的设备和 Bot 不会自动加入。
          </p>{/if}
        <Button
          class="h-10 w-full"
          disabled={busy || (!host.signInUrl && !host.listConfirmed)}
          onclick={join}
        >
          {host.signInUrl ? '登录并加入' : existing ? '进入团队' : '加入团队'}
        </Button><a href="/">暂不加入</a>
      {:else if !error}<p role="status">正在加载邀请…</p>{/if}
      {#if error || (!host.signInUrl && host.loadError)}<p role="alert">
          {error || (!host.signInUrl && host.loadError)}
        </p>
        <Button
          variant="outline"
          onclick={() => {
            host.retryActiveOrRefresh()
            void load()
          }}
        >
          重试
        </Button>{/if}
    </section>
  </main>
</div>
