import { CoworkError, type useCowork } from "./context";
import { teamPresence } from "./presence.svelte";
import type { TeamSnapshot, WsServerEvent } from "./types";

export type FeedChange = { full: boolean; changedMessages: string[] };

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
  let active: { id: string; controller: AbortController } | undefined;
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
      const data = await access.api.snapshot(id, cid, signal);
      if (signal.aborted || request !== generation) return;
      if (!latestChannels || version >= latestChannels.version)
        latestChannels = {
          version,
          data: { channels: data.channels, recent_topics: data.recent_topics },
        };
      snapshot = presence.finishLoad({ ...data, ...latestChannels.data });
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
  function connect(id: string) {
    const controller = new AbortController();
    active = { id, controller };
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
    let events: WsServerEvent[] = [];
    function flush() {
      timer = undefined;
      const batch = events;
      events = [];
      const full = batch.some((e) => /^(team|channel|member|bot|owner)\./.test(e.type));

      if (full) void calibrate();
      else if (batch.some((e) => e.type.startsWith("message.") || e.type === "attention.updated"))
        void refreshChannels();
      for (const [notify, cid] of listeners) {
        const feed = batch.filter(
          (e) =>
            (!("channel_id" in e) || !e.channel_id || e.channel_id === cid) &&
            /^(message|inbox|request)\./.test(e.type),
        );
        const parentEvents = batch.filter(
          (e) => "parent_channel_id" in e && e.parent_channel_id === cid,
        );
        if (full || feed.length || parentEvents.length)
          notify({
            full,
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
      if (batch.some((e) => /^(attention|inbox|request|member|team|owner)\./.test(e.type)))
        void access.summary.refresh();
    }
    void calibrate();
    const ws = access.connectTeamWs(id, {
      onOpen() {
        void calibrate();
        for (const notify of listeners.keys()) notify({ full: true, changedMessages: [] });
        void access.summary.refresh();
      },
      onEvent(event) {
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
