import type { MessageQuery } from "./api";
import type { DashboardHost } from "../../device/hostContext";
import type { useCowork } from "./context";
import type { ChannelMessage, InboxItem, RequestCard, TeamSnapshot } from "./types";
import type { FeedChange } from "./teamSession.svelte";

const pageSize = 50;
type Message = ChannelMessage<string | null>;

export function createChannelFeed(
  access: Pick<ReturnType<typeof useCowork>, "api" | "summary" | "deliver">,
  team: string,
  channel: string,
  signal: AbortSignal,
) {
  let messages = $state.raw<Message[]>([]);
  let inbox = $state.raw<InboxItem[]>([]);
  let syncSeq = $state(0);
  let hasOlder = $state(false);
  let loading = $state(true);
  let loadingOlder = $state(false);
  let error = $state("");
  const changedMessages = new Set<string>();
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
    const batch = await page(undefined);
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
  async function delta() {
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
  function refresh(change?: FeedChange, anchor?: string) {
    return enqueue(async () => {
      for (const id of change?.changedMessages ?? []) changedMessages.add(id);
      if (change?.full) initialized = false;
      const [batch, owned] = await Promise.all([
        !initialized ? fullPage(anchor) : delta(),
        access.api.pending(team, signal),
      ]);
      if (signal.aborted || !batch) return;
      messages = batch.messages;
      syncSeq = batch.syncSeq;
      hasOlder = batch.hasOlder;
      inbox = owned.items;
      initialized = true;
      changedMessages.clear();
    });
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
    if (signal.aborted || (readSeq >= 0 && seq <= Math.max(lastRead, readSeq))) return;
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
    if (!signal.aborted) await access.summary.refresh();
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
      return (
        inbox.find((i) => i.request_id === card.request_id) ??
        access.summary.pendingItems.find((i) => i.request_id === card.request_id)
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
