import type { MessageQuery } from "./api";
import type { DashboardHost } from "../../device/hostContext";
import type { useCowork } from "./context";
import type { ChannelMessage, InboxItem, MessagePage, RequestCard, TeamSnapshot } from "./types";
import type { FeedChange } from "./teamSession.svelte";

const pageSize = 50;
type Message = ChannelMessage<string | null>;

export function createChannelFeed(
  access: Pick<ReturnType<typeof useCowork>, "api" | "summary" | "deliver">,
  team: string,
  channel: string,
  signal: AbortSignal,
  initialPage?: MessagePage,
) {
  let messages = $state.raw<Message[]>([]);
  let syncSeq = $state(0);
  let hasOlder = $state(false);
  let loading = $state(true);
  let loadingOlder = $state(false);
  let error = $state("");
  let initialized = false;
  let readSeq = -1;
  let pendingRead = -1;
  let reading = false;
  let queue = Promise.resolve();
  const page = (params: MessageQuery | undefined) =>
    access.api.messages(team, channel, params, signal);
  function enqueue(operation: () => Promise<void>) {
    queue = queue.then(async () => {
      if (signal.aborted) return;
      try {
        await operation();
        if (!signal.aborted) error = "";
      } catch (cause) {
        if (!signal.aborted) error = String(cause);
      } finally {
        if (!signal.aborted) loading = false;
      }
    });
    return queue;
  }
  async function fullPage(anchor?: string) {
    const first = messages[0]?.seq;
    const batch = initialPage ?? (await page(undefined));
    initialPage = undefined;
    let rows = batch.messages;
    let more = rows.length === pageSize;
    while (
      !signal.aborted &&
      more &&
      ((first && rows[0].seq > first) || (anchor && !rows.some((m) => m.id === anchor)))
    ) {
      const previous = await page({ cursor: rows[0].seq });
      rows = [...previous.messages, ...rows];
      more = previous.messages.length === pageSize;
    }
    if (signal.aborted) return;
    if (first && rows[0]?.seq < first) {
      rows = rows.filter((m) => m.seq >= first);
      more = true;
    }
    return { messages: rows, hasOlder: more, syncSeq: batch.sync_seq };
  }
  async function delta(changedMessages: Set<string>) {
    let after = messages.at(-1)?.seq ?? 0;
    let epoch = syncSeq;
    const rows = new Map(messages.map((m) => [m.id, m]));
    for (const id of changedMessages) {
      const existing = rows.get(id);
      if (!existing) continue;
      const batch = await page({ cursor: existing.seq + 1, limit: 1 });
      if (batch.messages[0]?.id === id) rows.set(id, batch.messages[0]);
    }
    while (!signal.aborted) {
      const batch = await page({ after_seq: after, after_sync_seq: epoch });
      for (const card of batch.request_updates) {
        const m = rows.get(card.source_message_id);
        if (m) {
          const requests = m.requests.some((r) => r.request_id === card.request_id)
            ? m.requests.map((r) => (r.request_id === card.request_id ? card : r))
            : [...m.requests, card];
          rows.set(m.id, { ...m, requests });
        }
      }
      for (const m of batch.messages) rows.set(m.id, m);
      epoch = batch.sync_seq;
      if (batch.messages.length < pageSize) break;
      after = batch.messages[batch.messages.length - 1].seq;
    }
    if (signal.aborted) return;
    return { messages: [...rows.values()], hasOlder, syncSeq: epoch };
  }
  let queued: Promise<void> | undefined;
  let changes: (FeedChange | undefined)[] = [];
  let target: string | undefined;
  function refresh(change?: FeedChange, anchor?: string) {
    changes.push(change);
    target ??= anchor;
    return (queued ??= enqueue(async () => {
      const loadFull = !initialized || changes.some((c) => c?.full);
      const lastSeq = messages.at(-1)?.seq ?? 0;
      const ids = new Set(changes.flatMap((c) => c?.changedMessages ?? []));
      const loadMessages =
        ids.size > 0 || changes.some((c) => (c?.throughSeq ?? Infinity) > lastSeq);
      const opening = target;
      changes = [];
      target = undefined;
      queued = undefined;
      if (!loadFull && !loadMessages) return;
      try {
        const batch = loadFull ? await fullPage(opening) : await delta(ids);
        if (!batch || signal.aborted) return;
        messages = batch.messages;
        syncSeq = batch.syncSeq;
        hasOlder = batch.hasOlder;
        initialized = true;
      } catch (cause) {
        changes.push({ full: loadFull, changedMessages: [...ids] });
        target ??= opening;
        throw cause;
      }
    }));
  }
  async function older() {
    if (loadingOlder || !hasOlder) return;
    loadingOlder = true;
    await enqueue(async () => {
      const batch = await page({ cursor: messages[0].seq });
      if (signal.aborted) return;
      messages = [...batch.messages, ...messages];
      hasOlder = batch.messages.length === pageSize;
    });
    loadingOlder = false;
  }
  async function markRead(seq: number, lastRead: number) {
    if (signal.aborted || seq <= readSeq) return;
    // The first read also records the last visited team and channel.
    const lastVisited = access.summary.teams[0];
    if (
      seq <= lastRead &&
      (readSeq >= 0 || (lastVisited?.id === team && lastVisited.last_channel_id === channel))
    )
      return;
    pendingRead = Math.max(seq, pendingRead);
    if (reading) return;
    reading = true;
    try {
      while (!signal.aborted && pendingRead > readSeq) {
        const next = pendingRead;
        await access.api.read(team, channel, next, signal);
        readSeq = next;
      }
    } finally {
      reading = false;
    }
  }
  return {
    get messages() {
      return messages;
    },
    card(original: RequestCard<string | null>, snapshot: TeamSnapshot) {
      return (
        (snapshot.sync_seq >= syncSeq &&
          snapshot.active_requests.find((card) => card.request_id === original.request_id)) ||
        original
      );
    },
    item(card: RequestCard<string | null>) {
      return access.summary.pendingItems.find(
        (i) => i.team_id === team && i.request_id === card.request_id,
      );
    },
    get loading() {
      return loading;
    },
    get loadingOlder() {
      return loadingOlder;
    },
    get hasOlder() {
      return hasOlder;
    },
    get error() {
      return error;
    },
    refresh,
    older,
    markRead,
    deliver(host: DashboardHost, item: InboxItem, card: RequestCard<string | null>) {
      return access.deliver(host, item, { ...card, target_team_bot_id: item.target_team_bot_id });
    },
    resolve(card: RequestCard<string | null>, action: "withdraw" | "dismiss") {
      return access.api.resolveRequest(team, card.request_id, action);
    },
  };
}
