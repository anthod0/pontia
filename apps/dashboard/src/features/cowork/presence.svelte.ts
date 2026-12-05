import { toast } from "svelte-sonner";
import { translate } from "$lib/i18n";
import type { CoworkRequest, PresencePreference, TeamSnapshot, WsServerEvent } from "./types";

type Presence = Pick<TeamSnapshot, "online_user_ids" | "my_presence_preference">;

export function teamPresence(
  cowork: CoworkRequest,
  update: (fields: Partial<Presence>) => void,
  signal: AbortSignal,
) {
  let sinceLoad: Partial<Presence> = {};
  let pending = $state<PresencePreference>();
  let saving = $state(false);

  function apply(fields: Partial<Presence>) {
    Object.assign(sinceLoad, fields);
    update(fields);
  }

  return {
    beginLoad() {
      sinceLoad = {};
    },
    finishLoad(snapshot: TeamSnapshot) {
      return { ...snapshot, ...sinceLoad };
    },
    receive(
      event: WsServerEvent,
    ): event is Extract<WsServerEvent, { type: "presence.updated" | "self.presence_updated" }> {
      if (event.type === "presence.updated") {
        apply({ online_user_ids: event.online_user_ids });
      } else if (event.type === "self.presence_updated") {
        pending = undefined;
        apply({ my_presence_preference: event.preference });
      } else return false;
      return true;
    },
    get pending() {
      return pending;
    },
    get saving() {
      return saving;
    },
    async select(teamId: string, preference: PresencePreference) {
      if (saving) return;
      pending = preference;
      saving = true;
      try {
        const result = await cowork<{ preference: PresencePreference }>(
          "/teams/" + teamId + "/me/presence",
          { preference },
          { method: "PATCH", signal },
        );
        if (pending && !signal.aborted) apply({ my_presence_preference: result.preference });
      } catch {
        if (!signal.aborted) toast.error(translate("presence.saveError"));
      } finally {
        pending = undefined;
        saving = false;
      }
    },
  };
}
export type TeamPresence = ReturnType<typeof teamPresence>;
