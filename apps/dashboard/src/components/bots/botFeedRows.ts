import type { BotEntry, BotTriggerEvent, BotNotice, BotPeerMessage } from "../../api/types";

export interface TriggerGroup {
  kind: "trigger_group";
  id: string;
  events: BotTriggerEvent[];
}

export interface PeerExchange {
  kind: "peer_exchange";
  id: string;
  messages: BotPeerMessage[];
}

export interface NoticeGroup {
  kind: "notice_group";
  id: string;
  notices: BotNotice[];
}

export type BotFeedRow =
  | Exclude<BotEntry, BotPeerMessage | BotNotice | BotTriggerEvent>
  | TriggerGroup
  | PeerExchange
  | NoticeGroup;

export function groupBotFeedRows<
  T extends Exclude<BotEntry, BotPeerMessage | BotNotice | BotTriggerEvent>,
>(
  entries: (T | BotTriggerEvent | BotNotice | BotPeerMessage)[],
  previousKeys: ReadonlySet<string>,
): (T | TriggerGroup | PeerExchange | NoticeGroup)[] {
  const rows: (T | TriggerGroup | PeerExchange | NoticeGroup)[] = [];
  for (const entry of entries) {
    if ("session_id" in entry) {
      const previous = rows.at(-1);
      if (previous?.kind === "notice_group") {
        previous.notices.push(entry);
        if (previousKeys.has(entry.id)) previous.id = entry.id;
      } else {
        rows.push({ kind: "notice_group", id: entry.id, notices: [entry] });
      }
      continue;
    }
    if (entry.kind === "trigger_event") {
      const previous = rows.at(-1);
      if (previous?.kind === "trigger_group") {
        previous.events.push(entry);
        if (previousKeys.has(entry.id)) previous.id = entry.id;
      } else rows.push({ kind: "trigger_group", id: entry.id, events: [entry] });
      continue;
    }
    if (entry.kind !== "peer_message") {
      rows.push(entry);
      continue;
    }
    const previous = rows.at(-1);
    if (previous?.kind === "peer_exchange" && sameEndpoints(previous.messages[0], entry)) {
      previous.messages.push(entry);
      if (previousKeys.has(entry.id)) previous.id = entry.id;
    } else {
      rows.push({ kind: "peer_exchange", id: entry.id, messages: [entry] });
    }
  }
  return rows;
}

function sameEndpoints(a: BotPeerMessage, b: BotPeerMessage): boolean {
  return (
    (a.from_bot_id === b.from_bot_id &&
      a.from_topic_id === b.from_topic_id &&
      a.to_bot_id === b.to_bot_id &&
      a.to_topic_id === b.to_topic_id) ||
    (a.from_bot_id === b.to_bot_id &&
      a.from_topic_id === b.to_topic_id &&
      a.to_bot_id === b.from_bot_id &&
      a.to_topic_id === b.from_topic_id)
  );
}
