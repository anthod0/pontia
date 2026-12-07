import type { CoworkApi, SummaryFilters } from "./api";
import type { InboxSummary } from "./types";

// The shared summary stays account-wide. Panels filter its rows by team locally.
export function createSummaryStore(api: CoworkApi) {
  let data = $state.raw<InboxSummary>();
  let error = $state.raw<unknown>();
  let refreshing = $state(false);
  let filters: SummaryFilters = {};
  let controller: AbortController | undefined;
  let timer: ReturnType<typeof setInterval> | undefined;

  let scheduled: Promise<void> | undefined;
  let dirty = false;
  function refresh(opts: SummaryFilters = filters) {
    if (
      opts.current_bot_id !== filters.current_bot_id ||
      opts.current_device_id !== filters.current_device_id
    )
      controller?.abort();
    filters = opts;
    dirty = true;
    refreshing = true;
    if (scheduled) return scheduled;
    return (scheduled = Promise.resolve().then(async () => {
      while (dirty) {
        dirty = false;
        await load(filters);
      }
      scheduled = undefined;
      refreshing = false;
    }));
  }
  async function load(opts: SummaryFilters) {
    const current = (controller = new AbortController());
    try {
      const result = await api.summary(opts, current.signal);
      if (!current.signal.aborted) {
        data = result;
        error = undefined;
      }
    } catch (cause) {
      if (!current.signal.aborted) error = cause;
    }
  }

  return {
    get refreshing() {
      return refreshing;
    },
    get ready() {
      return data !== undefined;
    },
    get teams() {
      return data?.teams ?? [];
    },
    get pendingItems() {
      return data?.pending_items ?? [];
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
      dirty = false;
      controller?.abort();
      refreshing = false;
      filters = {};
      data = undefined;
      error = undefined;
    },
  };
}
