import { get } from "svelte/store";
import type {
  Bot,
  BotEntry,
  BotMessage,
  BotMessagePage,
  BotSummary,
  BotWorkStatus,
} from "../api/types";
import { isTransientNetworkError } from "../api/client";
import { ApiError, isAbortError } from "../api/errors";
import type { DeviceRuntime } from "../device/runtime";
import {
  readCachedBotTimeline,
  removeCachedBotTimeline,
  writeCachedBotTimeline,
} from "./botTimelineCache";

export function compareBotEntries(
  a: Pick<BotEntry, "id" | "created_at">,
  b: Pick<BotEntry, "id" | "created_at">,
): number {
  return (
    Date.parse(a.created_at) - Date.parse(b.created_at) || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0)
  );
}

function equalEntry(a: BotEntry, b: BotEntry): boolean {
  return (
    a.kind === b.kind &&
    a.created_at === b.created_at &&
    JSON.stringify(a.failure) === JSON.stringify(b.failure) &&
    (a.kind !== "trigger_event" ||
      (b.kind === "trigger_event" &&
        a.trigger_id === b.trigger_id &&
        a.delivery_status === b.delivery_status &&
        a.delivery_error === b.delivery_error)) &&
    (a.kind !== "workflow" || (b.kind === "workflow" && a.title === b.title)) &&
    (a.kind !== "peer_message" ||
      (b.kind === "peer_message" &&
        a.delivery_status === b.delivery_status &&
        a.from_topic_title === b.from_topic_title &&
        a.to_topic_title === b.to_topic_title)) &&
    (!("status" in a) ||
      ("status" in b &&
        a.content === b.content &&
        a.status === b.status &&
        a.no_reply === b.no_reply &&
        a.bookmarked_at === b.bookmarked_at &&
        JSON.stringify(a.root_topic) === JSON.stringify(b.root_topic) &&
        JSON.stringify(a.topics) === JSON.stringify(b.topics) &&
        a.todo?.state === b.todo?.state &&
        a.todo?.by === b.todo?.by &&
        a.todo?.at === b.todo?.at &&
        (a.todo?.state !== "done" ||
          (b.todo?.state === "done" && a.todo.message_id === b.todo.message_id))))
  );
}

function sameUserMessage(a: BotEntry, b: BotMessage): boolean {
  return (
    "content" in a &&
    a.kind === "user_input" &&
    a.content === b.content &&
    a.created_at === b.created_at
  );
}

export class BotTimeline {
  entries = $state.raw<BotEntry[]>([]);
  bot = $state.raw<Bot | null>(null);
  fileLinkSession = $state.raw<BotMessagePage["file_link_session"]>(null);
  status = $state.raw<BotWorkStatus>({ kind: "idle" });
  openTodoCount = $state(0);
  before = $state<string | null>(null);
  loadingOlder = $state(false);
  historyError = $state("");
  refreshError = $state("");
  private readonly controller = new AbortController();
  private readonly known = new Map<string, BotEntry>();
  private visible: string[] = [];
  private stale = new Set<string>();
  noticeSession = $state<string | null>(null);
  // Entries restored from the device cache, shown until the first latest page replaces them.
  private cached = $state(false);

  get hasLiveStatus() {
    return this.bot !== null && !this.cached;
  }
  private deleted = false;
  private rebaseHistory = false;
  private pending: "changed" | "reset" | null = null;
  private running?: AbortController;
  private suspended = false;
  private streamTimer?: ReturnType<typeof setTimeout>;
  private streamReset = false;

  streamRefresh(reset = false) {
    if (this.pending) return this.refresh(reset);
    this.streamReset ||= reset;
    this.streamTimer ??= setTimeout(() => this.refresh(), 50);
  }

  private clearStreamRefresh() {
    clearTimeout(this.streamTimer);
    this.streamTimer = undefined;
    this.streamReset = false;
  }

  setOpenEpoch(epoch: number | null) {
    this.clearStreamRefresh();
    this.suspended = epoch === null;
    this.running?.abort();
    this.running = undefined;
    this.loadingOlder = false;
    if (!this.suspended) this.refresh(true);
  }
  private olderRequested = false;
  private verifyRequested = false;
  private live = new Map<string, BotMessage>();
  private optimistic = $state.raw(new Map<string, BotMessage>());
  private revealRequest: {
    id: string;
    resolve: (found: boolean) => void;
    reject: (error: unknown) => void;
  } | null = null;

  constructor(
    private device: DeviceRuntime,
    private id: string,
  ) {
    void this.restore();
  }

  get signal() {
    return this.controller.signal;
  }

  destroy() {
    this.clearStreamRefresh();
    this.controller.abort();
    this.revealRequest?.resolve(false);
  }

  refresh(reset = false) {
    reset ||= this.streamReset;
    this.clearStreamRefresh();
    if (reset || this.pending !== "reset") this.pending = reset ? "reset" : "changed";
    void this.drain();
  }

  loadOlder() {
    if (!this.before || this.loadingOlder) return;
    this.historyError = "";
    this.loadingOlder = this.olderRequested = true;
    void this.drain();
  }

  /** Loads history back to an entry. Resolves false when this Bot has no such entry. */
  reveal(id: string): Promise<boolean> {
    if (this.known.has(id)) return Promise.resolve(true);
    return new Promise((resolve, reject) => {
      this.revealRequest?.resolve(false);
      this.revealRequest = { id, resolve, reject };
      void this.drain();
    });
  }

  setVisible(ids: string[]) {
    this.visible = ids;
    if (ids.some((id) => this.stale.has(id)) && !this.refreshError) {
      this.verifyRequested = true;
      void this.drain();
    }
  }

  message(message: BotMessage, sent = false, fromStream = false) {
    if (message.topics?.length) {
      if (this.known.has(message.id)) this.merge([message]);
      for (const row of this.known.values()) {
        if (
          "root_topic" in row &&
          row.root_topic &&
          message.topics.some((topic) => topic.id === row.root_topic?.id)
        )
          this.stale.add(row.id);
      }
      this.setVisible(this.visible);
      return;
    }
    const visible = sent || this.known.has(message.id) || this.optimisticMatch(message);
    if (fromStream) this.streamRefresh();
    else this.refresh();
    if (this.running) this.live.set(message.id, message);
    if (visible) this.merge([message]);
  }

  optimisticMessage(message: BotMessage) {
    const authoritative =
      this.live.get(message.id) ??
      this.known.get(message.id) ??
      [...this.live.values(), ...this.known.values()].find(
        (entry) => sameUserMessage(entry, message) && !this.optimistic.has(entry.id),
      );
    if (authoritative) {
      this.merge([authoritative]);
    } else {
      const optimistic = new Map(this.optimistic);
      optimistic.set(message.id, message);
      this.optimistic = optimistic;
      this.insert([message]);
    }
    this.refresh();
  }

  isPending(id: string): boolean {
    return this.optimistic.has(id);
  }

  private async restore() {
    const snapshot = await readCachedBotTimeline(this.device.id, this.id);
    if (!snapshot || this.bot !== null || this.deleted || this.controller.signal.aborted) return;
    this.cached = true;
    this.bot = snapshot.bot;
    this.openTodoCount = snapshot.mainOpenTodoCount ?? 0;
    this.fileLinkSession = snapshot.fileLinkSession;
    for (const row of snapshot.entries) this.known.set(row.id, row);
    this.entries = snapshot.entries;
  }

  private persist() {
    if (this.cached || this.deleted || !this.bot || this.controller.signal.aborted) return;
    void writeCachedBotTimeline({
      deviceId: this.device.id,
      botId: this.id,
      bot: this.bot,
      fileLinkSession: this.fileLinkSession,
      mainOpenTodoCount: this.openTodoCount,
      entries: this.entries.filter((entry) => !this.optimistic.has(entry.id)),
    });
  }

  private async page(locator: { before?: string; around?: string; limit?: number } = {}) {
    const signal = AbortSignal.any([this.controller.signal, this.running!.signal]);
    const page = await this.device.api.getBotMessages(this.id, locator, signal).catch((error) => {
      signal.throwIfAborted();
      throw error;
    });
    signal.throwIfAborted();
    return page;
  }

  private optimisticMatch(row: BotEntry): BotMessage | undefined {
    if (!("content" in row) || row.kind !== "user_input") return undefined;
    return (
      this.optimistic.get(row.id) ??
      [...this.optimistic.values()].find((message) => sameUserMessage(row, message))
    );
  }

  private reconcileOptimistic(row: BotEntry) {
    const optimistic = this.optimisticMatch(row);
    if (!optimistic) return;
    const pending = new Map(this.optimistic);
    pending.delete(optimistic.id);
    this.optimistic = pending;
    if (optimistic.id === row.id) return;
    this.known.delete(optimistic.id);
    this.stale.delete(optimistic.id);
    this.entries = this.entries.filter((entry) => entry.id !== optimistic.id);
  }

  private insert(rows: BotEntry[]) {
    const added: BotEntry[] = [];
    let changed = false;
    for (const row of rows) {
      const previous = this.known.get(row.id);
      if (!previous || !equalEntry(previous, row)) {
        if (!previous) added.push(row);
        this.known.set(row.id, row);
        changed = true;
      }
      this.stale.delete(row.id);
    }
    if (!changed) return;
    const existing = this.entries.map((row) => this.known.get(row.id)!);
    if (added.length === 0) {
      this.entries = existing;
      return;
    }
    added.sort(compareBotEntries);
    if (!existing.length || compareBotEntries(existing.at(-1)!, added[0]) < 0) {
      this.entries = [...existing, ...added];
    } else if (compareBotEntries(added.at(-1)!, existing[0]) < 0) {
      this.entries = [...added, ...existing];
    } else {
      this.entries = [...existing, ...added].sort(compareBotEntries);
    }
  }

  private merge(rows: BotEntry[]) {
    for (const row of rows) {
      const current = this.live.get(row.id) ?? row;
      this.reconcileOptimistic(current);
      this.insert([current]);
    }
  }

  // Older pages are merged in order so the loaded history stays contiguous.
  private async loadThrough(id: string): Promise<boolean> {
    try {
      await this.page({ around: id, limit: 1 });
    } catch (error) {
      if (error instanceof ApiError && error.status === 404) return false;
      throw error;
    }
    while (!this.known.has(id) && this.before) {
      const page = await this.page({ before: this.before, limit: 100 });
      this.merge(page.entries);
      this.before = page.next_before;
    }
    return this.known.has(id);
  }

  private async verifyVisible() {
    // The feed supplies visible rows nearest its centre first.
    const anchor = this.visible.find((id) => this.stale.has(id));
    if (!anchor) return;
    try {
      const page = await this.page({ around: anchor });
      if (page.notice_session_id !== this.noticeSession) {
        this.pending = "reset";
        return;
      }
      this.merge(page.entries);
    } catch (error) {
      if (!(error instanceof ApiError && error.status === 404)) throw error;
      this.stale.delete(anchor);
      this.known.delete(anchor);
      this.entries = this.entries.filter((row) => row.id !== anchor);
      await this.verifyVisible();
    }
  }

  // A missing latest page means the Bot was deleted, possibly from another browser.
  private async latestPage() {
    try {
      return await this.page();
    } catch (error) {
      if (error instanceof ApiError && error.status === 404) {
        this.deleted = true;
        void removeCachedBotTimeline(this.device.id, this.id);
        if (this.cached) {
          this.cached = false;
          this.bot = null;
          this.known.clear();
          this.entries = [];
        }
      }
      throw error;
    }
  }

  private async sync(reset: boolean, signal: AbortSignal) {
    const latest = await this.latestPage();
    signal.throwIfAborted();
    const rotated =
      !this.cached && this.bot !== null && latest.notice_session_id !== this.noticeSession;
    if (this.cached) {
      // The latest page replaces the cached one, dropping rows changed or removed since.
      this.cached = false;
      this.known.clear();
      this.entries = [];
      this.merge(latest.entries);
      this.insert([...this.optimistic.values()]);
      this.before = latest.next_before;
    }
    if (rotated) {
      this.rebaseHistory = this.before !== null;
      this.before = null;
    }
    if (reset || rotated) this.stale = new Set(this.known.keys());
    this.bot = latest.bot;
    this.openTodoCount = latest.main_open_todo_count;
    this.fileLinkSession = latest.file_link_session;
    this.status = latest.status;
    this.device.queryClient.setQueryData<BotSummary>(["bot-summary", this.id], {
      latest: latest.entries.at(-1),
      file_link_session: latest.file_link_session,
      status: latest.status,
      open_todo_count: latest.open_todo_count,
      main_open_todo_count: latest.main_open_todo_count,
    });
    this.device.queryClient.setQueryData<Bot[]>(["bots"], (bots) =>
      latest.bot.archived_at
        ? bots?.filter((bot) => bot.bot_id !== this.id)
        : bots?.map((bot) => (bot.bot_id === this.id ? latest.bot : bot)),
    );
    const oldest = this.entries[0];
    this.noticeSession = latest.notice_session_id;
    // A todo outside the latest page may have been resolved or reopened.
    for (const row of this.known.values()) {
      if ("status" in row && (row.todo?.state === "open" || row.todo?.by === "user"))
        this.stale.add(row.id);
    }
    for (const id of this.visible) this.stale.add(id);
    for (const row of latest.entries) this.stale.delete(row.id);
    await this.verifyVisible();
    signal.throwIfAborted();
    const pending: BotEntry[] = [];
    let page: BotMessagePage = latest;
    // The cursor follows server order. Stage new rows until the range touches
    // the previous tail so a failed catch-up never advances past missing rows.
    while (oldest && page.next_before && !page.entries.some((row) => this.known.has(row.id))) {
      pending.push(...page.entries);
      page = await this.page({ before: page.next_before });
    }
    this.merge([...pending, ...page.entries]);
    if (!oldest || !page.next_before) this.before = page.next_before;
    if (this.rebaseHistory && oldest && page.next_before) {
      const boundary = await this.page({ around: oldest.id });
      this.merge(boundary.entries);
      this.before = boundary.next_before;
    }
    this.rebaseHistory = false;
  }

  private async drain() {
    if (this.suspended || this.running || this.controller.signal.aborted) return;
    const run = (this.running = new AbortController());
    try {
      while (
        (this.pending || this.olderRequested || this.verifyRequested || this.revealRequest) &&
        !run.signal.aborted &&
        !this.controller.signal.aborted
      ) {
        this.live.clear();
        const older = this.olderRequested && this.pending !== "reset";
        const refresh = older ? null : this.pending;
        const reveal = older || refresh ? null : this.revealRequest;
        if (refresh) this.pending = null;
        if (reveal) this.revealRequest = null;
        try {
          if (refresh) {
            await this.sync(refresh === "reset", run.signal);
            run.signal.throwIfAborted();
            this.refreshError = "";
          } else if (older) {
            this.olderRequested = false;
            if (this.before) {
              const page = await this.page({ before: this.before });
              this.merge(page.entries);
              this.before = page.next_before;
            }
          } else if (reveal) {
            reveal.resolve(await this.loadThrough(reveal.id));
          } else {
            this.verifyRequested = false;
            await this.verifyVisible();
          }
        } catch (error) {
          if (run.signal.aborted || this.controller.signal.aborted) {
            reveal?.resolve(false);
            return;
          }
          if (error instanceof ApiError && error.code === "bot_timeline_reset") {
            this.pending = "reset";
            if (reveal) this.revealRequest ??= reveal;
          } else if (reveal) {
            reveal.reject(error);
          } else if (!isAbortError(error)) {
            const message = error instanceof Error ? error.message : String(error);
            if (older) this.historyError = message;
            else if (
              (error instanceof Error && error.name === "DeviceOfflineError") ||
              (!(error instanceof ApiError) &&
                get(this.device.connection.sseStatus) !== "open" &&
                isTransientNetworkError(error))
            ) {
              this.refreshError = "";
            } else this.refreshError = message;
          }
        } finally {
          if (!run.signal.aborted && older) this.loadingOlder = false;
        }
      }
    } finally {
      if (this.running === run) {
        this.live.clear();
        this.running = undefined;
        this.persist();
      }
    }
  }
}
