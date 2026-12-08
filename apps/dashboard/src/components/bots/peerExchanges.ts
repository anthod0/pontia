import type { BotEntry, BotPeerMessage } from "../../api/types";

export interface PeerExchange {
  kind: "peer_exchange";
  id: string;
  peerId: string;
  messages: BotPeerMessage[];
}

export type BotFeedRow = Exclude<BotEntry, BotPeerMessage> | PeerExchange;

export function groupPeerExchanges<T extends Exclude<BotEntry, BotPeerMessage>>(
  entries: (T | BotPeerMessage)[],
  botId: string,
  previousKeys: ReadonlySet<string>,
): (T | PeerExchange)[] {
  const rows: (T | PeerExchange)[] = [];
  for (const entry of entries) {
    if (entry.kind !== "peer_message") {
      rows.push(entry);
      continue;
    }
    const peerId =
      entry.from_topic_id ??
      entry.to_topic_id ??
      (entry.from_bot_id === botId ? entry.to_bot_id : entry.from_bot_id);
    const previous = rows.at(-1);
    if (previous?.kind === "peer_exchange" && previous.peerId === peerId) {
      previous.messages.push(entry);
      if (previousKeys.has(entry.id)) previous.id = entry.id;
    } else {
      rows.push({ kind: "peer_exchange", id: entry.id, peerId, messages: [entry] });
    }
  }
  return rows;
}
