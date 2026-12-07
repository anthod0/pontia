import { CoworkError, type useCowork } from "./context";
import { teamPresence } from "./presence.svelte";
import type { TeamSnapshot, WsServerEvent } from "./types";

export type FeedChange = {
  full: boolean;
  changedMessages: string[];
  throughSeq?: number;
};

export function inviteCode(value: string) {
  const match = value
    .trim()
    .match(
      /^(?:https?:\/\/[^/?#]+\/teams\/join\/|\/teams\/join\/)?([A-Za-z0-9_-]+)\/?(?:[?#].*)?$/,
    );
  if (!match) throw new Error("Enter a valid invite code or link.");
  return match[1];
}

export function createTeamSession(
  access: Pick<ReturnType<typeof useCowork>, "api" | "summary" | "connectTeamWs">,
  channelId: () => string | undefined,
  revoked: () => void,
) {
  let snapshot = $state.raw<TeamSnapshot>();
  let error = $state("");
  let active: { id: string; controller: AbortController; includeFeed: boolean } | undefined;
  let initialFeed: TeamSnapshot["initial_feed"];
  let generation = 0;
  let channelVersion = 0;
  let latestChannels:
    | { version: number; data: Pick<TeamSnapshot, "channels" | "recent_topics"> }
    | undefined;
  const listeners = new Map<(change: FeedChange) => void, string>();
  let presence = $state.raw<ReturnType<typeof teamPresence>>();
  async function calibrate(unscoped = false): Promise<void> {
    if (!active || !presence) return;
    const {
      id,
      controller: { signal },
    } = active;
    const request = ++generation;
    const version = ++channelVersion;
    const cid = unscoped ? undefined : channelId();
    presence.beginLoad();
    try {
      const data = await access.api.snapshot(id, cid, signal, active.includeFeed && !snapshot);
      if (signal.aborted || request !== generation) return;
      if (!latestChannels || version >= latestChannels.version)
        latestChannels = {
          version,
          data: { channels: data.channels, recent_topics: data.recent_topics },
        };
      const { initial_feed, ...fields } = data;
      initialFeed = !snapshot ? initial_feed : undefined;
      snapshot = presence.finishLoad({ ...fields, ...latestChannels.data });
      error = "";
    } catch (cause) {
      if (signal.aborted || request !== generation) return;
      if (
        cid &&
        cause instanceof CoworkError &&
        ["channel_archived", "not_found"].includes(cause.message)
      )
        await calibrate(true);
      else error = String(cause);
    }
  }
  async function refreshChannels() {
    if (!active) return;
    const {
      id,
      controller: { signal },
    } = active;
    const version = ++channelVersion;
    try {
      const result = await access.api.channels(id, signal);
      if (version !== channelVersion || signal.aborted) return;
      latestChannels = { version, data: result };
      if (snapshot) snapshot = { ...snapshot, ...result };
    } catch (cause) {
      if (!signal.aborted && version === channelVersion) error = String(cause);
    }
  }
  function applyReadPosition(event: WsServerEvent) {
    if (
      event.type !== "attention.updated" ||
      !snapshot ||
      latestChannels?.version !== channelVersion
    )
      return false;
    const { channel_id, last_read_seq, unread_mention_count } = event;
    if (typeof last_read_seq !== "number" || typeof unread_mention_count !== "number") return false;
    const channels = snapshot.channels.map((c) =>
      c.id === channel_id && last_read_seq >= c.last_read_seq
        ? {
            ...c,
            last_read_seq,
            unread_mention_count,
            unread_count: Math.max(0, c.last_message_seq - last_read_seq),
          }
        : c,
    );
    latestChannels.data = { ...latestChannels.data, channels };
    snapshot = { ...snapshot, channels };
    return true;
  }
  function connect(id: string, includeFeed = true) {
    const controller = new AbortController();
    active = { id, controller, includeFeed };
    initialFeed = undefined;
    latestChannels = undefined;
    snapshot = undefined;
    error = "";
    const roster = teamPresence(
      access.api,
      (fields) => {
        if (snapshot) snapshot = { ...snapshot, ...fields };
      },
      controller.signal,
    );
    presence = roster;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let events: Exclude<
      WsServerEvent,
      { type: "session.ready" | "presence.updated" | "self.presence_updated" }
    >[] = [];
    let channelsBusy = false;
    let channelsDirty = false;
    async function updateChannels() {
      channelsDirty = true;
      if (channelsBusy) return;
      channelsBusy = true;
      while (channelsDirty && !controller.signal.aborted) {
        channelsDirty = false;
        await refreshChannels();
      }
      channelsBusy = false;
    }
    // Writes before subscription are only visible through the snapshot. The ready frame
    // identifies that boundary, and event revisions identify writes already in the first page.
    let initialPending = true;
    let initialSeq = -1;
    let readySeq = -1;
    function flush() {
      timer = undefined;
      if (initialPending) return;
      if (events.some((e) => /^(attention|inbox|member|team|owner)\./.test(e.type)))
        void access.summary.refresh();
      const batch = events.filter((e) => (e.sync_seq ?? Infinity) > initialSeq);
      events = [];
      if (!batch.length) return;
      initialFeed = undefined;
      const full = batch.some((e) => /^(team|channel|member|bot|owner)\./.test(e.type));

      if (full) {
        channelsDirty = false;
        void calibrate();
      } else if (
        batch.some((e) => e.type.startsWith("message.")) ||
        batch.filter((e) => e.type === "attention.updated").some((e) => !applyReadPosition(e))
      )
        void updateChannels();
      for (const [notify, cid] of listeners) {
        const feed = batch.filter(
          (e) =>
            (!("channel_id" in e) || !e.channel_id || e.channel_id === cid) &&
            /^(message|request)\./.test(e.type),
        );
        const parentEvents = batch.filter(
          (e) => "parent_channel_id" in e && e.parent_channel_id === cid,
        );
        const createdSeqs = feed.flatMap((e) =>
          e.type === "message.created" && typeof e.seq === "number" ? [e.seq] : [],
        );
        if (full || feed.length || parentEvents.length)
          notify({
            full,
            ...(createdSeqs.length && !parentEvents.length && createdSeqs.length === feed.length
              ? { throughSeq: Math.max(...createdSeqs) }
              : {}),
            changedMessages: [
              ...parentEvents.flatMap((e) =>
                "parent_message_id" in e && typeof e.parent_message_id === "string"
                  ? [e.parent_message_id]
                  : [],
              ),
              ...feed.flatMap((e) =>
                (e.type === "message.updated" || e.type === "message.deleted") &&
                typeof e.message_id === "string"
                  ? [e.message_id]
                  : [],
              ),
            ],
          });
      }
    }
    function resync() {
      // The reads below cover every invalidation already received on this socket.
      clearTimeout(timer);
      timer = undefined;
      events = [];
      initialFeed = undefined;
      void calibrate();
      for (const notify of listeners.keys()) notify({ full: true, changedMessages: [] });
      void access.summary.refresh();
    }
    const ws = access.connectTeamWs(id, {
      onEvent(event) {
        if (event.type === "session.ready") {
          roster.receive({ type: "presence.updated", online_user_ids: event.online_user_ids });
          roster.receive({ type: "self.presence_updated", preference: event.preference });
          if (!initialPending && (readySeq !== -1 || event.sync_seq > initialSeq)) resync();
          readySeq = event.sync_seq;
          return;
        }
        if (roster.receive(event)) return;
        events.push(event);
        timer ??= setTimeout(flush, 50);
      },
      onMembershipRevoked() {
        controller.abort();
        clearTimeout(timer);
        snapshot = undefined;
        active = undefined;
        revoked();
        void access.summary.refresh();
      },
    });
    void calibrate().then(() => {
      if (controller.signal.aborted) return;
      initialPending = false;
      initialSeq = snapshot?.sync_seq ?? -1;
      if (readySeq > initialSeq && snapshot) resync();
      if (events.length && timer === undefined) flush();
    });
    return () => {
      clearTimeout(timer);
      controller.abort();
      ws.close();
      active = undefined;
    };
  }
  return {
    get snapshot() {
      return snapshot;
    },
    set snapshot(value) {
      snapshot = value;
    },
    takeInitialFeed(cid: string) {
      if (initialFeed?.channel_id !== cid) return;
      const page = initialFeed;
      initialFeed = undefined;
      return page;
    },
    get presence() {
      return presence;
    },
    get error() {
      return error;
    },
    updateChannel(updated: TeamSnapshot["channels"][number]) {
      if (snapshot)
        snapshot = {
          ...snapshot,
          channels: snapshot.channels.map((c) => (c.id === updated.id ? updated : c)),
        };
    },
    connect,
    calibrate,
    subscribe(cid: string, callback: (change: FeedChange) => void) {
      listeners.set(callback, cid);
      return () => {
        listeners.delete(callback);
      };
    },
  };
}
