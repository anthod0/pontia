import type { CoworkRequest, InboxSummary, WsServerEvent } from "./types";

// The shared summary stays account-wide. Panels filter its rows by team locally.
type Filters = { current_device_id?: string; current_bot_id?: string };

export function createSummaryStore(request: CoworkRequest) {
  let data = $state.raw<InboxSummary>();
  let error = $state.raw<unknown>();
  let filters: Filters = {};
  let controller: AbortController | undefined;
  let timer: ReturnType<typeof setInterval> | undefined;

  async function refresh(opts: Filters = filters) {
    filters = opts;
    controller?.abort();
    const current = (controller = new AbortController());
    const query = new URLSearchParams();
    for (const [key, value] of Object.entries(opts)) if (value) query.set(key, value);
    try {
      const result = await request<InboxSummary>(
        "/inbox/summary" + (query.size ? "?" + query : ""),
        undefined,
        { signal: current.signal },
      );
      if (!current.signal.aborted) {
        data = result;
        error = undefined;
      }
    } catch (cause) {
      if (!current.signal.aborted) error = cause;
    }
  }

  return {
    get teams() {
      return data?.teams ?? [];
    },
    get pendingItems() {
      return data?.pending_items ?? [];
    },
    get inProgressItems() {
      return data?.in_progress_items ?? [];
    },
    get attentionItems() {
      return data?.attention_items ?? [];
    },
    get totalPendingCount() {
      return data?.total_pending_count ?? 0;
    },
    get totalUnreadAttentionCount() {
      return data?.total_unread_attention_count ?? 0;
    },
    get hasTeams() {
      return Boolean(data?.teams.length);
    },
    get error() {
      return error;
    },
    refresh,
    applyEvent(event: WsServerEvent) {
      if (
        [
          "inbox.updated",
          "attention.updated",
          "request.updated",
          "team.updated",
          "member.joined",
          "member.left",
          "member.removed",
          "owner.transferred",
        ].includes(event.type)
      )
        return refresh();
    },
    start() {
      if (timer !== undefined) return;
      void refresh();
      timer = setInterval(() => {
        if (!document.hidden) void refresh();
      }, 30000);
    },
    stop() {
      clearInterval(timer);
      timer = undefined;
      controller?.abort();
      filters = {};
      data = undefined;
      error = undefined;
    },
  };
}
